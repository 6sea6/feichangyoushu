//! Recognize sequential prose lists without treating computation grids as prose.
use crate::export_tree::{Node,Tree};

fn protected(n:&Node)->bool{
    ["options","graphic-options","calculation-items","calculation-space","calculation-prompt","source-panel","figure-group","figure-anchor","anchored-figure","anchored-figure-panel","explicit-gap","page-break","print-layout-right","print-layout-side"].iter().any(|c|n.has_class(c))
        || n.has_attr("data-answer-lines")
        || n.attr("data-print-columns").is_some_and(|v|v!="1")
        || n.attr("class").unwrap_or("").split_whitespace().any(|c|c.strip_prefix("cols").is_some_and(|v|v.parse::<u32>().is_ok_and(|v|v>1)))
        || n.attr("style").is_some_and(|s|s.split(';').filter_map(|d|d.split_once(':')).any(|(k,_)|!["font-style","font-weight","text-decoration","color"].contains(&k.trim().to_ascii_lowercase().as_str())))
}
fn prose(n:&Node)->bool{
    !protected(n)&&(["p","div","section","article","li","span","i","em","b","strong","u","small","sub","sup","br","math"].contains(&n.tag.as_str()))
        && (n.tag!="p"||!n.children.is_empty()&&(!n.text().trim().is_empty()||n.children.iter().filter_map(Tree::element).any(|n|n.tag=="math"||n.tag=="br"||n.has_class("blank")||n.has_class("answer-parentheses"))))
        && (n.tag=="math" || n.children.iter().filter_map(Tree::element).all(prose))
}
pub(super) fn ordinary_list(n:&Node)->bool{
    n.has_class("subitems")&&prose(n)
        &&n.children.iter().filter_map(Tree::element).any(|n|["p","div","section","article","li"].contains(&n.tag.as_str()))
}
fn label(text:&str)->bool{
    let text=text.trim_start();
    if text.starts_with(['①','②','③','④','⑤','⑥','⑦','⑧','⑨','⑩','⑪','⑫','⑬','⑭','⑮','⑯','⑰','⑱','⑲','⑳']){return true;}
    let Some(rest)=text.strip_prefix('(').or_else(||text.strip_prefix('（'))else{return false;};
    let rest=rest.trim_start();let digits=rest.chars().take_while(char::is_ascii_digit).count();
    (1..=3).contains(&digits)&&rest[digits..].trim_start().starts_with([')','）'])
}
fn paragraph(n:&Node)->bool{
    fn prefix(n:&Node,out:&mut String)->bool{
        for c in &n.children{match c{
            Tree::Text(t)=>out.extend(t.chars().take(16-out.chars().count().min(16))),
            Tree::Element(c) if ["span","b","strong","i","em","u","small"].contains(&c.tag.as_str())=>if !prefix(c,out){return false;},
            _=>return false,
        }if out.chars().count()>=16{return false;}}
        true
    }
    let mut text=String::new();prefix(n,&mut text);label(&text)
}
pub(super) fn starts(n:&Node)->bool{
    if n.tag=="p"{return paragraph(n);}
    // Keep a plain outer reading wrapper intact as well: an extra section/div
    // around the same list must not hide its first labelled paragraph.
    if !["div","section","article"].contains(&n.tag.as_str())||!prose(n){return false;}
    fn first(n:&Node)->Option<&Node>{
        if n.tag=="p"||n.tag=="li"{return Some(n);}
        for c in &n.children{match c{Tree::Text(t) if !t.trim().is_empty()=>return None,Tree::Element(c)=>return first(c),_=>{}}}
        None
    }
    first(n).is_some_and(paragraph)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn only_textual_complete_labels_start_subquestions(){
        for label in ["（1）","( 23 )","③","⑳"]{
            let tree=crate::export_tree::parse(&format!("<p><strong><span>{label}</span></strong><math><mi>x</mi></math></p>"));assert!(starts(tree.children[0].element().unwrap()),"{label}");
            let tree=crate::export_tree::parse(&format!("<section><div class=\"subitems\"><p><span>{label}</span>说明理由.</p></div></section>"));assert!(starts(tree.children[0].element().unwrap()),"wrapped {label}");
        }
        for body in ["<p>(2,3)是坐标.</p>","<p>（1＋2）是表达式.</p>","<p><math><mo>(</mo><mn>1</mn><mo>)</mo></math>是数学表达式.</p>","<div class=\"subitems\"><span>保留引言</span><p>(1)问题.</p></div>"]{
            let tree=crate::export_tree::parse(body);assert!(!starts(tree.children[0].element().unwrap()),"{body}");
        }
    }
}
