use math_bank_core::{Workspace,WorkspaceConfig,QuestionPatch};
use serde_json::{Value,json};
use sha2::{Digest,Sha256};

fn asset(path:&std::path::Path,w:usize,tag:&str)->String{
    let bytes=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"50\"><path d=\"M1 1L10 40\" stroke=\"black\"/><desc>{tag}</desc></svg>").into_bytes();
    let name=format!("{}.svg",hex::encode(Sha256::digest(&bytes)));std::fs::write(path.join(&name),bytes).unwrap();format!("/assets/{name}")
}
fn setup(authored:bool,edited:bool,identity:&str)->(tempfile::TempDir,Workspace,Value,QuestionPatch){
    let dir=tempfile::tempdir().unwrap();let root=dir.path().join("isolated");let w=Workspace::open(WorkspaceConfig::new(&root).unwrap()).unwrap();
    let assets=root.join("assets");std::fs::create_dir_all(&assets).unwrap();
    let (source,left,right)=(asset(&assets,100,"source"),asset(&assets,40,"left"),asset(&assets,60,"right"));
    let figure=format!("<div class=\"figure-group {}\" data-figure-id=\"{identity}\" style=\"left:100px;top:200px;width:400px\"><img src=\"{source}\" alt=\"原字母与图号\"></div>",if edited{"anchored-figure"}else{""});
    let text="<p>保留条件与公式<math><mi>x</mi><mo>&lt;</mo><mn>2</mn></math>.</p>";
    let layout=json!({"id":"stable-page","layout":if authored{"authored"}else{"bottom"},"html":if authored{format!("{text}{figure}")}else{text.into()},"figures":[{"id":identity,"src":source,"label":"","alt":"原字母与图号","placement":{"x":100,"y":200,"width":400}}]});
    let pages=if edited{json!([{"id":"stable-page","html":format!("{text}{figure}<p>已编辑的后续条件.</p>")}])}else{math_bank_core::course_merge::compatibility_pages(&[layout.clone()]).unwrap()};
    let html=pages[0]["html"].as_str().unwrap().to_owned();
    let q=w.question_insert(json!({"source_key":format!("source:{identity}"),"revision":1,"content_version":3,"question_type":"解答题","body_edited":edited,"reviewed":true,"answer_reviewed":true,"transcription_status":"reviewed","transcription":{"proof":"保留"},"source_pages":[{"id":"evidence","html":"<p>原稿只读.</p>"}],"answer_html":"<p>原答案</p>","notes":"用户笔记","future":{"protected":true},"pages":pages,"stem_html":format!("<div class=\"source-page\">{html}</div>"),"course_layout":[layout],"print_layout":{"figures":[{"id":identity,"role":"composite","complexity":"standard","panel_grid":{"rows":1,"columns":2}}]}})).unwrap();
    let patch=QuestionPatch{id:q["id"].as_i64().unwrap(),expected_revision:1,changes:json!({"figure_splits":[{"id":identity,"src":source,"source_size":[100,50],"parts":[{"index":1,"src":left,"crop":[0,0,40,50],"role":"diagram","complexity":"simple"},{"index":2,"src":right,"crop":[40,0,100,50],"role":"diagram","complexity":"complex"}]}]}).as_object().unwrap().clone()};
    (dir,w,q,patch)
}
#[test]fn authored_semantic_and_edited_pages_keep_evidence_text_and_identity(){
    for (authored,edited,id) in [(true,false,"arbitrary-a"),(false,false,"renamed-b"),(false,true,"unrelated-c")]{
        let (_dir,w,before,patch)=setup(authored,edited,id);
        let preview=w.preview_figure_splits(&patch).unwrap();assert_eq!(w.question_get(patch.id).unwrap(),before);
        let saved=w.questions_split_figures(&[patch.clone()]).unwrap().remove(0);
        for key in ["id","source_key","content_version","body_edited","reviewed","answer_reviewed","transcription_status","transcription","source_pages","answer_html","notes","future"]{assert_eq!(saved[key],before[key],"{key}");}
        assert_eq!(saved["revision"],2);assert_eq!(saved["course_layout"],preview["course_layout"]);
        assert_eq!(saved["pages"][0]["id"],"stable-page");
        let html=saved["pages"][0]["html"].as_str().unwrap();assert!(html.contains("保留条件与公式")&&html.contains("<mi>x</mi>"));
        assert_eq!(html.matches("<img ").count(),2);assert!(html.contains(&format!("{id}-part1"))&&html.contains(&format!("{id}-part2")));
        assert!(saved["print_layout"]["figures"].as_array().unwrap().iter().all(|h|h["role"]=="diagram"&&h.get("panel_grid").is_none()));
        assert_eq!(saved["print_layout"]["figures"][0]["complexity"],"simple");assert_eq!(saved["print_layout"]["figures"][1]["complexity"],"complex");
        if authored||edited{assert!(html.contains("data-print-complexity=\"simple\"")&&html.contains("data-print-complexity=\"complex\""));}
        if authored{assert!(html.contains("left:100.000px")&&html.contains("left:260.000px")&&html.contains("width:160.000px")&&html.contains("width:240.000px"));}
        if edited{assert!(html.contains("已编辑的后续条件")&&html.matches("anchored-figure").count()==2);}
        else{assert!(math_bank_core::course_merge::matches_compatibility_pages(&saved["pages"],saved["course_layout"].as_array().unwrap()).unwrap());}
        assert!(w.questions_split_figures(&[patch]).is_err());
    }
}
#[test]fn every_crop_requires_its_own_valid_complexity_before_any_write(){
    let (_dir,w,before,patch)=setup(false,false,"independent-levels");
    for value in [None,Some(json!("")),Some(json!("automatic")),Some(json!(3)),Some(Value::Null)]{
        let mut bad=patch.clone();let part=bad.changes["figure_splits"][0]["parts"][1].as_object_mut().unwrap();
        if let Some(value)=value{part.insert("complexity".into(),value);}else{part.remove("complexity");}
        assert!(w.questions_split_figures(&[bad]).is_err());assert_eq!(w.question_get(patch.id).unwrap(),before);
    }
}
#[test]fn invalid_crop_or_identity_rolls_back_the_entire_batch(){
    let (_dir,w,before,patch)=setup(false,false,"random-one");
    let mut other=before.clone();other.as_object_mut().unwrap().remove("id");other["source_key"]="other:stable".into();let second=w.question_insert(other).unwrap();
    let mut bad=patch.clone();bad.id=second["id"].as_i64().unwrap();bad.changes["figure_splits"][0]["parts"][1]["crop"]=json!([40,0,101,50]);
    assert!(w.questions_split_figures(&[patch.clone(),bad]).is_err());assert_eq!(w.question_get(patch.id).unwrap(),before);assert_eq!(w.question_get(second["id"].as_i64().unwrap()).unwrap(),second);
    let mut bad=patch;bad.changes["figure_splits"][0]["id"]="unknown".into();assert!(w.preview_figure_splits(&bad).is_err());
}
#[test]fn strong_subgroup_can_remain_composite_without_changing_the_other_rules(){
    let (_dir,w,_before,mut patch)=setup(true,false,"case-name-independent");
    patch.changes["figure_splits"][0]["parts"][0]["role"]="composite".into();patch.changes["figure_splits"][0]["parts"][0]["panel_grid"]=json!({"rows":1,"columns":2});
    let saved=w.questions_split_figures(&[patch]).unwrap().remove(0);
    assert_eq!(saved["print_layout"]["figures"][0]["panel_grid"],json!({"rows":1,"columns":2}));assert_eq!(saved["print_layout"]["figures"][1]["role"],"diagram");
}
#[test]fn reviewed_classroom_pagination_preserves_content_and_rejects_silent_changes(){
    let (_dir,w,before,mut patch)=setup(false,false,"independent-identity");
    let p="<p>保留条件与公式<math><mi>x</mi><mo>&lt;</mo><mn>2</mn></math>.</p>";
    let figure=|index:usize|format!("<div class=\"figure-group\" data-figure-id=\"independent-identity-part{index}\"><img src=\"{}\" alt=\"原字母与图号\"></div>",patch.changes["figure_splits"][0]["parts"][index-1]["src"].as_str().unwrap());
    let pages=json!([
        {"id":"stable-page","html":format!("<div class=\"qtext\">{p}</div>{}",figure(1))},
        {"id":"new-continuation","html":format!("<div class=\"qtext\">{}</div>{}",p.replacen("<p>","<p class=\"continuation-context\">",1),figure(2))}
    ]);
    patch.changes.insert("classroom_pages".into(),pages.clone());
    let preview=w.preview_figure_splits(&patch).unwrap();
    assert_eq!(preview["pages"].as_array().unwrap().len(),2);assert_eq!(preview["body_edited"],true);
    for key in ["source_key","source_pages","reviewed","answer_reviewed","transcription_status","transcription","answer_html","notes","future"]{assert_eq!(preview[key],before[key],"{key}");}
    for (from,to) in [("<mn>2</mn>","<mn>3</mn>"),("保留条件","删除条件"),("independent-identity-part2","unknown-figure")]{
        let mut bad=patch.clone();bad.changes["classroom_pages"][1]["html"]=pages[1]["html"].as_str().unwrap().replace(from,to).into();
        assert!(w.preview_figure_splits(&bad).is_err(),"{from}");
    }
    let mut bad=patch.clone();bad.changes["classroom_pages"][0]["id"]="replacement".into();assert!(w.preview_figure_splits(&bad).is_err());
    for extra in ["<span class=\"blank\" data-blank-width-mm=\"16\"></span>".to_owned(),format!("<img src=\"{}\">",patch.changes["figure_splits"][0]["parts"][0]["src"].as_str().unwrap())]{
        let mut bad=patch.clone();bad.changes["classroom_pages"][1]["html"]=format!("{}{extra}",pages[1]["html"].as_str().unwrap()).into();assert!(w.preview_figure_splits(&bad).is_err());
    }
    let saved=w.questions_split_figures(&[patch]).unwrap().remove(0);assert_eq!(saved["pages"],preview["pages"]);assert_eq!(saved["revision"],2);
}
