use math_bank_core::{export_tree::Node,print_rules::PrintMetrics};
use math_bank_render::{Block,ExportDocument,Inline,Table,TableCell,TableRole,TextStyle,fit_print_pages,prototype_document};

struct Metrics(bool);
#[test]
fn progress_callbacks_preserve_the_complete_output_and_report_real_work(){
    use math_bank_render::{fit_print_pages_for_output,fit_print_pages_for_output_with_progress,docx_bytes,print_html,AutoFigure,QuestionKind};
    let mut original=fixture(30.,"Figure label");
    original.questions[0].blocks.insert(0,Block::Paragraph{content:vec![Inline::Text{text:"Complete condition".into(),style:TextStyle::Normal}]});
    original.questions[1].blocks=original.questions[0].blocks.clone();
    for q in &mut original.questions{q.kind=QuestionKind::Choice;q.allow_neighbour_flow=true;}
    original.auto_figures=vec![AutoFigure{question:0,horizontal_units:1},AutoFigure{question:1,horizontal_units:1}];
    let mut plain=original.clone();let expected=fit_print_pages_for_output(&mut plain,&Metrics(true),true);
    let mut observed=original;let mut events=vec![];
    let report=fit_print_pages_for_output_with_progress(&mut observed,&Metrics(true),true,&mut |p|events.push((p.stage,p.percent,p.done,p.total)));
    assert_eq!(observed,plain);assert_eq!(report,expected);
    assert_eq!(docx_bytes(&observed).unwrap(),docx_bytes(&plain).unwrap());assert_eq!(print_html(&observed).unwrap(),print_html(&plain).unwrap());
    assert!(events.len()>10);assert!(events.windows(2).all(|p|p[0].1<=p[1].1));
    assert!(events.iter().any(|p|p.0=="比较图文布局"&&p.2>0));
    assert_eq!(events.last().unwrap().1,100);
}
impl PrintMetrics for Metrics{
    fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{self.0.then(||text.chars().map(|c|if c.is_ascii(){font*0.5}else{font}).sum())}
    fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{self.0.then_some(font*1.3)}
    fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{self.0.then_some((font,font*1.2))}
    fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
}
fn fixture(height:f64,caption:&str)->ExportDocument{
    let mut doc=prototype_document();doc.questions.truncate(1);doc.mode=math_bank_render::PrintMode::Student;doc.title="Independent print test".into();
    let mut picture=doc.questions[0].blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.clone())}else{None}).unwrap();
    picture.width_mm=20.;picture.height_mm=height;
    let mut last=doc.questions[0].clone();last.stable_id="another-identity".into();last.answer=None;last.answer_lines=0;
    let cell=|height:f64|{let mut image=picture.clone();image.width_mm=30.;image.height_mm=height;TableCell{content:vec![Block::Figure{value:image},Block::Caption{content:vec![Inline::Text{text:caption.into(),style:TextStyle::Normal}]}],column_span:1,row_span:1,header:false}};
    last.blocks=vec![Block::Paragraph{content:vec![Inline::Text{text:"Given the diagram, calculate the result.".into(),style:TextStyle::Normal}]},Block::Table{value:Table{role:TableRole::Figures,caption: None, columns_mm:vec![87.5,87.5],rows:vec![vec![cell(34.),cell(13.)]]}}];
    doc.questions[0].answer=None;doc.questions[0].answer_lines=0;doc.questions[0].blocks=vec![Block::Figure{value:picture}];doc.questions.push(last);for q in &mut doc.questions{q.tail_policy=math_bank_render::TailPolicy::AutoFigures;}doc
}
fn sizes(doc:&ExportDocument)->Vec<(f64,f64,Vec<u8>)>{
    fn collect(blocks:&[Block],out:&mut Vec<(f64,f64,Vec<u8>)>){for b in blocks{match b{Block::Figure{value}=>out.push((value.width_mm,value.height_mm,value.png.to_vec())),Block::Table{value}=>for c in value.rows.iter().flatten(){collect(&c.content,out)},_=>{}}}}
    let mut result=vec![];collect(&doc.questions[1].blocks,&mut result);result
}
#[test]
fn comfortable_and_unknown_geometry_leave_the_export_unchanged(){
    for (height,known) in [(150.,true),(204.,false)]{
        let mut doc=fixture(height,"Figure label");let before=doc.clone();fit_print_pages(&mut doc,&Metrics(known));assert_eq!(doc,before);
    }
    // A nearly full-page diagram may need its surrounding gap tightened under
    // the title. Both diagrams and their original dimensions must survive.
    let mut tall = fixture(230., "Figure label");
    let original = tall.clone();
    fit_print_pages(&mut tall, &Metrics(true));
    for q in &mut tall.questions { q.spacing_reduction = 0; }
    assert_eq!(tall, original);
    struct NoHeight;
    impl PrintMetrics for NoHeight{
        fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Metrics(true).text_width_pt(text,font)}
        fn math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{Metrics(true).math_size_pt(node,font)}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    let mut doc=fixture(200.,"Label");let before=doc.clone();fit_print_pages(&mut doc,&NoHeight);assert_eq!(doc,before,"Widths alone cannot confirm page capacity");
    struct Uncertain;
    impl PrintMetrics for Uncertain{
        fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Metrics(true).text_width_pt(text,font)}
        fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{Some(font*1.1)}
        fn text_height_with_baseline_pt(&self,_:&str,font:f64)->Option<f64>{Some(font*1.7)}
        fn math_size_pt(&self,node:&Node,font:f64)->Option<(f64,f64)>{Metrics(true).math_size_pt(node,font)}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    let mut uncertain=false;
    for step in 720..=840{
        let mut doc=fixture(f64::from(step)/4.,"Label");for q in &mut doc.questions{q.tail_policy=math_bank_render::TailPolicy::Protected;}let before=doc.clone();let report=fit_print_pages(&mut doc,&Uncertain);
        if report["whole_page_tail"]["trace"].as_array().is_some_and(|ts|ts.iter().any(|t|t["after_page"][0]!=t["after_page"][1])){
            assert_eq!(doc,before,"A protected legacy model must remain unchanged even when readers disagree");
            uncertain=true;break;
        }
    }
    assert!(uncertain,"Exercise disagreement between natural and conservative font budgets");
}
#[test]
fn page_tail_uses_spacing_before_bounded_uniform_scaling_and_preserves_content(){
    let(mut compact_only,mut scaled)=(false,false);
    for step in 640..=900{
        let mut doc=fixture(f64::from(step)/4.,"Diagram label");let before=doc.clone();let report=fit_print_pages(&mut doc,&Metrics(true));
        if report["whole_page_tail"]["adjustments"].as_array().unwrap().is_empty(){continue;}
        let original=sizes(&before);let current=sizes(&doc);let scale=current[0].0/original[0].0;
        assert!((0.9-1e-9..=1.).contains(&scale));
        for (new,old) in current.iter().zip(&original){assert!((new.0/old.0-scale).abs()<1e-9);assert!((new.1/old.1-scale).abs()<1e-9);assert_eq!(new.2,old.2);}
        assert_eq!(doc.questions[1].blocks[0],before.questions[1].blocks[0]);assert_eq!(doc.questions[1].answer_lines,before.questions[1].answer_lines);
        if scale==1.{compact_only=true}else{scaled=true;}
        let mut renamed=before.clone();renamed.questions[1].stable_id="new-name".into();renamed.questions[1].original_number="999".into();let renamed_report=fit_print_pages(&mut renamed,&Metrics(true));assert_eq!(sizes(&renamed),current);assert_eq!(renamed_report,report);
        let fitted=doc.clone();fit_print_pages(&mut doc,&Metrics(true));assert_eq!(doc,fitted,"A shared export plan must be idempotent");
    }
    assert!(compact_only,"A marginal row should fit by reducing spacing alone");assert!(scaled,"A slightly tighter row should use at most ten percent scaling");
}
#[test]
fn wrapped_captions_and_explicit_page_breaks_are_accounted_for(){
    let mut short=fixture(203.,"Label");let mut long=fixture(203.,&"Wrapped caption ".repeat(18));
    fit_print_pages(&mut short,&Metrics(true));fit_print_pages(&mut long,&Metrics(true));
    assert_eq!(sizes(&long),sizes(&fixture(203.,"Label")),"A caption too tall to recover cannot justify shrinking its picture");
    let mut fresh=fixture(203.,"Label");fresh.questions[1].blocks.insert(0,Block::PageBreak);let before=fresh.clone();fit_print_pages(&mut fresh,&Metrics(true));assert_eq!(fresh,before);
    let mut mixed=fixture(194.,"Short");
    if let Block::Table{value}=&mut mixed.questions[1].blocks[1]{
        value.rows[0][1].content[1]=Block::Caption{content:vec![Inline::Text{text:"Wrapped caption ".repeat(8),style:TextStyle::Normal}]};
    }
    let before=mixed.clone();fit_print_pages(&mut mixed,&Metrics(true));
    assert_eq!(mixed,before,"The tallest picture and the longest caption belong to separate shared rows; their heights must both fit");
}

#[test]
fn compact_decisions_reach_both_outputs_without_altering_the_picture_bytes(){
    use std::io::Read;
    let mut outputs=std::collections::BTreeMap::new();
    for step in 640..=900{
        let mut doc=fixture(f64::from(step)/4.,"Diagram label");
        doc.questions[1].blocks.insert(0,Block::Paragraph{content:vec![Inline::Text{text:"An additional independent condition.".into(),style:TextStyle::Normal}]});
        let before=sizes(&doc);let report=fit_print_pages(&mut doc,&Metrics(true));
        if report["whole_page_tail"]["adjustments"].as_array().unwrap().is_empty(){continue;}
        let name=if sizes(&doc)[0].0==before[0].0{"spacing"}else{"scaled"};
        if outputs.contains_key(name){continue;}
        let html=math_bank_render::print_html(&doc).unwrap();assert!(html.contains("compact-print"));
        assert!(html.contains("--tail-before"),"PDF tightens the gap before the affected question, not after an unrelated following question");
        let bytes=math_bank_render::docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
        assert!(xml.contains("w:spacing"));
        assert!(xml.contains("</w:tbl><w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"20\""),"The final table must not acquire a full-size implicit paragraph");
        let mut picture=vec![];zip.by_name("word/media/image2.png").unwrap().read_to_end(&mut picture).unwrap();assert_eq!(picture,before[0].2);
        if let Some(root)=std::env::var_os("MATH_BANK_PAGE_FIT_OUTPUTS"){
            let root=std::path::PathBuf::from(root);assert!(root.is_absolute());std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join(format!("{name}.docx")),bytes).unwrap();std::fs::write(root.join(format!("{name}.html")),html).unwrap();
            std::fs::write(root.join(format!("{name}-report.json")),serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        }
        outputs.insert(name,report);
        if outputs.len()==2{break;}
    }
    assert_eq!(outputs.len(),2);
}
