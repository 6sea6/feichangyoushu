use math_bank_core::{Workspace,WorkspaceConfig,QuestionPatch};
use serde_json::json;
#[test]
fn reviewed_caption_batches_preserve_evidence_and_roll_back_on_conflicts(){
    let dir=tempfile::tempdir().unwrap();let w=Workspace::open(WorkspaceConfig::new(dir.path().to_owned()).unwrap()).unwrap();
    let mut records=vec![];let mut patches=vec![];
    for identity in ["a","b"]{
        let body=format!("<p>完整条件.</p><div class=\"figure-group\" data-figure-id=\"{identity}\" style=\"width:400px;left:900px\"><img src=\"/assets/test.png\" alt=\"旧说明\"></div>");
        let pages=json!([{"id":identity,"html":body}]);
        let q=w.question_insert(json!({"source_key":format!("caption:{identity}"),"pages":pages,"stem_html":body,"source_pages":pages,"reviewed":true,"answer_reviewed":true,"answer_html":"已有审核答案","difficulty":3,"knowledge":[],"methods":[],"course_layout":[{"id":identity,"html":body,"layout":"authored","figures":[{"id":identity,"src":"/assets/test.png","placement":{"x":900,"width":400}}]}]})).unwrap();
        patches.push(QuestionPatch{id:q["id"].as_i64().unwrap(),expected_revision:q["revision"].as_i64().unwrap(),changes:json!({"figure_captions":[{"id":identity,"src":"/assets/test.png","label":"图2","alt":"图2"}]}).as_object().unwrap().clone()});records.push(q);
    }
    let mut bad=patches.clone();bad[1].changes["figure_captions"][0]["src"]="/assets/wrong.png".into();
    assert!(w.questions_repair_figure_captions(&bad).is_err());for (q,p)in records.iter().zip(&patches){assert_eq!(w.question_get(p.id).unwrap(),*q);}
    let updated=w.questions_repair_figure_captions(&patches).unwrap();
    for (q,old)in updated.iter().zip(&records){for key in ["source_key","source_pages","reviewed","answer_reviewed","answer_html"]{assert_eq!(q[key],old[key]);}assert_eq!(q["course_layout"][0]["figures"][0]["placement"],old["course_layout"][0]["figures"][0]["placement"]);}
    assert!(w.questions_repair_figure_captions(&patches).is_err());
}
