use crate::CoreError;
use serde_json::{Value,json};
use crate::export_tree::{Node,Tree};
use super::{node,whitespace};
use regex::Regex;
use std::collections::{HashSet,HashMap,BTreeSet};

fn dedup_safe_inner(node: &Node, allow_answer_parentheses: bool) -> bool {
    if !super::annotations::text_only(node) {
        return false;
    }
    const PROTECTED_CLASSES: [&str; 9] = [
        "blank",
        "answer-parentheses",
        "page-break",
        "explicit-gap",
        "anchored-figure",
        "figure-group",
        "figure-caption",
        "source-panel",
        "options",
    ];
    if PROTECTED_CLASSES.iter().any(|c| {
        !(allow_answer_parentheses && *c == "answer-parentheses") && node.has_class(c)
    }) {
        return false;
    }
    node.children
        .iter()
        .filter_map(Tree::element)
        .all(|child| dedup_safe_inner(child, allow_answer_parentheses))
}

fn dedup_safe(node: &Node) -> bool {
    dedup_safe_inner(node, false)
}

fn is_empty_parens(s: &str) -> bool {
    let trimmed = s.trim_matches(whitespace);
    let inner = trimmed
        .strip_prefix('（')
        .and_then(|r| r.strip_suffix('）'))
        .or_else(|| trimmed.strip_prefix('(').and_then(|r| r.strip_suffix(')')));
    inner.is_some_and(|r| !r.is_empty() && r.chars().all(whitespace))
}

/// Produce a strict, structure-preserving comparison signature for a paragraph
/// or continuation-summary node, normalizing only whitespace, equivalent empty
/// answer-parentheses slots, sentence punctuation, and "上一页图" -> "图"
/// while preserving MathML trees, numbers, operators, and slot counts/positions.
fn summary_signature(node: &Node) -> (String, usize) {
    fn visit(tree: &Tree, out: &mut String, slots: &mut usize) {
        match tree {
            Tree::Text(text) => {
                let normalized = text
                    .replace("在上一页所作的图形中", "在图中")
                    .replace("上一页图", "图");
                // Recognize bare empty answer parentheses in un-normalized trees too.
                static BARE_SLOT: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
                let re = BARE_SLOT.get_or_init(|| {
                    Regex::new(r"[（(][\s\u{3000}\u{00A0}]+[）)]").unwrap()
                });
                let mut pos = 0usize;
                for m in re.find_iter(&normalized) {
                    push_norm_prose(&normalized[pos..m.start()], out);
                    out.push('\u{E000}');
                    *slots += 1;
                    pos = m.end();
                }
                push_norm_prose(&normalized[pos..], out);
            }
            Tree::Element(el) => {
                if el.has_class("answer-parentheses") || (el.tag == "span" && is_empty_parens(&el.text())) {
                    out.push('\u{E000}');
                    *slots += 1;
                    return;
                }
                if el.tag == "math" {
                    out.push('\u{E001}');
                    canonical_tree(&Tree::Element(el.clone()), out, true, false);
                    out.push('\u{E002}');
                    return;
                }
                for child in &el.children {
                    visit(child, out, slots);
                }
            }
        }
    }
    fn push_norm_prose(s: &str, out: &mut String) {
        for ch in s.chars() {
            if whitespace(ch) {
                continue;
            }
            out.push(match ch {
                '，' => ',',
                '。' | '．' => '.',
                '：' => ':',
                '；' => ';',
                '？' => '?',
                '！' => '!',
                '（' => '(',
                '）' => ')',
                other => other,
            });
        }
    }
    let mut sig = String::new();
    let mut slots = 0usize;
    for child in &node.children {
        visit(child, &mut sig, &mut slots);
    }
    let trimmed = sig.trim_end_matches('.').to_owned();
    (trimmed, slots)
}

fn summary_matches_prior_tail(node: &Node, prior_signatures: &[String]) -> bool {
    let (sig, slots) = summary_signature(node);
    if slots == 0 || sig.is_empty() {
        return false;
    }
    prior_signatures.iter().any(|prior| {
        if prior == &sig {
            return true;
        }
        if let Some(prefix) = prior.strip_suffix(&sig) {
            return prefix
                .chars()
                .last()
                .is_some_and(|c| matches!(c, '.' | ';' | '?' | '!'));
        }
        false
    })
}

fn collect_paragraph_signatures(node: &Node, out: &mut Vec<String>) {
    if node.tag == "p" {
        let (sig, _) = summary_signature(node);
        if !sig.is_empty() {
            out.push(sig);
        }
        return;
    }
    for child in node.children.iter().filter_map(Tree::element) {
        collect_paragraph_signatures(child, out);
    }
}

fn canonical_tree(tree: &Tree, out: &mut String, strip_markers: bool, in_math: bool) {
    match tree {
        Tree::Text(text) => {
            if in_math && text.chars().all(whitespace) {
                return;
            }
            for ch in text.chars() {
                if ch == '\0' {
                    out.push_str("\\0");
                } else {
                    out.push(ch);
                }
            }
        }
        Tree::Element(node) => {
            let is_math = node.tag == "math";
            let child_in_math = in_math || is_math;
            out.push('\x01');
            out.push_str(&node.tag);
            let mut attrs: Vec<(String, Option<String>)> = Vec::with_capacity(node.attrs.len());
            for (key, value) in &node.attrs {
                if is_math
                    && ((key == "xmlns" && value.as_deref() == Some("http://www.w3.org/1998/Math/MathML"))
                        || (key == "display" && value.as_deref() == Some("inline")))
                {
                    continue;
                }
                if strip_markers && key == "class" {
                    let filtered = value
                        .as_deref()
                        .unwrap_or("")
                        .split_whitespace()
                        .filter(|c| !matches!(*c, "continuation-context" | "continuation-summary"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    if filtered.is_empty() {
                        continue;
                    }
                    attrs.push((key.clone(), Some(filtered)));
                    continue;
                }
                attrs.push((key.clone(), value.clone()));
            }
            attrs.sort();
            for (key, value) in attrs {
                out.push('\x02');
                out.push_str(&key);
                if let Some(v) = value {
                    out.push('=');
                    out.push_str(&v);
                }
            }
            out.push('\x03');
            for child in &node.children {
                canonical_tree(child, out, strip_markers, child_in_math);
            }
            out.push('\x04');
        }
    }
}

fn canonical_children(children: &[Tree], strip_markers: bool) -> String {
    let mut out = String::new();
    for child in children {
        canonical_tree(child, &mut out, strip_markers, false);
    }
    out
}

fn canonical_node(node: &Node, strip_markers: bool) -> String {
    let mut out = String::new();
    canonical_tree(&Tree::Element(node.clone()), &mut out, strip_markers, false);
    out
}

fn context(
    source: Tree,
    seen: &HashSet<String>,
    page_seen: &mut HashSet<String>,
    lead: &str,
    prior_signatures: &[String],
    continuation: bool,
) -> Vec<Tree> {
    let Tree::Element(mut current) = source else {
        return vec![source];
    };
    // A creator may explicitly mark a paraphrased classroom restatement. It
    // remains visible in classroom HTML; only later print pages omit it.
    // When the summary carries an answer-parentheses slot, remove it only if an
    // earlier retained paragraph already ends with the exact equivalent clause
    // and matching slot (never drop a unique answer slot).
    if continuation && current.has_class("continuation-summary") {
        if dedup_safe(&current) {
            return vec![];
        }
        if dedup_safe_inner(&current, true) && summary_matches_prior_tail(&current, prior_signatures)
        {
            return vec![];
        }
    }
    // The original paragraph need not carry a continuation marker. Only an
    // explicitly marked later copy can be removed by this exact-content key.
    if current.tag == "p" && dedup_safe(&current) {
        let key = format!("paragraph\0{}", canonical_children(&current.children, true));
        if continuation && current.has_class("continuation-context") && seen.contains(&key) {
            return vec![];
        }
        page_seen.insert(key);
    }
    if current.has_class("continuation-context") && dedup_safe(&current) {
        let content = canonical_children(&current.children, true);
        let container_key = format!("element\0{}", canonical_node(&current, false));
        if continuation && ((!content.is_empty() && lead.starts_with(&content)) || seen.contains(&container_key)) {
            return vec![];
        }
        page_seen.insert(container_key);
    }
    let old = std::mem::take(&mut current.children);
    current.children = old
        .iter()
        .cloned()
        .flat_map(|child| context(child, seen, page_seen, lead, prior_signatures, continuation))
        .collect();
    if old != current.children
        && ["p", "div"].contains(&current.tag.as_str())
        && current
            .children
            .iter()
            .all(|child| matches!(child, Tree::Text(text) if text.chars().all(whitespace)))
    {
        vec![]
    } else {
        vec![current.into()]
    }
}
fn bare_images(current:&mut Node,in_figure:bool,previous:&HashSet<String>,page:&mut HashSet<String>){
    let in_figure=in_figure||current.has_class("figure-group");let mut children=vec![];
    for mut child in std::mem::take(&mut current.children){if let Some(image)=child.element().filter(|node|node.tag=="img"&&!in_figure){let source=image.attr("src").unwrap_or("");page.insert(source.to_owned());if previous.contains(source)&&image.attr("data-print-repeat")!=Some("true"){continue;}}if let Some(child)=child.element_mut(){bare_images(child,in_figure,previous,page);}children.push(child);}current.children=children;
}
fn find<'a>(current:&'a Node,predicate:&impl Fn(&Node)->bool)->Option<&'a Node>{if predicate(current){return Some(current);}current.children.iter().filter_map(Tree::element).find_map(|child|find(child,predicate))}
fn figures(current:&mut Node,seen:&mut HashSet<(String,String)>){
    let mut children=vec![];
    for mut child in std::mem::take(&mut current.children){
        if let Some(group)=child.element().filter(|node|node.has_class("figure-group")){
            let image=find(group,&|node|node.tag=="img");let caption=find(group,&|node|node.has_class("figure-caption"));let key=(image.and_then(|image|image.attr("src")).unwrap_or("").to_owned(),caption.map(Node::text).unwrap_or_default());
            if seen.contains(&key)&&group.attr("data-print-repeat")!=Some("true")&&!group.has_class("anchored-figure"){continue;}seen.insert(key);
        }
        if let Some(child)=child.element_mut(){figures(child,seen);}children.push(child);
    }
    current.children=children;
}
// Only reuse an explicit, unambiguous caption already present in this question.
// Asset equality never invents numbering or merges distinct labelled diagrams.
fn caption_aliases(pages:&[Value],homepage:&Node)->HashMap<String,String>{
    fn collect(n:&Node,labels:&mut HashMap<String,BTreeSet<String>>){
        if n.has_class("figure-group") && !n.has_class("anchored-figure") && n.attr("data-print-repeat")!=Some("true") {
            if let (Some(image),Some(caption))=(find(n,&|n|n.tag=="img"),find(n,&|n|n.has_class("figure-caption"))) {
                let label=caption.text().trim().to_owned();
                if !label.is_empty(){labels.entry(image.attr("src").unwrap_or("").into()).or_default().insert(label);}
            }
        }
        for child in n.children.iter().filter_map(Tree::element){collect(child,labels);}
    }
    let mut labels=HashMap::new();
    collect(homepage,&mut labels);
    for p in &pages[1..]{collect(&crate::export_tree::parse(p["html"].as_str().unwrap_or("")),&mut labels);}
    labels.into_iter().filter_map(|(src,labels)|(labels.len()==1).then(||(src,labels.into_iter().next().unwrap()))).collect()
}
fn resolve_captions(n:&mut Node,aliases:&HashMap<String,String>){
    if n.has_class("figure-group") && !n.has_class("anchored-figure") && n.attr("data-print-repeat")!=Some("true") {
        let label=find(n,&|n|n.tag=="img").and_then(|i|i.attr("src")).and_then(|src|aliases.get(src));
        if let Some(label)=label && find(n,&|n|n.has_class("figure-caption")).is_none_or(|c|c.text().trim().is_empty()) {
            fn fill(n:&mut Node,label:&str)->bool{if n.has_class("figure-caption"){n.children=vec![Tree::Text(label.into())];return true;}n.children.iter_mut().filter_map(Tree::element_mut).any(|c|fill(c,label))}
            if !fill(n,label){n.children.push(node("div",&[("class","figure-caption")],vec![Tree::Text(label.clone())]).into());}
        }
    }
    for child in n.children.iter_mut().filter_map(Tree::element_mut){resolve_captions(child,aliases);}
}
// Short answer-entry instructions are a suffix of the prompt, not a separate
// reading paragraph. Restrict this to unformatted top-level prose; material,
// headings, explicit gaps, mathematical conditions and authored breaks stay.
fn join_reply_notes(root:&mut Node){
    fn inline(n:&Node)->bool{
        ["p","span","b","strong","i","em","u"].contains(&n.tag.as_str())
            &&n.children.iter().filter_map(Tree::element).all(inline)
    }
    fn prompt(n:&Node)->bool{
        !["img","svg","table","br"].contains(&n.tag.as_str())
            &&!["explicit-gap","page-break","anchored-figure","source-panel"].iter().any(|c|n.has_class(c))
            &&n.children.iter().filter_map(Tree::element).all(prompt)
    }
    static NOTE_PATTERN:std::sync::OnceLock<Regex>=std::sync::OnceLock::new();
    let pattern=NOTE_PATTERN.get_or_init(||Regex::new(r"^只(?:需|要)?(?:填(?:写)?|添(?:加)?|写(?:出)?)[\p{Han}0-9]+即可$").unwrap());
    let mut children=Vec::<Tree>::new();
    for child in std::mem::take(&mut root.children){
        let note=child.element().filter(|n|n.tag=="p"&&n.attrs.is_empty()&&inline(n)).is_some_and(|n|{
            let text=n.text();let text=text.trim();
            let inner=text.strip_prefix('（').and_then(|s|s.strip_suffix('）')).or_else(||text.strip_prefix('(').and_then(|s|s.strip_suffix(')')));
            inner.is_some_and(|s|s.chars().count()<=24&&pattern.is_match(s))
        });
        if note{
            let previous=children.iter().rposition(|c|!matches!(c,Tree::Text(t)if t.chars().all(whitespace)));
            if let Some(p)=previous.and_then(|i|children[i].element_mut()).filter(|p|p.tag=="p"&&p.attrs.is_empty()&&prompt(p)&&!p.text().trim().is_empty()){
                p.children.extend(child.element().unwrap().children.clone());continue;
            }
        }
        children.push(child);
    }
    root.children=children;
}
/// Bind a page's unique empty `.model-figure-slot` table cell to a unique
/// unattached ordinary `.figure-group` on the same classroom page (print copy only).
fn bind_page_figure_slots(root: &mut Node) {
    fn count_slots(node: &Node, in_table: bool, slots: &mut usize) {
        let in_table = in_table || node.tag == "table";
        if in_table
            && node.has_class("model-figure-slot")
            && node.text().trim().is_empty()
            && find(node, &|n| ["img", "svg"].contains(&n.tag.as_str())).is_none()
        {
            *slots += 1;
            return;
        }
        for child in node.children.iter().filter_map(Tree::element) {
            count_slots(child, in_table, slots);
        }
    }
    fn count_free_figures(node: &Node, protected: bool, figs: &mut usize) {
        let protected = protected
            || ["table", "math"].contains(&node.tag.as_str())
            || ["options", "graphic-options", "source-panel", "anchored-figure", "anchored-figure-panel"]
                .iter()
                .any(|c| node.has_class(c));
        if node.has_class("figure-group") {
            if !protected && !node.has_class("option-figure") && node.attr("data-print-role") != Some("option") {
                *figs += 1;
            }
            return;
        }
        for child in node.children.iter().filter_map(Tree::element) {
            count_free_figures(child, protected, figs);
        }
    }
    fn take_free_figure(node: &mut Node, protected: bool) -> Option<Node> {
        let protected = protected
            || ["table", "math"].contains(&node.tag.as_str())
            || ["options", "graphic-options", "source-panel", "anchored-figure", "anchored-figure-panel"]
                .iter()
                .any(|c| node.has_class(c));
        for i in 0..node.children.len() {
            let is_free = node.children[i].element().is_some_and(|el| {
                el.has_class("figure-group")
                    && !protected
                    && !el.has_class("option-figure")
                    && el.attr("data-print-role") != Some("option")
            });
            if is_free {
                if let Tree::Element(mut fig) = node.children.remove(i) {
                    fig.attrs.retain(|(k, _)| k != "style");
                    fig.set_attr("data-print-align", "center");
                    return Some(fig);
                }
            }
            if let Some(el) = node.children[i].element_mut()
                && let Some(found) = take_free_figure(el, protected)
            {
                return Some(found);
            }
        }
        None
    }
    fn replace_slot(node: &mut Node, in_table: bool, replacement: &mut Option<Node>) {
        let in_table = in_table || node.tag == "table";
        for i in 0..node.children.len() {
            let is_slot = in_table
                && node.children[i].element().is_some_and(|el| {
                    el.has_class("model-figure-slot")
                        && el.text().trim().is_empty()
                        && find(el, &|n| ["img", "svg"].contains(&n.tag.as_str())).is_none()
                });
            if is_slot {
                if let Some(fig) = replacement.take() {
                    node.children[i] = fig.into();
                } else if let Some(el) = node.children[i].element_mut() {
                    el.attrs.retain(|(k, _)| k != "style");
                }
                continue;
            }
            if let Some(el) = node.children[i].element_mut() {
                replace_slot(el, in_table, replacement);
            }
        }
    }
    let (mut slots, mut figs) = (0usize, 0usize);
    count_slots(root, false, &mut slots);
    if slots == 0 {
        return;
    }
    count_free_figures(root, false, &mut figs);
    let mut moved = if slots == 1 && figs == 1 {
        take_free_figure(root, false)
    } else {
        None
    };
    replace_slot(root, false, &mut moved);
}

pub fn join_print_pages(pages:&[Value])->Result<Vec<Value>,CoreError>{
    if pages.is_empty(){return Ok(vec![]);}
    let mut total=0usize;
    let mut figure_keys=HashSet::new();
    for page in pages{
        let html=page["html"].as_str().ok_or_else(||CoreError::InvalidInput("打印页HTML不是文字".into()))?;
        total=total.checked_add(html.len()).filter(|n|*n<=64*1024*1024).ok_or_else(||CoreError::InvalidInput("打印页累计超过64MiB预算".into()))?;
    }
    fn anchored(node:&Node,seen:&mut HashSet<(String,String)>){
        if node.has_class("figure-group")&&node.has_class("anchored-figure"){
            let image=find(node,&|n|n.tag=="img");let caption=find(node,&|n|n.has_class("figure-caption"));
            seen.insert((image.and_then(|n|n.attr("src")).unwrap_or("").into(),caption.map(Node::text).unwrap_or_default()));
        }
        for child in node.children.iter().filter_map(Tree::element){anchored(child,seen);}
    }
    let homepage=crate::export_tree::parse(pages[0]["html"].as_str().unwrap());
    if pages[0]["html"].as_str().unwrap().contains("anchored-figure"){anchored(&homepage,&mut figure_keys);}
    for page in &pages[1..]{let html=page["html"].as_str().unwrap();if html.contains("anchored-figure"){anchored(&crate::export_tree::parse(html),&mut figure_keys);}}
    let aliases=caption_aliases(pages,&homepage);
    let mut leads=HashSet::new();let mut previous_images=HashSet::new();let mut contexts=HashSet::new();let mut prior_signatures=Vec::new();let mut combined=vec![];
    let score=first_score(&homepage);
    let mut first=homepage.clone();
    let mut homepage=Some(homepage);
    strip_repeated_score(&mut first,score.as_deref());
    let initial = find(&first, &|n| n.tag == "p")
        .map(|p| canonical_children(&p.children, true))
        .unwrap_or_default();
    static JOIN_PATTERNS:std::sync::OnceLock<(Regex,Regex)>=std::sync::OnceLock::new();
    let (task,continuation)=JOIN_PATTERNS.get_or_init(||(Regex::new(r"^\s*(?:[（(]\s*\d+\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩])").unwrap(),Regex::new(r"^在(?:上一页的条件下|本题给定的条件下)[，：:]?").unwrap()));
    for (index,page) in pages.iter().enumerate(){
        let html=page["html"].as_str().unwrap();
        let mut root=homepage.take().unwrap_or_else(||crate::export_tree::parse(html));
        resolve_captions(&mut root,&aliases);
        if index>0 {strip_repeated_score(&mut root,score.as_deref());}
        let mut page_contexts = HashSet::new();
        root.children = std::mem::take(&mut root.children)
            .into_iter()
            .flat_map(|child| {
                context(
                    child,
                    &contexts,
                    &mut page_contexts,
                    &initial,
                    &prior_signatures,
                    index > 0,
                )
            })
            .collect();
        contexts.extend(page_contexts);
        collect_paragraph_signatures(&root, &mut prior_signatures);
        let mut page_images=HashSet::new();bare_images(&mut root,false,&previous_images,&mut page_images);previous_images.extend(page_images);
        let mut prefix=vec![];
        for (position,child) in root.children.iter().enumerate(){if matches!(child,Tree::Text(text) if text.chars().all(whitespace)){continue;}if child.element().is_some_and(|node|node.tag=="p"){prefix.push(position);}else{break;}}
        let mut repeated=index>0;let mut removed=HashSet::new();
        for (position,child_index) in prefix.iter().enumerate(){
            let first=root.children[*child_index].element_mut().unwrap();if task.is_match(&first.text())||prefix.len()>1&&position==prefix.len()-1{repeated=false;}
            if index>0{for child in &mut first.children{if let Tree::Text(text)=child{*text=continuation.replace(text,"").replace("在上一页所作的图形中","在图中").replace("上一页图","图");}}}
            let token=leading_key(first,score.as_deref());
            if repeated&&(first.text().chars().all(whitespace)||leads.contains(&token)){removed.insert(*child_index);}else{repeated=false;}
        }
        for child_index in &prefix {leads.insert(leading_key(root.children[*child_index].element().unwrap(),score.as_deref()));}
        root.children=std::mem::take(&mut root.children).into_iter().enumerate().filter_map(|(index,child)|if removed.contains(&index){None}else{Some(child)}).collect();
        figures(&mut root,&mut figure_keys);
        bind_page_figure_slots(&mut root);
        // A classroom page boundary is never a paper-layout constraint.
        // Explicit material/figure anchors and page breaks remain in the tree;
        // free diagrams and all subtasks are arranged by the common print rules.
        combined.extend(root.children);
    }
    let mut merged=node("root",&[],combined);
    join_reply_notes(&mut merged);
    Ok(vec![json!({"id":pages[0].get("id").cloned().unwrap_or_else(||json!("print")),"html":merged.serialize()})])
}

fn leading_key(p: &Node, score: Option<&str>) -> String {
    let mut root = node("root", &[], vec![p.clone().into()]);
    strip_repeated_score(&mut root, score);
    canonical_node(&root, true)
        .chars()
        .filter(|c| !whitespace(*c))
        .collect()
}

/// Read-only diagnostic for unmarked continuation-page repeats (inline prefix
/// repeats or repeated trailing lead-in sentences). Never mutates question text.
pub fn detect_unmarked_continuation_repeats(pages: &[Value]) -> Vec<Value> {
    fn normalize_prose(text: &str) -> String {
        text.chars()
            .filter(|c| !whitespace(*c))
            .map(|c| match c {
                '，' => ',',
                '。' | '．' => '.',
                '：' => ':',
                '；' => ';',
                '（' => '(',
                '）' => ')',
                _ => c,
            })
            .collect()
    }
    fn collect_paragraphs<'a>(node: &'a Node, marked: bool, out: &mut Vec<(&'a Node, bool)>) {
        let marked = marked
            || node.has_class("continuation-context")
            || node.has_class("continuation-summary");
        if node.tag == "p" {
            out.push((node, marked));
            return;
        }
        for child in node.children.iter().filter_map(Tree::element) {
            collect_paragraphs(child, marked, out);
        }
    }
    fn trailing_clause(norm: &str) -> Option<&str> {
        let trimmed = norm.trim();
        let split = trimmed
            .char_indices()
            .rev()
            .skip(1)
            .find_map(|(i, c)| matches!(c, '.' | ',' | ';').then_some(i + c.len_utf8()))?;
        let tail = &trimmed[split..];
        (tail.chars().count() >= 8).then_some(tail)
    }

    let mut warnings = Vec::new();
    let mut prior_full: Vec<String> = Vec::new();
    let mut prev_tail_clause: Option<String> = None;

    for (page_index, page) in pages.iter().enumerate() {
        let Some(html) = page["html"].as_str() else {
            continue;
        };
        let root = crate::export_tree::parse(html);
        let mut paragraphs = Vec::new();
        collect_paragraphs(&root, false, &mut paragraphs);

        if page_index > 0 {
            for (p_index, (p, marked)) in paragraphs.iter().enumerate() {
                if *marked || !dedup_safe(p) {
                    continue;
                }
                let raw = p.text();
                let norm = normalize_prose(&raw);
                if norm.is_empty() {
                    continue;
                }
                if let Some(prefix) = prior_full
                    .iter()
                    .find(|prev| prev.chars().count() >= 12 && norm.starts_with(prev.as_str()) && norm.len() > prev.len())
                {
                    let suffix = &norm[prefix.len()..];
                    let preview: String = suffix.chars().take(48).collect();
                    warnings.push(json!({
                        "kind": "unmarked-inline-prefix",
                        "page_index": page_index,
                        "page_id": page.get("id").cloned().unwrap_or(Value::Null),
                        "paragraph_index": p_index,
                        "matched_chars": prefix.chars().count(),
                        "suffix_preview": preview,
                    }));
                } else if p_index == 0
                    && let Some(tail) = prev_tail_clause.as_deref()
                    && norm == tail
                {
                    warnings.push(json!({
                        "kind": "unmarked-trailing-sentence-repeat",
                        "page_index": page_index,
                        "page_id": page.get("id").cloned().unwrap_or(Value::Null),
                        "paragraph_index": p_index,
                        "matched_text": raw.trim(),
                    }));
                }
            }
        }

        prev_tail_clause = paragraphs
            .last()
            .and_then(|(p, _)| trailing_clause(&normalize_prose(&p.text())).map(str::to_owned));
        for (p, marked) in paragraphs {
            if !marked && dedup_safe(p) {
                let norm = normalize_prose(&p.text());
                if norm.chars().count() >= 12 && !prior_full.contains(&norm) {
                    prior_full.push(norm);
                }
            }
        }
    }
    warnings
}

/// Read-only, non-blocking pre-print content anomaly diagnostic.
/// Reports remaining classroom navigation wording, standalone blank-only paragraphs,
/// unmarked continuation repeats, and obvious type/slot mismatches without ever
/// mutating source content or blocking export.
pub fn detect_print_content_anomalies(pages: &[Value], question_type: &str) -> Vec<Value> {
    static NAV_RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let nav_re = NAV_RE.get_or_init(|| {
        Regex::new(r"(?:进入选项页|选项页|本页图|接前页|见前页|如前页|承前页|根据前页|上一页|下一页|上页|下页|翻页|上一屏|下一屏)").unwrap()
    });
    fn has_blank_or_slot(node: &Node) -> bool {
        if node.has_class("blank")
            || node.has_class("answer-parentheses")
            || node.attr("data-math-role") == Some("blank")
        {
            return true;
        }
        node.children.iter().any(|c| match c {
            Tree::Text(t) => t.contains("___") || t.contains("＿＿＿"),
            Tree::Element(e) => has_blank_or_slot(e),
        })
    }
    fn has_image(node: &Node) -> bool {
        matches!(node.tag.as_str(), "img" | "svg")
            || node.children.iter().filter_map(Tree::element).any(has_image)
    }
    fn is_standalone_blank_paragraph(p: &Node) -> bool {
        if !has_blank_or_slot(p) || has_image(p) {
            return false;
        }
        fn non_blank_text(node: &Node, out: &mut String) {
            if node.has_class("blank")
                || node.has_class("answer-parentheses")
                || node.attr("data-math-role") == Some("blank")
            {
                return;
            }
            for c in &node.children {
                match c {
                    Tree::Text(t) => out.push_str(t),
                    Tree::Element(e) => non_blank_text(e, out),
                }
            }
        }
        let mut rest = String::new();
        non_blank_text(p, &mut rest);
        rest.chars().all(|c| {
            whitespace(c) || matches!(c, '.' | '。' | ',' | '，' | ';' | '；' | ':' | '：' | '_' | '＿')
        })
    }
    fn visit_paragraphs<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
        if node.tag == "p" {
            out.push(node);
            return;
        }
        for c in node.children.iter().filter_map(Tree::element) {
            visit_paragraphs(c, out);
        }
    }

    let mut warnings = detect_unmarked_continuation_repeats(pages);
    let joined = join_print_pages(pages).unwrap_or_else(|_| pages.to_vec());
    let mut joined_has_slot = false;
    let mut joined_has_image = false;
    for (page_index, page) in joined.iter().enumerate() {
        let Some(html) = page["html"].as_str() else {
            continue;
        };
        let root = crate::export_tree::parse(html);
        if has_blank_or_slot(&root) {
            joined_has_slot = true;
        }
        if has_image(&root) {
            joined_has_image = true;
        }
        let mut paragraphs = Vec::new();
        visit_paragraphs(&root, &mut paragraphs);
        for (p_index, p) in paragraphs.iter().enumerate() {
            let text = p.text();
            if let Some(found) = nav_re.find(&text) {
                warnings.push(json!({
                    "kind": "classroom-navigation-leak",
                    "page_index": page_index,
                    "paragraph_index": p_index,
                    "matched": found.as_str(),
                }));
            }
            if is_standalone_blank_paragraph(p) {
                warnings.push(json!({
                    "kind": "standalone-blank-paragraph",
                    "page_index": page_index,
                    "paragraph_index": p_index,
                }));
            }
        }
    }
    if question_type == "填空题" && !joined_has_slot && !joined_has_image {
        warnings.push(json!({
            "kind": "fill-question-without-blank-slot",
            "question_type": question_type,
        }));
    }
    warnings
}

fn score_pattern()->&'static Regex { static SCORE:std::sync::OnceLock<Regex>=std::sync::OnceLock::new();SCORE.get_or_init(||Regex::new(r"^\s*[（(](?:本题满分|本小题(?:满分)?)\s*\d+(?:\.\d+)?\s*分[）)]\s*").unwrap()) }
fn first_score(root:&Node)->Option<String>{
    let p=root.children.iter().find(|c|!matches!(c,Tree::Text(t)if t.trim().is_empty()))?.element().filter(|n|n.tag=="p")?;
    score_pattern().find(&p.text()).map(|m|m.as_str().chars().filter(|c|!whitespace(*c)).map(|c|match c{'（'=>'(', '）'=>')', _=>c}).collect())
}
fn strip_repeated_score(root:&mut Node,score:Option<&str>){
    let Some(score)=score else{return;};
    // Only the leading paragraph's identical whole-question score is a page
    // header. Different scores and scores inside subsequent tasks are content.
    let Some(index)=root.children.iter().position(|c|!matches!(c,Tree::Text(t)if t.trim().is_empty()))else{return;};
    let Some(p)=root.children[index].element_mut().filter(|n|n.tag=="p")else{return;};
    let text=p.text();let Some(found)=score_pattern().find(&text)else{return;};
    let key:String=found.as_str().chars().filter(|c|!whitespace(*c)).map(|c|match c{'（'=>'(', '）'=>')', _=>c}).collect();
    if key!=score{return;}
    fn cut(n:&mut Node,remaining:&mut usize){for c in &mut n.children{match c{Tree::Text(t)=>{let count=t.chars().count().min(*remaining);*t=t.chars().skip(count).collect();*remaining-=count;},Tree::Element(n)=>cut(n,remaining)}}}
    cut(p,&mut text[..found.end()].chars().count());
    if p.text().trim().is_empty(){root.children.remove(index);}
}
#[cfg(test)]mod tests{
    #[test]fn marked_continuations_match_unmarked_original_subquestion_context(){
        use serde_json::json;
        let setup="<span>(2)</span>已知<math><mi>x</mi><mo>=</mo><mn>2</mn></math>.";
        let pages=vec![json!({"id":"a","html":format!("<p>公共条件.</p><p>{setup}</p>")}),json!({"id":"b","html":format!("<p class=\"continuation-context\">公共条件.</p><p class=\"continuation-context\">{setup}</p><p>(3)新问题.</p>")})];
        let old=pages.clone();let out=super::join_print_pages(&pages).unwrap();let html=out[0]["html"].as_str().unwrap();
        assert_eq!(pages,old);assert_eq!(html.matches(setup).count(),1);assert!(html.contains("(3)新问题"));
        for second in [format!("<p>{setup}</p>"),format!("<p class=\"continuation-context\">{}</p>",setup.replace("<mn>2</mn>","<mn>3</mn>"))]{
            let result=super::join_print_pages(&[pages[0].clone(),json!({"html":second})]).unwrap();assert!(result[0]["html"].as_str().unwrap().contains(&second));
        }
    }
    #[test]fn short_reply_notes_continue_the_prompt_with_formatting_and_identity_preserved(){
        use serde_json::json;
        for note in ["（只添一种情况即可）","(只需填写1种情况即可)","（只写出一个条件即可）","（只填写<b>一种</b>情况即可）"]{
            let pages=vec![json!({"id":"unrelated-source","html":format!("<p>请添加一个条件，使结论成立.</p>\n<p>{note}</p>")})];
            let old=pages.clone();let out=super::join_print_pages(&pages).unwrap();
            assert_eq!(old,pages);assert_eq!(out[0]["id"],"unrelated-source");
            let html=out[0]["html"].as_str().unwrap();assert_eq!(html.matches("<p>").count(),1);assert!(!html.contains("<br"));
            assert!(html.contains(&format!("成立.{note}</p>")));
            assert_eq!(out,super::join_print_pages(&out).unwrap());
        }
    }
    #[test]fn print_content_anomalies_report_navigation_orphan_blanks_and_empty_fill_without_mutating(){
        use serde_json::json;
        let pages = vec![json!({
            "id": "p1",
            "html": "<p>先观察图形，再进入选项页.</p><p><span class=\"blank\"></span>.</p>"
        })];
        let before = pages.clone();
        let warnings = super::detect_print_content_anomalies(&pages, "解答题");
        assert_eq!(pages, before);
        assert!(warnings.iter().any(|w| w["kind"] == "classroom-navigation-leak"), "{warnings:?}");
        assert!(warnings.iter().any(|w| w["kind"] == "standalone-blank-paragraph"), "{warnings:?}");

        let empty_fill = vec![json!({"id": "p1", "html": "<p>完全平方公式的特征如下.</p>"})];
        let fill_warnings = super::detect_print_content_anomalies(&empty_fill, "填空题");
        assert!(fill_warnings.iter().any(|w| w["kind"] == "fill-question-without-blank-slot"), "{fill_warnings:?}");
        assert!(super::detect_print_content_anomalies(&empty_fill, "待判断").is_empty());
    }
    #[test]fn reply_notes_do_not_cross_structural_boundaries_or_consume_other_parentheses(){
        use serde_json::json;
        for html in [
            "<p>条件.</p><p>（提示：连接辅助线）</p>",
            "<p>条件.</p><p>（只填写AB＝CD即可）</p>",
            "<p>条件.</p><p>（只填写一种情况即可)</p>",
            "<p>条件.</p><p>（只填写<br>一种情况即可）</p>",
            "<p>条件.</p><p style=\"text-align:center\">（只填写一种情况即可）</p>",
            "<p style=\"break-after:page\">条件.</p><p>（只填写一种情况即可）</p>",
            "<p>条件.</p><div class=\"page-break\"></div><p>（只填写一种情况即可）</p>",
            "<p>条件.</p><p class=\"explicit-gap\"></p><p>（只填写一种情况即可）</p>",
            "<p>条件.<img src=\"/assets/a.png\"></p><p>（只填写一种情况即可）</p>",
            "<table><tr><td><p>条件.</p><p>（只填写一种情况即可）</p></td></tr></table>",
        ]{
            let out=super::join_print_pages(&[json!({"html":html})]).unwrap();
            assert_eq!(crate::export_tree::parse(out[0]["html"].as_str().unwrap()),crate::export_tree::parse(html),"{html}");
        }
    }
    #[test]fn missing_captions_alias_only_unambiguous_explicit_labels(){
        use serde_json::json;
        let group=|label:&str,extra:&str|format!("<div class=\"figure-group {extra}\"><img src=\"/assets/shared.png\">{}</div>",if label.is_empty(){String::new()}else{format!("<div class=\"figure-caption\">{label}</div>")});
        for labels in [["","图2"],["图2",""]]{
            let pages=labels.iter().enumerate().map(|(i,l)|json!({"id":i.to_string(),"html":format!("<p>（{}）条件.</p>{}",i+1,group(l,""))})).collect::<Vec<_>>();
            let out=super::join_print_pages(&pages).unwrap();let s=out[0]["html"].as_str().unwrap();assert_eq!(s.matches("<img").count(),1);assert_eq!(s.matches("图2").count(),1);
        }
        for (second,extra,count) in [("图3","",2),("","anchored-figure",2),("","",1)]{
            let out=super::join_print_pages(&[json!({"html":group("图2","")}),json!({"html":group(second,extra)})]).unwrap();assert_eq!(out[0]["html"].as_str().unwrap().matches("<img").count(),count);
        }
        let explicit=group("","").replace("class=\"figure-group ","data-print-repeat=\"true\" class=\"figure-group ");
        let out=super::join_print_pages(&[json!({"html":group("图2","")}),json!({"html":explicit})]).unwrap();assert_eq!(out[0]["html"].as_str().unwrap().matches("<img").count(),2);
    }
    #[test]fn score_headers_do_not_consume_explicit_gaps_or_scores_after_tables(){
        let mut root=crate::export_tree::parse("<p>（本小题12分）</p><p class=\"explicit-gap\"></p><p>(2)新条件.</p>");
        super::strip_repeated_score(&mut root,Some("(本小题12分)"));assert!(root.serialize().contains("class=\"explicit-gap\""));
        let source="<table><tr><td>材料</td></tr></table><p>（本小题12分）内部小问.</p>";
        let mut root=crate::export_tree::parse(source);super::strip_repeated_score(&mut root,Some("(本小题12分)"));assert_eq!(root.serialize(),source);
    }
    #[test]fn continuations_keep_subtasks_and_deduplicate_only_matching_context_and_figures(){
        let vectors:serde_json::Value=serde_json::from_str(include_str!("../../tests/fixtures/python-print-content.json")).unwrap();
        fn semantic(source:&str)->(String,Vec<String>){
            fn images(n:&crate::export_tree::Node,out:&mut Vec<String>){if n.tag=="img"{out.push(n.attr("src").unwrap_or("").into());}for child in n.children.iter().filter_map(crate::export_tree::Tree::element){images(child,out);}}
            fn prose(n:&crate::export_tree::Node)->String{if n.has_class("figure-group"){return String::new();}n.children.iter().map(|c|match c{crate::export_tree::Tree::Text(t)=>t.clone(),crate::export_tree::Tree::Element(n)=>prose(n)}).collect()}
            let root=crate::export_tree::parse(source);let mut pictures=vec![];images(&root,&mut pictures);(prose(&root),pictures)
        }
        for case in vectors["joined"].as_array().unwrap(){
            let actual=super::join_print_pages(case["pages"].as_array().unwrap()).unwrap();
            assert_eq!(actual[0]["id"],case["expected"][0]["id"]);
            assert_eq!(semantic(actual[0]["html"].as_str().unwrap()),semantic(case["expected"][0]["html"].as_str().unwrap()));
        }
    }

    #[test]
    fn model_figure_slot_binds_unique_same_page_figure_and_skips_ambiguous_pages() {
        use serde_json::json;
        let page = json!({
            "id": "p2",
            "html": "<div class=\"qtext\"><table><tr><td>模型构建</td><td><div class=\"model-figure-slot\" style=\"height:480px\"></div></td></tr></table></div><div class=\"figure-group\" style=\"left:100px;top:200px\"><img src=\"/assets/kite.svg\"></div>"
        });
        let out = super::join_print_pages(&[page]).unwrap();
        let html = out[0]["html"].as_str().unwrap();
        assert!(html.contains("<td") && html.contains("data-print-align=\"center\"") && html.contains("/assets/kite.svg"));
        assert!(!html.contains("model-figure-slot"));
        assert!(!html.contains("left:100px"));

        // Ambiguous: two free figures on the same page -> must keep original slot and figures untouched
        let ambig = json!({
            "id": "p2",
            "html": "<div class=\"qtext\"><table><tr><td>模型构建</td><td><div class=\"model-figure-slot\"></div></td></tr></table></div><div class=\"figure-group\"><img src=\"/assets/a.svg\"></div><div class=\"figure-group\"><img src=\"/assets/b.svg\"></div>"
        });
        let out_ambig = super::join_print_pages(&[ambig]).unwrap();
        let html_ambig = out_ambig[0]["html"].as_str().unwrap();
        assert!(html_ambig.contains("model-figure-slot"));
    }
}
