//! Select source content before classroom serialization; frozen inputs stay frozen.
use super::*;
use math_bank_core::{
    course_catalog::LegacyCatalog,
    export_input::ExportInput,
    export_tree::{Node, Tree},
};
#[cfg(test)]use serde_json::json;
#[cfg(test)]use math_bank_core::course_merge::compatibility_pages;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
fn invalid(message: impl std::fmt::Display) -> RenderError {
    RenderError::Invalid(message.to_string())
}
fn layouts() -> &'static Value {
    static LAYOUTS: OnceLock<Value> = OnceLock::new();
    LAYOUTS.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../resources/classroom/source-layouts.json"
        ))
        .expect("historical classroom geometry resource")
    })
}
fn styles<'node>(node: &'node mut Node, path: &[Value]) -> Option<&'node mut Node> {
    if let Some(index) = path.first() {
        styles(
            node.children
                .iter_mut()
                .filter_map(Tree::element_mut)
                .nth(index.as_u64()? as usize)?,
            &path[1..],
        )
    } else {
        Some(node)
    }
}
fn original_pages(question: &Value) -> Result<Option<Vec<ClassroomPage>>> {
    let Some(source) = question
        .get("source_pages")
        .and_then(Value::as_array)
        .filter(|pages| !pages.is_empty())
    else {
        return Ok(None);
    };
    if question["body_edited"] == true
        || question["reviewed"] == true
        || question["transcription_status"] == "reviewed"
    {
        return Ok(None);
    }
    let current = question
        .get("pages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let candidate = question["transcription_status"] == "structured_candidate"
        && question["transcription"]["method"] == "svg-data-text-coordinate-v4"
        && current
            .iter()
            .map(|page| page.get("id"))
            .eq(source.iter().map(|page| page.get("id")));
    if current != source.as_slice() && !candidate
        || question.get("source_sha256") != layouts().get("source_sha256")
    {
        return Ok(None);
    }
    let mut result = vec![];
    for page in source {
        let id = page["id"]
            .as_str()
            .ok_or_else(|| invalid("历史课堂页身份无效"))?;
        let key = format!("{}::{id}", question["source_key"].as_str().unwrap_or(""));
        let layout = &layouts()["pages"][&key];
        let html = page["html"]
            .as_str()
            .ok_or_else(|| invalid("历史课堂正文无效"))?;
        if layout.is_null() || layout["sha256"] != hex::encode(Sha256::digest(html.as_bytes())) {
            return Ok(None);
        }
        let mut root = math_bank_core::export_tree::parse(html);
        for styled in layout["styles"]
            .as_array()
            .ok_or_else(|| invalid("历史课堂样式记录无效"))?
        {
            let node = styles(
                &mut root,
                styled["path"]
                    .as_array()
                    .ok_or_else(|| invalid("历史课堂样式路径无效"))?,
            )
            .ok_or_else(|| invalid("历史课堂样式与已校验正文不匹配"))?;
            node.set_attr(
                "style",
                styled["style"]
                    .as_str()
                    .ok_or_else(|| invalid("历史课堂样式无效"))?,
            );
        }
        result.push(ClassroomPage {
            mode: PageMode::OriginalHtml,
            id: id.into(),
            html: root.serialize(),
            layout: "text".into(),
            classes: serde_json::from_value(layout["classes"].clone()).map_err(invalid)?,
            compact: false,
            figures: vec![],
        });
    }
    Ok(Some(result))
}
impl ClassroomDocument {
    pub fn from_input(input: &ExportInput, revision: &str, course_id: &str) -> Result<Self> {
        let catalog = LegacyCatalog::bundled().map_err(invalid)?;
        let mut questions = vec![];
        for (index, question) in input.questions.iter().enumerate() {
            let id = question
                .get("id")
                .map(|id| {
                    id.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| id.to_string())
                })
                .unwrap_or_else(|| (index + 1).to_string());
            let path: Vec<NavigationNode> =
                serde_json::from_value(Value::Array(catalog.display_navigation_path(question).map_err(invalid)?))
                    .map_err(invalid)?;
            let source =
                serde_json::from_value(catalog.navigation_source(question).map_err(invalid)?)
                    .map_err(invalid)?;
            let retained = question
                .get("course_layout")
                .and_then(Value::as_array)
                .filter(|pages| !pages.is_empty());
            let semantic = if let Some(layouts) = retained {
                question["body_edited"] != true
                    && (question.get("pages").is_none()
                        || math_bank_core::course_merge::matches_compatibility_pages(&question["pages"],layouts).map_err(invalid)?)
            } else {
                false
            };
            let mut pages = if semantic {
                let mut pages = vec![];
                for (pi, page) in retained.unwrap().iter().enumerate() {
                    let mut figures = vec![];
                    for figure in page
                        .get("figures")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        let mut figure: FigureSpec =
                            serde_json::from_value(figure.clone()).map_err(invalid)?;
                        figure.role = question["print_layout"]
                            .get("figures")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .find(|spec| spec["id"] == figure.id)
                            .and_then(|spec| spec["role"].as_str())
                            .map(str::to_owned).or(figure.role);
                        figures.push(figure);
                    }
                    pages.push(ClassroomPage {
                        mode: if page["layout"]=="authored"{PageMode::Authored}else{PageMode::Semantic},
                        id: page["id"]
                            .as_str()
                            .filter(|id| !id.is_empty())
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("{id}-p{}", pi + 1)),
                        html: page["html"].as_str().unwrap_or("").into(),
                        layout: page["layout"].as_str().unwrap_or("text").into(),
                        classes: page.get("classes").and_then(Value::as_array).map(|v|v.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default(),
                        compact: page["compact"] == true,
                        figures,
                    });
                }
                pages
            } else if let Some(original) = original_pages(question)? {
                original
            } else {
                let mut pages = vec![];
                for (pi, page) in question
                    .get("pages")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let source = page["html"]
                        .as_str()
                        .or_else(|| page.as_str())
                        .unwrap_or("");
                    if !source.trim().is_empty() {
                        pages.push(ClassroomPage {
                            mode: PageMode::EditedLegacy,
                            id: page["id"]
                                .as_str()
                                .filter(|id| !id.is_empty())
                                .map(str::to_owned)
                                .unwrap_or_else(|| format!("{id}-page-{}", pi + 1)),
                            html: source.into(),
                            layout: "text".into(),
                            classes: vec![],
                            compact: false,
                            figures: vec![],
                        });
                    }
                }
                if pages.is_empty() {
                    let html = question["stem_html"]
                        .as_str()
                        .filter(|html| !html.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| {
                            let mut paragraph = Node::new("p");
                            paragraph.children = vec![Tree::Text(
                                question["plain_text"]
                                    .as_str()
                                    .unwrap_or("")
                                    .into(),
                            )];
                            paragraph.serialize()
                        });
                    pages.push(ClassroomPage {
                        mode: PageMode::EditedLegacy,
                        id: format!("{id}-stem"),
                        html,
                        layout: "text".into(),
                        classes: vec![],
                        compact: false,
                        figures: vec![],
                    });
                }
                pages
            };
            questions.push(ClassroomQuestion {
                id,
                label: math_bank_core::classroom_catalog::label(question, ""),
                lesson_title: path
                    .iter()
                    .find(|entry| entry.kind == "lesson")
                    .map(|entry| entry.title.clone())
                    .unwrap_or_default(),
                path,
                source,
                source_group: question["source_group"].as_str().unwrap_or("").into(),
                content_version:question["content_version"].as_u64().unwrap_or(0),
                pages: {for page in &mut pages {page.html=math_bank_core::answer_slots::normalize_html(&page.html).html;}pages},
                answer_html: if input.request.teacher {question["answer_html"].as_str().unwrap_or("").into()}else{String::new()},
                answer_reviewed: question["answer_reviewed"] == true,
                classroom_layout: question
                    .get("classroom_layout")
                    .filter(|value| !value.is_null())
                    .cloned(),
            });
        }
        Ok(Self {
            title: input.title.clone(),
            filename: input.filename.clone(),
            generator_revision: revision.into(),
            course_id: course_id.into(),
            teacher: input.request.teacher,
            questions,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use math_bank_core::export_input::*;
    #[test]
    fn source_adapter_chooses_current_body_and_keeps_semantic_and_classroom_dimensions_separate() {
        let layout = json!([{"id":"page","html":"<p>课堂原正文</p>","figures":[]}]);
        let pages = compatibility_pages(layout.as_array().unwrap()).unwrap();
        let original = json!({"id":1,"number":"11","course_layout":layout,"pages":pages,"print_layout":{"html":"<p>打印正文</p>"},"catalog_path":[{"id":"course","title":"课程","kind":"course"}],"catalog_source":{"id":"source","title":"来源"}});
        let input = ExportInput {
            request: ExportRequest {
                source: ExportSource::Catalog {
                    question_ids: vec![1],
                },
                format: ExportFormat::Html,
                teacher: false,
                title: None,
                settings: None,
            },
            title: "合成课".into(),
            filename: "合成课.html".into(),
            settings: json!({}),
            questions: vec![original.clone()],
        };
        let before = input.questions.clone();
        let document =
            ClassroomDocument::from_input(&input, "fingerprint", "fixed-course").unwrap();
        assert_eq!(document.questions[0].pages[0].mode, PageMode::Semantic);
        assert!(document.questions[0].pages[0].html.contains("课堂原正文"));
        assert_eq!(document.questions[0].label, "11");
        assert_eq!(input.questions, before);
        let mut input = input;
        input.questions[0]["pages"] = json!([{"id":"local","html":"<p>本地正文优先</p>"}]);
        let edited = ClassroomDocument::from_input(&input, "fingerprint", "fixed-course").unwrap();
        assert_eq!(edited.questions[0].pages[0].mode, PageMode::EditedLegacy);
        assert!(edited.questions[0].pages[0].html.contains("本地正文优先"));
    }
}
