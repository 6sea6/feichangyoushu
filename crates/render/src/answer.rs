//! Presentation-only answer views. Never rewrite stored or reviewed HTML.
use math_bank_core::{
    export_tree::{self, Node, Tree},
    retrieval::NOTE,
};
use regex::Regex;
use std::sync::LazyLock;

pub(crate) struct Answer {
    pub root: Node,
    pub pending: bool,
    labelled: bool,
}

fn leaf(node: &mut Node) -> Option<&mut String> {
    for child in &mut node.children {
        match child {
            Tree::Text(s) if !s.trim().is_empty() => return Some(s),
            Tree::Element(e)
                if matches!(
                    e.tag.as_str(),
                    "p" | "div" | "span" | "b" | "strong" | "section" | "root"
                ) =>
            {
                if e.text().trim().is_empty()
                    && !e.children.iter().any(|c| {
                        c.element()
                            .is_some_and(|n| matches!(n.tag.as_str(), "img" | "svg" | "math"))
                    })
                {
                    continue;
                }
                return leaf(e);
            }
            Tree::Element(_) => return None,
            _ => {}
        }
    }
    None
}

impl Answer {
    pub fn parse(html: &str) -> Self {
        let mut root = export_tree::parse(html);
        let pending = leaf(&mut root).is_some_and(|s| {
            if let Some(rest) = s.trim_start().strip_prefix(NOTE) {
                *s = rest.to_owned();
                true
            } else {
                false
            }
        });
        let mut labelled = false;
        while let Some(s) = leaf(&mut root) {
            let trimmed = s.trim_start();
            let rest = ["【参考答案】", "参考答案：", "参考答案:", "答案：", "答案:"]
                .into_iter()
                .find_map(|prefix| trimmed.strip_prefix(prefix))
                .or_else(|| (trimmed.trim_end() == "参考答案").then_some(""));
            let Some(rest) = rest else { break };
            *s = rest.trim_start().to_owned();
            labelled = true;
        }
        Self {
            root,
            pending,
            labelled,
        }
    }
    pub fn heading(&self) -> &'static str {
        if self.pending {
            NOTE
        } else {
            "【参考答案】"
        }
    }

    fn key(&self, kind: &str) -> Option<String> {
        if self.pending {
            return None;
        } // Keep the full, visibly marked draft.
        fn keys<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
            if n.has_class("answer-key") {
                out.push(n);
            } else {
                for c in n.children.iter().filter_map(Tree::element) {
                    keys(c, out);
                }
            }
        }
        let mut found = Vec::new();
        keys(&self.root, &mut found);
        let node = match found.as_slice() {
            [] => &self.root,
            [key] => key,
            _ => return None,
        };
        let text = node.text();
        if kind == "选择题" {
            if !inline(node) {
                return None;
            }
            static SIMPLE: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"^\s*([A-H])\s*[．.。]?\s*$").unwrap());
            static END: LazyLock<Regex> = LazyLock::new(|| {
                Regex::new(r"(?:故选|所以选|应选|答案为|答案是)[：:\s]*([A-H])\s*[.。．]?\s*$")
                    .unwrap()
            });
            static CLAIM: LazyLock<Regex> = LazyLock::new(|| {
                Regex::new(r"(?:故选|所以选|应选|答案[为是：:])\s*([A-H])(?:[.。．，,；;\s]|$)")
                    .unwrap()
            });
            let letter = |s: &str| SIMPLE.captures(s).map(|c| c[1].to_owned());
            let leading = self
                .labelled
                .then(|| {
                    node.children
                        .iter()
                        .map(Tree::text)
                        .find(|s| !s.trim().is_empty())
                })
                .flatten()
                .and_then(|s| letter(&s));
            let tail = END.captures(&text).map(|c| c[1].to_owned());
            if leading.is_some() && tail.is_some() && leading != tail {
                return None;
            }
            let selected = letter(&text).or_else(|| found.is_empty().then_some(tail).flatten())?;
            if CLAIM.captures_iter(&text).any(|claim| claim[1] != selected) {
                return None;
            }
            return Some(selected);
        }
        if kind != "填空题" {
            return None;
        }
        let visible = node
            .children
            .iter()
            .filter(|t| {
                !matches!(t,Tree::Text(s) if s.trim().is_empty())
                    && !matches!(t,Tree::Element(n) if n.tag=="p" && n.children.is_empty())
            })
            .collect::<Vec<_>>();
        if visible.len() != 1 || text.trim().chars().count() > 36 || text.trim().is_empty() {
            return None;
        }
        if found.is_empty() && !self.labelled {
            static NUMBER: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"^\s*[−+-]?\d+(?:\.\d+)?\s*[.。．]?\s*$").unwrap());
            // Unlabelled prose and compound MathML need their complete context.
            if !NUMBER.is_match(&text) {
                return None;
            }
            if node.serialize().contains("<math") {
                return None;
            }
        }
        fn inline(n: &Node) -> bool {
            !matches!(n.tag.as_str(), "svg" | "img" | "ol" | "ul" | "table" | "br")
                && n.attr("display") != Some("block")
                && n.children.iter().filter_map(Tree::element).all(inline)
        }
        if !inline(node)
            || ["解：", "证明", "因为", "所以", "故答案"]
                .iter()
                .any(|s| text.contains(s))
        {
            return None;
        }
        Some(visible[0].serialize())
    }
}

#[derive(Default)]
pub(crate) struct Appendix {
    choices: Vec<(usize, String)>,
    fills: Vec<(usize, String)>,
    full: Vec<(usize, Answer)>,
}
impl Appendix {
    pub fn push(&mut self, no: usize, kind: &str, answer: Answer, compact: bool) {
        if compact && let Some(key) = answer.key(kind) {
            if kind == "选择题" {
                self.choices.push((no, key));
            } else {
                self.fills.push((no, key));
            }
        } else {
            self.full.push((no, answer));
        }
    }
    pub fn html(&self) -> String {
        let mut body = String::new();
        if !self.choices.is_empty() {
            body.push_str("<table>");
        }
        let columns = self.choices.len().min(10);
        for row in self.choices.chunks(10) {
            body.push_str("<tr><th>题号</th>");
            for (n, _) in row {
                body.push_str(&format!("<th>{n}</th>"));
            }
            for _ in row.len()..columns {
                body.push_str("<th></th>");
            }
            body.push_str("</tr><tr><th>答案</th>");
            for (_, key) in row {
                body.push_str(&format!("<td>{key}</td>"));
            }
            for _ in row.len()..columns {
                body.push_str("<td></td>");
            }
            body.push_str("</tr>");
        }
        if !self.choices.is_empty() {
            body.push_str("</table>");
        }
        if !self.fills.is_empty() {
            if !self.choices.is_empty() {
                body.push_str("<div class=\"answer-table-gap\"></div>");
            }
            body.push_str("<table>");
            for row in self.fills.chunks(3) {
                body.push_str("<tr>");
                for (n, key) in row {
                    let mut cell = export_tree::parse(key);
                    if let Some(p) = cell
                        .children
                        .first_mut()
                        .and_then(Tree::element_mut)
                        .filter(|p| p.tag == "p")
                    {
                        p.children.insert(0, Tree::Text(format!("{n}. ")));
                        body.push_str(&format!("<td>{}</td>", cell.serialize()));
                    } else {
                        body.push_str(&format!("<td>{n}. {key}</td>"));
                    }
                }
                for _ in row.len()..3 {
                    body.push_str("<td></td>");
                }
                body.push_str("</tr>");
            }
            body.push_str("</table>");
        }
        for (n, answer) in &self.full {
            let marker = if answer.pending { NOTE } else { "" };
            body.push_str(&format!(
                "<p class=\"appendix-heading\"><strong>第 {n} 题{marker}</strong></p>{}",
                answer.root.serialize()
            ));
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::Answer;
    #[test]
    fn ambiguous_historical_keys_keep_the_full_answer() {
        for html in [
            "<p>答案：C.</p><p>答案：B.</p>",
            "<p>第一问故选 A.</p><p>第二问故选 B.</p>",
            "<p><svg width='20' height='20'></svg>C.</p>",
        ] {
            assert!(Answer::parse(html).key("选择题").is_none());
        }
        assert_eq!(
            Answer::parse("<p>参考答案</p><p>答案：C.</p>")
                .key("选择题")
                .as_deref(),
            Some("C")
        );
    }
}
