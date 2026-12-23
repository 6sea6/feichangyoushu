//! Multi-view bounded candidate recall, part-level cluster prototype collapsing,
//! and 3-tier routing (`auto_skip | auto_inherit | needs_llm_judge`).
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct CandidateOptions {
    pub top_k: usize,
    pub cluster_aware: bool,
    pub exclude_judged: bool,
    pub per_part: bool,
}

impl Default for CandidateOptions {
    fn default() -> Self {
        Self {
            top_k: 12,
            cluster_aware: false,
            exclude_judged: false,
            per_part: false,
        }
    }
}

impl CandidateOptions {
    pub fn is_enhanced(self) -> bool {
        self.cluster_aware || self.exclude_judged || self.per_part
    }
}

struct PartVec {
    scope: String,
    model_id: String,
    family_id: String,
    auto_pair_policy: String,
    secondary_models: BTreeSet<String>,
    goal: String,
    task_kind: String,
    taxonomy_intents: BTreeSet<String>,
    technique_tags: BTreeSet<String>,
    effective_nodes: Vec<String>,
}

struct DocEntry {
    source_key: String,
    domain: String,
    lex_tokens: BTreeMap<String, f64>,
    lex_len: f64,
    ast_motifs: BTreeMap<String, f64>,
    geom_feats: BTreeSet<String>,
    parts: Vec<PartVec>,
    card: Value,
}

fn resolve_solution_html(
    db: &Connection,
    q: &Value,
    p: &Profile,
) -> Result<Option<String>, CoreError> {
    let draft = read::<StoredDraft>(db, "solution_drafts", &p.source_key)?;
    let official = q["answer_html"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let official_matches = official.is_some() && answer_digest(q) == p.answer_digest;

    if let Some(d) = draft {
        if d.state == "pending" {
            if d.profile_revision == p.profile_revision && d.content_digest == p.content_digest {
                return Ok(Some(d.draft.html));
            }
            // Preserve invariant: an older/mismatched pending draft without a bound official answer
            // must NOT supply recall text for a newer profile.
            if official_matches {
                return Ok(official.map(str::to_owned));
            }
            return Ok(None);
        }
        if d.state == "adopted" && d.content_digest == p.content_digest {
            return Ok(Some(official.unwrap_or(&d.draft.html).to_owned()));
        }
        // Draft rejected/stale/blocked: still retain recall if a verified official answer exists
        // or if this is a lean V3 quality_version==2 profile.
        if official_matches {
            return Ok(official.map(str::to_owned));
        }
        if p.semantic_version >= 3 && p.quality_version >= 2 {
            return Ok(Some(String::new()));
        }
        return Ok(None);
    }

    if official_matches {
        return Ok(official.map(str::to_owned));
    }
    if p.semantic_version >= 3 && p.quality_version >= 2 {
        return Ok(Some(String::new()));
    }
    Ok(None)
}

fn round4(x: f64) -> f64 {
    (x.clamp(0.0, 1.0) * 10000.0).round() / 10000.0
}

fn part_vec(part: &Part, profile: &Profile) -> PartVec {
    let resolved = part.model_id.as_deref().and_then(models::get);
    let model_id = resolved
        .map(|m| m.id.clone())
        .unwrap_or_else(|| {
            part.model_id
                .clone()
                .unwrap_or_else(|| "composite_unassigned".into())
        });
    let family_id = resolved.map(|m| m.family_id.clone()).unwrap_or_default();
    let auto_pair_policy = resolved
        .map(|m| m.auto_pair_policy.clone())
        .unwrap_or_else(|| "never".into());
    let task_kind = resolved
        .map(|m| models::effective_task_kind(part, m).to_owned())
        .unwrap_or_else(|| {
            if features::is_concept_goal(&part.goal) {
                "concept".into()
            } else {
                "procedural".into()
            }
        });
    let secondary_models: BTreeSet<String> = part
        .secondary_models
        .iter()
        .filter_map(|id| models::get(id).map(|m| m.id.clone()))
        .filter(|id| id != "composite_unassigned")
        .collect();
    let taxonomy_intents: BTreeSet<String> = match &part.taxonomy_intents {
        Some(v) => v.iter().cloned().collect(),
        None => resolved
            .map(|m| m.default_taxonomy_intents.iter().cloned().collect())
            .unwrap_or_default(),
    };
    let technique_tags: BTreeSet<String> = part.technique_tags.iter().cloned().collect();
    let effective_nodes = features::effective_curriculum_nodes(part, profile).to_vec();
    PartVec {
        scope: part.scope.clone(),
        model_id,
        family_id,
        auto_pair_policy,
        secondary_models,
        goal: features::canonical_goal(&part.goal).to_owned(),
        task_kind,
        taxonomy_intents,
        technique_tags,
        effective_nodes,
    }
}

struct FiveView {
    total: f64,
    lexical: f64,
    math_ast: f64,
    geometry: f64,
    curriculum: f64,
    semantic: f64,
    same_primary: bool,
    same_family: bool,
    secondary_overlap: bool,
    same_goal: bool,
}

fn score_part_pair(
    sa: &DocEntry,
    pa: &PartVec,
    sb: &DocEntry,
    pb: &PartVec,
    bm25_raw: f64,
    ast_idf: &HashMap<String, f64>,
    cidx: &features::CurriculumIndex,
) -> FiveView {
    let lexical = if bm25_raw <= 0.0 {
        0.0
    } else {
        (bm25_raw / (bm25_raw + 12.0)).clamp(0.0, 1.0)
    };
    let math_ast = features::weighted_cosine(&sa.ast_motifs, &sb.ast_motifs, ast_idf);
    let geom_mode = sa.domain == "geometry"
        || sb.domain == "geometry"
        || sa.domain == "mixed"
        || sb.domain == "mixed";
    let geometry = if geom_mode {
        features::jaccard(&sa.geom_feats, &sb.geom_feats)
    } else {
        0.0
    };
    let curriculum = cidx.similarity(&pa.effective_nodes, &pb.effective_nodes);

    let same_primary = pa.model_id == pb.model_id && pa.model_id != "composite_unassigned";
    let same_family =
        !same_primary && !pa.family_id.is_empty() && pa.family_id == pb.family_id && pa.family_id != "unassigned";
    let secondary_overlap = !same_primary
        && ((pa.model_id != "composite_unassigned" && pb.secondary_models.contains(&pa.model_id))
            || (pb.model_id != "composite_unassigned" && pa.secondary_models.contains(&pb.model_id))
            || !pa.secondary_models.is_disjoint(&pb.secondary_models));
    let goal_sim = features::goal_similarity(&pa.goal, &pb.goal);
    let same_goal = goal_sim >= 0.85;
    let tag_jac = features::jaccard(&pa.technique_tags, &pb.technique_tags);
    let intent_jac = features::jaccard(&pa.taxonomy_intents, &pb.taxonomy_intents);

    let mut semantic = 0.0;
    if same_primary {
        semantic += 0.55;
    } else {
        if same_family {
            semantic += 0.18;
        }
        if secondary_overlap {
            semantic += 0.18;
        }
    }
    semantic += 0.20 * goal_sim + 0.15 * tag_jac + 0.10 * intent_jac;
    semantic = semantic.clamp(0.0, 1.0);

    let total = if geom_mode {
        0.38 * semantic + 0.18 * lexical + 0.14 * math_ast + 0.15 * geometry + 0.15 * curriculum
    } else {
        0.42 * semantic + 0.22 * lexical + 0.21 * math_ast + 0.15 * curriculum
    }
    .clamp(0.0, 1.0);

    FiveView {
        total,
        lexical,
        math_ast,
        geometry,
        curriculum,
        semantic,
        same_primary,
        same_family,
        secondary_overlap,
        same_goal,
    }
}

impl Workspace {
    pub fn retrieval_candidates(&self, ids: &[i64], top_k: usize) -> Result<Value, CoreError> {
        self.retrieval_candidates_v2(
            ids,
            CandidateOptions {
                top_k,
                ..Default::default()
            },
        )
    }

    pub fn retrieval_candidates_v2(
        &self,
        ids: &[i64],
        opts: CandidateOptions,
    ) -> Result<Value, CoreError> {
        if !(1..=100).contains(&opts.top_k) {
            return Err(invalid("top-k须在1至100之间"));
        }
        let db = self.connection()?;
        let (profiles, _) = read_profiles(&db)?;
        let assets = self.config().assets_path();

        // Preload cached question_features & question_geometry when available.
        let mut stored_features: HashMap<i64, features::QuestionFeatures> = HashMap::new();
        if crate::curriculum::exists(&db, "question_features")? {
            let mut stmt = db.prepare("SELECT question_id, payload FROM question_features")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let qid: i64 = row.get(0)?;
                let raw: String = row.get(1)?;
                if let Ok(f) = serde_json::from_str::<features::QuestionFeatures>(&raw) {
                    stored_features.insert(qid, f);
                }
            }
        }
        let mut stored_geom: HashMap<i64, BTreeSet<String>> = HashMap::new();
        if crate::curriculum::exists(&db, "question_geometry")? {
            let mut stmt = db.prepare("SELECT question_id, payload FROM question_geometry")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let qid: i64 = row.get(0)?;
                let raw: String = row.get(1)?;
                if let Ok(gp) = serde_json::from_str::<crate::geometry_evidence::Profile>(&raw) {
                    let feats: BTreeSet<String> = gp
                        .parts
                        .into_iter()
                        .flat_map(|pt| pt.features.into_iter())
                        .collect();
                    stored_geom.insert(qid, feats);
                }
            }
        }

        let mut docs: BTreeMap<i64, DocEntry> = BTreeMap::new();
        for (&id, p) in &profiles {
            let q = question_record(&db, id)?;
            let Some(sol_html) = resolve_solution_html(&db, &q, p)? else {
                continue;
            };
            let stem_text = semantic_text(&quality::source_html(&q));
            let solution_text = if sol_html.is_empty() {
                String::new()
            } else {
                semantic_text(&sol_html)
            };

            let qf = stored_features
                .remove(&id)
                .unwrap_or_else(|| features::extract_question_features(&q));
            let mut ast_motifs = qf.ast_motifs;
            if !sol_html.is_empty() {
                let (sol_motifs, _, _, _) = features::extract_math_motifs(&sol_html);
                for (k, v) in sol_motifs {
                    *ast_motifs.entry(k).or_insert(0.0) += 0.5 * v;
                }
            }

            let mut recall_text = String::with_capacity(stem_text.len() + solution_text.len() + 128);
            recall_text.push_str(&solution_text);
            for part in &p.parts {
                if !part.solution_summary.is_empty() {
                    recall_text.push(' ');
                    recall_text.push_str(&part.solution_summary);
                }
            }
            let mut lex_tokens = features::clean_tokens(&recall_text);
            // Blend stem tokens at 0.6 weight so stem phrasing + solution terminology both match cleanly.
            for (k, v) in qf.stem_tokens {
                *lex_tokens.entry(k).or_insert(0.0) += 0.6 * v;
            }
            let lex_len: f64 = lex_tokens.values().sum();
            let geom_feats = stored_geom.remove(&id).unwrap_or_default();

            let parts: Vec<PartVec> = if p.parts.is_empty() {
                vec![PartVec {
                    scope: "整题".into(),
                    model_id: "composite_unassigned".into(),
                    family_id: String::new(),
                    auto_pair_policy: "never".into(),
                    secondary_models: BTreeSet::new(),
                    goal: "unknown".into(),
                    task_kind: "mixed".into(),
                    taxonomy_intents: BTreeSet::new(),
                    technique_tags: BTreeSet::new(),
                    effective_nodes: p.curriculum_nodes.clone(),
                }]
            } else {
                p.parts.iter().map(|pt| part_vec(pt, p)).collect()
            };

            let dom = domain(p).to_owned();
            let card = json!({
                "id": id,
                "source_key": p.source_key,
                "content_digest": p.content_digest,
                "asset_hashes": p.asset_hashes,
                "stem_text": stem_text,
                "solution_text": solution_text,
                "approved_images": p.asset_hashes.keys().map(|n| assets.join(n.trim_start_matches("/assets/")).to_string_lossy().to_string()).collect::<Vec<_>>(),
                "domain": dom,
                "curriculum_nodes": p.curriculum_nodes,
                "parts": p.parts.iter().map(|x| json!({
                    "scope": x.scope,
                    "goal": x.goal,
                    "model_id": x.model_id,
                    "secondary_models": x.secondary_models,
                    "solution_summary": x.solution_summary,
                    "taxonomy_intents": x.taxonomy_intents,
                    "technique_tags": x.technique_tags,
                    "part_curriculum_nodes": x.part_curriculum_nodes,
                })).collect::<Vec<_>>(),
            });

            docs.insert(
                id,
                DocEntry {
                    source_key: p.source_key.clone(),
                    domain: dom,
                    lex_tokens,
                    lex_len,
                    ast_motifs,
                    geom_feats,
                    parts,
                    card,
                },
            );
        }

        // Inverted indices for BM25 lexical, Math-AST IDF, model buckets, and family buckets.
        let n = docs.len() as f64;
        let mut postings: HashMap<String, Vec<(i64, f64)>> = HashMap::new();
        let mut ast_df: HashMap<String, usize> = HashMap::new();
        let mut model_buckets: HashMap<String, Vec<i64>> = HashMap::new();
        let mut family_buckets: HashMap<String, Vec<i64>> = HashMap::new();
        let mut total_len = 0.0;

        for (&id, doc) in &docs {
            total_len += doc.lex_len;
            for (w, &tf) in &doc.lex_tokens {
                postings.entry(w.clone()).or_default().push((id, tf));
            }
            for m in doc.ast_motifs.keys() {
                *ast_df.entry(m.clone()).or_default() += 1;
            }
            let mut seen_m = HashSet::new();
            let mut seen_f = HashSet::new();
            for pt in &doc.parts {
                if pt.model_id != "composite_unassigned" && seen_m.insert(pt.model_id.clone()) {
                    model_buckets.entry(pt.model_id.clone()).or_default().push(id);
                }
                for sec in &pt.secondary_models {
                    if seen_m.insert(sec.clone()) {
                        model_buckets.entry(sec.clone()).or_default().push(id);
                    }
                }
                if !pt.family_id.is_empty()
                    && pt.family_id != "unassigned"
                    && seen_f.insert(pt.family_id.clone())
                {
                    family_buckets.entry(pt.family_id.clone()).or_default().push(id);
                }
            }
        }
        let avg_len = (total_len / n.max(1.0)).max(1.0);
        let ast_idf: HashMap<String, f64> = ast_df
            .into_iter()
            .map(|(k, df)| {
                let idf = (1.0 + (n - df as f64 + 0.5) / (df as f64 + 0.5)).ln().max(0.1);
                (k, idf)
            })
            .collect();

        // Build cluster structure & symmetry-aware judged edge index when enhanced mode is active.
        let cidx = features::curriculum_index();
        let selected: Vec<i64> = if ids.is_empty() {
            docs.keys().copied().collect()
        } else {
            ids.to_vec()
        };

        if !opts.is_enhanced() {
            // Backward-compatible V1 output schema powered by upgraded bounded 5-view scorer.
            let mut sources = Vec::new();
            for id in selected {
                let Some(src) = docs.get(&id) else { continue; };
                let mut bm25_map: HashMap<i64, f64> = HashMap::new();
                for w in src.lex_tokens.keys() {
                    let Some(hits) = postings.get(w) else { continue; };
                    let idf = (1.0 + (n - hits.len() as f64 + 0.5) / (hits.len() as f64 + 0.5)).ln();
                    for &(other, tf) in hits {
                        if other != id && features::domains_compatible(&src.domain, &docs[&other].domain) {
                            *bm25_map.entry(other).or_default() +=
                                idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * docs[&other].lex_len / avg_len));
                        }
                    }
                }
                for pt in &src.parts {
                    if let Some(list) = model_buckets.get(&pt.model_id) {
                        for &other in list {
                            if other != id && features::domains_compatible(&src.domain, &docs[&other].domain) {
                                bm25_map.entry(other).or_default();
                            }
                        }
                    }
                    for sec in &pt.secondary_models {
                        if let Some(list) = model_buckets.get(sec) {
                            for &other in list {
                                if other != id && features::domains_compatible(&src.domain, &docs[&other].domain) {
                                    bm25_map.entry(other).or_default();
                                }
                            }
                        }
                    }
                }

                let mut ranked = std::collections::BinaryHeap::new();
                for (other, bm25_raw) in bm25_map {
                    let tgt = &docs[&other];
                    let mut best_view: Option<FiveView> = None;
                    for pa in &src.parts {
                        for pb in &tgt.parts {
                            let fv = score_part_pair(src, pa, tgt, pb, bm25_raw, &ast_idf, cidx);
                            if best_view.as_ref().is_none_or(|b| fv.total > b.total) {
                                best_view = Some(fv);
                            }
                        }
                    }
                    let Some(fv) = best_view else { continue; };
                    if fv.lexical == 0.0 && !fv.same_primary && !fv.secondary_overlap && fv.math_ast == 0.0 {
                        continue;
                    }
                    let mut signals = Vec::new();
                    if fv.same_primary || fv.secondary_overlap {
                        signals.push("模型交集");
                    }
                    if fv.same_goal {
                        signals.push("目标相同");
                    }
                    if fv.curriculum >= 0.65 {
                        signals.push("教材节点相同");
                    }
                    if fv.lexical > 0.0 || fv.math_ast > 0.0 {
                        signals.push("解析BM25");
                    }
                    if fv.math_ast >= 0.35 {
                        signals.push("公式结构");
                    }
                    let score = round4(fv.total);
                    ranked.push((std::cmp::Reverse(score.to_bits()), other, signals));
                    if ranked.len() > opts.top_k {
                        ranked.pop();
                    }
                }

                sources.push(json!({
                    "id": id,
                    "candidates": ranked
                        .into_sorted_vec()
                        .into_iter()
                        .map(|(std::cmp::Reverse(bits), cid, signals)| json!({
                            "id": cid,
                            "score": f64::from_bits(bits),
                            "signals": signals,
                        }))
                        .collect::<Vec<_>>(),
                }));
            }
            return Ok(json!({
                "format": "math-bank-candidates",
                "version": 1,
                "top_k": opts.top_k,
                "judgement_required": true,
                "documents": docs.values().map(|d| &d.card).collect::<Vec<_>>(),
                "sources": sources,
            }));
        }

        // Enhanced V2 mode (`--cluster-aware`, `--exclude-judged`, `--per-part`).
        let cluster_build = clusters::compute_with_profiles(&db, &profiles)?;
        let cluster_by_id: HashMap<&str, &clusters::ClusterInfo> = cluster_build
            .clusters
            .iter()
            .map(|c| (c.cluster_id.as_str(), c))
            .collect();
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum QuotientStatus {
            Related,
            Positive,
            Reject,
            Conflict,
        }
        fn merge_q<'a>(
            map: &mut HashMap<(&'a str, &'a str), QuotientStatus>,
            k: (&'a str, &'a str),
            next: QuotientStatus,
        ) {
            let entry = map.entry(k).or_insert(QuotientStatus::Related);
            let rank = |s: QuotientStatus| match s {
                QuotientStatus::Related => 0,
                QuotientStatus::Positive => 1,
                QuotientStatus::Reject => 2,
                QuotientStatus::Conflict => 3,
            };
            if rank(next) > rank(*entry) {
                *entry = next;
            }
        }
        let mut quotient_map: HashMap<(&str, &str), QuotientStatus> = HashMap::new();
        for qe in &cluster_build.quotient_edges {
            let status = if qe.conflict_count > 0 {
                QuotientStatus::Conflict
            } else if qe.tier == "reject" {
                QuotientStatus::Reject
            } else if matches!(qe.tier.as_str(), "equivalent" | "variant") {
                QuotientStatus::Positive
            } else {
                QuotientStatus::Related
            };
            merge_q(&mut quotient_map, (qe.src_cluster.as_str(), qe.dst_cluster.as_str()), status);
            if !qe.directed {
                merge_q(&mut quotient_map, (qe.dst_cluster.as_str(), qe.src_cluster.as_str()), status);
            }
        }

        // Symmetry-aware active judged edges map: ((qid_a, scope_a), (qid_b, scope_b)) -> tier
        let mut judged_parts: HashMap<(i64, String, i64, String), String> = HashMap::new();
        for (sid, tid, e) in edges::all_resolved_edges(&db)? {
            let Some(sp) = profiles.get(&sid) else { continue; };
            let Some(tp) = profiles.get(&tid) else { continue; };
            if sp.content_digest != e.source_digest
                || sp.asset_hashes != e.source_asset_hashes
                || tp.content_digest != e.target_digest
                || tp.asset_hashes != e.target_asset_hashes
            {
                continue;
            }
            let s_scope = clusters::resolve_part_scope(sp, &e.source_scope)
                .map(|p| p.scope.clone())
                .unwrap_or_else(|| e.source_scope.clone());
            let t_scope = clusters::resolve_part_scope(tp, &e.target_scope)
                .map(|p| p.scope.clone())
                .unwrap_or_else(|| e.target_scope.clone());
            judged_parts.insert((sid, s_scope.clone(), tid, t_scope.clone()), e.tier.clone());
            if !e.directed {
                judged_parts
                    .entry((tid, t_scope, sid, s_scope))
                    .or_insert(e.tier);
            }
        }

        let mut emitted_clusters: BTreeMap<String, Value> = BTreeMap::new();
        let mut sources = Vec::new();

        for id in selected {
            let Some(src) = docs.get(&id) else { continue; };
            // Gather candidate pool via lexical postings + model buckets + family buckets.
            let mut bm25_map: HashMap<i64, f64> = HashMap::new();
            for w in src.lex_tokens.keys() {
                let Some(hits) = postings.get(w) else { continue; };
                let idf = (1.0 + (n - hits.len() as f64 + 0.5) / (hits.len() as f64 + 0.5)).ln();
                for &(other, tf) in hits {
                    if other != id && features::domains_compatible(&src.domain, &docs[&other].domain) {
                        *bm25_map.entry(other).or_default() +=
                            idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * docs[&other].lex_len / avg_len));
                    }
                }
            }
            for pt in &src.parts {
                if let Some(list) = model_buckets.get(&pt.model_id) {
                    for &other in list {
                        if other != id && features::domains_compatible(&src.domain, &docs[&other].domain) {
                            bm25_map.entry(other).or_default();
                        }
                    }
                }
                for sec in &pt.secondary_models {
                    if let Some(list) = model_buckets.get(sec) {
                        for &other in list {
                            if other != id && features::domains_compatible(&src.domain, &docs[&other].domain) {
                                bm25_map.entry(other).or_default();
                            }
                        }
                    }
                }
                if let Some(list) = family_buckets.get(&pt.family_id) {
                    for &other in list {
                        if other != id && features::domains_compatible(&src.domain, &docs[&other].domain) {
                            bm25_map.entry(other).or_default();
                        }
                    }
                }
            }

            let mut part_candidates_out = Vec::new();
            let mut q_level_best: HashMap<i64, (f64, Vec<String>)> = HashMap::new();

            for pa in &src.parts {
                let src_node = clusters::PartNode {
                    qid: id,
                    scope: pa.scope.clone(),
                };
                let src_cid = cluster_build.node_to_cluster.get(&src_node).map(String::as_str);

                struct RawCand {
                    target_id: i64,
                    target_scope: String,
                    cluster_id: Option<String>,
                    is_prototype: bool,
                    cluster_size: usize,
                    view: FiveView,
                    already_judged: Option<String>,
                    route: &'static str,
                    route_reason: &'static str,
                    signals: Vec<String>,
                }

                // Score every candidate part; if cluster_aware, collapse to 1 medoid prototype per cluster.
                let mut by_key: HashMap<String, RawCand> = HashMap::new();

                for (&other, &bm25_raw) in &bm25_map {
                    let tgt = &docs[&other];
                    for pb in &tgt.parts {
                        let tgt_node = clusters::PartNode {
                            qid: other,
                            scope: pb.scope.clone(),
                        };
                        let tgt_cid = cluster_build.node_to_cluster.get(&tgt_node).cloned();
                        let clu_info = tgt_cid
                            .as_deref()
                            .and_then(|cid| cluster_by_id.get(cid).copied());

                        // Determine representative target (medoid if cluster_aware and medoid is indexed & != id).
                        let (rep_id, rep_scope, is_proto, clu_size, dedup_key) =
                            if opts.cluster_aware {
                                if let (Some(cid), Some(ci)) = (&tgt_cid, clu_info) {
                                    let use_medoid = ci.medoid.qid != id && docs.contains_key(&ci.medoid.qid);
                                    let (rid, rsc) = if use_medoid {
                                        (ci.medoid.qid, ci.medoid.scope.clone())
                                    } else {
                                        (other, pb.scope.clone())
                                    };
                                    (rid, rsc, true, ci.members.len(), format!("clu:{cid}"))
                                } else {
                                    (other, pb.scope.clone(), true, 1, format!("pt:{other}:{}", pb.scope))
                                }
                            } else {
                                let is_p = clu_info.is_none_or(|ci| ci.medoid == tgt_node);
                                let sz = clu_info.map(|ci| ci.members.len()).unwrap_or(1);
                                (other, pb.scope.clone(), is_p, sz, format!("pt:{other}:{}", pb.scope))
                            };

                        let rep_doc = &docs[&rep_id];
                        let rep_pb = rep_doc
                            .parts
                            .iter()
                            .find(|p| p.scope == rep_scope)
                            .unwrap_or(pb);
                        let rep_bm25 = bm25_map.get(&rep_id).copied().unwrap_or(bm25_raw);
                        let fv = score_part_pair(src, pa, rep_doc, rep_pb, rep_bm25, &ast_idf, cidx);
                        if fv.lexical == 0.0
                            && !fv.same_primary
                            && !fv.same_family
                            && !fv.secondary_overlap
                            && fv.math_ast == 0.0
                        {
                            continue;
                        }

                        // Check if already judged (directly, or any member in cluster if cluster_aware).
                        let mut already_judged = judged_parts
                            .get(&(id, pa.scope.clone(), rep_id, rep_scope.clone()))
                            .cloned();
                        if already_judged.is_none() && opts.cluster_aware {
                            if let Some(ci) = clu_info {
                                for (m, _) in &ci.members {
                                    if let Some(t) = judged_parts.get(&(
                                        id,
                                        pa.scope.clone(),
                                        m.qid,
                                        m.scope.clone(),
                                    )) {
                                        already_judged = Some(t.clone());
                                        break;
                                    }
                                }
                            }
                        }

                        let mut signals = Vec::new();
                        if opts.cluster_aware && clu_size > 1 {
                            signals.push("cluster_proto".into());
                        }
                        if fv.same_primary {
                            signals.push("same_primary_model".into());
                        } else if fv.secondary_overlap {
                            signals.push("secondary_model_overlap".into());
                        } else if fv.same_family {
                            signals.push("same_family".into());
                        }
                        if fv.same_goal {
                            signals.push("same_goal".into());
                        }
                        if fv.curriculum >= 0.95 {
                            signals.push("same_leaf_node".into());
                        } else if fv.curriculum >= 0.60 {
                            signals.push("same_section_node".into());
                        }
                        if fv.math_ast >= 0.50 {
                            signals.push(format!("math_ast:{:.2}", fv.math_ast));
                        }
                        if fv.geometry >= 0.50 {
                            signals.push(format!("geom:{:.2}", fv.geometry));
                        }

                        // 3-tier routing decision.
                        let (route, route_reason) = if already_judged.is_some() {
                            ("auto_skip", "already_judged")
                        } else if models::concept_firewall_blocks("variant", &pa.goal, &rep_pb.goal) {
                            ("auto_skip", "concept_firewall")
                        } else if cidx.forward_grade_violation(&pa.effective_nodes, &rep_pb.effective_nodes) {
                            ("auto_skip", "forward_grade_firewall")
                        } else if src_cid.is_some() && src_cid == tgt_cid.as_deref() {
                            ("auto_inherit", "same_equiv_cluster")
                        } else if let (Some(sc), Some(tc)) = (src_cid, tgt_cid.as_deref()) {
                            match quotient_map.get(&(sc, tc)).copied() {
                                Some(QuotientStatus::Positive) => {
                                    ("auto_inherit", "cluster_quotient_inherit")
                                }
                                Some(QuotientStatus::Reject) => {
                                    ("auto_skip", "cluster_quotient_reject")
                                }
                                _ if fv.same_primary
                                    && fv.same_goal
                                    && pa.auto_pair_policy == "same_signature"
                                    && fv.math_ast >= 0.85
                                    && fv.curriculum >= 0.65
                                    && fv.total >= 0.78 =>
                                {
                                    ("auto_inherit", "same_signature_policy")
                                }
                                _ if fv.total < 0.22 => ("auto_skip", "below_min_score"),
                                _ => ("needs_llm_judge", "top_unjudged_prototype"),
                            }
                        } else if fv.same_primary
                            && fv.same_goal
                            && pa.auto_pair_policy == "same_signature"
                            && fv.math_ast >= 0.85
                            && fv.curriculum >= 0.65
                            && fv.total >= 0.78
                        {
                            ("auto_inherit", "same_signature_policy")
                        } else if fv.total < 0.22 {
                            ("auto_skip", "below_min_score")
                        } else {
                            ("needs_llm_judge", "top_unjudged_prototype")
                        };

                        let cand = RawCand {
                            target_id: rep_id,
                            target_scope: rep_scope,
                            cluster_id: tgt_cid,
                            is_prototype: is_proto,
                            cluster_size: clu_size,
                            view: fv,
                            already_judged,
                            route,
                            route_reason,
                            signals,
                        };
                        let replace = by_key.get(&dedup_key).is_none_or(|prev| {
                            cand.view.total > prev.view.total
                                || (cand.view.total == prev.view.total && cand.target_id < prev.target_id)
                        });
                        if replace {
                            by_key.insert(dedup_key, cand);
                        }
                    }
                }

                let mut ranked: Vec<RawCand> = by_key.into_values().collect();
                ranked.sort_by(|a, b| {
                    b.view
                        .total
                        .total_cmp(&a.view.total)
                        .then_with(|| a.target_id.cmp(&b.target_id))
                        .then_with(|| a.target_scope.cmp(&b.target_scope))
                });

                // Apply elbow cutoff on needs_llm_judge items after >= 3 strong hits.
                let best_llm_score = ranked
                    .iter()
                    .find(|c| c.route == "needs_llm_judge")
                    .map(|c| c.view.total)
                    .unwrap_or(0.0);
                let mut llm_kept = 0usize;
                for c in &mut ranked {
                    if c.route == "needs_llm_judge" {
                        if llm_kept >= 3 && best_llm_score > 0.0 && c.view.total < 0.45 * best_llm_score {
                            c.route = "auto_skip";
                            c.route_reason = "elbow_cutoff";
                        } else {
                            llm_kept += 1;
                        }
                    }
                }

                if opts.exclude_judged {
                    ranked.retain(|c| c.route != "auto_skip");
                }
                ranked.truncate(opts.top_k);

                let mut part_out = Vec::with_capacity(ranked.len());
                for c in ranked {
                    if let Some(cid) = &c.cluster_id {
                        if !emitted_clusters.contains_key(cid) {
                            if let Some(ci) = cluster_by_id.get(cid.as_str()) {
                                emitted_clusters.insert(
                                    cid.clone(),
                                    json!({
                                        "prototype_id": ci.medoid.qid,
                                        "prototype_scope": ci.medoid.scope,
                                        "member_count": ci.members.len(),
                                        "primary_model": ci.primary_model,
                                        "task_kind": ci.task_kind,
                                        "density": ci.density,
                                        "members": ci.members.iter().map(|(m, _)| json!({"id": m.qid, "scope": m.scope})).collect::<Vec<_>>(),
                                    }),
                                );
                            }
                        }
                    }
                    let sc = round4(c.view.total);
                    if c.route != "auto_skip" {
                        let entry = q_level_best.entry(c.target_id).or_insert((sc, c.signals.clone()));
                        if sc > entry.0 {
                            *entry = (sc, c.signals.clone());
                        }
                    }
                    part_out.push(json!({
                        "id": c.target_id,
                        "target_scope": c.target_scope,
                        "cluster_id": c.cluster_id,
                        "is_prototype": c.is_prototype,
                        "cluster_size": c.cluster_size,
                        "score": sc,
                        "subscores": {
                            "lexical": round4(c.view.lexical),
                            "math_ast": round4(c.view.math_ast),
                            "geometry": round4(c.view.geometry),
                            "curriculum": round4(c.view.curriculum),
                            "semantic": round4(c.view.semantic),
                        },
                        "route": c.route,
                        "route_reason": c.route_reason,
                        "already_judged_tier": c.already_judged,
                        "signals": c.signals,
                    }));
                }

                part_candidates_out.push(json!({
                    "scope": pa.scope,
                    "model_id": pa.model_id,
                    "goal": pa.goal,
                    "task_kind": pa.task_kind,
                    "candidates": part_out,
                }));
            }

            let mut q_cands: Vec<(i64, f64, Vec<String>)> = q_level_best
                .into_iter()
                .map(|(cid, (sc, sig))| (cid, sc, sig))
                .collect();
            q_cands.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            q_cands.truncate(opts.top_k);

            sources.push(json!({
                "id": id,
                "source_key": src.source_key,
                "candidates": q_cands.into_iter().map(|(cid, sc, sig)| json!({
                    "id": cid,
                    "score": sc,
                    "signals": sig,
                })).collect::<Vec<_>>(),
                "part_candidates": part_candidates_out,
            }));
        }

        Ok(json!({
            "format": "math-bank-candidates",
            "version": 2,
            "top_k": opts.top_k,
            "flags": {
                "cluster_aware": opts.cluster_aware,
                "exclude_judged": opts.exclude_judged,
                "per_part": opts.per_part,
            },
            "judgement_required": true,
            "documents": docs.values().map(|d| &d.card).collect::<Vec<_>>(),
            "clusters": emitted_clusters,
            "sources": sources,
        }))
    }
}
