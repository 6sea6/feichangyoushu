//! Figure insertion points are authored into the sole semantic HTML body.
use crate::{CoreError, export_tree::{Node, Tree}};
use serde_json::Value;
use std::collections::HashSet;

fn invalid(message: impl Into<String>) -> CoreError { CoreError::InvalidInput(message.into()) }

pub fn references(root: &Node) -> Result<Vec<String>, CoreError> {
    fn visit(node: &Node, output: &mut Vec<String>, inline:bool) -> Result<(), CoreError> {
        if node.has_class("figure-anchor") {
            if inline || node.tag!="div" || node.children.iter().any(|c|!matches!(c,Tree::Text(t) if t.trim().is_empty())) {
                return Err(invalid("题图插入标记须为独立的空div，不包含正文或图片"));
            }
            let id=node.attr("data-figure-id").filter(|id|!id.is_empty()).ok_or_else(||invalid("题图插入标记缺少实例ID"))?;
            if output.iter().any(|old|old==id) { return Err(invalid("同一题图实例的插入标记重复")); }
            output.push(id.into());
        }
        for child in node.children.iter().filter_map(Tree::element) { visit(child,output,inline||["p","span","math"].contains(&node.tag.as_str()))?; }
        Ok(())
    }
    let mut output=vec![];visit(root,&mut output,false)?;Ok(output)
}

pub fn validate_page(page: &Value) -> Result<(), CoreError> {
    let tree=crate::export_tree::parse(page["html"].as_str().unwrap_or(""));
    let ids=references(&tree)?;
    if ids.is_empty() { return Ok(()); }
    if page["layout"]=="authored" { return Err(invalid("确认版正文直接保存图片及anchored-figure结构，不使用空题图插入标记")); }
    let declared=page["figures"].as_array().into_iter().flatten().filter_map(|f|f["id"].as_str()).collect::<HashSet<_>>();
    if ids.iter().any(|id|!declared.contains(id.as_str())) { return Err(invalid("题图插入标记须引用本页已声明的图形实例")); }
    Ok(())
}

pub fn figure(figure: &Value, option: bool) -> Result<Node, CoreError> {
    let mut group=Node::new("div");
    group.set_attr("class",if option{"figure-group option-figure"}else{"figure-group"});
    group.set_attr("data-figure-id",figure["id"].as_str().ok_or_else(||invalid("题图实例缺少ID"))?);
    let mut image=Node::new("img");
    image.set_attr("src",figure["src"].as_str().ok_or_else(||invalid("题图缺少素材引用"))?);
    image.set_attr("alt",figure["alt"].as_str().unwrap_or(""));group.children.push(image.into());
    if let Some(label)=figure["label"].as_str().filter(|label|!label.is_empty()) {
        let mut caption=Node::new("div");caption.set_attr("class","figure-caption");caption.children.push(Tree::Text(label.into()));group.children.push(caption.into());
    }
    Ok(group)
}

pub fn resolve(root: &mut Node, figures: &mut Vec<Node>) -> Result<(), CoreError> {
    // Validate before consuming any figure, so malformed data never silently
    // becomes an empty slot. Each explicit occurrence is intentional.
    references(root)?;
    fn visit(node:&mut Node,figures:&mut Vec<Node>)->Result<(),CoreError>{
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            if child.has_class("figure-anchor") {
                let id=child.attr("data-figure-id").unwrap_or("");
                let index=figures.iter().position(|f|f.attr("data-figure-id")==Some(id)).ok_or_else(||invalid(format!("题图插入标记无法解析：{id}")))?;
                let mut figure=figures.remove(index);
                figure.set_attr("class",format!("{} anchored-figure",figure.attr("class").unwrap_or("figure-group")));
                figure.set_attr("data-print-repeat","true");
                *child=figure;
            } else { visit(child,figures)?; }
        }
        Ok(())
    }
    visit(root,figures)
}
