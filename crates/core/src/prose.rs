//! Recover semantic prose only from explicitly marked PDF transcription lines.
use crate::export_tree::{Node, Tree};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NormalizedProse {
    pub html: String,
    pub joined_boundaries: usize,
}
fn plain(node: &Node) -> String {
    if node.tag == "math" || node.has_class("blank") {
        return String::new();
    }
    node.children
        .iter()
        .map(|child| match child {
            Tree::Text(text) => text.clone(),
            Tree::Element(node) => plain(node),
        })
        .collect()
}
fn contains(node: &Node, classes: &[&str]) -> bool {
    classes.iter().any(|class| node.has_class(class))
        || node
            .children
            .iter()
            .filter_map(Tree::element)
            .any(|n| contains(n, classes))
}
fn heading(node: &Node) -> bool {
    if contains(
        node,
        &[
            "semantic-paragraph",
            "material-title",
            "section-heading",
            "paragraph-boundary",
        ],
    ) {
        return true;
    }
    static HEADING: OnceLock<Regex> = OnceLock::new();
    HEADING
        .get_or_init(|| {
            Regex::new(
                r"^\s*[一二三四五六七八九十]+[.．、]\s*(?:选择|填空|解答|综合|计算|证明|阅读)",
            )
            .unwrap()
        })
        .is_match(&node.text())
}
fn starts_unit(node: &Node) -> bool {
    if contains(
        node,
        &[
            "subquestion-label",
            "item-label",
            "material-title",
            "section-heading",
        ],
    ) {
        return true;
    }
    static UNIT: OnceLock<Regex> = OnceLock::new();
    UNIT.get_or_init(|| Regex::new(r"^\s*(?:[（(]\s*\d+\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩]|[a-zA-Z][.．、)]|材料\s*[一二三四五六七八九十0-9]+)").unwrap()).is_match(&node.text())
}
fn visual_line(node: &Node) -> bool {
    node.tag == "p"
        && node.has_class("transcribed-line")
        && !heading(node)
        && !contains(
            node,
            &[
                "options",
                "calculation-item",
                "figure-group",
                "source-panel",
            ],
        )
        && !node.children.iter().filter_map(Tree::element).any(|n| {
            ["br", "table", "img"].contains(&n.tag.as_str())
                || n.tag == "math" && n.attr("display") == Some("block")
        })
}
fn line(node: &Node) -> bool {
    visual_line(node) && plain(node).chars().any(char::is_alphabetic)
}
fn answer_continuation(node: &Node) -> bool {
    static ANSWER: OnceLock<Regex> = OnceLock::new();
    visual_line(node) && ANSWER.get_or_init(||Regex::new(r"^\s*[（(][\s▲△_＿]*[）)][.。．]?\s*$").unwrap()).is_match(&node.text())
}
fn visit(node: &mut Node, joined: &mut usize) {
    if ["table", "math", "pre", "code"].contains(&node.tag.as_str())
        || contains_here(
            node,
            &["options", "graphic-options", "figure-group", "source-panel"],
        )
    {
        return;
    }
    for child in node.children.iter_mut().filter_map(Tree::element_mut) {
        visit(child, joined);
    }
    let mut output = Vec::<Tree>::new();
    for child in std::mem::take(&mut node.children) {
        let next = child.element().filter(|n| (line(n) || answer_continuation(n)) && !starts_unit(n));
        let last = output
            .iter()
            .rposition(|n| !matches!(n, Tree::Text(t) if t.trim().is_empty()));
        if let (Some(next), Some(index)) = (next, last) {
            if output[index]
                .element()
                .is_some_and(|previous| line(previous) && previous.attrs == next.attrs)
            {
                output.truncate(index + 1);
                output[index]
                    .element_mut()
                    .unwrap()
                    .children
                    .extend(next.children.clone());
                *joined += 1;
                continue;
            }
        }
        output.push(child);
    }
    node.children = output;
}
fn contains_here(node: &Node, classes: &[&str]) -> bool {
    classes.iter().any(|class| node.has_class(class))
}
pub fn normalize_html(source: &str) -> NormalizedProse {
    if !source.contains("transcribed-line") {
        return NormalizedProse {
            html: source.into(),
            joined_boundaries: 0,
        };
    }
    let mut tree = crate::export_tree::parse(source);
    let mut joined = 0;
    visit(&mut tree, &mut joined);
    NormalizedProse {
        html: if joined == 0 {
            source.into()
        } else {
            tree.serialize()
        },
        joined_boundaries: joined,
    }
}
/// Return a patch only when explicit visual boundaries were actually joined.
/// Retained source_pages and classroom positioning metadata are never edited.
pub fn normalized_pages(question: &serde_json::Value) -> Option<Vec<serde_json::Value>> {
    let mut pages = question.get("pages")?.as_array()?.clone();
    let mut changed = false;
    for page in &mut pages {
        let authored = question["course_layout"].as_array().is_some_and(|layouts| {
            layouts
                .iter()
                .any(|p| p["id"] == page["id"] && p["layout"] == "authored")
        });
        if page["layout"] == "authored" || authored {
            continue;
        }
        let normalized = normalize_html(page["html"].as_str()?);
        if normalized.joined_boundaries > 0 {
            page["html"] = normalized.html.into();
            changed = true;
        }
    }
    changed.then_some(pages)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marked_answer_parentheses_continue_the_prompt_without_flattening_math() {
        for ending in ["<math><mo>(</mo></math>▲<math><mo>)</mo></math>", "<math><mo>(</mo></math>　　　　<math><mo>)</mo></math>"] {
            let source=format!("<p class=\"transcribed-line\">根据条件，结果为</p><p class=\"transcribed-line\">{ending}</p>");
            let result=normalize_html(&source);
            assert_eq!(result.joined_boundaries,1,"{source}");
            assert_eq!(result.html.matches("<p ").count(),1);
            assert!(result.html.contains(ending));
            assert_eq!(normalize_html(&result.html).joined_boundaries,0);
        }
        for ending in ["<math><mi>x</mi><mo>=</mo><mn>3</mn></math>","<math display=\"block\"><mo>(</mo><mo>)</mo></math>","(1)"] {
            let source=format!("<p class=\"transcribed-line\">结果为</p><p class=\"transcribed-line\">{ending}</p>");
            assert_eq!(normalize_html(&source).joined_boundaries,0,"{source}");
        }
        assert_eq!(normalize_html("<p>结果为</p><p>(　　)</p>").joined_boundaries,0);
    }
    #[test]
    fn marked_visual_lines_join_without_flattening_math_or_blanks() {
        let source = "<div><p class=\"transcribed-line\">条件中的平</p><p class=\"transcribed-line\">移满足<math><mi>x</mi></math>，范围</p><p class=\"transcribed-line\">是<span class=\"blank\">____</span>.</p></div>";
        let result = normalize_html(source);
        assert_eq!(result.joined_boundaries, 2);
        assert_eq!(result.html.matches("<p ").count(), 1);
        assert!(
            result
                .html
                .contains("平移满足<math><mi>x</mi></math>，范围是")
        );
        assert!(result.html.contains("<span class=\"blank\">____</span>"));
        assert_eq!(normalize_html(&result.html).joined_boundaries, 0);
    }
    #[test]
    fn semantic_and_protected_boundaries_are_retained() {
        let source = "<p>普通第一段</p><p>普通第二段</p><p class=\"transcribed-line\">连续题干.</p><p class=\"transcribed-line\">(1)第一小问</p><p class=\"transcribed-line\">的条件.</p><p class=\"transcribed-line\">(2)第二小问.</p><p class=\"transcribed-line\">三.解答题</p><p class=\"transcribed-line\"><math display=\"block\"><mi>x</mi></math></p><div class=\"options\"><p class=\"transcribed-line\">A.选项</p><p class=\"transcribed-line\">B.选项</p></div><table><tr><td><p class=\"transcribed-line\">表内一</p><p class=\"transcribed-line\">表内二</p></td></tr></table>";
        let result = normalize_html(source);
        assert_eq!(result.joined_boundaries, 1);
        assert!(result.html.contains("(1)第一小问的条件."));
        assert!(result.html.contains("<p>普通第一段</p><p>普通第二段</p>"));
        assert!(result.html.contains("三.解答题</p>"));
    }
    #[test]
    fn authored_pages_and_retained_source_evidence_are_not_rewritten() {
        let mut question = serde_json::json!({"pages":[{"id":"page","html":"<p class=\"transcribed-line\">连续平</p><p class=\"transcribed-line\">移正文.</p>"}],"course_layout":[{"id":"page","layout":"authored"}],"source_pages":[{"html":"原稿证据"}]});
        let before = question.clone();
        assert!(normalized_pages(&question).is_none());
        assert_eq!(question, before);
        question["course_layout"][0]["layout"] = "text".into();
        let pages = normalized_pages(&question).unwrap();
        assert!(pages[0]["html"].as_str().unwrap().contains("连续平移正文."));
        assert_eq!(question["source_pages"], before["source_pages"]);
    }
}
