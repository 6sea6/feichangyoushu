//! Explicitly reviewed captions; mathematical prose, pixels and placement stay.
use crate::{CoreError,export_tree::{Node,Tree}};
use serde_json::{Map,Value};
use std::collections::{HashMap,HashSet};
fn invalid()->CoreError{CoreError::InvalidInput("图注维护只接受明确实例、原素材和已核对的图注/替代文字".into())}
pub(crate) fn apply(record:&mut Value,changes:&Map<String,Value>)->Result<(),CoreError>{
    if changes.len()!=1{return Err(invalid());}
    let specs=changes.get("figure_captions").and_then(Value::as_array).ok_or_else(invalid)?;
    let mut by_id=HashMap::new();
    for s in specs {
        let id=s["id"].as_str().filter(|s|!s.is_empty()).ok_or_else(invalid)?;
        for k in ["src","label","alt"]{if s[k].as_str().is_none_or(|v|v.is_empty()||v.len()>512||v.contains(['<','>','\n','\r'])){return Err(invalid());}}
        if s.as_object().is_none_or(|o|o.len()!=4)||by_id.insert(id.to_owned(),s.clone()).is_some(){return Err(invalid());}
    }
    if by_id.is_empty(){return Err(invalid());}
    fn visit(n:&mut Node,specs:&HashMap<String,Value>,seen:&mut HashSet<String>)->Result<(),CoreError>{
        if n.has_class("figure-group") && let Some(s)=n.attr("data-figure-id").and_then(|id|specs.get(id)) {
            let id=s["id"].as_str().unwrap();if !seen.insert(id.into()){return Err(invalid());}
            let mut images=0;
            fn image(n:&mut Node,s:&Value,count:&mut usize)->Result<(),CoreError>{
                if n.tag=="img"{if n.attr("src")!=s["src"].as_str(){return Err(invalid());}n.set_attr("alt",s["alt"].as_str().unwrap());*count+=1;}
                for c in n.children.iter_mut().filter_map(Tree::element_mut){image(c,s,count)?;}Ok(())
            }
            image(n,s,&mut images)?;if images!=1{return Err(invalid());}
            let mut count=0;
            for c in n.children.iter_mut().filter_map(Tree::element_mut){if c.has_class("figure-caption"){c.children=vec![Tree::Text(s["label"].as_str().unwrap().into())];count+=1;}}
            if count>1{return Err(invalid());}
            if count==0{n.children.push(super::node("div",&[("class","figure-caption")],vec![Tree::Text(s["label"].as_str().unwrap().into())]).into());}
        }
        for c in n.children.iter_mut().filter_map(Tree::element_mut){visit(c,specs,seen)?;}Ok(())
    }
    let pages=record["pages"].as_array().ok_or_else(invalid)?.clone();let mut seen=HashSet::new();
    let old_stem=record["stem_html"].as_str().ok_or_else(invalid)?.to_owned();let(mut stem,mut at)=(String::new(),0);
    for (i,p) in pages.iter().enumerate(){
        let old=p["html"].as_str().ok_or_else(invalid)?;let mut n=crate::export_tree::parse(old);visit(&mut n,&by_id,&mut seen)?;let new=n.serialize();
        record["pages"][i]["html"]=new.clone().into();
        let pos=old_stem[at..].find(old).ok_or_else(invalid)?+at;stem.push_str(&old_stem[at..pos]);stem.push_str(&new);at=pos+old.len();
        if let Some(layouts)=record["course_layout"].as_array_mut(){for layout in layouts{
            if layout["id"]==p["id"] {
                if layout["html"]!=p["html"]{return Err(invalid());}
                layout["html"]=new.clone().into();
                if let Some(fs)=layout["figures"].as_array_mut(){for f in fs{if let Some(s)=f["id"].as_str().and_then(|id|by_id.get(id)){if f["src"]!=s["src"]{return Err(invalid());}f["label"]=s["label"].clone();f["alt"]=s["alt"].clone();}}}
            }
        }}
    }
    if seen.len()!=by_id.len(){return Err(invalid());}
    stem.push_str(&old_stem[at..]);record["plain_text"]=crate::course_validation::search_text(&stem)?.into();record["stem_html"]=stem.into();Ok(())
}

#[cfg(test)]mod tests{
    use super::*;use serde_json::json;
    #[test]fn only_explicit_captions_change_and_geometry_evidence_stay(){
        let body="<p>条件不变.</p><div class=\"figure-group\" data-figure-id=\"f\" style=\"left:20px;width:400px\"><img src=\"/assets/x.png\" alt=\"旧图\" width=\"80\"></div>";
        let mut record=json!({"pages":[{"id":"p","html":body}],"stem_html":body,"course_layout":[{"id":"p","html":body,"layout":"authored","figures":[{"id":"f","src":"/assets/x.png","placement":{"x":20,"width":400}}]}],"source_pages":[{"html":body}],"reviewed":true,"answer_reviewed":true});
        let old=record.clone();let patch=json!({"figure_captions":[{"id":"f","src":"/assets/x.png","label":"图3","alt":"图3"}]}).as_object().unwrap().clone();
        apply(&mut record,&patch).unwrap();assert_eq!(record["source_pages"],old["source_pages"]);assert_eq!(record["course_layout"][0]["figures"][0]["placement"],old["course_layout"][0]["figures"][0]["placement"]);assert!(record["pages"][0]["html"].as_str().unwrap().contains("left:20px;width:400px"));assert_eq!(record["reviewed"],true);assert_eq!(record["answer_reviewed"],true);
        let once=record.clone();apply(&mut record,&patch).unwrap();assert_eq!(record,once);
        for (key,value) in [("id","unknown"),("src","/assets/other.png"),("label","<script>")]{let mut bad=Value::Object(patch.clone());bad["figure_captions"][0][key]=value.into();assert!(apply(&mut old.clone(),bad.as_object().unwrap()).is_err());}
    }
}
