use math_bank_core::{print_content::{join_print_pages,normalize_print_html},Workspace,WorkspaceConfig,QuestionPatch};
use serde_json::{Value,json};
fn join(pages:Value)->String{
    let mut pages=pages.as_array().unwrap().clone();for p in &mut pages{p["html"]=normalize_print_html(p["html"].as_str().unwrap(),None).unwrap().into();}
    join_print_pages(&pages).unwrap()[0]["html"].as_str().unwrap().into()
}
#[test]
fn classroom_summaries_require_explicit_markers_and_keep_every_distinct_picture(){
    let input=json!([{"id":"first","html":"<p>（本小题14分）【探究】</p><p>(1)完整条件与求值.</p>"},
        {"id":"later","html":"<p>（本小题<span>14</span>分）【应用】</p><p>(2)新增条件.</p>"},
        {"id":"summary","html":"<div class=\"qtext continuation-summary\" style=\"width:100px\"><p>改述条件及同一求解要求.</p></div><div class=\"figure-group\"><img src=\"/assets/main.png\"></div>"},
        {"id":"spare","html":"<div class=\"qtext continuation-summary\"><p>改述条件及同一求解要求.</p></div><div class=\"figure-group\"><img src=\"/assets/spare.png\"></div>"}]);
    let before=input.clone();let out=join(input.clone());assert_eq!(input,before);
    assert_eq!(out.matches("本小题").count(),1);assert!(out.contains("【应用】"));assert!(out.contains("新增条件"));assert!(!out.contains("改述条件"));
    assert!(out.contains("main.png")&&out.contains("spare.png"));
    assert!(!out.contains("print-reading-segment"),"Classroom continuations must not impose print layout segments");
    let mut new_condition=input.clone();new_condition[3]["html"]=format!("{}<p>另加独立条件.</p>",new_condition[3]["html"].as_str().unwrap()).into();let changed=join(new_condition);assert!(changed.contains("另加独立条件"));assert!(!changed.contains("print-reading-segment"));
    let mut unmarked=input.clone();for p in unmarked.as_array_mut().unwrap(){p["html"]=p["html"].as_str().unwrap().replace(" continuation-summary","").into();}
    assert_eq!(join(unmarked).matches("改述条件").count(),1,"Legacy exact-prefix deduplication may fold identical copies, but the unmarked paraphrase must remain");
    let first=json!([{"id":"only","html":"<div class=\"qtext continuation-summary\"><p>唯一可用条件.</p></div>"}]);assert!(join(first).contains("唯一可用条件"));
    let malformed=join(json!([{"html":"<p>原条件.</p>"},{"html":"<div class=\"continuation-summary\"><p>包含新图的区域.</p><img src=\"/assets/protected.png\"></div>"}]));assert!(malformed.contains("protected.png")&&malformed.contains("包含新图的区域"),"An invalid summary wrapper must not delete media or its context");
    let different=join(json!([{"html":"<p>（本题满分12分）共同条件.</p>"},{"html":"<p>（本题满分3分）不同小问.</p>"}]));assert!(different.contains("3分"));
    let mut renamed=input;for(i,p)in renamed.as_array_mut().unwrap().iter_mut().enumerate(){p["id"]=format!("other-{i}").into();}assert_eq!(out,join(renamed));
}
#[test]
fn repeated_scores_do_not_prevent_exact_context_merging_or_remove_new_task_scores(){
    let out=join(json!([{"html":"<p>（本小题<span>12</span>分）相同条件.</p><div><p>(1)作图.</p></div>"},
        {"html":"<p>（本小题<span>12</span>分）相同条件.</p><div><p>(2)计算.</p><p>（本小题2分）本问附加条件.</p></div>"}]));
    assert_eq!(out.matches("相同条件").count(),1);assert!(out.contains("本问附加条件"));assert!(out.contains("2分"));assert!(out.contains("(1)")&&out.contains("(2)"));
}
#[test]
fn class_only_maintenance_is_atomic_and_preserves_authored_geometry_and_review(){
    let dir=tempfile::tempdir().unwrap();let w=Workspace::open(WorkspaceConfig::new(dir.path().to_path_buf()).unwrap()).unwrap();
    let pages=json!([{"id":"a","html":"<p>完整条件.</p>"},{"id":"b","html":"<div class=\"qtext\" style=\"width:1250px\"><p>课堂重述.</p></div>"}]);
    let q=w.question_insert(json!({"source_key":"synthetic:context","stem_html":pages.as_array().unwrap().iter().map(|p|p["html"].as_str().unwrap()).collect::<String>(),"pages":pages,"source_pages":pages,"body_edited":false,"course_layout":[{"id":"a","html":pages[0]["html"],"layout":"authored","figures":[]},{"id":"b","html":pages[1]["html"],"layout":"authored","figures":[{"id":"figure","placement":{"x":1200,"y":300,"width":350}}]}],"answer_html":"审核答案","answer_reviewed":true,"reviewed":true,"transcription_status":"reviewed","knowledge":[],"methods":[],"difficulty":3})).unwrap();
    let mut marked=pages.clone();marked[1]["html"]=marked[1]["html"].as_str().unwrap().replace("class=\"qtext\"","class=\"qtext continuation-summary\"").into();
    let patch=QuestionPatch{id:q["id"].as_i64().unwrap(),expected_revision:q["revision"].as_i64().unwrap(),changes:json!({"pages":marked}).as_object().unwrap().clone()};
    let mut bad=patch.clone();bad.changes["pages"][1]["html"]="<p>替换数学条件</p>".into();assert!(w.questions_annotate_print_context(&[bad.clone()]).is_err());assert!(w.questions_annotate_print_context(&[patch.clone(),bad]).is_err());assert_eq!(w.question_get(patch.id).unwrap(),q);
    let updated=w.questions_annotate_print_context(&[patch.clone()]).unwrap().remove(0);
    for key in ["source_key","source_pages","answer_html","answer_reviewed","reviewed","transcription_status","body_edited"]{assert_eq!(updated[key],q[key],"{key}");}
    assert_eq!(updated["course_layout"][1]["figures"],q["course_layout"][1]["figures"]);assert_eq!(updated["pages"],marked);
    assert!(w.questions_annotate_print_context(&[patch]).is_err());
}
#[test]
#[ignore="explicit read-only QA snapshot; not a normal regression test"]
fn audit_saved_context(){
    let root=std::path::PathBuf::from(std::env::var_os("MATH_BANK_CONTEXT_QA").unwrap());assert!(root.is_absolute()&&root.ends_with("qa/continuation-print-20261103"));
    let records:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("records.json")).unwrap()).unwrap();
    let out:Vec<Value>=records.into_iter().filter(|q|q["pages"].as_array().is_some_and(|p|p.len()>1)).map(|q|{
        let mut pages=q["pages"].as_array().unwrap().clone();for p in &mut pages{p["html"]=normalize_print_html(p["html"].as_str().unwrap(),None).unwrap().into();}
        let joined=join_print_pages(&pages).unwrap();json!({"id":q["id"],"lesson":q["lesson"],"number":q["number"],"html":joined[0]["html"]})
    }).collect();std::fs::write(root.join("joined-audit.json"),serde_json::to_vec_pretty(&out).unwrap()).unwrap();
}

#[test]
#[ignore="explicit verified class-only maintenance; caller must provide backup and workspace"]
fn apply_verified_context_annotations(){
    let root=std::path::PathBuf::from(std::env::var_os("MATH_BANK_CONTEXT_QA").unwrap());assert!(root.is_absolute()&&root.ends_with("qa/continuation-print-20261103"));
    let target=std::path::PathBuf::from(std::env::var_os("MATH_BANK_CONTEXT_WORKSPACE").unwrap());assert!(target.is_absolute());
    let patches:Vec<QuestionPatch>=serde_json::from_slice(&std::fs::read(root.join("patches.json")).unwrap()).unwrap();
    let w=Workspace::open(WorkspaceConfig::new(target).unwrap()).unwrap();
    let changed=w.questions_annotate_print_context(&patches).unwrap();
    std::fs::write(std::env::var_os("MATH_BANK_CONTEXT_RESULT").unwrap(),serde_json::to_vec_pretty(&changed).unwrap()).unwrap();
}
