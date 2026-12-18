use math_bank_core::export_input::{ExportFormat, ExportInput, ExportRequest, ExportSource};
use math_bank_render::{ExportDocument, docx_bytes, print_html};
use serde_json::json;
use std::io::Read;

fn sample(teacher: bool, layout: &str) -> ExportDocument {
    let answers = [
        (
            "选择题",
            "<div class='answer-key'>C</div><div class='answer-solution'><p>唯一解析甲</p></div>",
        ),
        ("选择题", "<p>解：算得5，故选 B.</p>"),
        (
            "填空题",
            "<p>答案：<math><msqrt><mn>7</mn></msqrt></math></p>",
        ),
        ("填空题", "<p>解：分类讨论.</p><p>唯一解析乙</p>"),
        (
            "解答题",
            "<p>【AI参考解析（待教师审核）】</p><p>答案：作法：</p><ol><li>连接两点</li><li>取中点</li></ol><math display='block'><mrow><mo>{</mo><mtable><mtr><mtd><mi>A</mi></mtd></mtr><mtr><mtd><mi>B</mi></mtd></mtr></mtable><mo>，</mo></mrow></math><svg width='120' height='80' viewBox='0 0 120 80'><path d='M0 0L100 40' stroke='black'/></svg>",
        ),
    ];
    let qs=answers.iter().enumerate().map(|(i,(kind,answer))|json!({"id":i+1,"source_key":format!("scope-{i}"),"question_type":kind,"stem_html":"<p>题面</p>","answer_html":answer})).collect::<Vec<_>>();
    let input = ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog {
                question_ids: vec![1, 2, 3, 4, 5],
            },
            format: ExportFormat::Docx,
            teacher,
            title: None,
            settings: None,
        },
        settings: json!({"answer_layout":layout}),
        title: "试卷".into(),
        filename: "试卷.docx".into(),
        questions: qs.clone(),
    };
    ExportDocument::from_prepared(&input, &qs, "test", &mut |src| {
        use base64::Engine;
        assert!(teacher);
        let svg = base64::engine::general_purpose::STANDARD
            .decode(src.strip_prefix("data:image/svg+xml;base64,").unwrap())
            .unwrap();
        math_bank_render::svg_to_print_png(&svg, &[])
    })
    .unwrap()
}
fn xml(d: &ExportDocument) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx_bytes(d).unwrap())).unwrap();
    let mut out = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    out
}
#[test]
fn edition_and_layout_control_both_print_formats() {
    for layout in ["inline_full", "end_full", "end_compact"] {
        let student = sample(false, layout);
        for out in [print_html(&student).unwrap(), xml(&student)] {
            for hidden in ["唯一解析", "待教师审核", "取中点", "参考答案"] {
                assert!(!out.contains(hidden), "{layout} {hidden}");
            }
        }
        let teacher = sample(true, layout);
        let markup = print_html(&teacher).unwrap();
        let word = xml(&teacher);
        for out in [&markup, &word] {
            assert!(out.contains("唯一解析乙"));
            if layout == "end_compact" {
                assert_eq!(
                    out.matches("【以下含AI参考解析（待教师审核），* 标示项为待审】").count(),
                    1
                );
                assert!(out.contains("第 5 题*"));
                assert_eq!(out.matches("【AI参考解析（待教师审核）】").count(), 0);
            } else {
                assert_eq!(out.matches("【AI参考解析（待教师审核）】").count(), 1);
            }
            assert!(!out.contains("答案：作法"));
            assert!(out.contains("2. "));
        }
        assert!(
            word.contains("m:oMathPara")
                && word.contains("m:begChr m:val=\"{\"")
                && word.contains("w:drawing")
        );
        assert!(markup.contains("display-math") && markup.contains("<img "));
        assert_eq!(teacher.answer_appendix.is_empty(), layout == "inline_full");
        assert_eq!(markup.contains("题号"), layout == "end_compact");
        assert_eq!(markup.contains("唯一解析甲"), layout != "end_compact");
    }
}

#[test]
fn inline_svg_filter_and_standalone_formula_preserve_structure() {
    let mut d = sample(true, "inline_full");
    let q = d.questions.last_mut().unwrap();
    let blocks = &q.answer.as_ref().unwrap().blocks;
    let figures=figures(blocks);
    assert_eq!(figures.len(),1);
    let expected=math_bank_core::print_rules::figure_size::resolve_print_size_in((120.,80.),"解答题","diagram",None,None,None,175.).unwrap();
    assert!((figures[0].width_mm-expected.0).abs()<0.001);
    assert!((figures[0].height_mm-expected.1).abs()<0.001);
    assert!(
        blocks
            .iter()
            .any(|b| matches!(b, math_bank_render::Block::Formula { .. }))
    );
}

fn figures(blocks: &[math_bank_render::Block]) -> Vec<&math_bank_render::Figure> {
    use math_bank_render::Block;
    let mut out=vec![];
    for block in blocks {
        match block {
            Block::Figure{value} => out.push(value),
            Block::Table{value} => for cell in value.rows.iter().flatten() {out.extend(figures(&cell.content));},
            Block::FlowBox{content,..} => out.extend(figures(content)),
            _ => {}
        }
    }
    out
}

#[test]
fn self_selected_basket_keys_and_full_fallback_follow_print_order() {
    use math_bank_core::{Workspace,WorkspaceConfig};
    use math_bank_render::Block;
    let dir=tempfile::tempdir().unwrap();
    let ws=Workspace::open(WorkspaceConfig::new(dir.path().join("basket")).unwrap()).unwrap();
    let mut ids=vec![];
    for (n,k,a) in [(82,"解答题","<p>证明：详解甲</p>"),(3,"填空题","<p>答案：11.</p>"),
        (62,"选择题","<p>答案：B.</p>"),(117,"填空题","<p>解：详解乙</p><p>尚有第二种情况</p>"),
        (53,"填空题","<p>答案：17.</p>")] {
        let q=ws.question_insert(json!({"source_key":format!("basket-{n}"),"number":n.to_string(),"question_type":k,"stem_html":"<p>题面</p>","answer_html":a})).unwrap();
        ids.push(q["id"].as_i64().unwrap());
    }
    for (teacher,mixed) in [(true,false),(true,true),(false,true)] {
        let order=if mixed {vec![ids[3],ids[0],ids[4],ids[2],ids[1]]}else{vec![ids[4],ids[1]]};
        let basket=ws.basket_create(&json!({"name":"自选","items":order.iter().map(|id|json!({"question_id":id})).collect::<Vec<_>>() })).unwrap();
        let request=ExportRequest{source:ExportSource::Basket{basket_id:basket["id"].as_i64().unwrap(),draft:None},format:ExportFormat::Docx,
            teacher, title:None,settings:Some(json!({"answer_layout":"end_compact"}))};
        let input=ws.export_input(&request).unwrap();
        let doc=ExportDocument::from_prepared(&input,&input.questions,"sample",&mut |_|panic!("no pictures")).unwrap();
        let out=print_html(&doc).unwrap();
        if !teacher {
            assert!(doc.answer_appendix.is_empty() && !out.contains("详解乙"));
            continue;
        }
        let tables=doc.answer_appendix.iter().filter_map(|b|if let Block::Table{value}=b{Some(value)}else{None}).collect::<Vec<_>>();
        assert_eq!(tables.len(),if mixed {2}else{1});
        assert_eq!(tables.last().unwrap().columns_mm.len(),3);
        if mixed {
            assert_eq!(input.questions[0]["id"],ids[2]);
            assert!(matches!(doc.answer_appendix[1],Block::FlowBox{height_mm,..} if height_mm>0.));
            assert!(out.contains("详解乙") && out.contains("第 5 题"));
            let word=xml(&doc);
            for heading in ["第 2 题","第 5 题"] {
                let head=&word[..word.find(heading).unwrap()];
                assert!(head.rsplit("<w:p>").next().unwrap().contains("w:keepNext"));
            }
        } else {
            assert!(out.contains("1. ") && out.contains("17."));
            assert!(!out.contains("题号</"));
        }
    }
}

/// Export both editions for the real-browser layout/gesture regression when requested.
#[test]
fn classroom_answers_share_semantic_blocks_and_managed_figure_instances() {
    use math_bank_render::{classroom::{classroom_html, ClassroomAsset, ClassroomDocument}, ExportFonts};
    let svg = r#"<svg viewBox="0 0 150 90" data-print-role="grid"><path d="M5 5L140 80" stroke="black"/></svg>"#;
    let maths = "<math><mrow><mi>A</mi><mo>(</mo><mo>−</mo><mn>1</mn><mo>,</mo><mn>2</mn><mo>)</mo><mo>=</mo><mi>a</mi><mo>−</mo><mi>b</mi><mtext>HL</mtext><mo>∥</mo><mi>l</mi></mrow></math>";
    let conditions = "<p>在两个三角形中，</p><math display='block'><mrow><mo>{</mo><mtable><mtr><mtd><mi>x</mi></mtd></mtr><mtr><mtd><mi>y</mi></mtd></mtr><mtr><mtd><mi>z</mi></mtd></mtr></mtable></mrow></math>";
    let steps = "<p>由等量代换，可得下一步结论.</p>";
    let answers = [format!("<div class='answer-key'><p>B</p></div><p>{maths}</p>"), steps.repeat(8),
        format!("{}{}<p>末段结论</p>{svg}{}",steps.repeat(18),conditions,steps.repeat(2)),
        format!("<p>作出对称点.</p>{svg}<p>连接两点.</p><div class='figure-group'><img src='managed'/></div>")];
    for teacher in [false,true] {
        let questions=answers.iter().enumerate().map(|(i,html)|json!({"id":format!("renamed-{i}"),"label":format!("{}",i+1),"path":[],
            "source":{"id":"test","title":"教学"},"lesson_title":"独立课时","pages":[{"id":format!("origin-{i}"),"html":"<p>作答.</p>"}],"answer_html":html})).collect::<Vec<_>>();
        let doc:ClassroomDocument=serde_json::from_value(json!({"title":"通用版式","filename":"fixture.html","course_id":"answer-test","generator_revision":"test","teacher":teacher,"questions":questions})).unwrap();
        let mut assets=|src:&str|{
            assert_eq!(src,"managed");
            Ok(ClassroomAsset{mime:"image/svg+xml".into(),width:110.,height:140.,
                bytes:br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 110 140"><circle cx="50" cy="60" r="30"/></svg>"#.to_vec()})
        };
        let html=classroom_html(&doc,&ExportFonts::default(),&mut assets).unwrap();
        assert_eq!(html.contains("末段结论"),teacher);
        if teacher { assert!(html.contains("data-auto-min-left") && html.contains("renamed-3-answer-fig-2")); }
        if let Some(dir)=std::env::var_os("MATH_BANK_ANSWER_BROWSER_FIXTURES") {
            std::fs::write(std::path::Path::new(&dir).join(if teacher{"fixture-teacher.html"}else{"fixture-student.html"}),html).unwrap();
        }
    }
}

#[test]
fn print_mode_front_parity_matches_student_edition() {
    use math_bank_core::print_rules::{FigureArea, PrintMetrics};
    use math_bank_render::PrintMode;
    struct SimpleMetrics;
    impl PrintMetrics for SimpleMetrics {
        fn text_width_pt(&self, _text: &str, _font: f64) -> Option<f64> { None }
        fn math_size_pt(&self, _node: &math_bank_core::export_tree::Node, _font: f64) -> Option<(f64, f64)> { None }
        fn image_size_px(&self, _source: &str) -> Option<(f64, f64)> { None }
    }
    let make = |teacher: bool, layout: &str| {
        let qs = vec![
            json!({"id":1,"source_key":"pm-1","question_type":"选择题","pages":[{"html":"<p>选择一</p>"}],"answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'>A</div><div class='answer-solution'><p>选A.</p></div>"}),
            json!({"id":2,"source_key":"pm-2","question_type":"解答题","pages":[{"html":"<p>求证结论.</p>"}],"answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-solution'><p>证明过程.</p></div>"}),
        ];
        let input = ExportInput {
            request: ExportRequest {
                source: ExportSource::Catalog { question_ids: vec![1, 2] },
                format: ExportFormat::Docx,
                teacher,
                title: None,
                settings: None,
            },
            settings: json!({"answer_layout": layout, "space_mode": "auto", "answer_space": 3}),
            title: "模式一致验收".into(),
            filename: "mode.docx".into(),
            questions: qs.clone(),
        };
        let inline_teacher = input.print_mode().inline_teacher();
        let mut prepared = math_bank_core::print_content::prepare_print_questions_for_edition(
            &input.questions,
            &input.settings,
            &SimpleMetrics,
            &mut |_| panic!("no images"),
            FigureArea::default(),
            inline_teacher,
            || false,
            &mut |_, _| {},
        )
        .unwrap();
        math_bank_core::print_rules::short_figure_rows::defer_auto_figure_rows_in(
            &mut prepared.questions,
            &input.questions,
            inline_teacher,
            FigureArea::default(),
        )
        .unwrap();
        ExportDocument::from_prepared(&input, &prepared.questions, "test", &mut |_| panic!("no images")).unwrap()
    };
    let student = make(false, "inline_full");
    let end_compact = make(true, "end_compact");
    let end_full = make(true, "end_full");
    let inline_full = make(true, "inline_full");

    assert_eq!(student.mode, PrintMode::Student);
    assert_eq!(end_compact.mode, PrintMode::EndCompact);
    assert_eq!(end_full.mode, PrintMode::EndFull);
    assert_eq!(inline_full.mode, PrintMode::InlineFull);

    for end_doc in [&end_compact, &end_full] {
        assert!(end_doc.student_front());
        assert_eq!(end_doc.questions.len(), student.questions.len());
        for (a, b) in end_doc.questions.iter().zip(student.questions.iter()) {
            assert_eq!(a.answer_lines, b.answer_lines);
            assert_eq!(a.auto_answer_lines, b.auto_answer_lines);
            assert_eq!(a.tail_policy, b.tail_policy);
            assert!(a.answer.is_none());
        }
        assert_eq!(end_doc.questions[1].answer_lines, 3);
        let html = print_html(end_doc).unwrap();
        let word = xml(end_doc);
        assert!(html.contains("姓名：") && word.contains("姓名："));
        assert!(word.contains("w:pageBreakBefore"));
        assert!(!end_doc.answer_appendix.is_empty());
    }
    assert!(!inline_full.student_front());
    assert_eq!(inline_full.questions[1].answer_lines, 0);
    assert!(matches!(
        inline_full.questions[0].answer.as_ref().unwrap().blocks.first(),
        Some(math_bank_render::Block::AnswerHeading { .. })
    ));
    assert!(!print_html(&inline_full).unwrap().contains("姓名："));
}

#[test]
fn end_compact_pending_tables_banners_adaptive_fills_and_missing_notes() {
    use math_bank_render::Block;
    let wide_math = "<math><mfrac><mrow><mn>1234567890</mn><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><mn>987654321</mn><mi>y</mi><mo>+</mo><mn>11223344</mn></mrow><mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow></mfrac></math>";
    let qs = vec![
        json!({"id":1,"source_key":"ec-1","question_type":"选择题","stem_html":"<p>题1</p>","answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'>B</div><div class='answer-solution'><p>选B.</p></div>"}),
        json!({"id":2,"source_key":"ec-2","question_type":"选择题","stem_html":"<p>题2</p>","answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'>A</div><div class='answer-solution'><p>经计算故选D.</p></div>"}),
        json!({"id":3,"source_key":"ec-3","question_type":"填空题","stem_html":"<p>题3</p>","answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'>5</div><div class='answer-solution'><p>得5.</p></div>"}),
        json!({"id":4,"source_key":"ec-4","question_type":"填空题","stem_html":"<p>题4</p>","answer_html":format!("<p>【AI参考解析（待教师审核）】</p><div class='answer-key'>{wide_math}</div><div class='answer-solution'><p>化简得上式.</p></div>")}),
        json!({"id":5,"source_key":"ec-5","question_type":"填空题","stem_html":"<p>题5</p>","answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'>图见解析</div><div class='answer-solution'><p>作图如下.</p></div>"}),
        json!({"id":6,"source_key":"ec-6","question_type":"解答题","stem_html":"<p>题6</p>","answer_html":""}),
    ];
    let input = ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog { question_ids: vec![1, 2, 3, 4, 5, 6] },
            format: ExportFormat::Docx,
            teacher: true,
            title: None,
            settings: None,
        },
        settings: json!({"answer_layout": "end_compact"}),
        title: "卷尾速查验收".into(),
        filename: "ec.docx".into(),
        questions: qs.clone(),
    };
    let doc = ExportDocument::from_prepared(&input, &qs, "test", &mut |_| panic!("no images")).unwrap();
    let html = print_html(&doc).unwrap();
    let word = xml(&doc);
    for out in [&html, &word] {
        assert_eq!(out.matches("【以下含AI参考解析（待教师审核）】").count(), 1);
        assert!(!out.contains("* 标示项为待审"), "all-pending paper omits mixed-mode asterisk notice");
        assert!(out.contains("经计算故选D"), "conflicting choice must fall back to full answer");
        assert!(out.contains("作图如下"), "visual dependency must fall back to full answer");
        assert!(out.contains("注：第 6 题暂无可用参考答案."));
        assert!(!out.contains("。"), "Chinese period must stay normalized to ASCII dot");
    }
    let tables: Vec<_> = doc.answer_appendix.iter().filter_map(|b| if let Block::Table { value } = b { Some(value) } else { None }).collect();
    assert_eq!(tables.len(), 2, "choice table + fill table");
    assert_eq!(tables[1].columns_mm.len(), 6, "wide MathML fill triggers adaptive 6-unit fill grid");
    assert!(tables[1].rows.iter().flatten().any(|c| c.column_span >= 3));

    let mut s_input = input.clone();
    s_input.request.teacher = false;
    let s_doc = ExportDocument::from_prepared(&s_input, &qs, "test", &mut |_| panic!("no images")).unwrap();
    let s_html = print_html(&s_doc).unwrap();
    assert!(s_doc.answer_appendix.is_empty());
    assert!(!s_html.contains("暂无可用参考答案") && !s_html.contains("待教师审核"));
}

#[test]
fn calc_step_uniform_two_em_indent_and_orphan_keep_next() {
    use math_bank_render::Block;
    let qs = vec![
        json!({
            "id": 1, "source_key": "cs-1", "question_type": "解答题",
            "stem_html": "<p>计算下列各式.</p>",
            "answer_html": "<p>【AI参考解析（待教师审核）】</p><div class='answer-key'>(1) 12；(2) 24；(3) 这是一段超过二十四个字符的较长多问答案摘要用于保持独立行</div><div class='answer-solution'><p>解：原式</p><p class='calc-step'><math><mo>=</mo><mn>3</mn><mo>+</mo><mn>9</mn></math></p><p class='calc-step'><math><mo>=</mo><mn>12</mn></math>.</p></div>"
        }),
        json!({
            "id": 2, "source_key": "cs-2", "question_type": "填空题",
            "stem_html": "<p>简答.</p>",
            "answer_html": "<div class='answer-key'>42</div>"
        }),
    ];
    let input = ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog { question_ids: vec![1, 2] },
            format: ExportFormat::Docx,
            teacher: true,
            title: None,
            settings: None,
        },
        settings: json!({"answer_layout": "inline_full"}),
        title: "推导缩进与防孤立".into(),
        filename: "cs.docx".into(),
        questions: qs.clone(),
    };
    let doc = ExportDocument::from_prepared(&input, &qs, "test", &mut |_| panic!("no images")).unwrap();
    let b1 = &doc.questions[0].answer.as_ref().unwrap().blocks;
    assert!(matches!(b1[0], Block::AnswerHeading { keep_next: true, .. }));
    assert!(matches!(b1[1], Block::AnswerKey { keep_next: true, .. }), "long answer-key followed by solution gets keep_next");
    let calc_steps: Vec<_> = b1.iter().filter(|b| matches!(b, Block::CalcStep { .. })).collect();
    assert_eq!(calc_steps.len(), 2);

    let b2 = &doc.questions[1].answer.as_ref().unwrap().blocks;
    assert_eq!(b2.len(), 1);
    assert!(matches!(b2[0], Block::AnswerHeading { keep_next: false, .. }));

    let html = print_html(&doc).unwrap();
    assert_eq!(html.matches("class=\"calc-step\"").count(), 2);
    assert!(html.contains("margin-inline-start:2em"));
    assert!(html.contains("【参考答案】"));
    assert!(html.contains("42"));

    let word = xml(&doc);
    assert_eq!(word.matches("w:ind w:left=\"420\"").count(), 2, "both pure-math and math+period calc-step lines get 2em indent");
    assert!(word.contains("m:jc m:val=\"left\""), "pure-math calc-step stays left-aligned in OMML");
}

#[test]
fn simple_glyph_answer_svg_capped_while_stroked_geometry_stays_untouched_and_four_figures_balance() {
    let glyph_svg = "<svg xmlns='http://www.w3.org/2000/svg' width='120' height='120' viewBox='0 0 120 120'><path d='M10 10h40v100h-40z' fill='#000'/><path d='M70 10h40v100h-40z' fill='#000'/></svg>";
    let geom_svg = "<svg xmlns='http://www.w3.org/2000/svg' width='180' height='120' viewBox='0 0 180 120'><path d='M10 100L90 15L170 100Z' fill='none' stroke='#000' stroke-width='1.5'/><line x1='90' y1='15' x2='90' y2='100' stroke='#000'/></svg>";
    let qs = vec![
        json!({"id":1,"source_key":"svg-1","question_type":"填空题","stem_html":"<p>镜中数字为____.</p>","answer_html":format!("<div class='answer-key'>如图</div><div class='answer-solution'><p>对称图形如下：</p>{glyph_svg}</div>")}),
        json!({"id":2,"source_key":"svg-2","question_type":"解答题","stem_html":"<p>证明几何结论.</p>","answer_html":format!("<div class='answer-solution'><p>(1) 证略.</p><p>(2) 如图，过点A作高.</p>{geom_svg}</div>")}),
    ];
    let input = ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog { question_ids: vec![1, 2] },
            format: ExportFormat::Docx,
            teacher: true,
            title: None,
            settings: None,
        },
        settings: json!({"answer_layout": "inline_full"}),
        title: "答案图尺度验收".into(),
        filename: "svg.docx".into(),
        questions: qs.clone(),
    };
    let doc = ExportDocument::from_prepared(&input, &qs, "test", &mut |src| {
        use base64::Engine;
        let svg = base64::engine::general_purpose::STANDARD
            .decode(src.strip_prefix("data:image/svg+xml;base64,").unwrap())
            .unwrap();
        math_bank_render::svg_to_print_png(&svg, &[])
    }).unwrap();
    let f1 = figures(&doc.questions[0].answer.as_ref().unwrap().blocks);
    assert_eq!(f1.len(), 1);
    assert!(f1[0].width_mm <= 24.01 && f1[0].height_mm <= 16.01, "simple glyph must cap <= 24x16mm, got {:?}", (f1[0].width_mm, f1[0].height_mm));
    let f2 = figures(&doc.questions[1].answer.as_ref().unwrap().blocks);
    assert_eq!(f2.len(), 1);
    let expected_geom = math_bank_core::print_rules::figure_size::resolve_print_size_in((180., 120.), "解答题", "diagram", None, None, None, 175.).unwrap();
    assert!((f2[0].width_mm - expected_geom.0).abs() < 0.05 && (f2[0].height_mm - expected_geom.1).abs() < 0.05, "stroked geometry must stay untouched");

    let sizes = [(52., 34.), (52., 34.), (52., 34.), (52., 34.)];
    let rows = math_bank_core::print_rules::figure_size::spread_figure_rows_mm(&sizes, &[1, 1, 1, 1], 175.0).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].len(), 2);
    assert_eq!(rows[1].len(), 2);
}

#[test]
fn multi_paragraph_short_fill_keys_normalize_for_compact_table_and_heading_merge() {
    use math_bank_render::Block;
    let frac_key = "<div class='answer-key'><p><math><mo>−</mo><mfrac><mrow><mn>8</mn><msup><mi>c</mi><mn>3</mn></msup></mrow><mrow><mn>3</mn><msup><mi>a</mi><mn>3</mn></msup><msup><mi>b</mi><mn>4</mn></msup></mrow></mfrac></math>；</p><p><math><mi>a</mi><mo>(</mo><mi>a</mi><mo>−</mo><mn>2</mn><mo>)</mo></math></p></div>";
    let qs = vec![
        json!({"id":1,"source_key":"mp-1","question_type":"填空题","stem_html":"<p>填空1</p>","answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'><p>完全重合；</p><p>轴对称图形；</p><p>对称轴；</p><p>对称点</p></div><div class='answer-solution'><p>解：略.</p></div>"}),
        json!({"id":2,"source_key":"mp-2","question_type":"填空题","stem_html":"<p>填空2</p>","answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'><p>中点</p><p>垂直于</p></div><div class='answer-solution'><p>解：略.</p></div>"}),
        json!({"id":3,"source_key":"mp-3","question_type":"填空题","stem_html":"<p>填空3</p>","answer_html":format!("<p>【AI参考解析（待教师审核）】</p>{frac_key}<div class='answer-solution'><p>解：略.</p></div>")}),
        json!({"id":4,"source_key":"mp-4","question_type":"填空题","stem_html":"<p>填空4</p>","answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'><p>(1) 5；</p><p>(2) 8</p></div><div class='answer-solution'><p>解：分两问.</p></div>"}),
        json!({"id":5,"source_key":"mp-5","question_type":"填空题","stem_html":"<p>填空5</p>","answer_html":"<p>【AI参考解析（待教师审核）】</p><div class='answer-key'><p>成立.</p><p>理由如下</p></div><div class='answer-solution'><p>解：完整句不合并.</p></div>"}),
    ];
    // 1) end_compact: Q1, Q2, Q3 go into fill quick-ref table (preserving MathML <mfrac>/<msup> and no "；；");
    //    Q4 (numbered subquestions) and Q5 (sentence period) stay in full section reversibly.
    let compact_input = ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog { question_ids: vec![1, 2, 3, 4, 5] },
            format: ExportFormat::Docx,
            teacher: true,
            title: None,
            settings: None,
        },
        settings: json!({"answer_layout": "end_compact"}),
        title: "多段填空速查".into(),
        filename: "mp.docx".into(),
        questions: qs.clone(),
    };
    let doc = ExportDocument::from_prepared(&compact_input, &qs, "test", &mut |_| panic!("no images")).unwrap();
    let html = print_html(&doc).unwrap();
    let word = xml(&doc);
    let tables: Vec<_> = doc.answer_appendix.iter().filter_map(|b| if let Block::Table { value } = b { Some(value) } else { None }).collect();
    assert_eq!(tables.len(), 1, "Q1..Q3 must enter single fill quick-ref table");
    assert!(html.contains("完全重合；轴对称图形；对称轴；对称点"));
    assert!(html.contains("中点；垂直于"), "missing separator inserts single Chinese semicolon");
    assert!(!html.contains("；；"), "must never duplicate semicolon");
    assert!(html.contains("<mfrac>") && html.contains("<msup>"), "MathML AST preserved intact");
    assert!(word.contains("m:f") && word.contains("m:sSup"), "DOCX OMML preserved intact");
    assert!(html.contains("解：分两问.") && html.contains("解：完整句不合并."), "Q4 and Q5 fall back cleanly to full section");

    // 2) inline_full: Q1 & Q2 merge onto heading line cleanly while Q4 stays multi-line AnswerKey.
    let mut inline_input = compact_input.clone();
    inline_input.settings = json!({"answer_layout": "inline_full"});
    let idoc = ExportDocument::from_prepared(&inline_input, &qs, "test", &mut |_| panic!("no images")).unwrap();
    let ihtml = print_html(&idoc).unwrap();
    assert!(ihtml.contains("中点；垂直于"));
    assert!(!matches!(idoc.questions[0].answer.as_ref().unwrap().blocks.get(1), Some(Block::AnswerKey { .. })), "Q1 short multi-p key merged onto heading");
    assert!(matches!(idoc.questions[3].answer.as_ref().unwrap().blocks.get(1), Some(Block::AnswerKey { .. })), "Q4 numbered multi-p key kept separate");
}

#[test]
fn inline_full_places_eligible_short_single_figure_right_with_conservative_guards() {
    use math_bank_core::print_rules::{FigureArea, PrintMetrics};
    use math_bank_render::{Block, LayoutEngine, TableRole};
    struct FixedMetrics;
    impl PrintMetrics for FixedMetrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Some(text.chars().map(|c| if c.is_ascii() { 0.52 } else { 1.0 }).sum::<f64>() * font)
        }
        fn text_height_pt(&self, _text: &str, font: f64) -> Option<f64> { Some(font * 1.52) }
        fn math_size_pt(&self, _node: &math_bank_core::export_tree::Node, font: f64) -> Option<(f64, f64)> {
            Some((font * 2.0, font * 1.15))
        }
        fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
            if source.contains("tall") { Some((100.0, 180.0)) } else { Some((140.0, 90.0)) }
        }
    }
    let png_bytes = |w: u32, h: u32| {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(&vec![255u8; (w * h * 3) as usize]).unwrap();
        drop(writer);
        out
    };
    let wide_png = png_bytes(140, 90);
    let tall_png = png_bytes(100, 180);
    let make = |teacher: bool, layout: &str| {
        let qs = vec![
            // Q1: eligible short choice with normal diagram -> placed right in inline_full
            json!({
                "id": 1, "source_key": "if-1", "question_type": "选择题",
                "pages": [{"html": "<p>如图，在等腰三角形中，已知两边相等且高线垂直于底边，若底角为40度，则顶角的一半为（　　）</p><div class=\"options\"><p>A.1</p><p>B.2</p><p>C.3</p><p>D.4</p></div><div class=\"figure-group\"><img src=\"/assets/normal.png\"/></div>"}],
                "answer_html": "<div class='answer-key'>C</div><div class='answer-solution'><p>解：故选C.</p></div>"
            }),
            // Q2: tall portrait diagram exceeding 2-line overhang -> stays below
            json!({
                "id": 2, "source_key": "if-2", "question_type": "填空题",
                "pages": [{"html": "<p>如图，值为<span class=\"blank\"></span>.</p><div class=\"figure-group\"><img src=\"/assets/tall.png\"/></div>"}],
                "answer_html": "<div class='answer-key'>5</div><div class='answer-solution'><p>解：得5.</p></div>"
            }),
            // Q3: composite panel_grid diagram -> excluded from inline_full right placement
            json!({
                "id": 3, "source_key": "if-3", "question_type": "填空题",
                "print_layout": {"figures": [{"panel_grid": {"rows": 1, "columns": 2}}]},
                "pages": [{"html": "<p>如图，复合图求值<span class=\"blank\"></span>.</p><div class=\"figure-group\" data-print-panel-rows=\"1\" data-print-panel-columns=\"2\"><img src=\"/assets/normal.png\"/></div>"}],
                "answer_html": "<div class='answer-key'>6</div><div class='answer-solution'><p>解：得6.</p></div>"
            }),
        ];
        let input = ExportInput {
            request: ExportRequest {
                source: ExportSource::Catalog { question_ids: vec![1, 2, 3] },
                format: ExportFormat::Docx,
                teacher,
                title: None,
                settings: None,
            },
            settings: json!({"answer_layout": layout, "space_mode": "auto", "answer_space": 3}),
            title: "题下详析短图验收".into(),
            filename: "if.docx".into(),
            questions: qs.clone(),
        };
        let inline_teacher = input.print_mode().inline_teacher();
        let mut prepared = math_bank_core::print_content::prepare_print_questions_for_edition(
            &input.questions,
            &input.settings,
            &FixedMetrics,
            &mut |src| Ok(if src.contains("tall") { tall_png.clone() } else { wide_png.clone() }),
            FigureArea::default(),
            inline_teacher,
            || false,
            &mut |_, _| {},
        ).unwrap();
        math_bank_core::print_rules::short_figure_rows::defer_auto_figure_rows_in(
            &mut prepared.questions,
            &input.questions,
            inline_teacher,
            FigureArea::default(),
        ).unwrap();
        let mut doc = ExportDocument::from_prepared_with_measurements(
            &input,
            &prepared.questions,
            "test",
            math_bank_render::PrintLayoutSpec::standard_a4(),
            &mut |src| Ok(if src.contains("tall") { tall_png.clone().into() } else { wide_png.clone().into() }),
            Some(&FixedMetrics),
            &mut |_, _| {},
        ).unwrap();
        LayoutEngine::default().layout(&mut doc, &FixedMetrics, None, true, &mut |_| {}).unwrap();
        doc
    };

    let inline_doc = make(true, "inline_full");
    assert!(inline_doc.auto_figures.is_empty(), "inline_full never enables cross-question auto_figures");
    assert!(
        inline_doc.questions[0].blocks.iter().any(|b| matches!(b, Block::Table { value } if value.role == TableRole::Layout)),
        "eligible Q1 choice must place single figure on the right"
    );
    assert!(
        !inline_doc.questions[1].blocks.iter().any(|b| matches!(b, Block::Table { value } if value.role == TableRole::Layout)),
        "tall-overhang Q2 must remain below"
    );
    assert!(
        !inline_doc.questions[2].blocks.iter().any(|b| matches!(b, Block::Table { value } if value.role == TableRole::Layout)),
        "panel_grid composite Q3 must remain excluded"
    );

    let student_doc = make(false, "inline_full");
    assert!(student_doc.inline_short_single_figures.is_empty());
    let end_doc = make(true, "end_compact");
    assert!(end_doc.inline_short_single_figures.is_empty());
}

#[test]
fn calc_step_vertical_equals_alignment_skips_conditions_falls_back_safely_and_is_identity_invariant() {
    use math_bank_core::print_rules::PrintMetrics;
    use math_bank_render::{Block, LayoutEngine};
    struct SimpleMetrics;
    impl PrintMetrics for SimpleMetrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Some(text.chars().map(|c| if c.is_ascii() { 0.52 } else { 1.0 }).sum::<f64>() * font)
        }
        fn text_height_pt(&self, _text: &str, font: f64) -> Option<f64> {
            Some(font * 1.4)
        }
        fn math_size_pt(&self, node: &math_bank_core::export_tree::Node, font: f64) -> Option<(f64, f64)> {
            let n = node.text().chars().count().max(1) as f64;
            Some((n * font * 0.62, font * 1.15))
        }
        fn image_size_px(&self, _source: &str) -> Option<(f64, f64)> {
            None
        }
    }
    let build = |prefix: &str| {
        let qs = vec![
            json!({
                "id": 101,
                "source_key": format!("{prefix}-1"),
                "question_type": "解答题",
                "stem_html": "<p>分解因式.</p>",
                "answer_html": "<div class='answer-solution'><p>解：（1）原式<math xmlns='http://www.w3.org/1998/Math/MathML'><mo>=</mo><mi>b</mi><mo>(</mo><msup><mi>a</mi><mn>2</mn></msup><mo>−</mo><mn>9</mn><mo>)</mo></math></p><p class='calc-step'><math xmlns='http://www.w3.org/1998/Math/MathML'><mo>=</mo><mi>b</mi><mo>(</mo><mi>a</mi><mo>+</mo><mn>3</mn><mo>)</mo><mo>(</mo><mi>a</mi><mo>−</mo><mn>3</mn><mo>)</mo></math>.</p><p>当 <math xmlns='http://www.w3.org/1998/Math/MathML'><mi>a</mi><mo>=</mo><mn>2</mn></math> 时，原式<math xmlns='http://www.w3.org/1998/Math/MathML'><mo>=</mo><mn>4</mn><mo>+</mo><mn>1</mn></math></p><p class='calc-step'><math xmlns='http://www.w3.org/1998/Math/MathML'><mo>=</mo><mn>5</mn></math>.</p><p class='calc-step'><math xmlns='http://www.w3.org/1998/Math/MathML'><mo>≈</mo><mn>5.0</mn></math>.</p><p>这是一段非常非常非常非常非常非常长的前置说明文字使得等号位置超过可用宽度百分之三十五，原式<math xmlns='http://www.w3.org/1998/Math/MathML'><mo>=</mo><mn>1</mn></math></p><p class='calc-step'><math xmlns='http://www.w3.org/1998/Math/MathML'><mo>=</mo><mn>1</mn></math>.</p></div>"
            }),
        ];
        let input = ExportInput {
            request: ExportRequest {
                source: ExportSource::Catalog { question_ids: vec![101] },
                format: ExportFormat::Docx,
                teacher: true,
                title: None,
                settings: None,
            },
            settings: json!({"answer_layout": "inline_full"}),
            title: "递等式等号对齐验收".into(),
            filename: "calc.docx".into(),
            questions: qs.clone(),
        };
        let mut doc = ExportDocument::from_prepared(&input, &qs, "test", &mut |_| panic!("no images")).unwrap();
        LayoutEngine::default().layout(&mut doc, &SimpleMetrics, None, true, &mut |_| {}).unwrap();
        doc
    };

    let doc_a = build("alpha");
    let doc_b = build("beta");
    let steps = |d: &ExportDocument| -> Vec<Option<f64>> {
        d.questions[0]
            .answer
            .as_ref()
            .unwrap()
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::CalcStep { indent_mm, .. } => *indent_mm,
                _ => None,
            })
            .map(Some)
            .collect()
    };
    let raw_steps = |d: &ExportDocument| -> Vec<Option<f64>> {
        d.questions[0]
            .answer
            .as_ref()
            .unwrap()
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::CalcStep { indent_mm, .. } => Some(*indent_mm),
                _ => None,
            })
            .collect()
    };
    let s_a = raw_steps(&doc_a);
    let s_b = raw_steps(&doc_b);
    assert_eq!(s_a.len(), 4);
    assert_eq!(s_a, s_b, "CalcStep equals alignment must be identity-invariant");
    let _ = steps(&doc_a);
    let d1 = s_a[0].expect("解：（1）原式= chain must compute aligned indent_mm");
    let d2 = s_a[1].expect("当 a=2 时，原式= chain must align to 原式= skipping condition a=2");
    assert!(d1 > 10.0 && d1 < 35.0, "expected aligned indent > 2em for 解：（1）原式=, got {d1}");
    assert!(d2 > d1 + 5.0, "expected condition-skipped 原式= indent ({d2}) strictly > plain anchor ({d1})");
    assert!(s_a[2].is_none(), "≈ step must fall back to default 2em");
    assert!(s_a[3].is_none(), "> 0.35W ultra-long anchor must fall back to default 2em");

    let html = print_html(&doc_a).unwrap();
    let word = xml(&doc_a);
    assert!(html.contains(&format!("margin-inline-start:{d1:.2}mm")));
    assert!(html.contains(&format!("margin-inline-start:{d2:.2}mm")));
    assert!(word.contains("m:jc m:val=\"left\""), "sole formula + period CalcStep must stay flush-left in OMML");
}

#[test]
fn compact_choice_width_fill_colspan_missing_gap_standalone_key_and_formula_punct_protection() {
    use math_bank_render::Block;
    let long_expr = "<math xmlns='http://www.w3.org/1998/Math/MathML'><mrow><mo>=</mo><msup><mrow><mo>(</mo><mo>−</mo><mfrac><mn>1</mn><mn>2</mn></mfrac><mo>)</mo></mrow><mn>6</mn></msup><mo>+</mo><msup><mn>2</mn><mn>6</mn></msup><mo>+</mo><mn>1</mn><mo>+</mo><mn>2</mn><mo>+</mo><mn>3</mn><mo>−</mo><mn>1</mn></mrow></math>.";
    let qs = vec![
        json!({"id":1,"source_key":"s-1","question_type":"选择题","stem_html":"<p>选1</p>","answer_html":"<div class='answer-key'><p>A</p></div><div class='answer-solution'><p>故选A.</p></div>"}),
        json!({"id":2,"source_key":"s-2","question_type":"选择题","stem_html":"<p>选2</p>","answer_html":"<div class='answer-key'><p>B</p></div><div class='answer-solution'><p>故选B.</p></div>"}),
        json!({"id":3,"source_key":"s-3","question_type":"选择题","stem_html":"<p>选3</p>","answer_html":"<div class='answer-key'><p>C</p></div><div class='answer-solution'><p>故选C.</p></div>"}),
        json!({"id":4,"source_key":"s-4","question_type":"填空题","stem_html":"<p>填1</p>","answer_html":"<div class='answer-key'><p>1</p></div><div class='answer-solution'><p>得1.</p></div>"}),
        json!({"id":5,"source_key":"s-5","question_type":"填空题","stem_html":"<p>填2</p>","answer_html":"<div class='answer-key'><p>2</p></div><div class='answer-solution'><p>得2.</p></div>"}),
        json!({"id":6,"source_key":"s-6","question_type":"填空题","stem_html":"<p>填3</p>","answer_html":"<div class='answer-key'><p>3</p></div><div class='answer-solution'><p>得3.</p></div>"}),
        json!({"id":7,"source_key":"s-7","question_type":"填空题","stem_html":"<p>填4</p>","answer_html":"<div class='answer-key'><p>4</p></div><div class='answer-solution'><p>得4.</p></div>"}),
        json!({"id":8,"source_key":"s-8","question_type":"填空题","stem_html":"<p>缺答</p>","answer_html":""}),
    ];
    let input = ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog { question_ids: vec![1, 2, 3, 4, 5, 6, 7, 8] },
            format: ExportFormat::Docx,
            teacher: true,
            title: None,
            settings: None,
        },
        settings: json!({"answer_layout": "end_compact"}),
        title: "速查与标点验收".into(),
        filename: "compact.docx".into(),
        questions: qs.clone(),
    };
    let doc = ExportDocument::from_prepared(&input, &qs, "test", &mut |_| panic!("no images")).unwrap();
    let tables: Vec<_> = doc.answer_appendix.iter().filter_map(|b| if let Block::Table { value } = b { Some(value) } else { None }).collect();
    assert_eq!(tables.len(), 2);
    let choice_total_w: f64 = tables[0].columns_mm.iter().sum();
    assert!(choice_total_w < 80.0, "3-choice quick-ref table should use compact natural width, got {choice_total_w}");
    assert_eq!(tables[1].rows.len(), 2);
    assert_eq!(tables[1].rows[1].len(), 1, "4th fill must expand colspan without empty trailing cells");
    assert_eq!(tables[1].rows[1][0].column_span, 3);
    assert!(
        matches!(doc.answer_appendix.last(), Some(Block::FlowBox { gap_before_mm, .. }) if (*gap_before_mm - 2.0).abs() < 1e-6),
        "appendix-missing immediately after quick-ref table must have 2 mm gap_before_mm"
    );

    // Inline standalone AnswerKey + long formula punctuation & unary script base protection
    let qs2 = vec![
        json!({
            "id": 9,
            "source_key": "s-9",
            "question_type": "填空题",
            "stem_html": "<p>计算.</p>",
            "answer_html": format!("<p>【AI参考解析（待教师审核）】</p><div class='answer-key'><p>(1) 12；(2) 24；(3) 这是一段超过二十四个字符的独立多问填空答案</p></div><div class='answer-solution'><p>解：原式</p><p class='calc-step'>{long_expr}</p></div>")
        }),
    ];
    let input2 = ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog { question_ids: vec![9] },
            format: ExportFormat::Docx,
            teacher: true,
            title: None,
            settings: None,
        },
        settings: json!({"answer_layout": "inline_full"}),
        title: "独立答案与长公式保护".into(),
        filename: "inline.docx".into(),
        questions: qs2.clone(),
    };
    let doc2 = ExportDocument::from_prepared(&input2, &qs2, "test", &mut |_| panic!("no images")).unwrap();
    let key_block = doc2.questions[0].answer.as_ref().unwrap().blocks.iter().find_map(|b| match b {
        Block::AnswerKey { content, .. } => Some(content),
        _ => None,
    }).expect("standalone AnswerKey block");
    assert!(matches!(key_block.first(), Some(math_bank_render::Inline::StyledText { text, formatting }) if text == "答案：" && formatting.bold));
    assert!(key_block.iter().skip(1).any(|i| matches!(i, math_bank_render::Inline::StyledText { formatting, .. } if !formatting.bold) || matches!(i, math_bank_render::Inline::Text { .. })), "standalone AnswerKey body must stay normal weight");

    let html2 = print_html(&doc2).unwrap();
    let word2 = xml(&doc2);
    assert!(html2.contains("<mtext mathvariant=\"normal\">.</mtext></mrow>"), "trailing period must bind to final math atom inside MathML: {html2}");
    assert!(!html2.contains("</math><span>.</span>"), "trailing period must not remain detached after </math>");
    assert!(!html2.contains("white-space:nowrap\"><math"), "must not wrap entire long formula in nowrap");
    assert!(word2.matches("<m:noBreak m:val=\"1\"/>").count() >= 2, "DOCX OMML must protect both compact (-1/2)^6 base and trailing period via m:box/m:noBreak");
}

#[test]
fn knowledge_card_binds_to_paper_without_question_number_or_missing_answer() {
    let qs = vec![
        json!({
            "id": 101,
            "source_key": "k-fill",
            "question_type": "填空题",
            "stem_html": "<p>计算 <math><mn>1</mn><mo>+</mo><mn>1</mn></math>=____.</p>",
            "answer_html": "<div class='answer-key'><p>2</p></div><div class='answer-solution'><p>解：得 2.</p></div>"
        }),
        json!({
            "id": 102,
            "source_key": "k-card",
            "question_type": "待判断",
            "stem_html": "<p>平方差公式的特征：（1）两项相同，两项相反.</p>"
        }),
        json!({
            "id": 103,
            "source_key": "k-choice",
            "question_type": "选择题",
            "stem_html": "<p>下列正确的是（ ）.</p><p>A.1 B.2</p>",
            "answer_html": "<div class='answer-key'><p>A</p></div><div class='answer-solution'><p>解：选 A.</p><p>故选 A.</p></div>"
        }),
    ];
    let input = ExportInput {
        request: ExportRequest {
            source: ExportSource::Catalog { question_ids: vec![101, 102, 103] },
            format: ExportFormat::Docx,
            teacher: true,
            title: None,
            settings: None,
        },
        settings: json!({"answer_layout": "end_full"}),
        title: "知识卡片绑定不计题号测试".into(),
        filename: "card.docx".into(),
        questions: qs.clone(),
    };
    let doc = ExportDocument::from_prepared(&input, &qs, "test", &mut |_| panic!("no images")).unwrap();
    assert_eq!(doc.questions[0].display_number, Some(1));
    assert_eq!(doc.questions[1].display_number, None);
    assert!(doc.questions[1].number_embedded, "knowledge card must not prepend a question number");
    assert_eq!(doc.questions[2].display_number, Some(2), "real question after knowledge card must be numbered 2, not 3");

    let html = print_html(&doc).unwrap();
    assert!(html.contains("平方差公式的特征"), "knowledge card stays bound in the paper");
    assert!(html.contains("1. "), "first real question numbered 1");
    assert!(html.contains("2. "), "second real question numbered 2");
    assert!(!html.contains("3. "), "knowledge card must not shift question numbers to 3");
    assert!(html.contains("第 1 题") && html.contains("第 2 题") && !html.contains("第 3 题"), "appendix numbers real questions only: {html}");
    assert!(!html.contains("暂缺参考答案"), "knowledge card must not trigger missing-answer notice");
}

#[test]
fn basket_scored_and_unscored_docx_follow_section_score_rules() {
    use math_bank_core::{Workspace, WorkspaceConfig};
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(dir.path().join("basket_scores")).unwrap()).unwrap();
    let specs = [
        ("c1", "选择题", Some(3.0), "<p>下列分解因式正确的是（　　）.</p><div class='options'><span>A. 甲</span><span>B. 乙</span><span>C. 丙</span><span>D. 丁</span></div>"),
        ("c2", "选择题", None, "<p>若分式有意义，则字母的取值范围是（　　）.</p><div class='options'><span>A. 甲</span><span>B. 乙</span><span>C. 丙</span><span>D. 丁</span></div>"),
        ("f1", "填空题", Some(3.0), "<p>已知关于分式方程的解为负数，则参数取值范围是________.</p>"),
        ("f2", "填空题", None, "<p>分解因式的结果是________.</p>"),
        ("s1", "解答题", Some(6.0), "<p>先化简，再求值.</p>"),
        ("s2", "解答题", Some(8.0), "<p>证明两个三角形全等并求线段长度.</p>"),
    ];
    let mut ids = Vec::new();
    for (i, (key, kind, src_score, html)) in specs.iter().enumerate() {
        let mut q = json!({
            "source_key": format!("bs-{key}"),
            "number": (i + 1).to_string(),
            "question_type": kind,
            "stem_html": html,
        });
        if let Some(sc) = src_score {
            q["score"] = json!(sc);
        }
        let saved = ws.question_insert(q).unwrap();
        ids.push(saved["id"].as_i64().unwrap());
    }
    let items = json!([
        {"question_id": ids[0], "score": 3, "score_source": "manual", "answer_space": 0},
        {"question_id": ids[1], "score": 3, "score_source": "manual", "answer_space": 0},
        {"question_id": ids[2], "score": 4, "score_source": "manual", "answer_space": 0},
        {"question_id": ids[3], "score": 4, "score_source": "manual", "answer_space": 0},
        {"question_id": ids[4], "score": 6, "score_source": "manual", "answer_space": 3},
        {"question_id": ids[5], "score": 8, "score_source": "manual", "answer_space": 3}
    ]);
    let basket = ws
        .basket_create(&json!({
            "name": "分值测试卷",
            "question_ids": ids,
            "items": items,
            "settings": {"include_scores": true, "answer_space": 3, "space_mode": "auto"}
        }))
        .unwrap();
    let bid = basket["id"].as_i64().unwrap();

    // 1. Scored export (include_scores = true)
    let scored_req = ExportRequest {
        source: ExportSource::Basket { basket_id: bid, draft: None },
        format: ExportFormat::Docx,
        teacher: false,
        title: None,
        settings: None,
    };
    let scored_in = ws.export_input(&scored_req).unwrap();
    let scored_doc =
        ExportDocument::from_prepared(&scored_in, &scored_in.questions, "test", &mut |_| panic!("no img"))
            .unwrap();
    let scored_xml = xml(&scored_doc);
    assert!(scored_xml.contains("一、选择题（每题3分，共6分）"));
    assert!(scored_xml.contains("二、填空题（每题4分，共8分）"));
    assert!(scored_xml.contains("三、解答题（共14分）"));
    assert!(!scored_xml.contains("（3分）"), "uniform choice score must stay in section heading only");
    assert!(!scored_xml.contains("（4分）"), "uniform fill score must stay in section heading only");
    assert!(scored_xml.contains("5. （6分）") && scored_xml.contains("6. （8分）"), "solution questions must print per-item marks");

    // 2. Unscored export (include_scores = false)
    let unscored_req = ExportRequest {
        source: ExportSource::Basket { basket_id: bid, draft: None },
        format: ExportFormat::Docx,
        teacher: false,
        title: None,
        settings: Some(json!({"include_scores": false})),
    };
    let unscored_in = ws.export_input(&unscored_req).unwrap();
    let unscored_doc =
        ExportDocument::from_prepared(&unscored_in, &unscored_in.questions, "test", &mut |_| panic!("no img"))
            .unwrap();
    let unscored_xml = xml(&unscored_doc);
    assert!(unscored_xml.contains("一、选择题") && !unscored_xml.contains("每题3分"));
    assert!(unscored_xml.contains("二、填空题") && !unscored_xml.contains("每题4分"));
    assert!(unscored_xml.contains("三、解答题") && !unscored_xml.contains("共14分"));
    assert!(!unscored_xml.contains("（6分）") && !unscored_xml.contains("（8分）"));

    if let Some(out_dir) = std::env::var_os("MATH_BANK_BASKET_SCORE_DOCX_DIR") {
        let out_path = std::path::Path::new(&out_dir);
        std::fs::create_dir_all(out_path).unwrap();
        std::fs::write(out_path.join("basket_scored.docx"), docx_bytes(&scored_doc).unwrap()).unwrap();
        std::fs::write(out_path.join("basket_unscored.docx"), docx_bytes(&unscored_doc).unwrap()).unwrap();
    }
}
