//! Choice prose conventions and deterministic repair at the content boundary.
use crate::export_tree::{self, Node, Tree};
use serde_json::Value;

fn protected(n:&Node)->bool {
    ["math","svg","table","pre","code","img"].contains(&n.tag.as_str())
        || ["figure-group","figure-caption","source-panel","option-label","graphic-options"].iter().any(|c|n.has_class(c))
}
fn collect(n:&Node,path:&mut Vec<usize>,stems:&mut Vec<Vec<usize>>,options:&mut Vec<Vec<usize>>) {
    if protected(n){return;}
    if n.has_class("option"){options.push(path.clone());return;}
    if n.tag=="p"{stems.push(path.clone());return;}
    for (i,t) in n.children.iter().enumerate(){if let Some(child)=t.element(){path.push(i);collect(child,path,stems,options);path.pop();}}
}
fn get<'a>(n:&'a Node,path:&[usize])->&'a Node {if let Some((i,rest))=path.split_first(){get(n.children[*i].element().unwrap(),rest)}else{n}}
fn get_mut<'a>(n:&'a mut Node,path:&[usize])->&'a mut Node {if let Some((i,rest))=path.split_first(){get_mut(n.children[*i].element_mut().unwrap(),rest)}else{n}}
fn trim_end(n:&mut Node)->bool {
    if protected(n){return false;}
    for i in (0..n.children.len()).rev() {
        match &mut n.children[i] {
            Tree::Text(text)=>{
                let end=text.trim_end();if end.is_empty(){continue;}
                if end.ends_with(['。','．'])||end.ends_with('.')&&!end.ends_with("..") {
                    *text=end[..end.len()-end.chars().last().unwrap().len_utf8()].to_owned();return true;
                }
                return false;
            }
            Tree::Element(child)=>{
                if child.tag=="math"&&[".","。","．"].contains(&child.text().trim()) {n.children.remove(i);return true;}
                if child.text().trim().is_empty(){continue;}
                return trim_end(child);
            }
        }
    }
    false
}
/// Trim only the final stem and each option, preserving internal prose periods,
/// decimal points, ellipses, mathematical content and labels such as A.
pub fn normalize_print(root:&mut Node) {
    let(mut stems,mut options)=(vec![],vec![]);collect(root,&mut vec![],&mut stems,&mut options);
    fn option_start(n:&Node,path:&mut Vec<usize>)->Option<Vec<usize>>{
        if ["options","graphic-options","option","option-figure"].iter().any(|class|n.has_class(class)){return Some(path.clone());}
        if protected(n){return None;}
        for (i,child) in n.children.iter().enumerate(){if let Some(child)=child.element(){path.push(i);let found=option_start(child,path);path.pop();if found.is_some(){return found;}}}None
    }
    let boundary=option_start(root,&mut vec![]);
    let eligible=stems.iter().filter(|p|boundary.as_ref().is_none_or(|end|p.as_slice()<end.as_slice())).collect::<Vec<_>>();
    // A trailing source label or explanation is not the question prompt.
    // Prefer its declared terminal answer slot before the first option group.
    let prompt=eligible.iter().rev().find_map(|path|{
        let mut probe=get(root,path).clone();trim_end(&mut probe);align_terminal_answer(&mut probe).then_some(*path)
    }).or_else(||eligible.last().copied());
    if let Some(path)=prompt{let stem=get_mut(root,path);trim_end(stem);align_terminal_answer(stem);}
    for path in options{trim_end(get_mut(root,&path));}
}
fn align_terminal_answer(stem:&mut Node)->bool{
    let Some(last)=stem.children.iter().rposition(|t|!t.text().trim().is_empty())else{return false};
    let Some(node)=stem.children[last].element_mut()else{return false};
    let aligned=if node.has_class("answer-parentheses"){
        if !node.has_class("choice-answer-right"){node.set_attr("class",format!("{} choice-answer-right",node.attr("class").unwrap_or("")));}
        // A common tab stop aligns advances, not ink. Fullwidth CJK fences have
        // different side bearings; use one print face/glyph pair for this field.
        // Its saved inner width remains independent of these visible fences.
        node.children=vec![Tree::Text("(　　)".into())];true
    }else{!protected(node)&&align_terminal_answer(node)};
    // Ignore source indentation after the terminal field in the export copy.
    if aligned{stem.children.truncate(last+1);}
    aligned
}
fn slots(n:&Node,path:&mut Vec<usize>,out:&mut Vec<Vec<usize>>) {
    if n.has_class("answer-parentheses"){out.push(path.clone());return;}
    if ["math","svg"].contains(&n.tag.as_str()){return;}
    for(i,t)in n.children.iter().enumerate(){if let Some(child)=t.element(){path.push(i);slots(child,path,out);path.pop();}}
}
fn label(n:&Node)->String {
    if n.has_class("option-label"){return n.text().trim().trim_end_matches(['.','．','、',':','：']).into();}
    n.children.iter().filter_map(Tree::element).map(label).find(|s|!s.is_empty()).unwrap_or_default()
}
fn option_content(n:&Node)->String {
    if n.has_class("option-label")||n.has_class("answer-parentheses"){return String::new();}
    n.children.iter().map(|t|match t{Tree::Text(s)=>s.clone(),Tree::Element(child)=>option_content(child)}).collect()
}
/// Source transcription repair only. A unique declared answer slot attached to
/// the final member of a complete A-D group belongs to the preceding prompt.
/// Ambiguous structures remain unchanged for author review.
pub fn repair_source(source:&str)->(String,bool) {
    let normalized=crate::answer_slots::normalize_html(source);
    let mut root=export_tree::parse(&normalized.html);
    let(mut stems,mut options,mut found)=(vec![],vec![],vec![]);
    collect(&root,&mut vec![],&mut stems,&mut options);slots(&root,&mut vec![],&mut found);
    if options.len()!=4||found.len()!=1||options.iter().map(|p|label(get(&root,p))).ne(["A","B","C","D"].map(String::from)) {return(source.into(),false);}
    let slot_path=&found[0];let last=&options[3];
    if !slot_path.starts_with(last){return(source.into(),false);}
    let Some(stem)=stems.iter().rev().find(|p|p.as_slice()<options[0].as_slice())else{return(source.into(),false)};
    let option=get(&root,last);let slot=get(&root,slot_path);
    let text=option.text();let tail=text.trim_end().trim_end_matches(['.','。','．']).trim_end();
    if !tail.ends_with(&slot.text()) || option_content(option).trim().is_empty(){return(source.into(),false);}
    let (index,parent)=slot_path.split_last().unwrap();let moved=get_mut(&mut root,parent).children.remove(*index);
    get_mut(&mut root,stem).children.push(moved);
    (root.serialize(),true)
}
/// Preserve source evidence, geometry, review flags and the existing route.
pub fn repair_record(question:&mut Value) {
    if crate::export_input::question_type(question)!="选择题" {return;}
    for field in ["pages","course_layout"] {
        if let Some(pages)=question.get_mut(field).and_then(Value::as_array_mut) {
            for page in pages {if let Some(html)=page.get_mut("html") {if let Some(source)=html.as_str(){let(repaired,changed)=repair_source(source);if changed{*html=repaired.into();}}}}
        }
    }
    for field in ["stem_html"] {if let Some(source)=question[field].as_str(){let(html,changed)=repair_source(source);if changed{question[field]=html.into();}}}
    if let Some(html)=question.get_mut("print_layout").and_then(|v|v.get_mut("html")){if let Some(source)=html.as_str(){let(repaired,changed)=repair_source(source);if changed{*html=repaired.into();}}}
}
