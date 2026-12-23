//! Offline, versioned retrieval enrichment. Teaching answers, drafts and profiles
//! have separate authority; rebuilding search projections never changes them.
use crate::{
    CoreError, Workspace,
    export_tree::{self, Node, Tree},
    learning::question_record,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};

mod vocabulary;
pub(crate) mod cache;
pub(crate) mod scopes;
pub(crate) mod features;
pub(crate) mod clusters;
pub(crate) mod preclassify;
mod quality;
pub mod models;
pub mod edges;
mod candidates;
pub use candidates::CandidateOptions;
pub use quality::semantic_text;

pub const NOTE: &str = "【AI参考解析（待教师审核）】";
pub const TABLES: [&str; 4] = [
    "retrieval_profiles",
    "solution_drafts",
    "recommendation_feedback",
    "recommendation_edges",
];
pub(crate) fn initialize(db: &Connection) -> Result<(), CoreError> {
    cache::clear(db)?;
    for table in &TABLES[..3] {
        db.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {table}(id TEXT PRIMARY KEY,payload TEXT NOT NULL);"
        ))?;
    }
    edges::initialize(db)
}
fn invalid(s: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(s.into())
}
fn hash(b: impl AsRef<[u8]>) -> String {
    hex::encode(Sha256::digest(b.as_ref()))
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn text(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 2000
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub id: String,
    pub kind: String,
    pub label: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    pub id: String,
    pub origin: String,
    pub relation: String,
    pub entities: Vec<String>,
    pub statement: String,
    pub support: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub id: String,
    pub core_actions: Vec<String>,
    pub theorems: Vec<String>,
    pub support_steps: Vec<String>,
    pub facts: Vec<String>,
    pub checks: Vec<String>,
    pub status: String,
    /// Literal excerpts from this part's draft, keyed by controlled core action.
    #[serde(default, skip_serializing_if="BTreeMap::is_empty")]
    pub action_evidence: BTreeMap<String,Vec<String>>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Part {
    /// Explicit empty means this part does not use a taxonomy capability.
    /// Missing preserves the catalogue's conservative compatibility default.
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub taxonomy_intents: Option<Vec<String>>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub secondary_models: Vec<String>,
    #[serde(default, skip_serializing_if="String::is_empty")]
    pub solution_summary: String,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub anchors: Vec<String>,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub technique_tags: Vec<String>,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub part_curriculum_nodes: Vec<String>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub attribution_source: Option<String>,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub variants: Vec<String>,
    pub scope: String,
    pub goal: String,
    #[serde(default)]
    pub conditions: Vec<String>,
    #[serde(default)]
    pub routes: Vec<Route>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AnchorLink {
    pub id: String,
    pub scope: String,
    pub relation: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub html: String,
    pub origin: String,
    pub verification: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[serde(default, skip_serializing_if="is_zero")]
    pub quality_version: u32,
    #[serde(default)]
    pub semantic_version: u32,
    #[serde(default = "unknown_domain")]
    pub domain: String,
    pub source_key: String,
    pub expected_revision: i64,
    pub binding_mode: String,
    pub profile_revision: i64,
    pub content_digest: String,
    pub asset_hashes: BTreeMap<String, String>,
    pub answer_digest: String,
    pub status: String,
    #[serde(default)]
    pub curriculum_nodes: Vec<String>,
    #[serde(default)]
    pub entities: Vec<Entity>,
    #[serde(default)]
    pub facts: Vec<Fact>,
    pub parts: Vec<Part>,
    #[serde(default)]
    pub anchors: Vec<AnchorLink>,
    #[serde(default)]
    pub reasons: Vec<String>,
    pub provenance: String,
    #[serde(default)]
    pub solution_draft: Option<Draft>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sidecar {
    pub format: String,
    pub version: u32,
    pub entries: Vec<Profile>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredProfile<P=Profile> {
    pub profile: P,
    pub state: String,
    /// Verified at import, never supplied by the sidecar. A changed raw body falls
    /// back to the semantic digest (layout edits may still be equivalent).
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub source_basis: Option<String>,
    /// Import-verified canonical binding. Legacy sidecar digests stay immutable.
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub canonical_digest: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredDraft {
    pub source_key: String,
    pub content_digest: String,
    pub profile_revision: i64,
    pub draft: Draft,
    pub state: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub id: i64,
    pub source_key: String,
    pub expected_revision: i64,
    pub content_digest: String,
    pub profile_revision: i64,
    pub action: String,
    pub html: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    pub original: i64,
    pub candidate: i64,
    pub original_digest: String,
    pub candidate_digest: String,
    pub original_scope: String,
    pub candidate_scope: String,
    pub verdict: String,
}

pub fn anchors() -> &'static Value {
    static A: OnceLock<Value> = OnceLock::new();
    A.get_or_init(|| {
        serde_json::from_str(include_str!("../../../content/retrieval.anchors.seed.json"))
            .expect("anchor seed")
    })
}
pub fn parse(bytes: &[u8]) -> Result<Sidecar, CoreError> {
    let mut raw =
        crate::strict_json::parse(bytes, 16 * 1024 * 1024).map_err(|e| invalid(e.to_string()))?;
    models::normalize_input(&mut raw)?;
    let s: Sidecar = serde_json::from_value(raw)?;
    validate(&s)?;
    if s.entries.iter().any(|p|p.quality_version==1 && p.status=="usable" && p.solution_draft.is_none()) {
        return Err(invalid("质量门禁v1的可用描述必须有完整解析草稿"));
    }
    Ok(s)
}
fn unknown_domain() -> String { "unknown".into() }
fn is_zero(n:&u32)->bool{*n==0}
pub fn validate(s: &Sidecar) -> Result<(), CoreError> {
    if s.format != "math-bank-retrieval"
        || !matches!(s.version, 1 | 2 | 3)
        || s.entries.is_empty()
        || s.entries.len() > 10000
    {
        return Err(invalid("检索描述格式、版本或数量无效"));
    }
    let mut seen = BTreeSet::new();
    for p in &s.entries {
        if s.version >= 2 {
            models::validate(p, s.version)?;
        } else {
            if p.semantic_version >= 2 || p.parts.iter().any(|x| x.model_id.is_some()) {
                return Err(invalid("V2/V3模型须使用version 2或3"));
            }
            vocabulary::validate(p)?;
        }
        quality::profile(p)?;
        if !text(&p.source_key)
            || !seen.insert(&p.source_key)
            || !matches!(p.binding_mode.as_str(), "revision" | "content")
            || p.expected_revision < 1
            || p.profile_revision < 1
            || !sha(&p.content_digest)
            || !sha(&p.answer_digest)
            || !matches!(p.status.as_str(), "usable" | "needs_review" | "abstained")
            || !text(&p.provenance)
        {
            return Err(invalid("检索描述身份、摘要或状态无效"));
        }
        if p.status != "usable" && p.reasons.is_empty() {
            return Err(invalid("待复核或拒答必须说明原因"));
        }
        if p.asset_hashes.iter().any(|(k, v)| {
            crate::course_validation::asset_name(k.trim_start_matches('/'), false).is_err()
                || !sha(v)
        }) {
            return Err(invalid("素材哈希无效"));
        }
        let unique_nodes: BTreeSet<_> = p.curriculum_nodes.iter().collect();
        if unique_nodes.len() != p.curriculum_nodes.len()
            || p.curriculum_nodes.iter().any(|id| {
                !crate::curriculum::seed()
                    .iter()
                    .any(|n| &n.id == id && !matches!(n.kind.as_str(), "edition" | "volume"))
            })
        {
            return Err(invalid("教材节点不存在、重复或层级过宽"));
        }
        let entities: BTreeSet<_> = p.entities.iter().map(|e| e.id.as_str()).collect();
        let facts: BTreeSet<_> = p.facts.iter().map(|f| f.id.as_str()).collect();
        let scopes: BTreeSet<_> = p.parts.iter().map(|part| part.scope.as_str()).collect();
        if entities.len() != p.entities.len()
            || facts.len() != p.facts.len()
            || scopes.len() != p.parts.len()
            || p.entities.len() > 300
            || p.facts.len() > 500
            || p.parts.len() > 50
        {
            return Err(invalid("实体、事实、分问重复或过多"));
        }
        for e in &p.entities {
            if !text(&e.id)
                || !text(&e.label)
                || !matches!(
                    e.kind.as_str(),
                    "point"
                        | "line"
                        | "segment"
                        | "angle"
                        | "shape"
                        | "variable"
                        | "expression"
                        | "object"
                )
            {
                return Err(invalid("实体类型无效"));
            }
        }
        for f in &p.facts {
            if !text(&f.id)
                || !text(&f.relation)
                || !text(&f.statement)
                || !matches!(f.origin.as_str(), "stem" | "diagram" | "derived")
                || f.entities.iter().any(|e| !entities.contains(e.as_str()))
                || f.support
                    .iter()
                    .any(|id| !facts.contains(id.as_str()) || id == &f.id)
                || f.origin == "derived" && f.support.is_empty()
            {
                return Err(invalid("事实来源或实体引用无效"));
            }
        }
        // Derived facts form a DAG, not circular self-justification.
        let mut resolved: BTreeSet<_> = p
            .facts
            .iter()
            .filter(|f| f.origin != "derived")
            .map(|f| f.id.as_str())
            .collect();
        loop {
            let n = resolved.len();
            for f in &p.facts {
                if f.support.iter().all(|id| resolved.contains(id.as_str())) {
                    resolved.insert(f.id.as_str());
                }
            }
            if n == resolved.len() {
                break;
            }
        }
        if resolved.len() != facts.len() {
            return Err(invalid("推导事实存在循环依赖"));
        }
        for part in &p.parts {
            if !text(&part.scope)
                || !(p.semantic_version >= 2 && models::valid_goal(&part.goal)) && !matches!(
                    part.goal.as_str(),
                    "min_path"
                        | "min_perimeter"
                        | "min_area"
                        | "max"
                        | "prove"
                        | "construct"
                        | "coordinate"
                        | "perimeter"
                        | "area"
                        | "angle"
                        | "length"
                        | "recognize"
                        | "definition"
                        | "recall_properties"
                        | "calculate"
                        | "factor"
                        | "parameter"
                        | "domain"
                        | "model"
                        | "unknown"
                )
                || part.conditions.len() > 100
                || part.routes.len() > 20
            {
                return Err(invalid("分问目标无效"));
            }
            let mut ids = BTreeSet::new();
            for r in &part.routes {
                if !text(&r.id)
                    || !ids.insert(&r.id)
                    || r.core_actions.is_empty()
                    || r.core_actions.len() > 20
                    || r.theorems.len() > 30
                    || r.facts.iter().any(|id| !facts.contains(id.as_str()))
                    || !matches!(r.status.as_str(), "checked" | "uncertain")
                    || r.status == "checked"
                        && (part.goal == "unknown" || r.checks.is_empty() || r.facts.is_empty())
                    || r.core_actions
                        .iter()
                        .chain(&r.theorems)
                        .chain(&r.checks)
                        .chain(&r.support_steps)
                        .any(|s| !text(s))
                {
                    return Err(invalid("解题路线缺少可核验支撑或状态无效"));
                }
            }
        }
        if p.status == "usable"
            && p.semantic_version < 2 && !p
                .parts
                .iter()
                .any(|part| part.routes.iter().any(|r| r.status == "checked"))
        {
            return Err(invalid("可用描述至少包含一条已检验路线"));
        }
        for a in &p.anchors {
            if !anchors()
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["id"] == a.id)
                || !scopes.contains(a.scope.as_str())
                || !matches!(
                    a.relation.as_str(),
                    "exact_variant" | "component_of" | "related"
                )
            {
                return Err(invalid("母题关联不存在或作用域无效"));
            }
        }
        if let Some(d) = &p.solution_draft {
            validate_draft(d)?;
            if p.status == "usable" && matches!(d.verification.as_str(), "conflict" | "uncertain") {
                return Err(invalid("有冲突的解析不可标为可用"));
            }
        }
    }
    Ok(())
}

fn validate_draft(d: &Draft) -> Result<(), CoreError> {
    if d.html.trim().is_empty()
        || d.html.len() > 1_000_000
        || !matches!(
            d.origin.as_str(),
            "blind_solve" | "source_solution" | "no_reference_solve"
        )
        || !matches!(
            d.verification.as_str(),
            "reference_agrees" | "self_checked" | "source_extracted" | "conflict" | "uncertain"
        )
    {
        return Err(invalid("解析草稿来源或校验状态无效"));
    }
    crate::content_exchange::validate_answer_markup(&d.html)?;
    quality::draft(&d.html)?;
    crate::question_edit::sanitize_edit_html(&d.html)?;
    if d.html.contains(NOTE) {
        return Err(invalid("AI备注由展示边界添加，不应写入草稿"));
    }
    Ok(())
}

// Ignore presentation attributes and page geometry, retain ordered mathematics,
// choices and figure bytes. Never include answers, tags or source identities.
fn semantic(
    n: &Node,
    assets: &Path,
    hashes: &mut BTreeMap<String, String>,
    flatten: bool,
) -> Result<Value, CoreError> {
    if export_tree::SKIP_TAGS.contains(&n.tag.as_str()) {
        return Ok(Value::Null);
    }
    if n.tag == "svg" {
        return Ok(json!(["svg", hash(n.serialize().as_bytes())]));
    }
    if n.tag == "img" {
        let src = n.attr("src").ok_or_else(|| invalid("题图缺少src"))?;
        let name = src.trim_start_matches('/');
        crate::course_validation::asset_name(name, false)?;
        let file = assets.join(
            name.strip_prefix("assets/")
                .ok_or_else(|| invalid("仅接受批准题图"))?,
        );
        let h = cache::asset_hash(&file)?;
        hashes.insert(format!("/{name}"), h.clone());
        return Ok(json!(["img", h]));
    }
    let mut values = vec![];
    for ch in &n.children {
        match ch {
            Tree::Text(t) => {
                let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
                if !t.is_empty() {
                    values.push(json!(t));
                }
            }
            Tree::Element(n) => {
                let v = semantic(n, assets, hashes,flatten)?;
                // A transparent div can wrap any number of blocks, not just one.
                // Splice its ordered children; keep every paragraph/math/table node.
                if flatten && n.tag=="div" && n.attrs.iter().all(|(k,_)|k=="style") {
                    if let Some(children)=v.get(2).and_then(Value::as_array){values.extend(children.iter().cloned());}
                }else if !v.is_null(){values.push(v);}
            }
        }
    }
    let role = if ["root", "div", "span", "section", "p"].contains(&n.tag.as_str()) {
        "container"
    } else {
        &n.tag
    };
    let attrs: BTreeMap<_, _> = n
        .attrs
        .iter()
        .filter(|(k, _)| {
            [
                "open",
                "close",
                "separators",
                "mathvariant",
                "rowspan",
                "colspan",
                "notation",
            ]
            .contains(&k.as_str())
        })
        .cloned()
        .collect();
    Ok(json!([role, attrs, values]))
}
pub fn content_digest(
    q: &Value,
    assets: &Path,
) -> Result<(String, BTreeMap<String, String>), CoreError> {
    let htmls: Vec<&str> = q["pages"]
        .as_array()
        .filter(|a| !a.is_empty())
        .map(|a| a.iter().filter_map(|p| p["html"].as_str()).collect())
        .unwrap_or_else(|| vec![q["stem_html"].as_str().unwrap_or("")]);
    let key = cache::digest_key(&htmls, assets);
    if let Some(value) = cache::cached_digest(&key, assets) { return Ok(value); }
    let mut hashes = BTreeMap::new();
    let mut bodies = vec![];
    for html in htmls {
        bodies.push(semantic(
            &export_tree::parse(&crate::answer_slots::normalize_html(html).html),
            assets,
            &mut hashes,true,
        )?);
    }
    let value = (hash(serde_json::to_vec(&json!({"digest_version":1,"body":bodies}))?), hashes);
    cache::store_digest(key, assets, &value);
    Ok(value)
}
fn legacy_digest(q:&Value,assets:&Path)->Result<String,CoreError>{
    let htmls:Vec<&str>=q["pages"].as_array().filter(|a|!a.is_empty())
        .map(|a|a.iter().filter_map(|p|p["html"].as_str()).collect()).unwrap_or_else(||vec![q["stem_html"].as_str().unwrap_or("")]);
    let mut hashes=BTreeMap::new();let mut bodies=vec![];
    for h in htmls {bodies.push(semantic(&export_tree::parse(&crate::answer_slots::normalize_html(h).html),assets,&mut hashes,false)?);}
    Ok(hash(serde_json::to_vec(&json!({"digest_version":1,"body":bodies}))?))
}
fn source_basis(q:&Value)->String {
    let htmls:Vec<&str>=q["pages"].as_array().filter(|a|!a.is_empty())
        .map(|a|a.iter().filter_map(|p|p["html"].as_str()).collect())
        .unwrap_or_else(||vec![q["stem_html"].as_str().unwrap_or("")]);
    hash(serde_json::to_vec(&(1,htmls)).unwrap())
}
/// Verified before/after binding for a sanctioned, in-place asset normalization.
pub(crate) struct AssetRebinding {
    old_digest: String,
    old_legacy_digest: String,
    old_asset_hashes: BTreeMap<String, String>,
    old_answer_digest: String,
    old_source_basis: String,
    pub(crate) new_digest: String,
    pub(crate) new_asset_hashes: BTreeMap<String, String>,
    new_answer_digest: String,
    new_source_basis: String,
}

impl AssetRebinding {
    pub(crate) fn new(before: &Value, after: &Value, assets: &Path) -> Result<Self, CoreError> {
        let (old_digest, old_asset_hashes) = content_digest(before, assets)?;
        let (new_digest, new_asset_hashes) = content_digest(after, assets)?;
        Ok(Self {
            old_digest,
            old_asset_hashes,
            old_legacy_digest: legacy_digest(before, assets)?,
            old_answer_digest: answer_digest(before),
            old_source_basis: source_basis(before),
            new_digest,
            new_asset_hashes,
            new_answer_digest: answer_digest(after),
            new_source_basis: source_basis(after),
        })
    }

    pub(crate) fn matches_digest(&self, previous: &str) -> bool {
        previous == self.old_digest || previous == self.old_legacy_digest
    }

    pub(crate) fn matches_endpoint(&self, digest: &str, assets: &BTreeMap<String, String>) -> bool {
        self.matches_digest(digest) && *assets == self.old_asset_hashes
    }

    pub(crate) fn refresh_digest(&self, digest: &mut Value) -> bool {
        if digest.as_str().is_some_and(|old| old != self.new_digest && self.matches_digest(old)) {
            *digest = self.new_digest.clone().into();
            return true;
        }
        false
    }

    pub(crate) fn refresh_profile(&self, stored: &mut Value) -> Result<bool, CoreError> {
        let profile = &stored["profile"];
        if stored["state"] == "stale" || !profile["content_digest"].as_str().is_some_and(|digest| {
            self.matches_digest(digest)
        }) || profile["asset_hashes"] != serde_json::to_value(&self.old_asset_hashes)? {
            return Ok(false);
        }
        // Match the existing runtime binding, including the canonical fallback for
        // layout-only differences and legacy sidecars.
        let old_basis = stored["source_basis"].as_str();
        let canonical = stored["canonical_digest"].as_str();
        if old_basis != Some(&self.old_source_basis)
            && !canonical.map_or_else(|| self.matches_digest(profile["content_digest"].as_str().unwrap()),
                |digest| digest == self.old_digest)
        {
            return Ok(false);
        }

        let answer_matches = profile["answer_digest"] == self.old_answer_digest;
        let previous = stored.clone();
        stored["profile"]["content_digest"] = self.new_digest.clone().into();
        stored["profile"]["asset_hashes"] = serde_json::to_value(&self.new_asset_hashes)?;
        if answer_matches {
            stored["profile"]["answer_digest"] = self.new_answer_digest.clone().into();
        }
        stored["canonical_digest"] = self.new_digest.clone().into();
        stored["source_basis"] = self.new_source_basis.clone().into();
        Ok(*stored != previous)
    }
}
fn binding_current(q:&Value,p:&StoredProfile,assets:&Path,checked:&mut HashMap<String,Option<String>>,batch:Option<&cache::AssetBatch>)->bool {
    binding_with_basis(q,p,assets,checked,batch,&source_basis(q))
}
fn binding_with_basis<P:std::borrow::Borrow<Profile>>(q:&Value,p:&StoredProfile<P>,assets:&Path,checked:&mut HashMap<String,Option<String>>,batch:Option<&cache::AssetBatch>,basis:&str)->bool {
    let profile=p.profile.borrow();
    if p.source_basis.as_deref()==Some(basis) {
        return profile.asset_hashes.iter().all(|(name,expected)| {
            let actual=checked.entry(name.clone()).or_insert_with(|| {
                let relative=name.strip_prefix("/assets/")?;
                crate::course_validation::asset_name(&format!("assets/{relative}"),false).ok()?;
                batch.map(|b|b.hash(relative)).unwrap_or_else(||cache::asset_hash(&assets.join(relative))).ok()
            });
            actual.as_ref()==Some(expected)
        });
    }
    let canonical=content_digest(q,assets).map(|v|v.0).ok();
    canonical.as_deref()==Some(p.canonical_digest.as_deref().unwrap_or(&profile.content_digest))
        || p.canonical_digest.is_none() && legacy_digest(q,assets).ok().as_deref()==Some(&profile.content_digest)
}
pub fn answer_digest(q: &Value) -> String {
    hash(q["answer_html"].as_str().unwrap_or("").trim().as_bytes())
}
fn assets_for(db: &Connection) -> Result<PathBuf, CoreError> {
    let path: String = db.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |r| r.get(0),
    )?;
    Ok(Path::new(&path)
        .parent()
        .unwrap_or(Path::new("."))
        .join("assets"))
}

/// Preserve nested task labels without treating formula operands as task labels.
fn scopes(q: &Value) -> Vec<String> {
    scopes::all_scopes(q)
}
fn read<T: serde::de::DeserializeOwned>(
    db: &Connection,
    table: &str,
    key: &str,
) -> Result<Option<T>, CoreError> {
    let mut stmt = db.prepare_cached(&format!("SELECT payload FROM {table} WHERE id=?"))?;
    let mut rows = stmt.query([key])?;
    let Some(row) = rows.next()? else { return Ok(None); };
    let value = row.get_ref(0)?;
    let payload = if table == "solution_drafts" {
        decode_draft_payload(value, MAX_DRAFT_BYTES)?
    } else {
        Cow::Borrowed(value.as_str().map_err(|_| invalid("检索记录不是文本"))?)
    };
    Ok(Some(serde_json::from_str(&payload)?))
}

pub(crate) const MAX_DRAFT_BYTES: usize = 16 * 1024 * 1024;

pub(crate) fn decode_draft_payload(value: ValueRef<'_>, limit: usize) -> Result<Cow<'_, str>, CoreError> {
    let limit = limit.min(MAX_DRAFT_BYTES);
    let bytes = match value {
        ValueRef::Text(bytes) if bytes.len() <= limit => Cow::Borrowed(bytes),
        ValueRef::Blob(bytes) if bytes.starts_with(&[0x1f, 0x8b]) => {
            let mut decoder = flate2::bufread::GzDecoder::new(bytes);
            let mut raw = Vec::new();
            decoder.by_ref().take(limit as u64 + 1).read_to_end(&mut raw)
                .map_err(|e| invalid(format!("草稿 gzip 无效：{e}")))?;
            if raw.len() > limit || !decoder.into_inner().is_empty() {
                return Err(invalid("草稿超出解压限制或 gzip 包含多余数据"));
            }
            Cow::Owned(raw)
        }
        _ => return Err(invalid("草稿存储格式无效或超出长度限制")),
    };
    match bytes {
        Cow::Borrowed(raw) => Ok(Cow::Borrowed(std::str::from_utf8(raw).map_err(|e| invalid(e.to_string()))?)),
        Cow::Owned(raw) => Ok(Cow::Owned(String::from_utf8(raw).map_err(|e| invalid(e.to_string()))?)),
    }
}

pub(crate) fn encode_draft_payload(payload: &str) -> Result<Vec<u8>, CoreError> {
    if payload.len() > MAX_DRAFT_BYTES {
        return Err(invalid("草稿超过存储长度限制"));
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(payload.as_bytes())?;
    Ok(encoder.finish()?)
}

/// Measure logical payload savings, optionally converting legacy records in the caller's transaction.
pub(crate) fn compress_legacy_drafts(db: &Connection, apply: bool) -> Result<(usize, u64), CoreError> {
    if !crate::curriculum::exists(db, "solution_drafts")? {
        return Ok((0, 0));
    }
    let mut cursor = None::<i64>;
    let mut count = 0;
    let mut savings = 0i64;
    loop {
        let previous = cursor;
        let sql = if cursor.is_some() {
            "SELECT rowid,payload FROM solution_drafts WHERE rowid>? AND typeof(payload)='text' ORDER BY rowid LIMIT 32"
        } else {
            "SELECT rowid,payload FROM solution_drafts WHERE typeof(payload)='text' ORDER BY rowid LIMIT 32"
        };
        let mut stmt = db.prepare_cached(sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(cursor))?;
        let mut updates = Vec::new();
        while let Some(row) = rows.next()? {
            let row_id = row.get(0)?;
            let raw = decode_draft_payload(row.get_ref(1)?, MAX_DRAFT_BYTES)?;
            let compressed = encode_draft_payload(&raw)?;
            savings += raw.len() as i64 - compressed.len() as i64;
            count += 1;
            cursor = Some(row_id);
            if apply {
                updates.push((row_id, compressed));
            }
        }
        drop(rows);
        if apply {
            let mut write = db.prepare_cached("UPDATE solution_drafts SET payload=? WHERE rowid=?")?;
            for (id, compressed) in updates {
                write.execute(params![compressed, id])?;
            }
        }
        if cursor == previous {
            break;
        }
    }
    Ok((count, savings.max(0) as u64))
}

fn write<T: Serialize>(db: &Connection, table: &str, key: &str, v: &T) -> Result<(), CoreError> {
    let raw = serde_json::to_string(v)?;
    let mut stmt = db.prepare_cached(&format!(
        "INSERT INTO {table}(id,payload) VALUES (?,?) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload"
    ))?;
    if table == "solution_drafts" {
        stmt.execute(params![key, encode_draft_payload(&raw)?])?;
    } else {
        stmt.execute(params![key, raw])?;
    }
    Ok(())
}
fn question_by_source(db: &Connection, key: &str) -> Result<Value, CoreError> {
    let id = db
        .query_row("SELECT id FROM questions WHERE source_key=?", [key], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| invalid("来源标识在题库中不存在"))?;
    question_record(db, id)
}
pub(crate) fn current_profile(
    db: &Connection,
    q: &Value,
    assets: &Path,
) -> Result<Option<StoredProfile>, CoreError> {
    let Some(mut stored) = read::<StoredProfile>(
        db,
        "retrieval_profiles",
        q["source_key"].as_str().unwrap_or(""),
    )?
    else {
        return Ok(None);
    };
    if !binding_current(q,&stored,assets,&mut HashMap::new(),None) {
        stored.state = "stale".into();
    }
    Ok(Some(stored))
}
pub(crate) fn refresh_question(db: &Connection, q: &Value) -> Result<(), CoreError> {
    let assets = assets_for(db)?;
    if let Some(p) = current_profile(db, q, &assets)? {
        if p.state == "stale" {
            write(db, "retrieval_profiles", &p.profile.source_key, &p)?;
            if let Some(mut d) = read::<StoredDraft>(db, "solution_drafts", &p.profile.source_key)?
            {
                if d.state == "pending" {
                    d.state = "stale".into();
                    write(db, "solution_drafts", &p.profile.source_key, &d)?;
                }
            }
        }
    }
    Ok(())
}
pub(crate) fn effective_answer(
    db: &Connection,
    q: &Value,
    assets: &Path,
) -> Result<Option<String>, CoreError> {
    if let Some(a) = q["answer_html"].as_str().filter(|a| !a.trim().is_empty()) {
        return Ok(Some(a.into()));
    }
    let key = q["source_key"].as_str().unwrap_or("");
    if let Some(d) = read::<StoredDraft>(db, "solution_drafts", key)? {
        if d.state == "pending"
            && current_profile(db, q, assets)?.is_some_and(|p| {
                p.state == "usable" && p.profile.profile_revision == d.profile_revision
                    && p.profile.content_digest == d.content_digest
            })
        {
            return Ok(Some(format!("<p>{NOTE}</p>{}", d.draft.html)));
        }
    }
    Ok(None)
}
pub(crate) fn prepare_export(
    db: &Connection,
    q: &mut Value,
    assets: &Path,
    teacher: bool,
) -> Result<(), CoreError> {
    let answer = if teacher {
        effective_answer(db, q, assets)?
    } else {
        None
    };
    if let Some(o) = q.as_object_mut() {
        for k in [
            "answer_html",
            "latex",
            "notes",
            "solution_draft",
            "retrieval_profile",
            "solution_drafts",
            "retrieval_profiles",
            "recommendation_edges",
        ] {
            o.remove(k);
        }
    }
    if let Some(a) = answer {
        q["answer_html"] = a.into();
    }
    Ok(())
}
fn preview(db: &Connection, s: &Sidecar, assets: &Path) -> Result<Value, CoreError> {
    validate(s)?;
    let mut items = vec![];
    let mut baselines = vec![];
    for p in &s.entries {
        let q = question_by_source(db, &p.source_key)?;
        quality::bound(&q,p)?;
        let (digest, hashes) = content_digest(&q, assets)?;
        let old = read::<StoredProfile>(db, "retrieval_profiles", &p.source_key)?;
        let mut incoming = p.clone();
        incoming.solution_draft = None;
        let old_draft = read::<StoredDraft>(db, "solution_drafts", &p.source_key)?;
        let same = old.as_ref().is_some_and(|v| v.profile == incoming)
            && p.solution_draft.as_ref().is_none_or(|d| {
                old_draft
                    .as_ref()
                    .is_some_and(|v| v.draft == *d && v.profile_revision == p.profile_revision)
            });
        let conflict = !same
            && ((p.binding_mode == "revision" && q["revision"] != p.expected_revision)
                || digest != p.content_digest && legacy_digest(&q,assets)? != p.content_digest
                || hashes != p.asset_hashes
                || answer_digest(&q) != p.answer_digest
                || old
                    .as_ref()
                    .is_some_and(|v| v.profile.profile_revision >= p.profile_revision));
        if let Some(d) = &p.solution_draft {
            crate::content_exchange::validate_answer_html(&d.html, assets)?;
        }
        let allowed = scopes(&q);
        if p.parts
            .iter()
            .any(|part| part.scope != "整题" && !allowed.contains(&part.scope))
        {
            return Err(invalid("检索描述分问与正文不一致"));
        }
        baselines.push(json!([
            q["source_key"],
            q["revision"],
            digest,
            answer_digest(&q),
            old
        ]));
        items.push(json!({"id":q["id"],"source_key":p.source_key,"status":if conflict{"conflict"}else if same{"unchanged"}else{&p.status},"has_draft":p.solution_draft.is_some(),"draft_summary":p.solution_draft.as_ref().map(|d|crate::export_tree::parse(&d.html).text().chars().take(160).collect::<String>()),"reasons":p.reasons}));
    }
    Ok(
        json!({"token":hash(serde_json::to_vec(&json!([s,baselines]))?),"items":items,"conflicts":items.iter().filter(|v|v["status"]=="conflict").count()}),
    )
}
/// Called after parsing has passed all strict format and export checks.
pub fn validation_summary(s: &Sidecar) -> Value {
    let mut report=quality::StyleReport::default();
    for p in &s.entries { report.entry(p,None); }
    report.finish(s.entries.len(),false)
}

impl Workspace {
    /// Reads every source page without changing the question or enrichment tables.
    pub fn retrieval_validate_source(&self,s:&Sidecar)->Result<Value,CoreError>{
        validate(s)?;
        let db=self.connection()?;
        let mut report=quality::StyleReport::default();
        for p in &s.entries {
            let q=question_by_source(&db,&p.source_key)?;quality::bound(&q,p)?;
            report.entry(p,Some(&q));
            if s.version >= 2 {
                edges::bound(&q,&p.content_digest,&p.asset_hashes,&self.config().assets_path())?;
                if answer_digest(&q)!=p.answer_digest {return Err(invalid("原答案摘要不一致"));}
            }
        }
        Ok(report.finish(s.entries.len(),true))
    }
    pub fn retrieval_preview(&self, s: &Sidecar) -> Result<Value, CoreError> {
        {
            let db = self.connection()?;
            preview(&db, s, &self.config().assets_path())
        }
    }
    pub fn retrieval_apply(&self, s: &Sidecar, token: &str) -> Result<Value, CoreError> {
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let plan = preview(&tx, s, &self.config().assets_path())?;
        if plan["token"] != token || plan["conflicts"] != 0 {
            return Err(invalid("检索描述预览已变化或有版本冲突，请重新预览"));
        }
        let mut count = 0;
        for (p, item) in s.entries.iter().zip(plan["items"].as_array().unwrap()) {
            if item["status"] == "unchanged" {
                let mut old=read::<StoredProfile>(&tx,"retrieval_profiles",&p.source_key)?.unwrap();
                if old.source_basis.is_none() {
                    old.source_basis=Some(source_basis(&question_by_source(&tx,&p.source_key)?));
                    write(&tx,"retrieval_profiles",&p.source_key,&old)?;
                }
                if old.canonical_digest.is_none() {
                    old.canonical_digest=Some(content_digest(&question_by_source(&tx,&p.source_key)?,&self.config().assets_path())?.0);
                    write(&tx,"retrieval_profiles",&p.source_key,&old)?;
                }
                continue;
            }
            let mut profile = p.clone();
            profile.solution_draft = None;
            // Keep source input for byte-semantic idempotence; draft authority is only in solution_drafts.
            let q_row = question_by_source(&tx, &p.source_key)?;
            let stored = StoredProfile {
                profile: profile.clone(),
                state: p.status.clone(),
                source_basis: Some(source_basis(&q_row)),
                canonical_digest: Some(content_digest(&q_row, &self.config().assets_path())?.0),
            };
            write(&tx, "retrieval_profiles", &p.source_key, &stored)?;
            if let Some(qid) = q_row["id"].as_i64() {
                crate::curriculum::project(&tx, qid, &q_row)?;
                crate::projection::refresh_search_text(&tx, Some(qid))?;
            }
            if let Some(draft) = &p.solution_draft {
                let old = read::<StoredDraft>(&tx, "solution_drafts", &p.source_key)?;
                if old
                    .as_ref()
                    .is_none_or(|d| !matches!(d.state.as_str(), "adopted" | "rejected"))
                {
                    write(
                        &tx,
                        "solution_drafts",
                        &p.source_key,
                        &StoredDraft {
                            source_key: p.source_key.clone(),
                            content_digest: p.content_digest.clone(),
                            profile_revision: p.profile_revision,
                            draft: draft.clone(),
                            state: if p.status == "usable" {
                                "pending"
                            } else {
                                "blocked"
                            }
                            .into(),
                        },
                    )?;
                }
            }
            count += 1;
        }
        if count > 0 {
            clusters::rebuild(&tx)?;
            crate::workspace::bump_workspace_revision(&tx)?;
        }
        tx.commit()?;
        Ok(json!({"applied":count,"unchanged":s.entries.len()-count}))
    }
    pub fn retrieval_question(&self, id: i64) -> Result<Value, CoreError> {
        let db = self.connection()?;
        let q = question_record(&db, id)?;
        let profile = current_profile(&db, &q, &self.config().assets_path())?;
        let mut draft = read::<StoredDraft>(
            &db,
            "solution_drafts",
            q["source_key"].as_str().unwrap_or(""),
        )?;
        if profile.as_ref().is_some_and(|p| p.state == "stale") {
            if let Some(d) = draft.as_mut().filter(|d| d.state == "pending") { d.state = "stale".into(); }
        }
        let (digest, hashes) = content_digest(&q, &self.config().assets_path())?;
        let model_labels = crate::projection::preview_models_for_source_key(
            &db,
            q["source_key"].as_str().unwrap_or(""),
        )?;
        Ok(
            json!({"id":id,"source_key":q["source_key"],"expected_revision":q["revision"],"content_digest":digest,"asset_hashes":hashes,"answer_digest":answer_digest(&q),"scopes":scopes(&q),"profile":profile,"draft":draft,"model_labels":model_labels,"teacher_answer_html":effective_answer(&db,&q,&self.config().assets_path())?}),
        )
    }
    pub fn retrieval_export(&self, ids: &[i64]) -> Result<Value, CoreError> {
        if ids.is_empty() || ids.len() > 10000 {
            return Err(invalid("请选择1至10000题"));
        }
        let db = self.connection()?;
        let mut entries = vec![];
        for id in ids {
            let q = question_record(&db, *id)?;
            let (digest, hashes) = content_digest(&q, &self.config().assets_path())?;
            let old = read::<StoredProfile>(
                &db,
                "retrieval_profiles",
                q["source_key"].as_str().unwrap_or(""),
            )?;
            entries.push(json!({"id":id,"source_key":q["source_key"],"expected_revision":q["revision"],"binding_mode":"revision","profile_revision":old.map_or(1,|p|p.profile.profile_revision+1),"content_digest":digest,"asset_hashes":hashes,"answer_digest":answer_digest(&q),"pages":q["pages"],"stem_html":q["stem_html"],"source_semantic_text":semantic_text(&quality::source_html(&q)),"reference_answer_html":q["answer_html"]}));
        }
        Ok(json!({"format":"math-bank-retrieval-input","version":1,"entries":entries}))
    }
    pub fn solution_review(&self, r: &Review) -> Result<Value, CoreError> {
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let q = question_record(&tx, r.id)?;
        if q["source_key"] != r.source_key
            || q["revision"] != r.expected_revision
            || content_digest(&q, &self.config().assets_path())?.0 != r.content_digest
        {
            return Err(invalid("题目身份、版本或正文已变化，请刷新审核"));
        }
        let mut d = read::<StoredDraft>(&tx, "solution_drafts", &r.source_key)?
            .ok_or_else(|| invalid("无AI解析草稿"))?;
        if d.state != "pending"
            || d.profile_revision != r.profile_revision
            || !current_profile(&tx, &q, &self.config().assets_path())?.is_some_and(|p| {
                p.state == "usable" && p.profile.profile_revision == d.profile_revision
                    && p.profile.content_digest == d.content_digest
            })
        {
            return Err(invalid("草稿已被处理或过期"));
        }
        if r.action == "adopt" {
            if q["answer_html"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
            {
                return Err(invalid("已有正式答案，AI草稿不得覆盖原稿答案"));
            }
            let html = r.html.as_deref().unwrap_or(&d.draft.html);
            crate::content_exchange::validate_answer_html(html, &self.config().assets_path())?;
            if html.trim().is_empty() || html.contains(NOTE) {
                return Err(invalid("正式答案不能为空或包含AI备注"));
            }
            let changes = json!({"answer_html":html,"answer_reviewed":true});
            let mut updated = crate::question_edit::normalize_question_edit(
                &q,
                changes.as_object().unwrap(),
                &self.config().assets_path(),
            )?;
            updated["revision"] = r
                .expected_revision
                .checked_add(1)
                .ok_or_else(|| invalid("revision溢出"))?
                .into();
            updated["updated_at"] = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .map_err(|e| invalid(e.to_string()))?
                .into();
            updated.as_object_mut().unwrap().remove("id");
            tx.execute(
                "UPDATE questions SET payload=? WHERE id=?",
                params![crate::stem::encode(&updated)?, r.id],
            )?;
            crate::projection::project_question_tracking_catalog(&tx, r.id, &updated)?;
            d.state = "adopted".into();
        } else if r.action == "reject" {
            d.state = "rejected".into();
        } else {
            return Err(invalid("仅支持采纳或拒绝"));
        }
        write(&tx, "solution_drafts", &r.source_key, &d)?;
        crate::workspace::bump_workspace_revision(&tx)?;
        tx.commit()?;
        Ok(json!({"ok":true,"state":d.state}))
    }
    pub fn recommendation_feedback(&self, f: &Feedback) -> Result<Value, CoreError> {
        if f.original == f.candidate || !matches!(f.verdict.as_str(), "pair" | "part" | "reject") {
            return Err(invalid("纠偏选择无效"));
        }
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let a = question_record(&tx, f.original)?;
        let b = question_record(&tx, f.candidate)?;
        for (q, digest, scope) in [
            (&a, &f.original_digest, &f.original_scope),
            (&b, &f.candidate_digest, &f.candidate_scope),
        ] {
            if content_digest(q, &self.config().assets_path())?.0 != *digest
                || scope != "整题" && !scopes(q).contains(scope)
            {
                return Err(invalid("纠偏正文或作用域已变化"));
            }
        }
        write(
            &tx,
            "recommendation_feedback",
            &format!("{}:{}", f.original, f.candidate),
            f,
        )?;
        crate::workspace::bump_workspace_revision(&tx)?;
        tx.commit()?;
        Ok(json!({"ok":true}))
    }
}

pub(crate) fn validate_persisted(db: &Connection, max_payload: usize) -> Result<(), CoreError> {
    let exists: Vec<_> = TABLES
        .iter()
        .map(|t| crate::curriculum::exists(db, t))
        .collect::<Result<_, _>>()?;
    if exists.iter().all(|e| !*e) {
        return Ok(());
    }
    if exists[..3].iter().any(|e| !*e) {
        return Err(invalid("检索业务表不完整"));
    }
    for table in &TABLES[..3] {
        if !crate::curriculum::exists(db,table)? {continue;}
        let mut query = db.prepare(&format!("SELECT id,payload FROM {table}"))?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let value = row.get_ref(1)?;
            let raw = if *table == "solution_drafts" {
                decode_draft_payload(value, max_payload)?
            } else {
                Cow::Borrowed(value.as_str().map_err(|_| invalid("检索记录不是文本"))?)
            };
            match *table {
                "retrieval_profiles" => {
                    let p: StoredProfile = serde_json::from_str(&raw)?;
                    if key != p.profile.source_key
                        || p.profile.solution_draft.is_some()
                        || p.source_basis.as_ref().is_some_and(|s|!sha(s))
                        || p.canonical_digest.as_ref().is_some_and(|s|!sha(s))
                        || !matches!(
                            p.state.as_str(),
                            "usable" | "needs_review" | "abstained" | "stale"
                        )
                    {
                        return Err(invalid("检索记录身份或状态无效"));
                    }
                    validate(&Sidecar {
                        format: "math-bank-retrieval".into(),
                        version: if p.profile.semantic_version >= 2 { p.profile.semantic_version } else { 1 },
                        entries: vec![p.profile],
                    })?;
                }
                "solution_drafts" => {
                    let d: StoredDraft = serde_json::from_str(&raw)?;
                    if key != d.source_key
                        || !sha(&d.content_digest)
                        || d.profile_revision < 1
                        || !matches!(
                            d.state.as_str(),
                            "pending" | "blocked" | "stale" | "rejected" | "adopted"
                        )
                    {
                        return Err(invalid("草稿身份或状态无效"));
                    }
                    validate_draft(&d.draft)?;
                    crate::content_exchange::validate_answer_html(&d.draft.html, &assets_for(db)?)?;
                }
                _ => {
                    let f: Feedback = serde_json::from_str(&raw)?;
                    if key != format!("{}:{}", f.original, f.candidate)
                        || !sha(&f.original_digest)
                        || !sha(&f.candidate_digest)
                        || !matches!(f.verdict.as_str(), "pair" | "part" | "reject")
                    {
                        return Err(invalid("教师纠偏记录无效"));
                    }
                }
            }
        }
    }
    edges::validate_persisted(db)
}

pub(crate) fn read_profiles(db: &Connection) -> Result<(HashMap<i64,std::sync::Arc<Profile>>, BTreeSet<i64>), CoreError> {
    let assets = assets_for(db)?;
    let rows = cache::profile_rows(db)?;
    let mut result = HashMap::new();
    let mut quarantined = BTreeSet::new();
    let mut checked=HashMap::new();
    let batch=cache::AssetBatch::new(&assets).ok();
    for (id, question, p, basis) in rows.iter() {
        if matches!(p.state.as_str(),"usable"|"needs_review"|"abstained")
            && binding_with_basis(question,p,&assets,&mut checked,batch.as_ref(),basis) {
            if p.state=="usable" { result.insert(*id, p.profile.clone()); }
            else { quarantined.insert(*id); }
        }
    }
    Ok((result,quarantined))
}
pub(crate) fn track_read_cache(db:&Connection)->Result<(),CoreError>{cache::track(db)}
pub(crate) fn clear_read_cache(db:&Connection)->Result<(),CoreError>{cache::clear(db)}

pub(crate) fn compare(a: &Profile, b: &Profile) -> Option<crate::geometry_evidence::Decision> {
    if !features::domains_compatible(domain(a), domain(b)) { return None; }
    if a.semantic_version >= 2 || b.semantic_version >= 2 { return models::compare(a, b, true); }
    let mut best = None;
    for x in &a.parts {
        for y in &b.parts {
            let Some(difference) = vocabulary::conditions_compatible(x, y) else { continue; };
            for r in x.routes.iter().filter(|r| r.status == "checked") {
                for s in y.routes.iter().filter(|r| r.status == "checked") {
                    if !vocabulary::same_task_route(x, y, r, s) { continue; }
                    if x.goal != y.goal && !vocabulary::constant_base_path(x,y,r) { continue; }
                    let anchor = a.anchors.iter().find(|aa| {
                        aa.scope == x.scope
                            && aa.relation == "exact_variant"
                            && b.anchors.iter().any(|bb| {
                                bb.id == aa.id
                                    && bb.scope == y.scope
                                    && bb.relation == "exact_variant"
                            })
                    });
                    let anchor_text = anchor
                        .map(|a| {
                            format!(
                                "；教材例题：{}",
                                anchors()
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .find(|v| v["id"] == a.id)
                                    .and_then(|v| v["title"].as_str())
                                    .unwrap_or(&a.id)
                            )
                        })
                        .unwrap_or_default();
                    let calculation_difference=vocabulary::route_variation(r,s);
                    let decision = crate::geometry_evidence::Decision {
                        eligible: true,
                        conflict: false,
                        reason: format!(
                            "制包自检路线：{}；目标：{}{}{}",
                            vocabulary::route_label(r),
                            crate::geometry_evidence::goal_label(&x.goal),
                            anchor_text,
                            if difference || x.goal != y.goal { format!("；变式差异：{}", vocabulary::difference_label(x,y)) }
                            else if calculation_difference { "；辅助计算步骤不同".into() }else { String::new() }
                        ),
                        original_scope: x.scope.clone(),
                        candidate_scope: y.scope.clone(),
                        match_kind: if difference || x.goal != y.goal || calculation_difference {
                            "step_practice"
                        } else if a.parts.len() == 1
                            && b.parts.len() == 1
                            && x.scope == "整题"
                            && y.scope == "整题"
                        {
                            "whole_variant"
                        } else {
                            "part_variant"
                        }
                        .into(),
                    };
                    let level = match decision.match_kind.as_str(){"whole_variant"=>3,"part_variant"=>2,_=>1};
                    let key=(level,vocabulary::pairing_quality(x,y,r,s));
                    if best.as_ref().is_none_or(|(score,_): &(_, crate::geometry_evidence::Decision)| key>*score) { best=Some((key,decision)); }
                }
            }
        }
    }
    best.map(|(_,d)|d)
}
pub(crate) fn term_compatible(p:&Profile,term:&str)->bool{
    if p.semantic_version >= 2 {
        if let Some(scopes)=models::term_support(p,term){return !scopes.is_empty();}
        return true;
    }
    if crate::geometry_evidence::term_intent(term).is_some() {return !term_support(p,term).is_empty();}
    let has=|kind,code|vocabulary::contains_code(p,kind,code);
    let focus=crate::geometry_evidence::focused_concept(term);
    if focus==Some("perpendicular_bisector") {return has("conditions","perpendicular_bisector") || has("actions","perpendicular_bisector") || has("theorems","perpendicular_bisector");}
    if focus==Some("angle_bisector") {return has("conditions","bisector_given") || has("actions","bisect_angle") || has("theorems","bisector_test") || has("theorems","bisector_distance");}
    if focus==Some("hl") {return has("actions","congruence_hl") || has("theorems","hl");}
    true
}
/// Read-time inverted capability evidence from controlled, checked routes. Background
/// conditions alone cannot claim use of a theorem, nor its converse.
pub(crate) fn term_support(p:&Profile,term:&str)->Vec<String>{
    if p.semantic_version >= 2 {return models::term_support(p,term).unwrap_or_default();}
    use crate::geometry_evidence::TermIntent::*;
    let Some(intent)=crate::geometry_evidence::term_intent(term) else{return vec![];};
    p.parts.iter().filter(|part|part.routes.iter().any(|r|{
        let a=|s:&str|vocabulary::route_has(r,"actions",s);
        let t=|s:&str|vocabulary::route_has(r,"theorems",s);
        match intent {
            PerpendicularProperty=>a("perpendicular_bisector") && t("perpendicular_bisector") && part.goal!="construct",
            AngleProperty=>t("bisector_distance") && (a("distance_to_area") || a("area_to_distance") || a("construct_perpendiculars") || a("bisect_angle")),
            AngleTest=>t("bisector_test"),
            Hl=>t("hl") && a("congruence_hl"),
            CongruenceTest=>(a("criterion_check") && ["sas","sss","asa","aas"].iter().any(|s|t(s)))
                || ["sas","sss","asa","aas"].iter().any(|s|t(s) && a(&format!("congruence_{s}"))),
            IsoscelesProperty=>["isosceles_angles","isosceles_properties","equilateral_properties"].iter().any(|s|t(s))
                && (a("equal_sides_angles") || a("isosceles_axis") || a("case_isosceles")),
            ParallelogramProperty=>(t("parallelogram_properties") || t("parallelogram_diagonals"))
                && !a("definition_check")
                && (a("diagonal_bisection") || a("parallelogram_coordinates") || a("perimeter_substitute") || part.goal!="prove" && !a("parallelogram_test")),
            ParallelogramTest=>t("parallelogram_test") && a("parallelogram_test"),
        }
    })).map(|part|part.scope.clone()).collect()
}
pub(crate) fn domain(p: &Profile) -> &str { if p.semantic_version >= 2 {&p.domain}else{vocabulary::domain(p)} }
pub(crate) fn supported_decision(
    a: Option<&Profile>, b: Option<&Profile>, local: crate::geometry_evidence::Decision,
    local_a: &crate::geometry_evidence::Profile, local_b: &crate::geometry_evidence::Profile,
) -> crate::geometry_evidence::Decision {
    let semantic=a.zip(b).and_then(|(a,b)|compare(a,b));
    supported_with_semantic(a,b,local,local_a,local_b,semantic)
}
fn supported_with_semantic(
    a:Option<&Profile>,b:Option<&Profile>,local:crate::geometry_evidence::Decision,
    local_a:&crate::geometry_evidence::Profile,local_b:&crate::geometry_evidence::Profile,
    semantic:Option<crate::geometry_evidence::Decision>,
)->crate::geometry_evidence::Decision{
    let deny = |reason: &str| crate::geometry_evidence::Decision {
        eligible:false, conflict:true, reason:reason.into(), original_scope:"整题".into(), candidate_scope:"整题".into(), match_kind:"insufficient".into()
    };
    let whole_text = || crate::geometry_evidence::Decision {
        eligible: true, conflict: false, reason: String::new(),
        original_scope: "整题".into(), candidate_scope: "整题".into(), match_kind: "text_reference".into(),
    };
    match (a,b) {
        (Some(a),Some(b)) => {
            if let Some(d) = semantic { return d; }
            if domain(a) == "geometry" || domain(b) == "geometry" {
                let mut d=deny("制包自检路线未达到默认配练门槛，教材词条契合须单独核验");
                d.conflict=domain(a)!=domain(b);
                return d;
            }
            if a.semantic_version >= 2 && b.semantic_version >= 2 {
                if models::is_concept_only(a) != models::is_concept_only(b)
                    || !models::shares_compatible_primary_model_and_goal(a, b)
                {
                    let mut d = deny("V2代数模型或任务目标不一致，暂不经文本回退默认配练");
                    d.conflict = false;
                    return d;
                }
            }
            // Validated algebra profiles override visual-background heuristics. Lexical/formula
            // evidence still has to pass the normal ranking threshold (no zero-score promotion).
            whole_text()
        }
        (Some(p),None)|(None,Some(p)) => {
            let other = if a.is_some() { local_b } else { local_a };
            if domain(p) == "geometry" {
                let mut d = deny("仅一侧有检验路线，旧题条件不足以确认同类；可浏览教材参考");
                d.conflict = !other.geometry;
                return d;
            }
            if p.semantic_version >= 2 && models::is_concept_only(p) {
                let mut d = deny("概念定义题暂不经文本回退直接配练");
                d.conflict = other.geometry;
                return d;
            }
            if !other.geometry {
                return whole_text();
            }
            deny("旧题领域或任务与制包描述不一致")
        }
        _ => local,
    }
}

pub(crate) struct ReadContext {
    // One source and one immutable rejection set per request.
    semantic:std::cell::RefCell<HashMap<(i64,bool,bool),Option<crate::geometry_evidence::Decision>>>,
    pub profiles: HashMap<i64,std::sync::Arc<Profile>>,
    pub quarantined: BTreeSet<i64>,
    pub feedback: HashMap<i64, crate::geometry_evidence::Decision>,
    pub edges: HashMap<i64, crate::geometry_evidence::Decision>,
    pub equivalent_edges: BTreeSet<i64>,
    pub inferred_edges: HashMap<i64, crate::geometry_evidence::Decision>,
    pub inferred_equivalent: BTreeSet<i64>,
    pub edge_rejections: edges::ScopeRejections,
    pub reverse_text_veto: BTreeSet<i64>,
}
impl ReadContext {
    pub fn load(db: &Connection, id: i64) -> Result<Self, CoreError> {
        let (profiles, quarantined) = read_profiles(db)?;
        let feedback = feedback_decisions(db, id)?;
        let edges::Judgements {
            selected: edges,
            equivalent: equivalent_edges,
            mut rejected,
            reverse_text_veto,
        } = edges::decisions(db, id, &profiles)?;
        let clusters::InferredJudgements {
            selected: inferred_edges,
            equivalent: inferred_equivalent,
            rejected: inferred_rejected,
        } = clusters::inferred_decisions(
            db,
            id,
            &profiles,
            &quarantined,
            &edges,
            &rejected,
            &feedback,
        )?;
        for (other, scopes) in inferred_rejected {
            rejected.entry(other).or_default().extend(scopes);
        }
        Ok(Self {
            semantic: Default::default(),
            edges,
            equivalent_edges,
            inferred_edges,
            inferred_equivalent,
            edge_rejections: rejected,
            reverse_text_veto,
            profiles,
            quarantined,
            feedback,
        })
    }
    pub fn semantic_pair(&self,id:i64,other:i64,filtered:bool,automatic:bool)->Option<crate::geometry_evidence::Decision>{
        let rejected=self.edge_rejections.get(&other).filter(|set|filtered && !set.is_empty());
        self.semantic.borrow_mut().entry((other,rejected.is_some(),automatic)).or_insert_with(||{
            let (a,b)=self.profiles.get(&id).zip(self.profiles.get(&other))?;
            if automatic && rejected.is_none(){compare(a,b)}
            else {models::compare_filtered(a,b,automatic,&|x,y|edges::scope_allowed(rejected,x,y))}
        }).clone()
    }
    pub fn fallback(&self,id:i64,other:i64,a:&crate::geometry_evidence::Profile,b:&crate::geometry_evidence::Profile)->crate::geometry_evidence::Decision {
        let left=self.profiles.get(&id).map(AsRef::as_ref);
        let right=self.profiles.get(&other).map(AsRef::as_ref);
        let rejected=self.edge_rejections.get(&other);
        let d=if rejected.is_some_and(|set|!set.is_empty()){
            edges::fallback(left,right,a,b,rejected)
        }else{
            supported_with_semantic(left,right,crate::geometry_evidence::compare(a,b),a,b,self.semantic_pair(id,other,false,true))
        };
        if d.match_kind == "text_reference" && self.reverse_text_veto.contains(&other) {
            return crate::geometry_evidence::Decision {
                eligible: false, conflict: false,
                reason: "反向已有精判拒绝，暂不经文本回退默认配练".into(),
                original_scope: "整题".into(), candidate_scope: "整题".into(),
                match_kind: "insufficient".into(),
            };
        }
        d
    }
}

pub(crate) fn related(db: &Connection, id: i64, limit: usize, context: &ReadContext, selected: &[i64]) -> Result<Vec<Value>, CoreError> {
    let profiles = &context.profiles;
    let mut result = vec![];
    let feedback = &context.feedback;
    if context.quarantined.contains(&id){return Ok(result);}
    let original=profiles.get(&id);
    let mut unjudged_references=0;
    let v2_source = original.is_some_and(|p| p.semantic_version >= 2);
    let mut ids: Vec<i64> = if v2_source {
        let orig = original.unwrap();
        let browse_models: BTreeSet<&str> = orig
            .parts
            .iter()
            .filter_map(|pt| pt.model_id.as_deref().and_then(models::get))
            .filter(|m| m.allow_unjudged_reference && m.id != "composite_unassigned")
            .map(|m| m.id.as_str())
            .collect();
        let mut pool: Vec<i64> = context
            .edges
            .keys()
            .chain(feedback.keys())
            .chain(context.inferred_edges.keys())
            .copied()
            .collect();
        if !browse_models.is_empty() {
            for (&other, cand) in profiles {
                if other != id
                    && cand.semantic_version >= 2
                    && cand.parts.iter().any(|pt| {
                        pt.model_id
                            .as_deref()
                            .and_then(models::get)
                            .is_some_and(|m| browse_models.contains(m.id.as_str()))
                    })
                {
                    pool.push(other);
                }
            }
        }
        pool
    } else {
        profiles.keys().chain(context.edges.keys()).chain(feedback.keys()).copied().collect()
    };
    ids.sort_unstable();ids.dedup();
    // Reviewed references precede unjudged model browsing, just as default items do.
    ids.sort_by_key(|id| (if feedback.contains_key(id) {0} else if context.edges.contains_key(id) {1} else if context.inferred_edges.contains_key(id) {2} else {3},*id));
    for other in ids {
        if other == id || selected.contains(&other) || feedback.get(&other).is_some_and(|d| d.conflict) {
            continue;
        }
        if context.quarantined.contains(&other) {continue;}
        let override_decision=feedback.get(&other).or_else(||context.edges.get(&other)).or_else(||context.inferred_edges.get(&other));
        if let Some(d)=override_decision {
            if d.conflict || d.eligible {continue;}
            let mut q=question_record(db,other)?;
            crate::projection::strip_to_card_record(&mut q);
            q["original_scope"]=d.original_scope.clone().into();q["candidate_scope"]=d.candidate_scope.clone().into();
            q["match_kind"]=d.match_kind.clone().into();q["recommendation_reason"]=if context.edges.contains_key(&other) && !feedback.contains_key(&other) {format!("静态精判参考：{}",d.reason)}else{d.reason.clone()}.into();
            result.push(q);if result.len()>=limit{break;}continue;
        }
        let Some((original,candidate))=original.zip(profiles.get(&other)) else {continue;};
        if original.semantic_version >= 2 || candidate.semantic_version >= 2 {
            if context.semantic_pair(id,other,true,true).is_none() && unjudged_references<models::UNJUDGED_REFERENCE_LIMIT {
                if let Some(d)=context.semantic_pair(id,other,true,false) {
                    let mut q=question_record(db,other)?;crate::projection::strip_to_card_record(&mut q);
                    q["original_scope"]=d.original_scope.into();q["candidate_scope"]=d.candidate_scope.into();
                    q["match_kind"]="related".into();q["recommendation_reason"]=d.reason.into();
                    unjudged_references+=1;result.push(q);if result.len()>=limit{break;}
                }
            }continue;
        }
        let comparable = if context.edge_rejections.contains_key(&other) {
            original.parts.iter().any(|a| candidate.parts.iter().any(|b| {
                if !edges::scope_allowed(context.edge_rejections.get(&other), &a.scope, &b.scope) {return false;}
                let mut x=original.as_ref().clone();x.parts=vec![a.clone()];
                let mut y=candidate.as_ref().clone();y.parts=vec![b.clone()];
                compare(&x,&y).is_some()
            }))
        } else {context.semantic_pair(id,other,false,true).is_some()};
        if domain(original) != domain(candidate) || comparable {
            continue;
        }
        let mut found = None;
        for a in &original.parts {
            for b in &candidate.parts {
                if !edges::scope_allowed(context.edge_rejections.get(&other),&a.scope,&b.scope){continue;}
                let geometry=domain(original)=="geometry";
                let quality = a.routes.iter().filter(|r|r.status=="checked").flat_map(|r|b.routes.iter().filter(|s|s.status=="checked").filter_map(move |s|vocabulary::related_route(a,b,r,s,geometry).then(||(vocabulary::pairing_quality(a,b,r,s),vocabulary::route_difference_label(a,b,r,s))))).max_by_key(|v|v.0);
                let Some((quality,difference))=quality else {
                    continue;
                };
                let component = original.anchors.iter().any(|x| {
                    x.scope == a.scope
                        && candidate.anchors.iter().any(|y| {
                            y.scope == b.scope
                                && y.id == x.id
                                && (x.relation == "component_of" || y.relation == "component_of")
                        })
                });
                let score=(component, a.goal==b.goal, quality);
                if found.as_ref().is_none_or(|(prior,_,_,_,_): &(_,String,String,bool,String)|score>*prior){
                    found=Some((score,a.scope.clone(),b.scope.clone(),component,difference));
                }
            }
        }
        if let Some((_, a, b, component, difference)) = found {
            let mut q = question_record(db, other)?;
            crate::projection::strip_to_card_record(&mut q);
            q["original_scope"] = a.into();
            q["candidate_scope"] = b.into();
            q["match_kind"] = if component {
                "step_practice"
            } else {
                "related"
            }
            .into();
            q["recommendation_reason"] = format!("{}；{}；仅供主动参考",if component {"可练习共同构造步骤"}else{"解题动作相关"},difference).into();
            result.push(q);
            if result.len() >= limit {
                break;
            }
        }
    }
    Ok(result)
}
pub(crate) fn feedback_decisions(
    db: &Connection,
    id: i64,
) -> Result<HashMap<i64, crate::geometry_evidence::Decision>, CoreError> {
    let mut result = HashMap::new();
    let count: i64 = db.query_row(
        "SELECT count(*) FROM recommendation_feedback WHERE json_extract(payload,'$.original')=?",
        [id],
        |r| r.get(0),
    )?;
    if count == 0 {
        return Ok(result);
    }
    let assets = assets_for(db)?;
    let original = question_record(db, id)?;
    let Ok((original_digest, _)) = content_digest(&original, &assets) else {
        return Ok(result);
    };
    let mut query = db.prepare("SELECT payload FROM recommendation_feedback WHERE json_extract(payload,'$.original')=?")?;
    for raw in query.query_map([id], |r| r.get::<_, String>(0))? {
        let f: Feedback = serde_json::from_str(&raw?)?;
        if f.original != id || f.original_digest != original_digest {
            continue;
        }
        if let Ok(candidate) = question_record(db, f.candidate) {
            if content_digest(&candidate, &assets)
                .map(|v| v.0)
                .ok()
                .as_deref()
                == Some(&f.candidate_digest)
            {
                result.insert(
                    f.candidate,
                    crate::geometry_evidence::Decision {
                        eligible: f.verdict != "reject",
                        conflict: f.verdict == "reject",
                        reason: "教师已确认此配练关系".into(),
                        original_scope: f.original_scope.clone(),
                        candidate_scope: f.candidate_scope.clone(),
                        match_kind: if f.verdict == "reject" {
                            "related"
                        } else if f.verdict == "part" || f.original_scope != "整题" || f.candidate_scope != "整题" {
                            "part_variant"
                        } else {
                            "whole_variant"
                        }
                        .into(),
                    },
                );
            }
        }
    }
    Ok(result)
}

pub(crate) fn edge_decisions(db:&Connection,id:i64,profiles:&HashMap<i64,std::sync::Arc<Profile>>)->Result<edges::Judgements,CoreError>{edges::decisions(db,id,profiles)}
