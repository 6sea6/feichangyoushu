//! Validate a maker-side layout report against the exact published manifest.
use crate::CoreError;
use serde_json::Value;
use std::{collections::HashSet,path::Path};
fn invalid(message:&str)->CoreError{CoreError::InvalidInput(message.into())}
pub fn require(path:&Path,manifest:&Value,digest:&str,rules:&str)->Result<(),CoreError>{
    let file=crate::archive::AbsoluteFile::open(path).map_err(|e|invalid(&e.to_string()))?;
    use std::io::Read;
    let mut bytes=Vec::new();file.reader().map_err(|e|invalid(&e.to_string()))?.take(64*1024*1024+1).read_to_end(&mut bytes)?;
    let report=crate::strict_json::parse(&bytes,64*1024*1024)?;
    validate(&report,manifest,digest,rules)
}
fn validate(report:&Value,manifest:&Value,digest:&str,rules:&str)->Result<(),CoreError>{
    if report["format"]!="math-bank-layout-review"||report["version"]!=1||report["manifest_digest"]!=digest||report["rules_revision"]!=rules {
        return Err(invalid("布局报告与当前数据包或排版规则不匹配，请重新检查"));
    }
    let questions=manifest["questions"].as_array().ok_or_else(||invalid("题目清单无效"))?;
    if report["passed"]!=true||report["questions"].as_u64()!=Some(questions.len() as u64){return Err(invalid("布局审核尚未全部通过，不能发布"));}
    let mut expected=HashSet::new();
    for question in questions {
        let key=question["source_key"].as_str().map(str::to_owned).unwrap_or_else(||format!("course:{}:{}",manifest["course"]["id"].as_str().unwrap(),question["id"].as_str().unwrap()));
        for page in question["pages"].as_array().ok_or_else(||invalid("题目缺少课堂页面"))? {
            expected.insert((key.clone(),page["id"].as_str().ok_or_else(||invalid("课堂页面身份无效"))?.to_owned()));
        }
    }
    let pages=report["pages"].as_array().ok_or_else(||invalid("布局报告缺少页面结果"))?;
    let mut identities=HashSet::new();
    for page in pages {
        if page["passed"]!=true||page["issues"].as_array().is_none_or(|items|!items.is_empty()) {return Err(invalid("布局报告仍包含未解决问题"));}
        let page_id=page["page"].as_str().ok_or_else(||invalid("布局报告页面身份无效"))?;
        if !identities.insert((page_id,page["viewport"]["width"].as_u64(),page["viewport"]["height"].as_u64())){return Err(invalid("布局报告存在重复页面结果"));}
    }
    for (width,height) in [(1280,720),(1366,768),(1920,1080)]{
        let measured:HashSet<_>=pages.iter().filter(|p|p["viewport"]["width"]==width&&p["viewport"]["height"]==height)
            .filter_map(|p|Some((p["source_key"].as_str()?.to_owned(),p["source_page"].as_str()?.to_owned()))).collect();
        if measured!=expected {return Err(invalid("布局报告未完整覆盖本包全部课堂页和三种视口"));}
    }
    Ok(())
}
#[cfg(test)]mod tests{
    use super::*;use serde_json::json;
    #[test]fn reports_bind_manifest_rules_scope_and_pass_state(){
        let manifest=json!({"course":{"id":"c"},"questions":[{"id":"q","pages":[{"id":"main"},{"id":"continuation"}]}]});
        let report=json!({"format":"math-bank-layout-review","version":1,"manifest_digest":"digest","rules_revision":"rules","questions":1,"passed":true,
            "pages": ([(1280,720),(1366,768),(1920,1080)].iter().flat_map(|(w,h)|["main","continuation"].map(|id|json!({"page":id,"source_page":id,"source_key":"course:c:q","passed":true,"issues":[],"viewport":{"width":w,"height":h}}))).collect::<Vec<_>>())});
        assert!(validate(&report,&manifest,"digest","rules").is_ok());
        assert!(validate(&report,&manifest,"changed","rules").is_err());assert!(validate(&report,&manifest,"digest","changed").is_err());
        let mut failed=report.clone();failed["pages"][0]["issues"]=json!([{"reason":"figure_overlap"}]);assert!(validate(&failed,&manifest,"digest","rules").is_err());
        let mut partial=report.clone();partial["pages"].as_array_mut().unwrap().pop();assert!(validate(&partial,&manifest,"digest","rules").is_err());
        let mut missing_continuations=report.clone();missing_continuations["pages"].as_array_mut().unwrap().retain(|page|page["source_page"]!="continuation");assert!(validate(&missing_continuations,&manifest,"digest","rules").is_err());
    }
}
