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
            "teacher" => d.teacher = true,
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
fn page_separation_has_priority_over_a_shorter_shared_group() {
    let mut found = false;
    for preceding in (200..=230).step_by(2) {
        let mut doc = fixture(&[30., 30.], &[1, 1], preceding as f64);
        let report = fit_print_pages(&mut doc, &Metrics(true));
        let r = &report["figure_layout"];
        if r["status"] == "selected"
            && r["selected"]["separated_figures"][1].as_u64()
                < r["baseline"]["separated_figures"][1].as_u64()
        {
            assert!(
                r["selected"]["occupied_height_mm"][1].as_f64()
                    > r["baseline"]["occupied_height_mm"][1].as_f64()
            );
            found = true;
            break;
        }
    }
    assert!(
        found,
        "Exercise a taller individual layout that preserves question/image association"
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
    assert!(
        selected(&report).iter().any(|c| c.0 == "question-right"),
        "{report}"
    );
    let Block::Table { value } = &doc.questions[0].blocks[0] else {
        panic!()
    };
    let options = value.rows[0][0]
        .content
        .iter()
        .find_map(|b| match b {
            Block::Table { value } if value.role == TableRole::Options => Some(value),
            _ => None,
        })
        .unwrap();
    assert_eq!(options.columns_mm, vec![69.; 2]);
    assert_eq!(options.rows.len(), 2);
    doc.validate().unwrap();
    math_bank_render::docx_bytes(&doc).unwrap();
    math_bank_render::print_html(&doc).unwrap();
}
