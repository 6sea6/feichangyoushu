//! Whole-question retrieval from the current workspace transaction.
use crate::projection::{bm25, idf};
use crate::{
    CoreError,
    taxonomy::{TaxonomyTerm, TermKind, WeightTier},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) fn original_scopes(question: &Value) -> Vec<String> {
    crate::retrieval::scopes::top_level_scopes(question)
}

pub(crate) struct EvidenceRows(HashMap<i64,Doc>,HashMap<i64,crate::geometry_evidence::Profile>);
struct Doc {
    length: f64,
    reprint: Option<String>,
    material: bool,
}
#[derive(Default)]
struct Evidence {
    subtopics: Vec<String>,
    topics: Vec<String>,
    strong: Vec<String>,
    weak: Vec<String>,
    specific_idf: f64,
    rare_subtopic: bool,
    bm25: f64,
    matched_idf: f64,
    terms: usize,
    informative_terms: usize,
    informative_idf: f64,
    shapes: usize,
    repeated: usize,
    shape_bonus: f64,
    distinctive_shape: bool,
}



fn tags(
    db: &Connection,
    id: i64,
    n: f64,
    hits: &mut HashMap<i64, Evidence>,
) -> Result<(), CoreError> {
    let mut source=db.prepare_cached("SELECT DISTINCT t.term_id,v.payload FROM question_tags t JOIN taxonomy_terms v ON v.id=t.term_id WHERE t.question_id=? ORDER BY t.term_id")?;
    let mut postings =
        db.prepare_cached("SELECT DISTINCT question_id FROM question_tags WHERE term_id=?")?;
    for row in source.query_map([id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (key, payload) = row?;
        let term: TaxonomyTerm = serde_json::from_str(&payload)?;
        let ids = postings
            .query_map([key], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        let weight = idf(n, ids.len());
        for other in ids {
            let e = hits.entry(other).or_default();
            match (term.kind, term.weight_tier) {
                (TermKind::Subtopic, _) => {
                    e.subtopics.push(term.name.clone());
                    e.specific_idf += weight;
                    e.rare_subtopic |= weight >= 2.;
                }
                (TermKind::Method, Some(WeightTier::Strong)) => {
                    e.strong.push(term.name.clone());
                    e.specific_idf += weight;
                }
                (TermKind::Method, Some(WeightTier::Weak)) => e.weak.push(term.name.clone()),
                (TermKind::Topic, _) => e.topics.push(term.name.clone()),
                _ => {}
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct QueryWords {
    mass: f64,
    informative_mass: f64,
    informative_terms: usize,
}

fn lexical(
    db: &Connection,
    id: i64,
    docs: &HashMap<i64, Doc>,
    avg: f64,
    hits: &mut HashMap<i64, Evidence>,
) -> Result<QueryWords, CoreError> {
    let mut source =
        db.prepare_cached("SELECT term FROM question_postings WHERE question_id=? ORDER BY term")?;
    let mut postings =
        db.prepare_cached("SELECT question_id,tf FROM question_postings WHERE term=?")?;
    let mut query = QueryWords::default();
    for term in source.query_map([id], |r| r.get::<_, String>(0))? {
        let term = term?;
        let rows = postings
            .query_map([&term], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let weight = idf(docs.len() as f64, rows.len());
        query.mass += weight;
        let informative = term.chars().count() >= 2 && !term.chars().all(char::is_numeric);
        if informative {
            query.informative_terms += 1;
            query.informative_mass += weight;
        }
        for (other, tf) in rows {
            let e = hits.entry(other).or_default();
            e.bm25 += bm25(weight, tf, docs[&other].length, avg);
            e.matched_idf += weight;
            e.terms += 1;
            if informative {
                e.informative_terms += 1;
                e.informative_idf += weight;
            }
        }
    }
    Ok(query)
}

fn formulas(
    db: &Connection,
    id: i64,
    n: f64,
    hits: &mut HashMap<i64, Evidence>,
) -> Result<(), CoreError> {
    let mut query = db.prepare_cached(
        "SELECT DISTINCT f.skeleton,f.fingerprint FROM question_formulas f JOIN question_formula_roles r USING(question_id,position) WHERE f.question_id=? AND r.role='algebra'",
    )?;
    let mut shapes: BTreeMap<String, HashSet<String>> = BTreeMap::new();
    for row in query.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (shape, exact) = row?;
        shapes.entry(shape).or_default().insert(exact);
    }
    let mut postings=db.prepare_cached("SELECT DISTINCT f.question_id,f.fingerprint FROM question_formulas f JOIN question_formula_roles r USING(question_id,position) WHERE f.skeleton=? AND r.role='algebra' ORDER BY f.question_id")?;
    for (shape, exact) in shapes {
        // Ignore isolated identifiers/numerals; they are not an expression.
        let operands = shape.matches("t3:var").count() + shape.matches("t1:#").count();
        if operands == 0 {
            continue;
        }
        if operands == 1 {
            let unwrapped = shape.replace("<4:mrow", "").replace(">4:mrow", "");
            if matches!(unwrapped.as_str(), "t3:var" | "t1:#") {
                continue;
            }
        }
        let rows = postings
            .query_map([&shape], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let df = rows.chunk_by(|a, b| a.0 == b.0).count();
        let weight = idf(n, df);
        for group in rows.chunk_by(|a, b| a.0 == b.0) {
            let e = hits.entry(group[0].0).or_default();
            e.repeated += group.iter().filter(|(_, fp)| exact.contains(fp)).count();
            e.shapes += 1;
            // A unary expression can be a literal reprint (e.g. a radical), but
            // its broad shape alone carries too little information for ranking.
            if operands >= 2 {
                e.shape_bonus += weight;
            }
            e.distinctive_shape |= operands >= 3 && weight >= 2.;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    Focused,
    Topic,
    Text,
}
impl Tier {
    fn name(self) -> &'static str {
        match self {
            Self::Focused => "focused",
            Self::Topic => "topic_related",
            Self::Text => "text_fallback",
        }
    }
}

impl Evidence {
    fn lexical_or_structure(&self, query: &QueryWords) -> (bool, bool, f64) {
        let mass = query.mass.max(f64::EPSILON);
        let coverage = self.matched_idf / mass;
        let word_coverage = self.informative_idf / query.informative_mass.max(f64::EPSILON);
        let lexical = self.terms >= 3
            && self.informative_terms >= 2
            && word_coverage >= 0.22
            && coverage >= 0.22
            && self.bm25 / mass >= 0.18;
        let structure = self.distinctive_shape
            && ((self.informative_terms >= 2 && word_coverage >= 0.22)
                || (query.informative_terms <= 2 && self.shape_bonus >= 3.));
        (lexical, structure, coverage)
    }
    fn tier(&self, query: &QueryWords) -> Option<Tier> {
        let (lexical, structure, coverage) = self.lexical_or_structure(query);
        if !self.subtopics.is_empty()
            && (!self.strong.is_empty()
                || (self.rare_subtopic && ((lexical && coverage >= 0.35) || structure)))
        {
            Some(Tier::Focused)
        } else if !self.topics.is_empty() {
            Some(Tier::Topic)
        } else if lexical || structure {
            Some(Tier::Text)
        } else {
            None
        }
    }
    fn score(&self, tier: Tier) -> f64 {
        // Topic ancestors establish eligibility but never add a second vote for
        // the same subtopic. Strong tags can break ties within lower tiers too.
        let specificity = if tier == Tier::Focused {
            self.specific_idf
        } else {
            0.5 * self.specific_idf
        };
        self.bm25
            + self.shape_bonus.min(12.)
            + specificity
            + (self.weak.len() as f64 * 0.1).min(0.3)
    }
    fn row(&self, id: i64, tier: Option<Tier>, reprint: bool) -> Value {
        let mut why = Vec::new();
        for (label, names) in [
            ("共同细考点", &self.subtopics),
            ("共同强方法标签", &self.strong),
            ("共同大知识点", &self.topics),
            ("弱方法线索", &self.weak),
        ] {
            if !names.is_empty() {
                why.push(format!("{label}：{}", names.join("、")));
            }
        }
        if self.terms > 0 {
            why.push(format!("题干重合 {} 个词项", self.terms));
        }
        if self.shapes > 0 {
            why.push(format!("共有 {} 种公式结构", self.shapes));
        }
        if self.repeated > 0 {
            why.push(format!("{} 个算式字面相同，请核对重印", self.repeated));
        }
        if reprint {
            why.push("整题指纹相同".into());
        }
        if tier == Some(Tier::Text) {
            why.push("建议补标知识点".into());
        }
        json!({"question_id":id,"recommendation_tier":tier.map(Tier::name),"recommendation_reason":why.join("；"),
            "recommendation_score":tier.map(|t|self.score(t)), "original_scope":"整题","candidate_scope":"整题","step":"",
            "evidence":{"subtopics":self.subtopics,"topics":self.topics,"strong_methods":self.strong,"weak_methods":self.weak,
                "shared_terms":self.terms,"bm25":self.bm25,"shared_shapes":self.shapes,"repeated_formulas":self.repeated,"whole_reprint":reprint}})
    }
}

pub(crate) struct Ranking {
    pub items: Vec<Value>,
    pub total: usize,
    pub pairs: HashMap<i64, Value>,
}

/// Teacher-selected pairs are inspected even below the automatic display threshold.
pub(crate) fn rank(
    db: &Connection,
    id: i64,
    limit: usize,
    inspect: &[i64],
) -> Result<Ranking, CoreError> {
    let context = crate::retrieval::ReadContext::load(db,id)?;
    rank_with_context(db,id,limit,inspect,&context)
}
pub(crate) fn rank_with_context(db: &Connection, id:i64, limit:usize, inspect:&[i64], context:&crate::retrieval::ReadContext) -> Result<Ranking,CoreError> {
    // A current authoring quarantine has authority over local fallback and feedback.
    // Stale bindings do not quarantine the newly edited question.
    if context.quarantined.contains(&id) {
        return Ok(Ranking {items:vec![],total:0,pairs:HashMap::new()});
    }
    let evidence=crate::retrieval::cache::evidence(db,||{
        let mut query = db.prepare_cached(
            "SELECT d.question_id,d.token_count,d.reprint,m.question_id IS NOT NULL
            FROM question_documents d LEFT JOIN practice_materials m ON m.question_id=d.question_id",
        )?;
        let docs = query
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    Doc {
                        length: r.get(1)?,
                        reprint: r.get(2)?,
                        material: r.get(3)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;

        let mut profile_query=db.prepare("SELECT question_id,payload FROM question_geometry")?;
        let mut profiles=HashMap::new();
        for row in profile_query.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))? {let (i,p)=row?;profiles.insert(i,serde_json::from_str::<crate::geometry_evidence::Profile>(&p)?);}
        Ok(EvidenceRows(docs,profiles))
    })?;
    let EvidenceRows(docs,profiles)=&*evidence;
    let original = docs.get(&id).ok_or(CoreError::NotFound(id))?;
    let enrichment = &context.profiles;
    let feedback = &context.feedback;
    let v2_source = enrichment.get(&id).is_some_and(|p| p.semantic_version >= 2);
    let geometry = enrichment
        .get(&id)
        .map(|p| crate::retrieval::domain(p) == "geometry")
        .unwrap_or(profiles[&id].geometry);

    let avg = (docs.values().map(|d| d.length).sum::<f64>() / docs.len() as f64).max(1.);
    let mut hits = HashMap::new();
    tags(db, id, docs.len() as f64, &mut hits)?;
    let query_words = lexical(db, id, &docs, avg, &mut hits)?;
    formulas(db, id, docs.len() as f64, &mut hits)?;

    // Sub-linear candidate set for V2/V3 profiled sources (avoid O(N) full-bank decisions).
    let mut candidate_ids: HashSet<i64> = HashSet::new();
    if v2_source {
        candidate_ids.extend(hits.keys().copied());
        candidate_ids.extend(feedback.keys().copied());
        candidate_ids.extend(context.edges.keys().copied());
        candidate_ids.extend(context.inferred_edges.keys().copied());
        candidate_ids.extend(inspect.iter().copied());
        let auto_models: HashSet<&str> = enrichment[&id]
            .parts
            .iter()
            .filter_map(|pt| pt.model_id.as_deref().and_then(crate::retrieval::models::get))
            .filter(|m| m.auto_pair_default && m.id != "composite_unassigned")
            .map(|m| m.id.as_str())
            .collect();
        if !auto_models.is_empty() {
            for (&other, cand) in enrichment {
                if other != id
                    && cand.semantic_version >= 2
                    && cand.parts.iter().any(|pt| {
                        pt.model_id
                            .as_deref()
                            .and_then(crate::retrieval::models::get)
                            .is_some_and(|m| auto_models.contains(m.id.as_str()))
                    })
                {
                    candidate_ids.insert(other);
                }
            }
        }
        candidate_ids.retain(|cid| profiles.contains_key(cid));
    } else {
        candidate_ids.extend(profiles.keys().copied());
    }

    let decisions: HashMap<_, _> = candidate_ids
        .iter()
        .map(|&other| {
            let d = if context.quarantined.contains(&other) {
                crate::geometry_evidence::Decision {
                    eligible: false,
                    conflict: true,
                    reason: "题目检索描述待复核，暂停推荐".into(),
                    original_scope: "整题".into(),
                    candidate_scope: "整题".into(),
                    match_kind: "insufficient".into(),
                }
            } else if let Some(d) = feedback
                .get(&other)
                .or_else(|| context.edges.get(&other))
                .or_else(|| context.inferred_edges.get(&other))
            {
                d.clone()
            } else {
                context.fallback(id, other, &profiles[&id], &profiles[&other])
            };
            (other, d)
        })
        .collect();
    let decision = |other: i64| decisions[&other].clone();
    let edge_tier = |other: i64, d: &crate::geometry_evidence::Decision| -> &'static str {
        if context.equivalent_edges.contains(&other) {
            "equivalent"
        } else if context.edges.contains_key(&other) {
            if d.eligible { "variant" } else { "related" }
        } else if context.inferred_equivalent.contains(&other) {
            "inferred_equivalent"
        } else if context.inferred_edges.contains_key(&other) {
            "inferred_variant"
        } else {
            "fallback"
        }
    };
    let row = |other: i64, e: &Evidence, t: Option<Tier>, reprint: bool| {
        let d = decision(other);
        let et = edge_tier(other, &d);
        let mut result = e.row(other, if d.eligible { t } else { None }, reprint);
        result["match_kind"] = d.match_kind.into();
        result["edge_tier"] = et.into();
        result["original_scope"] = d.original_scope.into();
        result["candidate_scope"] = d.candidate_scope.into();
        if !d.reason.is_empty() {
            result["recommendation_reason"] = d.reason.clone().into();
            result["step"] = d.reason.into();
        }
        result["evidence"]["geometry_eligible"] = d.eligible.into();
        result["evidence"]["geometry_conflict"] = d.conflict.into();
        result
    };

    let semantic_pair = |other: i64| context.semantic_pair(id, other, false, true).is_some();
    let explicitly_supported = |other: i64| {
        geometry
            || semantic_pair(other)
            || feedback.get(&other).is_some_and(|d| d.eligible)
            || context.edges.get(&other).is_some_and(|d| d.eligible)
            || context.inferred_edges.get(&other).is_some_and(|d| d.eligible)
    };
    for &other in &candidate_ids {
        if explicitly_supported(other) && decision(other).eligible {
            hits.entry(other).or_default();
        }
    }
    let tier = |other: i64, e: &Evidence| {
        if explicitly_supported(other) && decision(other).eligible {
            Some(Tier::Focused)
        } else {
            let t = e.tier(&query_words);
            if v2_source && t == Some(Tier::Topic) && decision(other).match_kind == "text_reference" {
                let (lexical, structure, _) = e.lexical_or_structure(&query_words);
                if lexical || structure {
                    Some(Tier::Text)
                } else {
                    None
                }
            } else {
                t
            }
        }
    };
    let is_reprint =
        |other: i64| original.reprint.is_some() && docs[&other].reprint == original.reprint;
    let mut pairs = HashMap::new();
    for &other in inspect {
        if docs.contains_key(&other) {
            let e = hits.entry(other).or_default();
            pairs.insert(other, row(other, e, tier(other, e), is_reprint(other)));
        }
    }
    let mut ranked = Vec::new();
    for (&other, e) in &hits {
        if other == id || original.material || docs[&other].material || is_reprint(other) {
            continue;
        }
        if !decisions.contains_key(&other) || !decision(other).eligible {
            continue;
        }
        if let Some(t) = tier(other, e) {
            ranked.push((t, e.score(t), other));
        }
    }
    ranked.sort_unstable_by(|a, b| {
        let priority = |qid| {
            if feedback.contains_key(&qid) {
                0
            } else if context.equivalent_edges.contains(&qid) {
                1
            } else if context.edges.contains_key(&qid) {
                2
            } else if context.inferred_equivalent.contains(&qid) {
                3
            } else if context.inferred_edges.contains_key(&qid) {
                4
            } else {
                5
            }
        };
        priority(a.2)
            .cmp(&priority(b.2))
            .then(a.0.cmp(&b.0))
            .then_with(|| b.1.total_cmp(&a.1))
            .then(a.2.cmp(&b.2))
    });
    let mut seen = HashSet::new();
    ranked.retain(|r| docs[&r.2].reprint.as_ref().is_none_or(|fp| seen.insert(fp)));
    let total = ranked.len();
    let items = ranked
        .into_iter()
        .take(limit)
        .map(|(t, _, other)| row(other,&hits[&other],Some(t),false))
        .collect();
    Ok(Ranking {
        items,
        total,
        pairs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scopes_follow_pages_and_ignore_formula_operands_and_references() {
        let q = json!({"stem_html":"旧题面","pages":[{"html":"<p>f(1) 和 <math><mn>(1)</mn></math>。</p><p>（1）说明理由。</p>"},{"html":"根据（1）的结论，完成以下要求。<p>（2）举例。</p>"}]});
        assert_eq!(original_scopes(&q), ["第（1）问", "第（2）问"]);
        assert_eq!(
            original_scopes(&json!({"stem_html":"计算 f(1) 与 <math><mn>(1)</mn></math>。"})),
            ["整题"]
        );
    }
}
