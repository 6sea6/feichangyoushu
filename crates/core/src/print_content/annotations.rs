//! Verified class-only maintenance; never accepts replacement mathematical text.
use crate::{CoreError,export_tree::{Node,Tree}};
use serde_json::{Map,Value};

const MARKERS:[&str;2]=["continuation-context","continuation-summary"];
fn strip(n:&mut Node){
    if let Some(classes)=n.attr("class"){
        let classes=classes.split_whitespace().filter(|c|!MARKERS.contains(c)).collect::<Vec<_>>().join(" ");
        if classes.is_empty(){n.attrs.retain(|(k,_)|k!="class");}else{n.set_attr("class",classes);}
    }
    for c in n.children.iter_mut().filter_map(Tree::element_mut){strip(c);}
}
fn media(n:&Node)->bool{["img","svg","table"].contains(&n.tag.as_str())||n.children.iter().filter_map(Tree::element).any(media)}
pub(super) fn text_only(n:&Node)->bool{!media(n)}
fn safe(n:&Node,first:bool)->bool{
    !(n.has_class("continuation-summary")&&(first||media(n))) && n.children.iter().filter_map(Tree::element).all(|c|safe(c,first))
}
pub(crate) fn apply(record:&mut Value,changes:&Map<String,Value>)->Result<(),CoreError>{
    let invalid=||CoreError::InvalidInput("续页维护仅允许添加正文重复标记，不能改写正文、图表、位置或页面身份".into());
    if changes.len()!=1{return Err(invalid());}
    let previous=record["pages"].as_array().ok_or_else(invalid)?.clone();
    let pages=changes.get("pages").and_then(Value::as_array).ok_or_else(invalid)?;
    if pages.len()!=previous.len(){return Err(invalid());}
    let old_stem=record["stem_html"].as_str().ok_or_else(invalid)?.to_owned();
    let(mut stem,mut at)=(String::new(),0);
    for(i,(old,new))in previous.iter().zip(pages).enumerate(){
        let mut expected=old.clone();expected["html"]=new["html"].clone();if &expected!=new{return Err(invalid());}
        let a=old["html"].as_str().ok_or_else(invalid)?;let b=new["html"].as_str().ok_or_else(invalid)?;
        let(mut left,mut right)=(crate::export_tree::parse(a),crate::export_tree::parse(b));
        if !safe(&right,i==0){return Err(invalid());}
        strip(&mut left);strip(&mut right);if left!=right{return Err(invalid());}
        let pos=old_stem[at..].find(a).ok_or_else(invalid)?+at;
        stem.push_str(&old_stem[at..pos]);stem.push_str(b);at=pos+a.len();
        // Keep the retained authored representation aligned, preserving every
        // placement declaration. Original source_pages and package baselines stay.
        if let Some(layouts)=record["course_layout"].as_array_mut(){for layout in layouts{
            if layout["id"]==old["id"] && layout["html"]==old["html"]{layout["html"]=new["html"].clone();}
        }}
    }
    stem.push_str(&old_stem[at..]);record["stem_html"]=stem.into();record["pages"]=Value::Array(pages.clone());Ok(())
}
