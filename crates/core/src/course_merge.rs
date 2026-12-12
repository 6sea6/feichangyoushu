use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::CoreError;
use crate::compat_json::{self, PythonJsonStyle};
use crate::course_validation::{search_text, validate_manifest_structure};

pub const FIELDS: [&str; 13] = [
    "number",
    "question_type",
    "score",
    "stem_html",
    "pages",
    "course_layout",
    "print_layout",
    "answer_html",
    "answer_reviewed",
    "knowledge",
    "methods",
    "difficulty",
    "classroom_layout",
];
pub const BODY: [&str; 4] = ["stem_html", "pages", "course_layout", "print_layout"];
pub const ANSWER: [&str; 2] = ["answer_html", "answer_reviewed"];
const QUESTION_TYPES: [&str; 5] = ["选择题", "填空题", "解答题", "综合题", "待判断"];
const CATALOG_FIELDS: [&str; 12] = [
    "content_version",
    "catalog_path",
    "catalog_source",
    "course_id",
    "group",
    "chapter",
    "lesson",
    "section",
    "source_chapter",
    "source_lesson",
    "source_section",
    "package_source_key",
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    New,
    Updated,
    Unchanged,
    Conflict,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

fn object<'value>(
    value: &'value Value,
    label: &str,
) -> Result<&'value Map<String, Value>, CoreError> {
    value
        .as_object()
        .ok_or_else(|| invalid(format!("{label}必须为对象")))
}

pub fn baseline(value: &Value) -> Result<String, CoreError> {
    compat_json::digest(value, PythonJsonStyle::CourseCompact).map_err(invalid)
}

// An omitted optional score makes no claim about an existing local/original mark.
fn supplied_fields(question: &Value) -> impl Iterator<Item = &'static str> + '_ {
    FIELDS.into_iter().filter(move |field| *field != "score" || question["score"].is_number())
}

pub fn field_hashes(question: &Value) -> Result<Value, CoreError> {
    object(question, "题目")?;
    let mut result = Map::new();
    for field in supplied_fields(question) {
        result.insert(field.to_owned(), Value::String(baseline(&question[field])?));
    }
    Ok(Value::Object(result))
}

pub fn validate_version(
    existing_dataset: Option<&Value>,
    manifest: &Value,
) -> Result<(), CoreError> {
    let incoming_revision = positive_integer(&manifest["course"]["revision"])?;
    if let Some(existing) = existing_dataset {
        let old_revision = positive_integer(&existing["revision"])?;
        let order = incoming_revision
            .len()
            .cmp(&old_revision.len())
            .then_with(|| incoming_revision.cmp(&old_revision));
        if order.is_lt()
            || (incoming_revision == old_revision
                && existing["digest"].as_str() != Some(baseline(manifest)?.as_str()))
        {
            return Err(CoreError::CourseVersionConflict(
                "课程版本较旧或同版本内容不同，请由制作者提高版本后重试".to_owned(),
            ));
        }
    }
    Ok(())
}

fn positive_integer(value: &Value) -> Result<String, CoreError> {
    let text = value
        .as_number()
        .ok_or_else(|| invalid("版本必须为正整数"))?
        .to_string();
    if !text.bytes().all(|digit| digit.is_ascii_digit()) {
        return Err(invalid("版本必须为正整数"));
    }
    let digits = text.trim_start_matches('0');
    if digits.is_empty() {
        return Err(invalid("版本必须为正整数"));
    }
    Ok(digits.to_owned())
}

pub(crate) fn increment_revision(value: Option<&Value>) -> Result<Value, CoreError> {
    let mut digits = positive_integer(value.unwrap_or(&json!(1)))?.into_bytes();
    let mut carry = true;
    for digit in digits.iter_mut().rev() {
        if *digit == b'9' {
            *digit = b'0';
        } else {
            *digit += 1;
            carry = false;
            break;
        }
    }
    if carry {
        digits.insert(0, b'1');
    }
    Ok(serde_json::from_slice(&digits)?)
}

fn escape_html(source: &str) -> String {
    source
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

pub fn compatibility_pages(pages: &[Value]) -> Result<Value, CoreError> {
    compatibility_pages_with_ids(pages,true)
}
/// Old snapshots did not carry IDs on unanchored figures. Recognize only that
/// exact generated form; actual edits and authored HTML remain authoritative.
pub fn matches_compatibility_pages(current:&Value,pages:&[Value])->Result<bool,CoreError>{
    let current=crate::answer_slots::normalized_pages(current);
    Ok(current==crate::answer_slots::normalized_pages(&compatibility_pages(pages)?) || current==crate::answer_slots::normalized_pages(&compatibility_pages_with_ids(pages,false)?))
}
fn compatibility_pages_with_ids(pages:&[Value],instance_ids:bool)->Result<Value,CoreError>{
    let mut result = Vec::with_capacity(pages.len());
    for page in pages {
        if page["layout"]=="authored" {
            result.push(json!({"id":page["id"],"html":page["html"]}));
            continue;
        }
        let markup = page["html"]
            .as_str()
            .ok_or_else(|| invalid("正文页HTML无效"))?;
        let mut anchored=crate::export_tree::parse(markup);
        if !crate::figure_anchors::references(&anchored)?.is_empty() {
            crate::figure_anchors::validate_page(page)?;
            let mut figures=page["figures"].as_array().into_iter().flatten().map(|f|crate::figure_anchors::figure(f,page["layout"]=="options")).collect::<Result<Vec<_>,_>>()?;
            crate::figure_anchors::resolve(&mut anchored,&mut figures)?;
            let mut content=format!("<div class=\"qtext\">{}</div>",anchored.serialize());
            for figure in figures { content.push_str(&figure.serialize()); }
            result.push(json!({"id":page["id"],"html":content}));
            continue;
        }
        let mut content = format!("<div class=\"qtext\">{markup}</div>");
        if let Some(figures) = page.get("figures").and_then(Value::as_array) {
            for figure in figures {
                let class_name = if page["layout"] == "options" {
                    "figure-group option-figure"
                } else {
                    "figure-group"
                };
                let source = figure["src"]
                    .as_str()
                    .ok_or_else(|| invalid("题图素材引用无效"))?;
                let alternate = figure.get("alt").and_then(Value::as_str).unwrap_or("");
                let identity=if instance_ids{figure["id"].as_str().filter(|id|!id.is_empty()).map(|id|format!(" data-figure-id=\"{}\"",escape_html(id))).unwrap_or_default()}else{String::new()};
                content.push_str(&format!(
                    "<div class=\"{class_name}\"{identity}><img src=\"{}\" alt=\"{}\">",
                    escape_html(source),
                    escape_html(alternate)
                ));
                if let Some(label) = figure.get("label").and_then(Value::as_str)
                    && !label.is_empty()
                {
                    content.push_str(&format!(
                        "<div class=\"figure-caption\">{}</div>",
                        escape_html(label)
                    ));
                }
                content.push_str("</div>");
            }
        }
        result.push(json!({"id":page["id"], "html":content}));
    }
    Ok(Value::Array(result))
}

pub fn records(manifest: &Value, created_at: &str) -> Result<Vec<Value>, CoreError> {
    validate_manifest_structure(manifest)?;
    records_from_validated(manifest, created_at)
}

/// Only the immutable, fully checked package may bypass repeated validation.
pub(crate) fn records_from_validated(manifest: &Value, created_at: &str) -> Result<Vec<Value>, CoreError> {
    let course = &manifest["course"];
    let course_id = course["id"].as_str().unwrap();
    let sources: HashMap<_, _> = manifest["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| (source["id"].as_str().unwrap(), source))
        .collect();
    let mut result = Vec::with_capacity(sources.len());
    for chapter in manifest["chapters"].as_array().unwrap() {
        for lesson in chapter["lessons"].as_array().unwrap() {
            for section in lesson["sections"].as_array().unwrap() {
                let section_id = section["id"].as_str().unwrap();
                let (path, navigation_source) = if let Some(catalog) = course.get("catalog") {
                    (
                        catalog["paths"][section_id].clone(),
                        catalog
                            .get("section_sources")
                            .and_then(|overrides| overrides.get(section_id))
                            .unwrap_or(&catalog["source"])
                            .clone(),
                    )
                } else {
                    (
                        Value::Array(
                            [
                                (course, "course"),
                                (chapter, "chapter"),
                                (lesson, "lesson"),
                                (section, "section"),
                            ]
                            .into_iter()
                            .map(|(node, kind)| {
                                json!({"id":node["id"], "title":node["title"], "kind":kind})
                            })
                            .collect(),
                        ),
                        json!({"id":course["id"], "title":course["title"]}),
                    )
                };
                for question_id in section["question_ids"].as_array().unwrap() {
                    let question_id = question_id.as_str().unwrap();
                    let source = sources[question_id];
                    let original_pages=compatibility_pages_with_ids(source["pages"].as_array().unwrap(),manifest["version"]==3)?;
                    let pages = source.get("current_content").and_then(|content|content.get("pages")).cloned()
                        .unwrap_or_else(||original_pages.clone());
                    let stem = crate::reconstruct_stem_html(&pages).unwrap_or_default();
                    let source_hash = baseline(source)?;
                    let section_title = section["title"].as_str().unwrap();
                    let default_type = if QUESTION_TYPES.contains(&section_title) {
                        section_title
                    } else {
                        "待判断"
                    };
                    let mut question = json!({
                        "source_key":source.get("source_key").cloned().unwrap_or(json!(format!("course:{course_id}:{question_id}"))),
                        "source_question_id":question_id,
                        "course_id":course["id"],
                        "catalog_path":path,
                        "catalog_source":navigation_source,
                        "number":source.get("number").cloned().unwrap_or(json!("")),
                        "question_type":source.get("question_type").cloned().unwrap_or(json!(default_type)),
                        "group":course["title"],
                        "chapter":chapter["title"],
                        "lesson":lesson["title"],
                        "section":section["title"],
                        "source_chapter":chapter["id"],
                        "source_lesson":lesson["id"],
                        "source_section":section["id"],
                        "course_layout":source["pages"],
                        "print_layout":source.get("print_layout").cloned().unwrap_or(Value::Null),
                        "pages":pages,
                        "source_pages":original_pages,
                        "stem_html":stem,
                        "plain_text":search_text(&stem)?,
                        "revision":1,
                        "created_at":created_at,
                        "answer_html":source.get("answer_html").cloned().unwrap_or(json!("")),
                        "answer_reviewed":source.get("answer_reviewed").cloned().unwrap_or(json!(false)),
                        "knowledge":source.get("knowledge").cloned().unwrap_or(json!([])),
                        "methods":source.get("methods").cloned().unwrap_or(json!([])),
                        "difficulty":source.get("difficulty").cloned().unwrap_or(json!(3)),
                        "notes":"",
                        "reviewed":false,
                        "body_edited":false,
                        "transcription_status":"original_text",
                        "source_sha256":source_hash,
                        "source_file":course["title"],
                        "classroom_layout":source.get("classroom_layout").or_else(||course.get("classroom")).cloned().unwrap_or(Value::Null),
                        "package_incoming_hash":source_hash,
                    });
                    if let Some(score) = source.get("score") { question["score"] = score.clone(); }
                    if manifest["version"]==3 {question["content_version"]=3.into();}
                    if source.get("source_key").is_some() {question["package_source_key"]=format!("course:{course_id}:{question_id}").into();}
                    if let Some(content)=source.get("current_content") {
                        for field in crate::course_validation::CURRENT_TEXT.iter().chain(crate::course_validation::CURRENT_FLAGS).copied().chain(["source_pages","transcription_warnings"]) {
                            if let Some(value)=content.get(field) {question[field]=value.clone();}
                        }
                        question["stem_html"]=crate::question_edit::sanitize_edit_html(question["stem_html"].as_str().unwrap())?.into();
                        for page in question["pages"].as_array_mut().unwrap() {
                            page["html"]=crate::question_edit::sanitize_edit_html(page["html"].as_str().unwrap())?.into();
                        }
                        for page in question["source_pages"].as_array_mut().unwrap() {
                            page["html"]=crate::question_edit::sanitize_edit_html(page["html"].as_str().unwrap())?.into();
                        }
                        // Keep the canonical semantic representation for unchanged pages.
                        // Sanitizer attribute ordering must not turn a figure layout into
                        // the edited-HTML rendering path on a full-library round trip.
                        let canonical_pages=compatibility_pages(source["pages"].as_array().unwrap())?;
                        let mut safe_original=canonical_pages.clone();
                        for page in safe_original.as_array_mut().unwrap() {
                            page["html"]=crate::question_edit::sanitize_edit_html(page["html"].as_str().unwrap())?.into();
                        }
                        if question["pages"]==safe_original {question["pages"]=canonical_pages.clone();}
                        if question["source_pages"]==safe_original {question["source_pages"]=canonical_pages;}
                        if question["stem_html"]==crate::question_edit::sanitize_edit_html(&stem)? {question["stem_html"]=stem.clone().into();}
                        question["answer_html"]=crate::question_edit::sanitize_edit_html(question["answer_html"].as_str().unwrap())?.into();
                    }
                    if let Some(pages)=crate::prose::normalized_pages(&question) {
                        question["pages"]=pages.into();
                        question["stem_html"]=crate::reconstruct_stem_html(&question["pages"]).unwrap_or_default().into();
                    }
                    crate::answer_slots::normalize_body(&mut question);
                    crate::choice_text::repair_record(&mut question);
                    question["plain_text"]=search_text(question["stem_html"].as_str().unwrap())?.into();
                    for (field, kind) in [
                        ("group", "course"),
                        ("chapter", "chapter"),
                        ("lesson", "lesson"),
                    ] {
                        question[field] = path
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|node| node["kind"] == kind)
                            .unwrap()["title"]
                            .clone();
                    }
                    question["package_baseline"] = field_hashes(&question)?;
                    result.push(question);
                }
            }
        }
    }
    Ok(result)
}

fn normalized_integer(source: &str) -> String {
    let negative = source.starts_with('-');
    let digits = source.trim_start_matches('-').trim_start_matches('0');
    if digits.is_empty() {
        "0".to_owned()
    } else if negative {
        format!("-{digits}")
    } else {
        digits.to_owned()
    }
}

fn float_integer(number: f64) -> Option<String> {
    if !number.is_finite() || number.fract() != 0.0 {
        return None;
    }
    if number == 0.0 {
        return Some("0".to_owned());
    }
    let bits = number.abs().to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1023 - 52;
    let significand = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    let mut digits = if exponent < 0 {
        (significand >> (-exponent as u32)).to_string()
    } else {
        significand.to_string()
    };
    for _ in 0..exponent.max(0) {
        let mut carry = 0;
        let mut doubled = Vec::with_capacity(digits.len() + 1);
        for digit in digits.bytes().rev() {
            let value = (digit - b'0') * 2 + carry;
            doubled.push(b'0' + value % 10);
            carry = value / 10;
        }
        if carry != 0 {
            doubled.push(b'0' + carry);
        }
        doubled.reverse();
        digits = String::from_utf8(doubled).unwrap();
    }
    Some(if number.is_sign_negative() {
        format!("-{digits}")
    } else {
        digits
    })
}

pub(crate) fn python_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left_child, right_child)| python_equal(left_child, right_child))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| {
                    right
                        .get(key)
                        .is_some_and(|other| python_equal(value, other))
                })
        }
        (Value::Bool(left), Value::Number(_)) => python_equal(&json!(i32::from(*left)), right),
        (Value::Number(_), Value::Bool(right)) => python_equal(left, &json!(i32::from(*right))),
        (Value::Number(left), Value::Number(right)) => {
            let left_text = left.to_string();
            let right_text = right.to_string();
            let left_float = left_text.contains(['.', 'e', 'E']);
            let right_float = right_text.contains(['.', 'e', 'E']);
            match (left_float, right_float) {
                (false, false) => normalized_integer(&left_text) == normalized_integer(&right_text),
                (true, true) => left.as_f64() == right.as_f64(),
                (true, false) => left
                    .as_f64()
                    .and_then(float_integer)
                    .is_some_and(|integer| integer == normalized_integer(&right_text)),
                (false, true) => right
                    .as_f64()
                    .and_then(float_integer)
                    .is_some_and(|integer| integer == normalized_integer(&left_text)),
            }
        }
        _ => left == right,
    }
}

pub fn different_fields(existing: &Value, incoming: &Value) -> Vec<String> {
    supplied_fields(incoming)
        .filter(|field| !python_equal(&existing[*field], &incoming[*field]))
        .map(str::to_owned)
        .collect()
}

fn group_changed(fields: &[&str], hashes: &Value, prior: &Value, fallback: &Value) -> bool {
    fields
        .iter()
        .any(|field| hashes[*field] != *prior.get(*field).unwrap_or(&fallback[*field]))
}

fn previous_baseline(existing: &Value) -> Result<Value, CoreError> {
    match existing.get("package_baseline") {
        None => Ok(json!({})),
        Some(value) if value.is_object() => Ok(value.clone()),
        _ => Err(invalid("已有课程字段基线无效")),
    }
}

fn pending_fields(existing: &Value) -> Result<Vec<String>, CoreError> {
    let Some(pending) = existing.get("package_pending") else {
        return Ok(Vec::new());
    };
    object(pending, "已有课程待处理记录")?;
    let Some(fields) = pending.get("fields") else {
        return Ok(Vec::new());
    };
    fields
        .as_array()
        .ok_or_else(|| invalid("已有课程待处理字段无效"))?
        .iter()
        .filter(|field| *field != "title")
        .map(|field| {
            field
                .as_str()
                .filter(|name| FIELDS.contains(name))
                .map(str::to_owned)
                .ok_or_else(|| invalid("已有课程待处理字段无效"))
        })
        .collect()
}

pub fn classify(existing: Option<&Value>, incoming: &Value) -> Result<ChangeKind, CoreError> {
    object(incoming, "新版题目")?;
    let Some(existing) = existing else {
        return Ok(ChangeKind::New);
    };
    object(existing, "已有题目")?;
    let prior = previous_baseline(existing)?;
    let local = field_hashes(existing)?;
    let fresh = field_hashes(incoming)?;
    if prior.get("score").is_none() && existing["score"].is_number() && incoming["score"].is_number()
        && !python_equal(&existing["score"], &incoming["score"]) {
        return Ok(ChangeKind::Conflict);
    }
    let overlaps = supplied_fields(incoming).any(|field| {
        prior.get(field).is_some()
            && local[field] != prior[field]
            && fresh[field] != prior[field]
            && local[field] != fresh[field]
    });
    let pending_diff = pending_fields(existing)?
        .iter()
        .any(|field| (field != "score" || incoming["score"].is_number()) && !python_equal(&existing[field], &incoming[field]));
    if (prior.as_object().unwrap().is_empty() && !different_fields(existing, incoming).is_empty())
        || pending_diff
    {
        return Ok(ChangeKind::Conflict);
    }
    let semantic_content_unchanged = supplied_fields(incoming).all(|field| {
        fresh[field] == *prior.get(field).unwrap_or(&local[field])
    });
    if incoming["package_incoming_hash"] == existing["package_incoming_hash"] || semantic_content_unchanged {
        let missing_type = prior.get("question_type").is_none()
            && !truthy(&existing["question_type"])
            && incoming["question_type"] != "待判断";
        return Ok(
            if missing_type || existing["score"].is_null() && incoming["score"].is_number()
                || ["catalog_path", "catalog_source", "classroom_layout"]
                    .iter()
                    .any(|field| !python_equal(&incoming[*field], &existing[*field]))
            {
                ChangeKind::Updated
            } else {
                ChangeKind::Unchanged
            },
        );
    }
    let upstream_body = group_changed(&BODY, &fresh, &prior, &local);
    let local_body = group_changed(&BODY, &local, &prior, &local);
    let upstream_answer = group_changed(&ANSWER, &fresh, &prior, &local);
    let local_answer = group_changed(&ANSWER, &local, &prior, &local);
    Ok(
        if overlaps
            || (upstream_answer && local_answer)
            || (upstream_body
                && (local_body
                    || truthy(&existing["body_edited"])
                    || truthy(&existing["reviewed"])))
        {
            ChangeKind::Conflict
        } else {
            ChangeKind::Updated
        },
    )
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(boolean) => *boolean,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(values) => !values.is_empty(),
        Value::Object(values) => !values.is_empty(),
    }
}

pub fn merge(
    existing: Option<&Value>,
    incoming: &Value,
    kind: ChangeKind,
    use_incoming: bool,
    updated_at: &str,
) -> Result<Value, CoreError> {
    if classify(existing, incoming)? != kind {
        return Err(invalid("题目变化分类已失效"));
    }
    if use_incoming && kind != ChangeKind::Conflict {
        return Err(invalid("新版选择包含非冲突题目"));
    }
    let Some(existing) = existing else {
        let mut question = incoming.clone();
        crate::question_record::strip_title(&mut question);
        return Ok(question);
    };
    let mut question = existing.clone();
    crate::question_record::strip_title(&mut question);
    for field in CATALOG_FIELDS {
        if field=="content_version"&&incoming.get(field).is_none(){continue;}
        question[field] = if field == "package_source_key" {
            incoming.get("package_source_key").unwrap_or(&incoming["source_key"]).clone()
        } else {
            incoming[field].clone()
        };
    }
    if kind == ChangeKind::Unchanged {
        return Ok(question);
    }
    let keep = kind == ChangeKind::Conflict && !use_incoming;
    let prior = previous_baseline(existing)?;
    let no_prior = prior.as_object().unwrap().is_empty();
    let current = field_hashes(existing)?;
    let fresh = field_hashes(incoming)?;
    let pending = pending_fields(existing)?;
    let upstream_body = group_changed(&BODY, &fresh, &prior, &current);
    let local_body = group_changed(&BODY, &current, &prior, &current);
    let pending_body = pending.iter().any(|field| BODY.contains(&field.as_str()));
    let replace_body =
        (upstream_body || use_incoming && pending_body) && !keep && (!local_body || use_incoming);
    if replace_body {
        for field in BODY.into_iter().chain(["plain_text"]) {
            question[field] = incoming[field].clone();
        }
        question["reviewed"] = json!(false);
        question["answer_reviewed"] = json!(false);
        question["body_edited"] = incoming.get("body_edited").cloned().unwrap_or(json!(false));
    }
    for field in supplied_fields(incoming) {
        if field == "score" && keep && prior.get(field).is_none() && existing[field].is_number() {
            continue;
        }
        if BODY.contains(&field) || ANSWER.contains(&field) {
            continue;
        }
        if field == "question_type"
            && prior.get(field).is_none()
            && existing[field]
                .as_str()
                .is_some_and(|value| QUESTION_TYPES.contains(&value))
            && !use_incoming
        {
            continue;
        }
        let upstream_changed = fresh[field] != *prior.get(field).unwrap_or(&current[field]);
        let local_changed = current[field] != *prior.get(field).unwrap_or(&current[field]);
        if (upstream_changed && !local_changed && !(keep && no_prior))
            || (use_incoming && (upstream_changed || pending.iter().any(|name| name == field)))
        {
            question[field] = incoming[field].clone();
        }
    }
    let upstream_answer = group_changed(&ANSWER, &fresh, &prior, &current);
    let local_answer = group_changed(&ANSWER, &current, &prior, &current);
    let pending_answer = pending.iter().any(|field| ANSWER.contains(&field.as_str()));
    if (upstream_answer && !local_answer && !(keep && no_prior))
        || (use_incoming && (upstream_answer || pending_answer))
    {
        for field in ANSWER {
            question[field] = incoming[field].clone();
        }
    }
    if replace_body {
        question["answer_reviewed"] = json!(false);
    }
    for field in ["source_pages", "source_sha256", "source_file"] {
        question[field] = incoming[field].clone();
    }
    if keep {
        let incoming_fields: Map<_, _> = supplied_fields(incoming)
            .map(|field| (field.to_owned(), incoming[field].clone()))
            .collect();
        question["package_pending"] = json!({
            "incoming_hash":incoming["package_incoming_hash"],
            "fields":different_fields(&question, incoming),
            "incoming":incoming_fields,
        });
    } else {
        question.as_object_mut().unwrap().remove("package_pending");
    }
    question["package_baseline"] = incoming["package_baseline"].clone();
    if incoming.get("score").is_none() {
        if let Some(old_hash) = prior.get("score") {
            question["package_baseline"]["score"] = old_hash.clone();
        }
    }
    question["package_incoming_hash"] = incoming["package_incoming_hash"].clone();
    question["revision"] = increment_revision(existing.get("revision"))?;
    question["updated_at"] = json!(updated_at);
    crate::question_record::strip_title(&mut question);
    Ok(question)
}

pub fn merge_catalog(new: &Value, old: &Value) -> Result<Value, CoreError> {
    let new = new
        .as_array()
        .ok_or_else(|| invalid("新版目录必须为数组"))?;
    let old = old
        .as_array()
        .ok_or_else(|| invalid("已有目录必须为数组"))?;
    let mut present = HashSet::new();
    for chapter in new {
        for lesson in list(chapter, "lessons")? {
            for section in list(lesson, "sections")? {
                for question in list(section, "question_ids")? {
                    present.insert(question.as_str().ok_or_else(|| invalid("目录题目ID无效"))?);
                }
            }
        }
    }
    let mut result = new.clone();
    for chapter in old {
        for lesson in list(chapter, "lessons")? {
            for section in list(lesson, "sections")? {
                let missing: Vec<_> = list(section, "question_ids")?
                    .iter()
                    .filter(|question| !present.contains(question.as_str().unwrap_or("")))
                    .cloned()
                    .collect();
                if missing.is_empty() {
                    continue;
                }
                let chapter_index = find_or_append(&mut result, chapter, "lessons")?;
                let lessons = result[chapter_index]["lessons"].as_array_mut().unwrap();
                let lesson_index = find_or_append(lessons, lesson, "sections")?;
                let sections = lessons[lesson_index]["sections"].as_array_mut().unwrap();
                let section_index = find_or_append(sections, section, "question_ids")?;
                sections[section_index]["question_ids"]
                    .as_array_mut()
                    .unwrap()
                    .extend(missing);
            }
        }
    }
    Ok(Value::Array(result))
}

fn list<'value>(parent: &'value Value, field: &str) -> Result<&'value Vec<Value>, CoreError> {
    parent[field]
        .as_array()
        .ok_or_else(|| invalid(format!("目录{field}必须为数组")))
}

fn find_or_append(
    nodes: &mut Vec<Value>,
    original: &Value,
    children: &str,
) -> Result<usize, CoreError> {
    if original["id"].as_str().is_none() || original["title"].as_str().is_none() {
        return Err(invalid("已有目录身份或标题无效"));
    }
    if let Some(index) = nodes.iter().position(|node| node["id"] == original["id"]) {
        list(&nodes[index], children)?;
        return Ok(index);
    }
    let mut appended = Map::new();
    appended.insert("id".to_owned(), original["id"].clone());
    appended.insert("title".to_owned(), original["title"].clone());
    appended.insert(children.to_owned(), json!([]));
    nodes.push(Value::Object(appended));
    Ok(nodes.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/python-course-records.json")).unwrap()
    }

    fn initial() -> Value {
        records(&fixture()["document"], "2026-01-01T00:00:00+00:00")
            .unwrap()
            .remove(0)
    }

    fn with_identity(mut question: Value) -> Value {
        question["id"] = json!(73);
        question["notes"] = json!("个人笔记【题型：填空题】");
        question["unknown_personal"] = json!({"nested":["保留", -0.0, null]});
        question
    }

    fn changed_source(mut manifest: Value, title: &str, html: &str) -> Value {
        manifest["course"]["revision"] = json!(2);
        manifest["questions"][0]["title"] = json!(title);
        manifest["questions"][0]["pages"][0]["html"] = json!(html);
        records(&manifest, "new-created-at").unwrap().remove(0)
    }

    #[test]
    fn python_baseline_records_are_byte_and_hash_compatible() {
        let vectors = fixture();
        let original = vectors["document"].clone();
        let question = records(&original, "2026-01-01T00:00:00+00:00")
            .unwrap()
            .remove(0);
        let mut expected = vectors["existing_question"].clone();
        expected.as_object_mut().unwrap().remove("id");
        crate::question_record::strip_title(&mut expected);
        assert_eq!(question, expected);
        assert_eq!(
            field_hashes(&question).unwrap(),
            expected["package_baseline"]
        );
        assert_eq!(baseline(&original).unwrap(), vectors["document_sha256"]);
        assert_eq!(
            baseline(&vectors["existing_question"]).unwrap(),
            vectors["existing_question_sha256"]
        );
        let mut dataset_payload = vectors["existing_dataset"].clone();
        dataset_payload["id"] = vectors["document"]["course"]["id"].clone();
        assert_eq!(
            baseline(&dataset_payload).unwrap(),
            vectors["existing_dataset_sha256"]
        );
        assert_eq!(original, vectors["document"]);
    }

    #[test]
    fn legacy_python_apply_vectors_match_full_payloads() {
        let vectors: Value =
            serde_json::from_str(include_str!("../tests/fixtures/python-course-merge.json"))
                .unwrap();
        for case in vectors["cases"].as_array().unwrap() {
            let existing = (!case["existing"].is_null()).then_some(&case["existing"]);
            let title_only = case["name"] == "local-body-title-update";
            let kind = classify(existing, &case["incoming"]).unwrap();
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                if title_only { json!("unchanged") } else { case["kind"].clone() },
                "{}",
                case["name"]
            );
            let mut actual = merge(
                existing,
                &case["incoming"],
                kind,
                case["use_incoming"].as_bool().unwrap(),
                case["updated_at"].as_str().unwrap(),
            )
            .unwrap();
            let mut expected = if title_only {
                let mut question=case["existing"].clone();
                for field in CATALOG_FIELDS {if field!="content_version"||case["incoming"].get(field).is_some(){question[field]=case["expected"][field].clone();}}
                question
            } else {case["expected"].clone()};
            crate::question_record::strip_title(&mut expected);
            if existing.is_none() {
                expected.as_object_mut().unwrap().remove("id");
            }
            assert_eq!(actual, expected, "{}", case["name"]);
            if let Some(existing) = existing {
                assert_eq!(actual["id"], existing["id"], "{}", case["name"]);
            }
            actual.as_object_mut().unwrap().remove("id");
            expected.as_object_mut().unwrap().remove("id");
            assert_eq!(
                baseline(&actual).unwrap(),
                baseline(&expected).unwrap(),
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn versions_reject_older_and_same_revision_different_manifest() {
        let vectors = fixture();
        let manifest = &vectors["document"];
        assert!(validate_version(None, manifest).is_ok());
        assert!(validate_version(Some(&vectors["existing_dataset"]), manifest).is_ok());
        let mut old = vectors["existing_dataset"].clone();
        old["revision"] = json!(2);
        let error = validate_version(Some(&old), manifest).unwrap_err();
        assert_eq!(error.code(), "version_conflict");
        let mut changed = manifest.clone();
        changed["questions"][0]["title"] = json!("same version changed");
        assert_eq!(
            validate_version(Some(&vectors["existing_dataset"]), &changed)
                .unwrap_err()
                .code(),
            "version_conflict"
        );
        changed["course"]["revision"] = json!(2);
        assert!(validate_version(Some(&vectors["existing_dataset"]), &changed).is_ok());
    }

    #[test]
    fn arbitrary_precision_versions_do_not_gain_new_machine_integer_limits() {
        let mut manifest = fixture()["document"].clone();
        manifest["course"]["revision"] = serde_json::from_str("184467440737095516160001").unwrap();
        manifest["assets"][0]["approved_revision"] = manifest["course"]["revision"].clone();
        let mut dataset = json!({
            "revision":serde_json::from_str::<Value>("184467440737095516160000").unwrap(),
            "digest":"old"
        });
        assert!(validate_version(Some(&dataset), &manifest).is_ok());
        assert!(records(&manifest, "now").is_ok());
        dataset["revision"] = serde_json::from_str("184467440737095516160002").unwrap();
        assert_eq!(
            validate_version(Some(&dataset), &manifest)
                .unwrap_err()
                .code(),
            "version_conflict"
        );
        for invalid_revision in [json!(true), json!(1.0), json!(-1), json!(0)] {
            manifest["course"]["revision"] = invalid_revision;
            assert!(validate_version(None, &manifest).is_err());
        }
        let mut local = with_identity(initial());
        local["revision"] = serde_json::from_str("999999999999999999999999").unwrap();
        let incoming = changed_source(fixture()["document"].clone(), "新标题", "<p>新正文</p>");
        let merged = merge(Some(&local), &incoming, ChangeKind::Updated, false, "now").unwrap();
        assert_eq!(merged["revision"].to_string(), "1000000000000000000000000");
    }

    #[test]
    fn repeat_and_title_only_changes_preserve_local_body_and_personal_payload() {
        let incoming = initial();
        let mut local = with_identity(incoming.clone());
        local["stem_html"] = json!("<p>本地正文</p>");
        local["plain_text"] = json!("本地正文");
        local["body_edited"] = json!(true);
        assert_eq!(classify(None, &incoming).unwrap(), ChangeKind::New);
        assert_eq!(
            classify(Some(&local), &incoming).unwrap(),
            ChangeKind::Unchanged
        );
        let mut manifest = fixture()["document"].clone();
        manifest["questions"][0]["title"] = json!("仅改标题");
        let changed = records(&manifest, "later").unwrap().remove(0);
        assert_eq!(
            classify(Some(&local), &changed).unwrap(),
            ChangeKind::Unchanged
        );
        let merged = merge(Some(&local), &changed, ChangeKind::Unchanged, false, "now").unwrap();
        assert!(merged.get("title").is_none());
        assert_eq!(merged["stem_html"], local["stem_html"]);
        assert_eq!(merged["plain_text"], local["plain_text"]);
        assert_eq!(merged["body_edited"], true);
        assert_eq!(merged["id"], 73);
        assert_eq!(merged["source_key"], local["source_key"]);
        assert_eq!(merged["notes"], local["notes"]);
        assert_eq!(merged["unknown_personal"], local["unknown_personal"]);
        assert_eq!(merged["created_at"], local["created_at"]);
        assert_eq!(merged["revision"], local["revision"]);
        assert_eq!(merged.get("updated_at"), local.get("updated_at"));
        assert_eq!(crate::projection::derived_question_type(&merged), "填空题");
    }

    #[test]
    fn body_conflict_keep_pending_then_same_release_can_be_adopted() {
        let mut local = with_identity(initial());
        local["source_key"] = json!("legacy:explicit-alias");
        local["stem_html"] = json!("<p>本地纠正</p>");
        local["plain_text"] = json!("本地纠正");
        local["body_edited"] = json!(true);
        local["reviewed"] = json!(true);
        local["answer_reviewed"] = json!(true);
        let mut manifest = fixture()["document"].clone();
        manifest["course"]["catalog"] = json!({
            "source":{"id":"source:two", "title":"补充练习"},
            "paths":{"section":[
                {"kind":"course","id":"logical-course","title":"新版类别"},
                {"kind":"chapter","id":"logical-chapter","title":"新版章"},
                {"kind":"lesson","id":"logical-lesson","title":"新版课时"},
                {"kind":"section","id":"logical-section","title":"同名栏目"}
            ]}
        });
        let incoming = changed_source(manifest, "标题可独立更新", "<p>上游新正文</p>");
        assert_eq!(
            classify(Some(&local), &incoming).unwrap(),
            ChangeKind::Conflict
        );
        let kept = merge(Some(&local), &incoming, ChangeKind::Conflict, false, "keep").unwrap();
        for field in BODY {
            assert_eq!(kept[field], local[field]);
        }
        assert!(kept.get("title").is_none());
        assert_eq!(kept["catalog_path"], incoming["catalog_path"]);
        assert_eq!(kept["catalog_source"], incoming["catalog_source"]);
        assert_eq!(kept["group"], "新版类别");
        assert_eq!(kept["source_lesson"], "lesson");
        assert_eq!(kept["source_key"], "legacy:explicit-alias");
        assert_eq!(kept["package_source_key"], incoming["source_key"]);
        assert_eq!(kept["package_baseline"], incoming["package_baseline"]);
        assert_eq!(
            kept["package_incoming_hash"],
            incoming["package_incoming_hash"]
        );
        assert_eq!(kept["source_pages"], incoming["source_pages"]);
        assert_eq!(kept["source_sha256"], incoming["source_sha256"]);
        assert!(
            kept["package_pending"]["fields"]
                .as_array()
                .unwrap()
                .contains(&json!("stem_html"))
        );
        assert_eq!(
            classify(Some(&kept), &incoming).unwrap(),
            ChangeKind::Conflict
        );
        let adopted = merge(Some(&kept), &incoming, ChangeKind::Conflict, true, "adopt").unwrap();
        for field in BODY.into_iter().chain(["plain_text"]) {
            assert_eq!(adopted[field], incoming[field]);
        }
        assert_eq!(adopted["reviewed"], false);
        assert_eq!(adopted["body_edited"], false);
        assert_eq!(adopted["answer_reviewed"], false);
        assert_eq!(adopted["revision"], 3);
        assert_eq!(adopted["id"], 73);
        assert_eq!(adopted["notes"], local["notes"]);
        assert_eq!(adopted["unknown_personal"], local["unknown_personal"]);
        assert!(adopted.get("package_pending").is_none());
        assert_eq!(
            classify(Some(&adopted), &incoming).unwrap(),
            ChangeKind::Unchanged
        );
    }

    #[test]
    fn answer_and_review_are_atomic_and_body_change_revokes_review() {
        let mut local = with_identity(initial());
        local["answer_reviewed"] = json!(true);
        let mut manifest = fixture()["document"].clone();
        manifest["questions"][0]["answer_html"] = json!("<p>新答案</p>");
        manifest["questions"][0]["answer_reviewed"] = json!(true);
        let incoming = records(&manifest, "later").unwrap().remove(0);
        assert_eq!(
            classify(Some(&local), &incoming).unwrap(),
            ChangeKind::Conflict
        );
        let kept = merge(Some(&local), &incoming, ChangeKind::Conflict, false, "keep").unwrap();
        assert_eq!(kept["answer_html"], local["answer_html"]);
        assert_eq!(kept["answer_reviewed"], true);
        let adopted = merge(Some(&kept), &incoming, ChangeKind::Conflict, true, "adopt").unwrap();
        assert_eq!(adopted["answer_html"], incoming["answer_html"]);
        assert_eq!(adopted["answer_reviewed"], true);
        manifest["questions"][0]["pages"][0]["html"] = json!("<p>新正文</p>");
        let body = records(&manifest, "later").unwrap().remove(0);
        let merged = merge(Some(&adopted), &body, ChangeKind::Updated, false, "body").unwrap();
        assert_eq!(merged["answer_html"], incoming["answer_html"]);
        assert_eq!(merged["answer_reviewed"], false);
    }

    #[test]
    fn optional_score_preserves_local_backfill_and_omitted_revisions() {
        let mut doc = fixture()["document"].clone();
        let mut local = with_identity(initial());
        local["score"] = json!(8.5);
        doc["questions"][0]["score"] = json!(7);
        let upstream = records(&doc, "later").unwrap().remove(0);
        assert_eq!(classify(Some(&local), &upstream).unwrap(), ChangeKind::Conflict);
        let kept = merge(Some(&local), &upstream, ChangeKind::Conflict, false, "keep").unwrap();
        assert_eq!(kept["score"], 8.5);
        let adopted = merge(Some(&kept), &upstream, ChangeKind::Conflict, true, "adopt").unwrap();
        assert_eq!(adopted["score"], 7);
        doc["questions"][0].as_object_mut().unwrap().remove("score");
        doc["questions"][0]["difficulty"] = json!(1);
        let omitted = records(&doc, "later").unwrap().remove(0);
        let kind = classify(Some(&adopted), &omitted).unwrap();
        let carried = merge(Some(&adopted), &omitted, kind, false, "update").unwrap();
        assert_eq!(carried["score"], 7);
        assert_eq!(carried["package_baseline"]["score"], adopted["package_baseline"]["score"]);
    }

    #[test]
    fn legacy_missing_type_baseline_preserves_explicit_type_and_fills_absent_type() {
        let incoming = initial();
        let mut legacy = with_identity(incoming.clone());
        legacy["package_baseline"]
            .as_object_mut()
            .unwrap()
            .remove("question_type");
        legacy["question_type"] = json!("选择题");
        let mut changed = fixture()["document"].clone();
        changed["questions"][0]["title"] = json!("上游新标题");
        let revised = records(&changed, "later").unwrap().remove(0);
        let merged = merge(
            Some(&legacy),
            &revised,
            ChangeKind::Updated,
            false,
            "update",
        )
        .unwrap();
        assert_eq!(merged["question_type"], "选择题");
        legacy.as_object_mut().unwrap().remove("question_type");
        assert_eq!(
            classify(Some(&legacy), &incoming).unwrap(),
            ChangeKind::Updated
        );
        let filled = merge(Some(&legacy), &incoming, ChangeKind::Updated, false, "fill").unwrap();
        assert_eq!(filled["question_type"], "解答题");
        legacy.as_object_mut().unwrap().remove("package_baseline");
        assert_eq!(
            classify(Some(&legacy), &incoming).unwrap(),
            ChangeKind::Conflict
        );
        let kept = merge(
            Some(&legacy),
            &incoming,
            ChangeKind::Conflict,
            false,
            "keep",
        )
        .unwrap();
        assert!(kept.get("question_type").is_none());
        assert!(kept.get("package_pending").is_some());
    }

    #[test]
    fn unchanged_catalog_metadata_refresh_does_not_increment_revision_or_mutate_input() {
        let incoming = initial();
        let mut local = with_identity(incoming.clone());
        local["source_chapter"] = json!("old-directory-id");
        let frozen = local.clone();
        let result = merge(
            Some(&local),
            &incoming,
            ChangeKind::Unchanged,
            false,
            "unused",
        )
        .unwrap();
        assert_eq!(result["source_chapter"], incoming["source_chapter"]);
        assert_eq!(result["revision"], 1);
        assert!(result.get("updated_at").is_none());
        assert_eq!(local, frozen);
        assert!(merge(Some(&local), &incoming, ChangeKind::Updated, false, "bad").is_err());
        assert!(merge(Some(&local), &incoming, ChangeKind::Unchanged, true, "bad").is_err());
    }

    #[test]
    fn missing_questions_stay_in_old_catalog_without_duplicating_moved_ids() {
        let old = json!([
            {"id":"chapter-a", "title":"旧章", "lessons":[
                {"id":"lesson-a", "title":"旧课时", "sections":[
                    {"id":"section-a", "title":"旧栏目", "question_ids":["moved", "missing-a"]}
                ]}
            ]},
            {"id":"chapter-b", "title":"保留章", "lessons":[
                {"id":"lesson-b", "title":"保留课时", "sections":[
                    {"id":"section-b", "title":"保留栏目", "question_ids":["missing-b"]}
                ]}
            ]}
        ]);
        let new = json!([
            {"id":"chapter-a", "title":"新版章", "lessons":[
                {"id":"lesson-new", "title":"新课时", "sections":[
                    {"id":"section-new", "title":"新栏目", "question_ids":["moved", "new"]}
                ]}
            ]}
        ]);
        let merged = merge_catalog(&new, &old).unwrap();
        assert_eq!(merged[0]["title"], "新版章");
        assert_eq!(
            merged[0]["lessons"][0]["sections"][0]["question_ids"],
            json!(["moved", "new"])
        );
        assert_eq!(
            merged[0]["lessons"][1]["sections"][0]["question_ids"],
            json!(["missing-a"])
        );
        assert_eq!(merged[1], old[1]);
        assert_eq!(new.as_array().unwrap().len(), 1);
    }

    #[test]
    fn compatibility_html_and_python_numeric_equality_keep_legacy_bytes() {
        let pages = compatibility_pages(&[
            json!({"id":"page", "layout":"options", "html":"<p>正文</p>",
                "figures":[{"src":"/assets/a&b.png", "alt":"甲\"乙'丙<", "label":"图&<>'\""}]
            }),
        ])
        .unwrap();
        assert_eq!(
            pages[0]["html"],
            "<div class=\"qtext\"><p>正文</p></div><div class=\"figure-group option-figure\"><img src=\"/assets/a&amp;b.png\" alt=\"甲&quot;乙&#x27;丙&lt;\"><div class=\"figure-caption\">图&amp;&lt;&gt;&#x27;&quot;</div></div>"
        );
        for (left, right, expected) in [
            (json!(1), json!(1.0), true),
            (json!(true), json!(1), true),
            (json!(-0.0), json!(0), true),
            (
                json!(9007199254740993_u64),
                json!(9007199254740992.0),
                false,
            ),
            (json!(100000000000000000000000_u128), json!(1e23), false),
            (json!(99999999999999991611392_u128), json!(1e23), true),
        ] {
            assert_eq!(python_equal(&left, &right), expected);
            assert_eq!(python_equal(&right, &left), expected);
        }
        assert!(python_equal(&json!({"width":1}), &json!({"width":1.0})));
        assert_ne!(baseline(&json!(1)).unwrap(), baseline(&json!(1.0)).unwrap());
    }
}
