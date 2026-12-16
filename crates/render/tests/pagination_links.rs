use math_bank_render::{Block, ExportDocument, Inline, QuestionKind, Table, TableCell, TableRole, TextStyle, docx_bytes, prototype_document};
use std::io::Read;

fn p(text: &str) -> Block { Block::Paragraph { content: vec![Inline::Text { text: text.into(), style: TextStyle::Normal }] } }
fn cell(content: Vec<Block>) -> TableCell { TableCell { content, column_span: 1, row_span: 1, header: false } }
fn xml(doc: &ExportDocument) -> String {
    let bytes=docx_bytes(doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut result=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut result).unwrap();result
}
fn paragraph<'a>(xml: &'a str, marker: &str) -> &'a str {
    let at=xml.find(marker).unwrap();let start=xml[..at].rfind("<w:p>").unwrap();let end=at+xml[at..].find("</w:p>").unwrap();&xml[start..end]
}

#[test]
fn measured_question_keeps_reading_together_but_releases_working_lines_and_oversize_bodies() {
    use math_bank_core::{export_tree::Node, print_rules::PrintMetrics};
    struct Metrics;
    impl PrintMetrics for Metrics {
        fn text_width_pt(&self, s: &str, f: f64) -> Option<f64> { Some(s.chars().count() as f64 * f) }
        fn text_height_pt(&self, _: &str, f: f64) -> Option<f64> { Some(f * 1.2) }
        fn math_size_pt(&self, _: &Node, f: f64) -> Option<(f64, f64)> { Some((f, f)) }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> { None }
    }
    let mut source = prototype_document();
    let mut q = source.questions[0].clone();
    q.answer = None;
    q.answer_lines = 0;
    q.kind = QuestionKind::Solution;
    let mut fig = q.blocks.iter().find_map(|b| match b {
        Block::Figure { value } => Some(value.clone()), _ => None,
    }).unwrap();
    fig.height_mm = 60.;
    fig.width_mm = 32.;
    q.blocks = vec![p("READING_START"), p("(1) FIRST_TASK"), Block::Figure { value: fig }, p("(2) READING_END"),
        Block::AnswerSpace { lines: 16 }];
    q.answer_lines = 12;
    let mut long = q.clone();
    long.blocks = (0..80).map(|i| p(&format!("LONG_READING_PART_{i}"))).collect();
    long.answer_lines = 0;
    let mut forced = q.clone();
    forced.blocks = vec![p("FORCED_FIRST"), Block::PageBreak, p("FORCED_SECOND")];
    forced.answer_lines = 0;
    let mut before = q.clone();
    before.answer_lines = 0;
    before.blocks = vec![p("PRECEDING"), Block::FlowBox { content: vec![], height_mm: 105., gap_before_mm: 0. }];
    source.questions = vec![before, q, long, forced];
    for office in [true, false] {
        let mut doc = source.clone();
        let report = math_bank_render::LayoutEngine::default().layout(&mut doc, &Metrics, None, office, &mut |_| {}).unwrap();
        let profile = &report["layout_audit"]["profiles"][usize::from(!office)];
        let pages = profile["question_pages"].as_array().unwrap();
        assert_eq!(pages[1][0], pages[1][1], "{profile}");
        assert!(pages[1][2].as_u64() > pages[1][1].as_u64(), "{profile}");
        assert!(pages[2][1].as_u64() > pages[2][0].as_u64(), "{profile}");
        assert!(doc.questions[1].keep_question_body);
        assert!(!doc.questions[2].keep_question_body && !doc.questions[3].keep_question_body);
        assert_eq!(doc.questions[1].blocks, source.questions[1].blocks);
        let out = xml(&doc);
        let start = out.find("READING_START").unwrap();
        let end = out.find("READING_END").unwrap();
        let row = out[..start].rfind("<w:tr>").unwrap();
        assert!(out[row..start].contains("<w:cantSplit"));
        assert!(!out[start..end].contains("</w:tr>"));
        let tail = &out[end..out.find("LONG_READING_PART_0").unwrap()];
        assert!(tail.find("</w:tr>").unwrap() < tail.find("w:line=\"312\"").unwrap());
        assert_eq!(tail.matches("w:line=\"312\"").count(), 28);
        assert!(!paragraph(&out, "LONG_READING_PART_1<").contains("w:keepNext"));
        let html = math_bank_render::print_html(&doc).unwrap();
        assert!(html.contains("class=\"question-body-keep\""));
        assert!(html[html.find("READING_END").unwrap()..].contains("</p></div><div class=\"answer-space\">"));
    }
}
#[test]
fn a_page_end_caption_can_drop_only_its_decorative_after_space(){
    let mut d=prototype_document();let mut q=d.questions.remove(0);
    let figure=q.blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.clone())}else{None}).unwrap();
    q.kind=QuestionKind::Choice;q.tail_policy=math_bank_render::TailPolicy::AutoFigures;q.answer=None;q.answer_lines=0;q.figure_group_start=true;q.figure_group_end=true;q.keep_figure_group=true;
    q.blocks=vec![p("AUTOMATIC_STEM"),Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![175.],rows:vec![vec![cell(vec![Block::Figure{value:figure},Block::Caption{content:vec![Inline::Text{text:"END_CAPTION".into(),style:TextStyle::Normal}]}])]]}}];
    let mut after=q.clone();after.figure_group_start=false;after.figure_group_end=false;after.keep_figure_group=false;after.blocks=vec![p("FOLLOWER")];d.questions=vec![q,after];
    let normal=xml(&d);assert!(paragraph(&normal,"END_CAPTION").contains("w:after=\"113\""));
    d.questions[0].trim_figure_tail=true;let trimmed=xml(&d);assert!(paragraph(&trimmed,"END_CAPTION").contains("w:after=\"0\""));
    assert_eq!(paragraph(&normal,"AUTOMATIC_STEM"),paragraph(&trimmed,"AUTOMATIC_STEM"));assert_eq!(paragraph(&normal,"FOLLOWER"),paragraph(&trimmed,"FOLLOWER"));
    assert!(math_bank_render::print_html(&d).unwrap().contains("trim-figure-tail"));
    d.questions[0].answer_lines=3;assert!(d.validate().is_err(),"Working budgets cannot lose their final spacing through this flag");
}
#[test]
fn measured_shared_row_keeps_stems_with_figures_but_not_the_following_question(){
    let mut d=prototype_document();d.questions.truncate(1);let mut q=d.questions[0].clone();
    let picture=q.blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.clone())}else{None}).unwrap();
    q.kind=QuestionKind::Choice;q.answer=None;q.answer_lines=0;q.blocks=vec![p("FIRST_SHARED_STEM")];q.figure_group_start=true;q.keep_figure_group=true;
    let mut last=q.clone();last.figure_group_start=false;last.keep_figure_group=false;last.figure_group_end=true;
    last.blocks=vec![p("LAST_SHARED_STEM"),Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![87.5,87.5],rows:vec![vec![cell(vec![Block::Figure{value:picture.clone()}]),cell(vec![Block::Figure{value:picture}])]]}}];
    let mut after=last.clone();after.figure_group_end=false;after.blocks=vec![p("FOLLOWING_STEM")];d.questions=vec![q,last,after];
    let out=xml(&d);assert!(paragraph(&out,"FIRST_SHARED_STEM").contains("w:keepNext"));assert!(paragraph(&out,"LAST_SHARED_STEM").contains("w:keepNext"));assert!(!paragraph(&out,"FOLLOWING_STEM").contains("w:keepNext"));
}
#[test]
fn flow_box_gap_is_applied_once_and_does_not_leak_to_following_content(){
    let mut d=prototype_document();d.questions.truncate(1);d.questions[0].answer_lines=0;d.questions[0].answer=None;
    d.questions[0].blocks=vec![p("OUTSIDE_BEFORE"),Block::FlowBox{content:vec![p("FLOW_FIRST"),p("FLOW_SECOND")],height_mm:80.,gap_before_mm:2.},p("OUTSIDE_AFTER")];
    let out=xml(&d);
    assert!(paragraph(&out,"FLOW_FIRST").contains("w:before=\"113\""));
    assert!(paragraph(&out,"FLOW_SECOND").contains("w:before=\"0\""));
    for marker in ["FLOW_FIRST","FLOW_SECOND"]{assert!(paragraph(&out,marker).contains("w:after=\"0\""));assert!(!paragraph(&out,marker).contains("w:lineRule=\"exact\""));}
    assert!(!paragraph(&out,"OUTSIDE_AFTER").contains("w:line=\"288\""));
    let html=math_bank_render::print_html(&d).unwrap();assert!(html.contains("padding-top:2mm"));assert!(!html.contains("min-height:80mm"));
}
#[test]
fn free_picture_rows_do_not_pull_the_last_subtask_onto_their_page(){
    for kind in [QuestionKind::Choice,QuestionKind::Fill,QuestionKind::Solution]{
        let mut d=prototype_document();d.questions.truncate(1);d.questions[0].kind=kind;d.questions[0].answer=None;d.questions[0].answer_lines=0;
        let picture=d.questions[0].blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.clone())}else{None}).unwrap();
        let panel=cell(vec![Block::Figure{value:picture},Block::Caption{content:vec![Inline::Text{text:"PICTURE_CAPTION".into(),style:TextStyle::Normal}]}]);
        d.questions[0].blocks=vec![p("QUESTION_PROMPT"),p("(1)FIRST_TASK"),p("(2)LAST_TASK"),Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![80.,95.],rows:vec![vec![panel.clone(),panel]]}}];
        let out=xml(&d);assert!(!paragraph(&out,"LAST_TASK").contains("w:keepNext"));
        assert!(out.contains("<w:cantSplit"),"Only the picture/caption rows are atomic");
        let html=math_bank_render::print_html(&d).unwrap();assert!(!html.split('}').any(|rule|rule.split_once('{').is_some_and(|(selector,body)|selector.contains(".question p:has(+.table-figures)")&&body.contains("break-after:avoid"))));
        assert!(html.contains(".question.flow-short>p:first-child { break-after:auto; orphans:2; }"));
        let original=out;d.questions[0].stable_id="other-identity".into();d.questions[0].original_number="987".into();assert_eq!(original,xml(&d));
    }
}
#[test]
fn short_flow_picture_tail_shares_clearance_only_with_ordinary_short_followers(){
    use math_bank_render::{ShortQuestionFlow,Block};
    for kind in [QuestionKind::Choice,QuestionKind::Fill]{
        let mut d=prototype_document();d.questions.truncate(1);
        let picture=d.questions[0].blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.clone())}else{None}).unwrap();
        let mut q=d.questions[0].clone();q.kind=kind;q.answer=None;q.answer_lines=0;q.allow_neighbour_flow=true;q.flow_context="same".into();q.blocks=vec![p("OWNER_BODY")];
        d.questions=vec![q.clone(),q];d.questions[1].blocks=vec![p("AFTER_FLOW")];
        let mut image=cell(vec![Block::Figure{value:picture},Block::Caption{content:vec![Inline::Text{text:"OWNER_CAPTION".into(),style:TextStyle::Normal}]}]);image.row_span=2;
        let mut gap=cell(vec![]);gap.row_span=2;
        d.short_flows=vec![ShortQuestionFlow{first:0,count:1,owner_offset:0,borrowed_above:0,borrowed_below:0,existing_space:true,prefix:vec![Block::FlowBox{content:vec![],height_mm:3.,gap_before_mm:0.}],suffix:vec![],table:Table{role:TableRole::FlowGrid,caption:None,columns_mm:vec![130.,3.,42.],rows:vec![vec![cell(vec![Block::FlowBox{content:vec![p("OWNER_BODY")],height_mm:6.,gap_before_mm:0.}]),gap,image],vec![cell(vec![Block::FlowBox{content:vec![],height_mm:23.456,gap_before_mm:0.}])]]}}];
        for boundary in ["same","trailing-heading","solution","section","page","manual"]{
            let mut copy=d.clone();
            match boundary{"trailing-heading"=>copy.questions[1].blocks.push(p("三、解答题")),"solution"=>copy.questions[1].kind=QuestionKind::Solution,"section"=>copy.questions[1].flow_context="different".into(),"page"=>copy.questions[1].blocks.insert(0,Block::PageBreak),"manual"=>copy.questions[1].allow_neighbour_flow=false,_=>{}}
            let joined=matches!(boundary,"same"|"trailing-heading");
            let out=xml(&copy);let next=paragraph(&out,"AFTER_FLOW");
            assert!(next.contains(if joined{"w:before=\"0\""}else{"w:before=\"160\""}),"{boundary}: {next}");
            assert!(out.contains("w:line=\"170\""),"Explicit prefix space must remain");
            assert_eq!(out.contains("w:line=\"1330\""),!joined,"Only an ordinary short follower consumes the planning tail");
            assert!(paragraph(&out,"OWNER_CAPTION").contains("w:after=\"0\""));
            assert_eq!(out.matches("OWNER_BODY").count(),1);
            let html=math_bank_render::print_html(&copy).unwrap();
            assert_eq!(html.contains("class=\"question flow-short flow-tail-join\""),joined);
            assert_eq!(html.contains("min-height:23.456mm"),!joined);
            copy.validate().unwrap();
        }
        let mut no_filler=d.clone();no_filler.short_flows[0].table.rows.pop();
        for c in &mut no_filler.short_flows[0].table.rows[0]{c.row_span=1;}
        assert!(paragraph(&xml(&no_filler),"AFTER_FLOW").contains("w:before=\"0\""),"A natural-height band also shares its existing end clearance");
        let mut flush_text=no_filler.clone();
        if let Block::FlowBox{height_mm,..}=&mut flush_text.short_flows[0].table.rows[0][0].content[0]{*height_mm=60.;}
        assert!(paragraph(&xml(&flush_text),"AFTER_FLOW").contains("w:before=\"160\""),"Text reaching past the picture bottom must keep normal leading on the next question");
        assert!(!math_bank_render::print_html(&flush_text).unwrap().contains("flow-short flow-tail-join"));
        let mut tiny_tail=d.clone();
        if let Block::FlowBox{height_mm,..}=&mut tiny_tail.short_flows[0].table.rows[1][0].content[0]{*height_mm=1.0;}
        assert!(paragraph(&xml(&tiny_tail),"AFTER_FLOW").contains("w:before=\"160\""),"Sub-leading overhang cannot replace the next question's leading gap");
        let before=xml(&d);for q in &mut d.questions{q.stable_id="renamed".into();q.original_number="981".into();}assert_eq!(before,xml(&d));
    }
}
#[test]
fn measured_single_line_solution_headings_follow_only_the_first_subquestion() {
    use math_bank_core::{export_tree::Node,print_rules::PrintMetrics};
    struct Metrics(bool);
    impl PrintMetrics for Metrics{
        fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{self.0.then(||text.chars().count()as f64*font)}
        fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{self.0.then_some(font)}
        fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{self.0.then_some((font,font))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    for kind in [QuestionKind::Solution,QuestionKind::Choice,QuestionKind::Fill]{
        for side in [false,true]{for case in ["short","long","ordinary","page","unknown","narrow"]{
            let mut d=prototype_document();d.questions.truncate(1);
            let q=&mut d.questions[0];q.kind=kind;q.answer_lines=0;q.answer=None;
            let heading=if case=="long"{"HEADLINE_".repeat(12)}else{"HEADLINE".into()};
            let first=if case=="ordinary"{p("ORDINARY_PARAGRAPH")}else{p("（1）FIRST_SUBQUESTION")};
            let mut body=vec![p(&heading),first,p("(2)LAST_SUBQUESTION")];
            if case=="page"{body.insert(1,Block::PageBreak);}
            q.blocks=if side{vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![if case=="narrow"{32.}else{130.},3.,42.],rows:vec![vec![cell(body),cell(vec![]),cell(vec![])]]}}]}else{body};
            let before=d.clone();let html=math_bank_render::print_html(&d).unwrap();
            math_bank_render::fit_print_pages(&mut d,&Metrics(case!="unknown"));
            let expected=kind==QuestionKind::Solution && !["long","ordinary","page","unknown"].contains(&case)&&!(side&&case=="narrow");
            assert_eq!(d.questions[0].keep_short_intro,expected,"{kind:?}, side={side}, {case}");
            assert_eq!(d.questions[0].blocks,before.questions[0].blocks);
            let out=xml(&d);assert_eq!(paragraph(&out,"HEADLINE").contains("w:keepNext"),expected);
            if case!="ordinary"{assert!(!paragraph(&out,"FIRST_SUBQUESTION").contains("w:keepNext"));}
            assert!(!paragraph(&out,"LAST_SUBQUESTION").contains("w:keepNext"));
            let native=math_bank_render::print_html(&d).unwrap();
            assert_eq!(native.contains("class=\"question keep-short-intro\""),expected);
            assert_eq!(html,native.replace("class=\"question keep-short-intro\"","class=\"question\""),"Only the measured opening contract changes; text and following subquestions stay intact");
            let once=d.clone();math_bank_render::fit_print_pages(&mut d,&Metrics(case!="unknown"));assert_eq!(d,once);
            let mut renamed=before;renamed.questions[0].stable_id="other".into();renamed.questions[0].original_number="999".into();
            math_bank_render::fit_print_pages(&mut renamed,&Metrics(case!="unknown"));assert_eq!(renamed.questions[0].keep_short_intro,expected);
        }}
    }
    let mut old=serde_json::to_value(prototype_document()).unwrap();old["questions"][0].as_object_mut().unwrap().remove("keep_short_intro");
    let old:ExportDocument=serde_json::from_value(old).unwrap();assert!(!old.questions[0].keep_short_intro);
}
#[test]
fn prose_openings_do_not_chain_a_long_body_to_subquestions() {
    for kind in [QuestionKind::Choice,QuestionKind::Fill,QuestionKind::Solution] {
        for side in [false,true] {
            for identity in ["first","renamed"] {
                let mut d=prototype_document();d.questions.truncate(1);let q=&mut d.questions[0];q.stable_id=identity.into();q.original_number="981".into();q.kind=kind;q.answer_lines=0;
                let body=vec![p(&format!("PROSE_{}", "完整正文条件与说明".repeat(35))),p("FIRST_SUBQUESTION"),p("LAST_SUBQUESTION")];
                q.blocks=if side{vec![Block::Table { value: Table { role:TableRole::Layout,caption:None,columns_mm:vec![130.,3.,42.],rows:vec![vec![cell(body),cell(vec![]),cell(vec![])]] } }]}else{body};
                let out=xml(&d);let first=paragraph(&out,"PROSE_");assert!(!first.contains("w:keepNext"));assert!(first.contains("w:widowControl"));assert!(!paragraph(&out,"FIRST_SUBQUESTION").contains("w:keepNext"));
            }
        }
    }
}

#[test]
fn internal_bracketed_stage_headings_keep_only_their_next_reading_start(){
    for title in ["【阶段甲】","【自定义应用】"]{for page in [false,true]{
        let mut d=prototype_document();d.questions.truncate(1);d.questions[0].answer=None;d.questions[0].answer_lines=0;
        let mut body=vec![p("PREVIOUS_READING"),p(title),p("(3)NEXT_TASK"),p("FINAL_TASK")];
        if page{body.insert(2,Block::PageBreak);}d.questions[0].blocks=body;
        let out=xml(&d);assert_eq!(paragraph(&out,title).contains("w:keepNext"),!page);
        assert!(!paragraph(&out,"NEXT_TASK").contains("w:keepNext"));assert!(!paragraph(&out,"PREVIOUS_READING").contains("w:keepNext"));
        let html=math_bank_render::print_html(&d).unwrap();let at=html.find(title).unwrap();let start=html[..at].rfind("<p").unwrap();assert!(html[start..at].starts_with("<p class=\"heading\">"));
    }}
    let mut d=prototype_document();d.questions.truncate(1);d.questions[0].answer=None;d.questions[0].answer_lines=0;
    d.questions[0].blocks=vec![p("普通正文【不是独立标题】"),p("NEXT_TASK")];assert!(!paragraph(&xml(&d),"普通正文").contains("w:keepNext"));
}
#[test]
fn calculation_rows_keep_their_space_without_paragraph_chains() {
    let mut d=prototype_document();d.questions.truncate(1);let q=&mut d.questions[0];q.answer_lines=0;
    q.blocks=vec![p("CALCULATION_HEADING"),Block::Table { value:Table { role:TableRole::Calculations,caption:None,columns_mm:vec![87.5,87.5],rows:vec![vec![cell(vec![p("CALCULATION_ONE"),Block::AnswerSpace{lines:3}]),cell(vec![p("CALCULATION_TWO"),Block::AnswerSpace{lines:3}])]] } },p("FOLLOWING_BODY")];
    let out=xml(&d);assert!(paragraph(&out,"CALCULATION_HEADING").contains("w:keepNext"));let table=&out[out.find("<w:tbl>").unwrap()..out.find("</w:tbl>").unwrap()];assert!(table.contains("w:cantSplit"));assert!(!table.contains("w:keepNext"));assert_eq!(table.matches("w:line=\"312\"").count(),6);assert!(!paragraph(&out,"FOLLOWING_BODY").contains("w:keepNext"));
}
#[test]
fn side_layout_does_not_chain_its_tail_to_the_answer_area() {
    let mut d=prototype_document();d.questions.truncate(1);let picture=d.questions[0].blocks.iter().find(|b|matches!(b,Block::Figure{..})).unwrap().clone();let q=&mut d.questions[0];q.kind=QuestionKind::Solution;q.answer_lines=3;
    q.blocks=vec![Block::Table { value:Table { role:TableRole::Layout,caption:None,columns_mm:vec![130.,3.,42.],rows:vec![vec![cell(vec![p("SIDE_OPENING"),p("SIDE_MIDDLE"),p("SIDE_TAIL")]),cell(vec![]),cell(vec![picture,Block::Caption{content:vec![Inline::Text{text:"PICTURE_CAPTION".into(),style:TextStyle::Normal}]}])]] } }];
    let out=xml(&d);assert!(!paragraph(&out,"SIDE_OPENING").contains("w:keepNext"));assert!(!paragraph(&out,"SIDE_MIDDLE").contains("w:keepNext"));assert!(!paragraph(&out,"SIDE_TAIL").contains("w:keepNext"));assert_eq!(out.matches("w:line=\"312\"").count(),3);assert!(paragraph(&out,"Figure").contains("w:keepNext"));assert!(!paragraph(&out,"PICTURE_CAPTION").contains("w:keepNext"));
    let answer=out.find("w:line=\"312\"").unwrap();let prefix=&out[..answer];
    assert!(prefix.rfind("w:line=\"1\"").unwrap()>prefix.rfind("</w:tbl>").unwrap(),"A tiny independent table terminator must precede the full-size working lines");
}

#[test]
fn nested_figure_and_caption_share_an_atomic_outer_row(){
    use quick_xml::{Reader,events::Event};
    let mut d=prototype_document();d.questions.truncate(1);
    let image=d.questions[0].blocks.iter().find(|b|matches!(b,Block::Figure{..})).unwrap().clone();
    let outside_image=image.clone();
    d.questions[0].answer_lines=0;
    d.questions[0].blocks=vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![120.,3.,52.],rows:vec![vec![cell(vec![p("TEXT_BY_IMAGE")]),cell(vec![]),cell(vec![Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![52.],rows:vec![vec![cell(vec![image,Block::Caption{content:vec![Inline::Text{text:"CAPTION_AT_PAGE_END".into(),style:TextStyle::Normal}]}])]]}}])]]}}];
    let out=xml(&d);let mut reader=Reader::from_str(&out);
    let mut active=vec![];let mut rows=Vec::<(bool,bool,bool)>::new();
    loop{match reader.read_event().unwrap(){
        Event::Start(e)if e.name().as_ref()==b"w:tr"=>{active.push(rows.len());rows.push((false,false,false));}
        Event::End(e)if e.name().as_ref()==b"w:tr"=>{active.pop();}
        Event::Empty(e)if e.name().as_ref()==b"w:cantSplit"=>{if let Some(i)=active.last(){rows[*i].0=true;}}
        Event::Start(e)if e.name().as_ref()==b"w:drawing"=>{for i in &active{rows[*i].1=true;}}
        Event::Text(e)if e.as_ref()==b"CAPTION_AT_PAGE_END"=>{for i in &active{rows[*i].2=true;}}
        Event::Eof=>break,_=>{}
    }}
    assert!(rows.iter().any(|r|*r==(true,true,true)),"Picture and caption must share a cantSplit row inside a splittable layout");
    assert_eq!(out.matches("<w:drawing>").count(),1);
    assert!(paragraph(&out,"CAPTION_AT_PAGE_END").contains("w:after=\"0\""),"The side image's atomic row must not reserve the outer question gap");
    let cap_end=out.find("CAPTION_AT_PAGE_END").unwrap();
    assert!(out[cap_end..].contains("w:line=\"1\""),"Invisible nested cell terminators use one twip");
    let mut flat=d.clone();
    let Block::Table{value}=&mut flat.questions[0].blocks[0]else{panic!()};
    let Block::Table{value:panel}=&value.rows[0][2].content[0]else{panic!()};
    value.rows[0][2].content=panel.rows[0][0].content.clone();
    assert!(paragraph(&xml(&flat),"CAPTION_AT_PAGE_END").contains("w:after=\"0\""),"Legacy direct image/caption cells use the same terminal spacing");
    if let Some(root)=std::env::var_os("MATH_BANK_SIDE_TAIL_OUTPUTS"){
        let root=std::path::PathBuf::from(root);assert!(root.is_absolute());std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("flat-side.docx"),docx_bytes(&flat).unwrap()).unwrap();
    }
    let mut following=d.questions[0].clone();following.stable_id="outside-side-context".into();
    following.blocks=vec![p("FOLLOWING_BODY"),Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![175.],rows:vec![vec![cell(vec![outside_image,Block::Caption{content:vec![Inline::Text{text:"OUTSIDE_CAPTION".into(),style:TextStyle::Normal}]}])]]}}];
    d.questions.push(following);let out=xml(&d);
    assert!(paragraph(&out,"OUTSIDE_CAPTION").contains("w:after=\"113\""),"Ordinary full-width picture rows retain their 2mm trailing gap");
}

#[test]
fn successive_side_panels_keep_the_inter_panel_gap_and_trim_only_the_last_tail(){
    let mut d=prototype_document();d.questions.truncate(1);d.questions[0].kind=QuestionKind::Solution;d.questions[0].answer=None;d.questions[0].answer_lines=3;
    let image=d.questions[0].blocks.iter().find(|b|matches!(b,Block::Figure{..})).unwrap().clone();
    let panel=|name:&str|Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![52.],rows:vec![vec![cell(vec![image.clone(),Block::Caption{content:vec![Inline::Text{text:name.into(),style:TextStyle::Normal}]}])]]}};
    d.questions[0].blocks=vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![120.,3.,52.],rows:vec![vec![cell(vec![p("TWO_PANEL_PROMPT")]),cell(vec![]),cell(vec![panel("FIRST_PANEL"),panel("FINAL_PANEL")])]]}}];
    let out=xml(&d);assert!(paragraph(&out,"FIRST_PANEL").contains("w:after=\"57\""),"1mm caption tail plus the next panel's 1mm entrance gives the ordinary 2mm panel gap");
    assert!(paragraph(&out,"FINAL_PANEL").contains("w:after=\"0\""));
    assert_eq!(out.matches("w:line=\"312\"").count(),3,"Fixed working-line budgets remain intact");
}

#[test]
fn independent_tables_have_a_minimal_paragraph_boundary(){
    for separate_questions in [false,true]{
        let mut d=prototype_document();d.questions.truncate(1);
        d.questions[0].answer_lines=0;
        d.questions[0].answer=None;
        let table=|marker:&str|Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![175.],rows:vec![vec![cell(vec![p(marker)])]]}};
        d.questions[0].blocks=vec![table("FIRST_TABLE")];
        if separate_questions{
            let mut q=d.questions[0].clone();q.stable_id="unrelated-identity".into();q.blocks=vec![table("SECOND_TABLE")];d.questions.push(q);
        }else{d.questions[0].blocks.push(table("SECOND_TABLE"));}
        let out=xml(&d);
        assert!(!out.contains("</w:tbl><w:tbl>"));
        assert!(out.contains("w:line=\"1\" w:lineRule=\"exact\""));
        let boundary=&out[out.find("FIRST_TABLE").unwrap()..out.find("SECOND_TABLE").unwrap()];
        assert!(boundary.contains("w:keepNext w:val=\"0\""));
        assert_eq!(out.matches("FIRST_TABLE").count(),1);
        assert_eq!(out.matches("SECOND_TABLE").count(),1);
    }
}

#[test]
fn flowing_options_in_a_side_cell_do_not_chain_the_entire_prompt(){
    for (side,complex,keep) in [(false,false,true),(true,false,false),(true,true,true)]{
        let mut d=prototype_document();d.questions.truncate(1);
        let q=&mut d.questions[0];q.kind=QuestionKind::Choice;q.answer_lines=0;q.answer=None;
        let option=if complex{vec![p("OPTION_A"),p("OPTION_DETAIL")]}else{vec![p("OPTION_A")]};
        let body=vec![p("CHOICE_HEADING"),Block::Table{value:Table{role:TableRole::Options,caption:None,columns_mm:vec![130.],rows:vec![vec![cell(option)]]}}];
        q.blocks=if side{vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![130.,3.,42.],rows:vec![vec![cell(body),cell(vec![]),cell(vec![])]]}}]}else{body};
        let out=xml(&d);
        assert_eq!(paragraph(&out,"CHOICE_HEADING").contains("w:keepNext"),keep,"side={side},complex={complex}");
        assert_eq!(out.matches("CHOICE_HEADING").count(),1);
        assert_eq!(out.matches("OPTION_A").count(),1);
        if !complex{
            let at=out.find("OPTION_A").unwrap();
            let end=at+out[at..].find("</w:p>").unwrap()+"</w:p>".len();
            assert!(out[end..].starts_with(if side{"</w:tc>"}else{"<w:sectPr>"}),"Flowing option paragraphs already terminate the cell/document");
        }
    }
}

#[test]
fn a_table_caption_already_provides_the_final_paragraph(){
    let mut d=prototype_document();d.questions.truncate(1);d.questions[0].answer_lines=0;d.questions[0].answer=None;
    d.questions[0].blocks=vec![Block::Table{value:Table{role:TableRole::Data,
        caption:Some(vec![Inline::Text{text:"FINAL_TABLE_CAPTION".into(),style:TextStyle::Normal}]),
        columns_mm:vec![175.],rows:vec![vec![cell(vec![p("TABLE_DATA")])]]}}];
    let out=xml(&d);let at=out.find("FINAL_TABLE_CAPTION").unwrap();let end=at+out[at..].find("</w:p>").unwrap()+"</w:p>".len();
    assert!(out[end..].starts_with("<w:sectPr>"));
}

#[test]
fn flowing_options_already_separate_adjacent_real_tables(){
    let mut d=prototype_document();d.questions.truncate(1);d.questions[0].answer_lines=0;d.questions[0].answer=None;
    let table=|role,marker:&str|Block::Table{value:Table{role,caption:None,columns_mm:vec![175.],rows:vec![vec![cell(vec![p(marker)])]]}};
    d.questions[0].blocks=vec![table(TableRole::Data,"BEFORE_OPTIONS"),table(TableRole::Options,"FLOWING_OPTION"),table(TableRole::Layout,"AFTER_OPTIONS")];
    let out=xml(&d);
    assert!(!out.contains("w:line=\"1\" w:lineRule=\"exact\""));
    assert!(out.find("BEFORE_OPTIONS")<out.find("FLOWING_OPTION")&&out.find("FLOWING_OPTION")<out.find("AFTER_OPTIONS"));
}

#[test]
fn atomic_question_rows_suppress_inner_keep_next_and_separate_paragraph_followers() {
    let base = prototype_document();
    let picture = base.questions[0].blocks.iter().find_map(|b| match b {
        Block::Figure { value } => Some(value.clone()),
        _ => None,
    }).unwrap();
    let plain_follower = || {
        let mut q = base.questions[0].clone();
        q.stable_id = "plain-follower".into();
        q.kind = QuestionKind::Fill;
        q.answer = None;
        q.answer_lines = 0;
        q.keep_question_body = true;
        q.blocks = vec![p("PLAIN_START"), p("(1) PLAIN_MID"), p("(2) PLAIN_END")];
        q
    };
    let make_choice = || {
        let mut q = base.questions[0].clone();
        q.stable_id = "choice-row".into();
        q.kind = QuestionKind::Choice;
        q.answer = None;
        q.answer_lines = 0;
        q.keep_question_body = true;
        q.blocks = vec![
            p("CHOICE_STEM"),
            Block::Table {
                value: Table {
                    role: TableRole::Options,
                    caption: None,
                    columns_mm: vec![87.5, 87.5],
                    rows: vec![vec![cell(vec![p("A. 1")]), cell(vec![p("B. 2")])]],
                },
            },
        ];
        q
    };
    let make_calc = || {
        let mut q = base.questions[0].clone();
        q.stable_id = "calc-row".into();
        q.kind = QuestionKind::Solution;
        q.answer = None;
        q.answer_lines = 0;
        q.keep_question_body = true;
        q.blocks = vec![
            p("CALC_STEM"),
            Block::Table {
                value: Table {
                    role: TableRole::Calculations,
                    caption: None,
                    columns_mm: vec![87.5, 87.5],
                    rows: vec![vec![
                        cell(vec![p("(1) a"), Block::AnswerSpace { lines: 2 }]),
                        cell(vec![p("(2) b"), Block::AnswerSpace { lines: 2 }]),
                    ]],
                },
            },
        ];
        q
    };
    let make_solution_fig = || {
        let mut q = base.questions[0].clone();
        q.stable_id = "sol-fig-row".into();
        q.kind = QuestionKind::Solution;
        q.answer = None;
        q.answer_lines = 0;
        q.keep_question_body = true;
        q.keep_short_intro = true;
        q.blocks = vec![
            p("SOL_FIG_STEM"),
            p("(1) SUB_ONE"),
            p("(2) SUB_TWO"),
            Block::Table {
                value: Table {
                    role: TableRole::Figures,
                    caption: None,
                    columns_mm: vec![74.87],
                    rows: vec![vec![cell(vec![Block::Figure { value: picture.clone() }])]],
                },
            },
        ];
        q
    };

    for (name, mut first_q) in [
        ("choice", make_choice()),
        ("calc", make_calc()),
        ("solution-fig", make_solution_fig()),
    ] {
        for identity in ["orig", "renamed"] {
            first_q.stable_id = format!("{name}-{identity}");
            first_q.original_number = if identity == "orig" { "18".into() } else { "901".into() };
            let mut follower = plain_follower();
            follower.stable_id = format!("plain-{identity}");
            let mut doc = base.clone();
            doc.questions = vec![first_q.clone(), follower];
            let before = doc.questions.clone();
            let out = xml(&doc);
            assert_eq!(doc.questions, before);
            let follower_at = out.find("PLAIN_START").unwrap();
            let first_tbl_start = out.find("<w:tbl>").unwrap();
            let first_tbl_end = out[..follower_at].rfind("</w:tbl>").unwrap() + "</w:tbl>".len();
            let first_tbl = &out[first_tbl_start..first_tbl_end];
            assert!(first_tbl.contains("<w:cantSplit"), "{name}: question row must stay atomic");
            assert!(!first_tbl.contains("w:keepNext/>"), "{name}: atomic question row must not emit inner keepNext");
            let boundary = &out[first_tbl_end..follower_at];
            assert!(
                boundary.contains("w:keepNext w:val=\"0\"") && boundary.contains("w:line=\"1\" w:lineRule=\"exact\""),
                "{name}: table question must be separated from following paragraph question"
            );
            assert!(paragraph(&out, "PLAIN_START").contains("w:keepNext"));
            assert!(paragraph(&out, "PLAIN_MID").contains("w:keepNext"));
            assert!(!paragraph(&out, "PLAIN_END").contains("w:keepNext"));
        }
    }

    // Shared figure group wrapped inside one start_question_row must suppress inner keepNext across ALL members.
    let mut g1 = base.questions[0].clone();
    g1.kind = QuestionKind::Choice;
    g1.answer = None;
    g1.answer_lines = 0;
    g1.keep_question_body = true;
    g1.figure_group_start = true;
    g1.keep_figure_group = true;
    g1.blocks = vec![p("GROUP_FIRST_STEM")];
    let mut g2 = g1.clone();
    g2.figure_group_start = false;
    g2.keep_figure_group = false;
    g2.figure_group_end = true;
    g2.blocks = vec![
        p("GROUP_SECOND_STEM"),
        Block::Table {
            value: Table {
                role: TableRole::Figures,
                caption: None,
                columns_mm: vec![87.5, 87.5],
                rows: vec![vec![
                    cell(vec![Block::Figure { value: picture.clone() }]),
                    cell(vec![Block::Figure { value: picture }]),
                ]],
            },
        },
    ];
    let mut doc = base.clone();
    doc.questions = vec![g1, g2, plain_follower()];
    let out = xml(&doc);
    let follower_at = out.find("PLAIN_START").unwrap();
    let group_tbl_start = out.find("<w:tbl>").unwrap();
    let group_tbl_end = out[..follower_at].rfind("</w:tbl>").unwrap() + "</w:tbl>".len();
    assert!(!out[group_tbl_start..group_tbl_end].contains("w:keepNext/>"));
    assert!(out[group_tbl_end..follower_at].contains("w:keepNext w:val=\"0\""));
}

#[test]
fn unwrapped_tables_separate_from_paragraph_questions_headings_and_teacher_answers() {
    let base = prototype_document();
    let picture = base.questions[0].blocks.iter().find_map(|b| match b {
        Block::Figure { value } => Some(value.clone()),
        _ => None,
    }).unwrap();

    // 1. Unwrapped Layout table with legitimate keep_short_intro keepNext inside cell 0 p0,
    //    followed by a section heading + plain-paragraph question.
    let mut q_layout = base.questions[0].clone();
    q_layout.kind = QuestionKind::Solution;
    q_layout.answer = None;
    q_layout.answer_lines = 0;
    q_layout.keep_question_body = false;
    q_layout.keep_short_intro = true;
    q_layout.blocks = vec![Block::Table {
        value: Table {
            role: TableRole::Layout,
            caption: None,
            columns_mm: vec![130., 3., 42.],
            rows: vec![vec![
                cell(vec![p("LAYOUT_INTRO"), p("(1) LAYOUT_TASK")]),
                cell(vec![]),
                cell(vec![Block::Figure { value: picture.clone() }]),
            ]],
        },
    }];
    let mut q_sec = base.questions[0].clone();
    q_sec.kind = QuestionKind::Fill;
    q_sec.answer = None;
    q_sec.answer_lines = 0;
    q_sec.keep_question_body = true;
    q_sec.section_heading = Some("二、解答题".into());
    q_sec.blocks = vec![p("AFTER_SEC_START"), p("AFTER_SEC_END")];
    let mut doc = base.clone();
    doc.questions = vec![q_layout.clone(), q_sec];
    let out = xml(&doc);
    assert!(paragraph(&out, "LAYOUT_INTRO").contains("w:keepNext"));
    let tbl_end = out.rfind("</w:tbl>").unwrap() + "</w:tbl>".len();
    let sec_at = out.find("二、解答题").unwrap();
    assert!(
        out[tbl_end..sec_at].contains("w:keepNext w:val=\"0\"") && out[tbl_end..sec_at].contains("w:line=\"1\""),
        "Unwrapped table must be separated from a following PaperSection heading"
    );

    // 2. Teacher mode: table-ended question before 【参考答案】, and table-ended answer before next question,
    //    plus table before AnswerHeading inside answer_appendix.
    let mut tdoc = base.clone();
    tdoc.mode = math_bank_render::PrintMode::InlineFull;
    let mut tq1 = q_layout.clone();
    tq1.answer = Some(math_bank_render::ReviewedAnswer {
        blocks: vec![Block::Table {
            value: Table {
                role: TableRole::Figures,
                caption: None,
                columns_mm: vec![42.],
                rows: vec![vec![cell(vec![Block::Figure { value: picture.clone() }])]],
            },
        }],
        reviewed: true,
        pending: false,
        spacing_reduction: 0,
    });
    let mut tq2 = base.questions[0].clone();
    tq2.answer = None;
    tq2.answer_lines = 0;
    tq2.keep_question_body = true;
    tq2.blocks = vec![p("TEACHER_NEXT_START"), p("TEACHER_NEXT_END")];
    tdoc.questions = vec![tq1, tq2];
    let tout = xml(&tdoc);
    let ans_head = tout.find("【参考答案】").unwrap();
    let q1_tbl_end = tout[..ans_head].rfind("</w:tbl>").unwrap() + "</w:tbl>".len();
    assert!(tout[q1_tbl_end..ans_head].contains("w:keepNext w:val=\"0\""));
    let next_q = tout.find("TEACHER_NEXT_START").unwrap();
    let ans_tbl_end = tout[..next_q].rfind("</w:tbl>").unwrap() + "</w:tbl>".len();
    assert!(tout[ans_tbl_end..next_q].contains("w:keepNext w:val=\"0\""));
    let mut adoc = base.clone();
    adoc.mode = math_bank_render::PrintMode::EndFull;
    adoc.answer_appendix = vec![
        Block::AnswerHeading { content: vec![Inline::Text { text: "APP_HEAD_1".into(), style: TextStyle::Normal }], keep_next: true },
        Block::Table {
            value: Table {
                role: TableRole::Figures,
                caption: None,
                columns_mm: vec![42.],
                rows: vec![vec![cell(vec![Block::Figure { value: picture }])]],
            },
        },
        Block::AnswerHeading { content: vec![Inline::Text { text: "APP_HEAD_2".into(), style: TextStyle::Normal }], keep_next: false },
    ];
    let aout = xml(&adoc);
    let app2 = aout.find("APP_HEAD_2").unwrap();
    let app_tbl_end = aout[..app2].rfind("</w:tbl>").unwrap() + "</w:tbl>".len();
    assert!(aout[app_tbl_end..app2].contains("w:keepNext w:val=\"0\""));

    // 3. Header-only Data table must not leak keepNext on its last/only row,
    //    while multi-row Data table still keeps header row with body row.
    let mut header_cell = cell(vec![p("HEADER_ONLY")]);
    header_cell.header = true;
    let mut d_hdr = base.clone();
    d_hdr.questions.truncate(1);
    d_hdr.questions[0].answer = None;
    d_hdr.questions[0].answer_lines = 0;
    d_hdr.questions[0].blocks = vec![Block::Table {
        value: Table {
            role: TableRole::Data,
            caption: None,
            columns_mm: vec![175.],
            rows: vec![vec![header_cell.clone()]],
        },
    }];
    let out_hdr = xml(&d_hdr);
    assert!(!paragraph(&out_hdr, "HEADER_ONLY").contains("w:keepNext"));
    d_hdr.questions[0].blocks = vec![Block::Table {
        value: Table {
            role: TableRole::Data,
            caption: None,
            columns_mm: vec![175.],
            rows: vec![vec![header_cell], vec![cell(vec![p("BODY_CELL")])]],
        },
    }];
    let out_two = xml(&d_hdr);
    assert!(paragraph(&out_two, "HEADER_ONLY").contains("w:keepNext"));
    assert!(!paragraph(&out_two, "BODY_CELL").contains("w:keepNext"));

    // Optional real-WPS E2E artifact dump when MATH_BANK_TABLE_BOUNDARY_QA_DIR is set.
    if let Some(root) = std::env::var_os("MATH_BANK_TABLE_BOUNDARY_QA_DIR") {
        let root = std::path::PathBuf::from(root);
        assert!(root.is_absolute());
        std::fs::create_dir_all(&root).unwrap();
        // Build a synthetic 2-page fixture: filler (~195mm) + atomic question row (~55mm, fits Page 1!) +
        // 8-paragraph keep_question_body=true plain question (~55mm, must start Page 2, NOT drag Q_table!).
        let mut qa = base.clone();
        let fig = base.questions[0].blocks.iter().find_map(|b| match b {
            Block::Figure { value } => {
                let mut f = value.clone();
                f.width_mm = 74.87;
                f.height_mm = 44.0;
                Some(f)
            }
            _ => None,
        }).unwrap();
        let mut filler_q = base.questions[0].clone();
        filler_q.stable_id = "qa-filler".into();
        filler_q.kind = QuestionKind::Solution;
        filler_q.answer = None;
        filler_q.answer_lines = 0;
        filler_q.keep_question_body = false;
        filler_q.blocks = vec![p("FILLER_TOP"), Block::AnswerSpace { lines: 13 }, Block::AnswerSpace { lines: 13 }]; // ~168mm -> leaves ~97mm for ~67mm Q2 (< 97mm), while Q2+Q3 (~119mm) > 97mm
        let mut table_q = base.questions[0].clone();
        table_q.stable_id = "qa-table-fig".into();
        table_q.kind = QuestionKind::Solution;
        table_q.answer = None;
        table_q.answer_lines = 0;
        table_q.keep_question_body = true;
        table_q.keep_short_intro = true;
        table_q.blocks = vec![
            p("TARGET_TABLE_QUESTION 如图，规定上方相邻两个整式之和等于下方整式。"),
            p("(1) 求整式 M, P；"),
            p("(2) 将整式 P 因式分解。"),
            Block::Table {
                value: Table {
                    role: TableRole::Figures,
                    caption: None,
                    columns_mm: vec![74.87],
                    rows: vec![vec![cell(vec![Block::Figure { value: fig.clone() }])]],
                },
            },
        ];
        let mut plain_q = base.questions[0].clone();
        plain_q.stable_id = "qa-plain-follower".into();
        plain_q.kind = QuestionKind::Solution;
        plain_q.answer = None;
        plain_q.answer_lines = 0;
        plain_q.keep_question_body = true;
        plain_q.blocks = (0..8).map(|i| p(&format!("FOLLOW_PLAIN_LINE_{i} 整体思想分解因式示例段落内容。"))).collect();
        qa.questions = vec![filler_q.clone(), table_q, plain_q.clone()];
        std::fs::write(root.join("atomic_row_before_plain.docx"), docx_bytes(&qa).unwrap()).unwrap();

        // Case 2: unwrapped Layout table (keep_question_body=false, keep_short_intro=true -> keepNext on cell 0 p0)
        //         followed by PaperSection + plain_q.
        let mut layout_q = q_layout;
        layout_q.stable_id = "qa-unwrapped-layout".into();
        let mut sec_plain = plain_q;
        sec_plain.section_heading = Some("二、综合拓展题".into());
        let mut qa2 = base.clone();
        let mut filler2 = filler_q;
        filler2.blocks = vec![p("FILLER_TOP"), Block::AnswerSpace { lines: 18 }, Block::AnswerSpace { lines: 18 }]; // ~202mm -> leaves ~60mm
        qa2.questions = vec![filler2, layout_q, sec_plain];
        std::fs::write(root.join("unwrapped_layout_before_section.docx"), docx_bytes(&qa2).unwrap()).unwrap();

        // Case 3: Teacher mode table-question + reviewed answer + next question.
        std::fs::write(root.join("teacher_table_boundaries.docx"), docx_bytes(&tdoc).unwrap()).unwrap();
    }
}
