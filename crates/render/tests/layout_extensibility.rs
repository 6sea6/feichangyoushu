use math_bank_core::{export_tree::Node, print_rules::PrintMetrics};
use math_bank_render::{
    AutoFigure, Block, ExportDocument, Inline, LayoutEngine, PrintLayoutSpec, QuestionKind, Table,
    TableCell, TableRole, TextStyle, docx_bytes, fit_print_pages_for_output, print_html,
    prototype_document,
};
use std::io::{Cursor, Read};
use zip::ZipArchive;

struct DeterministicMetrics;
impl PrintMetrics for DeterministicMetrics {
    fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
        Some(
            text.chars()
                .map(|c| if c.is_ascii() { font * 0.5 } else { font })
                .sum(),
        )
    }
    fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
        Some(font * 1.2)
    }
    fn text_height_with_baseline_pt(&self, _: &str, font: f64) -> Option<f64> {
        Some(font * 1.3)
    }
    fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
        Some((font, font * 1.2))
    }
    fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
        None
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

fn multi_question_auto_figure_fixture() -> ExportDocument {
    let mut doc = prototype_document();
    let template = doc.questions[0].clone();
    let sample_fig = template
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Figure { value } => Some(value.clone()),
            _ => None,
        })
        .expect("prototype has figure");

    doc.questions.clear();
    doc.short_flows.clear();
    doc.auto_figures.clear();
    doc.figure_choices_done = false;
    doc.title = "版式扩展与身份无关性验证卷".into();

    let specs: [(usize, Option<f64>, usize); 5] = [
        (0, Some(38.0), 18),
        (1, None, 22),
        (2, Some(30.0), 16),
        (3, Some(32.0), 16),
        (4, None, 26),
    ];

    for (idx, fig_height, repeat_len) in specs {
        let mut q = template.clone();
        q.stable_id = format!("pkg-a::q-{}", idx + 101);
        q.original_number = (idx + 51).to_string();
        q.number_embedded = false;
        q.kind = QuestionKind::Choice;
        q.answer_lines = 0;
        q.answer = None;
        q.score = Some(3.0);
        q.allow_neighbour_flow = true;
        q.flow_context = "choice-section".into();
        q.figure_group_start = idx == 2;
        q.figure_group_end = idx == 3;
        q.keep_figure_group = false;

        let stem = Block::Paragraph {
            content: vec![Inline::Text {
                text: "已知平面直角坐标系中的几何图形满足给定度量关系，".repeat(repeat_len / 12 + 1),
                style: TextStyle::Normal,
            }],
        };

        if let Some(h) = fig_height {
            let mut img = sample_fig.clone();
            img.width_mm = 34.0;
            img.height_mm = h;
            q.blocks = vec![Block::Table {
                value: Table {
                    role: TableRole::Layout,
                    caption: None,
                    columns_mm: vec![138.0, 3.0, 34.0],
                    rows: vec![vec![
                        cell(vec![stem]),
                        cell(vec![]),
                        cell(vec![
                            Block::Figure { value: img },
                            Block::Caption {
                                content: vec![Inline::Text {
                                    text: "（示意图）".into(),
                                    style: TextStyle::Normal,
                                }],
                            },
                        ]),
                    ]],
                },
            }];
            doc.auto_figures.push(AutoFigure {
                question: idx,
                horizontal_units: 1,
            });
        } else {
            q.blocks = vec![stem];
        }
        doc.questions.push(q);
    }
    doc
}

fn read_zip_entry(bytes: &[u8], name: &str) -> String {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("valid docx zip");
    let mut file = archive.by_name(name).expect("zip entry exists");
    let mut text = String::new();
    file.read_to_string(&mut text).expect("utf-8 xml");
    text
}

#[test]
fn custom_layout_spec_propagates_across_fitting_docx_html_and_engine_cache() {
    let custom_spec = PrintLayoutSpec {
        page_width_mm: 250.0,
        page_height_mm: 353.0,
        margin_top_mm: 20.0,
        margin_bottom_mm: 20.0,
        margin_left_mm: 20.0,
        margin_right_mm: 20.0,
        allow_neighbour_borrowing: false,
        allow_tight_line_spacing: false,
        max_spacing_reduction_pct: 10,
        ..PrintLayoutSpec::standard_a4()
    };
    custom_spec.validate().expect("B4-like custom spec should be valid");
    assert_eq!(custom_spec.body_width_mm(), 210.0);

    let mut standard_doc = multi_question_auto_figure_fixture();
    let mut custom_doc = standard_doc.clone();
    custom_doc.layout_spec = custom_spec.clone();

    let engine = LayoutEngine::default();
    let r_std = engine
        .layout(&mut standard_doc, &DeterministicMetrics, Some("test-font-sig"), true, &mut |_| {})
        .expect("standard A4 layout");
    assert_eq!(r_std["layout_engine"]["cache_hit"], false);

    let mut custom_for_cache = custom_doc.clone();
    let r_custom = engine
        .layout(
            &mut custom_for_cache,
            &DeterministicMetrics,
            Some("test-font-sig"),
            true,
            &mut |_| {},
        )
        .expect("custom spec layout must miss A4 cache");
    assert_eq!(
        r_custom["layout_engine"]["cache_hit"],
        false,
        "changing PrintLayoutSpec must produce a distinct LayoutEngine cache key"
    );

    let mut custom_hit = custom_doc.clone();
    let r_custom_hit = engine
        .layout(&mut custom_hit, &DeterministicMetrics, Some("test-font-sig"), true, &mut |_| {})
        .expect("second custom spec layout should hit cache");
    assert_eq!(r_custom_hit["layout_engine"]["cache_hit"], true);

    assert!(
        custom_for_cache
            .short_flows
            .iter()
            .all(|f| f.borrowed_above == 0 && f.borrowed_below == 0),
        "allow_neighbour_borrowing=false must disable cross-question borrowing"
    );
    assert!(
        custom_for_cache.questions.iter().all(|q| !q.tight_line_spacing),
        "allow_tight_line_spacing=false must forbid tight_line_spacing"
    );
    assert!(
        custom_for_cache
            .questions
            .iter()
            .all(|q| q.spacing_reduction <= 10),
        "max_spacing_reduction_pct=10 must cap spacing_reduction"
    );

    // Verify DOCX section geometry reflects 250mm x 353mm and 20mm margins
    let docx = docx_bytes(&custom_for_cache).expect("docx generation");
    let doc_xml = read_zip_entry(&docx, "word/document.xml");
    let expected_w = (250.0_f64 * 1440.0 / 25.4).round() as i64;
    let expected_h = (353.0_f64 * 1440.0 / 25.4).round() as i64;
    let expected_m = (20.0_f64 * 1440.0 / 25.4).round() as i64;
    assert!(
        doc_xml.contains(&format!("w:w=\"{expected_w}\""))
            && doc_xml.contains(&format!("w:h=\"{expected_h}\"")),
        "DOCX w:pgSz must match custom PrintLayoutSpec"
    );
    assert!(
        doc_xml.contains(&format!("w:left=\"{expected_m}\""))
            && doc_xml.contains(&format!("w:right=\"{expected_m}\"")),
        "DOCX w:pgMar must match custom PrintLayoutSpec"
    );

    // Verify PDF/Print HTML CSS reflects custom @page and 210mm body width
    let mut pdf_custom = custom_doc;
    let _ = fit_print_pages_for_output(&mut pdf_custom, &DeterministicMetrics, false);
    let html = print_html(&pdf_custom).expect("print_html generation");
    assert!(html.contains("@page { size:250mm 353mm; margin:20mm 20mm 20mm; }"));
    assert!(html.contains("body { margin:0; width:210mm;"));
}

#[test]
fn layout_decisions_are_invariant_to_question_identity_and_original_numbering() {
    let mut doc_a = multi_question_auto_figure_fixture();
    let mut doc_b = doc_a.clone();

    for (idx, q) in doc_b.questions.iter_mut().enumerate() {
        q.stable_id = format!("completely-renamed-package-{idx}::uuid-999{}", idx * 7);
        q.original_number = format!("{}", 800 + idx * 13);
    }

    for office in [true, false] {
        let mut solved_a = doc_a.clone();
        let mut solved_b = doc_b.clone();
        let report_a = fit_print_pages_for_output(&mut solved_a, &DeterministicMetrics, office);
        let report_b = fit_print_pages_for_output(&mut solved_b, &DeterministicMetrics, office);

        assert_eq!(
            report_a["figure_layout"],
            report_b["figure_layout"],
            "DP figure_layout must be 100% invariant to stable_id and original_number (office={office})"
        );
        assert_eq!(
            solved_a.short_flows, solved_b.short_flows,
            "ShortQuestionFlow geometry must be 100% invariant to identity (office={office})"
        );
        for (qa, qb) in solved_a.questions.iter().zip(&solved_b.questions) {
            assert_eq!(qa.blocks, qb.blocks);
            assert_eq!(qa.spacing_reduction, qb.spacing_reduction);
            assert_eq!(qa.tight_line_spacing, qb.tight_line_spacing);
            assert_eq!(qa.compact_spacing, qb.compact_spacing);
            assert_eq!(qa.keep_short_intro, qb.keep_short_intro);
        }
    }

    // Mutate title to verify title change alone updates header geometry cleanly without panicking
    doc_a.title = "另一份标题试卷".into();
    let _ = fit_print_pages_for_output(&mut doc_a, &DeterministicMetrics, true);
}
