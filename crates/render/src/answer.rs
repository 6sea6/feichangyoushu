//! Presentation-only answer views. Never rewrite stored or reviewed HTML.
use math_bank_core::{
    export_tree::{self, Node, Tree},
    print_rules::{PT_MM, PrintMetrics},
    retrieval::NOTE,
};
use regex::Regex;
use std::sync::LazyLock;

const COMPACT_PENDING_NOTICE: &str = "【以下含AI参考解析（待教师审核）】";
const COMPACT_MIXED_NOTICE: &str = "【以下含AI参考解析（待教师审核），* 标示项为待审】";
pub(crate) const MISSING_INLINE_NOTICE: &str = "【暂无可用参考答案】";

pub(crate) struct Answer {
    pub root: Node,
    pub pending: bool,
    labelled: bool,
}

pub(crate) enum CompactKey {
    Choice(String),
    Fill { html: String, width_mm: Option<f64> },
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

fn is_inline_only(n: &Node) -> bool {
    !matches!(n.tag.as_str(), "svg" | "img" | "ol" | "ul" | "table" | "br")
        && n.attr("display") != Some("block")
        && n.children.iter().filter_map(Tree::element).all(is_inline_only)
}

fn has_visual_or_solution_dependency(text: &str) -> bool {
    [
        "图见解析",
        "见解析",
        "见图",
        "如图所示",
        "如下图",
        "见上图",
        "见下图",
        "见右图",
        "见左图",
        "详见解析",
        "详见答案",
        "作图见",
        "图略",
    ]
    .iter()
    .any(|kw| text.contains(kw))
}

fn estimate_inline_width_mm(node: &Node, font_pt: f64) -> Option<f64> {
    fn text_pt(s: &str, font_pt: f64) -> f64 {
        s.chars()
            .map(|c| {
                if c.is_ascii() {
                    if c.is_whitespace() { 0.30 } else { 0.56 }
                } else {
                    1.0
                }
            })
            .sum::<f64>()
            * font_pt
    }
    fn walk_pt(tree: &Tree, font_pt: f64) -> Option<f64> {
        match tree {
            Tree::Text(t) => Some(text_pt(t, font_pt)),
            Tree::Element(el) => {
                if matches!(el.tag.as_str(), "img" | "svg" | "table" | "br") {
                    return None;
                }
                match el.tag.as_str() {
                    "mfrac" => {
                        let mut children = el.children.iter().filter_map(Tree::element);
                        let num = children.next().and_then(|c| walk_pt(&Tree::Element(c.clone()), font_pt * 0.85)).unwrap_or(0.);
                        let den = children.next().and_then(|c| walk_pt(&Tree::Element(c.clone()), font_pt * 0.85)).unwrap_or(0.);
                        Some(num.max(den) + 0.3 * font_pt)
                    }
                    "msup" | "msub" => {
                        let mut children = el.children.iter().filter_map(Tree::element);
                        let base = children.next().and_then(|c| walk_pt(&Tree::Element(c.clone()), font_pt)).unwrap_or(0.);
                        let script = children.next().and_then(|c| walk_pt(&Tree::Element(c.clone()), font_pt * 0.72)).unwrap_or(0.);
                        Some(base + script)
                    }
                    "msubsup" => {
                        let mut children = el.children.iter().filter_map(Tree::element);
                        let base = children.next().and_then(|c| walk_pt(&Tree::Element(c.clone()), font_pt)).unwrap_or(0.);
                        let sub = children.next().and_then(|c| walk_pt(&Tree::Element(c.clone()), font_pt * 0.72)).unwrap_or(0.);
                        let sup = children.next().and_then(|c| walk_pt(&Tree::Element(c.clone()), font_pt * 0.72)).unwrap_or(0.);
                        Some(base + sub.max(sup))
                    }
                    "msqrt" => {
                        let mut sum = 0.0;
                        for c in &el.children {
                            sum += walk_pt(c, font_pt)?;
                        }
                        Some(sum + 0.85 * font_pt)
                    }
                    _ => {
                        let mut sum = 0.0;
                        for c in &el.children {
                            sum += walk_pt(c, font_pt)?;
                        }
                        Some(sum)
                    }
                }
            }
        }
    }
    let mut total_pt = 0.0;
    for child in &node.children {
        total_pt += walk_pt(child, font_pt)?;
    }
    Some(total_pt * PT_MM)
}

fn measure_inline_width_mm(node: &Node, metrics: &dyn PrintMetrics, font_pt: f64) -> Option<f64> {
    fn walk(tree: &Tree, metrics: &dyn PrintMetrics, font_pt: f64, total_pt: &mut f64) -> Option<()> {
        match tree {
            Tree::Text(t) => {
                if !t.is_empty() {
                    *total_pt += metrics.text_width_pt(t, font_pt)?;
                }
                Some(())
            }
            Tree::Element(el) => {
                if el.tag == "math" {
                    let css = metrics.math_size_pt(el, font_pt)?;
                    let office = metrics.office_math_size_pt(el, font_pt).unwrap_or(css);
                    *total_pt += css.0.max(office.0);
                    return Some(());
                }
                if matches!(el.tag.as_str(), "img" | "svg" | "table" | "br") {
                    return None;
                }
                for child in &el.children {
                    walk(child, metrics, font_pt, total_pt)?;
                }
                Some(())
            }
        }
    }
    let mut total_pt = 0.0;
    for child in &node.children {
        walk(child, metrics, font_pt, &mut total_pt)?;
    }
    Some(total_pt * PT_MM)
}

fn collect_keys<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    if n.has_class("answer-key") {
        out.push(n);
    } else {
        for c in n.children.iter().filter_map(Tree::element) {
            collect_keys(c, out);
        }
    }
}

fn collect_solutions<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    if n.has_class("answer-solution") {
        out.push(n);
    } else {
        for c in n.children.iter().filter_map(Tree::element) {
            collect_solutions(c, out);
        }
    }
}

struct NormalizedKey {
    paragraph: Node,
    width_mm: Option<f64>,
}

fn has_derivation_cue(text: &str) -> bool {
    ["解：", "解:", "证明", "因为", "所以", "故答案", "∵", "∴"]
        .iter()
        .any(|s| text.contains(s))
}

fn starts_with_subquestion_label(node: &Node) -> bool {
    fn prefix(n: &Node, out: &mut String) -> bool {
        for c in &n.children {
            match c {
                Tree::Text(t) => out.extend(t.chars().take(16usize.saturating_sub(out.chars().count()))),
                Tree::Element(ch) if matches!(ch.tag.as_str(), "span" | "b" | "strong" | "i" | "em" | "u" | "small") => {
                    if !prefix(ch, out) {
                        return false;
                    }
                }
                _ => return false,
            }
            if out.chars().count() >= 16 {
                return false;
            }
        }
        true
    }
    let mut text = String::new();
    let _ = prefix(node, &mut text);
    let s = text.trim_start();
    if s.starts_with([
        '①', '②', '③', '④', '⑤', '⑥', '⑦', '⑧', '⑨', '⑩',
        '⑪', '⑫', '⑬', '⑭', '⑮', '⑯', '⑰', '⑱', '⑲', '⑳',
    ]) {
        return true;
    }
    if let Some(rest) = s.strip_prefix('(').or_else(|| s.strip_prefix('（')) {
        let rest = rest.trim_start();
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if (1..=3).contains(&digits) && rest[digits..].trim_start().starts_with([')', '）']) {
            return true;
        }
    }
    false
}

fn is_strict_inline_p(p: &Node) -> bool {
    fn check_math(n: &Node) -> bool {
        if n.tag == "mtable" || n.attr("display") == Some("block") {
            return false;
        }
        n.children.iter().filter_map(Tree::element).all(check_math)
    }
    fn check_inline(tree: &Tree) -> bool {
        match tree {
            Tree::Text(_) => true,
            Tree::Element(el) => {
                if el.has_class("blank")
                    || el.has_class("answer-parentheses")
                    || el.has_class("anchored-figure")
                    || el.has_class("calc-step")
                {
                    return false;
                }
                if el.tag == "math" {
                    return check_math(el);
                }
                if matches!(
                    el.tag.as_str(),
                    "span" | "b" | "strong" | "i" | "em" | "u" | "sub" | "sup" | "small"
                ) {
                    return el.children.iter().all(check_inline);
                }
                false
            }
        }
    }
    if p.tag != "p"
        || p.has_class("calc-step")
        || p.attr("style").is_some_and(|s| !s.trim().is_empty())
        || p.attr("class").is_some_and(|s| !s.trim().is_empty())
    {
        return false;
    }
    p.children.iter().all(check_inline)
}

fn trim_outer_whitespace(children: &mut Vec<Tree>) {
    while let Some(first) = children.first_mut() {
        match first {
            Tree::Text(t) => {
                let trimmed = t.trim_start();
                if trimmed.is_empty() {
                    children.remove(0);
                } else {
                    *t = trimmed.to_owned();
                    break;
                }
            }
            _ => break,
        }
    }
    while let Some(last) = children.last_mut() {
        match last {
            Tree::Text(t) => {
                let trimmed = t.trim_end();
                if trimmed.is_empty() {
                    children.pop();
                } else {
                    *t = trimmed.to_owned();
                    break;
                }
            }
            _ => break,
        }
    }
}

fn edge_chars(children: &[Tree]) -> (Option<char>, Option<char>) {
    let mut first = None;
    let mut last = None;
    for t in children {
        let s = t.text();
        for ch in s.chars() {
            if !ch.is_whitespace() {
                if first.is_none() {
                    first = Some(ch);
                }
                last = Some(ch);
            }
        }
    }
    (first, last)
}

fn normalize_key(
    node: &Node,
    explicit_key: bool,
    kind: &str,
    max_chars: usize,
    max_width_mm: f64,
    check_visual_and_derivation: bool,
    metrics: Option<&dyn PrintMetrics>,
) -> Option<NormalizedKey> {
    if max_width_mm <= 4.0 {
        return None;
    }
    let vis = visible_children(node);
    if vis.is_empty() {
        return None;
    }
    let (paragraph, is_multi) = if vis.len() == 1 {
        if !is_inline_only(node) {
            return None;
        }
        let para = match vis[0] {
            Tree::Element(p) if p.tag == "p" => p.clone(),
            other => {
                let mut p = Node::new("p");
                p.children.push(other.clone());
                p
            }
        };
        (para, false)
    } else {
        if !explicit_key || kind != "填空题" {
            return None;
        }
        let mut combined = Vec::new();
        let mut prev_last: Option<char> = None;
        const SEPS: [char; 5] = ['；', ';', '，', ',', '、'];
        for item in &vis {
            let Tree::Element(p) = item else {
                return None;
            };
            if !is_strict_inline_p(p) || starts_with_subquestion_label(p) {
                return None;
            }
            let p_text = p.text();
            if p_text.contains('\n')
                || has_visual_or_solution_dependency(&p_text)
                || has_derivation_cue(&p_text)
            {
                return None;
            }
            let mut seg_children = p.children.clone();
            trim_outer_whitespace(&mut seg_children);
            if seg_children.is_empty() {
                continue;
            }
            let (seg_first, seg_last) = edge_chars(&seg_children);
            if let Some(pl) = prev_last {
                if matches!(pl, '.' | '。') {
                    return None;
                }
                let prev_is_sep = SEPS.contains(&pl);
                let next_is_sep = seg_first.is_some_and(|c| SEPS.contains(&c));
                if prev_is_sep && next_is_sep {
                    return None;
                }
                if !prev_is_sep && !next_is_sep {
                    combined.push(Tree::Text("；".into()));
                }
            }
            combined.extend(seg_children);
            prev_last = seg_last;
        }
        if combined.is_empty() {
            return None;
        }
        let mut p = Node::new("p");
        p.children = combined;
        (p, true)
    };

    let joined_text = paragraph.text();
    let trimmed = joined_text.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.chars().count() > max_chars {
        return None;
    }
    if (check_visual_and_derivation || is_multi)
        && (has_visual_or_solution_dependency(trimmed) || has_derivation_cue(trimmed))
    {
        return None;
    }
    let width_mm = metrics
        .and_then(|m| measure_inline_width_mm(&paragraph, m, 10.5))
        .or_else(|| estimate_inline_width_mm(&paragraph, 10.5));
    if is_multi && width_mm.is_none() {
        return None;
    }
    if let Some(w) = width_mm {
        if w > max_width_mm {
            return None;
        }
    }
    Some(NormalizedKey { paragraph, width_mm })
}

fn estimate_prefix_width_mm(prefix: &str, metrics: Option<&dyn PrintMetrics>) -> f64 {
    if let Some(m) = metrics
        && let Some(pt) = m.styled_text_width_pt(prefix, 10.5, true, false)
    {
        return pt * PT_MM;
    }
    prefix
        .chars()
        .map(|c| {
            if c.is_ascii() {
                if c.is_whitespace() { 0.30 } else { 0.58 }
            } else {
                1.0
            }
        })
        .sum::<f64>()
        * 10.5
        * PT_MM
}

fn visible_children(node: &Node) -> Vec<&Tree> {
    node.children
        .iter()
        .filter(|t| {
            !matches!(t, Tree::Text(s) if s.trim().is_empty())
                && !matches!(
                    t,
                    Tree::Element(n)
                        if n.tag == "p"
                            && n.attrs.is_empty()
                            && !has_visible_content(n)
                )
        })
        .collect()
}

pub(crate) fn has_visible_content(node: &Node) -> bool {
    node.children.iter().any(|child| match child {
        Tree::Text(s) => !s.trim().is_empty(),
        Tree::Element(e) => {
            matches!(e.tag.as_str(), "img" | "svg" | "math" | "table")
                || e.has_class("blank")
                || e.has_class("answer-parentheses")
                || has_visible_content(e)
        }
    })
}

fn is_plain_empty_wrapper(node: &Node) -> bool {
    matches!(node.tag.as_str(), "p" | "div" | "span" | "strong" | "b")
        && node.attrs.is_empty()
        && !node.children.iter().any(|child| match child {
            Tree::Text(s) => !s.trim().is_empty(),
            Tree::Element(e) => {
                matches!(e.tag.as_str(), "br" | "img" | "svg" | "math" | "table")
                    || e.has_class("blank")
                    || e.has_class("answer-parentheses")
                    || !is_plain_empty_wrapper(e)
            }
        })
}

fn prune_leading_stripped_empty(root: &mut Node) {
    while let Some(first) = root.children.first() {
        let drop_first = match first {
            Tree::Text(s) => s.trim().is_empty(),
            Tree::Element(e) => is_plain_empty_wrapper(e),
        };
        if drop_first {
            root.children.remove(0);
        } else {
            break;
        }
    }
    if let Some(Tree::Element(first)) = root.children.first_mut()
        && matches!(first.tag.as_str(), "div" | "section" | "article")
    {
        prune_leading_stripped_empty(first);
    }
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
        if pending || labelled {
            prune_leading_stripped_empty(&mut root);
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

    /// Extract a short single-line `.answer-key` (including multi-`<p>` short fill-in keys
    /// normalized onto one line) from the start of the semantic tree so `inline_full` /
    /// `end_full` / full-appendix fallback can merge it onto the heading line, preventing
    /// orphan bare letters or stacked multi-line bold blanks. Reversible on any guard failure.
    pub fn take_short_inline_key(
        &mut self,
        kind: &str,
        max_chars: usize,
        heading_prefix: &str,
        body_width_mm: f64,
        metrics: Option<&dyn PrintMetrics>,
    ) -> Option<Node> {
        let mut key_count = 0usize;
        fn count_keys(n: &Node, count: &mut usize) {
            if n.has_class("answer-key") {
                *count += 1;
            } else {
                for c in n.children.iter().filter_map(Tree::element) {
                    count_keys(c, count);
                }
            }
        }
        count_keys(&self.root, &mut key_count);
        if key_count != 1 {
            return None;
        }
        let pos = self.root.children.iter().position(|c| match c {
            Tree::Text(s) => !s.trim().is_empty(),
            Tree::Element(n) => !(n.tag == "p" && n.attrs.is_empty() && !has_visible_content(n)),
        })?;
        let Tree::Element(el) = &self.root.children[pos] else {
            return None;
        };
        if !el.has_class("answer-key") {
            return None;
        }
        let prefix_mm = estimate_prefix_width_mm(heading_prefix, metrics) + 2.0;
        let max_width_mm = (body_width_mm - prefix_mm).min(body_width_mm - 10.0);
        let norm = normalize_key(el, true, kind, max_chars, max_width_mm, false, metrics)?;
        self.root.children.remove(pos);
        Some(norm.paragraph)
    }

    /// Classify an answer on the untouched semantic tree for `end_compact`.
    /// Permits both formal answers and `pending` AI drafts, while enforcing full-tree
    /// visual-dependency, cross-sibling conclusion conflict, and width safety guards.
    pub fn classify_key(
        &self,
        kind: &str,
        body_width_mm: f64,
        metrics: Option<&dyn PrintMetrics>,
    ) -> Option<CompactKey> {
        let mut found = Vec::new();
        collect_keys(&self.root, &mut found);
        let node = match found.as_slice() {
            [] => &self.root,
            [key] => key,
            _ => return None,
        };
        let text = node.text();
        if has_visual_or_solution_dependency(&text) {
            return None;
        }
        if kind == "选择题" {
            if !is_inline_only(node) {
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
            // Cross-sibling check: if a sibling `.answer-solution` states an explicit final
            // choice conclusion that disagrees with `.answer-key`, fall back to full answer.
            if !found.is_empty() {
                let mut solutions = Vec::new();
                collect_solutions(&self.root, &mut solutions);
                for sol in solutions {
                    let sol_text = sol.text();
                    if let Some(end_cap) = END.captures(&sol_text) {
                        if end_cap[1] != selected {
                            return None;
                        }
                    }
                }
            }
            return Some(CompactKey::Choice(selected));
        }
        if kind != "填空题" {
            return None;
        }
        let explicit_key = !found.is_empty();
        if !explicit_key && !self.labelled {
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
        let norm = normalize_key(
            node,
            explicit_key,
            kind,
            36,
            body_width_mm - 10.0,
            true,
            metrics,
        )?;
        Some(CompactKey::Fill {
            html: norm.paragraph.serialize(),
            width_mm: norm.width_mm,
        })
    }

    #[cfg(test)]
    fn key(&self, kind: &str) -> Option<String> {
        match self.classify_key(kind, 175.0, None)? {
            CompactKey::Choice(s) => Some(s),
            CompactKey::Fill { html, .. } => Some(html),
        }
    }
}

pub(crate) struct FullAppendixItem {
    pub ordinal: usize,
    pub answer: Answer,
    pub merged_key: Option<Node>,
}

#[derive(Default)]
pub(crate) struct Appendix {
    choices: Vec<(usize, String, bool)>,
    fills: Vec<(usize, String, Option<f64>, bool)>,
    full: Vec<FullAppendixItem>,
    missing: Vec<usize>,
    any_formal: bool,
    any_pending: bool,
    compact: bool,
}

impl Appendix {
    pub fn new(compact: bool) -> Self {
        Self {
            compact,
            ..Default::default()
        }
    }

    pub fn push_choice(&mut self, no: usize, key: String, pending: bool) {
        self.record_origin(pending);
        self.choices.push((no, key, pending));
    }

    pub fn push_fill(&mut self, no: usize, html: String, width_mm: Option<f64>, pending: bool) {
        self.record_origin(pending);
        self.fills.push((no, html, width_mm, pending));
    }

    pub fn push_full(&mut self, no: usize, answer: Answer, merged_key: Option<Node>) {
        self.record_origin(answer.pending);
        self.full.push(FullAppendixItem {
            ordinal: no,
            answer,
            merged_key,
        });
    }

    pub fn push_missing(&mut self, no: usize) {
        self.missing.push(no);
    }

    fn record_origin(&mut self, pending: bool) {
        if pending {
            self.any_pending = true;
        } else {
            self.any_formal = true;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.choices.is_empty() && self.fills.is_empty() && self.full.is_empty()
    }

    pub fn html(&self, body_width_mm: f64) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut body = String::new();
        let mixed = self.any_formal && self.any_pending;
        if self.compact && self.any_pending {
            let notice = if mixed {
                COMPACT_MIXED_NOTICE
            } else {
                COMPACT_PENDING_NOTICE
            };
            body.push_str(&format!(
                "<p class=\"appendix-notice\"><strong>{notice}</strong></p>"
            ));
        }
        if !self.choices.is_empty() {
            body.push_str("<table class=\"choice-answer-table\">");
        }
        let columns = self.choices.len().min(10);
        for row in self.choices.chunks(10) {
            body.push_str("<tr><th>题号</th>");
            for (n, _, pending) in row {
                let star = if self.compact && mixed && *pending {
                    "*"
                } else {
                    ""
                };
                body.push_str(&format!("<th>{n}{star}</th>"));
            }
            for _ in row.len()..columns {
                body.push_str("<th></th>");
            }
            body.push_str("</tr><tr><th>答案</th>");
            for (_, key, _) in row {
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
            self.push_fill_table(&mut body, body_width_mm, mixed);
        }
        for item in &self.full {
            let n = item.ordinal;
            let has_body = has_visible_content(&item.answer.root);
            let cls = if has_body {
                "appendix-heading"
            } else {
                "appendix-heading appendix-heading-leaf"
            };
            let marker = if self.compact {
                if mixed && item.answer.pending {
                    "*"
                } else {
                    ""
                }
            } else if item.answer.pending {
                NOTE
            } else {
                ""
            };
            let key_suffix = match &item.merged_key {
                Some(key_node) => {
                    let inner = inline_key_html(key_node);
                    format!("　<strong>答案：</strong>{inner}")
                }
                None => String::new(),
            };
            body.push_str(&format!(
                "<p class=\"{cls}\"><strong>第 {n} 题{marker}</strong>{key_suffix}</p>{}",
                item.answer.root.serialize()
            ));
        }
        if !self.missing.is_empty() {
            let nums = self
                .missing
                .iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join("、");
            let cls = if self.full.is_empty() && (!self.choices.is_empty() || !self.fills.is_empty()) {
                "appendix-missing appendix-missing-after-table"
            } else {
                "appendix-missing"
            };
            body.push_str(&format!(
                "<p class=\"{cls}\">注：第 {nums} 题暂无可用参考答案.</p>"
            ));
        }
        body
    }

    fn push_fill_table(&self, body: &mut String, body_width_mm: f64, mixed: bool) {
        // Reserve horizontal space for number prefix ("12*. " ~ 7 mm) + cell padding (2 mm).
        let col3_net = body_width_mm / 3.0 - 9.5;
        let col2_net = body_width_mm / 2.0 - 9.5;
        let needs_adaptive = self
            .fills
            .iter()
            .any(|(_, _, w, _)| w.is_some_and(|w| w > col3_net));
        if !needs_adaptive {
            body.push_str("<table>");
            for row in self.fills.chunks(3) {
                body.push_str("<tr>");
                let rem = 3usize.saturating_sub(row.len());
                for (idx, (n, key, _, pending)) in row.iter().enumerate() {
                    let star = if self.compact && mixed && *pending {
                        "*"
                    } else {
                        ""
                    };
                    let span = if idx + 1 == row.len() { 1 + rem } else { 1 };
                    body.push_str(&format_fill_cell(*n, star, key, span));
                }
                body.push_str("</tr>");
            }
            body.push_str("</table>");
            return;
        }
        // Adaptive 6-unit logical grid: narrow -> span 2 (3/row), medium -> span 3 (2/row),
        // wide -> span 6 (1/row). Keeps exact question order and avoids MathML cramping.
        body.push_str("<table>");
        let mut row_cells: Vec<(usize, &str, &str, usize)> = Vec::new();
        let mut used = 0usize;
        let flush_row = |body: &mut String, cells: &mut Vec<(usize, &str, &str, usize)>, used: &mut usize| {
            if cells.is_empty() {
                return;
            }
            if cells.len() == 2 && *used == 5 {
                if let Some(cell) = cells.iter_mut().find(|c| c.3 == 2) {
                    cell.3 = 3;
                    *used = 6;
                }
            }
            let rem = 6usize.saturating_sub(*used);
            if rem > 0
                && let Some(last) = cells.last_mut()
            {
                last.3 += rem;
                *used = 6;
            }
            body.push_str("<tr>");
            for (n, star, key, span) in cells.drain(..) {
                body.push_str(&format_fill_cell(n, star, key, span));
            }
            body.push_str("</tr>");
            *used = 0;
        };
        for (n, key, w, pending) in &self.fills {
            let span = match *w {
                Some(w) if w > col2_net => 6,
                Some(w) if w > col3_net => 3,
                _ => 2,
            };
            if used + span > 6 {
                flush_row(body, &mut row_cells, &mut used);
            }
            let star = if self.compact && mixed && *pending {
                "*"
            } else {
                ""
            };
            row_cells.push((*n, star, key.as_str(), span));
            used += span;
            if used == 6 {
                flush_row(body, &mut row_cells, &mut used);
            }
        }
        flush_row(body, &mut row_cells, &mut used);
        body.push_str("</table>");
    }
}

pub(crate) fn inline_key_html(key_node: &Node) -> String {
    if key_node.tag == "p" {
        return key_node.children.iter().map(Tree::serialize).collect::<String>();
    }
    let vis = visible_children(key_node);
    if let [Tree::Element(p)] = vis.as_slice() {
        if p.tag == "p" {
            return p.children.iter().map(Tree::serialize).collect::<String>();
        }
    }
    vis.iter().map(|t| t.serialize()).collect::<String>()
}

fn format_fill_cell(n: usize, star: &str, key: &str, colspan: usize) -> String {
    let span_attr = if colspan > 1 {
        format!(" colspan=\"{colspan}\"")
    } else {
        String::new()
    };
    let mut cell = export_tree::parse(key);
    if let Some(p) = cell
        .children
        .first_mut()
        .and_then(Tree::element_mut)
        .filter(|p| p.tag == "p")
    {
        p.children.insert(0, Tree::Text(format!("{n}{star}. ")));
        format!("<td{span_attr}>{}</td>", cell.serialize())
    } else {
        format!("<td{span_attr}>{n}{star}. {key}</td>")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn pending_compact_allows_clean_keys_and_guards_visual_dependencies_and_conflicts() {
        let pending_choice = format!(
            "<p>{NOTE}</p><div class='answer-key'><p>B</p></div><div class='answer-solution'><p>解：故选 B.</p></div>"
        );
        assert_eq!(
            Answer::parse(&pending_choice).key("选择题").as_deref(),
            Some("B")
        );
        let conflict = format!(
            "<p>{NOTE}</p><div class='answer-key'><p>B</p></div><div class='answer-solution'><p>解：故选 C.</p></div>"
        );
        assert!(Answer::parse(&conflict).key("选择题").is_none());
        let visual_dep = format!(
            "<p>{NOTE}</p><div class='answer-key'><p>由数字6与其对称图形组成（图见解析）</p></div><div class='answer-solution'><svg width='40' height='40'></svg></div>"
        );
        assert!(Answer::parse(&visual_dep).key("填空题").is_none());
    }
}
