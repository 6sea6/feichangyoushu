use crate::CoreError;
use serde_json::{Value,json};
use crate::export_tree::{Node,Tree};
use super::{node,whitespace};
use regex::Regex;
use std::collections::HashSet;

fn context(source:Tree,seen:&mut HashSet<String>)->Vec<Tree>{
    let Tree::Element(mut current)=source else{return vec![source];};
    if current.has_class("continuation-context")&&!seen.insert(current.serialize()){return vec![];}
    let old=std::mem::take(&mut current.children);current.children=old.iter().cloned().flat_map(|child|context(child,seen)).collect();
    if old!=current.children&&["p","div"].contains(&current.tag.as_str())&&current.children.iter().all(|child|matches!(child,Tree::Text(text) if text.chars().all(whitespace))){vec![]}else{vec![current.into()]}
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
            if seen.contains(&key)&&group.attr("data-print-repeat")!=Some("true"){continue;}seen.insert(key);
        }
        if let Some(child)=child.element_mut(){figures(child,seen);}children.push(child);
    }
    current.children=children;
}
fn relocate(current:&mut Node,fixed:bool,diagrams:&mut Vec<Tree>){
    let fixed=fixed||current.has_class("options")||current.has_class("print-layout-right");let mut children=vec![];
    for mut child in std::mem::take(&mut current.children){if child.has_class("figure-group")&&!fixed{diagrams.push(child);}else{if let Some(child)=child.element_mut(){relocate(child,fixed,diagrams);}children.push(child);}}
    current.children=children;
}
pub fn join_print_pages(pages:&[Value])->Result<Vec<Value>,CoreError>{
    if pages.is_empty(){return Ok(vec![]);}
    let mut leads=HashSet::new();let mut figure_keys=HashSet::new();let mut previous_images=HashSet::new();let mut contexts=HashSet::new();let mut combined=vec![];let mut bytes=0usize;
    let task=Regex::new(r"^\s*(?:[（(]\s*\d+\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩])").unwrap();let continuation=Regex::new(r"^在(?:上一页的条件下|本题给定的条件下)[，：:]?").unwrap();
    for (index,page) in pages.iter().enumerate(){
        let html=page["html"].as_str().ok_or_else(||CoreError::InvalidInput("打印页HTML不是文字".into()))?;bytes=bytes.checked_add(html.len()).ok_or_else(||CoreError::InvalidInput("打印页输入过大".into()))?;if bytes>64*1024*1024{return Err(CoreError::InvalidInput("打印页累计超过64MiB预算".into()));}
        let mut root=crate::export_tree::parse(html);root.children=std::mem::take(&mut root.children).into_iter().flat_map(|child|context(child,&mut contexts)).collect();
        let mut page_images=HashSet::new();bare_images(&mut root,false,&previous_images,&mut page_images);previous_images.extend(page_images);
        let mut prefix=vec![];
        for (position,child) in root.children.iter().enumerate(){if matches!(child,Tree::Text(text) if text.chars().all(whitespace)){continue;}if child.element().is_some_and(|node|node.tag=="p"){prefix.push(position);}else{break;}}
        let mut repeated=index>0;let mut removed=HashSet::new();
        for (position,child_index) in prefix.iter().enumerate(){
            let first=root.children[*child_index].element_mut().unwrap();if task.is_match(&first.text())||prefix.len()>1&&position==prefix.len()-1{repeated=false;}
            if index>0{for child in &mut first.children{if let Tree::Text(text)=child{*text=continuation.replace(text,"").replace("在上一页所作的图形中","在图中").replace("上一页图","图");}}}
            let token=first.serialize().chars().filter(|character|!whitespace(*character)).collect::<String>();
            if repeated&&(first.text().chars().all(whitespace)||leads.contains(&token)){removed.insert(*child_index);}else{repeated=false;}
        }
        for child_index in &prefix {leads.insert(root.children[*child_index].serialize().chars().filter(|character|!whitespace(*character)).collect::<String>());}
        root.children=std::mem::take(&mut root.children).into_iter().enumerate().filter_map(|(index,child)|if removed.contains(&index){None}else{Some(child)}).collect();
        figures(&mut root,&mut figure_keys);combined.extend(root.children);
    }
    let mut merged=node("root",&[],combined);let mut diagrams=vec![];relocate(&mut merged,false,&mut diagrams);if !diagrams.is_empty(){merged.children.push(node("div",&[("class","print-figures")],diagrams).into());}
    Ok(vec![json!({"id":pages[0].get("id").cloned().unwrap_or_else(||json!("print")),"html":merged.serialize()})])
}
#[cfg(test)]mod tests{
    #[test]fn continuations_keep_subtasks_and_deduplicate_only_matching_context_and_figures(){
        let vectors:serde_json::Value=serde_json::from_str(include_str!("../../tests/fixtures/python-print-content.json")).unwrap();
        for case in vectors["joined"].as_array().unwrap(){assert_eq!(serde_json::to_value(super::join_print_pages(case["pages"].as_array().unwrap()).unwrap()).unwrap(),case["expected"]);}
    }
}
