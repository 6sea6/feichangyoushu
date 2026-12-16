//! Export-only normalization. Stored question HTML and managed assets stay immutable.
use crate::CoreError;
use serde_json::Value;
use crate::export_tree::{Node,Tree};
use regex::Regex;
#[path="print_content/options.rs"]mod options;
#[path="print_content/page_references.rs"]mod page_references;
#[path="print_content/join.rs"]mod join;
pub use join::{detect_print_content_anomalies,detect_unmarked_continuation_repeats,join_print_pages};
#[path="print_content/selection.rs"]mod selection;
#[path="print_content/figure_reuse.rs"]mod figure_reuse;
#[path="print_content/instance_hints.rs"]mod instance_hints;
pub(crate) use figure_reuse::effective_spec as effective_figure_spec;
pub use selection::selected_print_pages;
#[path="print_content/prepare.rs"]mod prepare;
#[path="print_content/source_number.rs"]mod source_number;
#[path="print_content/annotations.rs"]pub(crate) mod annotations;
#[path="print_content/figure_captions.rs"]pub(crate) mod figure_captions;
pub use prepare::{prepare_print_questions,prepare_print_questions_in,prepare_print_questions_for_edition,prepare_print_questions_cancellable,prepare_print_questions_with_progress,PreparedPrint};
/// The classroom exporter shares only explicit A-D grouping, never print sizing.
pub fn group_explicit_options(root:&mut Node){options::group_explicit(root);}

pub(crate) fn whitespace(character:char)->bool{character.is_whitespace()||matches!(character,'\u{1c}'..='\u{1f}')}
pub(crate) fn node(tag:&str,attrs:&[(&str,&str)],children:Vec<Tree>)->Node{Node{tag:tag.into(),attrs:attrs.iter().map(|(key,value)|(key.to_string(),Some(value.to_string()))).collect(),children}}
fn decimal(value:f64)->String{let text=format!("{value:.2}");text.trim_end_matches('0').trim_end_matches('.').into()}
fn clean(source:Tree,in_math:bool)->Vec<Tree> {
    let Tree::Element(mut current)=source else{
        let text=source.text();if in_math{return vec![Tree::Text(text)];}
        static BLANK_PATTERN:std::sync::OnceLock<Regex>=std::sync::OnceLock::new();
        let pattern=BLANK_PATTERN.get_or_init(||Regex::new(r"[_＿]{3,}").unwrap());let mut result=vec![];let mut start=0;
        for found in pattern.find_iter(&text){result.push(Tree::Text(text[start..found.start()].into()));let width=decimal((found.as_str().chars().count()as f64*1.85).max(16.));result.push(node("span",&[("class","blank"),("data-blank-width-mm",&width)],vec![]).into());start=found.end();}
        result.push(Tree::Text(text[start..].into()));return result;
    };
    if ["slide-head","slide-title","lesson-label","page-number","continuation-label"].iter().any(|class|current.has_class(class)){return vec![];}
    let blank=current.has_class("blank")||current.attr("data-math-role")==Some("blank");
    if !in_math&&blank{if !current.has_attr("data-blank-width-mm"){current.set_attr("data-blank-width-mm",decimal((current.text().chars().filter(|character|!whitespace(*character)).count()as f64*1.85).max(16.)));}current.children.clear();return vec![current.into()];}
    let in_math=in_math||current.tag=="math";
    current.children=std::mem::take(&mut current.children).into_iter().flat_map(|child|clean(child,in_math)).collect();
    if current.tag=="mtext"&&!current.text().is_empty()&&current.text().chars().all(whitespace){let width=current.text().chars().map(|character|if character=='\u{3000}'{1.}else{0.25}).sum();return vec![node("mspace",&[("width",&format!("{}em",decimal(width)))],vec![]).into()];}
    if in_math&&blank{return vec![node("mspace",&[("width",current.attr("width").unwrap_or("2em"))],vec![]).into()];}
    if current.tag=="mi"&&matches!(current.attr("data-math-role"),Some("variable"|"identifier")){current.set_attr("mathvariant","italic");}
    if current.tag=="mo"{for child in &mut current.children{if let Tree::Text(text)=child{*text=text.chars().map(|character|match character{'＋'=>'+','－'=>'−','＝'=>'=',_=>character}).collect();}}}
    // Classroom widths and continuation containers are presentation only.
    // Print layout must see one continuous question, including every subtask.
    if !current.has_class("continuation-summary") && ["qtext","source-page","editable-transcription","layout-scheme3-details","print-reading-segment"].iter().any(|class|current.has_class(class)){current.children}else{vec![current.into()]}
}
fn first_paragraph(root:&mut Node)->Option<&mut Node>{if root.tag=="p"{return Some(root);}for child in root.children.iter_mut().filter_map(Tree::element_mut){if let Some(found)=first_paragraph(child){return Some(found);}}None}
fn cut_text(root:&mut Node,remaining:&mut usize){for child in &mut root.children{match child{Tree::Text(text)=>{let remove=(*remaining).min(text.chars().count());*text=text.chars().skip(remove).collect();*remaining-=remove;},Tree::Element(node)=>cut_text(node,remaining)}}}
fn leading_score_bytes(text: &str) -> usize {
    static PATTERN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let pattern = PATTERN.get_or_init(|| Regex::new(
        r"^\s*(?:[（(]\s*(?:(?:本题|本小题)(?:满分)?\s*)?\d+(?:\.\d+)?\s*分\s*[）)]|(?:本题|本小题)(?:满分)?\s*\d+(?:\.\d+)?\s*分[，,:：]?)\s*"
    ).unwrap());
    let mut bytes = 0;
    while let Some(found) = pattern.find(&text[bytes..]) {
        bytes += found.end();
    }
    bytes
}

fn remove_leading_score(root: &mut Node) {
    if let Some(p) = first_paragraph(root) {
        let text = p.text();
        let bytes = leading_score_bytes(&text);
        if bytes > 0 {
            cut_text(p, &mut text[..bytes].chars().count());
        }
    }
}

fn normalize_print_html_inner(
    markup: &str,
    score: Option<&Value>,
    group_exercises: bool,
) -> Result<String, CoreError> {
    if markup.len() > 16 * 1024 * 1024 {
        return Err(CoreError::InvalidInput("打印正文超过输入预算".into()));
    }
    let normalized = crate::prose::normalize_html(markup);
    let markup = normalized.html.as_str();
    let mut root = crate::export_tree::parse(markup);
    crate::export_tree::normalize_sentence_periods(&mut root);
    root.children = std::mem::take(&mut root.children)
        .into_iter()
        .flat_map(|child| clean(child, false))
        .collect();
    page_references::normalize(&mut root);
    if group_exercises {
        crate::print_rules::calculation_layout::normalize_numbered_exercises(&mut root);
    }
    if score.is_some() {
        remove_leading_score(&mut root);
    }
    options::group_inline(&mut root);
    options::group_explicit(&mut root);
    options::group_graphics(&mut root);
    fn roles(root: &mut Node) {
        if root.has_class("figure-group") && !root.has_attr("data-print-role") {
            root.set_attr(
                "data-print-role",
                if root.has_class("option-figure") {
                    "option"
                } else {
                    "diagram"
                },
            );
        }
        for child in root.children.iter_mut().filter_map(Tree::element_mut) {
            roles(child);
        }
    }
    roles(&mut root);
    Ok(root.serialize())
}

pub(crate) fn normalize_print_html_page(
    markup: &str,
    score: Option<&Value>,
) -> Result<String, CoreError> {
    normalize_print_html_inner(markup, score, false)
}

pub fn normalize_print_html(markup: &str, score: Option<&Value>) -> Result<String, CoreError> {
    normalize_print_html_inner(markup, score, true)
}
#[cfg(test)]mod tests {
    #[test]
    fn print_normalization_matches_fixed_legacy_semantics() {
        let vectors:serde_json::Value=serde_json::from_str(include_str!("../tests/fixtures/python-print-content.json")).unwrap();
        for case in vectors["normalization"].as_array().unwrap(){let actual=super::normalize_print_html(case["source"].as_str().unwrap(),case.get("score").filter(|value|!value.is_null())).unwrap();assert_eq!(actual,case["expected"].as_str().unwrap().replace('。',"."),"{}",case["source"]);}
    }
}
