use math_bank_core::{export_tree::Node, print_rules::PrintMetrics};
use math_bank_render::{
    Block, ExportDocument, Inline, QuestionKind, Table, TableCell, TableRole, TextStyle,
    fit_print_pages, prototype_document,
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
        self.0.then_some(font * 1.3)
    }
    fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
        self.0.then_some((font * 2., font * 1.3))
    }
    fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
        None
    }
}
fn paragraph(text: &str) -> Block {
    Block::Paragraph {
        content: vec![Inline::Text {
            text: text.into(),
            style: TextStyle::Normal,
        }],
    }
}
fn cell(content: Vec<Block>) -> TableCell {
    TableCell {
        content,
        column_span: 1,
        row_span: 1,
        header: false,
    }
}
fn fixture(owner: usize, choice: bool) -> ExportDocument {
    let mut doc = prototype_document();
    doc.title = "Short flow independent fixture".into();
    doc.questions.truncate(1);
    let mut picture = doc.questions[0]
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
    picture.width_mm = 40.;
    picture.height_mm = 42.;
    let mut q = doc.questions[0].clone();
    q.kind = if choice {
        QuestionKind::Choice
    } else {
        QuestionKind::Fill
    };
    q.answer = None;
    q.answer_lines = 0;
    q.score = None;
    q.allow_neighbour_flow = true;
    let options = Block::Table {
        value: Table {
            role: TableRole::Options,
            caption: None,
            columns_mm: vec![43.75; 4],
            rows: vec![vec![
                cell(vec![paragraph("A. 一个完整的选项")]),
                cell(vec![paragraph("B. 另一个完整选项")]),
                cell(vec![paragraph("C. 选项文字及公式")]),
                cell(vec![paragraph("D. 最后一项的结果")]),
            ]],
        },
    };
    q.blocks = vec![paragraph("已知图中的条件，求指定角的度数。")];
    if choice {
        q.blocks.push(options);
    }
    doc.questions = vec![q.clone(), q];
    for (i, q) in doc.questions.iter_mut().enumerate() {
        q.stable_id = format!("independent-{i}");
        q.original_number = (81 + i).to_string();
    }
    let body = doc.questions[owner].blocks.clone();
    doc.questions[owner].blocks = vec![Block::Table {
        value: Table {
            role: TableRole::Layout,
            caption: None,
            columns_mm: vec![130., 5., 40.],
            rows: vec![vec![
                cell(body),
                cell(vec![]),
                cell(vec![
                    Block::Figure { value: picture },
                    Block::Caption {
                        content: vec![Inline::Text {
                            text: format!("第{}题", owner + 1),
                            style: TextStyle::Normal,
                        }],
                    },
                ]),
            ]],
        },
    }];
    doc
}
#[test]
fn full_width_prompt_and_options_side_figure_can_use_neighbour_space(){
    let mut doc=fixture(0,true);
    let neighbour=doc.questions[1].clone();doc.questions.extend([neighbour.clone(),neighbour]);
    let Block::Table{value}=&mut doc.questions[0].blocks[0]else{panic!()};
    let opening=value.rows[0][0].content.remove(0);
    doc.questions[0].blocks.insert(0,opening);
    let before=doc.questions.clone();
    fit_print_pages(&mut doc,&Metrics(true));
    assert_eq!(doc.questions,before);
    assert_eq!(doc.short_flows.len(),1,"A full-width prompt must not exclude an options-side picture from local flow");
    assert!(doc.short_flows[0].count>=2);
    fn text(blocks:&[Block])->String{blocks.iter().map(|b|match b{
        Block::FlowBox{content,..}=>text(content),
        Block::Paragraph{content}|Block::Caption{content}=>content.iter().filter_map(|i|match i{Inline::Text{text,..}|Inline::StyledText{text,..}=>Some(text.as_str()),_=>None}).collect(),
        Block::Table{value}=>value.rows.iter().flatten().map(|c|text(&c.content)).collect(),_=>String::new(),
    }).collect()}
    let flow=&doc.short_flows[0];
    assert!(!text(&flow.prefix).contains("已知图中的条件"),"An owner prefix must not be detached above a low picture shared with the following question");
    let html=math_bank_render::print_html(&doc).unwrap();
    assert_eq!(html.matches("已知图中的条件").count(),4);
    let mut renamed=doc.clone();renamed.short_flows.clear();
    for q in &mut renamed.questions{q.stable_id="different".into();q.original_number="999".into();}
    fit_print_pages(&mut renamed,&Metrics(true));assert_eq!(renamed.short_flows,doc.short_flows);
}
#[test]
fn nonempty_flow_rows_use_natural_height_and_empty_spacers_remain_explicit(){
    use std::io::Read;
    let mut doc=geometry_fixture(32.,1,false,false);fit_print_pages(&mut doc,&Metrics(true));
    assert_eq!(doc.short_flows.len(),1);
    let flow=&mut doc.short_flows[0];
    for row in &mut flow.table.rows{for cell in row{for b in &mut cell.content{if let Block::FlowBox{content,height_mm,..}=b{if !content.is_empty(){*height_mm*=4.;}}}}}
    flow.prefix.insert(0,Block::FlowBox{content:vec![],height_mm:3.,gap_before_mm:0.});
    let bytes=math_bank_render::docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    assert!(!xml.contains("w:trHeight"),"Measured formula heights must not stretch Word rows");
    assert!(xml.contains("w:line=\"170\" w:lineRule=\"exact\""));
    let html=math_bank_render::print_html(&doc).unwrap();assert!(!html.contains("<tr style=\"height:"));assert!(html.contains("min-height:3mm"));
}
#[test]
fn neighbouring_text_fills_both_sides_of_an_owner_without_changing_questions() {
    for owner in [0, 1] {
        for choice in [false, true] {
            let mut doc = fixture(owner, choice);
            let neighbour = doc.questions[1 - owner].clone();
            doc.questions.splice(
                0..0,
                [neighbour.clone(), neighbour.clone(), neighbour.clone()],
            );
            doc.questions
                .extend([neighbour.clone(), neighbour.clone(), neighbour]);
            let before = doc.questions.clone();
            fit_print_pages(&mut doc, &Metrics(true));
            assert_eq!(doc.short_flows.len(), 1);
            assert_eq!(doc.questions, before);
            let flow = &doc.short_flows[0];
            assert_eq!(flow.table.role, TableRole::FlowGrid);
            assert_eq!(flow.first + flow.owner_offset, owner + 3);
            assert!(
                flow.count > 2,
                "A tall picture can use space beyond a single neighbour"
            );
            if !choice {
                assert!(flow.existing_space);
                assert_eq!((flow.borrowed_above, flow.borrowed_below), (0, 0));
            }
            let html = math_bank_render::print_html(&doc).unwrap();
            assert_eq!(
                html.matches("class=\"print-table table-flow-grid\"")
                    .count(),
                1
            );
            assert_eq!(html.matches("data:image/png").count(), 1);
            assert!(html.contains("1. ") && html.contains("2. "));
            let mut renamed = doc.clone();
            renamed.short_flows.clear();
            for q in &mut renamed.questions {
                q.stable_id = "renamed-question".into();
                q.original_number = "999".into();
            }
            fit_print_pages(&mut renamed, &Metrics(true));
            assert_eq!(renamed.short_flows, doc.short_flows);
            let once = doc.clone();
            fit_print_pages(&mut doc, &Metrics(true));
            assert_eq!(doc, once);
        }
    }
}
#[test]
fn prepared_figure_row_keeps_the_same_local_flow_as_a_plain_figure() {
    let mut doc = fixture(1, false);
    let neighbour = doc.questions[0].clone();
    doc.questions.splice(
        0..0,
        [neighbour.clone(), neighbour.clone(), neighbour.clone()],
    );
    doc.questions.extend([neighbour.clone(), neighbour]);
    let Block::Table { value } = &mut doc.questions[4].blocks[0] else {
        panic!()
    };
    let content = std::mem::take(&mut value.rows[0][2].content);
    value.rows[0][2].content = vec![Block::Table {
        value: Table {
            role: TableRole::Figures,
            caption: None,
            columns_mm: vec![40.],
            rows: vec![vec![cell(content)]],
        },
    }];
    fit_print_pages(&mut doc, &Metrics(true));
    assert_eq!(
        doc.short_flows.len(),
        1,
        "Normal print preparation wraps image and caption in a figure-row table"
    );
}
fn geometry_fixture(
    height: f64,
    length: usize,
    at_start: bool,
    above_free: bool,
) -> ExportDocument {
    let mut doc = fixture(1, false);
    let mut neighbour = doc.questions[0].clone();
    neighbour.blocks = vec![paragraph(&"独立条件".repeat(10))];
    let owner = doc.questions.remove(1);
    doc.questions = if at_start {
        vec![]
    } else if above_free {
        vec![doc.questions[0].clone(); 4]
    } else {
        vec![neighbour.clone(); 4]
    };
    let index = doc.questions.len();
    doc.questions.push(owner);
    doc.questions.extend(vec![neighbour; 4]);
    let Block::Table { value } = &mut doc.questions[index].blocks[0] else {
        panic!()
    };
    value.rows[0][0].content = vec![paragraph(&"完整条件".repeat(length))];
    let Block::Figure { value } = &mut value.rows[0][2].content[0] else {
        panic!()
    };
    value.height_mm = height;
    doc
}
#[test]
fn actual_geometry_uses_one_to_five_neighbours_and_falls_back_at_a_boundary() {
    for (height, length, at_start, above_free, expected) in [
        (16., 1, false, true, (0, 1)),
        (16., 1, false, false, (1, 1)),
        (32., 1, false, false, (1, 2)),
        (48., 1, false, false, (2, 2)),
        (56., 1, false, false, (2, 3)),
        (32., 23, true, false, (0, 2)),
    ] {
        let mut doc = geometry_fixture(height, length, at_start, above_free);
        let before = doc.questions.clone();
        fit_print_pages(&mut doc, &Metrics(true));
        assert_eq!(
            doc.short_flows.len(),
            1,
            "height {height}, boundary {at_start}"
        );
        let flow = &doc.short_flows[0];
        assert_eq!((flow.borrowed_above, flow.borrowed_below), expected);
        assert_eq!(doc.questions, before);
    }
}
#[test]
fn joint_selection_preserves_borrowing_preference_or_uses_fewer_neighbours() {
    for (height, length, at_start, above_free, expected) in [
        (16., 1, false, true, (0, 1)),
        (16., 1, false, false, (1, 1)),
        (32., 1, false, false, (1, 2)),
        (48., 1, false, false, (2, 2)),
        (56., 1, false, false, (2, 3)),
        (32., 23, true, false, (0, 2)),
    ] {
        let mut doc = geometry_fixture(height, length, at_start, above_free);
        let owner = if at_start { 0 } else { 4 };
        doc.auto_figures.push(math_bank_render::AutoFigure { question: owner, horizontal_units: 1 });
        let report = fit_print_pages(&mut doc, &Metrics(true));
        assert_eq!(report["figure_layout"]["status"], "selected", "{report}");
        assert_eq!(doc.short_flows.len(), 1, "{report}");
        let flow = &doc.short_flows[0];
        // Searching bounded subranges can expose a valid plan using fewer actual
        // neighbours than the old full-range search. Preserve the preference.
        let rank = |(a,b): (usize,usize)| (a+b,a.abs_diff(b),a);
        assert!(rank((flow.borrowed_above,flow.borrowed_below)) <= rank(expected), "{report}");
        // Balance is a tie-break at the same borrowing count, not a reason to
        // reject a safe plan that uses fewer neighbours than the old search.
        if !at_start && flow.borrowed_above+flow.borrowed_below==expected.0+expected.1 { assert!(flow.borrowed_above.abs_diff(flow.borrowed_below)<=1 && flow.borrowed_below>=flow.borrowed_above,"height={height}, length={length}, above_free={above_free}, actual=({}, {})",flow.borrowed_above,flow.borrowed_below); }
    }
}
#[test]
fn image_band_restores_full_width_on_both_sides_of_a_long_prompt() {
    let mut doc = geometry_fixture(16., 80, false, false);
    fit_print_pages(&mut doc, &Metrics(true));
    assert_eq!(doc.short_flows.len(), 1);
    let flow = &doc.short_flows[0];
    assert!(!flow.prefix.is_empty() && !flow.suffix.is_empty());
    // Each same-width semantic fragment remains one paragraph for reader wrapping.
    assert!(flow.table.rows.iter().all(|r| r[0].content.len() == 1));
    math_bank_render::docx_bytes(&doc).unwrap();
    math_bank_render::print_html(&doc).unwrap();
}
#[test]
fn unknown_long_wide_manual_or_semantic_boundaries_do_not_force_grouping() {
    for boundary in 0..9 {
        let mut doc = fixture(0, false);
        match boundary {
            0 => doc.mode = math_bank_render::PrintMode::InlineFull,
            1 => doc.questions[1].allow_neighbour_flow = false,
            2 => doc.questions[1].kind = QuestionKind::Choice,
            3 => doc.questions[1].blocks.insert(0, Block::PageBreak),
            4 => doc.questions[1].answer_lines = 3,
            5 => doc.questions[1].blocks = vec![paragraph(&"连续长段落".repeat(160))],
            6 => {
                doc.questions[1].blocks = vec![Block::Paragraph {
                    content: vec![Inline::Blank { width_mm: 145. }],
                }]
            }
            7 => {
                doc.questions[0].figure_group_start = true;
                doc.questions[0].figure_group_end = true;
            }
            _ => {}
        }
        let report = fit_print_pages(&mut doc, &Metrics(boundary != 8));
        assert!(doc.short_flows.is_empty(), "boundary {boundary}: {report}");
    }
    // Already balanced beside its own picture: neighbouring text would add height.
    let mut doc = fixture(0, false);
    let Block::Table { value } = &mut doc.questions[0].blocks[0] else {
        panic!()
    };
    value.rows[0][0].content = vec![paragraph(&"完整条件".repeat(80))];
    fit_print_pages(&mut doc, &Metrics(true));
    assert!(doc.short_flows.is_empty());
}
#[test]
fn page_tail_does_not_move_a_short_group_to_an_extra_page() {
    let mut doc = fixture(0, false);
    let mut preceding = prototype_document().questions.remove(0);
    preceding.answer = None;
    preceding.answer_lines = 0;
    let Block::Table { value } = &doc.questions[0].blocks[0] else {
        panic!()
    };
    let Block::Figure { value: picture } = &value.rows[0][2].content[0] else {
        panic!()
    };
    let mut tall = picture.clone();
    tall.height_mm = 190.;
    preceding.blocks = vec![Block::Figure { value: tall }];
    doc.questions.insert(0, preceding);
    fit_print_pages(&mut doc, &Metrics(true));
    assert!(doc.short_flows.is_empty());
}
#[test]
fn adapter_retains_source_manual_space_boundary_after_short_question_preparation() {
    use math_bank_core::export_input::{ExportFormat, ExportInput, ExportRequest, ExportSource};
    use serde_json::json;
    for (manual, original, expected) in [
        (0, None, true),
        (3, None, false),
        (3, Some(0), true),
        (3, Some(2), false),
    ] {
        let mut source = json!({"id":1,"source_key":"synthetic:space","question_type":"填空题","answer_space":manual,"pages":[{"html":"<p>完整条件和填空。</p>"}]});
        if let Some(value) = original {
            source["_print_source_answer_space"] = value.into();
        }
        let mut prepared = source.clone();
        prepared["answer_space"] = 0.into();
        let input = ExportInput {
            request: ExportRequest {
                source: ExportSource::Catalog {
                    question_ids: vec![1],
                },
                format: ExportFormat::Docx,
                teacher: false,
                title: None,
                settings: None,
            },
            title: "Independent space boundary".into(),
            filename: "space.docx".into(),
            settings: json!({}),
            questions: vec![source],
        };
        let doc = ExportDocument::from_prepared(&input, &[prepared], "test", &mut |_| {
            panic!("no assets")
        })
        .unwrap();
        assert_eq!(doc.questions[0].allow_neighbour_flow, expected);
    }
}
#[test]
fn natural_html_wrapping_retains_closing_punctuation_and_fill_markers() {
    use math_bank_render::{Math, MathStyle, MathTokenKind};
    let mut doc = prototype_document();
    doc.questions.truncate(1);
    doc.questions[0].blocks = vec![Block::Paragraph {
        content: vec![
            Inline::Text {
                text: "完整条件中的说明文字".into(),
                style: TextStyle::Normal,
            },
            Inline::Formula {
                value: Math::Row {
                    children: vec![Math::Token {
                        text: ")".into(),
                        style: MathStyle::Upright,
                        role: MathTokenKind::Operator,
                        form: None,
                        stretchy: None,
                    }],
                },
            },
            Inline::Blank { width_mm: 16. },
            Inline::Text {
                text: "▲个.".into(),
                style: TextStyle::Normal,
            },
            Inline::Formula {
                value: Math::identifier("x"),
            },
        ],
    }];
    let html = math_bank_render::print_html(&doc).unwrap();
    assert!(html.contains("说明文字</span>)"));
    assert_eq!(
        html.matches("<math").count(),
        1,
        "Real expressions stay MathML; isolated punctuation participates in natural prose breaking"
    );
    assert!(html.contains("class=\"fill-token\" style=\"white-space:nowrap\""));
    assert!(html.contains("▲个.</span></span>"));
}
