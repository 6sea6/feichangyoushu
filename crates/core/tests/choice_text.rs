use math_bank_core::{choice_text,export_tree,export_input::{ExportRequest,ExportSource,ExportFormat},Workspace,WorkspaceConfig,QuestionPatch};
use serde_json::json;
fn source()->String{
    let mut html="<div class=\"qtext\"><p>已知点A(2,5)，则点B的坐标是</p>".to_owned();
    for (label,value) in [('A',3),('B',4),('C',5),('D',6)] {
        html.push_str(&format!("<p class=\"option\"><span class=\"option-label\">{label}.</span><math><mrow><mo>(</mo><mo>−</mo><mn>{value}</mn><mo>,</mo><mn>4</mn><mo>)</mo></mrow></math>{}</p>",if label=='D'{"<span class=\"answer-parentheses\" data-blank-width-mm=\"7.4\">(　　)</span>"}else{""}));
    }html.push_str("</div>");html
}
#[test]
fn unique_choice_answer_moves_to_prompt_at_ingestion_without_changing_options(){
    for identity in ["original","renamed"] {
        let original=source().replace("qtext",&format!("qtext {identity}"));let(out,moved)=choice_text::repair_source(&original);assert!(moved);
        let root=export_tree::parse(&out);let p=root.children[0].element().unwrap().children[0].element().unwrap();assert!(p.text().ends_with("(　　)"));
        let options=root.children[0].element().unwrap().children[1..].iter().map(|t|t.serialize()).collect::<String>();assert!(!options.contains("answer-parentheses"));
        for n in [3,4,5,6]{assert!(options.contains(&format!("<mn>{n}</mn>")));}
        assert!(!choice_text::repair_source(&out).1);
    }
    for ambiguous in [source().replace("坐标是</p>","坐标是<span class=\"answer-parentheses\">(　　)</span></p>"),source().replace("(　　)</span></p></div>","(　　)</span>还需条件</p></div>"),source().replace("D.</span><math>","E.</span><math>")] {assert!(!choice_text::repair_source(&ambiguous).1);}
}
#[test]
fn choice_end_periods_are_removed_without_touching_sentences_decimals_labels_or_math(){
    let mut root=export_tree::parse("<div><p>材料第一句.第二句保留3.14，结论（　　）.</p><div class=\"options\"><p class=\"option\"><span class=\"option-label\">A.</span>值为3.14.</p><p class=\"option\"><span class=\"option-label\">B.</span><math><mn>1.25</mn></math><math><mo>。</mo></math></p><p class=\"option\"><span class=\"option-label\">C.</span>省略...</p><p class=\"option\"><span class=\"option-label\">D.</span>正确<b>。</b></p></div></div>");
    choice_text::normalize_print(&mut root);let out=root.serialize();
    for keep in ["材料第一句.第二句保留3.14","结论（　　）</p>","A.</span>值为3.14</p>","<math><mn>1.25</mn></math>","C.</span>省略..."]{assert!(out.contains(keep),"{out}");}
    assert!(!out.contains("<mo>。</mo>"));assert!(!out.contains("<b>。</b>"));let before=out;choice_text::normalize_print(&mut root);assert_eq!(before,root.serialize());
    let mut prompt=export_tree::parse("<p>已知<math><mi>B</mi></math>的坐标是<span class=\"answer-parentheses\" data-blank-width-mm=\"7.4\">(　　)</span>.</p>");
    choice_text::normalize_print(&mut prompt);assert!(prompt.serialize().contains("answer-parentheses choice-answer-right"));
    let mut nested=export_tree::parse("<p>结论<b><span class=\"answer-parentheses\">（　　）</span> </b> \n</p>");
    choice_text::normalize_print(&mut nested);assert!(nested.serialize().ends_with("choice-answer-right\">(　　)</span></b></p>"));
}
#[test]
fn prompt_alignment_ignores_notes_before_and_after_text_or_graphic_options(){
    for graphic in [false,true]{for identity in ["source","renamed"]{
        let options=if graphic{"<div class=\"graphic-options\"><div class=\"option-figure\"><img src=\"/assets/diagram.png\"><p>A</p></div></div>"}else{"<div class=\"options\"><p class=\"option\">A.甲.</p><p class=\"option\">B.乙.</p><p class=\"option\">C.丙.</p><p class=\"option\">D.丁.</p></div>"};
        let source=format!("<div class=\"{identity}\"><p>材料句子.保持.</p><p>请选择<i><span class=\"answer-parentheses\" data-blank-width-mm=\"12\">（　　）</span></i>.</p><p>选项前的说明.</p>{options}<p>选项后的图形说明.</p><p>另附空位<span class=\"answer-parentheses\">(　　)</span>.</p></div>");
        let mut root=export_tree::parse(&source);choice_text::normalize_print(&mut root);let out=root.serialize();
        assert_eq!(out.matches("choice-answer-right").count(),1);assert!(out.contains("data-blank-width-mm=\"12\">(　　)</span></i></p>"));
        for keep in ["材料句子.保持.","选项前的说明.","选项后的图形说明.","另附空位<span class=\"answer-parentheses\">(　　)</span>."]{assert!(out.contains(keep),"{out}");}
        choice_text::normalize_print(&mut root);assert_eq!(out,root.serialize());
    }}
}
#[test]
fn repair_maintenance_preserves_retained_layout_review_and_all_unrelated_records(){
    let dir=tempfile::tempdir().unwrap();let config=WorkspaceConfig::new(dir.path()).unwrap();let workspace=Workspace::open(config.clone()).unwrap();
    let mut raw=json!({"source_key":"legacy:choice","question_type":"选择题","revision":1,"stem_html":source(),"pages":[{"id":"p","html":source()}],"course_layout":[{"id":"p","html":source(),"layout":"bottom","figures":[]}],"source_pages":[{"id":"p","html":source()}],"body_edited":false,"reviewed":true,"answer_reviewed":true,"answer_html":"<p>答案.</p>","classroom_layout":{"figure_right":30},"plain_text":"旧索引"});
    raw["pages"]=math_bank_core::course_merge::compatibility_pages(raw["course_layout"].as_array().unwrap()).unwrap();
    raw["stem_html"]=format!("<div class=\"source-page\">{}</div>",raw["pages"][0]["html"].as_str().unwrap()).into();
    let q=workspace.question_insert(json!({"source_key":"legacy:choice","stem_html":"<p>正文</p>"})).unwrap();let id=q["id"].as_i64().unwrap();
    rusqlite::Connection::open(config.database_path()).unwrap().execute("update questions set payload=? where id=?",rusqlite::params![raw.to_string(),id]).unwrap();
    let before=workspace.question_get(id).unwrap();raw=before.clone();choice_text::repair_record(&mut raw);
    let patch=QuestionPatch{id,expected_revision:1,changes:json!({"pages":raw["pages"]}).as_object().unwrap().clone()};
    let mut stale=patch.clone();stale.expected_revision=2;assert!(workspace.questions_repair_choice_answers(&[stale]).is_err());assert_eq!(workspace.question_get(id).unwrap(),before);
    let saved=workspace.questions_repair_choice_answers(&[patch]).unwrap().remove(0);
    for field in ["body_edited","reviewed","answer_reviewed","answer_html","source_pages","classroom_layout"]{assert_eq!(saved[field],before[field]);}
    assert_eq!(saved["pages"],raw["pages"]);assert_eq!(saved["course_layout"],raw["course_layout"]);
    assert!(math_bank_core::course_merge::matches_compatibility_pages(&saved["pages"],saved["course_layout"].as_array().unwrap()).unwrap());
    let request=ExportRequest{source:ExportSource::Catalog{question_ids:vec![id]},format:ExportFormat::Docx,teacher:false,title:None,settings:None};assert_eq!(workspace.export_input(&request).unwrap().questions[0]["revision"],2);
}
