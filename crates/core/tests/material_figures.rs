use math_bank_core::{course_merge::compatibility_pages, export_tree::{self, Node, Tree}, print_content::prepare_print_questions, print_rules::{PrintMetrics, figure_flow::layout_anchored_figures}};
use serde_json::json;

struct Metrics(bool);
impl PrintMetrics for Metrics {
    fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count() as f64*font)}
    fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
    fn image_size_px(&self,_:&str)->Option<(f64,f64)>{self.0.then_some((1000.,500.))}
}
fn nodes<'a>(n:&'a Node,class:&str)->Vec<&'a Node>{
    let mut found=if n.has_class(class){vec![n]}else{vec![]};
    for child in n.children.iter().filter_map(Tree::element){found.extend(nodes(child,class));}found
}
#[test]
fn material_alignment_survives_unknown_geometry_and_never_moves_across_prose(){
    for known in [true,false] {
        let mut pages=vec![export_tree::parse("<p>前段</p><div class=\"figure-group anchored-figure\"><img src=\"/assets/a.png\"></div><p>后段</p>")];
        layout_anchored_figures(&mut pages,&Metrics(known)).unwrap();
        assert_eq!(nodes(&pages[0],"print-figure-line")[0].attr("data-print-align"),Some("left"));
        let html=pages[0].serialize();assert!(html.find("前段").unwrap()<html.find("<img").unwrap()&&html.find("<img").unwrap()<html.find("后段").unwrap());
    }
}
#[test]
fn framed_survey_and_material_anchor_survive_all_body_paths_and_duplicate_pages(){
    for mode in ["ordinary","authored","edited"] {
        let form="<table><tbody><tr><td><p>请选择一项.<br>A.甲□ B.乙□ C.丙□ D.丁□ E.戊□</p></td></tr></tbody></table>";
        let mut layout=json!([
            {"id":"first","layout":"text","html":format!("<p>【收集】填写问卷.</p>{form}<p>【整理】统计结果.</p><div class=\"figure-anchor\" data-figure-id=\"material\"></div><p>【分析】回答问题.</p>"),"figures":[{"id":"material","src":"/assets/a.png"}]},
            {"id":"second","layout":"text","html":"<p>(2)继续分析.</p>","figures":[{"id":"duplicate","src":"/assets/a.png"}]}
        ]);
        if mode!="ordinary" {
            layout[0]["layout"]="authored".into();
            layout[0]["html"]=layout[0]["html"].as_str().unwrap().replace("<div class=\"figure-anchor\" data-figure-id=\"material\"></div>","<div class=\"figure-group anchored-figure\" data-figure-id=\"material\"><img src=\"/assets/a.png\"></div>").into();
        }
        let pages=compatibility_pages(layout.as_array().unwrap()).unwrap();
        let q=json!({"id":17,"number":"41","source_key":"arbitrary","question_type":"解答题","body_edited":mode=="edited","pages":pages,"course_layout":layout,"print_layout":{"figures":[{"id":"material","role":"composite","complexity":"complex","panel_grid":{"rows":1,"columns":2}},{"id":"duplicate","role":"composite","complexity":"complex","panel_grid":{"rows":1,"columns":2}}]}});
        for rename in [false,true] {
            let mut input=q.clone();if rename{input["id"]=902.into();input["number"]="999".into();input["source_key"]="unrelated".into();input["source_file"]="elsewhere.pdf".into();input=serde_json::from_str(&input.to_string().replace("material\"","renamed-material\"").replace("material\\\"","renamed-material\\\"").replace("duplicate","renamed-duplicate").replace("a.png","another.png")).unwrap();}
            let before=input.clone();
            let prepared=prepare_print_questions(&[input.clone()],&json!({"space_mode":"manual","answer_space":0}),&Metrics(true),&mut |_|panic!("Raster geometry supplied by metrics")).unwrap();
            let html=prepared.questions[0]["stem_html"].as_str().unwrap();let tree=export_tree::parse(html);
            assert_eq!(html.matches("<img").count(),1,"{mode}: {html}");
            assert_eq!(html.matches("<table").count(),1);
            assert!(html.contains("E.戊□")&&!html.contains("graphic-options")&&!html.contains("class=\"options"));
            assert!(html.find("【整理】").unwrap()<html.find("<img").unwrap()&&html.find("<img").unwrap()<html.find("【分析】").unwrap());
            assert_eq!(nodes(&tree,"print-figure-line")[0].attr("data-print-align"),Some("left"));
            assert_eq!(nodes(&tree,"figure-group")[0].attr("data-print-width-mm"),Some("88"));
            assert_eq!(input,before);
        }
    }
}
#[test]
fn ordinary_solution_bottom_figure_stays_right_aligned(){
    let html=format!("<p>{}</p><div class=\"figure-group\"><img src=\"/assets/a.png\"></div>","完整条件和解答任务，需要保持正文通栏阅读.".repeat(10));
    let q=json!({"id":3,"question_type":"解答题","body_edited":true,"print_layout":{"layout":"bottom"},"pages":[{"id":"only","html":html}]});
    let prepared=prepare_print_questions(&[q],&json!({"space_mode":"manual","answer_space":0}),&Metrics(true),&mut |_|panic!("Raster geometry supplied by metrics")).unwrap();
    let tree=export_tree::parse(prepared.questions[0]["stem_html"].as_str().unwrap());
    assert_eq!(nodes(&tree,"print-figure-line").len(),1);
    assert!(nodes(&tree,"print-figure-line").iter().all(|n|n.attr("data-print-align")==Some("right")));
    assert_eq!(nodes(&tree,"figure-group").len(),1);
}
