use crate::{
    CoreError, Workspace,
    learning::{question_record, timestamp},
    practice_matching::{original_scopes, rank},
    projection::question_cards_map,
    workspace::{bump_workspace_revision, decode_record},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn conflict(message: &str) -> CoreError {
    CoreError::ContentConflict {
        message: message.into(),
        errors: vec![],
    }
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum State {
    Confirmed,
    Hidden,
    Auto,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Assessment {
    Unassessed,
    Full,
    Partial,
    Mismatch,
}

fn has_assessment(entry: &Value) -> bool {
    matches!(
        entry["assessment"].as_str(),
        Some("full" | "partial" | "mismatch")
    )
}

#[derive(Deserialize)]
struct PracticePatch {
    question_id: i64,
    state: State,
    mistake_token: String,
    expected_version: i64,
    original_revision: i64,
    candidate_revision: i64,
    original_scope: Option<String>,
    candidate_scope: Option<String>,
    step: Option<String>,
    assessment: Option<Assessment>,
    error_basis: Option<String>,
    expected_error_context: Option<String>,
    replace_question_id: Option<i64>,
    replace_revision: Option<i64>,
}

fn required_text(value: &Option<String>, label: &str, limit: usize) -> Result<String, CoreError> {
    let text = value.as_deref().unwrap_or("").trim();
    if text.is_empty() || text.chars().count() > limit {
        return Err(invalid(&format!("{label}应填写1至{limit}个字符")));
    }
    Ok(text.to_owned())
}

struct Practice {
    mistake: Value,
    original: Value,
    token: String,
    version: i64,
    error_context: Value,
    error_context_token: String,
    // One mapping per candidate, with the teacher's explicit scope taking precedence.
    overrides: BTreeMap<i64, Value>,
    automatic: Vec<Value>,
    pairs: HashMap<i64, Value>,
    cards: HashMap<i64, Value>,
}

impl Practice {
    fn load(
        connection: &Connection,
        id: i64,
        manual_candidate: Option<i64>,
    ) -> Result<Self, CoreError> {
        let (qid, payload): (i64, String) = connection
            .query_row(
                "SELECT question_id, payload FROM mistakes WHERE id=?",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(CoreError::NotFound(id))?;
        let mistake = decode_record(id, &payload)?;
        let original = question_record(connection, qid)?;
        let review_notes: Vec<_> = mistake["review_records"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|review| review["note"].as_str())
            .map(str::trim)
            .filter(|note| !note.is_empty())
            .collect();
        let error_context = json!({
            "cause": mistake["cause"].as_str().unwrap_or("").trim(),
            "notes": mistake["notes"].as_str().unwrap_or("").trim(),
            "review_notes": review_notes,
        });
        // Key only the evidence the teacher can see. Other recommendation edits,
        // a status-only review, and timestamps do not change the student's error.
        let error_context_token = hex::encode(Sha256::digest(serde_json::to_vec(&error_context)?));
        // Older notes may predate per-record UUIDs. New notes always get a new UUID,
        // even when SQLite reuses the deleted mistake's row ID for the same question.
        let token = mistake["practice_identity"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| {
                format!(
                    "legacy/{id}/{qid}/{}",
                    mistake["created_at"].as_str().unwrap_or("")
                )
            });
        let version = match mistake.get("practice_version") {
            None => 0,
            Some(value) => value
                .as_i64()
                .filter(|n| *n >= 0)
                .ok_or_else(|| invalid("错题推荐记录版本无效"))?,
        };
        let mut overrides = BTreeMap::new();
        if let Some(saved) = mistake.get("practice_overrides") {
            for row in saved
                .as_array()
                .ok_or_else(|| invalid("错题推荐记录格式无效"))?
            {
                let candidate = row["question_id"]
                    .as_i64()
                    .filter(|n| *n > 0 && *n != qid)
                    .ok_or_else(|| invalid("错题推荐的候选题号无效"))?;
                if !matches!(row["state"].as_str(), Some("confirmed" | "hidden"))
                    || overrides.insert(candidate, row.clone()).is_some()
                {
                    return Err(invalid("错题推荐包含无效或重复的教师记录"));
                }
            }
        }
        let inspect = overrides
            .keys()
            .copied()
            .chain(manual_candidate)
            .collect::<Vec<_>>();
        let ranked = rank(connection, qid, 12, &inspect)?;
        let automatic = ranked.items;
        let ids = automatic
            .iter()
            .filter_map(|row| row["question_id"].as_i64())
            .chain(inspect.iter().copied())
            .collect::<Vec<_>>();
        let cards = question_cards_map(connection, &ids)?;
        Ok(Self {
            mistake,
            original,
            token,
            version,
            error_context,
            error_context_token,
            overrides,
            automatic,
            pairs: ranked.pairs,
            cards,
        })
    }

    fn relation(&self, id: i64) -> Option<&Value> {
        self.overrides
            .get(&id)
            .or_else(|| self.automatic.iter().find(|item| item["question_id"] == id))
    }

    fn card(&self, id: i64) -> Option<&Value> {
        let card = self.cards.get(&id)?;
        match self.overrides.get(&id) {
            Some(saved) if saved["candidate_source_key"] != card["source_key"] => None,
            _ => Some(card),
        }
    }

    fn check_revision(&self, id: i64, expected: i64) -> Result<(), CoreError> {
        let actual = self
            .card(id)
            .and_then(|q| q["revision"].as_i64())
            .unwrap_or(0);
        if expected != actual {
            return Err(CoreError::RevisionConflict {
                id,
                expected,
                actual,
            });
        }
        Ok(())
    }

    fn sources_changed(&self, entry: &Value, card: Option<&Value>) -> bool {
        card.is_none_or(|q| entry["candidate_revision"] != q["revision"])
            || entry["original_source_key"] != self.original["source_key"]
            || entry["original_revision"] != self.original["revision"]
    }

    fn view(&self) -> Value {
        let mut items = Vec::new();
        let autos = self.automatic.iter().filter(|row| {
            !self
                .overrides
                .contains_key(&row["question_id"].as_i64().unwrap())
        });
        for entry in self.overrides.values().chain(autos) {
            let id = entry["question_id"].as_i64().unwrap();
            let saved = self.overrides.contains_key(&id);
            let card = self.card(id);
            if !saved && card.is_none() {
                continue;
            }
            let revision = card.map(|q| q["revision"].clone()).unwrap_or(json!(0));
            let mut item = entry.clone();
            item["source"] = json!(if saved { "teacher" } else { "auto" });
            if !saved {
                item["state"] = json!("auto");
            } else {
                if let Some(pair) = self
                    .pairs
                    .get(&id)
                    .or_else(|| self.automatic.iter().find(|row| row["question_id"] == id))
                    .filter(|_| card.is_some())
                {
                    for field in [
                        "evidence",
                        "recommendation_reason",
                        "recommendation_tier",
                        "recommendation_score",
                    ] {
                        item[field] = pair[field].clone();
                    }
                }
                if entry["state"] == "confirmed" {
                    item["recommendation_tier"] = "confirmed".into();
                }
            }
            item["candidate_scopes"] = card.map(original_scopes).unwrap_or_default().into();
            let sources_changed = saved && self.sources_changed(entry, card);
            let assessment_stale = has_assessment(entry)
                && (sources_changed || entry["assessment_context"] != self.error_context_token);
            item["assessment"] = entry
                .get("assessment")
                .cloned()
                .unwrap_or_else(|| json!("unassessed"));
            item["error_basis"] = json!(entry["error_basis"].as_str().unwrap_or(""));
            item["assessment_stale"] = assessment_stale.into();
            item["needs_review"] = (sources_changed || assessment_stale).into();
            item["original_revision"] = self.original["revision"].clone();
            item["candidate_revision"] = revision;
            item["missing"] = json!(card.is_none());
            item["question"] = card.cloned().unwrap_or(Value::Null);
            items.push(item);
        }
        // Stable sort keeps the matcher's order within its automatic results.
        items.sort_by_key(|item| match item["state"].as_str() {
            Some("confirmed") => 0,
            Some("auto") => 1,
            _ => 2,
        });
        json!({
            "mistake_id": self.mistake["id"], "mistake_token": self.token, "version": self.version,
            "question_id": self.original["id"], "original_revision": self.original["revision"],
            "error_context":self.error_context, "error_context_token":self.error_context_token,
            "original_scopes": original_scopes(&self.original), "items": items,
        })
    }

    fn hide(&mut self, id: i64) -> Result<(), CoreError> {
        let entry = self
            .relation(id)
            .ok_or_else(|| conflict("原推荐已变化，请刷新后重试"))?;
        if entry["state"] == "hidden" {
            return Ok(());
        }
        let card = self.card(id).ok_or(CoreError::NotFound(id))?;
        let mut stored = if let Some(saved) = self.overrides.get(&id) {
            saved.clone()
        } else {
            json!({
                "question_id": id, "original_source_key": self.original["source_key"], "candidate_source_key": card["source_key"],
                "original_revision": self.original["revision"], "candidate_revision": card["revision"],
                "original_scope":entry["original_scope"], "candidate_scope":entry["candidate_scope"], "step":entry["step"]
            })
        };
        stored["restore_state"] = json!(if entry["state"] == "confirmed" {
            "confirmed"
        } else {
            "auto"
        });
        stored["state"] = json!("hidden");
        self.overrides.insert(id, stored);
        Ok(())
    }

    fn apply(&mut self, patch: &PracticePatch) -> Result<(), CoreError> {
        if self.token != patch.mistake_token || self.version != patch.expected_version {
            return Err(conflict("错题推荐已被修改，请刷新后重试"));
        }
        let original_id = self.original["id"].as_i64().unwrap();
        if self.original["revision"] != patch.original_revision {
            return Err(conflict("错题内容已变化，请刷新后核对"));
        }
        let id = patch.question_id;
        if id <= 0 || id == original_id {
            return Err(invalid("请选择一道不同于原题的有效题目"));
        }
        self.check_revision(id, patch.candidate_revision)?;
        match (patch.replace_question_id, patch.replace_revision) {
            (None, None) => (),
            (Some(old), Some(rev)) if patch.state == State::Confirmed && old != id => {
                self.check_revision(old, rev)?;
                if self
                    .relation(old)
                    .is_none_or(|entry| entry["state"] == "hidden")
                {
                    return Err(conflict("被替换的推荐已变化，请刷新后重试"));
                }
                if self
                    .relation(id)
                    .is_some_and(|entry| entry["state"] == "confirmed")
                {
                    return Err(invalid("替换目标已经是教师确认题，请选择其他题目"));
                }
                self.hide(old)?;
            }
            _ => return Err(invalid("替换应指定不同的旧题号、旧题版本及新的确认题")),
        }
        match patch.state {
            State::Auto => {
                self.overrides.remove(&id);
            }
            State::Hidden => self.hide(id)?,
            State::Confirmed => {
                let card = self.card(id).ok_or(CoreError::NotFound(id))?;
                let mut stored = self
                    .overrides
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let original_scope = required_text(&patch.original_scope, "原题范围", 200)?;
                let candidate_scope = required_text(&patch.candidate_scope, "候选题范围", 200)?;
                let mismatch = patch.assessment == Some(Assessment::Mismatch)
                    || (patch.assessment.is_none() && stored["assessment"] == "mismatch");
                let step = if mismatch && patch.step.as_deref().unwrap_or("").trim().is_empty() {
                    String::new()
                } else {
                    required_text(&patch.step, "共同解题步骤", 1000)?
                };
                match patch.assessment {
                    Some(Assessment::Unassessed) => {
                        let fields = stored.as_object_mut().unwrap();
                        for field in ["assessment", "error_basis", "assessment_context"] {
                            fields.remove(field);
                        }
                    }
                    Some(assessment) => {
                        if patch.expected_error_context.as_deref()
                            != Some(self.error_context_token.as_str())
                        {
                            return Err(conflict("错因或笔记已变化，请刷新后重新核对"));
                        }
                        stored["assessment"] = json!(assessment);
                        stored["error_basis"] =
                            required_text(&patch.error_basis, "错因核对依据", 1000)?.into();
                        stored["assessment_context"] = json!(self.error_context_token);
                    }
                    // Older callers may restore an unchanged teacher relation. They must
                    // never implicitly renew a previous judgement against different evidence.
                    None if has_assessment(&stored)
                        && (stored["assessment_context"] != self.error_context_token
                            || self.sources_changed(&stored, Some(card))
                            || stored["original_scope"] != original_scope
                            || stored["candidate_scope"] != candidate_scope
                            || stored["step"] != step) =>
                    {
                        return Err(conflict("请重新核对错因后再保存推荐"));
                    }
                    None => {}
                }
                stored["question_id"] = json!(id);
                stored["state"] = json!("confirmed");
                stored["original_source_key"] = self.original["source_key"].clone();
                stored["candidate_source_key"] = card["source_key"].clone();
                stored["original_revision"] = self.original["revision"].clone();
                stored["candidate_revision"] = card["revision"].clone();
                stored["original_scope"] = original_scope.into();
                stored["candidate_scope"] = candidate_scope.into();
                stored["step"] = step.into();
                stored.as_object_mut().unwrap().remove("restore_state");
                self.overrides.insert(id, stored);
            }
        }
        Ok(())
    }
}

impl Workspace {
    pub fn mistake_practice_list(&self, mistake_id: i64) -> Result<Value, CoreError> {
        let mut connection = self.connection()?;
        let tx = connection.transaction()?;
        let view = Practice::load(&tx, mistake_id, None)?.view();
        tx.commit()?;
        Ok(view)
    }

    pub fn mistake_practice_update(
        &self,
        mistake_id: i64,
        patch: &Value,
    ) -> Result<Value, CoreError> {
        let patch: PracticePatch = serde_json::from_value(patch.clone())
            .map_err(|_| invalid("推荐修改需要题号、状态、错题身份及当前版本"))?;
        let mut connection = self.connection()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut result = Practice::load(&tx, mistake_id, Some(patch.question_id))?;
        let before = result.overrides.clone();
        result.apply(&patch)?;
        if before != result.overrides {
            result.version = result
                .version
                .checked_add(1)
                .ok_or_else(|| invalid("错题推荐版本已用尽"))?;
            result.mistake["practice_version"] = json!(result.version);
            result.mistake["practice_overrides"] =
                json!(result.overrides.values().collect::<Vec<_>>());
            result.mistake["updated_at"] = timestamp()?.into();
            tx.execute(
                "UPDATE mistakes SET payload=? WHERE id=?",
                params![result.mistake.to_string(), mistake_id],
            )?;
            bump_workspace_revision(&tx)?;
        }
        let view = result.view();
        tx.commit()?;
        Ok(view)
    }
}
