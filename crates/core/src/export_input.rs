//! Resolve one explicit export request without changing stored records.
use crate::learning;
use crate::{CoreError, Workspace};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashSet,HashMap};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Html,
    Docx,
    #[serde(alias = "native_pdf")]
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

impl ExportInput {
    /// Catalog HTML is one classroom; printed downloads are one file per
    /// logical lesson. A composed basket always remains one paper.
    pub fn download_files(&self)->Vec<Self> {
        if self.request.format==ExportFormat::Html || !matches!(self.request.source,ExportSource::Catalog{..}) {return vec![self.clone()];}
        let mut groups:Vec<Vec<Value>>=vec![];let mut positions=HashMap::new();
        for q in &self.questions {
            let path=q["catalog_path"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let lesson=path.iter().position(|n|n["kind"]=="lesson");
            let key=if let Some(index)=lesson {
                json!(path[..=index].iter().map(|n|json!([n["kind"],n["id"]])).collect::<Vec<_>>()).to_string()
            }else if q["source_lesson"].as_str().is_some_and(|s|!s.is_empty()) {
                json!([q["course_id"],q["source_chapter"],q["source_lesson"]]).to_string()
            }else {json!(path.iter().filter(|n|n["kind"]!="section"&&n["kind"]!="topic").map(|n|json!([n["kind"],n["id"]])).collect::<Vec<_>>()).to_string()};
            let index=*positions.entry(key).or_insert_with(||{groups.push(vec![]);groups.len()-1});
            groups[index].push(q.clone());
        }
        if groups.len()<2{return vec![self.clone()];}
        groups.into_iter().map(|questions|{
            let title=questions[0]["catalog_path"].as_array().and_then(|p|p.iter().find(|n|n["kind"]=="lesson")).and_then(|n|n["title"].as_str()).filter(|s|!s.trim().is_empty()).map(str::to_owned).unwrap_or_else(||catalog_title(&questions));
            let mut request=self.request.clone();request.source=ExportSource::Catalog{question_ids:questions.iter().filter_map(|q|q["id"].as_i64()).collect()};request.title=Some(title.clone());
            Self{filename:format!("{}.{}",download_stem(&title),request.format.extension()),request,title,settings:self.settings.clone(),questions}
        }).collect()
    }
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
        let (mut questions, mut settings, default_title) = match &request.source {
            ExportSource::Catalog { question_ids } => {
                if question_ids.is_empty() || question_ids.len() > 10_000 {
                    return Err(invalid("请选择1至10000道有效题目"));
                }
                let mut seen = HashSet::new();
                let mut questions = Vec::new();
                for identity in question_ids {
                    positive(*identity)?;
                    if seen.insert(*identity) {
                        let mut question = learning::question_record(&transaction, *identity)?;
                        question["_print_source_answer_space"] = question["answer_space"].clone();
                        questions.push(question);
                    }
                }
                let title = catalog_title(&questions);
                (questions, json!({}), title)
            }
            ExportSource::Basket { basket_id, draft } => {
                positive(*basket_id)?;
                let mut basket = learning::basket_record(&transaction, *basket_id)?;
                if let Some(draft) = draft {
                    basket = learning::normalize_basket(&transaction, draft, Some(basket))?;
                }
                (
                    learning::export_basket_questions(&transaction, &basket)?,
                    basket.get("settings").cloned().unwrap_or_else(|| json!({})),
                    basket["name"].as_str().unwrap_or("练习").to_owned(),
                )
            }
        };
        // Source selection supplies content and item overrides only. Defaults and
        // explicit request overrides have identical meaning at every entry point.
        normalize_export_settings(&mut settings, request.settings.as_ref())?;
        for question in &mut questions {
            crate::retrieval::prepare_export(&transaction, question, &self.config().assets_path(), request.teacher)?;
            if question.get("score").is_none_or(Value::is_null) {
                if let Some(score) = settings.get("default_score") {
                    question["score"] = score.clone();
                }
            }
            if settings["space_mode"] == "manual" {
                if question.get("answer_space").is_none_or(Value::is_null) {
                    question["answer_space"] = settings["answer_space"].clone();
                }
                question["_print_source_answer_space"] = question["answer_space"].clone();
            }
        }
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

fn normalize_export_settings(settings: &mut Value, overrides: Option<&Value>) -> Result<(), CoreError> {
    let invalid = || CoreError::InvalidInput("导出设置必须为对象".into());
    let object = settings.as_object_mut().ok_or_else(invalid)?;
    if let Some(overrides) = overrides {
        object.extend(overrides.as_object().ok_or_else(invalid)?.clone());
    }
    let mode = object.entry("space_mode").or_insert_with(|| json!("auto"));
    if mode != "auto" && mode != "manual" {
        return Err(CoreError::InvalidInput("答题空间模式无效".into()));
    }
    settings["answer_space"] = learning::answer_lines(settings.get("answer_space").unwrap_or(&json!(3)), true)?;
    if let Some(score) = settings.get("default_score") {
        settings["default_score"] = learning::score(score)?;
    }
    settings["answer_placeholder"] = crate::answer_slots::enabled(settings)?.into();
    Ok(())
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
