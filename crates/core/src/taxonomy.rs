//! Workspace-owned vocabulary. The seed is used only when the authority table is absent.
use crate::{CoreError, Workspace, workspace::bump_workspace_revision};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TermKind {
    Domain,
    Topic,
    Subtopic,
    MethodGroup,
    Method,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CurriculumTier {
    Core,
    Extension,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WeightTier {
    Strong,
    Weak,
}

fn active() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TaxonomyTerm {
    pub id: String,
    pub kind: TermKind,
    pub name: String,
    pub parent_id: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub curriculum_tier: Option<CurriculumTier>,
    pub weight_tier: Option<WeightTier>,
    pub action_spec: Option<String>,
    #[serde(default)]
    pub textbook_refs: BTreeMap<String, Vec<String>>,
    #[serde(default = "active")]
    pub active: bool,
    /// Reserved former canonical names keep older question annotations resolvable.
    #[serde(default)]
    pub former_names: Vec<String>,
}

fn invalid(detail: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(detail.into())
}

impl TaxonomyTerm {
    fn facet(&self) -> Option<&'static str> {
        match self.kind {
            TermKind::Topic | TermKind::Subtopic => Some("knowledge"),
            TermKind::Method => Some("methods"),
            _ => None,
        }
    }
}

pub(crate) fn validate(terms: &[TaxonomyTerm]) -> Result<(), CoreError> {
    let by_id: HashMap<_, _> = terms.iter().map(|t| (t.id.as_str(), t)).collect();
    if by_id.len() != terms.len() {
        return Err(invalid("词表 ID 重复"));
    }
    let mut reserved = HashMap::new();
    for term in terms {
        let valid_label = |s: &str| {
            !s.is_empty()
                && s == s.trim()
                && !s.contains(char::is_control)
                && s.chars().count() <= 100
        };
        if !valid_label(&term.id)
            || !valid_label(&term.name)
            || term
                .aliases
                .iter()
                .chain(&term.former_names)
                .any(|s| !valid_label(s))
        {
            return Err(invalid(format!("词表 ID、名称或别名无效：{}", term.id)));
        }
        let expected = match term.kind {
            TermKind::Topic => Some(TermKind::Domain),
            TermKind::Subtopic => Some(TermKind::Topic),
            TermKind::Method => Some(TermKind::MethodGroup),
            _ => None,
        };
        let parent = term.parent_id.as_deref().and_then(|p| by_id.get(p));
        if term.parent_id.is_some() != expected.is_some() || parent.map(|p| p.kind) != expected {
            return Err(invalid(format!("词条父级无效：{}", term.id)));
        }
        if term.curriculum_tier.is_some()
            != matches!(term.kind, TermKind::Subtopic | TermKind::Method)
            || term.weight_tier.is_some() != (term.kind == TermKind::Method)
        {
            return Err(invalid(format!("词条分级无效：{}", term.id)));
        }
        if let Some(facet) = term.facet() {
            for label in [&term.id, &term.name].into_iter().chain(&term.former_names) {
                if reserved
                    .insert((facet, label), &term.id)
                    .is_some_and(|id| id != &term.id)
                {
                    return Err(invalid(format!("词条名称或 ID 冲突：{label}")));
                }
            }
        }
    }
    Ok(())
}

fn seed() -> Result<Vec<TaxonomyTerm>, CoreError> {
    let seed: Value = serde_json::from_str(include_str!(
        "../../../content/knowledge-taxonomy.seed.json"
    ))?;
    if seed["format"] != "math-bank-knowledge-taxonomy" || seed["version"] != 2 {
        return Err(invalid("不支持的词表种子"));
    }
    fn flatten(
        mut row: Value,
        kind: TermKind,
        parent: Option<Value>,
    ) -> Result<TaxonomyTerm, CoreError> {
        row["kind"] = serde_json::to_value(kind)?;
        row["parent_id"] = parent.unwrap_or(Value::Null);
        Ok(serde_json::from_value(row)?)
    }
    let mut terms = Vec::new();
    for (key, kind) in [
        ("domains", TermKind::Domain),
        ("method_groups", TermKind::MethodGroup),
        ("topics", TermKind::Topic),
        ("methods", TermKind::Method),
    ] {
        for mut row in seed[key]
            .as_array()
            .ok_or_else(|| invalid(key))?
            .iter()
            .cloned()
        {
            let object = row.as_object_mut().ok_or_else(|| invalid(key))?;
            let parent = object.remove("domain").or_else(|| object.remove("group"));
            if let Some(children) = object.remove("subtopics") {
                for child in children.as_array().ok_or_else(|| invalid("subtopics"))? {
                    terms.push(flatten(
                        child.clone(),
                        TermKind::Subtopic,
                        Some(row["id"].clone()),
                    )?);
                }
            }
            terms.push(flatten(row, kind, parent)?);
        }
    }
    validate(&terms)?;
    Ok(terms)
}

pub(crate) fn exists(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='taxonomy_terms')",
        [],
        |row| row.get(0),
    )
}

pub(crate) fn initialize(db: &Connection) -> Result<(), CoreError> {
    if exists(db)? {
        return Ok(());
    }
    db.execute_batch("CREATE TABLE taxonomy_terms(id TEXT PRIMARY KEY,payload TEXT NOT NULL)")?;
    let mut insert = db.prepare("INSERT INTO taxonomy_terms VALUES (?,?)")?;
    for term in seed()? {
        insert.execute(params![term.id, serde_json::to_string(&term)?])?;
    }
    Ok(())
}

fn read_terms(db: &Connection) -> Result<Vec<TaxonomyTerm>, CoreError> {
    let mut query = db.prepare("SELECT payload FROM taxonomy_terms ORDER BY id")?;
    let mut rows = query.query([])?;
    let mut terms = Vec::new();
    while let Some(row) = rows.next()? {
        terms.push(serde_json::from_str(&row.get::<_, String>(0)?)?);
    }
    Ok(terms)
}

/// Cache only unambiguous labels. An explicit ID/name takes priority over aliases,
/// including when that term is inactive (don't silently redirect an old annotation).
pub(crate) fn rebuild_labels(db: &Connection, terms: &[TaxonomyTerm]) -> Result<(), CoreError> {
    let by_id: HashMap<_, _> = terms.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut labels = BTreeMap::new();
    for term in terms {
        let Some(facet) = term.facet() else { continue };
        for (label, priority) in term.aliases.iter().map(|s| (s, 0)).chain(
            [&term.id, &term.name]
                .into_iter()
                .chain(&term.former_names)
                .map(|s| (s, 1)),
        ) {
            let (rank, winner) = labels
                .entry((facet, label))
                .or_insert((priority, Some(term)));
            if priority > *rank {
                *rank = priority;
                *winner = Some(term);
            } else if priority == *rank && winner.is_some_and(|t| t.id != term.id) {
                *winner = None;
            }
        }
    }
    db.execute("DELETE FROM taxonomy_labels", [])?;
    let mut insert =
        db.prepare("INSERT INTO taxonomy_labels(facet,label,term_id,topic_id) VALUES (?,?,?,?)")?;
    for ((facet, label), (_, winner)) in labels {
        let Some(term) = winner else { continue };
        let mut ancestor = Some(term);
        let mut enabled = true;
        while let Some(node) = ancestor {
            enabled &= node.active;
            ancestor = node
                .parent_id
                .as_deref()
                .and_then(|id| by_id.get(id).copied());
        }
        if enabled {
            let topic = term
                .parent_id
                .as_deref()
                .filter(|_| term.kind == TermKind::Subtopic);
            insert.execute(params![facet, label, term.id, topic])?;
        }
    }
    Ok(())
}

pub(crate) fn rebuild(db: &Connection) -> Result<(), CoreError> {
    let terms = read_terms(db)?;
    validate(&terms)?;
    rebuild_labels(db, &terms)
}

impl Workspace {
    pub fn taxonomy_list(&self) -> Result<Vec<TaxonomyTerm>, CoreError> {
        let db = self.connection()?;
        read_terms(&db)
    }
    pub fn taxonomy_create(&self, term: TaxonomyTerm) -> Result<(), CoreError> {
        self.write_taxonomy(None, term)
    }
    /// Replace editable fields, including parent, aliases, tiers and active status.
    pub fn taxonomy_update(&self, id: &str, term: TaxonomyTerm) -> Result<(), CoreError> {
        self.write_taxonomy(Some(id), term)
    }
    fn write_taxonomy(
        &self,
        existing_id: Option<&str>,
        mut term: TaxonomyTerm,
    ) -> Result<(), CoreError> {
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut terms = read_terms(&tx)?;
        if let Some(id) = existing_id {
            let old = terms
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or_else(|| invalid("词条不存在"))?;
            if term.id != old.id || term.kind != old.kind {
                return Err(invalid("词条 ID 与类型不可更改"));
            }
            term.former_names.clone_from(&old.former_names);
            if term.name != old.name && !term.former_names.contains(&old.name) {
                term.former_names.push(old.name.clone());
            }
            term.former_names.retain(|name| name != &term.name);
            *old = term.clone();
        } else {
            term.former_names.clear();
            terms.push(term.clone());
        }
        validate(&terms)?;
        tx.execute("INSERT INTO taxonomy_terms VALUES (?,?) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload",
            params![term.id, serde_json::to_string(&term)?])?;
        rebuild_labels(&tx, &terms)?;
        crate::projection::refresh_tags(&tx, None)?;
        bump_workspace_revision(&tx)?;
        tx.commit()?;
        Ok(())
    }
}
