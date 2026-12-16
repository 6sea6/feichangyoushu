use math_bank_core::{export_tree::Node, print_rules::PrintMetrics};
use math_bank_render::{
    AutoFigure, Block, ExportDocument, Inline, QuestionKind, Table, TableCell, TableRole,
    TextStyle, fit_print_pages, prototype_document,
};
struct Metrics(bool);
impl PrintMetrics for Metrics {
    fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
        self.0.then(|| {
            text.chars()
                .map(|c| if c.is_ascii() { font * 0.5 } else { font })
                .sum()
        })
    }
    fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
        self.0.then_some(font * 1.2)
    }
    fn text_height_with_baseline_pt(&self, _: &str, font: f64) -> Option<f64> {
        self.0.then_some(font * 1.3)
    }
    fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
        self.0.then_some((font, font * 1.2))
    }
    fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
        None
    }
}
fn p(s: String) -> Block {
    Block::Paragraph {
        content: vec![Inline::Text {
            text: s,
            style: TextStyle::Normal,
        }],
    }
}
fn c(content: Vec<Block>) -> TableCell {
    TableCell {
        content,
        column_span: 1,
        row_span: 1,
        header: false,
    }
}
fn fixture(heights: &[f64], lengths: &[usize], preceding: f64) -> ExportDocument {
    let mut doc = prototype_document();
    let mut q = doc.questions[0].clone();
    let picture = q
        .blocks
        .iter()
        .find_map(|b| {
            if let Block::Figure { value } = b {
                Some(value.clone())
            } else {
                None
            }
        })
        .unwrap();
    q.kind = QuestionKind::Choice;
    q.answer_lines = 0;
    q.answer = None;
    q.score = None;
    q.allow_neighbour_flow = true;
    q.flow_context = "same-section".into();
    q.figure_group_start = false;
    q.figure_group_end = false;
    doc.questions.clear();
    doc.short_flows.clear();
    doc.auto_figures.clear();
    doc.figure_choices_done = false;
    doc.title = "Measured layout choices".into();
    if preceding > 0. {
        let mut before = q.clone();
        before.kind = QuestionKind::Solution;
        before.allow_neighbour_flow = false;
        let mut image = picture.clone();
        image.height_mm = preceding;
        image.width_mm = 20.;
        before.blocks = vec![Block::Figure { value: image }];
        doc.questions.push(before);
    }
    let first = doc.questions.len();
    for (i, (height, length)) in heights.iter().zip(lengths).enumerate() {
        let mut source = q.clone();
        source.stable_id = format!("identity-{i}");
        source.original_number = (i + 81).to_string();
        let mut image = picture.clone();
        image.height_mm = *height;
        image.width_mm = 34.;
        source.blocks = vec![Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![138., 3., 34.],
                rows: vec![vec![
                    c(vec![p("完整条件".repeat(*length))]),
                    c(vec![]),
                    c(vec![
                        Block::Figure { value: image },
                        Block::Caption {
                            content: vec![Inline::Text {
                                text: format!("第{}题", first + i + 1),
                                style: TextStyle::Normal,
                            }],
                        },
                    ]),
                ]],
            },
        }];
        doc.auto_figures.push(AutoFigure {
            question: doc.questions.len(),
            horizontal_units: 1,
        });
        doc.questions.push(source);
    }
    doc.questions[first].figure_group_start = true;
    doc.questions.last_mut().unwrap().figure_group_end = true;
    doc
}
fn selected(report: &serde_json::Value) -> Vec<(&str, usize, usize)> {
    report["figure_layout"]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["selected"] == true)
        .map(|c| {
            (
                c["layout"].as_str().unwrap(),
                c["first_question"].as_u64().unwrap() as usize,
                c["last_question"].as_u64().unwrap() as usize,
            )
        })
        .collect()
}

#[test]
fn a_plain_short_question_between_four_picture_owners_does_not_split_the_row() {
    let mut source = fixture(&[19., 25., 21., 23.], &[2, 3, 2, 3], 0.);
    source.layout_spec.figure_row_gap_mm = 5.;
    let source_widths = [42., 44., 40., 43.];
    for (q, width) in source.questions.iter_mut().zip(source_widths) {
        let Some(Block::Table { value }) = q.blocks.iter_mut().find(|b| matches!(b, Block::Table { .. })) else {panic!()};
        let Block::Figure { value: image } = &mut value.rows[0][2].content[0] else {panic!()};
        image.width_mm = width;
        value.columns_mm = vec![175. - width - 3., 3., width];
    }
    let mut plain = source.questions[0].clone();
    plain.blocks = vec![p("One plain question".into())];
    source.questions.insert(2, plain);
    for q in &mut source.questions {
        q.tail_policy = math_bank_render::TailPolicy::AutoFigures;
        q.figure_group_start = false;
        q.figure_group_end = false;
    }
    for picture in &mut source.auto_figures {
        if picture.question >= 2 { picture.question += 1; }
    }
    for office in [true, false] {
        let mut doc = source.clone();
        let report = math_bank_render::fit_print_pages_for_output(&mut doc, &Metrics(true), office);
        assert!(selected(&report).contains(&("shared-row", 1, 5)), "{report}");
        assert!(doc.questions[0].keep_figure_group);
        let Some(Block::Table { value }) = doc.questions[4].blocks.last() else { panic!("missing row") };
        assert_eq!(value.rows[0].len(), 7);
        let pictures = value.rows[0].iter().enumerate().filter_map(|(col,cell)| {
            cell.content.iter().find_map(|b| if let Block::Figure {value: image} = b {
                assert!(image.width_mm <= value.columns_mm[col] + 1e-6);
                Some(image.width_mm)
            } else { None })
        }).collect::<Vec<_>>();
        assert_eq!(pictures.len(), 4);
        assert!((value.columns_mm.iter().sum::<f64>() - doc.layout_spec.body_width_mm()).abs() < 1e-6);
        for (width, source_width) in pictures.iter().zip(source_widths) {
            assert!(*width < source_width);
            assert!(*width >= source_width * f64::from(doc.layout_spec.auto_picture_scale_range.0) / 100.);
        }
        for budget in ["conservative", "natural"] {
            let score = &report["figure_layout"];
            assert!(score["selected"]["pages"][budget].as_u64() <= score["baseline"]["pages"][budget].as_u64());
        }
    }
    source.questions[2].flow_context = "different section".into();
    let report = fit_print_pages(&mut source, &Metrics(true));
    assert!(!selected(&report).contains(&("shared-row", 1, 5)));
}
#[test]
fn a_measured_shared_row_keeps_its_same_page_contract_in_the_output(){
    for office in [false,true] {
        let mut d=fixture(&[20.,20.],&[1,1],0.);
        for q in &mut d.questions{q.tail_policy=math_bank_render::TailPolicy::AutoFigures;}
        let report=math_bank_render::fit_print_pages_for_output(&mut d,&Metrics(true),office);
        assert!(selected(&report).iter().any(|(name,_,_)|*name=="shared-row"));
        assert!(d.questions[0].keep_figure_group,"{report}");
        assert!(math_bank_render::print_html(&d).unwrap().contains("class=\"figure-batch figure-batch-same-page\""));
        assert!(report["shared_group_pagination"]["groups"].is_array());
    }
}
#[test]
fn explicit_alternative_materials_compete_with_vertical_and_picture_row_layouts(){
    let mut original=fixture(&[40.],&[1],0.);original.auto_figures.clear();
    let q=&mut original.questions[0];q.figure_group_start=false;q.figure_group_end=false;q.tail_policy=math_bank_render::TailPolicy::AutoFigures;
    let Block::Table{value}=&q.blocks[0]else{panic!()};let picture=value.rows[0][2].content.clone();
    let mut text=vec![p("比较两种完整方法，判断条件是否充分。".into())];
    for n in 1..=2 {
        text.push(p(format!("方法{n}")));
        text.push(p(format!("① 如图{n}，{}","选定测量位置并保持条件不变；".repeat(2))));
        text.push(p(format!("② {}","连接相应线段，测量并记录结果。".repeat(2))));
    }
    text.push(Block::Paragraph{content:vec![Inline::Text{text:"正确的结论为".into(),style:TextStyle::Normal},Inline::AnswerSlot{width_mm:8.,fence_width_mm:3.,parentheses:Some("()".into()),marker_width_mm:0.,right_align:None}]});
    text.push(Block::Table{value:Table{role:TableRole::Options,caption:None,columns_mm:vec![175.],rows:vec![vec![c(vec![p("A. 第一种 B. 第二种 C. 两种均可 D. 两种均不可".into())])]]}});
    q.blocks=vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![138.,3.,34.],rows:vec![vec![c(text),c(vec![]),c([picture.clone(),picture].concat())]]}}];
    let mut d=original.clone();let report=fit_print_pages(&mut d,&Metrics(true));
    assert!(selected(&report).iter().any(|(name,_,_)|name.starts_with("parallel-materials")),"selected={:?}, candidates={:?}",selected(&report),report["figure_layout"]["candidates"].as_array().unwrap().iter().map(|c|(&c["layout"],&c["height_mm"])).collect::<Vec<_>>());
    assert!(d.validate().is_ok());let html=math_bank_render::print_html(&d).unwrap();assert_eq!(html.matches("正确的结论为").count(),1);
    let mut renamed=original.clone();renamed.questions[0].stable_id="unrelated-identity".into();renamed.questions[0].original_number="903".into();
    let again=fit_print_pages(&mut renamed,&Metrics(true));assert_eq!(report["figure_layout"],again["figure_layout"]);
    for boundary in ["manual","teacher","working","break"] {
        let mut protected=original.clone();match boundary {
            "manual"=>protected.questions[0].tail_policy=math_bank_render::TailPolicy::SpacingOnly,
            "teacher"=>protected.mode=math_bank_render::PrintMode::InlineFull,
            "working"=>protected.questions[0].answer_lines=2,
            _=>protected.questions[0].blocks.insert(0,Block::PageBreak),
        }
        let before=protected.questions[0].blocks.clone();fit_print_pages(&mut protected,&Metrics(true));assert_eq!(before,protected.questions[0].blocks,"{boundary}");
    }
}
#[test]
fn automatic_picture_before_options_joins_the_same_legal_choice_search(){
    let mut d=fixture(&[28.,26.],&[2,2],0.);
    let Block::Table{value}=d.questions[0].blocks.remove(0)else{panic!()};
    d.questions[0].blocks=value.rows[0][0].content.clone();
    d.questions[0].blocks.extend(value.rows[0][2].content.clone());
    d.questions[0].blocks.push(Block::Table{value:Table{role:TableRole::Options,caption:None,columns_mm:vec![43.75;4],rows:vec!["ABCD".chars().map(|s|c(vec![p(format!("{s}. exact option"))])).collect()]}});
    let before=d.clone();let report=fit_print_pages(&mut d,&Metrics(true));
    assert_eq!(report["figure_layout"]["status"],"selected","{report}");
    assert!(report["figure_layout"]["search"]["protected_geometry"].as_array().unwrap().is_empty());
    let html=math_bank_render::print_html(&d).unwrap();for label in ["A. exact option","B. exact option","C. exact option","D. exact option"]{assert_eq!(html.matches(label).count(),1);}
    let mut renamed=before;for q in &mut renamed.questions{q.stable_id="independent-id".into();q.original_number="891".into();}fit_print_pages(&mut renamed,&Metrics(true));assert_eq!(renamed.short_flows,d.short_flows);
}
#[test]
fn an_unsupported_local_structure_does_not_disable_other_automatic_choices(){
    let mut d=fixture(&[20.,50.,50.],&[1,1,1],0.);
    for q in &mut d.questions{q.figure_group_start=false;q.figure_group_end=false;}
    d.questions[0].blocks.insert(0,Block::Table{value:Table{role:TableRole::Data,caption:None,columns_mm:vec![175.],rows:vec![vec![c(vec![p("Protected source table".into())])]]}});
    let protected=d.questions[0].blocks.clone();let report=fit_print_pages(&mut d,&Metrics(true));
    assert_eq!(report["figure_layout"]["status"],"selected","{report}");
    assert_eq!(d.questions[0].blocks,protected);
    assert!(selected(&report).iter().any(|(_,first,_)|*first>1));
}
#[test]
fn short_fill_pair_keeps_both_numbers_and_respects_width_and_semantic_boundaries(){
    let mut original=fixture(&[20.,20.],&[1,1],0.);original.auto_figures.clear();
    for (i,q)in original.questions.iter_mut().enumerate(){q.kind=QuestionKind::Fill;q.figure_group_start=false;q.figure_group_end=false;q.tail_policy=math_bank_render::TailPolicy::AutoFigures;q.blocks=vec![p(format!("独立填空条件{i}：________"))];}
    let mut d=original.clone();let report=fit_print_pages(&mut d,&Metrics(true));assert!(selected(&report).contains(&("short-fill-pair",1,2)),"{report}");
    assert!(report["figure_layout"]["selected"]["occupied_height_mm"][0].as_f64().unwrap()>1.,"A text-only grid must reserve its real line height");
    let html=math_bank_render::print_html(&d).unwrap();assert_eq!(html.matches("独立填空条件0").count(),1);assert_eq!(html.matches("独立填空条件1").count(),1);assert!(d.validate().is_ok());
    for boundary in ["long","two-lines","material","context","working","permission"]{let mut d=original.clone();match boundary{
        "long"=>d.questions[1].blocks=vec![p("完整条件不应挤入窄栏".repeat(15))],
        "two-lines"=>d.questions[1].blocks=vec![p("明确保留的独立中文条件".repeat(3))],
        "material"=>d.questions[1].tail_policy=math_bank_render::TailPolicy::Protected,
        "context"=>d.questions[1].flow_context="other-paper".into(),
        "permission"=>d.questions[1].allow_neighbour_flow=false,
        _=>d.questions[1].answer_lines=3,
    }let before=d.clone();fit_print_pages(&mut d,&Metrics(true));assert_eq!(d.short_flows,before.short_flows,"{boundary}");}
}
#[test]
fn equal_height_side_choices_restore_terminal_paragraph_and_options_to_full_width(){
    struct EqualLines;
    impl PrintMetrics for EqualLines{
        fn text_width_pt(&self,s:&str,f:f64)->Option<f64>{Metrics(true).text_width_pt(s,f)}
        fn text_height_pt(&self,s:&str,f:f64)->Option<f64>{Metrics(true).text_height_pt(s,f)}
        fn text_height_with_baseline_pt(&self,s:&str,f:f64)->Option<f64>{self.text_height_pt(s,f)}
        fn math_size_pt(&self,n:&Node,f:f64)->Option<(f64,f64)>{Metrics(true).math_size_pt(n,f)}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    let mut original=fixture(&[18.],&[1],0.);
    original.questions[0].figure_group_start=false;original.questions[0].figure_group_end=false;
    let Block::Table{value}=&mut original.questions[0].blocks[0]else{panic!()};
    let mut conditions=vec![];
    for line in 0..5{if line>0{conditions.push(Inline::Break);}conditions.push(Inline::Text{text:format!("独立测量条件{line}"),style:TextStyle::Normal});}
    value.rows[0][0].content=vec![Block::Paragraph{content:conditions},Block::Paragraph{content:vec![
        Inline::Text{text:"确定所需结果".into(),style:TextStyle::Normal},
        Inline::AnswerSlot{width_mm:8.,fence_width_mm:2.,parentheses:Some("()".into()),marker_width_mm:0.,right_align:Some(Default::default())},
    ]},Block::Table{value:Table{role:TableRole::Options,caption:None,columns_mm:vec![34.5;4],rows:vec!["ABCD".chars().map(|s|c(vec![p(format!("{s}. 结果"))])).collect()]}}];
    let mut d=original.clone();let report=fit_print_pages(&mut d,&EqualLines);
    assert!(selected(&report).contains(&("local-band",1,1)),"{report}");
    let flow=&d.short_flows[0];
    assert!(flow.suffix.iter().any(|b|matches!(b,Block::FlowBox{content,..}if content.iter().any(|p|matches!(p,Block::Paragraph{content}if content.iter().any(|i|matches!(i,Inline::AnswerSlot{..})))))));
    let html=math_bank_render::print_html(&d).unwrap();assert_eq!(html.matches("确定所需结果").count(),1);
    let mut renamed=original.clone();renamed.questions[0].stable_id="different-source".into();renamed.questions[0].original_number="905".into();
    fit_print_pages(&mut renamed,&EqualLines);assert_eq!(d.short_flows,renamed.short_flows);
    let once=d.clone();fit_print_pages(&mut d,&EqualLines);assert_eq!(once,d);
    let Block::Table{value:before}=&original.questions[0].blocks[0]else{panic!()};
    assert_eq!(flow_picture(&d.short_flows[0].table),flow_picture(before));
}
#[test]
fn unborrowed_single_figure_without_released_prose_stays_layout_and_keeps_following_gap() {
    let mut original = fixture(&[21.6], &[1], 0.);
    original.questions[0].figure_group_start = false;
    original.questions[0].figure_group_end = false;
    let stem = p("独立几何条件说明文字".repeat(8));
    let opts = Block::Table {
        value: Table {
            role: TableRole::Options,
            caption: None,
            columns_mm: vec![32.5; 4],
            rows: vec!["ABCD".chars().map(|s| c(vec![p(format!("{s}. 结论"))])).collect()],
        },
    };
    let Block::Table { value } = &mut original.questions[0].blocks[0] else {
        panic!()
    };
    value.columns_mm = vec![130.9, 3.0, 41.1];
    value.rows[0][0].content = vec![opts.clone()];
    if let Block::Figure { value: fig } = &mut value.rows[0][2].content[0] {
        fig.width_mm = 41.1;
        fig.height_mm = 24.0;
    }
    original.questions[0].blocks.insert(0, stem);
    let mut follower = original.questions[0].clone();
    follower.blocks = vec![p("FOLLOWING_SHORT_QUESTION".into()), opts];
    original.questions.push(follower);
    original.auto_figures = vec![AutoFigure {
        question: 0,
        horizontal_units: 1,
    }];
    for office in [false, true] {
        let mut d = original.clone();
        let report = math_bank_render::fit_print_pages_for_output(&mut d, &Metrics(true), office);
        assert!(
            selected(&report).contains(&("question-right", 1, 1)),
            "{report}"
        );
        assert!(
            d.short_flows.is_empty(),
            "Zero-borrow owner without full-width prefix/suffix must not become a frozen FlowGrid"
        );
        let docx = zip::ZipArchive::new(std::io::Cursor::new(
            math_bank_render::docx_bytes(&d).unwrap(),
        ))
        .unwrap()
        .by_name("word/document.xml")
        .map(|mut f| {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).unwrap();
            s
        })
        .unwrap();
        let pos = docx.find("FOLLOWING_SHORT_QUESTION").unwrap();
        let para_start = docx[..pos].rfind("<w:p>").unwrap();
        let para_end = pos + docx[pos..].find("</w:p>").unwrap();
        let next_p = &docx[para_start..para_end];
        assert!(
            !next_p.contains("w:before=\"0\""),
            "Following question must retain its leading gap: {next_p}"
        );
        let html = math_bank_render::print_html(&d).unwrap();
        assert!(!html.contains("flow-short flow-tail-join"));
        let mut renamed = original.clone();
        for q in &mut renamed.questions {
            q.stable_id = "other-id".into();
            q.original_number = "777".into();
        }
        let again =
            math_bank_render::fit_print_pages_for_output(&mut renamed, &Metrics(true), office);
        assert_eq!(report["figure_layout"], again["figure_layout"]);
        assert_eq!(d.short_flows, renamed.short_flows);
    }
}
fn flow_picture(table:&Table)->Vec<math_bank_render::Figure>{
    fn visit(blocks:&[Block],out:&mut Vec<math_bank_render::Figure>){for b in blocks{match b{Block::Figure{value}=>out.push(value.clone()),Block::Table{value}=>for cell in value.rows.iter().flatten(){visit(&cell.content,out)},Block::FlowBox{content,..}=>visit(content,out),_=>{}}}}
    let mut out=vec![];for cell in table.rows.iter().flatten(){visit(&cell.content,&mut out);}out
}
fn adjacent_fixture(preceding: f64) -> ExportDocument {
    let mut d = fixture(&[30., 20.], &[1, 1], preceding);
    let first = usize::from(preceding > 0.);
    for (offset, count) in [3, 5].into_iter().enumerate() {
        let Block::Table { value } = &mut d.questions[first + offset].blocks[0] else {
            panic!()
        };
        value.rows[0][0].content = (0..count)
            .map(|i| p(format!("完整独立条件与必要说明{i}")))
            .collect();
    }
    d
}
#[test]
fn adjacent_sides_reduce_text_holes_without_changing_content_or_identity() {
    for kind in [QuestionKind::Choice, QuestionKind::Fill] {
        let mut d = adjacent_fixture(0.);
        for q in &mut d.questions {
            q.kind = kind;
        }
        let before = d.clone();
        let report = fit_print_pages(&mut d, &Metrics(true));
        assert!(
            selected(&report).iter().any(|c| c.0 == "adjacent-sides"),
            "{report}"
        );
        assert_eq!(d.short_flows.len(), 1);
        assert_eq!(d.short_flows[0].count, 2);
        assert_eq!(d.short_flows[0].table.role, TableRole::ShortFlow);
        let html = math_bank_render::print_html(&d).unwrap();
        assert_eq!(html.matches("<img ").count(), 2);
        assert_eq!(html.matches("完整独立条件").count(), 8);
        let once = d.clone();
        fit_print_pages(&mut d, &Metrics(true));
        assert_eq!(d, once);
        let mut renamed = before;
        for q in &mut renamed.questions {
            q.stable_id = "renamed".into();
            q.original_number = "901".into();
        }
        assert_eq!(
            report["figure_layout"],
            fit_print_pages(&mut renamed, &Metrics(true))["figure_layout"]
        );
        d.validate().unwrap();
        math_bank_render::docx_bytes(&d).unwrap();
    }
}
#[test]
fn adjacent_sides_preserve_page_and_semantic_boundaries() {
    let mut near_bottom = adjacent_fixture(200.);
    let report = fit_print_pages(&mut near_bottom, &Metrics(true));
    assert!(
        !selected(&report).iter().any(|c| c.0 == "adjacent-sides"),
        "{report}"
    );
    for boundary in [
        "section",
        "kind",
        "page",
        "manual-space",
        "manual-layout",
        "teacher",
        "wide-picture",
    ] {
        let mut d = adjacent_fixture(0.);
        d.questions[0].figure_group_start = false;
        d.questions[1].figure_group_end = false;
        match boundary {
            "section" => d.questions[1].flow_context = "other".into(),
            "kind" => d.questions[1].kind = QuestionKind::Fill,
            "page" => d.questions[1].blocks.insert(0, Block::PageBreak),
            "manual-space" => d.questions[1].answer_lines = 2,
            "manual-layout" => d.questions[1].allow_neighbour_flow = false,
            "teacher" => d.mode = math_bank_render::PrintMode::InlineFull,
            _ => {
                let Block::Table { value } = &mut d.questions[1].blocks[0] else {
                    panic!()
                };
                value.columns_mm = vec![91.9, 3., 80.1];
                let Block::Figure { value } = &mut value.rows[0][2].content[0] else {
                    panic!()
                };
                value.width_mm = 80.1;
            }
        }
        let r = fit_print_pages(&mut d, &Metrics(true));
        if r["figure_layout"]["status"] == "selected" {
            assert!(
                !selected(&r).iter().any(|c| c.0 == "adjacent-sides"),
                "{boundary}: {r}"
            );
        } else {
            assert_eq!(
                r["figure_layout"]["status"], "baseline-fallback",
                "{boundary}: {r}"
            );
        }
    }
}
#[test]
fn selected_pair_survives_upper_budget_and_repeated_page_fit() {
    let mut exercised = false;
    for preceding in 140..220 {
        let mut d = adjacent_fixture(preceding as f64);
        let r = fit_print_pages(&mut d, &Metrics(true));
        let Some(candidate) = r["figure_layout"]["candidates"].as_array().and_then(|v| {
            v.iter().find(|c| {
                c["layout"] == "adjacent-sides"
                    && c["selected"] == true
                    && c["at_selected_prefix"]["pages"]["natural"] == 1
                    && c["at_selected_prefix"]["pages"]["conservative"] == 2
            })
        }) else {
            continue;
        };
        assert_eq!(
            d.short_flows.len(),
            1,
            "Selected pair was discarded after joint selection: {candidate}"
        );
        assert_eq!(d.short_flows[0].table.role, TableRole::ShortFlow);
        let once = d.clone();
        fit_print_pages(&mut d, &Metrics(true));
        assert_eq!(d, once);
        d.validate().unwrap();
        exercised = true;
        break;
    }
    assert!(
        exercised,
        "Exercise a natural fit with conservative leading on the following page"
    );
}
#[test]
fn shared_and_individual_and_mixed_layouts_win_by_geometry() {
    for (heights, lengths, expected) in [
        (vec![30., 30.], vec![1, 1], "shared"),
        (vec![10., 10.], vec![60, 60], "individual"),
        (vec![30., 30., 50.], vec![1, 1, 100], "mixed"),
        (vec![20.; 4], vec![1; 4], "shared"),
    ] {
        let mut doc = fixture(&heights, &lengths, 0.);
        let before = doc.clone();
        let report = fit_print_pages(&mut doc, &Metrics(true));
        assert_eq!(report["figure_layout"]["status"], "selected", "{report}");
        let choices = selected(&report);
        let shared = choices
            .iter()
            .filter(|(kind, _, _)| *kind == "shared-row")
            .count();
        match expected {
            "shared" => assert_eq!(shared, 1, "{report}"),
            "individual" => assert_eq!(shared, 0, "{report}"),
            _ => {
                assert_eq!(shared, 1, "{report}");
                assert!(choices.len() > 1, "{report}");
            }
        }
        for profile in ["natural", "conservative"] {
            assert!(
                report["figure_layout"]["selected"]["pages"][profile].as_u64()
                    <= report["figure_layout"]["baseline"]["pages"][profile].as_u64()
            );
        }
        let once = doc.clone();
        fit_print_pages(&mut doc, &Metrics(true));
        assert_eq!(doc, once);
        let mut renamed = before;
        for q in &mut renamed.questions {
            q.stable_id = "unrelated-name".into();
            q.original_number = "999".into();
        }
        let again = fit_print_pages(&mut renamed, &Metrics(true));
        assert_eq!(report["figure_layout"], again["figure_layout"]);
        assert!(doc.auto_figures.is_empty());
        doc.validate().unwrap();
    }
}

#[test]
fn composite_slots_keep_their_logical_units_and_physical_size() {
    let mut doc = fixture(&[30., 30.], &[1, 1], 0.);
    doc.auto_figures[0].horizontal_units = 2;
    let Block::Table { value } = &mut doc.questions[0].blocks[0] else {
        panic!()
    };
    value.columns_mm = vec![112., 3., 60.];
    let Block::Figure { value: image } = &mut value.rows[0][2].content[0] else {
        panic!()
    };
    image.width_mm = 60.;
    let report = fit_print_pages(&mut doc, &Metrics(true));
    assert_eq!(report["figure_layout"]["status"], "selected");
    assert!(selected(&report).iter().any(|c| c.0 == "shared-row"));
    let table = doc.questions[1]
        .blocks
        .iter()
        .find_map(|b| {
            if let Block::Table { value } = b {
                (value.role == TableRole::Figures).then_some(value)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(table.columns_mm[1], 4.);
    assert!((table.columns_mm.iter().sum::<f64>() - 175.).abs() < 1e-8);
    assert!(
        (table.columns_mm[0] - 60. - (table.columns_mm[2] - 34.)).abs() < 1e-8,
        "Actual picture bounds have equal outer space despite different logical units"
    );
    let sizes = table.rows[0]
        .iter()
        .flat_map(|c| &c.content)
        .filter_map(|b| {
            if let Block::Figure { value } = b {
                Some((value.width_mm, value.height_mm))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(sizes, vec![(60., 30.), (34., 30.)]);
}
#[test]
fn unequal_composite_and_grid_widths_keep_a_feasible_shared_candidate() {
    let mut doc = fixture(&[38., 23.], &[5, 5], 0.);
    doc.auto_figures[0].horizontal_units = 3;
    for (q, width) in doc.questions.iter_mut().zip([86., 47.5]) {
        let Block::Table { value } = &mut q.blocks[0] else {
            panic!()
        };
        value.columns_mm = vec![175. - width - 3., 3., width];
        let Block::Figure { value: image } = &mut value.rows[0][2].content[0] else {
            panic!()
        };
        image.width_mm = width;
    }
    let before = doc.clone();
    let report = fit_print_pages(&mut doc, &Metrics(true));
    let candidates = report["figure_layout"]["candidates"].as_array().unwrap();
    assert!(candidates.iter().any(|c| c["layout"] == "shared-row"
        && c["first_question"] == 1
        && c["last_question"] == 2));
    assert!(
        selected(&report).iter().any(|c| c.0 == "shared-row"),
        "{report}"
    );
    let table = doc.questions[1]
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Table { value } if value.role == TableRole::Figures => Some(value),
            _ => None,
        })
        .unwrap();
    assert_eq!(table.columns_mm, vec![104.75, 4., 66.25]);
    let sizes = table.rows[0]
        .iter()
        .flat_map(|c| &c.content)
        .filter_map(|b| match b {
            Block::Figure { value } => Some((value.width_mm, value.height_mm)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(sizes, vec![(86., 38.), (47.5, 23.)]);
    let mut renamed = before;
    for q in &mut renamed.questions {
        q.stable_id = "another-identity".into();
        q.original_number = "999".into();
    }
    assert_eq!(
        report["figure_layout"],
        fit_print_pages(&mut renamed, &Metrics(true))["figure_layout"]
    );
    let once = doc.clone();
    fit_print_pages(&mut doc, &Metrics(true));
    assert_eq!(doc, once);
    doc.validate().unwrap();
}
#[test]
fn page_separation_is_removed_by_binding_or_reselecting_the_shared_group() {
    let mut found = false;
    for preceding in (200..=230).step_by(2) {
        let mut doc = fixture(&[30., 30.], &[1, 1], preceding as f64);
        let report = fit_print_pages(&mut doc, &Metrics(true));
        let r = &report["figure_layout"];
        if r["status"] == "selected"
            && r["selected"]["separated_figures"][1].as_u64()
                < r["baseline"]["separated_figures"][1].as_u64()
        {
            if r["selected"]["occupied_height_mm"][1].as_f64()
                <= r["baseline"]["occupied_height_mm"][1].as_f64(){
                assert!(doc.questions.iter().any(|q|q.keep_figure_group),
                    "An equally compact solution must carry its actual same-page contract");
            }
            found = true;
            break;
        }
    }
    assert!(
        found,
        "Exercise a bound shared row or a reselected layout that preserves question/image association"
    );
}
#[test]
fn unknown_metrics_fall_back_and_old_models_have_no_pending_choices() {
    let mut doc = fixture(&[30., 30.], &[1, 1], 0.);
    let report = fit_print_pages(&mut doc, &Metrics(false));
    assert_eq!(report["figure_layout"]["status"], "baseline-fallback");
    assert!(doc.figure_choices_done && doc.auto_figures.is_empty());
    doc.validate().unwrap();
    let mut value = serde_json::to_value(prototype_document()).unwrap();
    value.as_object_mut().unwrap().remove("auto_figures");
    value.as_object_mut().unwrap().remove("figure_choices_done");
    let old: ExportDocument = serde_json::from_value(value).unwrap();
    assert!(old.auto_figures.is_empty() && !old.figure_choices_done);
}

#[test]
fn whole_question_candidate_remeasures_nested_option_columns() {
    let mut doc = fixture(&[70.], &[60], 0.);
    let q = &mut doc.questions[0];
    q.figure_group_start = false;
    q.figure_group_end = false;
    let Block::Table { value } = &mut q.blocks[0] else {
        panic!()
    };
    let stem = value.rows[0][0].content.remove(0);
    let options =
        ['A', 'B', 'C', 'D'].map(|label| c(vec![p(format!("{label}.完整选项中的条件字"))]));
    value.rows[0][0].content = vec![Block::Table {
        value: Table {
            role: TableRole::Options,
            caption: None,
            columns_mm: vec![69.; 2],
            rows: options.chunks(2).map(<[_]>::to_vec).collect(),
        },
    }];
    q.blocks.insert(0, stem);
    let report = fit_print_pages(&mut doc, &Metrics(true));
    assert!(report["figure_layout"]["candidates"].as_array().unwrap().iter().any(|c|c["layout"]=="question-right"),"{report}");
    fn options_fit(blocks:&[Block],width:f64)->usize{
        let mut count=0;
        for b in blocks{match b{
            Block::FlowBox{content,..}=>count+=options_fit(content,width),
            Block::Table{value}=>{
                if value.role==TableRole::Options{assert!(value.columns_mm.iter().sum::<f64>()<=width+1e-6);count+=value.rows.iter().flatten().filter(|c|!c.content.is_empty()).count();}
                for row in &value.rows{let mut col=0;for c in row{let span=c.column_span as usize;let w=value.columns_mm[col..col+span].iter().sum();col+=span;count+=options_fit(&c.content,w);}}
            },_=>{}
        }}count
    }
    let actual=if let Some(f)=doc.short_flows.first(){options_fit(&[Block::Table{value:f.table.clone()}],175.)}else{options_fit(&doc.questions[0].blocks,175.)};
    assert_eq!(actual,4,"All four options fit the chosen physical columns");
    doc.validate().unwrap();
    math_bank_render::docx_bytes(&doc).unwrap();
    math_bank_render::print_html(&doc).unwrap();
}

#[test]
fn wide_picture_can_use_measured_options_beside_a_full_width_stem() {
    for option_length in [10, 24] {
        let mut d = fixture(&[30.], &[8], 0.);
        let q = &mut d.questions[0];
        q.figure_group_start = false;
        q.figure_group_end = false;
        let Block::Table { value } = &mut q.blocks[0] else {
            panic!()
        };
        let stem = value.rows[0][0].content.remove(0);
        let picture = value.rows[0][2].content.clone();
        let mut picture = picture;
        let Block::Figure { value: image } = &mut picture[0] else {
            panic!()
        };
        image.width_mm = 102.;
        let before_image = image.clone();
        q.blocks = vec![
            stem,
            Block::Table {
                value: Table {
                    role: TableRole::Options,
                    caption: None,
                    columns_mm: vec![87.5; 2],
                    rows: ['A', 'B', 'C', 'D']
                        .map(|label| c(vec![p(format!("{label}.{}", "字".repeat(option_length)))]))
                        .chunks(2)
                        .map(<[_]>::to_vec)
                        .collect(),
                },
            },
            Block::Table {
                value: Table {
                    role: TableRole::Figures,
                    caption: None,
                    columns_mm: vec![175.],
                    rows: vec![vec![c(picture)]],
                },
            },
        ];
        let before = d.clone();
        let r = fit_print_pages(&mut d, &Metrics(true));
        let candidates = r["figure_layout"]["candidates"].as_array().unwrap();
        let options = candidates.iter().find(|c| c["layout"] == "options-right");
        assert_eq!(options.is_some(), option_length == 10, "{r}");
        assert!(
            !candidates.iter().any(|c| c["layout"] == "question-right"),
            "Wide picture cannot narrow prose"
        );
        if option_length == 10 {
            assert_eq!(options.unwrap()["selected"], true, "{r}");
            assert!(matches!(&d.questions[0].blocks[0], Block::Paragraph { .. }));
            let Block::Table { value } = d.questions[0].blocks.last().unwrap() else {
                panic!()
            };
            assert_eq!(value.columns_mm, vec![70., 3., 102.]);
            let Block::Table { value: opts } = &value.rows[0][0].content[0] else {
                panic!()
            };
            assert_eq!(opts.columns_mm, vec![70.]);
            assert_eq!(opts.rows.len(), 4);
            let Block::Table { value: panel } = &value.rows[0][2].content[0] else {
                panic!()
            };
            let Block::Figure { value: image } = &panel.rows[0][0].content[0] else {
                panic!()
            };
            assert_eq!(*image, before_image);
        }
        let mut renamed = before;
        renamed.questions[0].stable_id = "unrelated".into();
        renamed.questions[0].original_number = "999".into();
        assert_eq!(
            r["figure_layout"],
            fit_print_pages(&mut renamed, &Metrics(true))["figure_layout"]
        );
        let once = d.clone();
        fit_print_pages(&mut d, &Metrics(true));
        assert_eq!(d, once);
        d.validate().unwrap();
        math_bank_render::docx_bytes(&d).unwrap();
        math_bank_render::print_html(&d).unwrap();
    }
}

fn multi_panel_pair()->ExportDocument{
    let mut d=fixture(&[28.,30.],&[7,16],0.);
    d.auto_figures.truncate(1);
    for q in &mut d.questions{q.figure_group_start=false;q.figure_group_end=false;q.tail_policy=math_bank_render::TailPolicy::AutoFigures;}
    let Block::Table{value:first}=&mut d.questions[0].blocks[0]else{panic!()};
    first.columns_mm=vec![104.,3.,68.];
    first.rows[0][0].content.push(Block::Table{value:Table{role:TableRole::Options,caption:None,columns_mm:vec![26.;4],rows:vec![['A','B','C','D'].into_iter().map(|label|c(vec![p(format!("{label}.1"))])).collect()]}});
    let Block::Figure{value:photo}=&mut first.rows[0][2].content[0]else{panic!()};photo.width_mm=68.;
    let Block::Table{value:second}=&mut d.questions[1].blocks[0]else{panic!()};
    second.rows[0][0].content=vec![p("完整测量步骤与理由".repeat(6));6];
    let original=second.rows[0][2].content.clone();let mut next=original.clone();
    let Block::Figure{value}=&mut next[0]else{panic!()};value.height_mm=22.;
    second.rows[0][2].content=[original,next].into_iter().map(|content|Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![34.],rows:vec![vec![c(content)]]}}).collect();
    d
}
#[test]
fn tall_short_question_can_fill_its_hole_with_a_neighbours_existing_multi_picture_panel(){
    let before=multi_panel_pair();let mut d=before.clone();let report=fit_print_pages(&mut d,&Metrics(true));
    assert!(selected(&report).iter().any(|(form,a,b)|*form=="adjacent-sides"&&*a==1&&*b==2),"{report}");
    assert!(report["figure_layout"]["selected"]["excess_text_blank_mm"][1].as_f64().unwrap()<1e-8);
    for i in 0..2{assert_eq!(d.questions[i].blocks,before.questions[i].blocks,"No source text or picture geometry is rewritten");}
    assert_eq!(d.short_flows.len(),1);assert_eq!(d.short_flows[0].count,2);
    let Block::Table{value:rest}=&d.short_flows[0].suffix[0]else{panic!("Restore the neighbour after the borrowed prefix")};
    assert_eq!(rest.columns_mm,vec![138.,3.,34.]);
    assert_eq!(d.short_flows[0].table.columns_mm,vec![104.,3.,68.]);
    d.validate().unwrap();math_bank_render::docx_bytes(&d).unwrap();math_bank_render::print_html(&d).unwrap();
    let mut renamed=before;for q in &mut renamed.questions{q.stable_id="different-id".into();q.original_number="581".into();}
    assert_eq!(report["figure_layout"],fit_print_pages(&mut renamed,&Metrics(true))["figure_layout"]);
}
#[test]
fn multi_picture_neighbour_keeps_metadata_material_manual_page_and_working_budget_boundaries(){
    for case in ["context","kind","manual","material","page","answer","permission","teacher"]{
        let mut d=multi_panel_pair();
        match case{
            "context"=>d.questions[1].flow_context="another section".into(),
            "kind"=>d.questions[1].kind=QuestionKind::Fill,
            "manual"=>d.questions[1].tail_policy=math_bank_render::TailPolicy::SpacingOnly,
            "material"=>d.questions[1].tail_policy=math_bank_render::TailPolicy::Protected,
            "page"=>d.questions[1].blocks.insert(0,Block::PageBreak),
            "answer"=>d.questions[1].answer_lines=30,
            "permission"=>d.questions[1].allow_neighbour_flow=false,
            "teacher"=>d.mode=math_bank_render::PrintMode::InlineFull,_=>unreachable!(),
        }
        let report=fit_print_pages(&mut d,&Metrics(true));
        assert!(!report["figure_layout"]["candidates"].as_array().is_some_and(|cs|cs.iter().any(|c|c["layout"]=="adjacent-sides"&&c["first_question"]==1&&c["last_question"]==2)),"{case}: {report}");
    }
}

#[test]
fn ordinary_solution_diagrams_have_individual_alternatives_without_neighbour_reflow(){
    let mut d=fixture(&[40.],&[8],0.);d.auto_figures.clear();
    let q=&mut d.questions[0];q.kind=QuestionKind::Solution;q.tail_policy=math_bank_render::TailPolicy::AutoFigures;q.figure_group_start=false;q.figure_group_end=false;
    let Block::Table{value}=&q.blocks[0]else{panic!()};
    let mut blocks=value.rows[0][0].content.clone();blocks.push(Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![34.],rows:vec![vec![c(value.rows[0][2].content.clone())]]}});q.blocks=blocks;
    let mut prelude=q.clone();prelude.stable_id="protected-budget".into();prelude.tail_policy=math_bank_render::TailPolicy::Protected;prelude.allow_neighbour_flow=false;prelude.blocks=vec![Block::AnswerSpace{lines:34}];d.questions.insert(0,prelude);
    let before=d.clone();let report=fit_print_pages(&mut d,&Metrics(true));
    assert_eq!(report["individual_solution_recovery"]["adjustments"].as_array().unwrap().len(),1,"{report}");
    assert!(d.short_flows.is_empty());
    assert!(report.get("figure_layout").is_none());
    for policy in [math_bank_render::TailPolicy::Protected,math_bank_render::TailPolicy::SpacingOnly]{
        let mut protected=before.clone();protected.questions[1].tail_policy=policy;let r=fit_print_pages(&mut protected,&Metrics(true));assert!(r.get("figure_layout").is_none());assert_eq!(protected.questions[1].blocks,before.questions[1].blocks);
    }
    let mut renamed=before;for q in &mut renamed.questions{q.stable_id="another".into();q.original_number="9876".into();}assert_eq!(report["individual_solution_recovery"],fit_print_pages(&mut renamed,&Metrics(true))["individual_solution_recovery"]);
}

fn effective_pictures(d:&ExportDocument)->Vec<(f64,f64,Vec<u8>)>{
    fn walk(bs:&[Block],out:&mut Vec<(f64,f64,Vec<u8>)>){for b in bs{match b{Block::Figure{value}=>out.push((value.width_mm,value.height_mm,value.png.to_vec())),Block::Table{value}=>for c in value.rows.iter().flatten(){walk(&c.content,out)},_=>{}}}}
    let mut out=vec![];let mut i=0;
    while i<d.questions.len(){if let Some(f)=d.short_flows.iter().find(|f|f.first==i){walk(&f.prefix,&mut out);walk(&[Block::Table{value:f.table.clone()}],&mut out);walk(&f.suffix,&mut out);i+=f.count;}else{walk(&d.questions[i].blocks,&mut out);i+=1;}}
    out
}
#[test]
fn horizontal_panel_wins_without_borrowing_when_tall_vertical_pictures_waste_height(){
    let mut d=multi_panel_pair();
    let Block::Table{value}=&mut d.questions[1].blocks[0]else{panic!()};
    value.rows[0][0].content=vec![p("完整且简短的条件".into())];
    let Block::Paragraph{content}=&mut value.rows[0][0].content[0]else{panic!()};
    content.push(Inline::AnswerSlot{width_mm:8.,fence_width_mm:2.,parentheses:Some("()".into()),marker_width_mm:0.,right_align:None});
    for b in &mut value.rows[0][2].content{let Block::Table{value}=b else{panic!()};let Block::Figure{value}=&mut value.rows[0][0].content[0]else{panic!()};value.height_mm=55.;}
    let before=d.clone();let report=fit_print_pages(&mut d,&Metrics(true));
    assert!(selected(&report).contains(&("pictures-row",2,2)),"{report}");
    assert_eq!(report["figure_layout"]["selected"]["width_recoveries"],0,"A multi-picture stem must win by its geometry, without extending the existing single-band answer-tail priority");
    assert!(d.short_flows.iter().all(|f|f.first+f.count<=1||f.first>=2),"A direct horizontal row must not be overwritten by a later borrowing pass");
    assert_eq!(effective_pictures(&before),effective_pictures(&d));
    assert!(report["figure_layout"].get("local_hole_recovery").is_none());
    let mut renamed=before;for q in &mut renamed.questions{q.stable_id="unrelated-panel".into();q.original_number="8701".into();}
    assert_eq!(report["figure_layout"],fit_print_pages(&mut renamed,&Metrics(true))["figure_layout"]);
    d.validate().unwrap();math_bank_render::docx_bytes(&d).unwrap();math_bank_render::print_html(&d).unwrap();
}
#[test]
fn multi_panels_compare_horizontal_vertical_and_partial_rows_with_captions_intact(){
    let mut winners=std::collections::BTreeSet::new();
    for paragraphs in [1,4,10,18]{
        let mut d=multi_panel_pair();d.questions.remove(0);d.auto_figures.clear();
        let Block::Table{value}=&mut d.questions[0].blocks[0]else{panic!()};
        value.rows[0][0].content=vec![p("完整条件及理由".repeat(6));paragraphs];
        value.rows[0][2].content.push(Block::Caption{content:vec![Inline::Text{text:"保留整组说明".into(),style:TextStyle::Normal}]});
        let before=effective_pictures(&d);let report=fit_print_pages(&mut d,&Metrics(true));
        let cs=report["figure_layout"]["candidates"].as_array().unwrap();
        assert!(cs.iter().any(|c|c["layout"]=="pictures-row"));assert!(cs.iter().any(|c|c["layout"]=="pictures-right"));
        for (name,_,_) in selected(&report){winners.insert(name.to_string());}
        assert_eq!(before,effective_pictures(&d));
        let html=math_bank_render::print_html(&d).unwrap();assert_eq!(html.matches("保留整组说明").count(),1);d.validate().unwrap();
    }
    assert!(winners.contains("pictures-row"),"{winners:?}");
    assert!(winners.contains("pictures-right")||winners.contains("existing-single"),"Long prose must retain a safe side layout when it is better: {winners:?}");
}
#[test]
fn explicit_and_opaque_multi_picture_panels_are_not_rearranged(){
    for case in ["manual","material","page","working","teacher","caption-ambiguity"]{
        let mut d=multi_panel_pair();d.questions.remove(0);d.auto_figures.clear();
        match case{
            "manual"=>d.questions[0].tail_policy=math_bank_render::TailPolicy::SpacingOnly,
            "material"=>d.questions[0].tail_policy=math_bank_render::TailPolicy::Protected,
            "page"=>d.questions[0].blocks.insert(0,Block::PageBreak),
            "working"=>{d.questions[0].kind=QuestionKind::Solution;d.questions[0].answer_lines=30;},
            "teacher"=>d.mode=math_bank_render::PrintMode::InlineFull,
            "caption-ambiguity"=>{let Block::Table{value}=&mut d.questions[0].blocks[0]else{panic!()};value.rows[0][2].content.insert(0,Block::Caption{content:vec![Inline::Text{text:"插入点说明".into(),style:TextStyle::Normal}]});},_=>unreachable!(),
        }
        let before=d.clone();let report=fit_print_pages(&mut d,&Metrics(true));
        assert!(report.get("figure_layout").is_none(),"{case}: {report}");assert_eq!(before.questions[0].blocks,d.questions[0].blocks,"{case}");
    }
}

#[test]
fn three_wide_pictures_keep_a_side_panel_instead_of_a_sparse_singleton_row(){
    let mut d=multi_panel_pair();d.questions.remove(0);d.auto_figures.clear();
    let Block::Table{value}=&mut d.questions[0].blocks[0]else{panic!()};
    value.columns_mm=vec![102.,3.,70.];value.rows[0][0].content=vec![p("简短且完整的条件".into())];
    let first=value.rows[0][2].content[0].clone();value.rows[0][2].content=vec![first.clone(),first.clone(),first];
    for(i,b)in value.rows[0][2].content.iter_mut().enumerate(){let Block::Table{value}=b else{panic!()};value.columns_mm=vec![70.];let Block::Figure{value:picture}=&mut value.rows[0][0].content[0]else{panic!()};picture.width_mm=70.;picture.height_mm=20.;value.rows[0][0].content[1]=Block::Caption{content:vec![Inline::Text{text:format!("图{}说明",i+1),style:TextStyle::Normal}]};}
    let pictures=effective_pictures(&d);let report=fit_print_pages(&mut d,&Metrics(true));
    assert!(!selected(&report).contains(&("pictures-row",1,1)),"A leftover narrow picture cannot occupy a full text row: {report}");
    assert_eq!(report["figure_layout"]["selected"]["sparse_single_rows"],0);
    assert_eq!(pictures,effective_pictures(&d));let html=math_bank_render::print_html(&d).unwrap();for i in 1..=3{assert_eq!(html.matches(&format!("图{i}说明")).count(),1);}d.validate().unwrap();
}

#[test]
fn a_single_picture_needs_sixty_percent_of_the_text_width_to_use_a_free_row(){
    for width in [104.9,105.,105.1]{
        let mut d=fixture(&[24.],&[12],0.);
        d.questions[0].tail_policy=math_bank_render::TailPolicy::AutoFigures;
        d.questions[0].figure_group_start=false;d.questions[0].figure_group_end=false;
        let Block::Table{value}=&d.questions[0].blocks[0]else{panic!()};
        let mut text=value.rows[0][0].content.clone();let mut photo=value.rows[0][2].content.clone();
        let Block::Figure{value}=&mut photo[0]else{panic!()};value.width_mm=width;
        text.push(Block::Table{value:Table{role:TableRole::Options,caption:None,columns_mm:vec![43.75;4],rows:vec![['A','B','C','D'].into_iter().map(|label|c(vec![p(format!("{label}.1"))])).collect()]}});
        text.push(Block::Table{value:Table{role:TableRole::Figures,caption:None,columns_mm:vec![175.],rows:vec![vec![c(photo)]]}});d.questions[0].blocks=text;
        let before=d.clone();let pictures=effective_pictures(&d);let report=fit_print_pages(&mut d,&Metrics(true));
        let cs=report["figure_layout"]["candidates"].as_array().unwrap();
        assert_eq!(cs.iter().any(|c|c["layout"]=="picture-below"),width>=105.,"{width}: {report}");
        assert_eq!(report["figure_layout"]["selected"]["sparse_single_rows"],0,"{report}");
        assert_eq!(pictures,effective_pictures(&d));d.validate().unwrap();
        let mut renamed=before;renamed.questions[0].stable_id="independent-width-boundary".into();renamed.questions[0].original_number="800".into();assert_eq!(report["figure_layout"],fit_print_pages(&mut renamed,&Metrics(true))["figure_layout"]);
    }
}

fn side_then_shared_fixture()->ExportDocument{
    let mut d=fixture(&[28.,42.,32.],&[8,8,8],0.);
    for(i,q)in d.questions.iter_mut().enumerate(){
        q.figure_group_start=false;q.figure_group_end=false;q.tail_policy=math_bank_render::TailPolicy::AutoFigures;
        let Block::Table{value}=&mut q.blocks[0]else{panic!()};
        let width=if i==0{80.}else{50.};let left=175.-3.-width;
        value.columns_mm=vec![left,3.,width];
        value.rows[0][0].content.push(Block::Table{value:Table{role:TableRole::Options,caption:None,columns_mm:vec![left/4.;4],rows:vec![['A','B','C','D'].into_iter().map(|l|c(vec![p(format!("{l}.1"))])).collect()]}});
        let Block::Figure{value}=&mut value.rows[0][2].content[0]else{panic!()};value.width_mm=width;
    }
    d
}
#[test]
fn side_band_and_following_shared_row_are_measured_as_one_composed_candidate(){
    let before=side_then_shared_fixture();let mut d=before.clone();let report=fit_print_pages(&mut d,&Metrics(true));
    assert!(selected(&report).contains(&("side-to-shared-row",1,3)),"{report}");
    assert_eq!(effective_pictures(&before),effective_pictures(&d));
    assert!(d.short_flows.iter().any(|f|f.first==0&&f.count==2));
    assert!(d.questions[1].blocks.iter().all(|b|!matches!(b,Block::Figure{..})));
    assert!(d.questions[2].figure_group_start&&d.questions[2].figure_group_end);
    d.validate().unwrap();math_bank_render::docx_bytes(&d).unwrap();let html=math_bank_render::print_html(&d).unwrap();
    assert_eq!(html.matches("class=\"figure-batch\"").count(),1);
    let mut renamed=before;for q in &mut renamed.questions{q.stable_id="another-shared-source".into();q.original_number="901".into();}
    assert_eq!(report["figure_layout"],fit_print_pages(&mut renamed,&Metrics(true))["figure_layout"]);
    let once=d.clone();fit_print_pages(&mut d,&Metrics(true));assert_eq!(once,d);
}
#[test]
fn the_composed_candidate_can_require_a_neighbour_despite_an_owner_only_alternative(){
    let mut d=side_then_shared_fixture();
    let Block::Table{value}=&mut d.questions[0].blocks[0]else{panic!()};
    value.columns_mm=vec![138.,3.,34.];
    let Block::Figure{value}=&mut value.rows[0][2].content[0]else{panic!()};value.width_mm=34.;value.height_mm=20.5;
    let before=effective_pictures(&d);let r=fit_print_pages(&mut d,&Metrics(true));
    assert!(r["figure_layout"]["candidates"].as_array().unwrap().iter().any(|c|c["first_question"]==1&&c["last_question"]==3&&c["layout"]=="side-to-shared-row"),"{r}");
    assert_eq!(before,effective_pictures(&d));d.validate().unwrap();
}
#[test]
fn composing_a_side_band_with_a_shared_row_keeps_existing_protection_boundaries(){
    for case in ["context","kind","manual","material","page","working","permission","teacher"]{
        let mut d=side_then_shared_fixture();
        match case{
            "context"=>d.questions[1].flow_context="different section".into(),
            "kind"=>d.questions[1].kind=QuestionKind::Fill,
            "manual"=>d.questions[1].tail_policy=math_bank_render::TailPolicy::SpacingOnly,
            "material"=>d.questions[1].tail_policy=math_bank_render::TailPolicy::Protected,
            "page"=>d.questions[1].blocks.insert(0,Block::PageBreak),
            "working"=>d.questions[1].answer_lines=3,
            "permission"=>d.questions[1].allow_neighbour_flow=false,
            "teacher"=>d.mode=math_bank_render::PrintMode::InlineFull,_=>unreachable!(),
        }
        let report=fit_print_pages(&mut d,&Metrics(true));
        assert!(!report["figure_layout"]["candidates"].as_array().is_some_and(|cs|cs.iter().any(|c|c["layout"]=="side-to-shared-row")),"{case}: {report}");
    }
}
