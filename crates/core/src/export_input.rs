//! Resolve one explicit export request without changing stored records.
use crate::learning;
use crate::{CoreError, Workspace};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Html,
    Docx,
    Pdf,
}
impl ExportFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Docx => "docx",
            Self::Pdf => "pdf",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExportSource {
    Catalog {
        question_ids: Vec<i64>,
    },
    Basket {
        basket_id: i64,
        #[serde(default)]
        draft: Option<Value>,
    },
    Snapshot {
        basket_id: i64,
        snapshot_id: i64,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    pub source: ExportSource,
    pub format: ExportFormat,
    #[serde(default)]
    pub teacher: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub settings: Option<Value>,
}
#[derive(Clone, Debug)]
pub struct ExportInput {
    pub request: ExportRequest,
    pub title: String,
    pub filename: String,
    pub settings: Value,
    pub questions: Vec<Value>,
}

impl Workspace {
    pub fn export_input(&self, request: &ExportRequest) -> Result<ExportInput, CoreError> {
        let invalid = |message: &str| CoreError::InvalidInput(message.into());
        let positive = |identity: i64| {
            if identity > 0 {
                Ok(())
            } else {
                Err(invalid("导出身份必须为正整数"))
            }
        };
        let mut connection = self.connection()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Deferred)?;
        let (questions, settings, default_title) = match &request.source {
            ExportSource::Catalog { question_ids } => {
                if question_ids.is_empty() || question_ids.len() > 10_000 {
                    return Err(invalid("请选择1至10000道有效题目"));
                }
                let mut seen = HashSet::new();
                let mut questions = Vec::new();
                for identity in question_ids {
                    positive(*identity)?;
                    if seen.insert(*identity) {
                        questions.push(learning::question_record(&transaction, *identity)?);
                    }
                }
                let mut settings = request.settings.clone().unwrap_or_else(|| json!({}));
                if !settings.is_object() {
                    return Err(invalid("导出设置必须为对象"));
                }
                let mode = match settings.get("space_mode") {
                    None => "auto",
                    Some(value) => value.as_str().ok_or_else(|| invalid("答题空间模式无效"))?,
                };
                if !["auto", "manual"].contains(&mode) {
                    return Err(invalid("答题空间模式无效"));
                }
                settings["space_mode"] = mode.into();
                settings["answer_space"] = learning::answer_lines(
                    settings.get("answer_space").unwrap_or(&json!(3)),
                    false,
                )?;
                if let Some(score) = settings.get("default_score") {
                    settings["default_score"] = learning::score(score)?;
                }
                let title = catalog_title(&questions);
                (questions, settings, title)
            }
            ExportSource::Basket { basket_id, draft } => {
                positive(*basket_id)?;
                let mut basket = learning::basket_record(&transaction, *basket_id)?;
                if let Some(draft) = draft {
                    basket = learning::normalize_basket(&transaction, draft, Some(basket))?;
                }
                let questions = learning::frozen_questions(&transaction, &basket)?;
                (
                    questions,
                    basket.get("settings").cloned().unwrap_or_else(|| json!({})),
                    basket["name"].as_str().unwrap_or("练习").to_owned(),
                )
            }
            ExportSource::Snapshot {
                basket_id,
                snapshot_id,
            } => {
                positive(*basket_id)?;
                positive(*snapshot_id)?;
                let snapshot = learning::required_record(
                    &transaction,
                    "SELECT payload FROM snapshots WHERE id=?",
                    *snapshot_id,
                )?;
                if snapshot["basket_id"].as_i64() != Some(*basket_id) {
                    return Err(invalid("快照不属于当前题篮"));
                }
                let questions = snapshot["questions"]
                    .as_array()
                    .ok_or_else(|| invalid("快照缺少冻结题目"))?
                    .clone();
                (
                    questions,
                    snapshot
                        .get("settings")
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                    snapshot["title"].as_str().unwrap_or("历史练习").to_owned(),
                )
            }
        };
        if questions.is_empty() || questions.len() > 10_000 {
            return Err(invalid("导出题目数量须为1至10000"));
        }
        let title = request
            .title
            .as_deref()
            .filter(|title| !title.is_empty())
            .unwrap_or(&default_title)
            .chars()
            .take(200)
            .collect::<String>();
        let filename = format!("{}.{}", download_stem(&title), request.format.extension());
        transaction.commit()?;
        Ok(ExportInput {
            request: request.clone(),
            title,
            filename,
            settings,
            questions,
        })
    }
}

fn catalog_title(questions: &[Value]) -> String {
    let paths = questions
        .iter()
        .map(|question| {
            question["catalog_path"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[])
        })
        .collect::<Vec<_>>();
    let length = paths.iter().map(|path| path.len()).min().unwrap_or(0);
    let mut common = vec![];
    for index in 0..length {
        let first = &paths[0][index];
        if paths
            .iter()
            .skip(1)
            .any(|path| path[index]["id"] != first["id"] || path[index]["kind"] != first["kind"])
        {
            break;
        }
        common.push(first);
    }
    if let Some(title) = common.iter().rev().find_map(|entry| {
        if ["topic", "lesson", "chapter", "course"].contains(&entry["kind"].as_str().unwrap_or(""))
        {
            entry["title"].as_str().filter(|title| !title.is_empty())
        } else {
            None
        }
    }) {
        return title.to_owned();
    }
    for field in ["lesson", "chapter", "group"] {
        let values = questions
            .iter()
            .map(|question| question[field].as_str().unwrap_or("").trim())
            .collect::<HashSet<_>>();
        if values.len() == 1 {
            if let Some(value) = values.iter().next().filter(|value| !value.is_empty()) {
                return (*value).into();
            }
        }
    }
    "原资料选题".into()
}

pub fn question_type(question: &Value) -> String {
    crate::projection::derived_question_type(question)
}

fn download_stem(title: &str) -> String {
    let replaced = title
        .chars()
        .map(|character| {
            if character < '\u{20}' || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect::<String>();
    let mut stem = replaced
        .trim()
        .trim_end_matches(['.', ' '])
        .chars()
        .take(100)
        .collect::<String>();
    stem = stem.trim_end_matches(['.', ' ']).to_owned();
    if stem.is_empty() {
        stem = "原资料选题".into();
    }
    let base = stem.split('.').next().unwrap_or("").to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str())
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.len() == 4
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
    {
        stem.insert(0, '_');
    }
    stem
}
