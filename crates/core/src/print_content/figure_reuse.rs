//! Per-instance printing overrides; classroom records and asset bytes stay intact.
use crate::{
    CoreError,
    export_tree::{Node, Tree},
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

const GEOMETRY: &[&str] = &[
    "data-print-width-mm",
    "data-print-role",
    "data-print-complexity",
    "data-print-panel-rows",
    "data-print-panel-columns",
    "data-print-usage",
    "data-print-answer-mode",
    "data-print-density",
];
fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}
fn specs(question: &Value) -> &[Value] {
    question["print_layout"]["figures"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
pub(super) fn validate(question: &Value) -> Result<(), CoreError> {
    if specs(question)
        .iter()
        .any(|s| s.get("reuse_of").is_some() || s.get("label").is_some())
    {
        crate::course_validation::validate_print_layout(
            &question["print_layout"],
            question["course_layout"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        )?;
    }
    Ok(())
}
/// The recipient identity, caption and stage are its own; only geometry hints
/// are inherited. The caller has already rejected chained/ambiguous sources.
pub(crate) fn effective_spec(question: &Value, spec: &Value) -> Value {
    let mut output = spec.clone();
    if let Some(source) = spec["reuse_of"].as_str() {
        if let Some(base) = specs(question).iter().find(|s| s["id"] == source) {
            for key in ["width_mm", "role", "complexity", "panel_grid", "usage", "answer_mode", "density"] {
                if let Some(value) = base.get(key) {
                    output[key] = value.clone();
                }
            }
        }
    }
    output
}
fn image(node: &Node) -> Option<&Node> {
    if node.tag == "img" {
        Some(node)
    } else {
        node.children
            .iter()
            .filter_map(Tree::element)
            .find_map(image)
    }
}
fn image_mut(node: &mut Node) -> Option<&mut Node> {
    if node.tag == "img" {
        Some(node)
    } else {
        node.children
            .iter_mut()
            .filter_map(Tree::element_mut)
            .find_map(image_mut)
    }
}
#[derive(Clone, PartialEq)]
struct PrintedSource {
    src: String,
    geometry: Vec<(String, Option<String>)>,
}

pub(super) fn apply(pages: &mut [Node], question: &Value) -> Result<(), CoreError> {
    let overrides = specs(question)
        .iter()
        .filter(|s| s.get("reuse_of").is_some() || s.get("label").is_some())
        .collect::<Vec<_>>();
    if overrides.is_empty() {
        return Ok(());
    }
    let figures = question["course_layout"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|p| p["figures"].as_array().into_iter().flatten())
        .collect::<Vec<_>>();
    // Old editable HTML may omit an instance ID. Resolve only unique sources;
    // repeated assets without explicit IDs remain ambiguous and are rejected.
    fn identify(node: &mut Node, figures: &[&Value]) {
        if node.has_class("figure-group") && !node.has_attr("data-figure-id") {
            let src = image(node).and_then(|n| n.attr("src"));
            let matches = figures
                .iter()
                .filter(|f| f["src"].as_str() == src)
                .collect::<Vec<_>>();
            if matches.len() == 1 {
                if let Some(id) = matches[0]["id"].as_str() {
                    node.set_attr("data-figure-id", id);
                }
            }
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            identify(child, figures);
        }
    }
    for page in pages.iter_mut() {
        identify(page, &figures);
    }
    let mut sources = HashMap::<String, PrintedSource>::new();
    fn collect(node: &Node, sources: &mut HashMap<String, PrintedSource>) -> Result<(), CoreError> {
        if node.has_class("figure-group") {
            if let (Some(id), Some(image)) = (node.attr("data-figure-id"), image(node)) {
                let current = PrintedSource {
                    src: image.attr("src").unwrap_or("").into(),
                    geometry: GEOMETRY
                        .iter()
                        .filter_map(|key| {
                            node.attr(key)
                                .or_else(|| image.attr(key))
                                .map(|v| (key.to_string(), Some(v.into())))
                        })
                        .collect(),
                };
                if sources.get(id).is_some_and(|old| old != &current) {
                    return Err(invalid(
                        "同一打印实例存在冲突的素材或尺寸，无法确定复用来源",
                    ));
                }
                sources.insert(id.into(), current);
            }
        }
        for child in node.children.iter().filter_map(Tree::element) {
            collect(child, sources)?;
        }
        Ok(())
    }
    for page in pages.iter() {
        collect(page, &mut sources)?;
    }
    // A source does not have to be selected for printing. Its retained instance
    // still supplies the approved asset and the normal geometry hints.
    for spec in &overrides {
        if let Some(base) = spec["reuse_of"].as_str() {
            if !sources.contains_key(base) {
                let figure = figures
                    .iter()
                    .find(|f| f["id"] == base)
                    .ok_or_else(|| invalid("打印复用来源不存在"))?;
                let hint = specs(question).iter().find(|s| s["id"] == base);
                let mut geometry = vec![];
                if let Some(hint) = hint {
                    for (key, attr) in [
                        ("width_mm", "data-print-width-mm"),
                        ("role", "data-print-role"),
                        ("complexity", "data-print-complexity"),
                    ] {
                        if let Some(v) = hint.get(key) {
                            let text = v
                                .as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| v.to_string());
                            geometry.push((attr.into(), Some(text)));
                        }
                    }
                    for (key, attr) in [
                        ("rows", "data-print-panel-rows"),
                        ("columns", "data-print-panel-columns"),
                    ] {
                        if let Some(v) = hint["panel_grid"].get(key) {
                            geometry.push((attr.into(), Some(v.to_string())));
                        }
                    }
                }
                sources.insert(
                    base.into(),
                    PrintedSource {
                        src: figure["src"]
                            .as_str()
                            .ok_or_else(|| invalid("复用来源缺少素材"))?
                            .into(),
                        geometry,
                    },
                );
            }
        }
    }
    let mut found = HashSet::new();
    fn visit(
        node: &mut Node,
        overrides: &[&Value],
        sources: &HashMap<String, PrintedSource>,
        found: &mut HashSet<String>,
    ) -> Result<(), CoreError> {
        if node.has_class("figure-group") {
            if let Some(spec) = node
                .attr("data-figure-id")
                .and_then(|id| overrides.iter().find(|s| s["id"] == id))
            {
                let id = spec["id"].as_str().unwrap();
                found.insert(id.into());
                if spec["repeat"] == true {
                    node.set_attr("data-print-repeat", "true");
                }
                if let Some(base) = spec["reuse_of"].as_str() {
                    let source = &sources[base];
                    node.attrs
                        .retain(|(key, _)| !GEOMETRY.contains(&key.as_str()));
                    node.attrs.extend(source.geometry.clone());
                    node.set_attr("data-print-repeat", "true");
                    node.set_attr("data-print-reuse-of", base);
                    let target =
                        image_mut(node).ok_or_else(|| invalid("复用实例缺少可替换图片"))?;
                    target.set_attr("src", &source.src);
                    target
                        .attrs
                        .retain(|(key, _)| !GEOMETRY.contains(&key.as_str()));
                }
                if let Some(label) = spec["label"].as_str() {
                    node.children.retain(|c| !c.has_class("figure-caption"));
                    if !label.is_empty() {
                        node.children.push(
                            super::node(
                                "div",
                                &[("class", "figure-caption")],
                                vec![Tree::Text(label.into())],
                            )
                            .into(),
                        );
                    }
                }
            }
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            visit(child, overrides, sources, found)?;
        }
        Ok(())
    }
    for page in pages {
        visit(page, &overrides, &sources, &mut found)?;
    }
    for spec in overrides {
        if !found.contains(spec["id"].as_str().unwrap()) {
            return Err(invalid(format!(
                "正文中无法唯一定位打印实例：{}",
                spec["id"]
            )));
        }
    }
    Ok(())
}
