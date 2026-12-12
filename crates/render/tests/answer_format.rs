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
            assert_eq!(out.matches("【AI参考解析（待教师审核）】").count(), 1);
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
