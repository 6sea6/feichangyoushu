use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Map, Value, json};

use crate::projection::{derived_question_type, question_cards_map};
use crate::workspace::{CoreError, Workspace, bump_workspace_revision, decode_question, decode_record};

fn invalid(message: &str) -> CoreError {
    CoreError::InvalidInput(message.to_owned())
}

fn object(value: &Value) -> Result<&Map<String, Value>, CoreError> {
    value
        .as_object()
        .ok_or_else(|| invalid("修改内容必须为对象"))
}

pub(crate) fn timestamp() -> Result<String, CoreError> {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| CoreError::InvalidInput(error.to_string()))
}

fn python_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(number) => number.to_string(),
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(python_repr)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Object(values) => format!(
            "{{{}}}",
            values
                .iter()
                .map(|(key, value)| format!("{}: {}", python_repr(&json!(key)), python_repr(value)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn python_repr(value: &Value) -> String {
    match value {
        Value::String(text) => {
            let quote = if text.contains('\'') && !text.contains('"') {
                '"'
            } else {
                '\''
            };
            let mut output = String::new();
            output.push(quote);
            for character in text.chars() {
                match character {
                    '\\' => output.push_str("\\\\"),
                    '\n' => output.push_str("\\n"),
                    '\r' => output.push_str("\\r"),
                    '\t' => output.push_str("\\t"),
                    character if character == quote => {
                        output.push('\\');
                        output.push(character);
                    }
                    character if character.is_control() => {
                        output.push_str(&format!("\\x{:02x}", character as u32));
                    }
                    character => output.push(character),
                }
            }
            output.push(quote);
            output
        }
        _ => python_text(value),
    }
}

fn integer(value: &Value) -> Result<i64, CoreError> {
    match value {
        Value::Bool(value) => Ok(i64::from(*value)),
        Value::String(value) => value
            .trim()
            .parse()
            .map_err(|_| invalid("题号或答题空行必须为整数")),
        Value::Number(value) => {
            if let Some(number) = value.as_i64() {
                return Ok(number);
            }
            let number = value
                .as_f64()
                .filter(|number| {
                    number.is_finite() && *number >= i64::MIN as f64 && *number < -(i64::MIN as f64)
                })
                .ok_or_else(|| invalid("整数超出支持范围"))?;
            Ok(number.trunc() as i64)
        }
        _ => Err(invalid("题号或答题空行必须为整数")),
    }
}

fn numeric(value: &Value) -> Result<f64, CoreError> {
    let number = match value {
        Value::Bool(value) => f64::from(u8::from(*value)),
        Value::String(value) => value
            .trim()
            .parse()
            .map_err(|_| invalid("分值或留白必须为数字"))?,
        Value::Number(value) => value.as_f64().ok_or_else(|| invalid("数字超出支持范围"))?,
        _ => return Err(invalid("分值或留白必须为数字")),
    };
    if !number.is_finite() {
        return Err(invalid("分值或留白必须为有限数字"));
    }
    Ok(number)
}

pub(crate) fn score(value: &Value) -> Result<Value, CoreError> {
    let score = numeric(value)?;
    if !(0.0..=1000.0).contains(&score) {
        return Err(invalid("分值应为0至1000"));
    }
    Ok(json!(score))
}

pub(crate) fn answer_lines(value: &Value, exact: bool) -> Result<Value, CoreError> {
    let lines = integer(value)?;
    if !(0..=30).contains(&lines)
        || (exact && (value.is_boolean() || lines as f64 != numeric(value)?))
    {
        return Err(invalid("答题空行数应为0至30的整数"));
    }
    Ok(json!(lines))
}

pub(crate) fn required_record(
    connection: &Connection,
    query: &str,
    identity: i64,
) -> Result<Value, CoreError> {
    let payload: Option<String> = connection
        .query_row(query, [identity], |row| row.get(0))
        .optional()?;
    decode_record(identity, &payload.ok_or(CoreError::NotFound(identity))?)
}

pub(crate) fn question_record(connection: &Connection, identity: i64) -> Result<Value, CoreError> {
    let payload: Option<String> = connection
        .query_row("SELECT payload FROM questions WHERE id=?", [identity], |row| row.get(0))
        .optional()?;
    decode_question(identity, &payload.ok_or(CoreError::NotFound(identity))?)
}

pub(crate) fn basket_record(connection: &Connection, identity: i64) -> Result<Value, CoreError> {
    required_record(
        connection,
        "SELECT payload FROM baskets WHERE id=?",
        identity,
    )
}

fn mistake_record(connection: &Connection, identity: i64) -> Result<Value, CoreError> {
    required_record(
        connection,
        "SELECT payload FROM mistakes WHERE id=?",
        identity,
    )
}

pub(crate) fn normalize_basket(
    connection: &Connection,
    patch: &Value,
    existing: Option<Value>,
) -> Result<Value, CoreError> {
    let patch = object(patch)?;
    let mut basket = match existing {
        Some(existing) => existing,
        None => json!({
            "name":"新练习", "question_ids":[], "items":[],
            "settings":{"answer_space":3,"space_mode":"auto"},
            "created_at":timestamp()?
        }),
    };
    if let Some(name) = patch.get("name") {
        basket["name"] = python_text(name)
            .chars()
            .take(200)
            .collect::<String>()
            .into();
    }
    let mut settings = basket.get("settings").cloned().unwrap_or_else(|| json!({}));
    let settings_object = settings
        .as_object_mut()
        .ok_or_else(|| invalid("题篮设置必须为对象"))?;
    if let Some(patch_settings) = patch.get("settings") {
        settings_object.extend(object(patch_settings)?.clone());
    }
    let mode = settings_object
        .entry("space_mode")
        .or_insert_with(|| json!("auto"));
    if mode != "auto" && mode != "manual" {
        return Err(invalid("答题空间模式无效"));
    }
    crate::answer_slots::enabled(&settings)?;
    if let Some(value) = settings.get("include_scores") {
        if !value.is_null() && !value.is_boolean() {
            return Err(invalid("导出分值选项必须为布尔值"));
        }
    }
    if let Some(value) = settings.get("default_score") {
        settings["default_score"] = score(value)?;
    }
    settings["answer_space"] =
        answer_lines(settings.get("answer_space").unwrap_or(&json!(3)), true)?;

    if let Some(items) = patch.get("items") {
        let items = items
            .as_array()
            .ok_or_else(|| invalid("题篮项目必须为数组"))?;
        // A full row carries its own extension fields across moves, including
        // moves between occurrences of the same question. Partial updates from
        // older clients still inherit the matching occurrence's stored fields.
        let complete = match patch.get("complete_items") {
            None => false,
            Some(value) => value.as_bool().ok_or_else(|| invalid("complete_items必须为布尔值"))?,
        };
        let old_items = basket
            .get("items")
            .filter(|_| !complete)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let mut merged_items = Vec::with_capacity(items.len());
        let mut occurrences = std::collections::HashMap::<i64, usize>::new();
        let identities = items
            .iter()
            .map(|item| {
                let incoming = object(item)?;
                let identity = incoming
                    .get("question_id")
                    .cloned()
                    .ok_or_else(|| invalid("题篮项目缺少question_id"))?;
                let stable_id = integer(&identity)?;
                let occurrence = occurrences.entry(stable_id).or_default();
                let mut merged = old_items
                    .iter()
                    .filter(|old| {
                        old.get("question_id").and_then(|value| integer(value).ok())
                            == Some(stable_id)
                    })
                    .nth(*occurrence)
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                *occurrence += 1;
                for field in ["question_id", "score", "score_source", "answer_space"] {
                    merged.remove(field);
                }
                merged.extend(incoming.clone());
                merged_items.push(Value::Object(merged));
                Ok(identity)
            })
            .collect::<Result<Vec<_>, CoreError>>()?;
        basket["question_ids"] = identities.into();
        basket["items"] = merged_items.into();
    } else if let Some(identities) = patch.get("question_ids") {
        let identities = identities
            .as_array()
            .ok_or_else(|| invalid("题号列表必须为数组"))?;
        let mut ordered = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for identity in identities {
            let identity = integer(identity)?;
            if seen.insert(identity) {
                ordered.push(identity);
            }
        }
        let old_items = basket
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let items = ordered
            .iter()
            .map(|identity| {
                old_items
                    .iter()
                    .rev()
                    .find(|item| {
                        item.get("question_id")
                            .and_then(|value| integer(value).ok())
                            == Some(*identity)
                    })
                    .cloned()
                    .unwrap_or_else(|| json!({"question_id":identity}))
            })
            .collect::<Vec<_>>();
        basket["question_ids"] = json!(ordered);
        basket["items"] = items.into();
    }
    if let Some(items) = basket.get_mut("items") {
        let items = items
            .as_array_mut()
            .ok_or_else(|| invalid("题篮项目必须为数组"))?;
        for item in items {
            let item = item
                .as_object_mut()
                .ok_or_else(|| invalid("题篮项目必须为对象"))?;
            let identity = integer(
                item.get("question_id")
                    .ok_or_else(|| invalid("题篮项目缺少question_id"))?,
            )?;
            question_record(connection, identity)?;
            if let Some(value) = item.get("score") {
                item.insert("score".into(), score(value)?);
            }
            item.insert(
                "answer_space".into(),
                answer_lines(
                    item.get("answer_space")
                        .unwrap_or(&settings["answer_space"]),
                    false,
                )?,
            );
        }
    }
    basket["settings"] = settings;
    basket["updated_at"] = timestamp()?.into();
    Ok(basket)
}

pub(crate) fn frozen_questions(connection: &Connection, basket: &Value) -> Result<Vec<Value>, CoreError> {
    frozen_questions_internal(connection, basket, BasketQuestionView::Full)
}

enum BasketQuestionView { Full, Card, Export }

pub(crate) fn export_basket_questions(connection: &Connection, basket: &Value) -> Result<Vec<Value>, CoreError> {
    frozen_questions_internal(connection, basket, BasketQuestionView::Export)
}

fn frozen_questions_internal(
    connection: &Connection,
    basket: &Value,
    view: BasketQuestionView,
) -> Result<Vec<Value>, CoreError> {
    let legacy_items;
    let items = match basket.get("items") {
        Some(Value::Array(rows)) if !rows.is_empty() => rows.as_slice(),
        None | Some(Value::Null | Value::Array(_)) => {
            let ids = match basket.get("question_ids") {
                None => &[][..],
                Some(ids) => ids.as_array().ok_or_else(|| invalid("题号列表必须为数组"))?.as_slice(),
            };
            let settings = &basket["settings"];
            let space = answer_lines(settings.get("answer_space").unwrap_or(&json!(3)), true)?;
            legacy_items = ids.iter().map(|id| json!({
                "question_id": id, "answer_space": space,
            })).collect::<Vec<_>>();
            &legacy_items
        }
        Some(_) => return Err(invalid("题篮项目必须为数组")),
    };
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        ids.push(integer(
            item.get("question_id")
                .ok_or_else(|| invalid("题篮项目缺少question_id"))?,
        )?);
    }
    let map = if matches!(view, BasketQuestionView::Card) {
        Some(question_cards_map(connection, &ids)?)
    } else {
        None
    };
    let mut questions = Vec::with_capacity(items.len());
    for (item, identity) in items.iter().zip(ids) {
        let mut question = if let Some(ref map) = map {
            map.get(&identity).cloned().ok_or(CoreError::NotFound(identity))?
        } else {
            question_record(connection, identity)?
        };
        if matches!(view, BasketQuestionView::Export) {
            question["_print_source_answer_space"] = question["answer_space"].clone();
            question["_print_source_score"] =
                if item.get("score_source").and_then(Value::as_str) == Some("manual") {
                    item.get("score").cloned().unwrap_or(Value::Null)
                } else {
                    Value::Null
                };
        }
        if let Some(value) = item.get("score") {
            question["score"] = value.clone();
        }
        question["answer_space"] = item.get("answer_space").cloned()
            .ok_or_else(|| invalid("题篮留白缺失"))?;
        questions.push(question);
    }
    Ok(questions)
}

fn attach_question_to_mistake(
    mut record: Value,
    mut question: Value,
    cards_only: bool,
) -> Value {
    let question_type = derived_question_type(&question);
    question["preview_question_type"] = question_type.into();
    if cards_only {
        crate::projection::strip_to_card_record(&mut question);
    }
    record["question"] = question;
    record
}

fn mistake_with_question(connection: &Connection, record: Value) -> Result<Value, CoreError> {
    let identity = integer(
        record
            .get("question_id")
            .ok_or_else(|| invalid("错题记录缺少question_id"))?,
    )?;
    let mut question = question_record(connection, identity)?;
    let sk = question["source_key"].as_str().unwrap_or("");
    question["preview_models"] =
        json!(crate::projection::preview_models_for_source_key(connection, sk)?);
    Ok(attach_question_to_mistake(record, question, false))
}

impl Workspace {
    pub fn baskets_list(&self) -> Result<Vec<Value>, CoreError> {
        let connection = self.connection()?;
        let mut statement = connection.prepare("SELECT id FROM baskets ORDER BY id DESC")?;
        let identities = statement
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        identities
            .into_iter()
            .map(|identity| basket_record(&connection, identity))
            .collect()
    }

    pub fn basket_get(&self, identity: i64) -> Result<Value, CoreError> {
        let connection = self.connection()?;
        basket_record(&connection, identity)
    }

    pub fn basket_create(&self, patch: &Value) -> Result<Value, CoreError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut record = normalize_basket(&transaction, patch, None)?;
        transaction.execute(
            "INSERT INTO baskets(payload) VALUES (?)",
            [serde_json::to_string(&record)?],
        )?;
        record["id"] = transaction.last_insert_rowid().into();
        bump_workspace_revision(&transaction)?;
        transaction.commit()?;
        Ok(record)
    }

    pub fn basket_update(&self, identity: i64, patch: &Value) -> Result<Value, CoreError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = basket_record(&transaction, identity)?;
        let record = normalize_basket(&transaction, patch, Some(existing))?;
        transaction.execute(
            "UPDATE baskets SET payload=? WHERE id=?",
            params![serde_json::to_string(&record)?, identity],
        )?;
        bump_workspace_revision(&transaction)?;
        transaction.commit()?;
        Ok(record)
    }

    pub fn basket_delete(&self, identity: i64) -> Result<Value, CoreError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if transaction.execute("DELETE FROM baskets WHERE id=?", [identity])? != 0 {
            bump_workspace_revision(&transaction)?;
        }
        transaction.commit()?;
        Ok(json!({"ok":true}))
    }

    pub fn basket_questions(&self, identity: i64) -> Result<Vec<Value>, CoreError> {
        let connection = self.connection()?;
        frozen_questions(&connection, &basket_record(&connection, identity)?)
    }

    pub fn basket_questions_cards(&self, identity: i64) -> Result<Vec<Value>, CoreError> {
        let connection = self.connection()?;
        frozen_questions_internal(&connection, &basket_record(&connection, identity)?, BasketQuestionView::Card)
    }

    pub fn mistakes_list(&self, status: &str) -> Result<Vec<Value>, CoreError> {
        self.mistakes_list_internal(status, false)
    }

    pub fn mistakes_list_cards(&self, status: &str) -> Result<Vec<Value>, CoreError> {
        self.mistakes_list_internal(status, true)
    }

    fn mistakes_list_internal(
        &self,
        status: &str,
        cards_only: bool,
    ) -> Result<Vec<Value>, CoreError> {
        let connection = self.connection()?;
        let mut statement =
            connection.prepare("SELECT id,payload FROM mistakes ORDER BY id DESC")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut filtered = Vec::new();
        let mut question_ids = Vec::new();
        for row in rows {
            let (identity, payload) = row?;
            let record = decode_record(identity, &payload)?;
            if status.is_empty() || record.get("status").and_then(Value::as_str) == Some(status) {
                let qid = integer(
                    record
                        .get("question_id")
                        .ok_or_else(|| invalid("错题记录缺少question_id"))?,
                )?;
                question_ids.push(qid);
                filtered.push((record, qid));
            }
        }
        if cards_only {
            let questions = question_cards_map(&connection, &question_ids)?;
            filtered
                .into_iter()
                .map(|(record, qid)| {
                    let question = questions
                        .get(&qid)
                        .cloned()
                        .ok_or(CoreError::NotFound(qid))?;
                    Ok(attach_question_to_mistake(record, question, true))
                })
                .collect()
        } else {
            filtered
                .into_iter()
                .map(|(record, _)| mistake_with_question(&connection, record))
                .collect()
        }
    }

    pub fn mistake_get(&self, identity: i64) -> Result<Value, CoreError> {
        let connection = self.connection()?;
        mistake_with_question(&connection, mistake_record(&connection, identity)?)
    }

    pub fn mistake_create(&self, patch: &Value) -> Result<Value, CoreError> {
        let patch = object(patch)?;
        let question_id = integer(
            patch
                .get("question_id")
                .ok_or_else(|| invalid("缺少question_id"))?,
        )?;
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        question_record(&transaction, question_id)?;
        let existing: Option<(i64, String)> = transaction
            .query_row(
                "SELECT id,payload FROM mistakes WHERE question_id=?",
                [question_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if let Some((identity, payload)) = existing {
            return decode_record(identity, &payload);
        }
        let now = timestamp()?;
        let mut record = json!({
            "question_id":question_id,
            "cause":patch.get("cause").map(python_text).unwrap_or_default(),
            "notes":patch.get("notes").map(python_text).unwrap_or_default(),
            "status":patch.get("status").cloned().unwrap_or_else(|| json!("待复习")),
            "review_records":[], "created_at":now, "updated_at":now,
            "practice_identity":uuid::Uuid::new_v4().to_string()
        });
        transaction.execute(
            "INSERT INTO mistakes(question_id,payload) VALUES (?,?)",
            params![question_id, serde_json::to_string(&record)?],
        )?;
        record["id"] = transaction.last_insert_rowid().into();
        bump_workspace_revision(&transaction)?;
        transaction.commit()?;
        Ok(record)
    }

    pub fn mistake_update(&self, identity: i64, patch: &Value) -> Result<Value, CoreError> {
        let patch = object(patch)?;
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut record = mistake_record(&transaction, identity)?;
        for field in ["cause", "notes", "status"] {
            if let Some(value) = patch.get(field) {
                record[field] = python_text(value).into();
            }
        }
        record["updated_at"] = timestamp()?.into();
        transaction.execute(
            "UPDATE mistakes SET payload=? WHERE id=?",
            params![serde_json::to_string(&record)?, identity],
        )?;
        bump_workspace_revision(&transaction)?;
        transaction.commit()?;
        Ok(record)
    }

    pub fn mistake_review_append(&self, identity: i64, patch: &Value) -> Result<Value, CoreError> {
        let patch = object(patch)?;
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut record = mistake_record(&transaction, identity)?;
        let now = timestamp()?;
        let status = patch
            .get("status")
            .or_else(|| record.get("status"))
            .cloned()
            .ok_or_else(|| invalid("错题状态缺失"))?;
        let review = json!({
            "date":now,
            "note":patch.get("note").map(python_text).unwrap_or_default(),
            "status":status
        });
        record
            .as_object_mut()
            .unwrap()
            .entry("review_records")
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| invalid("复习历史必须为数组"))?
            .push(review);
        record["status"] = status;
        record["updated_at"] = now.into();
        transaction.execute(
            "UPDATE mistakes SET payload=? WHERE id=?",
            params![serde_json::to_string(&record)?, identity],
        )?;
        bump_workspace_revision(&transaction)?;
        transaction.commit()?;
        Ok(record)
    }

    pub fn mistake_delete(&self, identity: i64) -> Result<Value, CoreError> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if transaction.execute("DELETE FROM mistakes WHERE id=?", [identity])? != 0 {
            bump_workspace_revision(&transaction)?;
        }
        transaction.commit()?;
        Ok(json!({"ok":true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceConfig;

    fn workspace() -> (tempfile::TempDir, Workspace, i64, i64) {
        let directory = tempfile::tempdir().unwrap();
        let workspace =
            Workspace::open(WorkspaceConfig::new(directory.path().join("合成 学习记录")).unwrap())
                .unwrap();
        let mut identities = Vec::new();
        for source in ["first", "second"] {
            let question = workspace
                .question_insert(json!({
                    "source_key":source, "question_type":"选择题", "stem_html":"<p>原始正文</p>",
                    "notes":"个人备注", "answer_html":"<p>原答案</p>",
                    "answer_reviewed":true,"revision":1,"unknown":{"保留":[1,null,"α"]}
                }))
                .unwrap();
            identities.push(question["id"].as_i64().unwrap());
        }
        (directory, workspace, identities[0], identities[1])
    }

    #[test]
    fn reordering_complete_duplicate_rows_preserves_each_rows_own_metadata() {
        let (_dir, workspace, id, _) = workspace();
        let a = json!({"question_id":id,"score":2,"answer_space":1,"hint":"first"});
        let b = json!({"question_id":id,"score":5,"answer_space":4,"notes":"second"});
        let basket = workspace.basket_create(&json!({"items":[a,b]})).unwrap();
        let basket_id = basket["id"].as_i64().unwrap();
        let updated = workspace.basket_update(basket_id, &json!({"items":[b,a],"complete_items":true})).unwrap();
        assert!(updated["items"][0].get("hint").is_none());
        assert!(updated["items"][1].get("notes").is_none());
        assert_eq!(updated["items"][0]["notes"],"second");
        assert_eq!(updated["items"][1]["hint"],"first");
        let questions = workspace.basket_questions(basket_id).unwrap();
        assert_eq!(questions[0]["score"],5.0);
        assert_eq!(questions[0]["answer_space"],4);
        assert_eq!(questions[1]["score"],2.0);
        assert_eq!(questions[1]["answer_space"],1);
    }

    #[test]
    fn basket_order_settings_and_current_content_survive_edits_and_deletion() {
        let (_directory, workspace, first, second) = workspace();
        let basket = workspace
            .basket_create(&json!({
                "name":"课堂练习", "question_ids":[second,first,second],
                "settings":{"default_score":2.5,"answer_space":0,"future_setting":"保留"}
            }))
            .unwrap();
        let basket_id = basket["id"].as_i64().unwrap();
        assert_eq!(basket["question_ids"], json!([second, first]));
        assert!(basket["items"][0].get("score").is_none());
        assert_eq!(basket["items"][0]["answer_space"], 0);
        let connection = workspace.connection().unwrap();
        let mut personal = basket.clone();
        personal["future_personal"] = json!({"笔记":"保留"});
        personal["items"][0]["future_item"] = json!(["保留"]);
        connection
            .execute(
                "UPDATE baskets SET payload=? WHERE id=?",
                params![personal.to_string(), basket_id],
            )
            .unwrap();
        drop(connection);
        let updated = workspace.basket_update(basket_id, &json!({
            "question_ids":[first,second], "settings":{"space_mode":"manual","answer_space":2}
        })).unwrap();
        assert_eq!(updated["future_personal"], personal["future_personal"]);
        assert_eq!(updated["items"][1]["future_item"], json!(["保留"]));
        assert_eq!(updated["settings"]["future_setting"], "保留");
        assert_eq!(updated["items"][0]["answer_space"], 0);
        let ui_saved = workspace
            .basket_update(
                basket_id,
                &json!({"items":[
                    {"question_id":first,"score":4,"answer_space":2},
                    {"question_id":second,"score":7,"answer_space":0}
                ]}),
            )
            .unwrap();
        assert_eq!(ui_saved["items"][1]["future_item"], json!(["保留"]));
        assert_eq!(ui_saved["items"][0]["score"], 4.0);
        assert_eq!(ui_saved["items"][0]["answer_space"], 2);
        workspace
            .question_update(
                first,
                1,
                json!({"notes":"后来的修改"}).as_object().unwrap().clone(),
            )
            .unwrap();
        assert_eq!(
            workspace.basket_questions(basket_id).unwrap()[0]["notes"],
            "后来的修改"
        );
        assert!(workspace.basket_get(basket_id).unwrap().get("snapshots").is_none());
        assert_eq!(workspace.baskets_list().unwrap().len(), 1);
        workspace.basket_delete(basket_id).unwrap();
        assert!(matches!(
            workspace.basket_get(basket_id),
            Err(CoreError::NotFound(_))
        ));
        assert_eq!(
            workspace.basket_delete(basket_id).unwrap(),
            json!({"ok":true})
        );
    }

    #[test]
    fn invalid_references_and_numeric_edges_leave_payload_and_revision_unchanged() {
        let (_directory, workspace, first, _second) = workspace();
        let basket = workspace
            .basket_create(&json!({"question_ids":[first]}))
            .unwrap();
        let identity = basket["id"].as_i64().unwrap();
        let revision = workspace.workspace_revision().unwrap();
        let original = workspace.basket_get(identity).unwrap();
        for patch in [
            json!({"name":"不能部分保存","items":[{"question_id":999999}]}),
            json!({"settings":{"answer_space":true}}),
            json!({"settings":{"answer_space":2.5}}),
            json!({"settings":{"default_score":"NaN"}}),
            json!({"settings":{"space_mode":"unknown"}}),
            json!({"items":[{"question_id":first,"score":1001}]}),
            json!({"items":[{"question_id":first,"answer_space":31}]}),
            json!({"items":[{}]}),
        ] {
            assert!(
                workspace.basket_update(identity, &patch).is_err(),
                "{patch}"
            );
            assert_eq!(workspace.basket_get(identity).unwrap(), original);
            assert_eq!(workspace.workspace_revision().unwrap(), revision);
        }
        let updated = workspace
            .basket_update(
                identity,
                &json!({
                    "settings":{"answer_space":"2","default_score":"4.5"},
                    "items":[{"question_id":first,"answer_space":2.9}]
                }),
            )
            .unwrap();
        assert_eq!(updated["items"][0]["answer_space"], 2);
        assert!(updated["items"][0].get("score").is_none());
        assert!(matches!(
            workspace.mistake_create(&json!({"question_id":999999})),
            Err(CoreError::NotFound(999999))
        ));
        assert!(matches!(
            workspace.mistake_update(999999, &json!({})),
            Err(CoreError::NotFound(999999))
        ));
    }

    #[test]
    fn mistake_and_review_closed_loop_preserves_unknown_fields_and_raw_questions() {
        let (_directory, workspace, first, _second) = workspace();
        let created = workspace
            .mistake_create(&json!({
                "question_id":first,"cause":"计算错误","notes":"个人分析"
            }))
            .unwrap();
        let identity = created["id"].as_i64().unwrap();
        let revision = workspace.workspace_revision().unwrap();
        assert_eq!(
            workspace
                .mistake_create(&json!({"question_id":first,"notes":"不得覆盖"}))
                .unwrap(),
            created
        );
        assert_eq!(workspace.workspace_revision().unwrap(), revision);
        let mut personal = created.clone();
        personal["future"] = json!({"未知":"保留"});
        personal["review_records"] =
            json!([{"date":"2020-01-01","note":"旧记录","status":"待复习","future":42}]);
        workspace
            .connection()
            .unwrap()
            .execute(
                "UPDATE mistakes SET payload=? WHERE id=?",
                params![personal.to_string(), identity],
            )
            .unwrap();
        let edited = workspace
            .mistake_update(
                identity,
                &json!({"cause":"漏条件","notes":"本地笔记","question_id":9999}),
            )
            .unwrap();
        assert_eq!(edited["question_id"], first);
        assert_eq!(edited["future"], personal["future"]);
        let reviewed = workspace
            .mistake_review_append(identity, &json!({"note":"重做正确","status":"已掌握"}))
            .unwrap();
        assert_eq!(reviewed["review_records"][0], personal["review_records"][0]);
        assert_eq!(reviewed["review_records"][1]["note"], "重做正确");
        assert_eq!(reviewed["status"], "已掌握");
        assert_eq!(
            workspace.mistakes_list("待复习").unwrap(),
            Vec::<Value>::new()
        );
        let listing = workspace.mistakes_list("已掌握").unwrap();
        assert_eq!(listing.len(), 1);
        assert_eq!(listing[0]["question"]["preview_question_type"], "选择题");
        assert_eq!(
            workspace.mistake_get(identity).unwrap()["notes"],
            "本地笔记"
        );
        assert!(
            workspace
                .question_get(first)
                .unwrap()
                .get("preview_question_type")
                .is_none()
        );
        assert!(
            workspace
                .mistake_review_append(identity, &json!({}))
                .is_ok()
        );
        assert_eq!(
            workspace.mistake_get(identity).unwrap()["review_records"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        workspace.mistake_delete(identity).unwrap();
        assert!(workspace.mistakes_list("").unwrap().is_empty());
        assert_eq!(
            workspace.mistake_delete(identity).unwrap(),
            json!({"ok":true})
        );
    }

    #[test]
    fn orphan_history_remains_readable_and_malformed_reviews_do_not_partially_write() {
        let (_directory, workspace, first, _second) = workspace();
        let basket = workspace
            .basket_create(&json!({"question_ids":[first]}))
            .unwrap();
        let basket_id = basket["id"].as_i64().unwrap();
        let mistake = workspace
            .mistake_create(&json!({"question_id":first}))
            .unwrap();
        let mistake_id = mistake["id"].as_i64().unwrap();
        let connection = workspace.connection().unwrap();
        connection.execute("UPDATE mistakes SET payload=json_set(payload,'$.review_records','旧版损坏数组') WHERE id=?",[mistake_id]).unwrap();
        drop(connection);
        let revision = workspace.workspace_revision().unwrap();
        assert!(
            workspace
                .mistake_review_append(mistake_id, &json!({"note":"不应保存"}))
                .is_err()
        );
        assert_eq!(workspace.workspace_revision().unwrap(), revision);
        let connection = workspace.connection().unwrap();
        let original: String = connection
            .query_row("SELECT payload FROM questions WHERE id=?", [first], |row| {
                row.get(0)
            })
            .unwrap();
        connection
            .execute("DELETE FROM mistakes WHERE id=?", [mistake_id])
            .unwrap();
        connection
            .execute(
                "DELETE FROM question_knowledge WHERE question_id=?",
                [first],
            )
            .unwrap();
        connection
            .execute("DELETE FROM question_methods WHERE question_id=?", [first])
            .unwrap();
        connection
            .execute("DELETE FROM question_index WHERE question_id=?", [first])
            .unwrap();
        connection
            .execute("DELETE FROM questions WHERE id=?", [first])
            .unwrap();
        drop(connection);
        assert_eq!(
            workspace.basket_get(basket_id).unwrap()["question_ids"],
            json!([first])
        );
        assert_eq!(workspace.workspace_revision().unwrap(), revision);
        let original: Value = serde_json::from_str(&original).unwrap();
        assert_eq!(original["stem_html"], "<p>原始正文</p>");
    }

    #[test]
    fn revision_write_failure_rolls_back_every_learning_mutation() {
        let (_directory, workspace, first, second) = workspace();
        let basket = workspace
            .basket_create(&json!({"question_ids":[first]}))
            .unwrap();
        let basket_id = basket["id"].as_i64().unwrap();
        let mistake = workspace
            .mistake_create(&json!({"question_id":first,"notes":"原笔记"}))
            .unwrap();
        let mistake_id = mistake["id"].as_i64().unwrap();
        let baskets_before = workspace.baskets_list().unwrap();
        let mistakes_before = workspace.mistakes_list("").unwrap();
        let revision = workspace.workspace_revision().unwrap();
        workspace
            .connection()
            .unwrap()
            .execute("ALTER TABLE workspace_meta RENAME TO interrupted_meta", [])
            .unwrap();
        for result in [
            workspace.basket_create(&json!({"question_ids":[second]})),
            workspace.basket_update(basket_id, &json!({"name":"不能写入"})),
            workspace.basket_delete(basket_id),
            workspace.mistake_create(&json!({"question_id":second})),
            workspace.mistake_update(mistake_id, &json!({"notes":"不能写入"})),
            workspace.mistake_review_append(mistake_id, &json!({"note":"不能写入"})),
            workspace.mistake_delete(mistake_id),
        ] {
            assert!(matches!(result, Err(CoreError::Sqlite(_))));
        }
        workspace
            .connection()
            .unwrap()
            .execute("ALTER TABLE interrupted_meta RENAME TO workspace_meta", [])
            .unwrap();
        assert_eq!(workspace.baskets_list().unwrap(), baskets_before);
        assert_eq!(workspace.mistakes_list("").unwrap(), mistakes_before);
        assert_eq!(workspace.workspace_revision().unwrap(), revision);
    }
}
