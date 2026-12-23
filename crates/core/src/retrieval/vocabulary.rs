//! Versioned, inspectable codes. Aliases are exact editorial equivalences, never fuzzy guesses.
use super::{Part, Profile, Route, invalid};
use crate::CoreError;
use serde::Deserialize;
use std::{collections::{BTreeMap, BTreeSet}, sync::LazyLock};

#[derive(Deserialize)]
struct Term { code: String, label: String, aliases: Vec<String> }
static TERMS: LazyLock<BTreeMap<String,Vec<Term>>> = LazyLock::new(|| {
    let mut v: serde_json::Value = serde_json::from_str(include_str!("../../../../content/retrieval.vocabulary.json")).unwrap();
    assert_eq!(v["version"],1);
    v.as_object_mut().unwrap().remove("version");
    serde_json::from_value(v).unwrap()
});
// Immutable vocabulary lookup: expanding the controlled vocabulary must not make
// every route comparison linearly rescan all codes and aliases.
static TERM_INDEX: LazyLock<BTreeMap<&'static str,BTreeMap<&'static str,&'static Term>>> = LazyLock::new(|| {
    TERMS.iter().map(|(kind,terms)| {
        let mut index=BTreeMap::new();
        for term in terms {
            for name in std::iter::once(&term.code).chain(std::iter::once(&term.label)).chain(term.aliases.iter()) {
                if let Some(prior)=index.insert(name.as_str(),term) {
                    assert!(std::ptr::eq(prior,term), "ambiguous controlled vocabulary alias");
                }
            }
        }
        (kind.as_str(),index)
    }).collect()
});
fn term(kind:&str, text:&str) -> Option<&'static Term> {
    TERM_INDEX.get(kind)?.get(text).copied()
}
fn code(kind:&str,text:&str)->Option<&'static str>{term(kind,text).map(|t|t.code.as_str())}
pub(super) fn canonical_action(text:&str)->Option<&'static str>{code("actions",text)}
pub(super) fn route_has(r:&Route,kind:&str,wanted:&str)->bool {
    let terms=if kind=="actions"{&r.core_actions}else{&r.theorems};
    r.status=="checked" && terms.iter().any(|s|code(kind,s)==Some(wanted))
}
fn codes(kind:&str,texts:&[String])->Option<Vec<&'static str>>{texts.iter().map(|s|code(kind,s)).collect()}
pub(super) fn validate(p:&Profile)->Result<(),CoreError>{
    if p.semantic_version>1 || !matches!(p.domain.as_str(),"unknown"|"geometry"|"algebra") {
        return Err(invalid("检索语义版本或领域无效"));
    }
    if p.semantic_version==0 { return Ok(()); }
    if p.domain=="unknown" {return Err(invalid("受控描述必须声明领域"));}
    for part in &p.parts {
        if codes("conditions",&part.conditions).is_none() || codes("variants",&part.variants).is_none() || part.variants.len()>100 {
            return Err(invalid("未知条件或变式码，请核对检索词义规范版本1"));
        }
        for r in &part.routes {
            if codes("actions",&r.core_actions).is_none() || codes("theorems",&r.theorems).is_none() {
                return Err(invalid("未知动作或定理码，请核对检索词义规范版本1"));
            }
        }
    }
    Ok(())
}
pub(super) fn domain(p:&Profile)->&str{
    if p.domain!="unknown" {return &p.domain;}
    let algebra_action = |a:&str| code("actions",a).is_some_and(|c| matches!(c,"factor_cross"|"factor_common"|"factor_formula"|"factor_definition"|"expand_formula"|"combine_terms"|"expand_verify"|"expand_eliminate"|"perfect_square"|"square_coefficients"|"square_identity"|"substitute"|"whole_substitution"|"split_exponents"|"polynomial_divide"|"calendar_model"|"base_nonzero"|"exponent_check"));
    if p.parts.iter().all(|p|matches!(p.goal.as_str(),"calculate"|"factor"|"parameter"|"domain"|"model") || p.routes.iter().any(|r|r.core_actions.iter().any(|a|algebra_action(a)))) {"algebra"} else {"geometry"}
}
fn constraints(p:&Part)->Option<(BTreeSet<&'static str>,BTreeSet<&'static str>)>{
    let mut core=BTreeSet::new(); let mut variants=BTreeSet::new();
    for s in &p.conditions {
        if let Some(c)=code("conditions",s){if c!="coordinate_background" {core.insert(c);}}
        else if let Some(c)=code("variants",s){variants.insert(c);}
        else {return None;}
    }
    for s in &p.variants {variants.insert(code("variants",s)?);}
    Some((core,variants))
}
pub(super) fn conditions_compatible(a:&Part,b:&Part)->Option<bool>{
    let (ac,av)=constraints(a)?;let (bc,bv)=constraints(b)?;
    // The versioned vocabulary explicitly separates secondary differences. Missing or
    // contradictory core conditions are not silently treated as a generalization.
    if ac.is_empty() || ac!=bc {return None;}
    Some(av!=bv)
}
pub(super) fn same_route(a:&Route,b:&Route)->bool{
    let (Some(aa),Some(ba),Some(at),Some(bt))=(codes("actions",&a.core_actions),codes("actions",&b.core_actions),codes("theorems",&a.theorems),codes("theorems",&b.theorems)) else{return false;};
    !aa.is_empty() && primary(&aa)==primary(&ba) && at.iter().any(|t|bt.contains(t))
}
pub(super) fn same_task_route(a:&Part,b:&Part,r:&Route,s:&Route)->bool {
    // When the question asks for a converse's truth value, individual proof or
    // counterexample steps support that task; they are not a different task.
    let converse=|p:&Part,r:&Route|p.goal=="recognize" && p.conditions.iter().any(|c|code("conditions",c)==Some("proposition_truth"))
        && route_has(r,"actions","converse") && route_has(r,"theorems","converse");
    same_route(r,s) || converse(a,r)&&converse(b,s)
}
fn primary<'a>(actions:&[&'a str])->Vec<&'a str>{
    // Arithmetic after a construction is support, unless it is the entire task.
    let core=actions.iter().copied().filter(|a|!matches!(*a,"segment_add"|"segment_subtract"|"substitute"|"combine_terms")).collect::<Vec<_>>();
    if core.is_empty(){actions.to_vec()}else{core}
}
// Named instructional models bind conditions, goal and an actual checked chain.
// Shared scalar arithmetic or a theorem by itself never creates this evidence.
// Extra preparatory constructions remain visible as differences in references.
fn model_keys(p:&Part,r:&Route)->BTreeSet<&'static str> {
    let c=|x:&str|p.conditions.iter().any(|s|code("conditions",s)==Some(x));
    let a=|x|route_has(r,"actions",x);let t=|x|route_has(r,"theorems",x);
    let only=|allowed:&[&str]|codes("actions",&r.core_actions).is_some_and(|v|v.iter().all(|s|allowed.contains(s)));
    let goal=p.goal.as_str();let mut out=BTreeSet::new();
    let mut add=|yes,key|{if yes {out.insert(key);}};
    let aas=a("congruence_aas")||a("congruence_asa");
    add(c("two_altitudes") && a("perpendicular_complement") && aas && t("congruent_sides"),"intersecting_altitudes_congruence");
    add(c("equal_legs") && c("perpendicular_to_line") && a("perpendicular_complement") && aas && t("complement_equal"),"three_perpendicular_congruence");
    add(c("common_hypotenuse") && a("congruence_hl") && goal=="length","hl_common_hypotenuse_length");
    add(c("triangle_criterion") && goal=="recognize" && a("criterion_check") && ["sas","sss","aas","asa"].iter().any(|s|t(s)),"triangle_criterion_selection");
    add(c("bisector_given") && a("congruence_hl") && t("bisector_distance") && matches!(goal,"length"|"prove"),"bisector_hl_correspondence");
    add(c("isosceles_triangle") && goal=="angle" && t("angle_sum") && (t("isosceles_angles")||t("isosceles_properties"))
        && only(&["equal_sides_angles","isosceles_axis","angle_chase","bisect_angle","angle_equation","segment_add","segment_subtract"])
        && ["equal_sides_angles","isosceles_axis","angle_chase"].iter().any(|s|a(s)),"isosceles_base_angle");
    add(c("given_altitude") && goal=="length" && a("area_to_distance") && t("triangle_area"),"triangle_equal_area_altitude");
    add(c("bisector_given") && a("construct_perpendiculars") && (a("area_to_distance")||a("distance_to_area")) && t("bisector_distance") && t("triangle_area"),"bisector_distance_area");
    add(c("cylinder_surface") && c("half_circumference") && goal=="min_path" && a("unfold_surface") && a("pythagoras") && t("segment_shortest"),"cylinder_unfold_shortest");
    add(c("one_line") && goal=="min_path" && a("reflect_endpoint") && a("straighten_path") && t("reflection_isometry"),"one_boundary_reflection_shortest");
    add(c("three_sides") && goal=="prove" && a("inverse_pythagoras") && t("pythagoras_converse"),"three_sides_prove_right");
    add(c("triangle_median") && a("extend_median") && a("congruence_sas") && t("sas"),"extend_median_sas");
    add(c("proposition_truth") && goal=="recognize" && a("converse") && t("converse"),"converse_truth");
    add(c("perpendicular_bisector") && goal=="length" && a("perpendicular_bisector") && t("segment_arithmetic")
        && only(&["perpendicular_bisector","isosceles_axis","perimeter_substitute","segment_add","segment_subtract"]),"bisector_length_substitution");
    add(c("ordered_rays") && a("reflect_both") && t("reflection_isometry") && matches!(goal,"min_path"|"perimeter"),"two_boundary_reflection_path");
    add(c("perpendicular_bisector") && goal=="angle" && a("perpendicular_bisector") && a("angle_equation") && t("isosceles_angles"),"bisector_isosceles_angle_equation");
    add(c("parallelogram") && c("diagonals_bisect") && !c("perpendicular_bisector") && goal=="perimeter"
        && a("diagonal_bisection") && a("perimeter_substitute") && t("parallelogram_diagonals"),"half_diagonal_perimeter");
    add(c("parallelogram") && goal=="prove" && a("congruence_asa") && t("parallel_angles") && t("congruent_sides"),"parallelogram_parallel_asa");
    add(c("perpendicular_bisector") && goal=="perimeter" && a("perpendicular_bisector") && a("perimeter_substitute") && t("perpendicular_bisector"),"bisector_perimeter_substitution");
    out
}
fn common_model(a:&Part,b:&Part,r:&Route,s:&Route)->bool {
    !model_keys(a,r).is_disjoint(&model_keys(b,s))
}
pub(super) fn route_variation(a:&Route,b:&Route)->bool {
    codes("actions",&a.core_actions)!=codes("actions",&b.core_actions)
}
pub(super) fn related_route(a:&Part,b:&Part,r:&Route,s:&Route,geometry:bool)->bool{
    let Some(ra)=codes("actions",&r.core_actions) else{return false;};
    let Some(sa)=codes("actions",&s.core_actions) else{return false;};
    let (rc,sc)=(primary(&ra),primary(&sa));
    let (Some((ac,_)),Some((bc,_)))=(constraints(a),constraints(b)) else{return false;};
    // Definition/recall and judgement are distinct source tasks, even if an
    // author has added an explanatory counterexample to the answer.
    if matches!(a.goal.as_str(),"definition"|"recall_properties") || matches!(b.goal.as_str(),"definition"|"recall_properties") {
        return a.goal==b.goal && same_route(r,s) && ac==bc;
    }
    if geometry && ac.contains("fold")!=bc.contains("fold") && (a.goal=="recognize" || b.goal=="recognize") { return false; }
    if !geometry && ac.contains("area_tiling")!=bc.contains("area_tiling") { return false; }
    if geometry && common_model(a,b,r,s) {return true;}
    let shared=|kind:&str,wanted:&[&str]|{
        let (Some(rt),Some(st))=(codes(kind,&r.theorems),codes(kind,&s.theorems))else{return false;};
        wanted.iter().any(|c|rt.contains(c)&&st.contains(c))
    };
    if !same_route(r,s){
        if !geometry {
            // Specific algebra identities can connect direct substitution and expansion;
            // a generic multiplication theorem alone is insufficient.
            return shared("theorems",&["difference_squares","perfect_square"])
                || ac.contains("area_tiling") && bc.contains("area_tiling") && shared("theorems",&["polynomial_product"]);
        }
        let symmetry=|c:&BTreeSet<&str>|c.iter().any(|s|matches!(*s,"reflection_definition"|"two_figures_reflection"|"perpendicular_bisector"));
        return symmetry(&ac)&&symmetry(&bc) && shared("theorems",&["reflection_axis","perpendicular_bisector_definition"])
            && rc.iter().chain(&sc).all(|c|matches!(*c,"definition_check"|"reflection_test"|"counterexample"));
    }
    if !geometry {return true;}
    let generic=|c:&str|matches!(c,"pythagoras"|"angle_chase"|"angle30"|"congruence_aas"|"congruence_sas"|"congruence_sss"|"congruence_asa");
    if rc.iter().any(|c|!generic(c)){return true;}
    // Bare theorem application needs compatible input structure, rather than the
    // universal background 'right triangle'. This is deliberately conservative.
    let specific=|c:&str|!matches!(c,"right_triangle"|"triangle"|"isosceles_triangle"|"congruent_triangles"|"coordinate_background");
    if ac.intersection(&bc).any(|c|specific(c)){return true;}
    if rc==["pythagoras"] {
        let family=|c:&BTreeSet<&str>|if c.iter().any(|s|matches!(*s,"two_legs"|"known_hypotenuse_leg"|"two_adjacent_sides")){1}
            else if c.iter().any(|s|matches!(*s,"common_altitude"|"sliding_ladder")){2}else{0};
        let (x,y)=(family(&ac),family(&bc));return x!=0 && x==y;
    }
    false
}
pub(super) fn constant_base_path(a:&Part,b:&Part,r:&Route)->bool{
    if !matches!((a.goal.as_str(),b.goal.as_str()),("min_path","min_perimeter")|("min_perimeter","min_path")){return false;}
    let Some((_,av))=constraints(a) else{return false;};let Some((_,bv))=constraints(b) else{return false;};
    let perimeter=if a.goal=="min_perimeter"{av}else{bv};
    perimeter.contains("fixed_base") && codes("actions",&r.core_actions).is_some_and(|a|a.contains(&"straighten_path") && a.contains(&"reflect_endpoint"))
}
pub(super) fn route_label(r:&Route)->String{r.core_actions.iter().map(|s|term("actions",s).map(|t|t.label.as_str()).unwrap_or(s)).collect::<Vec<_>>().join(" → ")}
pub(super) fn difference_label(a:&Part,b:&Part)->String{
    let mut labels=vec![];
    if a.goal!=b.goal {labels.push(format!("目标：{} vs {}",crate::geometry_evidence::goal_label(&a.goal),crate::geometry_evidence::goal_label(&b.goal)));}
    if let (Some((ac,av)),Some((bc,bv)))=(constraints(a),constraints(b)) {
        let describe = |kind:&str, left:&BTreeSet<&str>, right:&BTreeSet<&str>| {
            let words=left.difference(right).filter_map(|c|term(kind,c)).map(|t|t.label.as_str()).collect::<Vec<_>>();
            if words.is_empty(){"该侧骨架未单独标注此条件".to_owned()}else{words.join("、")}
        };
        if ac!=bc {labels.push(format!("核心条件：{} vs {}",describe("conditions",&ac,&bc),describe("conditions",&bc,&ac)));}
        if av!=bv {labels.push(format!("变式：{} vs {}",describe("variants",&av,&bv),describe("variants",&bv,&av)));}
    }
    if labels.is_empty(){"已标注目标与核心条件一致".into()}else{labels.join("、")}
}
pub(super) fn route_difference_label(a:&Part,b:&Part,r:&Route,s:&Route)->String {
    let mut description=difference_label(a,b);
    if codes("actions",&r.core_actions)!=codes("actions",&s.core_actions) {
        description.push_str(&format!("；路线：{} vs {}",route_label(r),route_label(s)));
    }
    description
}
pub(super) fn pairing_quality(a:&Part,b:&Part,r:&Route,s:&Route)->(usize,usize,usize){
    let (ac,av)=constraints(a).unwrap_or_default();let (bc,bv)=constraints(b).unwrap_or_default();
    let at=codes("theorems",&r.theorems).unwrap_or_default();let bt=codes("theorems",&s.theorems).unwrap_or_default();
    (ac.intersection(&bc).count(),at.iter().filter(|t|bt.contains(t)).count(),1000usize.saturating_sub(ac.symmetric_difference(&bc).count()+av.symmetric_difference(&bv).count()))
}
pub(super) fn contains_code(p:&Profile,kind:&str,wanted:&str)->bool{
    p.parts.iter().any(|p|match kind {
        "conditions"=>p.conditions.iter().any(|s|code(kind,s)==Some(wanted)),
        _=>p.routes.iter().filter(|r|r.status=="checked").any(|r|{
            let terms=if kind=="actions"{&r.core_actions}else{&r.theorems};terms.iter().any(|s|code(kind,s)==Some(wanted))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prerequisite_steps_preserve_models_but_generic_theorems_and_source_tasks_do_not() {
        let make=|goal:&str,c:Vec<&str>,a:Vec<&str>,t:Vec<&str>|serde_json::from_value::<Part>(serde_json::json!({"scope":"整题","goal":goal,"conditions":c,"routes":[{"id":"r","core_actions":a,"theorems":t,"support_steps":[],"facts":[],"checks":[],"status":"checked"}]})).unwrap();
        let a=make("length",vec!["two_altitudes","known_correspondence"],vec!["area_to_distance","perpendicular_complement","congruence_aas","segment_subtract"],vec!["triangle_area","aas","complement_equal","congruent_sides"]);
        let b=make("length",vec!["two_altitudes","known_correspondence"],vec!["perpendicular_complement","congruence_aas"],vec!["aas","complement_equal","congruent_sides"]);
        assert!(!same_route(&a.routes[0],&b.routes[0]));assert!(related_route(&a,&b,&a.routes[0],&b.routes[0],true));
        let c=make("prove",vec!["common_triangle"],vec!["congruence_aas"],vec!["aas","congruent_sides"]);
        assert!(!related_route(&b,&c,&b.routes[0],&c.routes[0],true));
        let a=make("perimeter",vec!["parallelogram","diagonals_bisect"],vec!["diagonal_bisection","perimeter_substitute"],vec!["parallelogram_diagonals"]);
        let b=make("perimeter",vec!["parallelogram","diagonals_bisect","perpendicular_bisector"],vec!["diagonal_bisection","perpendicular_bisector","perimeter_substitute"],vec!["parallelogram_diagonals","perpendicular_bisector"]);
        assert!(!related_route(&a,&b,&a.routes[0],&b.routes[0],true));
        let a=make("recognize",vec!["proposition_truth"],vec!["converse","counterexample"],vec!["converse"]);
        let b=make("recognize",vec!["proposition_truth"],vec!["converse","equal_height_area"],vec!["converse","triangle_area"]);
        assert!(same_task_route(&a,&b,&a.routes[0],&b.routes[0]));
        let mut definition=a.clone();definition.goal="definition".into();assert!(!related_route(&definition,&a,&definition.routes[0],&a.routes[0],true));
        let area=make("recognize",vec!["area_tiling"],vec!["area_identity"],vec!["difference_squares"]);
        let expand=make("calculate",vec!["polynomial_product"],vec!["expand_formula"],vec!["difference_squares"]);
        assert!(!related_route(&area,&expand,&area.routes[0],&expand.routes[0],false));
        let mut marked=a.clone();marked.conditions=vec!["right_triangle".into()];
        assert!(difference_label(&a,&marked).contains("该侧骨架未单独标注")==false);
        marked.conditions.push("proposition_truth".into());assert!(difference_label(&a,&marked).contains("该侧骨架未单独标注此条件"));
    }
    #[test]
    fn controlled_schema_and_runtime_share_every_registered_alias() {
        let schema:serde_json::Value=serde_json::from_str(include_str!("../../../../content/retrieval.schema.json")).unwrap();
        let p=&schema["oneOf"][0]["properties"]["entries"]["items"]["allOf"][0]["then"]["properties"]["parts"]["items"]["properties"];
        for (kind,items) in [("conditions",&p["conditions"]["items"]["enum"]),("variants",&p["variants"]["items"]["enum"]),("actions",&p["routes"]["items"]["properties"]["core_actions"]["items"]["enum"]),("theorems",&p["routes"]["items"]["properties"]["theorems"]["items"]["enum"])] {
            let expected: BTreeSet<_> = TERMS[kind].iter().flat_map(|t|std::iter::once(t.code.as_str()).chain(std::iter::once(t.label.as_str())).chain(t.aliases.iter().map(String::as_str))).collect();
            let actual:BTreeSet<_>=items.as_array().unwrap().iter().map(|v|v.as_str().unwrap()).collect();assert_eq!(expected,actual,"{kind}");
        }
    }
    #[test]
    fn bridge_count_is_secondary_but_core_givens_are_not() {
        let mut a:Part=serde_json::from_value(serde_json::json!({"scope":"整题","goal":"min_path","conditions":["平行边界","桥垂直两岸"],"variants":["one_fixed_segment"],"routes":[]})).unwrap();
        let mut b=a.clone();b.variants=vec!["two_fixed_segments".into()];assert_eq!(conditions_compatible(&a,&b),Some(true));
        b.conditions=vec!["given_altitude".into()];assert!(conditions_compatible(&a,&b).is_none());
        a.conditions=vec!["midline".into()];assert!(conditions_compatible(&a,&b).is_none());
        let r=|action:&str|serde_json::from_value::<Route>(serde_json::json!({"id":"r","core_actions":[action,"拉直路径"],"theorems":["平移保距"],"support_steps":[],"facts":[],"checks":[],"status":"checked"})).unwrap();
        assert!(same_route(&r("平移消河宽"),&r("平移消去固定段")));
        assert!(!same_route(&r("没有登记的动作"),&r("没有登记的动作")));
    }
    #[test]
    fn expanded_family_codes_are_unambiguous_and_do_not_merge_different_models() {
        for (kind,terms) in TERMS.iter(){
            let mut owners=BTreeMap::new();
            for t in terms{for word in std::iter::once(&t.code).chain(std::iter::once(&t.label)).chain(t.aliases.iter()){
                if let Some(prior)=owners.insert(word,&t.code){assert_eq!(prior,&t.code,"ambiguous {kind}: {word}");}
            }}
        }
        assert_eq!(code("actions","斜边分类讨论"),Some("case_hypotenuse"));
        assert_eq!(code("actions","勾股逆定理判直角"),Some("inverse_pythagoras"));
        assert_eq!(code("actions","延长中线一倍"),Some("extend_median"));
        assert_ne!(code("conditions","圆柱侧面"),code("conditions","长方体表面"));
        assert_ne!(code("theorems","勾股定理的逆定理"),code("theorems","勾股定理"));
        assert_eq!(code("actions","凭外观猜测直角"),None);
    }
}


#[cfg(test)]
mod index_tests {
    use super::*;
    #[test]
    fn every_controlled_code_label_and_alias_resolves_to_its_canonical_term() {
        for (kind,terms) in TERMS.iter() {
            for entry in terms {
                for name in std::iter::once(&entry.code).chain(std::iter::once(&entry.label)).chain(entry.aliases.iter()) {
                    assert_eq!(code(kind,name),Some(entry.code.as_str()));
                }
            }
            assert_eq!(code(kind,"unknown-controlled-code"),None);
        }
    }
}
