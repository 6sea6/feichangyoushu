use math_bank_core::export_input::{ExportFormat, ExportInput, ExportRequest, ExportSource};
use math_bank_render::{
    Block, ExportDocument, TableRole, docx_bytes, print_html, prototype_document,
};
use serde_json::{Value, json};
fn input() -> ExportInput {
    let question = json!({"id":7,"source_key":"synthetic:stable","number":"11","title":"合成表格题","question_type":"解答题","pages":[{"id":"p","html":"<table><tr><td>条件 <math><mfrac><mi>x</mi><mn>2</mn></mfrac></math></td><td><img src=\"/assets/approved.png\" data-print-width-mm=\"44\"></td></tr></table><div class=\"calculation-items\" data-print-columns=\"2\"><div>(1)计算 <math><msqrt><mn>2</mn></msqrt></math><div class=\"calculation-space\" data-answer-lines=\"2\"></div></div><div>(2)说明</div></div>"}],"score":8,"answer_space":0,"answer_html":"<p>原题审核答案</p>","answer_reviewed":true,"future":{"keep":true}});
    ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog {
                question_ids: vec![7],
            },
            format: ExportFormat::Pdf,
            teacher: false,
            title: None,
            settings: None,
        },
        title: "合成课时".into(),
        filename: "合成课时.pdf".into(),
        settings: json!({"space_mode":"manual","answer_space":2}),
        questions: vec![question],
    }
}
fn png() -> Vec<u8> {
    let document = prototype_document();
    document.questions[0]
        .blocks
        .iter()
        .find_map(|block| {
            if let Block::Figure { value } = block {
                Some(value.png.to_vec())
            } else {
                None
            }
        })
        .unwrap()
}

#[test]fn automatic_solution_budget_is_export_only_and_manual_teacher_material_boundaries_are_retained(){
    use math_bank_core::{export_tree::Node,print_rules::PrintMetrics,print_content::prepare_print_questions};
    struct Metrics;
    impl PrintMetrics for Metrics{
        fn text_width_pt(&self,t:&str,f:f64)->Option<f64>{Some(t.chars().count()as f64*f*0.5)}
        fn math_size_pt(&self,_:&Node,f:f64)->Option<(f64,f64)>{Some((f,f))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{Some((200.,100.))}
    }
    for mode in ["automatic","manual-space","manual-width","material","teacher"]{
        let mut input=input();input.settings=json!({"space_mode":if mode=="manual-space"{"manual"}else{"auto"},"answer_space":3});input.request.teacher=mode=="teacher";
        let class=if mode=="material"{"figure-group anchored-figure"}else{"figure-group"};
        let width=if mode=="manual-width"{" data-print-width-mm=\"40\""}else{""};
        input.questions[0]["pages"]=json!([{"id":"page","html":format!("<p>条件.</p><p>说明理由.</p><div class=\"{class}\"{width}><img src=\"/assets/approved.png\"></div>")}]);
        let before=input.questions.clone();let prepared=prepare_print_questions(&input.questions,&input.settings,&Metrics,&mut |_|panic!()).unwrap();
        let doc=ExportDocument::from_prepared(&input,&prepared.questions,"budget-test",&mut |_|Ok(png())).unwrap();
        assert_eq!(input.questions,before);assert_eq!(doc.auto_solutions.len(),usize::from(mode=="automatic"),"{mode}");
        if mode=="automatic"{assert_eq!(doc.auto_solutions[0].target_lines,3);let mut old=serde_json::to_value(&doc).unwrap();old.as_object_mut().unwrap().remove("auto_solutions");let restored:ExportDocument=serde_json::from_value(old).unwrap();assert!(restored.auto_solutions.is_empty());restored.validate().unwrap();}
    }
}

#[test]
fn calculation_prompt_and_working_bands_preserve_columns_formulae_and_each_budget(){
    use std::io::Read;
    let mut input=input();
    input.questions[0]["pages"]=json!([{"id":"arbitrary-page","html":"<p>计算：</p><div class=\"calculation-items\" data-print-columns=\"2\"><div><p>(1)<math><msup><mi>x</mi><mn>2</mn></msup></math></p><div class=\"calculation-space\" data-answer-lines=\"3\"></div></div><div><p>(2)<math><mfrac><mi>y</mi><mn>3</mn></mfrac></math></p><div class=\"calculation-space\" data-answer-lines=\"1\"></div></div><div><p>(3)z</p><div class=\"calculation-space\" data-answer-lines=\"2\"></div></div></div>"}]);
    let before=input.questions.clone();
    let doc=ExportDocument::from_prepared(&input,&input.questions,"bands-test",&mut |_|panic!("no images")).unwrap();
    assert_eq!(input.questions,before);
    let table=doc.questions[0].blocks.iter().find_map(|b|if let Block::Table{value}=b{Some(value)}else{None}).unwrap();
    assert_eq!(table.role,TableRole::Calculations);assert_eq!(table.columns_mm,vec![87.5,87.5]);assert_eq!(table.rows.len(),7);
    let budgets=table.rows.iter().flatten().flat_map(|c|&c.content).filter_map(|b|if let Block::AnswerSpace{lines}=b{Some(*lines as u32)}else{None}).sum::<u32>();
    assert_eq!(budgets,6);assert!(table.rows[0].iter().all(|c|matches!(c.content.as_slice(),[Block::Paragraph{..}])));
    let html=print_html(&doc).unwrap();assert_eq!(html.matches("<div class=\"answer-line\">").count(),6);assert!(html.contains("<msup>")&&html.contains("<mfrac>"));
    let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    assert_eq!(xml.matches("<w:tr>").count(),7);assert_eq!(xml.matches("w:line=\"312\"").count(),6);
    assert_eq!(xml.matches("<w:cantSplit").count(),7,"Every complete prompt and every individual working band stays intact");
}

#[test]
fn large_calculation_lists_keep_valid_atomic_rows_when_bands_would_exceed_the_table_limit(){
    let mut input=input();let cells="<div><p>计算x+y</p><div class=\"calculation-space\" data-answer-lines=\"30\"></div></div>".repeat(400);
    input.questions[0]["pages"]=json!([{"html":format!("<p>计算：</p><div class=\"calculation-items\" data-print-columns=\"1\">{cells}</div>")}]);
    let doc=ExportDocument::from_prepared(&input,&input.questions,"large-bands-test",&mut |_|panic!("no images")).unwrap();
    let table=doc.questions[0].blocks.iter().find_map(|b|if let Block::Table{value}=b{Some(value)}else{None}).unwrap();
    assert_eq!(table.rows.len(),400);assert!(table.rows.iter().flatten().all(|c|matches!(c.content.as_slice(),[Block::Paragraph{..},Block::AnswerSpace{lines:30}])));
}

#[test]
fn unsupported_formula_reports_selected_position_original_number_and_identity() {
    let mut input=input();
    input.questions[0]["pages"]=json!([{"html":"<p><math><maction><mi>x</mi></maction></math></p>"}]);
    let before=input.questions.clone();
    let error=ExportDocument::from_prepared(&input,&input.questions,"test",&mut |_|panic!("no image")).unwrap_err().to_string();
    for detail in ["导出第1题","原题号 11","synthetic:stable","maction"] {assert!(error.contains(detail),"{error}");}
    assert_eq!(before,input.questions);
}

#[test]
fn english_sentence_periods_apply_to_body_math_and_answers_without_mutating_source() {
    let mut input = input();
    input.request.teacher = true;
    input.questions[0]["pages"] = json!([{"html":"<p>计算。<math><mtext>结论。</mtext></math></p><div class=\"calculation-items\" data-print-columns=\"1\"><div>求值。</div></div>"}]);
    input.questions[0]["answer_html"] = "<p>答案。</p>".into();
    let before = input.questions.clone();
    let document = ExportDocument::from_prepared(&input, &input.questions, "build", &mut |_| {
        panic!("no image")
    })
    .unwrap();
    let html = print_html(&document).unwrap();
    assert!(!html.contains('。'));
    assert!(html.contains("结论."));
    assert!(html.contains("答案."));
    assert_eq!(input.questions, before);
    let bytes = docx_bytes(&document).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    use std::io::Read;
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(!xml.contains('。'));
    assert!(xml.contains("<w:keepNext"));
}
#[test]
fn prepared_real_records_become_the_existing_document_without_losing_table_math_picture_or_calculations()
 {
    let input = input();
    let before = input.questions.clone();
    let bytes = png();
    let mut calls = vec![];
    let document =
        ExportDocument::from_prepared(&input, &input.questions, "fixed-build", &mut |path| {
            calls.push(path.to_owned());
            Ok(bytes.clone())
        })
        .unwrap();
    assert_eq!(document.questions[0].stable_id, "synthetic:stable");
    assert_eq!(document.questions[0].original_number, "11");
    assert_eq!(document.questions[0].score, Some(8.));
    assert_eq!(document.generator_revision, "fixed-build");
    assert_eq!(calls, vec!["/assets/approved.png"]);
    assert_eq!(input.questions, before);
    assert!(document.questions[0].answer.is_none());
    assert!(
        document.questions[0]
            .blocks
            .iter()
            .any(|block| matches!(block,Block::Table{value} if value.role==TableRole::Data))
    );
    assert!(
        document.questions[0].blocks.iter().any(
            |block| matches!(block,Block::Table{value} if value.role==TableRole::Calculations)
        )
    );
    let html = print_html(&document).unwrap();
    assert!(html.contains("<mfrac>"));
    assert!(html.contains("table-calculations"));
    assert!(!html.contains("原题审核答案"));
    assert!(!docx_bytes(&document).unwrap().is_empty());
}

#[test]
fn shared_figure_batches_keep_captions_and_balanced_question_groups() {
    let mut input = input();
    input.questions[0]["_figure_batch_start"] = true.into();
    input.questions[0]["pages"] = json!([{"html":"<p>短题。</p>"}]);
    let mut last = input.questions[0].clone();
    last["id"] = 8.into();
    last["source_key"] = "synthetic:other".into();
    last["_figure_batch_start"] = false.into();
    last["_figure_batch_end"] = true.into();
    last["pages"] = json!([{"html":"<p>填空。</p><div class=\"shared-figure-row\"><div class=\"figure-group\" data-print-width-mm=\"30\"><img src=\"/assets/a\" data-print-width-mm=\"30\"><p class=\"figure-caption\">题图。</p></div></div>"}]);
    input.questions.push(last);
    let document =
        ExportDocument::from_prepared(&input, &input.questions, "build", &mut |_| Ok(png()))
            .unwrap();
    assert!(document.questions[0].figure_group_start);
    assert!(document.questions[1].figure_group_end);
    let html = print_html(&document).unwrap();
    assert_eq!(html.matches("<div class=\"figure-batch\">").count(), 1);
    assert!(html.contains("<p class=\"figure-caption\">"));
    assert!(html.contains("题图."));
    let bytes = docx_bytes(&document).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    use std::io::Read;
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains("<w:jc w:val=\"right\""));
    assert!(xml.contains("<w:jc w:val=\"center\""));
    assert!(xml.contains("<w:keepNext"));
    assert!(xml.contains("题图."));
    let mut invalid = document.clone();
    invalid.questions[1].figure_group_end = false;
    assert!(invalid.validate().is_err());
}
#[test]
fn teacher_answers_need_no_review_and_short_question_spaces_are_applied_to_export_copies() {
    let mut input = input();
    input.request.teacher = true;
    let bytes = png();
    let document =
        ExportDocument::from_prepared(
            &input,
            &input.questions,
            "build",
            &mut |_| Ok(bytes.clone()),
        )
        .unwrap();
    assert!(document.questions[0].answer.is_some());
    let mut prepared = input.questions.clone();
    prepared[0]["answer_reviewed"] = false.into();
    prepared[0]["question_type"] = "填空题".into();
    prepared[0]["answer_space"] = 2.into();
    let document =
        ExportDocument::from_prepared(&input, &prepared, "build", &mut |_| Ok(bytes.clone()))
            .unwrap();
    assert!(document.questions[0].answer.is_some(), "the teacher edition prints answers without a separate review");
    assert_eq!(document.questions[0].answer_lines, 0);
    prepared[0]["answer_html"] = " ".into();
    let document =
        ExportDocument::from_prepared(&input, &prepared, "build", &mut |_| Ok(bytes.clone()))
            .unwrap();
    let missing_blocks = &document.questions[0].answer.as_ref().expect("teacher edition surfaces missing answer notice").blocks;
    assert_eq!(missing_blocks.len(), 1);
    assert!(print_html(&document).unwrap().contains("【暂无可用参考答案】"));
    let mut student_input = input.clone();
    student_input.request.teacher = false;
    let student_doc =
        ExportDocument::from_prepared(&student_input, &prepared, "build", &mut |_| Ok(bytes.clone()))
            .unwrap();
    assert!(student_doc.questions[0].answer.is_none());
    let none: Vec<Value> = vec![];
    assert!(
        ExportDocument::from_prepared(&input, &none, "build", &mut |_| Ok(bytes.clone())).is_err()
    );
}

#[test]
fn semantic_blanks_remain_one_editable_answer_site_in_both_outputs() {
    let mut input = input();
    input.questions[0]["pages"] = json!([{"html":"<p>结果为<span class=\"blank\" data-blank-width-mm=\"24\"></span>，见<span data-math-role=\"abbreviation\" mathvariant=\"normal\">P117</span>。</p>"}]);
    input.questions[0]["question_type"] = "填空题".into();
    let document = ExportDocument::from_prepared(&input, &input.questions, "build", &mut |_| {
        panic!("no assets in this sample")
    })
    .unwrap();
    assert!(document.questions[0].blocks.iter().any(|block|matches!(block,Block::Paragraph{content} if content.iter().any(|part|matches!(part,math_bank_render::Inline::Blank{width_mm} if *width_mm==24.)))));
    assert!(print_html(&document).unwrap().contains("width:24mm"));
    let bytes = docx_bytes(&document).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    use std::io::Read;
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains("w:fitText"));
    assert!(xml.contains("<w:u w:val=\"single\""));
}

#[test]
fn common_preparation_keeps_physical_prose_and_figure_columns_in_the_document() {
    use math_bank_core::{
        export_tree::Node, print_content::prepare_print_questions, print_rules::PrintMetrics,
    };
    struct Metrics;
    impl PrintMetrics for Metrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Some(text.chars().count() as f64 * font)
        }
        fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
            Some((font, font))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
            Some((200., 100.))
        }
    }
    let mut input = input();
    input.questions[0]["stem_html"] =
        "<p>短正文</p><div class=\"figure-group\"><img src=\"/assets/wide\"></div>".into();
    input.questions[0].as_object_mut().unwrap().remove("pages");
    let prepared =
        prepare_print_questions(&input.questions, &input.settings, &Metrics, &mut |_| {
            panic!("no historical panel")
        })
        .unwrap();
    let document =
        ExportDocument::from_prepared(&input, &prepared.questions, "build", &mut |_| Ok(png()))
            .unwrap();
    let table = document.questions[0]
        .blocks
        .iter()
        .find_map(|block| {
            if let Block::Table { value } = block {
                Some(value)
            } else {
                None
            }
        })
        .unwrap();
    assert!(table.columns_mm.iter().zip([126.,3.,46.]).all(|(a,b)|(a-b).abs()<1e-6));
    assert_eq!(table.role,TableRole::Layout);
    assert!(print_html(&document).unwrap().contains(&format!("width:{}mm",table.columns_mm[0])));
    assert!(!docx_bytes(&document).unwrap().is_empty());
    input.questions[0]["pages"] = json!([{"html":"<div class=\"print-figure-line\"><div class=\"figure-group\" data-print-width-mm=\"30\"><img src=\"/assets/a\" data-print-width-mm=\"30\"></div><div class=\"figure-group\" data-print-width-mm=\"44\"><img src=\"/assets/b\" data-print-width-mm=\"44\"></div></div>"}]);
    let document =
        ExportDocument::from_prepared(&input, &input.questions, "build", &mut |_| Ok(png()))
            .unwrap();
    let table = document.questions[0]
        .blocks
        .iter()
        .find_map(|block| {
            if let Block::Table { value } = block {
                Some(value)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(table.columns_mm.iter().sum::<f64>(),175.);
    assert_eq!(table.columns_mm[1],4.);
    assert!(((table.columns_mm[0]-30.)-(table.columns_mm[2]-44.)).abs()<1e-9,"The physical group must have equal outer canvas margins");
}

#[test]
fn rows_distribute_logical_subfigure_slots_and_center_original_images_in_both_formats(){
    use std::io::{Cursor,Read};
    let mut composite=Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(200,100,image::Rgba([0,0,0,255]))).write_to(&mut composite,image::ImageFormat::Png).unwrap();
    let composite=composite.into_inner();let ordinary=png();
    for row_class in ["shared-figure-row","print-figure-line"]{for identity in ["original","renamed"]{
        let mut input=input();
        input.questions[0]["pages"]=json!([{"html":format!("<p>原条件.</p><div class=\"{row_class}\"><div class=\"figure-group\" data-print-width-mm=\"34\"><img src=\"/assets/{identity}-first\" data-print-width-mm=\"34\"><p class=\"figure-caption\">甲</p></div><div class=\"figure-group\" data-print-width-mm=\"34\"><img src=\"/assets/{identity}-second\" data-print-width-mm=\"34\"><p class=\"figure-caption\">乙</p></div><div class=\"figure-group\" data-print-width-mm=\"68\"><img src=\"/assets/{identity}-composite\" data-print-width-mm=\"68\" data-print-role=\"composite\" data-print-panel-rows=\"1\" data-print-panel-columns=\"2\"><p class=\"figure-caption\">丙</p></div></div>")}]);
        let before=input.questions.clone();
        let document=ExportDocument::from_prepared(&input,&input.questions,"spread-test",&mut |src|Ok(if src.ends_with("composite"){composite.clone()}else{ordinary.clone()})).unwrap();
        let table=document.questions[0].blocks.iter().find_map(|b|if let Block::Table{value}=b{Some(value)}else{None}).unwrap();
        assert_eq!(table.columns_mm.iter().sum::<f64>(),175.);
        assert_eq!((table.columns_mm[1],table.columns_mm[3]),(4.,4.));
        assert!(((table.columns_mm[0]-34.)-(table.columns_mm[4]-68.)).abs()<1e-9,"Logical weighting must still center the complete physical group");
        let figures=table.rows[0].iter().flat_map(|c|&c.content).filter_map(|b|if let Block::Figure{value}=b{Some(value)}else{None}).collect::<Vec<_>>();
        assert_eq!(figures.iter().map(|f|f.width_mm).collect::<Vec<_>>(),vec![34.,34.,68.]);
        assert_eq!(figures[0].png,ordinary);assert_eq!(figures[2].png,composite);
        let html=print_html(&document).unwrap();assert!(html.contains("width:175mm"));assert!(html.contains(".table-figures figure { text-align:center; }"));
        let bytes=docx_bytes(&document).unwrap();let mut zip=zip::ZipArchive::new(Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
        assert_eq!(xml.matches("<w:drawing>").count(),3);
        for paragraph in xml.split("<w:p>").skip(1).filter_map(|p|p.split("</w:p>").next()).filter(|p|p.contains("<w:drawing>")){
            assert!(paragraph.contains("<w:jc w:val=\"center\""));
        }
        assert_eq!(input.questions,before);
    }}
}

#[test]
fn legacy_fraction_and_inline_numbers_survive_both_formats_without_changing_source(){
    let mut input=input();
    input.request.teacher=false;
    input.questions[0]["pages"]=json!([{"html":"<p>以大于 <span class=\"fraction\"><span>1</span><span>2</span></span><i>DE</i> 的长度作弧.</p><div class=\"options\" data-print-columns=\"2\"><div>A. 一个条件</div><div>B. 另一个条件</div></div>"}]);
    let before=input.questions.clone();
    let document=ExportDocument::from_prepared(&input,&input.questions,"fraction-test",&mut |_|panic!("no images")).unwrap();
    let html=print_html(&document).unwrap();assert!(html.contains("<mfrac>"));assert!(!html.contains("第 1 题"));
    let bytes=docx_bytes(&document).unwrap();let mut z=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();
    use std::io::Read;z.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    assert!(xml.contains("<m:f>"));assert!(xml.contains(">1. （8分）</w:t>"));
    assert!(!xml.contains("w:pStyle w:val=\"QuestionHeading\""));assert!(!xml.contains("<w:tbl>"));assert!(xml.contains("<w:tabs>"));
    assert_eq!(input.questions,before);
}

#[test]
fn authored_imports_apply_composite_print_metadata_without_a_local_edit_flag(){
    use math_bank_core::{export_tree::Node,print_rules::PrintMetrics,print_content::prepare_print_questions,course_merge::compatibility_pages};
    struct Metrics;
    impl PrintMetrics for Metrics{
        fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count()as f64*font)}
        fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{Some((200.,100.))}
    }
    let mut input=input();let q=&mut input.questions[0];
    q["course_layout"]=json!([{"id":"authored","layout":"authored","html":"<p>两幅组合图的条件.</p><div class=\"figure-group\" data-figure-id=\"two-panels\"><img src=\"/assets/panels.png\"></div>","figures":[{"id":"two-panels","src":"/assets/panels.png"}]}]);
    q["pages"]=compatibility_pages(q["course_layout"].as_array().unwrap()).unwrap();q["body_edited"]=false.into();
    q["print_layout"]=json!({"figures":[{"id":"two-panels","role":"composite","complexity":"standard","panel_grid":{"rows":1,"columns":2}}]});
    let before=input.questions.clone();
    let prepared=prepare_print_questions(&input.questions,&input.settings,&Metrics,&mut |_|panic!("no old panels")).unwrap();
    assert!(prepared.questions[0]["stem_html"].as_str().unwrap().contains("data-print-width-mm=\"80\""));
    assert_eq!(input.questions,before);
}
