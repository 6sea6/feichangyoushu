use super::*;

#[test]
fn underfilled_pages_prefer_existing_working_lines_and_keep_every_page_boundary() {
    for office in [true, false] {
        for writing in [true, false] {
            let mut d = fixture(1.);
            let mut short = d.questions[0].clone();
            short.blocks = vec![p("A complete question."); 3];
            short.tail_policy = crate::TailPolicy::SpacingOnly;
            if writing {
                short.kind = QuestionKind::Solution;
                short.answer_lines = 3;
                short.blocks.push(Block::AnswerSpace {lines: 1});
            }
            let mut last = atomic_question(&short, 190.);
            last.answer_lines = 0;
            last.tail_policy = crate::TailPolicy::Protected;
            d.questions = vec![short.clone(), short.clone(), short.clone(), short, last];
            if writing {
                let q = &mut d.questions[0];
                q.answer_lines = 0;
                q.blocks = vec![p("Calculate each result."), Block::Table {value: Table {
                    role: TableRole::Calculations, caption:None, columns_mm:vec![175.],
                    rows: vec![vec![TableCell {content:vec![p("(1)"), Block::AnswerSpace {lines:2}],
                        column_span:1,row_span:1,header:false}]],
                }}];
            }
            let before = d.clone();
            let old = audit(&before, &Metrics(true));
            let adjustments = balance::expand_output_tail(&mut d, &Metrics(true), office);
            let report = &adjustments[0];
            assert_eq!(report["page"], 1, "office={office} writing={writing} {old} {adjustments}");
            assert!(report["after_mm"].as_f64() < report["before_mm"].as_f64());
            assert_eq!(d.questions[4], before.questions[4]);
            let profile = usize::from(!office);
            assert_eq!(old["profiles"][profile]["question_pages"], audit(&d,&Metrics(true))["profiles"][profile]["question_pages"]);
            assert!(d.questions.iter().zip(&before.questions).all(|(q,b)| q.blocks == b.blocks && q.answer_lines == b.answer_lines));
            let html = crate::print_html(&d).unwrap();
            if writing {
                assert_eq!(report["working_lines_increase_percent"], 50);
                assert!(d.questions[0].extra_working_line_percent > 0, "Give existing writing areas room");
                assert!(html.contains("--working-line-height:8.25mm"));
            } else {
                assert_eq!(report["question_gap_increase_pt"], 4);
                assert_eq!(d.questions[0].extra_leading_pt, 0);
                assert!(html.contains("padding-top:4pt"));
            }
            crate::docx_bytes(&d).unwrap();
        }
    }
}

#[test]
fn a_solution_side_layout_can_pull_the_whole_question_back_at_fixed_width_and_working_count() {
    let build = |height| {
        let mut d = fixture(height);
        d.layout_spec.max_spacing_reduction_pct = 0;
        d.questions[0].tail_policy = crate::TailPolicy::Protected;
        let q = &mut d.questions[1];
        q.kind = QuestionKind::Solution;
        q.tail_policy = crate::TailPolicy::SpacingOnly;
        q.blocks.splice(0..0, [p("First separate condition."), p("Second separate condition.")]);
        q.answer_lines = 3;
        d.auto_solutions = vec![crate::AutoSolution{question:1, target_lines:3, logical_columns:1}];
        d
    };
    let mut recovered = false;
    for h in boundary_heights(&Metrics(true), build) {
        let original = build(h);
        let mut d = original.clone();
        let positions = audit(&d, &Metrics(true));
        if positions["profiles"][0]["question_pages"][1][0] != 2 {continue;}
        let report = balance::recover_output_tail(&mut d,&original,&Metrics(true),true);
        if !report.as_array().unwrap().iter().any(|r| r["status"] == "recovered") {continue;}
        assert!(matches!(d.questions[1].blocks.last(), Some(Block::Table{value}) if value.role == TableRole::Layout));
        assert_eq!(pictures(&original),pictures(&d));
        assert_eq!(d.questions[1].answer_lines,3);
        assert_eq!(audit(&d,&Metrics(true))["profiles"][0]["question_pages"][1][1],1);
        recovered = true;
        break;
    }
    assert!(recovered);
}

#[test]
fn word_keep_cell_retains_both_paragraph_gaps_and_nested_table_terminator() {
    let spec = PrintLayoutSpec::standard_a4();
    let raw = vec![Unit::space(8. * PT_MM), Unit::body(15., false), Unit::space(3. * PT_MM)];
    for (tail, expected) in [(None, 15.), (Some(false), 15. + 11. * PT_MM),
        (Some(true), 15. + 11. * PT_MM + PT_MM / 20.)] {
        let units = fitted_print_body(raw.clone(), &spec, tail);
        assert!((units[1].height - expected).abs() < 1e-8);
        let collapsed = tail.is_some();
        assert_eq!(units[0].height == 0., collapsed);
        assert_eq!(units[2].height == 0., collapsed);
    }
}

#[test]
fn a_body_as_tall_as_the_sheet_is_kept_and_a_taller_one_can_split() {
    let spec = PrintLayoutSpec::standard_a4();
    let page = spec.usable_height_mm();
    for height in [page - 0.25, page, page + 0.25] {
        let units = keep_fitting_body(vec![Unit::body(50., false), Unit::body(height - 50., false)], &spec);
        let mut cursor = Cursor { page: 1, used: 60., space: 0., known: true };
        cursor.advance_in_page(&units, page, SAFE_BOTTOM).unwrap();
        assert_eq!(cursor.page, 2);
        if height <= page {
            assert_eq!(cursor.used, height);
            assert_eq!(units.iter().filter(|u| u.whole_body).count(), 1);
        } else {
            assert_eq!(cursor.used, height - 50.);
            assert!(units.iter().all(|u| !u.whole_body));
        }
    }
}


#[test]
fn calculation_entrance_can_recover_a_complete_row_without_moving_its_working_budget(){
    let metrics=Metrics(true);
    for office in [false,true]{
        let profile=usize::from(!office);let mut checked=false;
        for count in 22..=40{
            let mut original=fixture(1.);original.questions[0].blocks=vec![p("Ordinary local prompt.");count];
            let cell=|label:&str|TableCell{content:vec![p(label),Block::AnswerSpace{lines:3}],column_span:1,row_span:1,header:false};
            let q=&mut original.questions[1];q.kind=QuestionKind::Solution;q.tail_policy=crate::TailPolicy::SpacingOnly;
            q.blocks=vec![p("Calculate:"),Block::Table{value:Table{role:TableRole::Calculations,caption:None,columns_mm:vec![87.5,87.5],rows:vec![vec![cell("(1) x+y"),cell("(2) x-y")],vec![cell("(3) x*x"),cell("(4) y*y")]]}}];
            // Only an oversized calculation can spill rows. Repeat the same row
            // geometry until the full reading body is taller than a fresh sheet.
            let Block::Table { value } = &mut q.blocks[1] else { unreachable!() };
            let rows = value.rows.clone();
            for _ in 0..5 { value.rows.extend(rows.clone()); }
            let before=audit(&original,&metrics);
            if before["profiles"][profile]["question_pages"][1][0]!=2 {continue;}
            let mut d=original.clone();let report=balance::recover_output_tail(&mut d,&original,&metrics,office);
            if !report.as_array().unwrap().iter().any(|a|a["calculation_entry"]==true&&a["status"]=="recovered"){continue;}
            let after=audit(&d,&metrics);assert_eq!(after["profiles"][profile]["question_pages"][1][0],1);
            assert!(after["profiles"][profile]["question_pages"][1][1].as_u64().unwrap() >= 2,"Remaining rows naturally continue");
            assert_eq!(d.questions[1].blocks,original.questions[1].blocks);assert_eq!(d.questions[1].answer_lines,original.questions[1].answer_lines);
            assert!(after["profiles"][profile]["estimated_pages"].as_u64()<=before["profiles"][profile]["estimated_pages"].as_u64());
            let mut renamed=original.clone();for q in &mut renamed.questions{q.stable_id="unrelated".into();q.original_number="999".into();}
            assert_eq!(report,balance::recover_output_tail(&mut renamed,&original,&metrics,office));
            for guard in ["protected","page","long-intro"]{
                let mut blocked=original.clone();match guard{
                    "protected"=>blocked.questions[1].tail_policy=crate::TailPolicy::Protected,
                    "page"=>blocked.questions[1].blocks.insert(0,Block::PageBreak),
                    _=>blocked.questions[1].blocks[0]=p(&"A long introductory condition. ".repeat(200)),
                }
                let saved=blocked.clone();balance::recover_output_tail(&mut blocked,&saved,&metrics,office);assert_eq!(blocked,saved);
            }
            checked=true;break;
        }
        assert!(checked,"A complete calculation row should recover, office={office}");
    }
}

#[test]
fn shared_picture_scaling_requires_permission_from_the_original_owner() {
    let mut d = fixture(120.);
    // The materialized row lives on the second owner after selection.
    d.questions[0].blocks = vec![p("First owner")];
    d.questions[0].figure_group_start = true;
    d.questions[1].figure_group_end = true;
    let entry = entries(&d)[0];
    assert_eq!(entry.end, 2);
    assert!(group_allows_picture_scaling(&d, entry));
    d.questions[0].tail_policy = crate::TailPolicy::SpacingOnly;
    assert!(!group_allows_picture_scaling(&d, entry));
}

#[test]
fn a_deferred_solution_keeps_its_fixed_diagram_and_all_working_lines() {
    let metrics = Metrics(true);
    let sample = |height| {
        let mut doc = roomy_fixture(height);
        doc.questions[0].tail_policy = crate::TailPolicy::SpacingOnly;
        doc.auto_figures = vec![crate::AutoFigure { question: 0, horizontal_units: 1 }];
        let target = &mut doc.questions[1];
        target.kind = QuestionKind::Solution;
        target.tail_policy = crate::TailPolicy::SpacingOnly;
        target.answer_lines = 4;
        doc
    };
    for height in boundary_heights(&metrics, sample) {
        let original = sample(height);
        let before = audit(&original, &metrics);
        if before["profiles"][0]["question_pages"][1][0] != 2 || before["profiles"][0]["question_pages"][1][1] != 2 {
            continue;
        }
        let mut solved = original.clone();
        let report = balance::recover_output_tail(&mut solved, &original, &metrics, true);
        if !report.as_array().unwrap().iter().any(|r| r["status"] == "recovered") {
            continue;
        }
        assert_eq!(solved.questions[1].answer_lines, 4);
        assert_eq!(solved.questions[1].blocks, original.questions[1].blocks);
        assert_eq!(solved.questions[0].blocks, original.questions[0].blocks);
        assert!(resizable_owners(&original).is_empty());
        assert_eq!(audit(&solved, &metrics)["profiles"][0]["question_pages"][1][1], 1);
        let mut renamed = original.clone();
        for q in &mut renamed.questions { q.stable_id = "independent".into(); q.original_number = "777".into(); }
        let snapshot = renamed.clone();
        assert_eq!(balance::recover_output_tail(&mut renamed, &snapshot, &metrics, true), report);
        for guard in ["protected", "page", "different-work"] {
            let mut blocked = original.clone();
            match guard {
                "protected" => blocked.questions[1].tail_policy = crate::TailPolicy::Protected,
                "page" => blocked.questions[1].blocks.insert(0, Block::PageBreak),
                _ => blocked.questions[0].flow_context = "different-work".into(),
            }
            let saved = blocked.clone();
            balance::recover_output_tail(&mut blocked, &saved, &metrics, true);
            assert_eq!(blocked.questions[0], saved.questions[0]);
            if guard != "different-work" { assert_eq!(blocked, saved); }
        }
        return;
    }
    panic!("expected a recoverable fixed-width solution");
}

#[test]
fn following_solution_pictures_recover_without_spending_working_lines() {
    let metrics = Metrics(true);
    for office in [false, true] {
        let mut checked = false;
        for height in 120..=225 {
            let mut original = roomy_fixture(f64::from(height));
            original.questions[0].kind = QuestionKind::Solution;
            original.questions[0].tail_policy = crate::TailPolicy::SpacingOnly;
            original.questions[0].answer_lines = 3;
            original.questions[1].kind = QuestionKind::Solution;
            let profile = usize::from(!office);
            if audit(&original, &metrics)["profiles"][profile]["question_pages"][1] != json!([2, 2, 2]) {
                continue;
            }
            let mut document = original.clone();
            let report = balance::recover_following_solutions(&mut document, &original, &metrics, office);
            if report.as_array().unwrap().is_empty() { continue; }
            assert_eq!(audit(&document, &metrics)["profiles"][profile]["question_pages"][1], json!([1, 1, 1]));
            assert_eq!(document.questions[0].answer_lines, 3);
            assert_eq!(document.questions[0].blocks, original.questions[0].blocks);
            let old = pictures(&original);
            let new = pictures(&document);
            assert_eq!(new[1].png, old[1].png);
            assert!(new[1].height_mm >= old[1].height_mm * 0.9 - 1e-8);
            let committed = document.clone();
            balance::recover_following_solutions(&mut document, &original, &metrics, office);
            assert_eq!(document, committed, "A recovered continuation must remain stable");

            let mut protected = original.clone();
            protected.questions[1].tail_policy = crate::TailPolicy::Protected;
            let saved = protected.clone();
            balance::recover_following_solutions(&mut protected, &saved, &metrics, office);
            assert_eq!(protected, saved);
            let mut teacher = original.clone();
            teacher.teacher = true;
            let saved = teacher.clone();
            balance::recover_following_solutions(&mut teacher, &saved, &metrics, office);
            assert_eq!(teacher, saved);
            let mut other_context = original.clone();
            other_context.questions[0].kind = QuestionKind::Choice;
            other_context.questions[0].flow_context = "another-work\u{1f}section".into();
            let saved = other_context.clone();
            balance::recover_following_solutions(&mut other_context, &saved, &metrics, office);
            assert!(!other_context.questions[0].tight_line_spacing,
                "Continuation recovery cannot borrow line spacing across works");
            checked = true;
            break;
        }
        assert!(checked, "No recovered continuation for office={office}");
    }
}

#[test]
fn word_caption_after_remains_part_of_the_visible_page_tail() {
    let mut document = fixture(200.);
    document.questions[1].keep_figure_group = true;
    document.questions[0].blocks = document.questions[1].blocks.clone();
    let Block::Table { value } = document.questions[0].blocks.last_mut().unwrap() else { panic!() };
    let Block::Figure { value } = &mut value.rows[0][0].content[0] else { panic!() };
    value.height_mm = 200.;
    let before = audit(&document, &Metrics(true))["profiles"][0]["nonfinal_page_tails"][0]["blank_mm"]
        .as_f64().unwrap();
    document.questions[0].trim_figure_tail = true;
    let after = audit(&document, &Metrics(true))["profiles"][0]["nonfinal_page_tails"][0]["blank_mm"]
        .as_f64().unwrap();
    assert!((before - after).abs() < 1e-8, "Removing paragraph-after does not move the caption ink: {before} -> {after}");
}

#[test]
fn page_balance_compares_joint_rows_when_one_row_cannot_reach_the_target() {
    let metrics = Metrics(true);
    let mut checked = false;
    for height in 95..=130 {
        let mut original = fixture(f64::from(height));
        original.questions[0].tail_policy = crate::TailPolicy::Protected;
        let row = original.questions[1].clone();
        original.questions.push(row);
        let mut following = original.questions[0].clone();
        if let Block::Figure { value } = &mut following.blocks[1] { value.height_mm = 220.; }
        original.questions.push(following);
        original.auto_figures = [1, 2].map(|question| crate::AutoFigure { question, horizontal_units: 1 }).into();
        let mut document = original.clone();
        let report = balance_output(&mut document, &original, &metrics, true);
        let joint = report["adjustments"].as_array().unwrap().iter().any(|a|
            a["first_question"] == 2 && a["last_question"] == 3 && a["remaining_blank_mm"].as_f64().unwrap() <= 5.);
        if !joint { continue; }
        assert_eq!(document.questions[0], original.questions[0]);
        assert_eq!(document.questions[3], original.questions[3]);
        for (picture, reference) in pictures(&document).iter().zip(pictures(&original)) {
            assert_eq!(picture.png, reference.png);
            assert!(picture.height_mm <= reference.height_mm * 1.15 + 1e-8);
        }
        checked = true;
        break;
    }
    assert!(checked);
}

#[test]
fn output_boundary_recovers_a_whole_short_question_before_its_follower() {
    let metrics = Metrics(true);
    for (office, profile) in [(true, 0), (false, 1)] {
        for illustrated in [false, true] {
            let mut checked = false;
            for height in 160..=235 {
                let mut original = roomy_fixture(f64::from(height));
                let mut follower = original.questions[1].clone();
                follower.blocks = vec![p("Follow the complete previous question.")];
                follower.tail_policy = crate::TailPolicy::Protected;
                original.questions.push(follower);
                let question = &mut original.questions[1];
                if illustrated {
                    let Block::Table { value } = question.blocks.last_mut().unwrap() else { panic!() };
                    let Block::Figure { value } = &mut value.rows[0][0].content[0] else { panic!() };
                    value.width_mm = 152.;
                    original.auto_figures = vec![crate::AutoFigure { question: 1, horizontal_units: 1 }];
                } else {
                    question.blocks[1] = p(&"B. Complete answer option ".repeat(10));
                    original.auto_figures.clear();
                }
                if audit(&original, &metrics)["profiles"][profile]["question_pages"][1] != json!([2, 2, 2]) {
                    continue;
                }
                let mut repaired = original.clone();
                let report = recover_output_tail(&mut repaired, &original, &metrics, office);
                if report[0]["status"] != "recovered" { continue; }
                assert_eq!(report[0]["question"], 2);
                assert_eq!(audit(&repaired, &metrics)["profiles"][profile]["question_pages"][1], json!([1, 1, 1]));
                assert_eq!(repaired.questions[2], original.questions[2]);
                assert_eq!(pictures(&repaired).into_iter().map(|p| p.png).collect::<Vec<_>>(),
                    pictures(&original).into_iter().map(|p| p.png).collect::<Vec<_>>());

                let mut renamed = original.clone();
                for q in &mut renamed.questions {
                    q.stable_id.push_str("-renamed");
                    q.original_number = "801".into();
                }
                let renamed_original = renamed.clone();
                assert_eq!(recover_output_tail(&mut renamed, &renamed_original, &metrics, office), report);

                let mut protected = original.clone();
                protected.questions[1].tail_policy = crate::TailPolicy::Protected;
                let protected_original = protected.clone();
                assert_eq!(recover_output_tail(&mut protected, &protected_original, &metrics, office), json!([]));
                assert_eq!(protected, protected_original);
                if illustrated {
                    let mut impossible = original.clone();
                    let Block::Table { value } = impossible.questions[1].blocks.last_mut().unwrap() else { panic!() };
                    let Block::Figure { value } = &mut value.rows[0][0].content[0] else { panic!() };
                    value.height_mm = 150.;
                    let impossible_original = impossible.clone();
                    let result = recover_output_tail(&mut impossible, &impossible_original, &metrics, office);
                    assert_eq!(result[0]["status"], "bounded-trial-rejected");
                    assert_eq!(impossible, impossible_original);
                }
                checked = true;
                break;
            }
            assert!(checked, "No recoverable whole body for office={office}, illustrated={illustrated}");
        }
    }
}

#[test]
fn compact_word_lines_distinguish_powers_from_tall_formulas() {
    struct FormulaMetrics;
    impl PrintMetrics for FormulaMetrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Metrics(true).text_width_pt(text, font)
        }
        fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> { Some(font) }
        fn math_size_pt(&self, _: &export_tree::Node, font: f64) -> Option<(f64, f64)> {
            Some((font, font * 2.))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> { None }
    }
    let power = crate::Math::Script {
        base: Box::new(crate::Math::identifier("x")), subscript: None,
        superscript: Some(Box::new(crate::Math::upright("2"))),
    };
    let fraction = crate::Math::Fraction {
        numerator: Box::new(power.clone()), denominator: Box::new(crate::Math::upright("3")),
    };
    let font = 10.5;
    let height = |value, office, spacing| {
        reader_lines_with_spacing(&[Inline::Formula { value }], 100., font, &FormulaMetrics,
            false, office, spacing).unwrap()[0]
    };
    assert_eq!(height(power.clone(), true, 1.), font * 1.2 * PT_MM);
    assert_eq!(height(power.clone(), true, 1.2), font * 2. * PT_MM);
    assert_eq!(height(power, false, 1.), font * 2. * PT_MM);
    assert_eq!(height(fraction, true, 1.), font * 2. * PT_MM);
}

#[test]
fn output_boundary_can_recover_one_owner_from_an_overlarge_automatic_group() {
    let mut original = fixture(190.);
    original.questions[0].tail_policy = crate::TailPolicy::Protected;
    let mut plain = original.questions[1].clone();
    plain.blocks = vec![p("A separate short reading unit")];
    let last = original.questions[1].clone();
    original.questions.extend([plain, last]);
    original.auto_figures = [1, 3].into_iter().map(|question| crate::AutoFigure {
        question, horizontal_units: 1,
    }).collect();

    let mut selected = original.clone();
    let Block::Table { value } = selected.questions[1].blocks.pop().unwrap() else { panic!() };
    let Block::Table { value: row } = selected.questions[3].blocks.last_mut().unwrap() else { panic!() };
    row.rows[0].insert(0, value.rows[0][0].clone());
    row.columns_mm = vec![87.5, 87.5];
    selected.questions[1].figure_group_start = true;
    selected.questions[1].keep_figure_group = true;
    selected.questions[3].figure_group_end = true;

    let metrics = Metrics(true);
    assert_eq!(audit(&selected, &metrics)["profiles"][1]["question_pages"][1], json!([2, 2, 2]));
    let mut repaired = selected.clone();
    let result = recover_output_tail(&mut repaired, &original, &metrics, false);
    assert_eq!(result[0]["status"], "recovered", "{result}");
    assert_eq!(audit(&repaired, &metrics)["profiles"][1]["question_pages"][1], json!([1, 1, 1]));
    assert_eq!(repaired.questions[0], selected.questions[0]);
    assert_eq!(pictures(&repaired).into_iter().map(|p| p.png).collect::<Vec<_>>(),
        pictures(&selected).into_iter().map(|p| p.png).collect::<Vec<_>>());

    let mut renamed = selected.clone();
    let mut renamed_original = original.clone();
    for document in [&mut renamed, &mut renamed_original] {
        for question in &mut document.questions {
            question.stable_id.push_str("-changed");
            question.original_number = "702".into();
        }
    }
    assert_eq!(recover_output_tail(&mut renamed, &renamed_original, &metrics, false), result);
    selected.questions[3].tail_policy = crate::TailPolicy::Protected;
    let protected = selected.clone();
    recover_output_tail(&mut selected, &original, &metrics, false);
    assert_eq!(selected, protected);
}

#[test]
fn final_shared_rows_preserve_recovered_pages_and_protected_working_budgets(){
    let mut original=crate::prototype_document();let mut q=original.questions[0].clone();
    let mut image=q.blocks.iter().find_map(|b|if let Block::Figure{value}=b{Some(value.clone())}else{None}).unwrap();image.width_mm=34.;image.height_mm=40.;
    q.kind=QuestionKind::Choice;q.answer=None;q.answer_lines=0;q.allow_neighbour_flow=true;q.tail_policy=crate::TailPolicy::AutoFigures;q.flow_context="independent section".into();q.figure_group_start=false;q.figure_group_end=false;
    q.blocks=vec![p("Complete independent condition."),Block::Figure{value:image.clone()},Block::Caption{content:vec![Inline::Text{text:"Diagram".into(),style:crate::TextStyle::Normal}]}];
    let mut next=q.clone();next.kind=QuestionKind::Solution;next.number_embedded=true;next.tail_policy=crate::TailPolicy::Protected;next.allow_neighbour_flow=false;image.height_mm=160.;next.blocks=vec![Block::Figure{value:image}];
    original.questions=vec![q.clone(),q,next];original.short_flows.clear();original.auto_figures=vec![crate::AutoFigure{question:0,horizontal_units:1},crate::AutoFigure{question:1,horizontal_units:1}];
    for office in [false,true]{
        let mut d=original.clone();let before=picture_pages(&d,&Metrics(true)).unwrap();let r=balance_rows(&mut d,&original,&Metrics(true),office);
        assert!(!r["adjustments"].as_array().unwrap().is_empty(),"{r}");let after=picture_pages(&d,&Metrics(true)).unwrap();assert!((0..2).all(|i|after.0[i]<=before.0[i]));assert!(d.questions[0].keep_figure_group);assert_eq!(d.questions[2],original.questions[2]);
        assert!(!d.questions[1].trim_figure_tail,"A following question on the same page keeps the caption's normal spacing");
        assert_eq!(r["target_blank_mm"],5.);assert!(r["adjustments"].as_array().unwrap().iter().all(|a|a["picture_scale_percent"].as_u64().unwrap()<=115));
        // An already-selected row remains a legal source for another bounded
        // trial; repeated passes cannot compound its reference-size cap.
        let (retry,cap)=crate::page_fit::figure_choices::page_row_candidate(&d,&original,0,2,&Metrics(true)).unwrap();
        assert_eq!(cap,115);assert_eq!(pictures(&retry).iter().map(|p|&p.png).collect::<Vec<_>>(),pictures(&original).iter().map(|p|&p.png).collect::<Vec<_>>());
        balance_rows(&mut d,&original,&Metrics(true),office);
        assert!(pictures(&d).iter().zip(pictures(&original)).all(|(p,r)|p.width_mm<=r.width_mm*1.15+1e-6&&p.height_mm<=r.height_mm*1.15+1e-6));
        let mut renamed=original.clone();for q in &mut renamed.questions{q.stable_id="another identity".into();q.original_number="904".into();}assert_eq!(balance_rows(&mut renamed,&original,&Metrics(true),office),r);
        for protected in [true,false]{let mut d=original.clone();if protected{d.questions[0].tail_policy=crate::TailPolicy::SpacingOnly;}else{d.questions[0].answer_lines=3;}let before=d.clone();balance_rows(&mut d,&original,&Metrics(true),office);assert_eq!(d,before);}
        let mut bridged=original.clone();
        let mut plain=bridged.questions[0].clone();
        plain.blocks=vec![p("Plain short question between two automatic diagrams.")];
        bridged.questions.insert(1,plain);
        bridged.auto_figures=vec![crate::AutoFigure{question:0,horizontal_units:1},crate::AutoFigure{question:2,horizontal_units:1}];
        let (bridged_row,bridged_cap)=crate::page_fit::figure_choices::page_row_candidate(&bridged,&bridged,0,3,&Metrics(true)).unwrap();
        assert_eq!(bridged_cap,115);
        assert!(bridged_row.questions[0].keep_figure_group&&bridged_row.questions[2].figure_group_end);
        assert_eq!(pictures(&bridged_row).len(),pictures(&bridged).len());
        assert_eq!(super::figures(&bridged_row.questions[1].blocks),0);
        assert_eq!(super::figures(&bridged_row.questions[2].blocks),2);
        let mut bridged_run=bridged.clone();
        let bridged_report=balance_rows(&mut bridged_run,&bridged,&Metrics(true),office);
        let mut bridged_renamed=bridged.clone();
        for q in &mut bridged_renamed.questions{q.stable_id="bridged-id".into();q.original_number="606".into();}
        assert_eq!(balance_rows(&mut bridged_renamed,&bridged,&Metrics(true),office),bridged_report);
    }
}
#[test]
fn joint_page_pictures_recover_a_tail_that_target_only_scaling_cannot_fit(){
    let mut found=false;
    for height in boundary_heights(&Metrics(true),roomy_fixture){
        let original=roomy_fixture(height);let mut legacy=original.clone();arrange(&mut legacy,&Metrics(true),&HashSet::from([1]));
        if legacy!=original{continue;}
        let mut d=original.clone();let report=joint(&mut d,&Metrics(true),&HashSet::from([0,1]),&mut|_,_|{});
        if report["adjustments"].as_array().unwrap().is_empty(){continue;}
        let (old,new)=(picture_pages(&original,&Metrics(true)).unwrap(),picture_pages(&d,&Metrics(true)).unwrap());
        assert!((0..2).all(|i|new.0[i]<=old.0[i]&&new.1[i].iter().zip(&old.1[i]).all(|(a,b)|a<=b)));
        assert_eq!(report["full_reviews"], json!(report["adjustments"].as_array().unwrap().len()));
        assert!(report["candidate_clones"].as_u64().unwrap() >= report["evaluated_candidates"].as_u64().unwrap());
        let committed=d.clone();let reserved=report["adjustments"].as_array().unwrap().iter().map(|a|(a["first_question"].as_u64().unwrap()as usize-1,a["last_question"].as_u64().unwrap()as usize)).collect::<Vec<_>>();
        for office in [false,true]{let mut output=committed.clone();restore_after_joint(&mut output,&original,&Metrics(true),office,&reserved);assert_eq!(output,committed,"Reader restoration cannot undo a jointly recovered feeding page");}
        let mut renamed=original.clone();for q in &mut renamed.questions{q.stable_id="renamed".into();q.original_number="707".into();}
        assert_eq!(joint(&mut renamed,&Metrics(true),&HashSet::from([0,1]),&mut|_,_|{}),report);found=true;break;
    }
    assert!(found,"Joint sizing must recover at least one boundary missed by target-only scaling");
}
#[test]
fn joint_prefix_preserves_picture_order_working_lines_and_page_tails() {
    let mut source = fixture(70.);
    source.questions = source.questions.iter().cycle().take(12).cloned().collect();
    source.questions[2].kind = QuestionKind::Solution;
    source.questions[2].answer_lines = 60;
    for renamed in [false, true] {
        if renamed {
            for (index, q) in source.questions.iter_mut().enumerate() {
                q.stable_id = format!("replacement-{index}");
            }
        }
        let mut candidate = source.clone();
        candidate.questions[8].spacing_reduction = 10;
        scale_figures(&mut candidate.questions[8].blocks, 0.9);
        balance::assert_prefix_equivalence(&source, &candidate, 7, &Metrics(true));
    }
}

#[test]
fn joint_visits_each_unmodified_entry_once() {
    let mut doc = fixture(1.);
    let mut question = doc.questions[0].clone();
    question.kind = QuestionKind::Solution;
    question.blocks = vec![p("Explain your calculation.")];
    doc.questions = vec![question; 96];
    let report = joint(&mut doc, &Metrics(true), &HashSet::new(), &mut |_, _| {});
    assert_eq!(report["entry_visits"], 96);
    assert_eq!(report["adjustments"], json!([]));
}

#[test]
fn failed_joint_trials_leave_every_dimension_and_working_budget_unchanged(){
    let mut d=fixture(180.);
    if let Block::Table{value}=d.questions[1].blocks.last_mut().unwrap(){if let Block::Figure{value}=&mut value.rows[0][0].content[0]{value.height_mm=140.;}}
    let original=d.clone();let r=joint(&mut d,&Metrics(true),&HashSet::from([0,1]),&mut|_,_|{});assert_eq!(d,original,"{r}");
    for q in &mut d.questions{q.kind=QuestionKind::Solution;q.answer_lines=30;}
    let original=d.clone();joint(&mut d,&Metrics(true),&HashSet::from([0,1]),&mut|_,_|{});assert_eq!(d,original);
}
#[test]
fn page_balance_enlarges_only_automatic_short_question_pictures_without_repagination(){
    let mut d=fixture(40.);d.questions[0].blocks.splice(0..0,(0..15).map(|_|p("A complete independent reading condition.")));
    d.auto_figures = vec![crate::AutoFigure { question: 0, horizontal_units: 1 }];
    let image=match d.questions[0].blocks.last_mut().unwrap(){Block::Figure{value}=>{value.width_mm=110.;value.clone()},_=>panic!()};
    let mut large=image.clone();large.width_mm=34.;large.height_mm=220.;d.questions[1].tail_policy=crate::TailPolicy::Protected;
    d.questions[1].blocks=vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![138.,3.,34.],rows:vec![vec![TableCell{content:vec![p("Next protected reading unit")],column_span:1,row_span:1,header:false},TableCell{content:vec![],column_span:1,row_span:1,header:false},TableCell{content:vec![Block::Figure{value:large}],column_span:1,row_span:1,header:false}]]}}];
    for office in [false,true]{for reduction in [0,15]{let mut trial=d.clone();trial.questions[0].spacing_reduction=reduction;let before=picture_pages(&trial,&Metrics(true)).unwrap();let r=balance_output(&mut trial,&d,&Metrics(true),office);assert!(!r["adjustments"].as_array().unwrap().is_empty(),"{r}");assert!(r["adjustments"].as_array().unwrap().iter().all(|a|a["picture_scale_percent"].as_u64().unwrap()<=115));assert_eq!(picture_pages(&trial,&Metrics(true)).unwrap(),before);assert_eq!(trial.questions[1],d.questions[1]);balance_output(&mut trial,&d,&Metrics(true),office);assert!(pictures(&trial).iter().zip(pictures(&d)).all(|(p,r)|p.width_mm<=r.width_mm*1.15+1e-6&&p.height_mm<=r.height_mm*1.15+1e-6));assert_eq!(trial.questions[0].spacing_reduction,reduction);}}
    let mut last=d.clone();last.questions.truncate(1);let original=last.clone();balance_output(&mut last,&original,&Metrics(true),true);assert_eq!(last,original);
}
use crate::{QuestionKind, Table, TableCell, TextStyle};
#[test]
fn page_budget_keeps_one_point_of_rounding_reserve_without_inventing_a_whole_millimetre(){
    assert_eq!(SAFE_BOTTOM,1.,"Existing selection and recovery keep their conservative reserve");
    assert!((PHYSICAL_BOTTOM-PT_MM).abs()<1e-10);
    let mut exact=Cursor{page:1,used:PAGE_HEIGHT-1.,space:0.,known:true};
    exact.advance_with_bottom(&[Unit::body(1.-PHYSICAL_BOTTOM,false)],PHYSICAL_BOTTOM).unwrap();assert_eq!(exact.page,1);
    let mut over=Cursor{page:1,used:PAGE_HEIGHT-1.,space:0.,known:true};
    over.advance_with_bottom(&[Unit::body(1.-PHYSICAL_BOTTOM+0.01,false)],PHYSICAL_BOTTOM).unwrap();assert_eq!(over.page,2);
    let mut unknown=Cursor{page:1,used:0.,space:0.,known:false};
    assert!(unknown.advance(&[Unit::body(1.,false)]).is_none());
    let mut oversized=Cursor{page:1,used:0.,space:0.,known:true};
    assert!(oversized.advance_with_bottom(&[Unit::body(PAGE_HEIGHT-PHYSICAL_BOTTOM+0.01,false)],PHYSICAL_BOTTOM).is_none());
}
#[test]
fn answer_lines_use_page_tail_space_without_moving_the_entire_budget(){
    for office in [false,true]{
        let units=reader_blocks(&[Block::AnswerSpace{lines:30}],175.,0,1.,office,&Metrics(true)).unwrap();
        assert_eq!(units.len(),30);
        let mut cursor=Cursor{page:1,used:PAGE_HEIGHT-SAFE_BOTTOM-11.,space:0.,known:true};
        cursor.advance(&units).unwrap();
        assert_eq!(cursor.page,2);
        assert!((cursor.used-28.*5.5).abs()<0.001);
    }
}
#[test]
fn attached_working_lines_do_not_disqualify_body_recovery_or_lose_their_budget(){
    let mut recovered=false;
    for h in boundary_heights(&Metrics(true),roomy_fixture){
        let mut d=roomy_fixture(h);
        d.questions[1].kind=QuestionKind::Solution;
        d.questions[1].tail_policy=crate::TailPolicy::SpacingOnly;
        d.questions[1].answer_lines=30;
        let before=d.clone();let es=entries(&d);let original_pages=simulate(&d,&es,&Metrics(true)).unwrap().0;
        let report=extend(&mut d,&Metrics(true),&HashSet::new());
        if report["adjustments"].as_array().unwrap().is_empty(){continue;}
        let mut legacy=before.clone();arrange(&mut legacy,&Metrics(true),&HashSet::new());assert_eq!(legacy,before,"The established picture pass leaves appended working budgets to the additional pass");
        assert_eq!(d.questions[1].blocks,before.questions[1].blocks);
        assert_eq!(d.questions[1].answer_lines,30);
        let mut explicit_auto=before.clone();explicit_auto.questions[1].tail_policy=crate::TailPolicy::AutoFigures;
        let guarded=extend(&mut explicit_auto,&Metrics(true),&HashSet::from([1]));
        assert!(guarded["trials"].as_array().unwrap().iter().all(|t|t["picture_scale_percent"]==100));
        assert_eq!(explicit_auto.questions[1].blocks,before.questions[1].blocks);
        assert_eq!(report["adjustments"][0]["picture_scale_percent"],100);
        assert!(report["adjustments"][0]["answer_tail_after_page"][0].as_u64().unwrap()>report["adjustments"][0]["page"].as_u64().unwrap());
        let pages=simulate(&d,&es,&Metrics(true)).unwrap().0;
        assert!((0..2).all(|i|pages[i]<=original_pages[i]));
        let mut renamed=before;for q in &mut renamed.questions{q.stable_id="renamed".into();q.original_number="9001".into();}
        assert_eq!(report,extend(&mut renamed,&Metrics(true),&HashSet::new()));
        recovered=true;break;
    }
    assert!(recovered,"The body should recover its page while all 30 working lines continue in order");
    let mut d=fixture(140.);d.questions[1].answer_lines=30;d.questions[1].tail_policy=crate::TailPolicy::SpacingOnly;
    let before=d.clone();extend(&mut d,&Metrics(true),&HashSet::new());assert_eq!(d,before,"A spill consisting only of answer lines does not justify compacting content");
}
#[test]
fn text_and_editable_formula_tails_recover_without_a_picture_trigger(){
    for with_formula in [false,true]{
        let mut recovered=false;
        for count in 30..=48{
            let mut d=fixture(100.);d.questions.truncate(1);d.questions[0].kind=QuestionKind::Solution;
            d.questions[0].blocks=vec![p("COMPLETE_PROMPT");count];
            d.questions[0].blocks.push(if with_formula{Block::Formula{value:crate::Math::Fraction{numerator:Box::new(crate::Math::identifier("x")),denominator:Box::new(crate::Math::upright("2"))}}}else{p("FINAL_READING_UNIT")});
            let before=d.clone();let report=extend(&mut d,&Metrics(true),&HashSet::new());
            if report["adjustments"].as_array().unwrap().is_empty(){continue;}
            let mut legacy=before.clone();arrange(&mut legacy,&Metrics(true),&HashSet::new());assert_eq!(legacy,before,"The established picture pass remains unchanged for text/formula-only units");
            assert_eq!(d.questions[0].blocks,before.questions[0].blocks);
            assert_eq!(report["adjustments"][0]["picture_scale_percent"],100);
            assert!(d.questions[0].spacing_reduction<=20);
            recovered=true;break;
        }
        assert!(recovered,"Recover a non-picture reading unit, formula={with_formula}");
    }
}
#[test]
fn legacy_acceptance_retains_its_committed_ending_gap(){
    let mut checked=false;
    for h in 640..=920{
        let mut d=fixture(f64::from(h)/4.);let mut follower=d.questions[1].clone();
        follower.stable_id="protected-follower".into();follower.tail_policy=crate::TailPolicy::Protected;follower.blocks=vec![p("PROTECTED_FOLLOWER")];d.questions.push(follower);
        let r=arrange(&mut d,&Metrics(true),&HashSet::from([1]));
        let Some(trial)=r["trials"].as_array().unwrap().iter().rev().find(|t|t["last_question"]==2&&t["accepted"]==true)else{continue;};
        let next=r["trace"].as_array().unwrap().iter().find(|t|t["first_question"]==3).unwrap();
        assert_eq!(trial["end_used_mm"],next["before_mm"],"The additional pass must not change legacy cursor semantics");checked=true;break;
    }
    assert!(checked);
}
#[test]
fn old_models_default_to_no_spacing_change_and_over_cap_models_are_rejected(){
    let mut value=serde_json::to_value(crate::prototype_document()).unwrap();
    for q in value["questions"].as_array_mut().unwrap(){q.as_object_mut().unwrap().remove("spacing_reduction");}
    let mut old:ExportDocument=serde_json::from_value(value).unwrap();assert!(old.questions.iter().all(|q|q.spacing_reduction==0));
    old.questions[0].spacing_reduction=21;assert!(old.validate().is_err());
}
#[test]
fn frozen_grid_and_headers_use_each_readers_actual_content_height(){
    struct Face;
    impl PrintMetrics for Face{
        fn text_width_pt(&self,s:&str,f:f64)->Option<f64>{Some(s.chars().count()as f64*f/2.)}
        fn text_height_pt(&self,_:&str,f:f64)->Option<f64>{Some(f*1.5)}
        fn math_size_pt(&self,_:&export_tree::Node,_:f64)->Option<(f64,f64)>{None}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    let d=fixture(100.);let c=initial(&d,&Face).unwrap();assert!(c[0].used>c[1].used);
    let body=vec![Block::Table{value:Table{role:TableRole::FlowGrid,caption:None,columns_mm:vec![175.],rows:vec![vec![TableCell{content:vec![Block::FlowBox{content:vec![p("① 保留混合字体")],height_mm:1.,gap_before_mm:2.}],column_span:1,row_span:1,header:false}]]}}];
    let height=|office|reader_blocks(&body,175.,0,1.,office,&Face).unwrap().iter().map(|u|u.height).sum::<f64>();
    assert!((height(true)-(10.5*2.*1.2*PT_MM+2.)).abs()<1e-8,"Frozen text must retain Word East Asian leading");assert!(height(true)>height(false));assert!(height(false)>3.,"A frozen estimate is not a hard maximum for real text");
}
#[test]
fn nonempty_flow_boxes_use_natural_height_and_only_empty_boxes_reserve_the_reference(){
    for office in [false,true]{
        let height=|content:Vec<Block>,reference,width|{
            let body=[Block::FlowBox{content,height_mm:reference,gap_before_mm:2.}];
            let units=reader_blocks(&body,width,0,1.,office,&Metrics(true)).unwrap();
            units.iter().map(|u|u.height).sum::<f64>()
        };
        let one=vec![p("自然内容")];
        assert_eq!(height(one.clone(),1.,175.),height(one.clone(),90.,175.));
        let band=[Block::FlowBox{content:one.clone(),height_mm:90.,gap_before_mm:2.}];
        let planned=selection_blocks(&band,175.,0,1.,office,&Metrics(true)).unwrap();
        assert!(planned.iter().map(|u|u.height).sum::<f64>()>=92.,"Candidate selection retains its established borrowing reserve");
        assert_eq!(height(vec![],90.,175.),92.);
        assert!((height(vec![p("自然内容"),p("自然内容")],90.,175.)-(2.*height(one.clone(),90.,175.)-2.)).abs()<1e-8,"Flow paragraphs do not inherit the ordinary paragraph gap");
        assert!(height(vec![p(&"长条件".repeat(30))],1.,20.)>height(one,90.,175.),"Natural wrapping may exceed the reference");
        let body=[Block::FlowBox{content:vec![p("unknown")],height_mm:80.,gap_before_mm:0.}];
        assert!(reader_blocks(&body,175.,0,1.,office,&Metrics(false)).is_none());
    }
}
#[test]
fn styled_runs_and_variable_text_use_their_actual_width_in_both_readers(){
    struct Face;
    impl PrintMetrics for Face{
        fn text_width_pt(&self,s:&str,f:f64)->Option<f64>{Some(s.chars().count()as f64*f/2.)}
        fn styled_text_width_pt(&self,s:&str,f:f64,bold:bool,italic:bool)->Option<f64>{self.text_width_pt(s,f).map(|w|w*if italic{0.7}else if bold{1.3}else{1.})}
        fn text_height_pt(&self,_:&str,f:f64)->Option<f64>{Some(f)}
        fn math_size_pt(&self,_:&export_tree::Node,_:f64)->Option<(f64,f64)>{None}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    let text="ABCDEFGHIJKLMNOPQRST".to_string();
    for office in [false,true]{
        let count=|items:Vec<Inline>|reader_lines(&items,30.,10.5,&Face,false,office).unwrap().len();
        assert_eq!(count(vec![Inline::Text{text:text.clone(),style:TextStyle::Normal}]),2);
        assert_eq!(count(vec![Inline::Text{text:text.clone(),style:TextStyle::Variable}]),1);
        assert_eq!(count(vec![Inline::StyledText{text:text.clone(),formatting:crate::TextFormatting{italic:true,..Default::default()}}]),1);
        assert_eq!(count(vec![Inline::StyledText{text:text.clone(),formatting:crate::TextFormatting{bold:true,..Default::default()}}]),2);
    }
}

#[test]
fn combined_spacing_and_scaling_recover_a_metadata_section_boundary_without_changing_permissions(){
    let metrics=Metrics(true);let automatic=HashSet::from([1]);let mut witness=None;
    let physical=|d:&ExportDocument|{
        let(pages,rows)=simulate_with_bottom(d,&entries(d),&metrics,PHYSICAL_BOTTOM).unwrap();
        (pages,std::array::from_fn::<_,2,_>(|mode|rows.iter().flat_map(|r|r[mode].iter().copied()).collect::<Vec<_>>()))
    };
    let build=|h|{
        let mut d=roomy_fixture(h);d.questions[0].kind=QuestionKind::Choice;d.questions[1].kind=QuestionKind::Fill;
        d.questions[0].flow_context="卷\u{1f}章\u{1f}课\u{1f}选择".into();d.questions[1].flow_context="卷\u{1f}章\u{1f}课\u{1f}填空".into();
        d.questions[0].tail_policy=crate::TailPolicy::SpacingOnly;d
    };
    for h in boundary_heights(&metrics,build){
        let original=build(h);let mut d=original.clone();
        arrange(&mut d,&metrics,&automatic);extend(&mut d,&metrics,&automatic);recover_single_reader(&mut d,&metrics,&automatic);
        if d!=original{continue;}
        let before=physical(&d);
        let report=combine_with_progress(&mut d,&metrics,&automatic,&mut |_,_|{});
        let Some(a)=report["adjustments"].as_array().unwrap().first()else{continue;};
        if a["picture_scale_percent"].as_u64().unwrap()==100{continue;}
        assert_eq!(a["first_question"],1);assert_eq!(a["spacing_reduction_percent"],20);
        assert!(a["picture_scale_percent"].as_u64().unwrap()>=90);
        let after=physical(&d);
        assert!((0..2).all(|mode|after.0[mode]<=before.0[mode]&&after.1[mode].iter().zip(&before.1[mode]).all(|(a,b)|a<=b)));
        assert!((0..2).any(|mode|after.1[mode].iter().zip(&before.1[mode]).any(|(a,b)|a<b)));
        for office in [false,true]{
            let mut output=d.clone();restore_unused(&mut output,&original,&metrics,office);
            let restored=physical(&output);let mode=usize::from(!office);
            assert!(restored.0[mode]<=after.0[mode]&&restored.1[mode].iter().zip(&after.1[mode]).all(|(a,b)|a<=b),"Restoration must preserve a successful physical-budget recovery");
        }
        let mut renamed=original.clone();for q in &mut renamed.questions{q.stable_id="new identity".into();q.original_number="807".into();}
        assert_eq!(report,combine_with_progress(&mut renamed,&metrics,&automatic,&mut |_,_|{}));
        witness=Some(original);break;
    }
    let original=witness.expect("Only the combination should recover this boundary");
    for boundary in 0..5{
        let mut d=original.clone();match boundary{
            0=>d.questions[0].flow_context="other lesson".into(),
            1=>d.questions[0].tail_policy=crate::TailPolicy::Protected,
            2=>d.questions[1].tail_policy=crate::TailPolicy::Protected,
            3=>d.questions[0].blocks.insert(0,Block::PageBreak),
            _=>{d.questions[1].kind=QuestionKind::Solution;d.questions[1].answer_lines=3;d.questions[1].tail_policy=crate::TailPolicy::SpacingOnly;}
        }
        let before=d.clone();let report=combine_with_progress(&mut d,&metrics,&automatic,&mut |_,_|{});
        if matches!(boundary,0|1|3){
            assert_eq!(d.questions[0],before.questions[0],"The protected prefix cannot contribute space, boundary {boundary}");
            assert!(report["adjustments"].as_array().unwrap().iter().all(|a|a["first_question"].as_u64().unwrap()>=2),"The target may compact itself without crossing the boundary");
        }else{assert_eq!(d,before,"Protected target {boundary}");}
    }
    let mut d=original.clone();d.questions[0].spacing_reduction=1;let frozen=d.questions[0].clone();
    combine_with_progress(&mut d,&metrics,&automatic,&mut |_,_|{});assert_eq!(d.questions[0],frozen,"Completed recoveries remain barriers");
    let mut exhausted=original.clone();set_picture_height(&mut exhausted.questions[1].blocks,250.);
    let before=exhausted.clone();let r=combine_with_progress(&mut exhausted,&metrics,&automatic,&mut |_,_|{});
    assert!(r["adjustments"].as_array().unwrap().is_empty());assert_eq!(exhausted,before,"A failed combined trial must restore all spacing and picture dimensions");
}
#[test]
fn solution_rows_compact_on_word_only_overflow_without_borrowing_permission(){
    let mut found=false;
    let metrics=ActualFace;
    for h in boundary_heights(&metrics,fixture){
        let mut d=fixture(h);
        for q in &mut d.questions{q.kind=QuestionKind::Solution;q.allow_neighbour_flow=false;}
        let es=entries(&d);let before=simulate(&d,&es,&metrics).unwrap();
        if before.1[1][0]==vec![2]&&before.1[1][1]==vec![1]{
            let r=arrange(&mut d,&metrics,&HashSet::from([0,1]));
            if !r["adjustments"].as_array().unwrap().is_empty(){
                assert_eq!(simulate(&d,&es,&metrics).unwrap().1[1],[vec![1],vec![1]]);
                assert!(d.questions.iter().all(|q|!q.allow_neighbour_flow&&q.spacing_reduction<=20));found=true;break;
            }
        }
    }
    assert!(found);
}
#[test]
fn an_accepted_prefix_is_retained_when_a_later_picture_exhausts_the_caps(){
    let mut found=false;
    for height in 165..230 {
        let mut d=fixture(height as f64);let mut last=d.questions[1].clone();last.stable_id="third-independent-question".into();d.questions.push(last);
        let report=arrange(&mut d,&Metrics(true),&HashSet::from([0,1,2]));
        if report["adjustments"].as_array().unwrap().iter().any(|a|a["last_question"]==2){
            let failed=report["trials"].as_array().unwrap().iter().find(|t|t["last_question"]==3&&t["picture_scale_percent"]==90&&t["fits"]==false);
            if let Some(failed)=failed{assert_eq!(failed["first_question"],1,"Reselection must receive the original complete page scope");found=true;break;}
        }
    }
    assert!(found);
}
    struct ActualFace;
    impl PrintMetrics for ActualFace {
        fn text_width_pt(&self, s: &str, f: f64) -> Option<f64> {
            Metrics(true).text_width_pt(s, f)
        }
        fn text_height_pt(&self, _: &str, f: f64) -> Option<f64> {
            Some(f * 1.15)
        }
        fn text_height_with_baseline_pt(&self, _: &str, f: f64) -> Option<f64> {
            Some(f * 1.35)
        }
        fn math_size_pt(&self, n: &export_tree::Node, f: f64) -> Option<(f64, f64)> {
            Metrics(true).math_size_pt(n, f)
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
            None
        }
    }

struct Metrics(bool);
impl PrintMetrics for Metrics {
    fn text_width_pt(&self, s: &str, f: f64) -> Option<f64> {
        self.0.then_some(s.chars().count() as f64 * f / 2.)
    }
    fn text_height_pt(&self, _: &str, f: f64) -> Option<f64> {
        self.0.then_some(f)
    }
    fn text_height_with_baseline_pt(&self, _: &str, f: f64) -> Option<f64> {
        self.0.then_some(f * 1.1)
    }
    fn math_size_pt(&self, _: &export_tree::Node, f: f64) -> Option<(f64, f64)> {
        self.0.then_some((f, f * 1.2))
    }
    fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
        None
    }
}
#[test]
fn office_font_lines_do_not_silently_use_css_em_height() {
    let mut found = false;
    for height in 165..=230 {
        let mut d = fixture(f64::from(height));
        d.questions[0].blocks[0] = p(&"A naturally wrapped condition ".repeat(8));
        let before = d.clone();
        let es = entries(&d);
        let css = simulate(&d, &es, &Reader(&ActualFace, false)).unwrap();
        let office = simulate(&d, &es, &ActualFace).unwrap();
        if css.1[1][0] == vec![1] && office.1[1][0] == vec![2] {
            let report = arrange(&mut d, &ActualFace, &HashSet::from([1]));
            if report["adjustments"].as_array().unwrap().is_empty() {
                continue;
            }
            assert!(report["adjustments"][0]["spacing_reduction_percent"].as_u64().unwrap() <= 20);
            assert!(report["adjustments"][0]["picture_scale_percent"].as_u64().unwrap() >= 90);
            let once = d.clone();
            fit_print_pages(&mut d, &ActualFace);
            assert_eq!(once, d);
            let mut renamed = before;
            for q in &mut renamed.questions {
                q.stable_id = "unrelated identity".into();
                q.original_number = "12345".into();
            }
            assert_eq!(report, arrange(&mut renamed, &ActualFace, &HashSet::from([1])));
            found = true;
            break;
        }
    }
    assert!(found, "A false CSS fit must still trigger the bounded Word plan");
}
#[test]
fn shared_picture_row_scales_every_owner_with_one_ratio() {
    let mut found = false;
    for h in 165..=230 {
        let mut d = fixture(f64::from(h));
        let mut last = d.questions[1].clone();
        last.stable_id = "third".into();
        let Block::Table { value } = last.blocks.last_mut().unwrap() else {
            panic!()
        };
        let image = value.rows[0][0].clone();
        value.columns_mm = vec![85.5, 4., 85.5];
        value.rows[0] = vec![
            image.clone(),
            TableCell {
                content: vec![],
                column_span: 1,
                row_span: 1,
                header: false,
            },
            image,
        ];
        d.questions[1].blocks = vec![p("First owner condition")];
        d.questions[1].figure_group_start = true;
        last.figure_group_end = true;
        d.questions.push(last);
        let old = pictures(&d);
        let report = arrange(&mut d, &Metrics(true), &HashSet::from([1, 2]));
        if let Some(a) = report["adjustments"]
            .as_array()
            .and_then(|a| a.first())
            .filter(|a| a["picture_scale_percent"].as_u64().unwrap() < 100)
        {
            let new = pictures(&d);
            let ratio = a["picture_scale_percent"].as_f64().unwrap() / 100.;
            assert_eq!(old[0], new[0]);
            for i in [1, 2] {
                assert_eq!(old[i].png, new[i].png);
                assert!((new[i].width_mm / old[i].width_mm - ratio).abs() < 1e-8);
                assert!((new[i].height_mm / old[i].height_mm - ratio).abs() < 1e-8);
            }
            found = true;
            break;
        }
    }
    assert!(
        found,
        "A deferred shared row must scale all physical pictures, even after they were moved to its last owner"
    );
}
fn p(s: &str) -> Block {
    Block::Paragraph {
        content: vec![Inline::Text {
            text: s.into(),
            style: TextStyle::Normal,
        }],
    }
}
fn fixture(height: f64) -> ExportDocument {
    let mut d = crate::prototype_document();
    d.questions.truncate(1);
    d.title = "Page capacity".into();
    let mut picture = d.questions[0]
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
    let q = &mut d.questions[0];
    q.kind = QuestionKind::Choice;
    q.score = None;
    q.answer_lines = 0;
    q.answer = None;
    q.allow_neighbour_flow = true;
    q.tail_policy=crate::TailPolicy::AutoFigures;
    q.flow_context = "same".into();
    picture.width_mm = 30.;
    picture.height_mm = height;
    q.blocks = vec![
        p("Preserve this protected image"),
        Block::Figure {
            value: picture.clone(),
        },
    ];
    let mut next = q.clone();
    next.stable_id = "next".into();
    picture.height_mm = 40.;
    next.blocks = vec![
        p("Complete condition and options"),
        Block::Table {
            value: Table {
                role: TableRole::Figures,
                caption: None,
                columns_mm: vec![175.],
                rows: vec![vec![TableCell {
                    content: vec![
                        Block::Figure { value: picture },
                        Block::Caption {
                            content: vec![Inline::Text {
                                text: "Figure label".into(),
                                style: TextStyle::Normal,
                            }],
                        },
                    ],
                    column_span: 1,
                    row_span: 1,
                    header: false,
                }]],
            },
        },
    ];
    d.questions.push(next);
    d
}
// Derive the near-page boundary from the current reader model, then probe
// just the spacing, scaling and rejection bands. No stale height ranges or
// thousands of repeated DOCX exports when font/header metrics are corrected.
fn roomy_fixture(height:f64)->ExportDocument{
    let mut d=fixture(height);d.questions[0].blocks.splice(0..0,[p("Keep the full first condition."),p("Keep the independent second condition.")]);d
}
fn boundary_heights(metrics:&impl PrintMetrics,build:impl Fn(f64)->ExportDocument)->Vec<f64>{
    let mut heights=vec![];
    for mode in 0..2{
        let(mut low,mut high)=(140.,235.);
        for _ in 0..20{
            let middle=(low+high)/2.;let d=build(middle);
            if simulate(&d,&entries(&d),metrics).unwrap().1[1][mode]==vec![1]{low=middle;}else{high=middle;}
        }
        for delta in [-0.5,0.02,0.1,0.25,0.5,1.,2.,3.,4.,6.,8.,12.]{heights.push(high+delta);}
    }
    heights
}
#[test]
fn single_owner_page_trials_preserve_the_natural_alternative_and_report_the_winner() {
    let owners = HashSet::from([1]);
    let mut recovered = false;
    for height in boundary_heights(&Metrics(true), roomy_fixture) {
        let mut document = roomy_fixture(height);
        let original = pictures(&document);
        let run = arrange_with_progress(&mut document, &Metrics(true), &owners, false, false, Some(&owners), &mut |_,_|{});
        let Some(choice) = run.report["boundary_choices"].get(0) else { continue; };
        assert_eq!(choice["candidates"][0]["layout"], "natural");
        if choice["winner"] != "natural" {
            assert!(run.exhausted.is_empty());
            assert_eq!(run.report["trials"].as_array().unwrap().iter().filter(|t| t["accepted"]==true).count(), 1);
            assert_eq!(pictures(&document)[1].png, original[1].png);
            recovered = true;
            break;
        }
    }
    assert!(recovered);
}

#[test]
fn wide_free_picture_reopens_the_bottom_row_at_the_page_boundary() {
    let wide = |height| {
        let mut document = roomy_fixture(height);
        let blocks = &mut document.questions[1].blocks;
        let Some(Block::Table { value }) = blocks.pop() else { panic!("expected picture row") };
        let mut content = value.rows[0][0].content.clone();
        let Block::Figure { value } = &mut content[0] else { panic!("expected picture") };
        value.width_mm = 110.;
        blocks.append(&mut content);
        document
    };
    let owners = HashSet::from([1]);
    for height in boundary_heights(&Metrics(true), wide) {
        let mut document = wide(height);
        let run = arrange_with_progress(&mut document, &Metrics(true), &owners, false, false,
            Some(&owners), &mut |_, _| {});
        if run.report["trials"].as_array().is_some_and(|trials| trials.iter().any(|trial| trial["layout"] == "picture-below")) {
            assert_eq!(run.report["boundary_choices"][0]["candidates"][0]["layout"], "natural");
            return;
        }
    }
    panic!("a legal bottom row must be evaluated alongside the existing placement");
}

fn pictures(d: &ExportDocument) -> Vec<crate::Figure> {
    fn walk(bs: &[Block], out: &mut Vec<crate::Figure>) {
        for b in bs {
            match b {
                Block::Figure { value } => out.push(value.clone()),
                Block::Table { value } => {
                    for c in value.rows.iter().flatten() {
                        walk(&c.content, out)
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = vec![];
    for q in &d.questions {
        walk(&q.blocks, &mut out)
    }
    out
}
#[test]
fn spacing_then_bounded_picture_scaling_preserve_media_and_identity() {
    let mut spacing = false;
    let mut scaling = false;
    let mut rejected = false;
    for height in boundary_heights(&Metrics(true),roomy_fixture) {
        let mut d = roomy_fixture(height);
        let before = d.clone();
        let r = arrange(&mut d, &Metrics(true), &HashSet::from([1]));
        let a = r["adjustments"].as_array().unwrap();
        if a.is_empty() {
            rejected |= r["trials"]
                .as_array()
                .is_some_and(|t| t.iter().any(|v| v["picture_scale_percent"] == 90));
            continue;
        }
        let a = &a[0];
        let percent = a["spacing_reduction_percent"].as_u64().unwrap();
        let scale = a["picture_scale_percent"].as_u64().unwrap();
        assert!(percent <= 20 && scale >= 90);
        assert!(
            d.questions
                .iter()
                .all(|q| u64::from(q.spacing_reduction) == percent)
        );
        if scale < 100 {
            scaling = true;
            assert_eq!(percent, 20);
            assert!(
                r["trials"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["spacing_reduction_percent"] == 20
                        && t["picture_scale_percent"] == 100
                        && t["fits"] == false)
            );
        } else {
            spacing = true;
        }
        let old = pictures(&before);
        let new = pictures(&d);
        assert_eq!(old[0], new[0]);
        assert_eq!(old[1].png, new[1].png);
        assert!((new[1].height_mm / old[1].height_mm - scale as f64 / 100.).abs() < 1e-8);
        let once = d.clone();
        fit_print_pages(&mut d, &Metrics(true));
        assert_eq!(once, d);
        let mut renamed = before;
        for q in &mut renamed.questions {
            q.stable_id = "renamed".into();
            q.original_number = "999".into();
        }
        assert_eq!(
            r,
            arrange(&mut renamed, &Metrics(true), &HashSet::from([1]))
        );
        d.validate().unwrap();
        crate::docx_bytes(&d).unwrap();
        let html = crate::print_html(&d).unwrap();
        assert!(html.contains("--tail-paragraph:"));
    }
    assert!(
        spacing && scaling && rejected,
        "Exercise spacing-only={spacing}, bounded scaling={scaling}, and exhausted-cap rejection={rejected}"
    );
}
#[test]
fn manual_material_page_and_unknown_boundaries_keep_original_geometry() {
    for case in [
        "manual", "material", "page", "section", "teacher", "unknown",
    ] {
        let mut d = fixture(185.);
        match case {
            "manual" => d.questions[0].tail_policy = crate::TailPolicy::Protected,
            "material" => d.questions[0].blocks.push(Block::AnswerSpace { lines: 1 }),
            "page" => d.questions[1].blocks.insert(0, Block::PageBreak),
            "section" => d.questions[1].flow_context = "other".into(),
            "teacher" => d.teacher = true,
            _ => {}
        }
        let before = d.clone();
        let result = arrange(&mut d, &Metrics(case != "unknown"), &HashSet::from([1]));
        assert_eq!(
            before.questions[0], d.questions[0],
            "Protected preceding content: {case}"
        );
        if ["page", "teacher", "unknown"].contains(&case) {
            assert_eq!(before, d, "{case}");
        }
        if let Some(rows) = result["adjustments"].as_array() {
            assert!(
                rows.iter()
                    .all(|a| a["first_question"].as_u64().unwrap() >= 2),
                "Cannot borrow across {case}"
            );
        }
    }
}

#[test]
fn word_lines_distinguish_east_asian_leading_and_explicit_caption_size(){
    let metric=ActualFace;let reader=Reader(&metric,true);
    let text=|s:&str|vec![Inline::Text{text:s.into(),style:TextStyle::Normal}];
    let line=|s:&str,office|reader_lines(&text(s),175.,10.5,&reader,false,office).unwrap()[0];
    assert!((line("Latin",true)-10.5*1.15*1.2*PT_MM).abs()<1e-8);
    for s in ["中文 English","① 中文","AB∥CD"]{assert!((line(s,true)-10.5*1.3*1.2*PT_MM).abs()<1e-8);}
    let caption=vec![Inline::StyledText{text:"图注".into(),formatting:crate::TextFormatting{size_pt:Some(9.),..Default::default()}}];
    assert_eq!(caption_font(&caption,true),9.);assert_eq!(caption_font(&text("图注"),true),10.5);
    let h=reader_lines(&caption,175.,caption_font(&caption,true),&reader,false,true).unwrap()[0];
    assert!((h/line("图注",true)-9./10.5).abs()<1e-8);
    let d=fixture(100.);let header=initial(&d,&metric).unwrap();
    assert!((header[0].space-3.*PT_MM).abs()<1e-8);assert_eq!(header[1].space,5.);
}
#[test]
fn word_side_layout_leading_is_inside_the_text_cell(){
    let mut d=fixture(100.);d.questions.truncate(1);
    let image=fixture(40.).questions[1].blocks.last().unwrap().clone();
    d.questions[0].blocks=vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![130.,45.],rows:vec![vec![TableCell{content:vec![p("Short prompt")],column_span:1,row_span:1,header:false},TableCell{content:vec![image],column_span:1,row_span:1,header:false}]]}}];
    let es=entries(&d);let u=units(&d,es[0],true,&Metrics(true)).unwrap();
    assert!(u.iter().take_while(|u| u.space).all(|u| u.height == 0.), "Leading belongs to the text cell, outside the tall diagram");
    let body=d.questions[0].numbered_body_blocks(1);
    let without=reader_blocks(&body,175.,0,1.,true,&Metrics(true)).unwrap();
    assert!((u.iter().map(|u|u.height).sum::<f64>()-without.iter().map(|u|u.height).sum::<f64>()-PT_MM/20.).abs()<1e-8, "The outer cell ends with the required one-twip paragraph after its inner table");
}
#[test]
fn supplemental_spacing_crosses_metadata_sections_without_crossing_hard_boundaries(){
    let mut verified=false;
    for h in boundary_heights(&Metrics(true),roomy_fixture){
        let mut before=roomy_fixture(h);
        before.questions[0].flow_context="group\u{1f}chapter\u{1f}paper\u{1f}Choice".into();
        before.questions[1].flow_context="group\u{1f}chapter\u{1f}paper\u{1f}Solution".into();
        before.questions[1].kind=QuestionKind::Solution;
        for q in &mut before.questions{q.allow_neighbour_flow=false;}
        let mut d=before.clone();let report=extend(&mut d,&Metrics(true),&HashSet::from([0,1]));
        if report["adjustments"].as_array().unwrap().is_empty(){continue;}
        assert_eq!(report["adjustments"][0]["first_question"],1);assert_eq!(report["adjustments"][0]["picture_scale_percent"],100);
        assert_eq!(pictures(&before),pictures(&d));assert_eq!(before.short_flows,d.short_flows);
        for case in ["paper","heading","material","manual","page"]{
            let mut guarded=before.clone();
            match case{
                "paper"=>guarded.questions[1].flow_context="group\u{1f}chapter\u{1f}another paper\u{1f}Solution".into(),
                "heading"=>guarded.questions[1].blocks.insert(0,p("三、解答题")),
                "material"=>guarded.questions[0].blocks.push(Block::AnswerSpace{lines:1}),
                "manual"=>guarded.questions[0].tail_policy=crate::TailPolicy::Protected,
                "page"=>guarded.questions[1].blocks.insert(0,Block::PageBreak),_=>unreachable!(),
            }
            let old=guarded.clone();let r=extend(&mut guarded,&Metrics(true),&HashSet::from([0,1]));
            assert_eq!(old.questions[0],guarded.questions[0],"{case}");
            assert!(r["adjustments"].as_array().unwrap().iter().all(|a|a["first_question"].as_u64().unwrap()>=2),"{case}");
        }
        let mut renamed=before;for q in &mut renamed.questions{q.stable_id="arbitrary identity".into();q.original_number="713".into();}
        assert_eq!(report,extend(&mut renamed,&Metrics(true),&HashSet::from([0,1])));verified=true;break;
    }
    assert!(verified,"A metadata section is not a printed heading or permission to borrow a diagram");
}

fn set_picture_height(blocks:&mut [Block],height:f64){
    for b in blocks{match b{
        Block::Figure{value}=>value.height_mm=height,
        Block::Table{value}=>for cell in value.rows.iter_mut().flatten(){set_picture_height(&mut cell.content,height);},_=>{}
    }}
}
fn atomic_question(source:&crate::ExportQuestion,height:f64)->crate::ExportQuestion{
    let mut q=source.clone();
    let picture=pictures(&fixture(height))[0].clone();
    q.blocks=vec![Block::Table{value:Table{role:TableRole::Layout,caption:None,columns_mm:vec![130.,45.],rows:vec![vec![
        TableCell{content:vec![p("完整条件")],column_span:1,row_span:1,header:false},
        TableCell{content:vec![Block::Figure{value:picture}],column_span:1,row_span:1,header:false},
    ]]}}];
    q.tail_policy=crate::TailPolicy::SpacingOnly;
    q
}
// The first reader enters page 2 in an atomic side layout, the other in the
// following one. The last row needs the spacing of BOTH entering entries.
fn staggered_fixture(m:&impl PrintMetrics,dominant:usize)->ExportDocument{
    let mut d=fixture(1.);d.questions.truncate(1);
    let prefix=if dominant==0{vec![p(&"完整条件".repeat(40));8]}else{vec![p("完整条件");24]};
    d.questions[0].blocks.splice(0..1,prefix);
    d.questions[0].tail_policy=crate::TailPolicy::Protected;
    let mut c=initial(&d,m).unwrap();
    c[dominant].advance(&units(&d,entries(&d)[0],dominant==0,m).unwrap()).unwrap();
    let h=1.+PAGE_HEIGHT-SAFE_BOTTOM-32.-c[dominant].used;
    assert!(h>0.);set_picture_height(&mut d.questions[0].blocks,h);
    let source=fixture(1.).questions[0].clone();
    d.questions.push(atomic_question(&source,1.));
    let(mut lo,mut hi)=(1.,60.);
    for _ in 0..30{
        let mid=(lo+hi)/2.;set_picture_height(&mut d.questions[1].blocks,mid);
        if simulate(&d,&entries(&d),m).unwrap().1[1][dominant]==vec![1]{lo=mid;}else{hi=mid;}
    }
    set_picture_height(&mut d.questions[1].blocks,hi+1.4);
    let state=simulate(&d,&entries(&d),m).unwrap();
    assert_eq!(state.1[1][dominant],vec![2]);assert_eq!(state.1[1][1-dominant],vec![1]);
    let mut c=initial(&d,m).unwrap();
    for e in entries(&d){for mode in 0..2{c[mode].advance(&units(&d,e,mode==0,m).unwrap()).unwrap();}}
    let next_height=PAGE_HEIGHT-SAFE_BOTTOM-c[1-dominant].used+1.4;
    d.questions.push(atomic_question(&source,next_height));
    for _ in 0..15{let mut q=source.clone();q.blocks=vec![p("独立的完整条件")];q.tail_policy=crate::TailPolicy::SpacingOnly;d.questions.push(q);}
    d.questions.push(fixture(1.).questions[1].clone());
    let last=d.questions.len()-1;
    let(mut lo,mut hi)=(1.,100.);
    for _ in 0..30{
        let mid=(lo+hi)/2.;let mut candidate=d.clone();
        for q in &mut candidate.questions[1..]{q.spacing_reduction=20;}
        set_picture_height(&mut candidate.questions[last].blocks,mid);
        let s=simulate(&candidate,&entries(&candidate),m).unwrap();
        if s.1[last].iter().all(|p|p==&vec![2]){lo=mid;}else{hi=mid;}
    }
    // The planner also reserves the terminal gap, unlike the bare simulator.
    assert!(lo>3.);set_picture_height(&mut d.questions[last].blocks,lo-2.);
    d
}

#[test]
fn staggered_page_entrances_recover_the_complete_page_before_scaling(){
    for dominant in 0..2{
        let m:&dyn PrintMetrics=if dominant==0{&ActualFace}else{&Metrics(true)};
        // A sized adapter permits either real-reader metric pattern.
        struct Borrowed<'a>(&'a dyn PrintMetrics);
        impl PrintMetrics for Borrowed<'_>{
            fn text_width_pt(&self,s:&str,f:f64)->Option<f64>{self.0.text_width_pt(s,f)}
            fn text_height_pt(&self,s:&str,f:f64)->Option<f64>{self.0.text_height_pt(s,f)}
            fn text_height_with_baseline_pt(&self,s:&str,f:f64)->Option<f64>{self.0.text_height_with_baseline_pt(s,f)}
            fn math_size_pt(&self,n:&export_tree::Node,f:f64)->Option<(f64,f64)>{self.0.math_size_pt(n,f)}
            fn image_size_px(&self,s:&str)->Option<(f64,f64)>{self.0.image_size_px(s)}
        }
        let m=Borrowed(m);let original=staggered_fixture(&m,dominant);let last=original.questions.len()-1;
        assert_eq!(simulate(&original,&entries(&original),&m).unwrap().1[last][dominant],vec![3]);
        for additional in [false,true]{
            let mut d=original.clone();let r=arrange_pass(&mut d,&m,&HashSet::from([last]),additional,false);
            let a=r["adjustments"].as_array().unwrap().iter().find(|a|a["last_question"]==last+1).unwrap();
            assert_eq!(a["first_question"],2,"Both page-entering entries must participate, reader={dominant}");
            assert_eq!(a["picture_scale_percent"],100);assert_eq!(pictures(&original),pictures(&d));
            assert_eq!(original.questions[0],d.questions[0]);
            assert_eq!(simulate(&d,&entries(&d),&m).unwrap().1[last],[vec![2],vec![2]]);
            let mut renamed=original.clone();for q in &mut renamed.questions{q.stable_id="unrelated".into();q.original_number="9182".into();}
            assert_eq!(r,arrange_pass(&mut renamed,&m,&HashSet::from([last]),additional,false));
            let once=d.clone();fit_print_pages(&mut d,&m);assert_eq!(once,d);
        }
    }
}

#[test]
fn mixed_fallback_faces_only_raise_the_line_containing_their_glyph(){
    struct Faces;
    impl PrintMetrics for Faces{
        fn text_width_pt(&self,s:&str,f:f64)->Option<f64>{Some(s.chars().count()as f64*f)}
        fn text_height_pt(&self,s:&str,f:f64)->Option<f64>{Some(if s.contains('◇'){f*2.}else{f*1.15})}
        fn math_size_pt(&self,_:&export_tree::Node,_:f64)->Option<(f64,f64)>{None}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    let text=|s:&str|Inline::Text{text:s.into(),style:TextStyle::Normal};
    let whole=vec![text("中文文字◇")];let split=vec![text("中文"),text("文字"),text("◇")];
    let width=10.5*PT_MM*2.01;
    let a=reader_lines(&whole,width,10.5,&Faces,false,true).unwrap();
    let b=reader_lines(&split,width,10.5,&Faces,false,true).unwrap();
    assert_eq!(a,b,"Styling-run boundaries must not change wrapped line geometry");
    assert_eq!(a.len(),3);
    assert!((a[0]-10.5*1.3*1.2*PT_MM).abs()<1e-8);
    assert_eq!(a[0],a[1]);
    assert!((a[2]-10.5*2.*1.2*PT_MM).abs()<1e-8,"The fallback face retains its own natural height, without CJK internal leading");
}

#[test]
fn a_recovery_can_have_different_target_page_numbers_for_the_two_readers(){
    let m=ActualFace;let mut original=staggered_fixture(&m,0);original.questions.truncate(3);
    let(mut lo,mut hi)=(1.,50.);
    for _ in 0..30{
        let mid=(lo+hi)/2.;let mut candidate=original.clone();
        for q in &mut candidate.questions[1..]{q.spacing_reduction=20;}
        set_picture_height(&mut candidate.questions[2].blocks,mid);
        if simulate(&candidate,&entries(&candidate),&m).unwrap().1[2]==[vec![2],vec![1]]{lo=mid;}else{hi=mid;}
    }
    assert!(lo>2.);set_picture_height(&mut original.questions[2].blocks,lo-0.05);
    assert_eq!(simulate(&original,&entries(&original),&m).unwrap().1[2],[vec![2],vec![2]]);
    for additional in [false,true]{
        let mut d=original.clone();let r=arrange_pass(&mut d,&m,&HashSet::new(),additional,false);
        let a=r["adjustments"].as_array().unwrap().iter().find(|a|a["last_question"]==3).unwrap();
        assert_eq!(a["target_page"],json!([2,1]));assert_eq!(a["picture_scale_percent"],100);
        assert_eq!(simulate(&d,&entries(&d),&m).unwrap().1[2],[vec![2],vec![1]]);
        assert_eq!(original.questions[0],d.questions[0]);assert_eq!(pictures(&original),pictures(&d));
    }
}

#[test]
fn page_entrance_recovery_preserves_hard_boundaries_and_continued_answer_budgets(){
    let base=staggered_fixture(&ActualFace,0);
    for case in ["manual","material","heading","page","paper","committed","answers","teacher"]{
        let mut d=base.clone();let cutoff=2;
        match case{
            "manual"=>d.questions[cutoff].tail_policy=crate::TailPolicy::Protected,
            "material"=>d.questions[cutoff].blocks.push(Block::AnswerSpace{lines:1}),
            "heading"=>d.questions[cutoff].blocks.insert(0,p("二、填空题")),
            "page"=>d.questions[cutoff].blocks.insert(0,Block::PageBreak),
            "paper"=>for q in &mut d.questions[cutoff+1..]{q.flow_context="another paper".into();},
            "committed"=>d.questions[cutoff].spacing_reduction=7,
            "answers"=>{d.questions[cutoff].kind=QuestionKind::Solution;d.questions[cutoff].answer_lines=30;set_picture_height(&mut d.questions[cutoff].blocks,180.);},
            "teacher"=>d.teacher=true,_=>unreachable!(),
        }
        let old=d.clone();let r=extend(&mut d,&ActualFace,&HashSet::new());
        assert_eq!(old.questions[..=cutoff],d.questions[..=cutoff],"{case}");
        assert_eq!(pictures(&old),pictures(&d),"{case}");
        assert!(r["adjustments"].as_array().unwrap().iter().all(|a|a["first_question"].as_u64().unwrap()>cutoff as u64+1),"{case}");
        if case=="teacher"{assert_eq!(old,d);}
    }
    for additional in [false,true]{
        let mut d=base.clone();let last=d.questions.len()-1;
        d.questions[last].blocks.insert(0,p("三、解答题"));let old=d.clone();
        arrange_pass(&mut d,&ActualFace,&HashSet::from([last]),additional,false);
        assert_eq!(old,d,"A printed heading on the target is a boundary in both passes");
    }
}

#[test]
fn shared_row_recovery_keeps_frozen_page_entrances_and_all_owners_intact(){
    let m=ActualFace;let mut d=staggered_fixture(&m,0);
    let Block::Table{mut value}=d.questions[2].numbered_body_blocks(3)[0].clone()else{panic!()};
    value.role=TableRole::ShortFlow;
    d.short_flows=vec![crate::ShortQuestionFlow{first:2,count:1,table:value,prefix:vec![],suffix:vec![],owner_offset:0,borrowed_above:0,borrowed_below:0,existing_space:true}];
    let owner=d.questions.len()-1;let mut last=d.questions[owner].clone();
    let Block::Table{value}=last.blocks.last_mut().unwrap()else{panic!()};
    let cell=value.rows[0][0].clone();value.columns_mm=vec![85.5,4.,85.5];
    value.rows[0]=vec![cell.clone(),TableCell{content:vec![],column_span:1,row_span:1,header:false},cell];
    d.questions[owner].blocks=vec![p("第一幅图的完整条件")];d.questions[owner].figure_group_start=true;
    last.stable_id="independent-row-owner".into();last.figure_group_end=true;d.questions.push(last);
    let last=d.questions.len()-1;let(mut lo,mut hi)=(1.,100.);
    for _ in 0..30{
        let mid=(lo+hi)/2.;let mut candidate=d.clone();
        for (i,q)in candidate.questions.iter_mut().enumerate().skip(1){if i!=2{q.spacing_reduction=20;}}
        set_picture_height(&mut candidate.questions[last].blocks,mid);
        if simulate(&candidate,&entries(&candidate),&m).unwrap().1.last().unwrap()==&[vec![2,2],vec![2,2]]{lo=mid;}else{hi=mid;}
    }
    assert!(lo>3.);set_picture_height(&mut d.questions[last].blocks,lo-2.);
    d.validate().unwrap();let old=d.clone();
    let r=extend(&mut d,&m,&HashSet::new());
    let a=r["adjustments"].as_array().unwrap().iter().find(|a|a["last_question"]==last+1).unwrap();
    assert_eq!(a["first_question"],2);assert_eq!(a["picture_scale_percent"],100);
    assert_eq!(old.short_flows,d.short_flows);assert_eq!(old.questions[2],d.questions[2]);
    assert_eq!(pictures(&old),pictures(&d));assert!(d.questions[owner].figure_group_start&&d.questions[last].figure_group_end);
    assert_eq!(simulate(&d,&entries(&d),&m).unwrap().1.last().unwrap(),&[vec![2,2],vec![2,2]]);
    d.validate().unwrap();crate::docx_bytes(&d).unwrap();crate::print_html(&d).unwrap();
}

#[test]
fn cap_seed_restoration_handles_rebuilt_moved_and_repeated_picture_instances(){
    let original=fixture(83.);let mut candidate=original.clone();
    // Same approved asset, two independent sizes. One candidate rebuilds the
    // first picture at full size and moves the still-capped second one earlier.
    scale_figures(&mut candidate.questions[1].blocks,0.9);
    let tail=candidate.questions[1].blocks.pop().unwrap();
    candidate.questions[0].blocks.push(tail);
    assert!(restore_picture_sizes(&original.questions,&mut candidate.questions));
    assert_eq!(pictures(&original),pictures(&candidate));
    let mut changed=candidate.clone();
    let Block::Figure{value}=changed.questions[0].blocks.iter_mut().find(|b|matches!(b,Block::Figure{..})).unwrap()else{panic!()};
    value.png.push(0);
    assert!(!restore_picture_sizes(&original.questions,&mut changed.questions),"Unknown or reordered assets must reject reselection");
    let mut cached=original.clone();
    let mut table=Table{role:TableRole::ShortFlow,caption:None,columns_mm:vec![175.],rows:vec![vec![TableCell{content:cached.questions[0].numbered_body_blocks(1),column_span:1,row_span:1,header:false}]]};
    scale_figures(&mut table.rows[0][0].content,0.9);
    cached.short_flows=vec![crate::ShortQuestionFlow{first:0,count:1,table,prefix:vec![],suffix:vec![],owner_offset:0,borrowed_above:0,borrowed_below:0,existing_space:true}];
    assert!(!physical_picture_sizes_match(&original.questions,&cached,0,2),"Restored semantic blocks cannot hide a capped physical copy in a frozen band");
    scale_figures(&mut cached.short_flows[0].table.rows[0][0].content,1./0.9);
    assert!(physical_picture_sizes_match(&original.questions,&cached,0,2));
}

#[test]
fn unsuccessful_tightening_restores_pictures_and_spacing_without_moving_reading_units(){
    for office in [false,true]{
        let original=fixture(230.);let mut d=original.clone();
        for q in &mut d.questions{q.spacing_reduction=20;}
        scale_figures(&mut d.questions[1].blocks,0.9);
        let es=entries(&d);let before=picture_pages(&d,&Metrics(true)).unwrap();
        assert_eq!(before.1[usize::from(!office)].last(),Some(&2));
        let report=restore_unused(&mut d,&original,&Metrics(true),office);
        assert_eq!(pictures(&d),pictures(&original));assert!(d.questions.iter().all(|q|q.spacing_reduction==0));
        assert_eq!(simulate(&d,&es,&Metrics(true)).unwrap().0[usize::from(!office)],before.0[usize::from(!office)]);
        assert!(!report["pictures"].as_array().unwrap().is_empty());
        let once=d.clone();restore_unused(&mut d,&original,&Metrics(true),office);assert_eq!(once,d);
        d.validate().unwrap();crate::docx_bytes(&d).unwrap();crate::print_html(&d).unwrap();
    }
}

#[test]
fn output_specific_restoration_preserves_a_real_recovery_and_undoes_only_collateral_tightening(){
    let m=Metrics(true);let mut found=false;
    let build = |h| {
        let mut d = roomy_fixture(h);
        d.questions[0].blocks.splice(0..0, (0..4).map(|_| p("Independent short condition.")));
        d
    };
    for h in boundary_heights(&m,build){
        let original=build(h);let mut tightened=original.clone();
        let before=picture_pages(&original,&m).unwrap();
        if before.1!=[vec![1,1],vec![1,2]]{continue;}
        arrange(&mut tightened,&m,&HashSet::from([1]));
        if picture_pages(&tightened,&m).unwrap().1!=[vec![1,1],vec![1,1]]{continue;}
        let mut word=tightened.clone();let mut pdf=tightened.clone();
        let report=restore_unused(&mut word,&original,&m,true);
        restore_unused(&mut pdf,&original,&m,false);
        assert_eq!(pictures(&word),pictures(&original));assert!(word.questions.iter().all(|q|q.spacing_reduction==0));
        assert_eq!(picture_pages(&word,&m).unwrap().1[0],vec![1,1]);
        assert_eq!(picture_pages(&pdf,&m).unwrap().1[1],vec![1,1]);
        assert!(pdf.questions.iter().any(|q|q.spacing_reduction>0)||pictures(&pdf)!=pictures(&original));
        let mut renamed=tightened;let mut reference=original;
        for d in [&mut renamed,&mut reference]{for q in &mut d.questions{q.stable_id="different identity".into();q.original_number="719".into();}}
        assert_eq!(report,restore_unused(&mut renamed,&reference,&m,true));
        found=true;break;
    }
    assert!(found,"A recovery needed only by CSS must not shrink the Word output unnecessarily");
}

#[test]
fn exhausted_word_tail_does_not_block_a_safe_pdf_only_recovery(){
    let build=|height|{
        let mut d=fixture(height);
        d.questions[0].tail_policy=crate::TailPolicy::Protected;
        d.questions[0].blocks.splice(0..0,(0..6).map(|_|p("保留完整条件与字体行框")));
        d
    };
    let mut checked=false;
    for height in boundary_heights(&ActualFace,build){
        let original=build(height);let before=picture_pages(&original,&ActualFace).unwrap();
        if before.1!=[vec![1,2],vec![1,2]]{continue;}
        let mut tightened=original.clone();
        let joint=arrange(&mut tightened,&ActualFace,&HashSet::from([1]));
        extend(&mut tightened,&ActualFace,&HashSet::from([1]));
        let report=recover_single_reader(&mut tightened,&ActualFace,&HashSet::from([1]));
        let trials=report["trials"].as_array().unwrap();
        if !trials.iter().any(|t|t["accepted"]==true&&t["single_reader_recovery"]==true){continue;}
        assert!(joint["adjustments"].as_array().unwrap().is_empty(),"Joint recovery must exhaust its caps first");
        let after=picture_pages(&tightened,&ActualFace).unwrap();
        assert_eq!(after.1,[vec![1,2],vec![1,1]]);
        assert!((0..2).all(|i|after.0[i]<=before.0[i]));
        assert_eq!(tightened.questions[0],original.questions[0],"Protected prefix stays intact");
        let mut word=tightened.clone();restore_unused(&mut word,&original,&ActualFace,true);
        assert_eq!(pictures(&word),pictures(&original));assert!(word.questions.iter().all(|q|q.spacing_reduction==0));
        let mut pdf=tightened.clone();restore_unused(&mut pdf,&original,&ActualFace,false);
        assert_eq!(picture_pages(&pdf,&ActualFace).unwrap().1[1],vec![1,1]);
        let mut renamed=original;for q in &mut renamed.questions{q.stable_id="other".into();q.original_number="501".into();}
        arrange(&mut renamed,&ActualFace,&HashSet::from([1]));extend(&mut renamed,&ActualFace,&HashSet::from([1]));
        assert_eq!(report,recover_single_reader(&mut renamed,&ActualFace,&HashSet::from([1])));
        checked=true;break;
    }
    assert!(checked,"A hopeless Word boundary must not veto a real PDF picture recovery");
}

#[test]
fn single_reader_recovery_preserves_all_completed_picture_and_body_recoveries(){
    let metrics=ActualFace;
    for height in boundary_heights(&metrics,roomy_fixture){
        let original=roomy_fixture(height);
        let mut joint=original.clone();arrange(&mut joint,&metrics,&HashSet::from([1]));extend(&mut joint,&metrics,&HashSet::from([1]));
        let before=picture_pages(&joint,&metrics).unwrap();
        let frozen=joint.questions.iter().enumerate().filter(|(_,q)|q.spacing_reduction>0).map(|(i,q)|(i,q.clone())).collect::<Vec<_>>();
        let mut all=original;arrange(&mut all,&metrics,&HashSet::from([1]));extend(&mut all,&metrics,&HashSet::from([1]));recover_single_reader(&mut all,&metrics,&HashSet::from([1]));
        let after=picture_pages(&all,&metrics).unwrap();
        assert!((0..2).all(|mode|after.0[mode]<=before.0[mode]&&after.1[mode].iter().zip(&before.1[mode]).all(|(a,b)|a<=b)));
        for (i,q) in frozen{assert_eq!(all.questions[i],q,"A completed joint adjustment is a boundary");}
    }
}

#[test]
fn restoration_reserves_the_complete_successful_page_but_releases_an_unrelated_failed_region(){
    let m=Metrics(true);let mut checked=false;
    for h in boundary_heights(&m,roomy_fixture){
        let original=roomy_fixture(h);let mut tightened=original.clone();
        if picture_pages(&original,&m).unwrap().1[1]!=vec![1,2]{continue;}
        arrange(&mut tightened,&m,&HashSet::from([1]));
        if picture_pages(&tightened,&m).unwrap().1[1]!=vec![1,1]{continue;}
        // Leaving a little modelled slack is not permission to relax the page
        // feeding a successful recovery: real answer-line/page rounding differs.
        let mut reference=original;let mut unrelated=fixture(230.).questions[1].clone();
        unrelated.kind=QuestionKind::Solution;unrelated.answer_lines=3;
        let mut boundary=unrelated.clone();boundary.blocks=vec![Block::PageBreak,p("A separate page")];
        boundary.answer_lines=0;boundary.tail_policy=crate::TailPolicy::Protected;
        reference.questions.extend([boundary.clone(),unrelated.clone()]);
        unrelated.spacing_reduction=20;
        tightened.questions.extend([boundary,unrelated]);
        let kept=tightened.questions[..2].to_vec();
        let report=restore_unused(&mut tightened,&reference,&m,false);
        assert_eq!(tightened.questions[..2],kept);
        assert_eq!(tightened.questions[3].spacing_reduction,0);
        assert_eq!(tightened.questions[3].answer_lines,3);
        assert_eq!(report["retained_recovery_pages"],json!([1]));
        checked=true;break;
    }
    assert!(checked);
}

#[test]
fn restoration_keeps_text_formula_and_answer_budget_recovery(){
    let m=Metrics(true);
    for formula in [false,true]{
        let mut found=false;
        for count in 30..=48{
            let mut original=fixture(100.);original.questions.truncate(1);
            let q=&mut original.questions[0];q.kind=QuestionKind::Solution;q.tail_policy=crate::TailPolicy::SpacingOnly;q.answer_lines=2;
            q.blocks=vec![p("COMPLETE_CONDITION");count];
            if formula{q.blocks.push(Block::Formula{value:crate::Math::Fraction{numerator:Box::new(crate::Math::identifier("x")),denominator:Box::new(crate::Math::upright("2"))}});}
            let mut d=original.clone();let r=extend(&mut d,&m,&HashSet::new());
            if r["adjustments"].as_array().unwrap().is_empty(){continue;}
            let kept=picture_pages(&d,&m).unwrap().0[1];
            restore_unused(&mut d,&original,&m,false);
            assert!(picture_pages(&d,&m).unwrap().0[1]<=kept);
            assert_eq!(d.questions[0].answer_lines,2);assert_eq!(d.questions[0].blocks,original.questions[0].blocks);
            assert!(d.questions[0].spacing_reduction>0);found=true;break;
        }
        assert!(found,"Preserve recovered reading content, formula={formula}");
    }
}

#[test]
fn restoration_respects_preexisting_choices_frozen_bands_and_column_width(){
    let mut manual=fixture(230.);manual.questions[0].spacing_reduction=7;
    let mut old=manual.clone();
    mark_fitting_bodies(&mut old,&Metrics(true),true);
    super::super::fit_print_pages_for_output(&mut manual,&Metrics(true),true);assert_eq!(old,manual);
    let original=fixture(230.);let mut d=original.clone();
    for q in &mut d.questions{q.spacing_reduction=20;}
    let table=Table{role:TableRole::ShortFlow,caption:None,columns_mm:vec![175.],rows:vec![vec![TableCell{content:d.questions[1].numbered_body_blocks(2),column_span:1,row_span:1,header:false}]]};
    d.short_flows=vec![crate::ShortQuestionFlow{first:1,count:1,table,prefix:vec![],suffix:vec![],owner_offset:0,borrowed_above:0,borrowed_below:0,existing_space:true}];
    let frozen=d.clone();restore_unused(&mut d,&original,&Metrics(true),true);
    assert_eq!(d.short_flows,frozen.short_flows);assert_eq!(d.questions[1],frozen.questions[1]);
    let mut narrow=original.clone();scale_figures(&mut narrow.questions[1].blocks,0.9);
    let Block::Table{value}=narrow.questions[1].blocks.last_mut().unwrap()else{panic!()};value.columns_mm[0]=27.;
    let pictures_before=pictures(&narrow);restore_unused(&mut narrow,&original,&Metrics(true),true);
    assert_eq!(pictures_before,pictures(&narrow),"No restored image may overflow its selected cell");
    let mut unknown=original.clone();let old=unknown.clone();let r=restore_unused(&mut unknown,&original,&Metrics(false),true);
    assert_eq!(old,unknown);assert_eq!(r["status"],"fallback");
    for office in [false,true]{for h in [140.,190.,230.]{
        let mut output=roomy_fixture(h);
        super::super::fit_print_pages_for_output(&mut output,&Metrics(true),office);
        let once=output.clone();super::super::fit_print_pages_for_output(&mut output,&Metrics(true),office);
        assert_eq!(once,output,"Repeated output planning, office={office}, height={h}");
    }}
}

#[test]
fn pass_unit_cache_distinguishes_conservative_and_inline_office_metrics() {
    struct ProbeMetrics;
    impl PrintMetrics for ProbeMetrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Metrics(true).text_width_pt(text, font)
        }
        fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
            Some(font)
        }
        fn text_height_with_baseline_pt(&self, _: &str, font: f64) -> Option<f64> {
            Some(font * 1.1)
        }
        fn math_size_pt(&self, _: &export_tree::Node, font: f64) -> Option<(f64, f64)> {
            Some((font * 2.0, font * 2.5))
        }
        fn office_math_size_pt(&self, _: &export_tree::Node, font: f64) -> Option<(f64, f64)> {
            Some((font * 2.2, font * 3.4))
        }
        fn office_inline_math_size_pt(&self, _: &export_tree::Node, font: f64) -> Option<(f64, f64)> {
            Some((font * 1.0, font * 1.8))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
            None
        }
    }

    let build = |stable_id: &str, original_number: &str| {
        let mut d = fixture(20.);
        d.questions.truncate(1);
        d.questions[0].stable_id = stable_id.into();
        d.questions[0].original_number = original_number.into();
        d.questions[0].blocks = vec![Block::Paragraph {
            content: vec![
                Inline::Text {
                    text: "已知表达式的值满足".into(),
                    style: TextStyle::Normal,
                },
                Inline::Formula {
                    value: crate::Math::Fraction {
                        numerator: Box::new(crate::Math::Script {
                            base: Box::new(crate::Math::identifier("x")),
                            subscript: None,
                            superscript: Some(Box::new(crate::Math::upright("2"))),
                        }),
                        denominator: Box::new(crate::Math::upright("2")),
                    },
                },
                Inline::Formula {
                    value: crate::Math::Token {
                        text: "=".into(),
                        style: crate::MathStyle::Upright,
                        role: crate::MathTokenKind::Operator,
                        form: None,
                    },
                },
                Inline::Text {
                    text: "1。".into(),
                    style: TextStyle::Normal,
                },
            ],
        }];
        d
    };

    let measure_pair = |d: &ExportDocument| {
        let pass = PassMetrics::new(&ProbeMetrics);
        let inline = balance::InlineMetrics(&pass);
        let e = entries(d)[0];
        let u_conservative = units(d, e, true, &pass).unwrap();
        let u_inline = units(d, e, true, &inline).unwrap();
        (u_conservative, u_inline)
    };

    let d1 = build("q-cache-1", "1");
    let (u_cons, u_inl) = measure_pair(&d1);
    let cons_h: f64 = u_cons.iter().map(|u| u.height).sum();
    let inl_h: f64 = u_inl.iter().map(|u| u.height).sum();
    assert!(
        inl_h + 1.0 < cons_h,
        "PASS_UNIT_CACHES must not return conservative heights ({cons_h}) for InlineMetrics ({inl_h})"
    );

    let d2 = build("renamed-q", "999");
    let (u_cons2, u_inl2) = measure_pair(&d2);
    let cons_h2: f64 = u_cons2.iter().map(|u| u.height).sum();
    let inl_h2: f64 = u_inl2.iter().map(|u| u.height).sum();
    assert!((cons_h - cons_h2).abs() < 1e-8);
    assert!((inl_h - inl_h2).abs() < 1e-8);
}

#[test]
fn full_width_overwide_formula_wraps_without_disabling_audit_while_narrow_columns_reject() {
    struct WideFormulaMetrics;
    impl PrintMetrics for WideFormulaMetrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Metrics(true).text_width_pt(text, font)
        }
        fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
            Some(font)
        }
        fn text_height_with_baseline_pt(&self, _: &str, font: f64) -> Option<f64> {
            Some(font * 1.1)
        }
        fn math_size_pt(&self, _: &export_tree::Node, font: f64) -> Option<(f64, f64)> {
            Some((680., font * 1.4))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
            None
        }
    }

    let wide_formula = vec![Inline::Formula {
        value: crate::Math::identifier("abcdefghijklmnopqrstuvwxyz"),
    }];
    let wrapped = reader_lines_with_spacing_and_wrap(
        &wide_formula,
        175.,
        10.5,
        &WideFormulaMetrics,
        false,
        true,
        1.2,
        true,
    );
    assert!(
        wrapped.as_ref().is_some_and(|lines| lines.len() >= 2),
        "Full-width over-wide inline formula must wrap naturally: {wrapped:?}"
    );
    assert!(
        reader_lines_with_spacing_and_wrap(
            &wide_formula,
            175.,
            10.5,
            &WideFormulaMetrics,
            false,
            true,
            1.2,
            false,
        )
        .is_none(),
        "Disallow formula wrap when allow_formula_wrap=false"
    );
    assert!(
        reader_lines_with_spacing_and_wrap(
            &wide_formula,
            120.,
            10.5,
            &WideFormulaMetrics,
            false,
            true,
            1.2,
            false,
        )
        .is_none(),
        "Narrow side panels / option columns must remain conservative"
    );

    let build = |stable_id: &str, original_number: &str| {
        let mut d = fixture(35.);
        d.questions[0].stable_id = stable_id.into();
        d.questions[0].original_number = original_number.into();
        d.questions[0].blocks[0] = Block::Paragraph {
            content: wide_formula.clone(),
        };
        d
    };
    let mut d = build("wide-formula", "16");
    let before = d.clone();
    super::super::fit_print_pages_for_output(&mut d, &WideFormulaMetrics, true);
    let report = audit(&d, &WideFormulaMetrics);
    assert!(
        report["profiles"][0]["estimated_pages"].as_u64().is_some(),
        "wps-font-budget audit must remain populated: {report}"
    );
    assert!(
        report["profiles"][1]["estimated_pages"].as_u64().is_some(),
        "pdf-css-budget audit must remain populated: {report}"
    );

    let mut renamed = build("other-formula", "901");
    super::super::fit_print_pages_for_output(&mut renamed, &WideFormulaMetrics, true);
    let renamed_report = audit(&renamed, &WideFormulaMetrics);
    assert_eq!(report, renamed_report);
    assert_eq!(pictures(&d), pictures(&before));
}

#[test]
fn paragraph_before_an_anchored_row_uses_the_same_break_as_the_output() {
    let mut doc = fixture(32.);
    let question = &mut doc.questions[0];
    question.kind = QuestionKind::Solution;
    let picture = question.blocks[1].clone();
    let row = || vec![TableCell { content: vec![picture.clone()], column_span: 1, row_span: 1, header: false }];
    let panel = Block::Table { value: Table { role: TableRole::Layout, caption: None,
        columns_mm: vec![80.], rows: vec![row(), row()] } };
    let metrics = PassMetrics::new(&Metrics(true));
    // These fragment contracts apply to oversized questions, after whole-body keeping releases.
    let measure = |q: &ExportQuestion, office| {
        let mut oversized = q.clone();
        oversized.blocks.extend(std::iter::repeat_n(p("Further material."), 70));
        selection_question_body(&oversized, 3, true, office, &metrics)
            .unwrap().into_iter().filter(|u| !u.space).collect::<Vec<_>>()
    };
    question.blocks = vec![p("Read the diagram."), panel.clone(), p("Continue the calculation.")];
    for office in [true, false] {
        let units = measure(question, office);
        assert_eq!(units.iter().take(3).map(|u| u.pictures).collect::<Vec<_>>(), [1, 1, 0]);
        let mut cursor = Cursor { page: 1, used: PAGE_HEIGHT - 10., space: 0., known: true };
        assert_eq!(cursor.advance(&units[..1]).unwrap(), [2]);
    }
    // CSS lets the very first short-question paragraph break freely; Word keeps it.
    // The question kind must participate in the measurement cache key.
    question.kind = QuestionKind::Choice;
    assert_eq!(measure(question, false)[0].pictures, 0);
    assert_eq!(measure(question, true)[0].pictures, 1);

    question.blocks = vec![p("Earlier statement."), p(&"A long material introduction. ".repeat(60)), panel];
    for office in [true, false] {
        let units = measure(question, office);
        let first_picture = units.iter().position(|u| u.figure).unwrap();
        assert!(first_picture > 1, "The earlier lines of a long introduction can paginate.");
        assert!(units[first_picture].height > units[first_picture + 1].height);
    }
}

#[test]
fn oversized_keep_and_explicit_page_break_leave_legal_breaks_available() {
    let mut doc = fixture(PAGE_HEIGHT - SAFE_BOTTOM - 1.5);
    let q = &mut doc.questions[0];
    q.kind = QuestionKind::Solution;
    for office in [true, false] {
        let units = selection_question_body(q, 1, false, office, &Metrics(true)).unwrap();
        let mut cursor = Cursor { page: 1, used: 0., space: 0., known: true };
        assert_eq!(cursor.advance(&units).unwrap(), [2]);
        assert_eq!(units.iter().filter(|u| !u.space).count(), 2);
    }
    q.blocks.insert(1, Block::PageBreak);
    let units = selection_question_body(q, 1, false, true, &Metrics(true)).unwrap();
    assert!(units.iter().any(|u| u.page_break));
    assert!(!units.iter().find(|u| !u.space).unwrap().figure);
}

#[test]
fn choice_stem_and_all_option_rows_move_as_one_unit_at_a_page_boundary() {
    let metrics = Metrics(true);
    let mut checked = false;
    let cell = |label: &str| TableCell {
        content: vec![p(label)],
        column_span: 1,
        row_span: 1,
        header: false,
    };
    for count in 20..=45 {
        let mut original = fixture(1.);
        original.questions[0].kind = QuestionKind::Choice;
        original.questions[0].tail_policy = crate::TailPolicy::SpacingOnly;
        original.questions[0].blocks = vec![p("Ordinary condition line."); count];

        original.questions[1].kind = QuestionKind::Choice;
        original.questions[1].tail_policy = crate::TailPolicy::SpacingOnly;
        original.questions[1].blocks = vec![
            p("Which value equals two? ( )"),
            Block::Table {
                value: Table {
                    role: TableRole::Options,
                    caption: None,
                    columns_mm: vec![87.5, 87.5],
                    rows: vec![
                        vec![cell("A. 1"), cell("B. 2")],
                        vec![cell("C. 3"), cell("D. 4")],
                    ],
                },
            },
        ];
        // The first and last option stay with the prompt during page-tail trials.
        let body_units = units(&original, Entry { first: 1, end: 2 }, true, &metrics).unwrap();
        let non_space_count = body_units.iter().filter(|u| !u.space).count();
        assert_eq!(
            non_space_count, 1,
            "The entire choice question must use one body unit"
        );

        let before = audit(&original, &metrics);
        if before["profiles"][0]["question_pages"][1] != json!([2, 2, 2]) {
            continue;
        }
        let gap = before["profiles"][0]["nonfinal_page_tails"][0]["blank_mm"]
            .as_f64()
            .unwrap();
        if gap < 5.0 {
            continue;
        }

        let mut d = original.clone();
        let report = balance::recover_output_tail(&mut d, &original, &metrics, true);
        let recovered = report
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["question"] == 2 && a["status"] == "recovered");
        if !recovered {
            continue;
        }
        let after = audit(&d, &metrics);
        assert_eq!(
            after["profiles"][0]["question_pages"][1],
            json!([1, 1, 1]),
            "All options must fit together with gap={gap:.2}mm"
        );
        assert!(
            after["profiles"][0]["estimated_pages"].as_u64().unwrap()
                <= before["profiles"][0]["estimated_pages"].as_u64().unwrap()
        );
        assert!(d.questions.iter().all(|q| q.spacing_reduction <= 20));

        let mut renamed = original.clone();
        for q in &mut renamed.questions {
            q.stable_id = "renamed-choice".into();
            q.original_number = "888".into();
        }
        let mut renamed_out = renamed.clone();
        let renamed_report =
            balance::recover_output_tail(&mut renamed_out, &renamed, &metrics, true);
        assert_eq!(report, renamed_report);
        assert_eq!(
            audit(&renamed_out, &metrics),
            after,
            "Layout decision must be invariant to stable_id and original_number"
        );
        checked = true;
        break;
    }
    assert!(
        checked,
        "Expected a complete choice body to recover at the page boundary"
    );
}
