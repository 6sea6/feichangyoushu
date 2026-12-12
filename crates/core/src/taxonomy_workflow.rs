//! Teacher-selected annotations and local reverse search over the current projections.
use crate::{
    CoreError, Workspace, projection,
    taxonomy::{TaxonomyTerm, TermKind},
    workspace::{bump_catalog_revision, bump_workspace_revision},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookupRequest {
    pub term_id: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub example_ids: Vec<i64>,
    pub limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagTarget {
    pub id: i64,
    pub source_key: String,
    pub expected_revision: i64,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TagChanges {
    pub add: Vec<String>,
    pub remove: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchTagRequest {
    pub targets: Vec<TagTarget>,
    #[serde(default)]
    pub knowledge: TagChanges,
    #[serde(default)]
    pub methods: TagChanges,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn active_term(db: &Connection, id: &str, facet: Option<&str>) -> Result<TaxonomyTerm, CoreError> {
    let payload: String = db.query_row(
        "SELECT t.payload FROM taxonomy_terms t JOIN taxonomy_labels l ON l.term_id=t.id AND l.label=t.id
         WHERE t.id=? AND (?2 IS NULL OR l.facet=?2)", params![id,facet], |r|r.get(0))
         .optional()?.ok_or_else(||invalid(format!("词条不存在、已停用或不属于该标签栏：{id}")))?;
    Ok(serde_json::from_str(&payload)?)
}

#[derive(Default)]
struct Evidence {
    score: f64,
    words: Vec<(f64, String)>,
    example_words: usize,
    shapes: usize,
    parent: bool,
    profile_scopes: Vec<String>,
}

impl Workspace {
    pub fn taxonomy_reverse_lookup(&self, request: &LookupRequest) -> Result<Value, CoreError> {
        if request.keywords.len() > 32
            || request
                .keywords
                .iter()
                .any(|word| word.chars().count() > 100)
            || request.example_ids.len() > 12
            || request.example_ids.iter().any(|id| *id <= 0)
        {
            return Err(invalid("最多支持 32 个关键词、每词 100 字，以及 12 道例题"));
        }
        let mut db = self.connection()?;
        let tx = db.transaction()?;
        let term = active_term(&tx, &request.term_id, None)?;
        let examples = serde_json::to_string(&request.example_ids.iter().collect::<BTreeSet<_>>())?;
        let missing:Option<i64>=tx.query_row("SELECT value FROM json_each(?) WHERE NOT EXISTS(SELECT 1 FROM question_documents WHERE question_id=value) LIMIT 1",[&examples],|r|r.get(0)).optional()?;
        if let Some(id) = missing {
            return Err(invalid(format!("例题 {id} 不存在")));
        }
        let words: BTreeSet<_> = std::iter::once(&term.name)
            .chain(&term.aliases)
            .chain(&request.keywords)
            .flat_map(|s| projection::frequencies(&crate::geometry_evidence::search_text(s,crate::geometry_evidence::is_geometry(s))).into_keys())
            .collect();
        let (n, avg): (f64, f64) = tx.query_row(
            "SELECT count(*),coalesce(avg(token_count),0) FROM question_documents",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut evidence: BTreeMap<i64, Evidence> = BTreeMap::new();
        {
            let mut query=tx.prepare("WITH query_words(term,explicit) AS (
                SELECT value,1 FROM json_each(?1) UNION ALL
                SELECT DISTINCT term,0 FROM question_postings WHERE question_id IN (SELECT value FROM json_each(?2))
            ), stats AS (SELECT w.term,w.explicit,count(*) AS df FROM
                (SELECT term,max(explicit) AS explicit FROM query_words GROUP BY term) w
                JOIN question_postings p ON p.term=w.term GROUP BY w.term)
            SELECT p.question_id,p.term,p.tf,d.token_count,s.explicit,s.df FROM stats s
            JOIN question_postings p ON p.term=s.term JOIN question_documents d ON d.question_id=p.question_id")?;
            let mut rows = query.query(params![serde_json::to_string(&words)?, examples])?;
            while let Some(r) = rows.next()? {
                let hit = evidence.entry(r.get(0)?).or_default();
                let tf: f64 = r.get(2)?;
                let len: f64 = r.get(3)?;
                let df: usize = r.get(5)?;
                let score = projection::bm25(projection::idf(n, df), tf, len, avg);
                if r.get::<_, bool>(4)? {
                    hit.words.push((score, r.get(1)?));
                    hit.score += score;
                } else if df as f64 <= (n * 0.25).max(2.) {
                    hit.example_words += 1;
                    hit.score += score * 0.25;
                }
            }
        }
        let mut shapes=tx.prepare("SELECT f.question_id,count(DISTINCT f.skeleton) FROM question_formulas f JOIN question_formula_roles r USING(question_id,position) WHERE r.role='algebra' AND f.skeleton IN
            (SELECT f.skeleton FROM question_formulas f JOIN question_formula_roles r USING(question_id,position) WHERE r.role='algebra' AND f.question_id IN (SELECT value FROM json_each(?))) GROUP BY f.question_id")?;
        for pair in shapes.query_map([&examples], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, usize>(1)?))
        })? {
            let (id, count) = pair?;
            let hit = evidence.entry(id).or_default();
            hit.shapes = count;
            hit.score += 0.8 * count.min(4) as f64;
        }
        if term.kind == TermKind::Subtopic {
            let mut topic =
                tx.prepare("SELECT DISTINCT question_id FROM question_tags WHERE term_id=?")?;
            for id in topic.query_map([&term.parent_id], |r| r.get::<_, i64>(0))? {
                let hit = evidence.entry(id?).or_default();
                hit.parent = true;
                hit.score += 0.5;
            }
        }
        let (enrichments,quarantined)=crate::retrieval::read_profiles(&tx)?;
        if request.example_ids.iter().any(|id|quarantined.contains(id)) {
            return Ok(json!({"total":0,"items":[],"references":[],"retrieved_total":0,"message":"例题检索描述待复核，暂停反查配练"}));
        }
        // Controlled theorem/action evidence is a candidate source in its own
        // right, including when no example and no theorem acronym occur in prose.
        for (&id,profile) in &enrichments {
            let scopes=crate::retrieval::term_support(profile,&term.name);
            if !scopes.is_empty(){evidence.entry(id).or_default().profile_scopes=scopes;}
        }
        let mut feedback=BTreeMap::new();
        let mut static_edges=BTreeMap::new();
        for example in &request.example_ids {
            let edges=crate::retrieval::edge_decisions(&tx,*example,&enrichments)?;
            let decisions=crate::retrieval::feedback_decisions(&tx,*example)?;
            for (&id,d) in &decisions {if d.eligible {evidence.entry(id).or_default().parent=true;}}
            for (&id,d) in &edges.selected {if d.eligible {evidence.entry(id).or_default().parent=true;}}
            feedback.insert(*example,decisions);
            static_edges.insert(*example,edges);
        }
        for example in &request.example_ids {if let Some(a)=enrichments.get(example){for (&id,b) in &enrichments {if crate::retrieval::compare(a,b).is_some(){evidence.entry(id).or_default().parent=true;}}}}
        let mut excluded=tx.prepare("SELECT question_id FROM question_tags WHERE term_id=? UNION SELECT question_id FROM practice_materials")?;
        for id in excluded.query_map([&term.id], |r| r.get::<_, i64>(0))? {
            evidence.remove(&id?);
        }
        for id in &request.example_ids {
            evidence.remove(id);
        }
        let mut hits: Vec<_> = evidence
            .into_iter()
            .filter(|(id, h)| {
                !quarantined.contains(id) && (!h.profile_scopes.is_empty() || h.parent || h.shapes > 0 || !h.words.is_empty() || h.example_words >= 2)
            })
            .collect();
        hits.sort_by(|a, b| a.1.profile_scopes.is_empty().cmp(&b.1.profile_scopes.is_empty())
            .then(b.1.score.total_cmp(&a.1.score)).then(a.0.cmp(&b.0)));
        let total = hits.len();
        let limit=request.limit.unwrap_or(40).clamp(1, 200);
        let mut cards =
            projection::question_cards_map(&tx, &hits.iter().map(|x| x.0).collect::<Vec<_>>())?;
        let mut items = Vec::new();let mut references=Vec::new();
        let mut profile_query=tx.prepare("SELECT question_id,payload FROM question_geometry")?;
        let mut profiles=BTreeMap::new();
        for row in profile_query.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))?{let(id,p)=row?;profiles.insert(id,serde_json::from_str::<crate::geometry_evidence::Profile>(&p)?);}
        let target_text=format!("{} {}",term.name,request.keywords.join(" "));
        let target=crate::geometry_evidence::analyze(&target_text,&json!({"stem_html":target_text}));
        for (id, mut hit) in hits {
            // A digest-bound teacher veto also applies to reverse lookup.
            if feedback.values().any(|m|m.get(&id).is_some_and(|d|d.conflict)){continue;}
            let candidate=&profiles[&id];
            // A broad lexical overlap cannot substitute a different named theorem.
            if !enrichments.get(&id).map(|p|crate::retrieval::term_compatible(p,&term.name))
                .unwrap_or_else(||crate::geometry_evidence::term_compatible(candidate,&term.name)){continue;}
            let decisions=request.example_ids.iter().map(|example|{
                // Pairing rejection limits promotion; term-compatible references
                // remain independently eligible. Only teacher veto is global here.
                feedback[example].get(&id).or_else(||static_edges[example].selected.get(&id)).cloned()
                    .unwrap_or_else(||crate::retrieval::edges::fallback(enrichments.get(example).map(AsRef::as_ref),enrichments.get(&id).map(AsRef::as_ref),&profiles[example],candidate,static_edges[example].rejected.get(&id)))
            }).collect::<Vec<_>>();
            let is_geom=|qid:i64|enrichments.get(&qid).map(|p|crate::retrieval::domain(p)=="geometry").unwrap_or(profiles[&qid].geometry);
            let candidate_geometry=is_geom(id);
            let geometric=target.geometry||candidate_geometry||request.example_ids.iter().any(|&i|is_geom(i));
            // A positive pairing of another part is not evidence for this term.
            // Preserve V1's existing ranking; V2 carries explicit scoped intent.
            let supports_scope=|d:&&crate::geometry_evidence::Decision| {
                d.eligible && (enrichments.get(&id).is_none_or(|p|p.semantic_version!=2)
                    || d.candidate_scope=="整题"
                    || hit.profile_scopes.iter().any(|s|s==&d.candidate_scope
                        || s.strip_prefix(&d.candidate_scope).is_some_and(|tail|tail.starts_with('·'))))
            };
            let reliable_decision=decisions.iter().find(supports_scope);
            let reliable=!geometric || reliable_decision.is_some();
            let compatible_term_reference=!hit.profile_scopes.is_empty()
                || crate::geometry_evidence::term_intent(&term.name).is_some();
            if geometric && ((!compatible_term_reference&&!decisions.is_empty()&&decisions.iter().all(|d|d.conflict))
                || target.geometry&&!candidate_geometry){continue;}
            let mut reasons = Vec::new();
            hit.words
                .sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            if !hit.words.is_empty() {
                reasons.push(format!(
                    "整题命中检索词项：{}",
                    hit.words
                        .iter()
                        .take(6)
                        .map(|x| x.1.as_str())
                        .collect::<Vec<_>>()
                        .join("、")
                ));
            }
            if hit.example_words > 0 {
                reasons.push(format!("与例题共享 {} 个文本词项", hit.example_words));
            }
            if hit.shapes > 0 {
                reasons.push(format!("与例题共享 {} 种公式结构", hit.shapes));
            }
            if hit.parent {
                reasons.push("属于同一大知识点范围，细考点需核对".into());
            }
            if let Some(card) = cards.remove(&id) {
                if geometric {reasons=vec![if reliable {reliable_decision.unwrap().reason.clone()}
                    else if !hit.profile_scopes.is_empty() {format!("制包自检路线明确使用{}（{}）；与例题未必可直接配练，仅供词条归位参考",term.name,hit.profile_scopes.join("、"))}
                    else {format!("{}；尚无已核路线，仅供归位参考",crate::geometry_evidence::term_direction(&term.name))}];}
                let row=json!({"question":card,"reasons":reasons,"evidence_level":if reliable{"supported"}else{"reference"}});
                if reliable{items.push(row);}else{references.push(row);}
            }
        }
        let supported_total=items.len(); items.truncate(limit);references.truncate(limit);
        Ok(json!({"total":supported_total,"items":items,"references":references,"retrieved_total":total}))
    }
}

struct FacetPatch {
    add: BTreeMap<String, String>,
    remove: BTreeSet<String>,
    labels: BTreeMap<String, String>,
}

impl FacetPatch {
    fn new(db: &Connection, facet: &str, changes: &TagChanges) -> Result<Self, CoreError> {
        let mut add = BTreeMap::new();
        let mut remove = BTreeSet::new();
        for id in &changes.add {
            add.insert(id.clone(), active_term(db, id, Some(facet))?.name);
        }
        for id in &changes.remove {
            active_term(db, id, Some(facet))?;
            if add.contains_key(id) {
                return Err(invalid(format!("同一词条同时追加和移除：{id}")));
            }
            remove.insert(id.clone());
        }
        let mut stmt = db.prepare("SELECT label,term_id FROM taxonomy_labels WHERE facet=?")?;
        let labels = stmt
            .query_map([facet], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        Ok(Self {
            add,
            remove,
            labels,
        })
    }

    fn apply(&self, record: &mut Value, facet: &str) -> Result<bool, CoreError> {
        if self.add.is_empty() && self.remove.is_empty() {
            return Ok(false);
        }
        let old = match record.get(facet) {
            None => &[][..],
            Some(v) => v
                .as_array()
                .ok_or_else(|| invalid(format!("{facet} 标签格式无效")))?
                .as_slice(),
        };
        let mut values = Vec::new();
        let mut present = BTreeSet::new();
        for value in old {
            let label = value
                .as_str()
                .ok_or_else(|| invalid("题目标签必须为文本"))?;
            if let Some(id) = self.labels.get(label) {
                if self.remove.contains(id) {
                    continue;
                }
                present.insert(id);
            }
            values.push(value.clone());
        }
        for (id, name) in &self.add {
            if !present.contains(id) {
                values.push(json!(name));
            }
        }
        if values == old {
            return Ok(false);
        }
        if values.len() > 100 {
            return Err(invalid(format!("{facet} 标签超过 100 个")));
        }
        record[facet] = Value::Array(values);
        Ok(true)
    }
}

impl Workspace {
    pub fn questions_batch_tag(&self, request: &BatchTagRequest) -> Result<Value, CoreError> {
        if request.targets.is_empty() || request.targets.len() > 500 {
            return Err(invalid("每批请选择 1 至 500 道题"));
        }
        let ops = request.knowledge.add.len()
            + request.knowledge.remove.len()
            + request.methods.add.len()
            + request.methods.remove.len();
        if ops == 0 || ops > 200 {
            return Err(invalid("每批需要 1 至 200 个词条操作"));
        }
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let knowledge = FacetPatch::new(&tx, "knowledge", &request.knowledge)?;
        let methods = FacetPatch::new(&tx, "methods", &request.methods)?;
        let mut seen = BTreeSet::new();
        let mut errors = Vec::new();
        let mut changes = Vec::new();
        let stamp = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|e| invalid(e.to_string()))?;
        for target in &request.targets {
            let id = target.id;
            if id <= 0 || !seen.insert(id) {
                return Err(invalid(format!("题目编号无效或重复：{id}")));
            }
            let row: Option<(String, String)> = tx
                .query_row(
                    "SELECT source_key,payload FROM questions WHERE id=?",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((source, payload)) = row else {
                errors.push(json!({"id":id,"field":"id","message":"题目已删除"}));
                continue;
            };
            let mut record = crate::strict_json::parse(payload.as_bytes(), payload.len())?;
            crate::hydrate_stem_html(&mut record);
            if source != target.source_key
                || target.source_key.is_empty()
                || record["source_key"] != source
            {
                errors.push(
                    json!({"id":id,"field":"source_key","message":"题目来源已变化，请重新反查"}),
                );
                continue;
            }
            let revision = match record.get("revision") {
                None => 1,
                Some(v) => v
                    .as_i64()
                    .filter(|v| *v > 0)
                    .ok_or_else(|| invalid("题目版本无效"))?,
            };
            if revision != target.expected_revision {
                errors.push(json!({"id":id,"field":"revision","message":format!("当前版本 {revision}，所选版本 {}",target.expected_revision)}));
                continue;
            }
            let k = knowledge.apply(&mut record, "knowledge")?;
            let m = methods.apply(&mut record, "methods")?;
            if k || m {
                record["revision"] = revision
                    .checked_add(1)
                    .ok_or_else(|| invalid("版本溢出"))?
                    .into();
                record["updated_at"] = json!(stamp);
                changes.push((id, record));
            }
        }
        if !errors.is_empty() {
            return Err(CoreError::ContentConflict {
                message: "补标冲突，整批未写入".into(),
                errors,
            });
        }
        let mut ids = Vec::new();
        let mut catalog_changed = false;
        for (id, record) in changes {
            tx.execute(
                "UPDATE questions SET payload=? WHERE id=?",
                params![crate::stem::encode(&record)?, id],
            )?;
            catalog_changed |= projection::project_question_tracking_catalog(&tx, id, &record)?;
            ids.push(id);
        }
        if catalog_changed {
            bump_catalog_revision(&tx)?;
        }
        if !ids.is_empty() {
            bump_workspace_revision(&tx)?;
        }
        tx.commit()?;
        Ok(json!({"changed_ids":ids}))
    }
}
