use crate::CoreError;
use serde_json::{Value,json};
use crate::export_tree::{Node,Tree};
use super::{node,whitespace};
use regex::Regex;
use std::collections::HashSet;

fn context(source:Tree,seen:&mut HashSet<String>,lead:&str,continuation:bool)->Vec<Tree>{
    let Tree::Element(mut current)=source else{return vec![source];};
    if current.has_class("continuation-context") {
        let content=current.children.iter().map(Tree::serialize).collect::<String>();
        if continuation&&!content.is_empty()&&lead.starts_with(&content)||!seen.insert(current.serialize()){return vec![];}
    }
    let old=std::mem::take(&mut current.children);current.children=old.iter().cloned().flat_map(|child|context(child,seen,lead,continuation)).collect();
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
            if seen.contains(&key)&&group.attr("data-print-repeat")!=Some("true")&&!group.has_class("anchored-figure"){continue;}seen.insert(key);
        }
        if let Some(child)=child.element_mut(){figures(child,seen);}children.push(child);
    }
    current.children=children;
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
    for page in pages{let html=page["html"].as_str().unwrap();if html.contains("anchored-figure"){anchored(&crate::export_tree::parse(html),&mut figure_keys);}}
    let mut leads=HashSet::new();let mut previous_images=HashSet::new();let mut contexts=HashSet::new();let mut combined=vec![];
    let first=crate::export_tree::parse(pages[0]["html"].as_str().unwrap());
    let initial=find(&first,&|n|n.tag=="p").map(|p|p.children.iter().map(Tree::serialize).collect::<String>()).unwrap_or_default();
    let task=Regex::new(r"^\s*(?:[（(]\s*\d+\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩])").unwrap();let continuation=Regex::new(r"^在(?:上一页的条件下|本题给定的条件下)[，：:]?").unwrap();
    for (index,page) in pages.iter().enumerate(){
        let html=page["html"].as_str().unwrap();
        let mut root=crate::export_tree::parse(html);root.children=std::mem::take(&mut root.children).into_iter().flat_map(|child|context(child,&mut contexts,&initial,index>0)).collect();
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
        figures(&mut root,&mut figure_keys);
        if pages.len()>1 {
            combined.push(node("div",&[("class","print-reading-segment")],root.children).into());
        } else { combined.extend(root.children); }
    }
    let merged=node("root",&[],combined);
    Ok(vec![json!({"id":pages[0].get("id").cloned().unwrap_or_else(||json!("print")),"html":merged.serialize()})])
}
#[cfg(test)]mod tests{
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
}
