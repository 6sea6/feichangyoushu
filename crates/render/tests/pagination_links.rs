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
        let before=xml(&d);for q in &mut d.questions{q.stable_id="renamed".into();q.original_number="981".into();}assert_eq!(before,xml(&d));
    }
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
fn calculation_rows_keep_their_space_without_paragraph_chains() {
    let mut d=prototype_document();d.questions.truncate(1);let q=&mut d.questions[0];q.answer_lines=0;
    q.blocks=vec![p("CALCULATION_HEADING"),Block::Table { value:Table { role:TableRole::Calculations,caption:None,columns_mm:vec![87.5,87.5],rows:vec![vec![cell(vec![p("CALCULATION_ONE"),Block::AnswerSpace{lines:3}]),cell(vec![p("CALCULATION_TWO"),Block::AnswerSpace{lines:3}])]] } },p("FOLLOWING_BODY")];
    let out=xml(&d);assert!(paragraph(&out,"CALCULATION_HEADING").contains("w:keepNext"));let table=&out[out.find("<w:tbl>").unwrap()..out.find("</w:tbl>").unwrap()];assert!(table.contains("w:cantSplit"));assert!(!table.contains("w:keepNext"));assert_eq!(table.matches("w:line=\"312\"").count(),6);assert!(!paragraph(&out,"FOLLOWING_BODY").contains("w:keepNext"));
}
#[test]
fn side_layout_keeps_only_its_tail_with_the_answer_area() {
    let mut d=prototype_document();d.questions.truncate(1);let picture=d.questions[0].blocks.iter().find(|b|matches!(b,Block::Figure{..})).unwrap().clone();let q=&mut d.questions[0];q.kind=QuestionKind::Solution;q.answer_lines=3;
    q.blocks=vec![Block::Table { value:Table { role:TableRole::Layout,caption:None,columns_mm:vec![130.,3.,42.],rows:vec![vec![cell(vec![p("SIDE_OPENING"),p("SIDE_MIDDLE"),p("SIDE_TAIL")]),cell(vec![]),cell(vec![picture,Block::Caption{content:vec![Inline::Text{text:"PICTURE_CAPTION".into(),style:TextStyle::Normal}]}])]] } }];
    let out=xml(&d);assert!(!paragraph(&out,"SIDE_OPENING").contains("w:keepNext"));assert!(!paragraph(&out,"SIDE_MIDDLE").contains("w:keepNext"));assert!(paragraph(&out,"SIDE_TAIL").contains("w:keepNext"));assert_eq!(out.matches("w:line=\"312\"").count(),3);
}

#[test]
fn nested_figure_and_caption_share_an_atomic_outer_row(){
    use quick_xml::{Reader,events::Event};
    let mut d=prototype_document();d.questions.truncate(1);
    let image=d.questions[0].blocks.iter().find(|b|matches!(b,Block::Figure{..})).unwrap().clone();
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
