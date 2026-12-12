//! A small teacher-facing catalogue, independent of the frozen V1 action vocabulary.
use super::{Profile, invalid};
use crate::{CoreError, geometry_evidence::{Decision,TermIntent}};
use serde::{Deserialize,Serialize};
use serde_json::{Value,json};
use std::{collections::BTreeSet,sync::OnceLock};
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub id:String,pub domain:String,pub label_zh:String,pub chapter_hints:Vec<u32>,
    pub auto_pair_default:bool,#[serde(default)]pub taxonomy_intents:Vec<String>,
    /// Absent in older catalogues means no unjudged browsing, not permission.
    #[serde(default)]pub allow_unjudged_reference:bool,
}
pub const UNJUDGED_REFERENCE_LIMIT:usize=3;
pub const TAXONOMY_INTENTS:&[&str]=&["perpendicular_property","angle_property","angle_test","hl","congruence_test","isosceles_property","parallelogram_property","parallelogram_test"];
pub fn catalogue()-> &'static Vec<Model> {
    static MODELS:OnceLock<Vec<Model>>=OnceLock::new();
    MODELS.get_or_init(||serde_json::from_value(serde_json::from_str::<Value>(
        include_str!("../../../../content/retrieval.models.seed.json")).unwrap()["models"].clone()).unwrap())
}
pub fn get(id:&str)->Option<&'static Model>{catalogue().iter().find(|m|m.id==id)}
pub(super) fn normalize_input(raw:&mut Value)->Result<(),CoreError>{
    if raw["version"]!=2{return Ok(());}
    let entries=raw["entries"].as_array_mut().ok_or_else(||invalid("缺少entries"))?;
    for p in entries {
        let p=p.as_object_mut().ok_or_else(||invalid("描述须为对象"))?;
        if p.get("semantic_version").is_some_and(|v|v!=2) || p.get("quality_version").is_some_and(|v|v!=1) {
            return Err(invalid("V2必须使用语义版本2与质量门禁1"));
        }
        p.insert("semantic_version".into(),json!(2));p.insert("quality_version".into(),json!(1));
        for key in ["entities","facts","anchors","reasons"] {p.entry(key).or_insert(json!([]));}
        if let Some(parts)=p.get_mut("parts").and_then(Value::as_array_mut) {
            for part in parts {
                let part=part.as_object_mut().ok_or_else(||invalid("分问须为对象"))?;
                for key in ["conditions","routes"] {part.entry(key).or_insert(json!([]));}
            }
        }
    }Ok(())
}
pub fn valid_goal(s:&str)->bool{
    matches!(s,"find_length"|"find_angle"|"find_area"|"find_coordinate"|"find_perimeter"|"judge_true_false"|"factor_identity")
}
pub(super) fn validate(p:&Profile)->Result<(),CoreError>{
    if p.semantic_version!=2 || p.quality_version!=1 || !matches!(p.domain.as_str(),"geometry"|"algebra"|"mixed") {
        return Err(invalid("V2领域或门禁版本无效"));
    }
    if p.status=="usable" && p.parts.is_empty(){return Err(invalid("可用V2缺少分问归属"));}
    for part in &p.parts {
        if let Some(intents)=&part.taxonomy_intents {
            if intents.iter().collect::<BTreeSet<_>>().len()!=intents.len() || intents.iter().any(|i|!TAXONOMY_INTENTS.contains(&i.as_str())) {
                return Err(invalid("未知或重复的分问词条意图"));
            }
        }
        let m=part.model_id.as_deref().and_then(get).ok_or_else(||invalid("未知核心模型"))?;
        if m.domain!="mixed" && p.domain!="mixed" && m.domain!=p.domain {return Err(invalid("模型与领域不一致"));}
        if !super::text(&part.solution_summary) || part.solution_summary.chars().count()>400 || part.goal=="unknown" && p.status=="usable" {
            return Err(invalid("V2须提供明确任务和一句解法摘要"));
        }
        let secondary:BTreeSet<_>=part.secondary_models.iter().collect();
        if secondary.len()!=part.secondary_models.len() || secondary.len()>2 || secondary.iter().any(|id|get(id).is_none() || id.as_str()==m.id || id.as_str()=="composite_unassigned"){
            return Err(invalid("次要模型须为0至2个不同的有效模型"));
        }
        if part.anchors.iter().any(|id|!super::anchors().as_array().unwrap().iter().any(|a|a["id"]==*id)){return Err(invalid("未知教材锚点"));}
    }Ok(())
}
pub(crate) fn normalize_goal(g:&str)->&str{match g{"find_length"=>"length","find_angle"=>"angle","find_area"=>"area","find_coordinate"=>"coordinate","find_perimeter"=>"perimeter",_=>g}}
fn goal(g:&str)->&str{normalize_goal(g)}
pub(crate) fn is_concept_only(p:&Profile)->bool{
    !p.parts.is_empty() && p.parts.iter().all(|x|matches!(x.goal.as_str(),"definition"|"recall_properties"))
}
pub(crate) fn shares_primary_model(a:&Profile,b:&Profile)->bool{
    a.parts.iter().filter_map(|x|x.model_id.as_deref()).filter(|id|*id!="composite_unassigned")
        .any(|ma|b.parts.iter().filter_map(|y|y.model_id.as_deref()).any(|mb|ma==mb))
}
pub(super) fn compare(a:&Profile,b:&Profile,automatic:bool)->Option<Decision>{
    compare_filtered(a,b,automatic,&|_,_|true)
}
pub(super) fn compare_filtered(a:&Profile,b:&Profile,automatic:bool,allowed:&impl Fn(&str,&str)->bool)->Option<Decision>{
    if a.semantic_version!=2 || b.semantic_version!=2 || a.domain!=b.domain{return None;}
    let mut best=None;
    for x in &a.parts {for y in &b.parts {
        if !allowed(&x.scope,&y.scope){continue;}
        let mx=x.model_id.as_deref().and_then(get)?;let my=y.model_id.as_deref().and_then(get)?;
        if mx.id=="composite_unassigned" || my.id=="composite_unassigned" {continue;}
        let same=mx.id==my.id;
        // Secondary labels are recall hints, not proof of a shared main method.
        if !same{continue;}
        let compatible=goal(&x.goal)==goal(&y.goal);
        if automatic && !(same && compatible && mx.auto_pair_default){continue;}
        if !automatic && !(mx.allow_unjudged_reference && compatible){continue;}
        let whole=a.parts.len()==1 && b.parts.len()==1 && x.scope=="整题" && y.scope=="整题";
        let key=(same,compatible,whole);
        let reason=if automatic {format!("共同解题模型：{}；目标相同（制包自检归属）",mx.label_zh)}
            else {format!("未精判同模型浏览：{}；目标相同（{}）；尚未逐对核验条件与解法",mx.label_zh,goal_label(&x.goal))};
        let d=Decision{eligible:automatic,conflict:false,reason,original_scope:x.scope.clone(),candidate_scope:y.scope.clone(),
            match_kind:if !automatic{"related"}else if whole{"whole_variant"}else{"part_variant"}.into()};
        if best.as_ref().is_none_or(|(k,_)|key>*k){best=Some((key,d));}
    }}best.map(|(_,d)|d)
}
pub fn goal_label(s:&str)->&str{match s{
    "judge_true_false"=>"判断命题真假","factor_identity"=>"验证或分解恒等式",
    _=>crate::geometry_evidence::goal_label(goal(s)),
}}
pub(super) fn term_support(p:&Profile,term:&str)->Option<Vec<String>>{
    let intent=match crate::geometry_evidence::term_intent(term)? {
        TermIntent::PerpendicularProperty=>"perpendicular_property",TermIntent::AngleProperty=>"angle_property",
        TermIntent::AngleTest=>"angle_test",TermIntent::Hl=>"hl",TermIntent::CongruenceTest=>"congruence_test",
        TermIntent::IsoscelesProperty=>"isosceles_property",TermIntent::ParallelogramProperty=>"parallelogram_property",
        TermIntent::ParallelogramTest=>"parallelogram_test",
    };
    Some(p.parts.iter().filter(|part|part.taxonomy_intents.as_ref().map(|v|v.iter().any(|i|i==intent))
        .unwrap_or_else(||part.model_id.as_deref().and_then(get).is_some_and(|m|m.taxonomy_intents.iter().any(|i|i==intent))))
        .map(|p|p.scope.clone()).collect())
}
