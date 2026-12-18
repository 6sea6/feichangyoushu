//! Resolve one explicit export request without changing stored records.
use crate::learning;
use crate::{CoreError, Workspace};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashSet,HashMap};
mod exam;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintMode {
    #[default]
    Student,
    InlineFull,
    EndFull,
    EndCompact,
}

impl PrintMode {
    pub fn resolve(teacher: bool, settings: &Value) -> Self {
        if !teacher {
            return Self::Student;
        }
        match settings.get("answer_layout").and_then(Value::as_str) {
            Some("end_full") => Self::EndFull,
            Some("end_compact") => Self::EndCompact,
            _ => Self::InlineFull,
        }
    }

    pub fn includes_answers(self) -> bool {
        self != Self::Student
    }

    pub fn inline_teacher(self) -> bool {
        self == Self::InlineFull
    }

    pub fn has_appendix(self) -> bool {
        matches!(self, Self::EndFull | Self::EndCompact)
    }

    pub fn is_compact_appendix(self) -> bool {
        self == Self::EndCompact
    }

    pub fn student_front(self) -> bool {
        !self.inline_teacher()
    }
}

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

/// Effective item mark beside the number. Uniform sections state it in their title.
pub fn question_number_score(question: &Value) -> Option<&Value> {
    question.get("score").filter(|score| !score.is_null() && question["_print_score_in_heading"] != true)
}

impl ExportInput {
    pub fn print_mode(&self) -> PrintMode {
        PrintMode::resolve(self.request.teacher, &self.settings)
    }

    /// Catalog HTML is one classroom; printed downloads are one file per
    /// logical lesson. A composed basket always remains one paper.
    pub fn is_multi_file_download(&self)->bool {
        if self.request.format==ExportFormat::Html || !matches!(self.request.source,ExportSource::Catalog{..}) {return false;}
        let mut keys=self.questions.iter().map(exam::lesson_key);
        keys.next().is_some_and(|first|keys.any(|key|key!=first))
    }
    pub fn download_files(&self)->Vec<Self> {
        if self.request.format==ExportFormat::Html || !matches!(self.request.source,ExportSource::Catalog{..}) {return vec![self.clone()];}
        let mut groups:Vec<Vec<Value>>=vec![];let mut positions=HashMap::new();
        for q in &self.questions {
            let key=exam::lesson_key(q);
            let index=*positions.entry(key).or_insert_with(||{groups.push(vec![]);groups.len()-1});
            groups[index].push(q.clone());
        }
        if groups.len()<2{return vec![self.clone()];}
        groups.into_iter().map(|mut questions|{
            if questions[0]["_print_complete_exam"] == true { exam::group_questions(&mut questions); }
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
                let mut query=transaction.prepare_cached("SELECT id,payload FROM questions WHERE id IN (SELECT value FROM json_each(?))")?;
                for chunk in question_ids.chunks(256) {
                    let mut rows=query.query_map([serde_json::to_string(chunk)?],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<HashMap<_,_>>>()?;
                    for &identity in chunk {
                        positive(identity)?;
                        if !seen.insert(identity) {continue;}
                        let payload=rows.remove(&identity).ok_or(CoreError::NotFound(identity))?;
                        let mut question=crate::workspace::decode_question(identity,&payload)?;
                        question["_print_source_answer_space"]=question["answer_space"].clone();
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
        let print = request.format != ExportFormat::Html;
        let catalog = matches!(request.source, ExportSource::Catalog { .. });
        let complete = if print && catalog {
            exam::complete_lessons(&transaction, &questions)?
        } else { HashSet::new() };
        let include_scores = settings.get("include_scores").and_then(Value::as_bool);
        for question in &mut questions {
            crate::retrieval::prepare_export(&transaction, question, &self.config().assets_path(), request.teacher)?;
            let complete_exam = !complete.is_empty() && complete.contains(&exam::lesson_key(question));
            if let Some(row) = question.as_object_mut() {
                row.remove("_print_section_heading");
                row.remove("_print_score_in_heading");
                row.remove("_print_complete_exam");
                if print && catalog && !complete_exam {
                    row.remove("score");
                }
            }
            if print && !catalog {
                let manual_score = question["_print_source_score"].take();
                if include_scores == Some(false) || manual_score.is_null() {
                    if let Some(row) = question.as_object_mut() {
                        row.remove("score");
                    }
                } else {
                    question["score"] = manual_score;
                }
            } else if complete_exam {
                question["_print_complete_exam"] = true.into();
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
        if print && (!catalog || complete.len() == 1 && questions.iter().all(|q| q["_print_complete_exam"] == true)) {
            exam::group_questions(&mut questions);
        }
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
    if let Some(layout) = object.get("answer_layout") {
        if !matches!(layout.as_str(),Some("inline_full"|"end_full"|"end_compact")) {
            return Err(CoreError::InvalidInput("答案排布无效".into()));
        }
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
    if let Some(value) = settings.get("include_scores") {
        if !value.is_null() && !value.is_boolean() {
            return Err(CoreError::InvalidInput("导出分值选项必须为布尔值".into()));
        }
    }
    Ok(())
}

fn catalog_title(questions: &[Value]) -> String {
    let paths = questions
        .iter()
        .map(|question| {
            crate::course_catalog::display_path(question["catalog_path"].as_array().cloned().unwrap_or_default())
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
        if ["topic", "lesson", "chapter", "course", "term"].contains(&entry["kind"].as_str().unwrap_or(""))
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
