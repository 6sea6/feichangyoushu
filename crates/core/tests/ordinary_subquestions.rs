use math_bank_core::{export_tree::{self,Node,Tree},print_content::prepare_print_questions,print_rules::{PrintMetrics,answer_space::{text_height_mm,natural_text_widths_mm}}};
use serde_json::{Value,json};

struct Metrics(bool);
impl PrintMetrics for Metrics{
    fn text_width_pt(&self,t:&str,font:f64)->Option<f64>{self.0.then(||t.chars().map(|c|if c.is_ascii(){font/2.}else{font}).sum())}
    fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{self.0.then_some((font*2.,font))}
    fn image_size_px(&self,_:&str)->Option<(f64,f64)>{Some((1000.,1000.))}
}
fn p()->&'static str{"<p class=\"math-item\"><span class=\"item-label\">（1）</span><span class=\"item-body\">证明<math><mi>x</mi><mo>=</mo><mi>y</mi></math>.</span></p><p class=\"math-item\"><span class=\"item-label\">（2）</span>求<em>AB</em>的长度<span class=\"blank\" data-blank-width-mm=\"16\"></span>.</p>"}
fn figure(width:f64)->String{format!("<div class=\"figure-group\" data-figure-id=\"diagram\"><img src=\"/assets/square\" data-print-width-mm=\"{width}\"></div>")}
fn prepare(body:&str,hint:Value,settings:Value,known:bool)->Value{
    let q=json!({"id":872,"source_key":"synthetic:ordinary-list","number":"147","question_type":"解答题","body_edited":true,"pages":[{"id":"reading","html":body}],"print_layout":hint});
    let before=q.clone();let result=prepare_print_questions(&[q.clone()],&settings,&Metrics(known),&mut |_|panic!("metrics supply geometry")).unwrap();assert_eq!(before,q);result.questions[0].clone()
}
fn find<'a>(n:&'a Node,class:&str)->Option<&'a Node>{if n.has_class(class){return Some(n);}n.children.iter().filter_map(Tree::element).find_map(|n|find(n,class))}

#[test]
fn ordinary_nested_lists_measure_like_their_reading_paragraphs_without_losing_math_or_blanks(){
    let plain=export_tree::parse(p());
    for body in [format!("<div class=\"subitems\">{}</div>",p()),format!("<div class=\"subitems\"><section><div>{}</div></section></div>",p()),format!("<section><div class=\"subitems\">{}</div></section>",p())]{
        let tree=export_tree::parse(&body);let before=tree.clone();
        for width in [35.,132.,175.]{assert_eq!(text_height_mm(&tree,width,&Metrics(true)),text_height_mm(&plain,width,&Metrics(true)));}
        assert_eq!(natural_text_widths_mm(&tree,&Metrics(true)),natural_text_widths_mm(&plain,&Metrics(true)));
        assert_eq!(tree,before);assert!(text_height_mm(&tree,132.,&Metrics(false)).is_none());
    }
}

#[test]
fn computation_columns_material_and_explicit_spaces_remain_unknown_instead_of_earning_space_credit(){
    for (class,attrs,content) in [
        ("subitems calculation-items","",p().to_owned()),("calculation-items","",p().to_owned()),("subitems cols2","",p().to_owned()),("subitems cols1 calculation-items","",p().to_owned()),("subitems","data-print-columns=\"2\"",p().to_owned()),
        ("subitems","",format!("{}<table><tr><td>材料</td></tr></table>",p())),("subitems","",format!("{}<img src=\"/assets/square\">",p())),
        ("subitems","",format!("{}<div class=\"calculation-space\" data-answer-lines=\"3\"></div>",p())),("subitems","style=\"height:50mm\"",p().to_owned()),("subitems","",format!("<p></p>{}",p())),("subitems","",format!("<section><ul><li>{}</li></ul></section>",p())),("subitems cols5","",p().to_owned())]{
        let tree=export_tree::parse(&format!("<div class=\"{class}\" {attrs}>{content}</div>"));assert!(text_height_mm(&tree,132.,&Metrics(true)).is_none(),"{class}, {attrs}");
        assert!(natural_text_widths_mm(&tree,&Metrics(true)).is_none(),"Width and height must share the same list eligibility: {class}, {attrs}");
    }
    for marker in ["explicit-gap","page-break","figure-anchor","anchored-figure"]{
        let tree=export_tree::parse(&format!("<p>条件</p><div class=\"{marker}\"></div><div class=\"subitems\">{}</div>",p()));assert!(text_height_mm(&tree,132.,&Metrics(true)).is_none(),"{marker}");
    }
}

#[test]
fn same_page_solution_lists_choose_the_right_side_and_keep_manual_and_auto_answer_budgets(){
    let body=format!("<p>保留全部已知条件.</p><p>求证：</p><div class=\"subitems\">{}</div>{}",p(),figure(40.));
    let auto=prepare(&body,Value::Null,json!({"space_mode":"auto","answer_space":3}),true);
    let tree=export_tree::parse(auto["stem_html"].as_str().unwrap());let side=find(&tree,"print-layout-right").expect("Same-page holes are resolved in initial layout selection");
    assert_eq!(side.attr("data-print-side"),Some("question"));assert!(find(side,"subitems").is_some());assert_eq!(auto["answer_space"],1,"Credit only the picture's part below its adjacent text");
    let manual=prepare(&body,Value::Null,json!({"space_mode":"manual","answer_space":3}),true);assert_eq!(manual["answer_space"],3);
    let bottom=prepare(&body,json!({"layout":"bottom"}),json!({"space_mode":"manual","answer_space":3}),true);
    let tree=export_tree::parse(bottom["stem_html"].as_str().unwrap());assert!(find(&tree,"print-layout-right").is_none());assert_eq!(bottom["answer_space"],3);
    let unknown=prepare(&body,Value::Null,json!({"space_mode":"manual","answer_space":3}),false);assert!(!unknown["stem_html"].as_str().unwrap().contains("data-print-side="));
    let wide=prepare(&body.replace("width-mm=\"40\"","width-mm=\"65\""),Value::Null,json!({"space_mode":"manual","answer_space":3}),true);assert!(!wide["stem_html"].as_str().unwrap().contains("data-print-side="));
    let renamed=json!({"id":19573,"source_key":"another-course:any-source","number":"951","question_type":"解答题","body_edited":true,"pages":[{"id":"another-reading-id","html":body}]});
    let result=prepare_print_questions(&[renamed],&json!({"space_mode":"auto","answer_space":3}),&Metrics(true),&mut |_|panic!()).unwrap();
    assert_eq!(result.questions[0]["stem_html"],auto["stem_html"]);assert_eq!(result.questions[0]["answer_space"],auto["answer_space"]);
}

#[test]
fn a_long_heading_can_stay_full_width_while_a_wrapped_list_uses_the_picture_side(){
    let mut found=false;
    for count in [8,16,24,32,48,80]{
        let fig=figure(40.);
        // A long heading and short list exercise the same cut irrespective of identity.
        let body=format!("<p>{}</p><div class=\"subitems\"><div>{}</div></div>{fig}","保留完整条件与每段阅读次序".repeat(count),p());
        let q=prepare(&body,Value::Null,json!({"space_mode":"manual","answer_space":0}),true);let html=q["stem_html"].as_str().unwrap();
        if html.contains("data-print-side=\"subquestions\""){
            assert!(html.find("保留完整").unwrap()<html.find("print-layout-right").unwrap());assert_eq!(html.matches("<img ").count(),1);
            let outer=body.replace("<div class=\"subitems\">","<section><div class=\"subitems\">").replace("</div></div>","</div></div></section>");
            let outer=prepare(&outer,Value::Null,json!({"space_mode":"manual","answer_space":0}),true);assert!(outer["stem_html"].as_str().unwrap().contains("data-print-side=\"subquestions\""));
            found=true;break;
        }
    }
    assert!(found,"Nested ordinary lists must supply a safe subquestion boundary");

    // A short single-line stem that does not wrap in the side column must stay
    // at top-right (`question`) even when many subquestions exceed the figure height.
    let many_subtasks = (1..=8)
        .map(|n| format!("<p>({n}) 求图中线段长度.</p>"))
        .collect::<String>();
    let short_stem_body = format!("<p>如图，已知条件成立.</p>{many_subtasks}{}", figure(40.));
    let short_q = prepare(
        &short_stem_body,
        Value::Null,
        json!({"space_mode":"manual","answer_space":0}),
        true,
    );
    assert!(
        short_q["stem_html"]
            .as_str()
            .unwrap()
            .contains("data-print-side=\"question\""),
        "unwrapped short stem should keep diagram at top-right: {}",
        short_q["stem_html"]
    );
}
