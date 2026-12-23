//! Part-level `(question_id, scope)` equivalence clusters, medoid prototype election,
//! inter-cluster quotient graph, guarded 1-hop runtime closure, and offline graph audit.
use super::{Profile, edges, features, models, read_profiles};
use crate::CoreError;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct PartNode {
    pub qid: i64,
    pub scope: String,
}

#[derive(Clone, Debug)]
struct PartMeta {
    domain: String,
    primary_model: String,
    goal: String,
    task_kind: String,
    summary_len: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct ClusterInfo {
    pub cluster_id: String,
    pub domain: String,
    pub primary_model: String,
    pub goal: String,
    pub task_kind: String,
    pub density: f64,
    pub medoid: PartNode,
    pub members: Vec<(PartNode, f64)>,
}

#[derive(Clone, Debug)]
pub(crate) struct QuotientEdge {
    pub src_cluster: String,
    pub dst_cluster: String,
    pub tier: String,
    pub directed: bool,
    pub support_count: usize,
    pub conflict_count: usize,
}

#[derive(Default)]
pub(crate) struct ClusterBuild {
    pub clusters: Vec<ClusterInfo>,
    pub node_to_cluster: HashMap<PartNode, String>,
    pub quotient_edges: Vec<QuotientEdge>,
    pub blocked_merges: usize,
}

pub(crate) struct InferredJudgements {
    pub selected: HashMap<i64, crate::geometry_evidence::Decision>,
    pub equivalent: BTreeSet<i64>,
    pub rejected: edges::ScopeRejections,
}

fn canonical_pair(a: PartNode, b: PartNode) -> (PartNode, PartNode) {
    if a <= b { (a, b) } else { (b, a) }
}

pub(crate) fn resolve_part_scope<'a>(p: &'a Profile, scope: &str) -> Option<&'a super::Part> {
    if let Some(exact) = p.parts.iter().find(|part| part.scope == scope) {
        return Some(exact);
    }
    if scope == "整题" && p.parts.len() == 1 {
        return p.parts.first();
    }
    None
}

fn edge_endpoints_valid(
    e: &edges::Edge,
    sid: i64,
    tid: i64,
    profiles: &HashMap<i64, std::sync::Arc<Profile>>,
) -> bool {
    let Some(sp) = profiles.get(&sid) else { return false; };
    let Some(tp) = profiles.get(&tid) else { return false; };
    sp.content_digest == e.source_digest
        && sp.asset_hashes == e.source_asset_hashes
        && tp.content_digest == e.target_digest
        && tp.asset_hashes == e.target_asset_hashes
}

/// Build part-level equivalence clusters + medoid prototypes + inter-cluster quotient graph in memory.
pub(crate) fn compute(db: &Connection) -> Result<ClusterBuild, CoreError> {
    let (profiles, _quarantined) = read_profiles(db)?;
    compute_with_profiles(db, &profiles)
}

pub(crate) fn compute_with_profiles(
    db: &Connection,
    profiles: &HashMap<i64, std::sync::Arc<Profile>>,
) -> Result<ClusterBuild, CoreError> {
    let mut part_meta: BTreeMap<PartNode, PartMeta> = BTreeMap::new();
    for (&qid, profile) in profiles {
        if profile.status != "usable" {
            continue;
        }
        let dom = super::domain(profile).to_owned();
        for part in &profile.parts {
            let resolved_model = part.model_id.as_deref().and_then(models::get);
            let model_id = resolved_model
                .map(|m| m.id.clone())
                .unwrap_or_else(|| {
                    part.model_id
                        .clone()
                        .unwrap_or_else(|| "composite_unassigned".into())
                });
            let task_kind = resolved_model
                .map(|m| models::effective_task_kind(part, m).to_owned())
                .unwrap_or_else(|| {
                    if features::is_concept_goal(&part.goal) {
                        "concept".into()
                    } else {
                        "procedural".into()
                    }
                });
            part_meta.insert(
                PartNode {
                    qid,
                    scope: part.scope.clone(),
                },
                PartMeta {
                    domain: dom.clone(),
                    primary_model: model_id,
                    goal: features::canonical_goal(&part.goal).to_owned(),
                    task_kind,
                    summary_len: part.solution_summary.chars().count(),
                },
            );
        }
    }

    let raw_edges = edges::all_resolved_edges(db)?;
    let mut valid_list: Vec<(PartNode, PartNode, edges::Edge)> = Vec::new();
    let mut reject_undirected: HashSet<(PartNode, PartNode)> = HashSet::new();
    let mut reject_directed: HashSet<(PartNode, PartNode)> = HashSet::new();
    let mut equiv_directed_set: HashSet<(PartNode, PartNode)> = HashSet::new();
    let mut equiv_candidates: Vec<(PartNode, PartNode)> = Vec::new();

    for (sid, tid, edge) in raw_edges {
        if !edge_endpoints_valid(&edge, sid, tid, profiles) {
            continue;
        }
        let Some(sp) = profiles.get(&sid) else { continue; };
        let Some(tp) = profiles.get(&tid) else { continue; };
        // Anti-chaining guardrail: only attach edges that resolve to concrete parts.
        let Some(s_part) = resolve_part_scope(sp, &edge.source_scope) else { continue; };
        let Some(t_part) = resolve_part_scope(tp, &edge.target_scope) else { continue; };
        let u = PartNode {
            qid: sid,
            scope: s_part.scope.clone(),
        };
        let v = PartNode {
            qid: tid,
            scope: t_part.scope.clone(),
        };
        if u.qid == v.qid || !part_meta.contains_key(&u) || !part_meta.contains_key(&v) {
            continue;
        }
        if edge.tier == "reject" {
            if edge.directed {
                reject_directed.insert((u.clone(), v.clone()));
            } else {
                reject_undirected.insert(canonical_pair(u.clone(), v.clone()));
            }
        } else if edge.tier == "equivalent" {
            equiv_directed_set.insert((u.clone(), v.clone()));
            if !edge.directed {
                equiv_candidates.push(canonical_pair(u.clone(), v.clone()));
            }
        }
        valid_list.push((u, v, edge));
    }

    // Directed equivalent edges only merge if mutual in both directions.
    for (u, v) in &equiv_directed_set {
        if equiv_directed_set.contains(&(v.clone(), u.clone())) {
            equiv_candidates.push(canonical_pair(u.clone(), v.clone()));
        }
    }
    equiv_candidates.sort();
    equiv_candidates.dedup();
    equiv_candidates.sort_by(|a, b| {
        let ma = equiv_directed_set.contains(&(a.0.clone(), a.1.clone()))
            && equiv_directed_set.contains(&(a.1.clone(), a.0.clone()));
        let mb = equiv_directed_set.contains(&(b.0.clone(), b.1.clone()))
            && equiv_directed_set.contains(&(b.1.clone(), b.0.clone()));
        mb.cmp(&ma).then_with(|| a.cmp(b))
    });

    // Guarded Union-Find over PartNodes.
    let nodes: Vec<PartNode> = part_meta.keys().cloned().collect();
    let idx_of: HashMap<PartNode, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i))
        .collect();
    let mut parent: Vec<usize> = (0..nodes.len()).collect();
    let mut comp_members: Vec<Vec<usize>> = (0..nodes.len()).map(|i| vec![i]).collect();

    fn find_root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }

    let mut blocked_merges = 0usize;
    let mut internal_eq_edges: HashMap<usize, BTreeSet<usize>> = HashMap::new();

    for (u, v) in &equiv_candidates {
        let Some(&ui) = idx_of.get(u) else { continue; };
        let Some(&vi) = idx_of.get(v) else { continue; };
        let ru = find_root(&mut parent, ui);
        let rv = find_root(&mut parent, vi);
        if ru == rv {
            internal_eq_edges.entry(ui).or_default().insert(vi);
            internal_eq_edges.entry(vi).or_default().insert(ui);
            continue;
        }
        // Guardrail 1: never merge two distinct scopes of the same question into one cluster.
        let qids_u: HashSet<i64> = comp_members[ru].iter().map(|&i| nodes[i].qid).collect();
        if comp_members[rv].iter().any(|&j| qids_u.contains(&nodes[j].qid)) {
            blocked_merges += 1;
            continue;
        }
        // Guardrail 2: domain, concept firewall, and goal compatibility across endpoints.
        let mu = &part_meta[u];
        let mv = &part_meta[v];
        if !features::domains_compatible(&mu.domain, &mv.domain)
            || models::concept_firewall_blocks("equivalent", &mu.goal, &mv.goal)
            || features::goal_similarity(&mu.goal, &mv.goal) <= 0.0
        {
            blocked_merges += 1;
            continue;
        }
        // Guardrail 3: prevent multi-hop chaining across disjoint models.
        let models_same = mu.primary_model == mv.primary_model
            && mu.primary_model != "composite_unassigned";
        if !models_same && (comp_members[ru].len() > 1 || comp_members[rv].len() > 1) {
            blocked_merges += 1;
            continue;
        }
        // Guardrail 4: zero internal reject conflict between any pair across components.
        let mut has_reject = false;
        'outer: for &a in &comp_members[ru] {
            for &b in &comp_members[rv] {
                let na = &nodes[a];
                let nb = &nodes[b];
                if reject_undirected.contains(&canonical_pair(na.clone(), nb.clone()))
                    || reject_directed.contains(&(na.clone(), nb.clone()))
                    || reject_directed.contains(&(nb.clone(), na.clone()))
                {
                    has_reject = true;
                    break 'outer;
                }
            }
        }
        if has_reject {
            blocked_merges += 1;
            continue;
        }

        let (keep, drop_root) = if comp_members[ru].len() >= comp_members[rv].len() {
            (ru, rv)
        } else {
            (rv, ru)
        };
        parent[drop_root] = keep;
        let moved = std::mem::take(&mut comp_members[drop_root]);
        comp_members[keep].extend(moved);
        internal_eq_edges.entry(ui).or_default().insert(vi);
        internal_eq_edges.entry(vi).or_default().insert(ui);
    }

    // Build clusters & elect deterministic medoid prototypes.
    let mut clusters = Vec::new();
    let mut node_to_cluster = HashMap::new();
    for (root, members_idx) in comp_members.into_iter().enumerate() {
        if members_idx.is_empty() || find_root(&mut parent, root) != root {
            continue;
        }
        let size = members_idx.len();
        let member_set: HashSet<usize> = members_idx.iter().copied().collect();
        let mut total_deg = 0usize;
        let mut scored: Vec<(usize, usize, usize, i64, String, f64)> = Vec::with_capacity(size);
        for &idx in &members_idx {
            let deg = internal_eq_edges
                .get(&idx)
                .map(|nbrs| nbrs.iter().filter(|n| member_set.contains(n)).count())
                .unwrap_or(0);
            total_deg += deg;
            let cohesion = if size <= 1 {
                1.0
            } else {
                deg as f64 / (size - 1) as f64
            };
            let meta = &part_meta[&nodes[idx]];
            scored.push((
                idx,
                deg,
                meta.summary_len,
                nodes[idx].qid,
                nodes[idx].scope.clone(),
                cohesion,
            ));
        }
        let density = if size <= 1 {
            1.0
        } else {
            (total_deg as f64 / (size * (size - 1)) as f64).clamp(0.0, 1.0)
        };
        scored.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.3.cmp(&b.3))
                .then_with(|| a.4.cmp(&b.4))
        });
        let medoid_idx = scored[0].0;
        let medoid = nodes[medoid_idx].clone();
        let cluster_id = format!("C:{}:{}", medoid.qid, medoid.scope);

        let mut dom_counts: BTreeMap<&str, usize> = BTreeMap::new();
        let mut model_counts: BTreeMap<&str, usize> = BTreeMap::new();
        let mut goal_counts: BTreeMap<&str, usize> = BTreeMap::new();
        let mut tk_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for &idx in &members_idx {
            let m = &part_meta[&nodes[idx]];
            *dom_counts.entry(m.domain.as_str()).or_default() += 1;
            if m.primary_model != "composite_unassigned" {
                *model_counts.entry(m.primary_model.as_str()).or_default() += 1;
            }
            *goal_counts.entry(m.goal.as_str()).or_default() += 1;
            *tk_counts.entry(m.task_kind.as_str()).or_default() += 1;
        }
        let med_meta = &part_meta[&medoid];
        let domain = dom_counts
            .into_iter()
            .max_by_key(|&(k, c)| (c, k == med_meta.domain.as_str()))
            .map(|(k, _)| k.to_owned())
            .unwrap_or_else(|| med_meta.domain.clone());
        let primary_model = model_counts
            .into_iter()
            .max_by_key(|&(k, c)| (c, k == med_meta.primary_model.as_str()))
            .map(|(k, _)| k.to_owned())
            .unwrap_or_else(|| med_meta.primary_model.clone());
        let goal = goal_counts
            .into_iter()
            .max_by_key(|&(k, c)| (c, k == med_meta.goal.as_str()))
            .map(|(k, _)| k.to_owned())
            .unwrap_or_else(|| med_meta.goal.clone());
        let task_kind = tk_counts
            .into_iter()
            .max_by_key(|&(k, c)| (c, k == med_meta.task_kind.as_str()))
            .map(|(k, _)| k.to_owned())
            .unwrap_or_else(|| med_meta.task_kind.clone());

        let members: Vec<(PartNode, f64)> = scored
            .iter()
            .map(|&(idx, _, _, _, _, coh)| {
                let n = nodes[idx].clone();
                node_to_cluster.insert(n.clone(), cluster_id.clone());
                (n, coh)
            })
            .collect();

        clusters.push(ClusterInfo {
            cluster_id,
            domain,
            primary_model,
            goal,
            task_kind,
            density: (density * 10000.0).round() / 10000.0,
            medoid,
            members,
        });
    }
    clusters.sort_by(|a, b| a.cluster_id.cmp(&b.cluster_id));

    // Build inter-cluster quotient graph tracking support and cross-direction conflict counts.
    let mut raw_q: BTreeMap<(String, String, bool), BTreeMap<String, usize>> = BTreeMap::new();
    let mut pos_by_pair: HashMap<(String, String), usize> = HashMap::new();
    let mut rej_by_pair: HashMap<(String, String), usize> = HashMap::new();
    for (u, v, edge) in &valid_list {
        let Some(cu) = node_to_cluster.get(u) else { continue; };
        let Some(cv) = node_to_cluster.get(v) else { continue; };
        if cu == cv {
            continue;
        }
        let unordered = if cu <= cv {
            (cu.clone(), cv.clone())
        } else {
            (cv.clone(), cu.clone())
        };
        if matches!(edge.tier.as_str(), "equivalent" | "variant") {
            *pos_by_pair.entry(unordered).or_default() += 1;
        } else if edge.tier == "reject" {
            *rej_by_pair.entry(unordered).or_default() += 1;
        }
        let (a, b) = if !edge.directed && cu > cv {
            (cv.clone(), cu.clone())
        } else {
            (cu.clone(), cv.clone())
        };
        *raw_q
            .entry((a, b, edge.directed))
            .or_default()
            .entry(edge.tier.clone())
            .or_default() += 1;
    }

    let mut quotient_edges = Vec::new();
    for ((src_cluster, dst_cluster, directed), tier_counts) in raw_q {
        let unordered = if src_cluster <= dst_cluster {
            (src_cluster.clone(), dst_cluster.clone())
        } else {
            (dst_cluster.clone(), src_cluster.clone())
        };
        let pos_count = pos_by_pair.get(&unordered).copied().unwrap_or(0);
        let rej_count = rej_by_pair.get(&unordered).copied().unwrap_or(0);
        for (tier, support_count) in tier_counts {
            let conflict_count = match tier.as_str() {
                "equivalent" | "variant" => rej_count,
                "reject" => pos_count,
                _ => 0,
            };
            quotient_edges.push(QuotientEdge {
                src_cluster: src_cluster.clone(),
                dst_cluster: dst_cluster.clone(),
                tier,
                directed,
                support_count,
                conflict_count,
            });
        }
    }

    Ok(ClusterBuild {
        clusters,
        node_to_cluster,
        quotient_edges,
        blocked_merges,
    })
}

/// Rebuild the three derived cluster projection tables inside the caller's transaction.
pub(crate) fn rebuild(db: &Connection) -> Result<(), CoreError> {
    if !crate::curriculum::exists(db, "question_clusters")? {
        return Ok(());
    }
    db.execute_batch(
        "DELETE FROM cluster_quotient_edges; DELETE FROM cluster_members; DELETE FROM question_clusters;",
    )?;
    if !crate::curriculum::exists(db, "retrieval_profiles")? {
        return Ok(());
    }
    let build = compute(db)?;
    let mut ins_c = db.prepare_cached(
        "INSERT INTO question_clusters(cluster_id,domain,primary_model,goal,medoid_qid,medoid_scope,member_count)
         VALUES (?,?,?,?,?,?,?)",
    )?;
    let mut ins_m = db.prepare_cached(
        "INSERT INTO cluster_members(question_id,scope,cluster_id,is_medoid,cohesion) VALUES (?,?,?,?,?)",
    )?;
    for c in &build.clusters {
        ins_c.execute(params![
            c.cluster_id,
            c.domain,
            c.primary_model,
            c.goal,
            c.medoid.qid,
            c.medoid.scope,
            c.members.len() as i64,
        ])?;
        for (member, cohesion) in &c.members {
            ins_m.execute(params![
                member.qid,
                member.scope,
                c.cluster_id,
                i64::from(*member == c.medoid),
                cohesion,
            ])?;
        }
    }
    let mut ins_q = db.prepare_cached(
        "INSERT INTO cluster_quotient_edges(src_cluster,dst_cluster,tier,directed,support_count,conflict_count)
         VALUES (?,?,?,?,?,?)",
    )?;
    for qe in &build.quotient_edges {
        ins_q.execute(params![
            qe.src_cluster,
            qe.dst_cluster,
            qe.tier,
            i64::from(qe.directed),
            qe.support_count as i64,
            qe.conflict_count as i64,
        ])?;
    }
    Ok(())
}

/// Guarded 1-hop runtime cluster closure for question `id`:
/// - Intra-cluster members -> inferred `equivalent`
/// - Zero-conflict 1-hop quotient `variant` clusters -> inferred `variant`
/// - Zero-conflict 1-hop quotient `reject` clusters -> scope-level fallback rejection
pub(crate) fn inferred_decisions(
    db: &Connection,
    id: i64,
    profiles: &HashMap<i64, std::sync::Arc<Profile>>,
    quarantined: &BTreeSet<i64>,
    direct_edges: &HashMap<i64, crate::geometry_evidence::Decision>,
    direct_rejected: &edges::ScopeRejections,
    feedback: &HashMap<i64, crate::geometry_evidence::Decision>,
) -> Result<InferredJudgements, CoreError> {
    let mut selected = HashMap::new();
    let mut equivalent = BTreeSet::new();
    let mut rejected: edges::ScopeRejections = HashMap::new();
    if quarantined.contains(&id) || !crate::curriculum::exists(db, "cluster_members")? {
        return Ok(InferredJudgements {
            selected,
            equivalent,
            rejected,
        });
    }
    let Some(src_profile) = profiles.get(&id) else {
        return Ok(InferredJudgements {
            selected,
            equivalent,
            rejected,
        });
    };
    let mut my_clusters: Vec<(String, String)> = Vec::new();
    {
        let mut stmt =
            db.prepare_cached("SELECT scope, cluster_id FROM cluster_members WHERE question_id=?")?;
        for row in stmt.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            my_clusters.push(row?);
        }
    }
    if my_clusters.is_empty() {
        return Ok(InferredJudgements {
            selected,
            equivalent,
            rejected,
        });
    }
    let cidx = features::curriculum_index();
    let src_dom = super::domain(src_profile);
    let mut priority: HashMap<i64, u8> = HashMap::new();

    let mut members_stmt = db.prepare_cached(
        "SELECT question_id, scope FROM cluster_members WHERE cluster_id=? AND question_id<>?",
    )?;
    let mut quotient_stmt = db.prepare_cached(
        "SELECT src_cluster, dst_cluster, tier, directed, support_count, conflict_count
         FROM cluster_quotient_edges
         WHERE src_cluster=?1 OR (dst_cluster=?1 AND directed=0)",
    )?;

    for (my_scope, cid) in &my_clusters {
        let my_part = resolve_part_scope(src_profile, my_scope);
        let my_goal = my_part.map(|p| p.goal.as_str()).unwrap_or("unknown");
        let my_nodes = my_part
            .map(|p| features::effective_curriculum_nodes(p, src_profile))
            .unwrap_or(&src_profile.curriculum_nodes);

        // 1. Intra-cluster equivalent closure.
        let peers: Vec<(i64, String)> = members_stmt
            .query_map(params![cid, id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (other, other_scope) in peers {
            if quarantined.contains(&other)
                || feedback.contains_key(&other)
                || direct_edges.contains_key(&other)
                || !edges::scope_allowed(direct_rejected.get(&other), my_scope, &other_scope)
            {
                continue;
            }
            let Some(other_prof) = profiles.get(&other) else { continue; };
            let other_part = resolve_part_scope(other_prof, &other_scope);
            let other_goal = other_part.map(|p| p.goal.as_str()).unwrap_or("unknown");
            let other_nodes = other_part
                .map(|p| features::effective_curriculum_nodes(p, other_prof))
                .unwrap_or(&other_prof.curriculum_nodes);
            if models::concept_firewall_blocks("equivalent", my_goal, other_goal)
                || cidx.forward_grade_violation(my_nodes, other_nodes)
            {
                continue;
            }
            let whole = my_scope == "整题" && other_scope == "整题";
            if priority.get(&other).is_none_or(|&r| r < 2) {
                priority.insert(other, 2);
                equivalent.insert(other);
                selected.insert(
                    other,
                    crate::geometry_evidence::Decision {
                        eligible: true,
                        conflict: false,
                        reason: "等价簇传递：与同原型等价题共享核心模型与解题路线".into(),
                        original_scope: my_scope.clone(),
                        candidate_scope: other_scope,
                        match_kind: if whole { "whole_variant" } else { "part_variant" }.into(),
                    },
                );
            }
        }

        // 2. 1-hop inter-cluster quotient closure (strictly conflict_count == 0).
        let qrows: Vec<(String, String, String, i64, i64, i64)> = quotient_stmt
            .query_map([cid], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;

        for (sc, dc, tier, _directed, _sup, conflict_count) in qrows {
            if conflict_count > 0 {
                continue;
            }
            let neighbor_cid = if &sc == cid { dc } else { sc };
            let nbr_members: Vec<(i64, String)> = members_stmt
                .query_map(params![neighbor_cid, id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (other, other_scope) in nbr_members {
                if quarantined.contains(&other)
                    || feedback.contains_key(&other)
                    || direct_edges.contains_key(&other)
                {
                    continue;
                }
                if tier == "reject" {
                    rejected
                        .entry(other)
                        .or_default()
                        .insert((my_scope.clone(), other_scope));
                    continue;
                }
                if !matches!(tier.as_str(), "variant" | "equivalent") {
                    continue;
                }
                if !edges::scope_allowed(direct_rejected.get(&other), my_scope, &other_scope) {
                    continue;
                }
                let Some(other_prof) = profiles.get(&other) else { continue; };
                let other_part = resolve_part_scope(other_prof, &other_scope);
                let other_goal = other_part.map(|p| p.goal.as_str()).unwrap_or("unknown");
                let other_nodes = other_part
                    .map(|p| features::effective_curriculum_nodes(p, other_prof))
                    .unwrap_or(&other_prof.curriculum_nodes);
                if !features::domains_compatible(src_dom, super::domain(other_prof))
                    || models::concept_firewall_blocks("variant", my_goal, other_goal)
                    || features::goal_similarity(my_goal, other_goal) <= 0.0
                    || cidx.forward_grade_violation(my_nodes, other_nodes)
                {
                    continue;
                }
                let whole = my_scope == "整题" && other_scope == "整题";
                if priority.get(&other).is_none_or(|&r| r < 1) {
                    priority.insert(other, 1);
                    selected.insert(
                        other,
                        crate::geometry_evidence::Decision {
                            eligible: true,
                            conflict: false,
                            reason: "等价簇变式传递：同簇题已核验为变式配练".into(),
                            original_scope: my_scope.clone(),
                            candidate_scope: other_scope,
                            match_kind: if whole { "whole_variant" } else { "part_variant" }.into(),
                        },
                    );
                }
            }
        }
    }

    Ok(InferredJudgements {
        selected,
        equivalent,
        rejected,
    })
}

/// Offline read-only graph & attribution health diagnostics (`feichang-math retrieval audit-graph`).
/// Matches V3_CONTRACT Section 5.3 field-for-field.
pub(crate) fn audit_graph(db: &Connection) -> Result<Value, CoreError> {
    let total_questions: i64 = db.query_row("SELECT COUNT(*) FROM questions", [], |r| r.get(0))?;
    let (profiles, quarantined) = read_profiles(db)?;

    let mut usable_count = 0usize;
    let mut needs_review_count = 0usize;
    let mut abstained_count = 0usize;
    let mut stale_count = 0usize;
    let mut total_parts = 0usize;
    let mut composite_unassigned_parts = 0usize;
    let mut disallowed_goal_parts = 0usize;
    let mut legacy_model_id_parts = 0usize;
    let mut empty_curriculum_ids: Vec<i64> = Vec::new();
    let mut disallowed_goal_qids: Vec<i64> = Vec::new();
    let mut legacy_model_qids: Vec<i64> = Vec::new();
    let mut model_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut all_part_nodes: BTreeSet<PartNode> = BTreeSet::new();
    let mut profile_vs_table_diffs = 0usize;

    // Load question_curriculum non-chapter_range placements for diff auditing.
    let mut table_curr: HashMap<i64, BTreeSet<String>> = HashMap::new();
    let mut has_explicit_curr: HashSet<i64> = HashSet::new();
    if crate::curriculum::exists(db, "question_curriculum")? {
        let mut stmt = db.prepare("SELECT question_id, node_id, origin FROM question_curriculum")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let qid: i64 = row.get(0)?;
            let nid: String = row.get(1)?;
            let origin: String = row.get(2)?;
            if matches!(origin.as_str(), "question_explicit" | "lesson_confirmed") {
                has_explicit_curr.insert(qid);
            }
            if origin != "chapter_range" {
                table_curr.entry(qid).or_default().insert(nid);
            }
        }
    }

    let mut fresh_bindings: HashMap<i64, (String, BTreeMap<String, String>)> = HashMap::new();
    if crate::curriculum::exists(db, "retrieval_profiles")? {
        let mut stmt = db.prepare(
            "SELECT q.id, p.payload FROM questions q JOIN retrieval_profiles p ON p.id=q.source_key",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let qid: i64 = row.get(0)?;
            let raw: String = row.get(1)?;
            let Ok(stored) = serde_json::from_str::<super::StoredProfile>(&raw) else { continue; };
            let effective_state = if profiles.contains_key(&qid) {
                "usable"
            } else if quarantined.contains(&qid) {
                stored.state.as_str()
            } else {
                "stale"
            };
            if effective_state != "stale" {
                fresh_bindings.insert(
                    qid,
                    (
                        stored.profile.content_digest.clone(),
                        stored.profile.asset_hashes.clone(),
                    ),
                );
            }
            match effective_state {
                "usable" => {
                    usable_count += 1;
                    if stored.profile.curriculum_nodes.is_empty() {
                        empty_curriculum_ids.push(qid);
                    } else if !has_explicit_curr.contains(&qid) {
                        let pset: BTreeSet<String> =
                            stored.profile.curriculum_nodes.iter().cloned().collect();
                        let tset = table_curr.get(&qid).cloned().unwrap_or_default();
                        if !tset.is_empty() && pset != tset {
                            profile_vs_table_diffs += 1;
                        }
                    }
                    let mut q_disallowed = false;
                    let mut q_legacy = false;
                    for part in &stored.profile.parts {
                        total_parts += 1;
                        all_part_nodes.insert(PartNode {
                            qid,
                            scope: part.scope.clone(),
                        });
                        let raw_mid = part
                            .model_id
                            .as_deref()
                            .unwrap_or("composite_unassigned");
                        if models::is_legacy_alias(raw_mid) {
                            legacy_model_id_parts += 1;
                            q_legacy = true;
                        }
                        let resolved = models::get(raw_mid);
                        let canonical_mid = resolved
                            .map(|m| m.id.as_str())
                            .unwrap_or(raw_mid);
                        *model_counts.entry(canonical_mid.to_owned()).or_default() += 1;
                        if canonical_mid == "composite_unassigned" {
                            composite_unassigned_parts += 1;
                        }
                        if let Some(m) = resolved {
                            let ng = models::normalize_goal(&part.goal);
                            if !m.allowed_goals.is_empty()
                                && !m.allowed_goals.iter().any(|g| g == ng)
                            {
                                disallowed_goal_parts += 1;
                                q_disallowed = true;
                            }
                        }
                    }
                    if q_disallowed {
                        disallowed_goal_qids.push(qid);
                    }
                    if q_legacy {
                        legacy_model_qids.push(qid);
                    }
                }
                "needs_review" => needs_review_count += 1,
                "abstained" => abstained_count += 1,
                _ => stale_count += 1,
            }
        }
    }

    let build = compute_with_profiles(db, &profiles)?;
    let raw_edges = edges::all_resolved_edges(db)?;
    let cidx = features::curriculum_index();

    let mut by_tier: BTreeMap<&'static str, usize> = BTreeMap::from([
        ("equivalent", 0),
        ("variant", 0),
        ("related", 0),
        ("reject", 0),
    ]);
    let mut active_edges = 0usize;
    let mut stale_binding_edges = 0usize;
    let mut directed_count = 0usize;
    let mut invalid_scope_edges = 0usize;
    let mut non_usable_default_edges = 0usize;
    let mut cross_grade_upward_default_edges = 0usize;
    let mut undirected_cross_grade_leaks = 0usize;
    let mut concept_firewall_violations = 0usize;
    let mut boilerplate_reject_edges = 0usize;

    let mut stale_edge_qids = Vec::new();
    let mut non_usable_default_qids = Vec::new();
    let mut cross_grade_qids = Vec::new();
    let mut undirected_cross_grade_qids = Vec::new();
    let mut concept_fw_qids = Vec::new();
    let mut invalid_scope_qids = Vec::new();

    let mut has_default_edge: HashSet<i64> = HashSet::new();
    let mut has_any_edge: HashSet<i64> = HashSet::new();
    let mut dir_edge_map: HashMap<(i64, String, i64, String), (String, bool)> = HashMap::new();

    // Part-level graphs for transitivity & dominating-prototype stats.
    let mut eq_adj: HashMap<PartNode, BTreeSet<PartNode>> = HashMap::new();
    let mut var_adj: HashMap<PartNode, BTreeSet<PartNode>> = HashMap::new();
    let mut default_adj: HashMap<PartNode, BTreeSet<PartNode>> = HashMap::new();
    let mut reject_pairs: HashSet<(PartNode, PartNode)> = HashSet::new();

    for (sid, tid, e) in &raw_edges {
        if !edge_endpoints_valid(e, *sid, *tid, &profiles) {
            let binding_fresh = fresh_bindings
                .get(sid)
                .is_some_and(|(d, h)| d == &e.source_digest && h == &e.source_asset_hashes)
                && fresh_bindings
                    .get(tid)
                    .is_some_and(|(d, h)| d == &e.target_digest && h == &e.target_asset_hashes);
            if binding_fresh && (quarantined.contains(sid) || quarantined.contains(tid)) {
                if matches!(e.tier.as_str(), "equivalent" | "variant") {
                    non_usable_default_edges += 1;
                    non_usable_default_qids.push(*sid);
                } else {
                    // Valid non-default edge (`related`/`reject`) bound to a quarantined question is fresh, not stale.
                    active_edges += 1;
                    if let Some(slot) = by_tier.get_mut(e.tier.as_str()) {
                        *slot += 1;
                    }
                    if e.directed {
                        directed_count += 1;
                    }
                }
            } else {
                stale_binding_edges += 1;
                stale_edge_qids.push(*sid);
            }
            continue;
        }
        active_edges += 1;
        if let Some(slot) = by_tier.get_mut(e.tier.as_str()) {
            *slot += 1;
        }
        if e.directed {
            directed_count += 1;
        }
        has_any_edge.insert(*sid);
        if !e.directed {
            has_any_edge.insert(*tid);
        }
        dir_edge_map.insert(
            (*sid, e.source_scope.clone(), *tid, e.target_scope.clone()),
            (e.tier.clone(), e.directed),
        );

        let sp = &profiles[sid];
        let tp = &profiles[tid];
        let s_exact = sp.parts.iter().find(|p| p.scope == e.source_scope);
        let t_exact = tp.parts.iter().find(|p| p.scope == e.target_scope);
        let both_whole_multi = e.source_scope == "整题"
            && e.target_scope == "整题"
            && sp.parts.len() > 1
            && tp.parts.len() > 1;
        if (s_exact.is_none() || t_exact.is_none()) && !both_whole_multi {
            invalid_scope_edges += 1;
            invalid_scope_qids.push(*sid);
        }

        let s_part = resolve_part_scope(sp, &e.source_scope);
        let t_part = resolve_part_scope(tp, &e.target_scope);
        if matches!(e.tier.as_str(), "equivalent" | "variant") {
            has_default_edge.insert(*sid);
            if !e.directed {
                has_default_edge.insert(*tid);
            }
            let s_nodes = s_part
                .map(|p| features::effective_curriculum_nodes(p, sp))
                .unwrap_or(&sp.curriculum_nodes);
            let t_nodes = t_part
                .map(|p| features::effective_curriculum_nodes(p, tp))
                .unwrap_or(&tp.curriculum_nodes);
            if cidx.forward_grade_violation(s_nodes, t_nodes) {
                cross_grade_upward_default_edges += 1;
                cross_grade_qids.push(*sid);
            } else if !e.directed && cidx.forward_grade_violation(t_nodes, s_nodes) {
                undirected_cross_grade_leaks += 1;
                undirected_cross_grade_qids.push(*sid);
            }
            if let (Some(px), Some(py)) = (s_part, t_part) {
                if models::concept_firewall_blocks(&e.tier, &px.goal, &py.goal) {
                    concept_firewall_violations += 1;
                    concept_fw_qids.push(*sid);
                }
            }
        }
        if e.tier == "reject"
            && e.reason_zh
                .contains("当前题对没有足够一致的核心构造或任务，暂不配练")
        {
            boilerplate_reject_edges += 1;
        }

        if let (Some(px), Some(py)) = (s_part, t_part) {
            let u = PartNode {
                qid: *sid,
                scope: px.scope.clone(),
            };
            let v = PartNode {
                qid: *tid,
                scope: py.scope.clone(),
            };
            if u.qid != v.qid {
                match e.tier.as_str() {
                    "equivalent" => {
                        eq_adj.entry(u.clone()).or_default().insert(v.clone());
                        default_adj.entry(u.clone()).or_default().insert(v.clone());
                        if !e.directed {
                            eq_adj.entry(v.clone()).or_default().insert(u.clone());
                            default_adj.entry(v.clone()).or_default().insert(u.clone());
                        }
                    }
                    "variant" => {
                        var_adj.entry(u.clone()).or_default().insert(v.clone());
                        default_adj.entry(u.clone()).or_default().insert(v.clone());
                        if !e.directed {
                            var_adj.entry(v.clone()).or_default().insert(u.clone());
                            default_adj.entry(v.clone()).or_default().insert(u.clone());
                        }
                    }
                    "reject" => {
                        reject_pairs.insert(canonical_pair(u, v));
                    }
                    _ => {}
                }
            }
        }
    }

    // Symmetry counts among undirected active edges.
    let mut unidirectional_edges = 0usize;
    let mut mutual_same_tier = 0usize;
    let mut mutual_tier_mismatch = 0usize;
    for ((sid, ss, tid, ts), (tier, directed)) in &dir_edge_map {
        if *directed {
            continue;
        }
        if let Some((rev_tier, _)) = dir_edge_map.get(&(*tid, ts.clone(), *sid, ss.clone())) {
            if (*sid, ss.as_str()) < (*tid, ts.as_str()) {
                if rev_tier == tier {
                    mutual_same_tier += 1;
                } else {
                    mutual_tier_mismatch += 1;
                }
            }
        } else {
            unidirectional_edges += 1;
        }
    }

    // Transitivity checks on part-level eq & variant graphs.
    let mut eq_eq_violations_set: HashSet<(PartNode, PartNode)> = HashSet::new();
    let mut eq_eq_missing_set: HashSet<(PartNode, PartNode)> = HashSet::new();
    let mut eq_var_reject_set: HashSet<(PartNode, PartNode)> = HashSet::new();
    let mut eq_var_conflict_qids = Vec::new();
    for (b, eq_nbrs) in &eq_adj {
        let eq_vec: Vec<&PartNode> = eq_nbrs.iter().collect();
        for i in 0..eq_vec.len() {
            for j in (i + 1)..eq_vec.len() {
                let a = eq_vec[i];
                let c = eq_vec[j];
                if a.qid == c.qid {
                    continue;
                }
                let pair = canonical_pair(a.clone(), c.clone());
                if reject_pairs.contains(&pair) {
                    eq_eq_violations_set.insert(pair);
                } else if !eq_adj.get(a).is_some_and(|s| s.contains(c)) {
                    eq_eq_missing_set.insert(pair);
                }
            }
        }
        if let Some(var_nbrs) = var_adj.get(b) {
            for a in eq_nbrs {
                for c in var_nbrs {
                    if a.qid == c.qid {
                        continue;
                    }
                    let pair = canonical_pair(a.clone(), c.clone());
                    if reject_pairs.contains(&pair) && eq_var_reject_set.insert(pair) {
                        eq_var_conflict_qids.push(a.qid);
                    }
                }
            }
        }
    }

    // Default-graph connected components + greedy dominating-set prototypes.
    let mut visited_def: HashSet<PartNode> = HashSet::new();
    let mut default_components = 0usize;
    let mut default_max_component_size = 0usize;
    for node in &all_part_nodes {
        if !visited_def.insert(node.clone()) {
            continue;
        }
        default_components += 1;
        let mut stack = vec![node.clone()];
        let mut size = 0usize;
        while let Some(cur) = stack.pop() {
            size += 1;
            if let Some(nbrs) = default_adj.get(&cur) {
                for nxt in nbrs {
                    if all_part_nodes.contains(nxt) && visited_def.insert(nxt.clone()) {
                        stack.push(nxt.clone());
                    }
                }
            }
        }
        default_max_component_size = default_max_component_size.max(size);
    }

    // Greedy dominating set over default_adj (equivalent | variant).
    let mut uncovered: BTreeSet<PartNode> = all_part_nodes.clone();
    let mut dominating_prototypes = 0usize;
    while !uncovered.is_empty() {
        // Pick node covering the most uncovered nodes (deterministic tie-break by PartNode order).
        let best = uncovered
            .iter()
            .max_by(|a, b| {
                let cov = |n: &PartNode| {
                    1 + default_adj
                        .get(n)
                        .map(|nbrs| nbrs.iter().filter(|x| uncovered.contains(*x)).count())
                        .unwrap_or(0)
                };
                cov(a).cmp(&cov(b)).then_with(|| b.cmp(a))
            })
            .cloned()
            .unwrap();
        dominating_prototypes += 1;
        uncovered.remove(&best);
        if let Some(nbrs) = default_adj.get(&best) {
            for x in nbrs {
                uncovered.remove(x);
            }
        }
    }

    let eq_components = build.clusters.len();
    let eq_non_singleton_parts: usize = build
        .clusters
        .iter()
        .filter(|c| c.members.len() > 1)
        .map(|c| c.members.len())
        .sum();
    let compression_ratio = if total_parts == 0 {
        0.0
    } else {
        ((1.0 - (dominating_prototypes as f64 / total_parts as f64)) * 10000.0).round() / 10000.0
    };

    // Attribution concentration metrics.
    let mut model_list: Vec<(String, usize)> = model_counts.into_iter().collect();
    model_list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let top4_parts: usize = model_list.iter().take(4).map(|(_, c)| *c).sum();
    let top4_share = if total_parts == 0 {
        0.0
    } else {
        ((top4_parts as f64 / total_parts as f64) * 10000.0).round() / 10000.0
    };
    let max_model_bucket = model_list
        .first()
        .map(|(id, c)| json!({"model_id": id, "parts": c}))
        .unwrap_or_else(|| json!({"model_id": "", "parts": 0}));

    let zero_default_usable_questions = profiles
        .keys()
        .filter(|id| !has_default_edge.contains(id))
        .count();
    let zero_edge_usable_questions = profiles
        .keys()
        .filter(|id| !has_any_edge.contains(id))
        .count();

    let mut violations: Vec<Value> = Vec::new();
    let mut push_violation = |code: &str, severity: &str, count: usize, samples: &[i64]| {
        if count > 0 {
            let mut s: Vec<i64> = samples.to_vec();
            s.sort_unstable();
            s.dedup();
            s.truncate(20);
            violations.push(json!({
                "code": code,
                "severity": severity,
                "count": count,
                "sample_ids": s,
            }));
        }
    };

    push_violation("non_usable_default_edges", "error", non_usable_default_edges, &non_usable_default_qids);
    push_violation("concept_firewall_violations", "error", concept_firewall_violations, &concept_fw_qids);
    push_violation("cross_grade_upward_default_edges", "error", cross_grade_upward_default_edges, &cross_grade_qids);
    push_violation("part_eq_var_reject_conflicts", "error", eq_var_reject_set.len(), &eq_var_conflict_qids);
    push_violation("disallowed_goal_parts", "error", disallowed_goal_parts, &disallowed_goal_qids);
    push_violation("stale_binding_edges", "error", stale_binding_edges, &stale_edge_qids);

    push_violation("undirected_cross_grade_leaks", "warn", undirected_cross_grade_leaks, &undirected_cross_grade_qids);
    push_violation("invalid_scope_edges", "warn", invalid_scope_edges, &invalid_scope_qids);
    push_violation("boilerplate_reject_edges", "warn", boilerplate_reject_edges, &[]);
    push_violation("mutual_tier_mismatch", "warn", mutual_tier_mismatch, &[]);
    push_violation("part_eq_eq_violations", "warn", eq_eq_violations_set.len(), &[]);
    push_violation("empty_curriculum_nodes_questions", "warn", empty_curriculum_ids.len(), &empty_curriculum_ids);
    push_violation("legacy_model_id_parts", "warn", legacy_model_id_parts, &legacy_model_qids);
    push_violation("composite_unassigned_parts", "warn", composite_unassigned_parts, &[]);
    push_violation("zero_default_usable_questions", "warn", zero_default_usable_questions, &[]);

    let has_error = violations.iter().any(|v| v["severity"] == "error");
    let has_warn = violations.iter().any(|v| v["severity"] == "warn");
    let exit_status = if has_error {
        "fail"
    } else if has_warn {
        "warn"
    } else {
        "pass"
    };

    Ok(json!({
        "format": "math-bank-graph-audit",
        "version": 1,
        "exit_status": exit_status,
        "summary": {
            "questions": total_questions,
            "usable_profiles": usable_count,
            "needs_review_profiles": needs_review_count,
            "abstained_profiles": abstained_count,
            "stale_profiles": stale_count,
            "total_parts": total_parts,
            "active_edges": active_edges,
            "stale_binding_edges": stale_binding_edges,
            "part_clusters": default_components,
            "part_prototypes": dominating_prototypes,
        },
        "attribution": {
            "top4_share": top4_share,
            "max_model_bucket": max_model_bucket,
            "composite_unassigned_parts": composite_unassigned_parts,
            "empty_curriculum_nodes_questions": empty_curriculum_ids.len(),
            "profile_vs_table_curriculum_diffs": profile_vs_table_diffs,
            "disallowed_goal_parts": disallowed_goal_parts,
            "legacy_model_id_parts": legacy_model_id_parts,
        },
        "edges": {
            "by_tier": by_tier,
            "directed_count": directed_count,
            "zero_default_usable_questions": zero_default_usable_questions,
            "zero_edge_usable_questions": zero_edge_usable_questions,
            "invalid_scope_edges": invalid_scope_edges,
            "non_usable_default_edges": non_usable_default_edges,
            "cross_grade_upward_default_edges": cross_grade_upward_default_edges,
            "undirected_cross_grade_leaks": undirected_cross_grade_leaks,
            "concept_firewall_violations": concept_firewall_violations,
            "boilerplate_reject_edges": boilerplate_reject_edges,
        },
        "symmetry": {
            "unidirectional_edges": unidirectional_edges,
            "mutual_same_tier": mutual_same_tier,
            "mutual_tier_mismatch": mutual_tier_mismatch,
        },
        "transitivity": {
            "part_eq_eq_violations": eq_eq_violations_set.len(),
            "part_eq_eq_missing": eq_eq_missing_set.len(),
            "part_eq_var_reject_conflicts": eq_var_reject_set.len(),
        },
        "clusters": {
            "granularity": "part",
            "eq_components": eq_components,
            "eq_non_singleton_parts": eq_non_singleton_parts,
            "default_components": default_components,
            "default_max_component_size": default_max_component_size,
            "dominating_prototypes": dominating_prototypes,
            "compression_ratio": compression_ratio,
            "internal_conflict_clusters": 0,
            "blocked_merges_by_guardrails": build.blocked_merges,
            "quotient_edges": build.quotient_edges.len(),
        },
        "violations": violations,
    }))
}

/// Expose `Workspace::retrieval_audit_graph` for CLI and tests.
impl crate::Workspace {
    pub fn retrieval_audit_graph(&self) -> Result<Value, CoreError> {
        let db = self.connection()?;
        audit_graph(&db)
    }
}
