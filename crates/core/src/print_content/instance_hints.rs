//! Retain print geometry after editing, including legacy pages without IDs.
use crate::{
    CoreError,
    export_tree::{Node, Tree},
};
use serde_json::{Value, json};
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
fn geometry(question: &Value, id: &str) -> Value {
    let mut hints = json!({});
    if let Some(spec) = question["print_layout"]["figures"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["id"] == id)
    {
        let spec = super::figure_reuse::effective_spec(question, spec);
        for key in ["role", "complexity", "width_mm", "panel_grid", "usage", "answer_mode", "density"] {
            if let Some(v) = spec.get(key) {
                hints[key] = v.clone();
            }
        }
    }
    hints
}
fn visit(
    node: &mut Node,
    question: &Value,
    all: &[&Value],
    local: &[&Value],
    inherited: Option<&str>,
) -> Result<(), CoreError> {
    let mut identity = inherited.map(str::to_owned);
    if node.tag == "img" || node.has_class("figure-group") {
        let explicit = node.attr("data-figure-id").or(inherited);
        let mut hints = None;
        if let Some(id) = explicit {
            if all.iter().any(|f| f["id"] == id) {
                identity = Some(id.into());
                hints = Some(geometry(question, id));
            }
        } else {
            let source = image(node).and_then(|n| n.attr("src"));
            let own = local
                .iter()
                .copied()
                .filter(|f| f["src"].as_str() == source)
                .collect::<Vec<_>>();
            let candidates = if own.is_empty() {
                all.iter()
                    .copied()
                    .filter(|f| f["src"].as_str() == source)
                    .collect::<Vec<_>>()
            } else {
                own
            };
            if let Some(first) = candidates.first() {
                let id = first["id"].as_str().unwrap_or("");
                let first = geometry(question, id);
                if candidates
                    .iter()
                    .skip(1)
                    .any(|f| geometry(question, f["id"].as_str().unwrap_or("")) != first)
                {
                    return Err(CoreError::InvalidInput(
                        "重复素材缺少图形实例ID且打印属性冲突，请在正文保留data-figure-id".into(),
                    ));
                }
                if candidates.len() == 1 {
                    identity = Some(id.into());
                }
                hints = Some(first);
            }
        }
        if let Some(hints) = hints {
            if let Some(id) = &identity {
                node.set_attr("data-figure-id", id);
            }
            if let Some(role) = hints["role"].as_str() {
                node.set_attr("data-print-role", role);
            } else if !node.has_attr("data-print-role") {
                node.set_attr(
                    "data-print-role",
                    if node.has_class("option-figure") {
                        "option"
                    } else {
                        "diagram"
                    },
                );
            }
            if !node.has_attr("data-print-width-mm") {
                if let Some(width) = hints["width_mm"].as_f64() {
                    node.set_attr(
                        "data-print-width-mm",
                        crate::print_rules::figure_size::general_six(width),
                    );
                }
            }
            if let Some(level) = hints["complexity"].as_str() {
                node.set_attr("data-print-complexity", level);
            }
            if let Some(usage) = hints["usage"].as_str() {
                node.set_attr("data-print-usage", usage);
            }
            if let Some(mode) = hints["answer_mode"].as_str() {
                node.set_attr("data-print-answer-mode", mode);
            }
            if let Some(density) = hints["density"].as_str() {
                node.set_attr("data-print-density", density);
            }
            for (key, attr) in [
                ("rows", "data-print-panel-rows"),
                ("columns", "data-print-panel-columns"),
            ] {
                if let Some(v) = hints["panel_grid"][key].as_u64() {
                    node.set_attr(attr, v.to_string());
                }
            }
        }
    }
    for child in node.children.iter_mut().filter_map(Tree::element_mut) {
        visit(child, question, all, local, identity.as_deref())?;
    }
    Ok(())
}
pub(super) fn apply(
    trees: &mut [Node],
    pages: &[Value],
    question: &Value,
) -> Result<(), CoreError> {
    let layouts = question["course_layout"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let all = layouts
        .iter()
        .flat_map(|p| p["figures"].as_array().into_iter().flatten())
        .collect::<Vec<_>>();
    for (tree, page) in trees.iter_mut().zip(pages) {
        let local = layouts
            .iter()
            .filter(|p| p["id"] == page["id"])
            .flat_map(|p| p["figures"].as_array().into_iter().flatten())
            .collect::<Vec<_>>();
        visit(tree, question, &all, &local, None)?;
    }
    Ok(())
}
