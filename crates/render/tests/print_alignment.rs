use math_bank_core::export_input::{ExportFormat,ExportInput,ExportRequest,ExportSource};
use math_bank_render::{Block,ExportDocument,TableRole};
use serde_json::json;
use std::io::{Cursor,Read};

fn input(html:String,kind:&str)->ExportInput{
    ExportInput{request:ExportRequest{source:ExportSource::Catalog{question_ids:vec![51]},format:ExportFormat::Docx,teacher:false,title:None,settings:None},title:"Independent alignment test".into(),filename:"alignment.docx".into(),settings:json!({"space_mode":"manual","answer_space":2}),questions:vec![json!({"id":51,"source_key":"alignment:original","number":"51","question_type":kind,"pages":[{"html":html}],"answer_space":2})]}
}
fn png(width:u32,height:u32)->Vec<u8>{
    let mut bytes=Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(width,height,image::Rgba([25,25,25,255]))).write_to(&mut bytes,image::ImageFormat::Png).unwrap();bytes.into_inner()
}
fn xml(document:&ExportDocument)->String{
    let mut zip=zip::ZipArchive::new(Cursor::new(math_bank_render::docx_bytes(document).unwrap())).unwrap();
    let mut text=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut text).unwrap();text
}
#[test]
fn word_default_style_uses_measured_cjk_letter_and_digit_spacing() {
    let input = input("<p>点A在边BC上，AB=12厘米。</p>".into(), "填空题");
    let document = ExportDocument::from_prepared(&input, &input.questions, "spacing-test", &mut |_| unreachable!()).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(math_bank_render::docx_bytes(&document).unwrap())).unwrap();
    let mut styles = String::new();
    zip.by_name("word/styles.xml").unwrap().read_to_string(&mut styles).unwrap();
    let normal = styles.split("w:styleId=\"Normal\"").nth(1).unwrap().split("</w:style>").next().unwrap();
    assert!(normal.contains("<w:autoSpaceDE w:val=\"0\"/>"));
    assert!(normal.contains("<w:autoSpaceDN w:val=\"0\"/>"));
}
#[test]
fn single_short_question_picture_keeps_a_centered_row_and_explicit_alignment() {
    fn figure_table(blocks:&[Block])->Option<&math_bank_render::Table>{
        for block in blocks {if let Block::Table{value}=block{
            if value.role==TableRole::Figures{return Some(value);}
            for cell in value.rows.iter().flatten(){if let Some(found)=figure_table(&cell.content){return Some(found);}}
        }}None
    }
    fn collect(blocks:&[Block],out:&mut Vec<(f64,f64,Vec<u8>)>){for block in blocks{match block{
        Block::Figure{value}=>out.push((value.width_mm,value.height_mm,value.png.to_vec())),
        Block::Table{value}=>for cell in value.rows.iter().flatten(){collect(&cell.content,out)},
        _=>{}
    }}}
    let picture=png(300,90);
    for kind in ["选择题","填空题","解答题"] {for align in [None,Some("left"),Some("right")] {for identity in ["source","renamed"] {for wrapped in [false,true] {
        let attr=align.map_or(String::new(),|a|format!(" data-print-align=\"{a}\""));
        let group=format!("<div class=\"figure-group\"{} data-print-width-mm=\"102\"><img src=\"/assets/{identity}\" data-print-width-mm=\"102\"><p class=\"figure-caption\">图①②③</p></div>",if wrapped{""}else{&attr});
        let html=format!("<p>Complete the argument.</p>{}",if wrapped{format!("<div class=\"print-figure-line\"{attr}>{group}</div>")}else{group});
        let input=input(html,kind);let before=input.questions.clone();
        let document=ExportDocument::from_prepared(&input,&input.questions,"alignment-test",&mut |_|Ok(picture.clone())).unwrap();
        let table=figure_table(&document.questions[0].blocks).unwrap();
        let expected=if kind!="解答题"&&align.is_none(){175.}else{102.};
        assert_eq!(table.columns_mm.iter().sum::<f64>(),expected);
        let mut sizes=vec![];collect(&document.questions[0].blocks,&mut sizes);assert_eq!(sizes.len(),1);
        assert_eq!(sizes[0].0,102.);assert!((sizes[0].1-30.6).abs()<1e-6);assert_eq!(sizes[0].2,picture);
        let xml=xml(&document);assert!(xml.contains("<w:jc w:val=\"center\"/>"));
        assert!(math_bank_render::print_html(&document).unwrap().contains(&format!("class=\"print-table table-figures\" style=\"width:{expected}mm\"")));
        assert_eq!(input.questions,before);
    }}}}
    for class in ["source-panel","option-figure","anchored-figure"]{
        let source=input(format!("<p>Keep the declared relationship.</p><div class=\"figure-group {class}\" data-print-width-mm=\"102\"><img src=\"/assets/protected\" data-print-width-mm=\"102\"><p class=\"figure-caption\">图</p></div>"),"选择题");
        let document=ExportDocument::from_prepared(&source,&source.questions,"alignment-test",&mut |_|Ok(picture.clone())).unwrap();
        assert_eq!(figure_table(&document.questions[0].blocks).unwrap().columns_mm,vec![102.]);
    }
}
#[test]
fn graphic_options_share_centered_picture_areas_without_changing_sizes_or_labels(){
    let pictures=[png(200,100),png(200,150),png(150,200),png(200,200)];
    let widths=[34.,34.,25.5,34.];let heights=[17.,25.5,34.,34.];
    for columns in [4,2]{for identity in ["original","renamed"]{
        let cells=(0..4).map(|i|format!("<div class=\"figure-group option-figure\" data-print-width-mm=\"{}\"><img src=\"/assets/{identity}-{i}\" data-print-width-mm=\"{}\" data-print-role=\"option\"><p class=\"figure-caption\">{}</p></div>",widths[i],widths[i],char::from(b'A'+i as u8))).collect::<String>();
        let mut input=input(format!("<p>Choose the diagram.</p><div class=\"options graphic-options\" data-print-columns=\"{columns}\">{cells}</div>"),"选择题");
        input.questions[0]["source_key"]=format!("alignment:{identity}").into();
        let before=input.questions.clone();
        let document=ExportDocument::from_prepared(&input,&input.questions,"alignment-test",&mut |source|Ok(pictures[source.chars().last().unwrap().to_digit(10).unwrap()as usize].clone())).unwrap();
        let table=document.questions[0].blocks.iter().find_map(|b|if let Block::Table{value}=b{Some(value)}else{None}).unwrap();
        assert_eq!(table.role,TableRole::Options,"Picture options retain their relation to the prompt");
        assert_eq!(table.columns_mm,vec![175./columns as f64;columns]);
        let figures=table.rows.iter().flatten().flat_map(|cell|&cell.content).filter_map(|b|if let Block::Figure{value}=b{Some(value)}else{None}).collect::<Vec<_>>();
        assert_eq!(figures.len(),4);
        for (i,figure) in figures.iter().enumerate(){assert_eq!(figure.width_mm,widths[i]);assert_eq!(figure.height_mm,heights[i]);assert_eq!(figure.png,pictures[i]);}
        let html=math_bank_render::print_html(&document).unwrap();
        assert!(html.contains("table-figures table-picture-options"));
        assert_eq!(html.matches("class=\"row-figure\"").count(),4);
        if columns==2{assert_eq!(html.matches("style=\"height:25.5mm\"").count(),2);}
        let xml=xml(&document);assert_eq!(xml.matches("<w:tbl>").count(),1);assert_eq!(xml.matches("<w:tr>").count(),8/columns);
        let stem=xml.split("<w:tbl>").next().unwrap();
        assert!(stem.contains("<w:keepNext/>")&&stem.contains("<w:keepLines/>"));
        let rows=xml.split("<w:tr>").skip(1).map(|row|row.split("</w:tr>").next().unwrap()).collect::<Vec<_>>();
        for pair in rows.chunks(2){assert!(pair[0].contains("<w:drawing>")&&pair[0].contains("<w:vAlign w:val=\"center\""));assert!(!pair[1].contains("<w:drawing>"));assert!(!pair[1].contains("<w:keepNext/>"));}
        assert_eq!(input.questions,before);
    }}
    // Descriptive or mixed text/image choices retain their own option structure.
    let input=input("<div class=\"options graphic-options\" data-print-columns=\"2\"><div>A. Description <img src=\"/assets/a\" data-print-width-mm=\"25\"></div><div>B. Text only</div></div>".into(),"选择题");
    let document=ExportDocument::from_prepared(&input,&input.questions,"mixed-test",&mut |_|Ok(pictures[0].clone())).unwrap();
    assert!(matches!(&document.questions[0].blocks[0],Block::Table{value} if value.role==TableRole::Options));
}
#[test]
fn bottom_solution_rows_pack_right_while_short_question_rows_keep_equal_slots(){
    use math_bank_core::{export_tree::Node,print_rules::PrintMetrics,print_content::prepare_print_questions};
    struct Metrics;
    impl PrintMetrics for Metrics{
        fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count()as f64*font)}
        fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{Some((200.,100.))}
    }
    let picture=png(200,100);let widths=[30.,34.,36.,38.,44.];
    for (kind,count) in [("解答题",1),("解答题",3),("综合题",5),("选择题",1),("填空题",1),("选择题",3)]{for identity in ["original","renamed"]{
        let cells=(0..count).map(|i|format!("<div class=\"figure-group\"><img src=\"/assets/{identity}-{i}\" data-print-width-mm=\"{}\"><p class=\"figure-caption\">图{}</p></div>",widths[i],i+1)).collect::<String>();
        let mut input=input(format!("<p>Use the given conditions.</p>{cells}"),kind);
        input.questions[0]["source_key"]=format!("alignment:{identity}").into();
        input.questions[0]["print_layout"]=json!({"layout":"bottom","figure_flow":"row"});
        let before=input.questions.clone();
        let prepared=prepare_print_questions(&input.questions,&input.settings,&Metrics,&mut |_|panic!("No historical panels")).unwrap();
        let document=ExportDocument::from_prepared(&input,&prepared.questions,"alignment-test",&mut |_|Ok(picture.clone())).unwrap();
        let tables=document.questions[0].blocks.iter().filter_map(|b|if let Block::Table{value}=b{Some(value)}else{None}).collect::<Vec<_>>();
        assert_eq!(tables.len(),if count==5{2}else{1});
        let mut total_figures=0;
        for table in tables{
            assert_eq!(table.role,TableRole::Figures);
            let figures=table.rows.iter().flatten().flat_map(|cell|&cell.content).filter_map(|b|if let Block::Figure{value}=b{Some(value)}else{None}).collect::<Vec<_>>();
            total_figures+=figures.len();for figure in &figures{assert_eq!(figure.png,picture);}
            let natural=figures.iter().map(|f|f.width_mm).sum::<f64>()+4.*figures.len().saturating_sub(1)as f64;
            let expected=if ["选择题","填空题"].contains(&kind){175.}else{natural};
            assert!((table.columns_mm.iter().sum::<f64>()-expected).abs()<1e-5,"Bottom solution diagrams use their actual group width; short-question diagrams retain distributed columns");
        }
        assert_eq!(total_figures,count);let html=math_bank_render::print_html(&document).unwrap();assert!(html.contains("margin-left:auto; margin-right:0"));
        assert!(xml(&document).contains("<w:jc w:val=\"right\""));assert_eq!(input.questions,before);
    }}
}
#[test]
fn table_figure_pairs_grow_only_automatic_pictures_and_center_both_outputs(){
    use math_bank_core::{export_tree::Node,print_rules::PrintMetrics,print_content::prepare_print_questions};
    struct Metrics{known:bool}
    impl PrintMetrics for Metrics{
        fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count()as f64*font)}
        fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{Some(font*1.2)}
        fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{self.known.then_some((200.,100.))}
    }
    fn figures(blocks:&[Block],out:&mut Vec<(f64,f64)>){for b in blocks{match b{Block::Figure{value}=>out.push((value.width_mm,value.height_mm)),Block::Table{value}=>for c in value.rows.iter().flatten(){figures(&c.content,out)},_=>{}}}}
    let picture=png(200,100);
    for identity in ["first","renamed"]{for(rows,manual,known,role)in [(6,false,true,"diagram"),(30,false,true,"diagram"),(6,true,true,"diagram"),(6,false,false,"diagram"),(30,false,true,"flowchart")]{
        let table=format!("<table><tr><th>组别</th><th>频数</th></tr>{}</table>","<tr><td>一</td><td>20</td></tr>".repeat(rows));
        let width=if manual{" data-print-width-mm=\"30\""}else{""};
        let source=format!("<p>根据统计表和图回答问题.</p>{table}<div class=\"figure-group\" data-print-role=\"{role}\"{width}><img src=\"/assets/{identity}\"></div><p>(1)求样本容量.</p>");
        let input=input(source,"解答题");let before=input.questions.clone();
        let prepared=prepare_print_questions(&input.questions,&input.settings,&Metrics{known},&mut |_|panic!("no source panels")).unwrap();
        let document=ExportDocument::from_prepared(&input,&prepared.questions,"pair-test",&mut |_|Ok(picture.clone())).unwrap();
        let html=math_bank_render::print_html(&document).unwrap();assert_eq!(html.contains("table-layout table-table-figure"),known);
        let mut sizes=vec![];figures(&document.questions[0].blocks,&mut sizes);assert_eq!(sizes.len(),1);
        if manual{assert_eq!(sizes[0],(30.,15.));}else if !known{assert_eq!(sizes[0],(40.,20.));}else if role=="flowchart"{assert_eq!(sizes[0],(80.,40.));}else{assert!(sizes[0].1>20.&&sizes[0].1<=55.00001);assert!(sizes[0].0<=175.);if rows==30{assert!((sizes[0].1-55.).abs()<1e-4);}}
        if known{assert!(xml(&document).matches("<w:vAlign w:val=\"center\"/>").count()>=3);}
        assert_eq!(input.questions,before);
    }}
}

#[test]
fn two_column_calculation_prompt_rows_center_only_paired_single_paragraph_rows() {
    use math_bank_render::{Inline, Table, TableCell, TableRole, TextStyle, prototype_document};
    let cell = |content| TableCell {
        content,
        column_span: 1,
        row_span: 1,
        header: false,
    };
    let mut doc = prototype_document();
    doc.questions.truncate(1);
    doc.questions[0].number_embedded = true;
    doc.questions[0].blocks = vec![Block::Table {
        value: Table {
            role: TableRole::Calculations,
            caption: None,
            columns_mm: vec![87.5, 87.5],
            rows: vec![
                // Row 0: paired prompt row -> MUST center (2 cells)
                vec![
                    cell(vec![Block::Paragraph {
                        content: vec![Inline::Text { text: "(1)x".into(), style: TextStyle::Normal }],
                    }]),
                    cell(vec![Block::Paragraph {
                        content: vec![Inline::Text { text: "(2)y".into(), style: TextStyle::Normal }],
                    }]),
                ],
                // Row 1: answer-space band -> MUST stay top
                vec![
                    cell(vec![Block::AnswerSpace { lines: 1 }]),
                    cell(vec![Block::AnswerSpace { lines: 1 }]),
                ],
                // Row 2: odd trailing item (right cell empty) -> MUST stay top
                vec![
                    cell(vec![Block::Paragraph {
                        content: vec![Inline::Text { text: "(3)z".into(), style: TextStyle::Normal }],
                    }]),
                    cell(vec![]),
                ],
                // Row 3: unsplit [Paragraph, AnswerSpace] -> MUST stay top
                vec![
                    cell(vec![
                        Block::Paragraph {
                            content: vec![Inline::Text { text: "(4)a".into(), style: TextStyle::Normal }],
                        },
                        Block::AnswerSpace { lines: 2 },
                    ]),
                    cell(vec![
                        Block::Paragraph {
                            content: vec![Inline::Text { text: "(5)b".into(), style: TextStyle::Normal }],
                        },
                        Block::AnswerSpace { lines: 2 },
                    ]),
                ],
                // Row 4: explicit Break inside one cell -> MUST stay top
                vec![
                    cell(vec![Block::Paragraph {
                        content: vec![
                            Inline::Text { text: "(6)a".into(), style: TextStyle::Normal },
                            Inline::Break,
                            Inline::Text { text: "b".into(), style: TextStyle::Normal },
                        ],
                    }]),
                    cell(vec![Block::Paragraph {
                        content: vec![Inline::Text { text: "(7)c".into(), style: TextStyle::Normal }],
                    }]),
                ],
            ],
        },
    }];
    let doc_xml = xml(&doc);
    assert_eq!(doc_xml.matches("<w:vAlign w:val=\"center\"/>").count(), 2, "{doc_xml}");
    assert_eq!(doc_xml.matches("<w:vAlign w:val=\"top\"/>").count(), 8, "{doc_xml}");
    let html = math_bank_render::print_html(&doc).unwrap();
    assert_eq!(html.matches("class=\"calc-prompt-center\"").count(), 1);
    assert!(html.contains(".table-calculations>tbody>tr.calc-prompt-center>td { vertical-align:middle; }"));
}

#[test]
fn numeric_math_unit_binding_and_mixed_calculation_span_emit_consistently_in_docx_and_html() {
    use math_bank_render::{Inline, Table, TableCell, TextStyle};
    let mut doc = math_bank_render::prototype_document();
    doc.questions.truncate(1);
    let q = &mut doc.questions[0];
    q.answer_lines = 0;
    let formula = math_bank_render::parse_mathml(
        "<math><mrow><mi>A</mi><mi>D</mi><mo>=</mo><mn>3</mn></mrow></math>",
    )
    .unwrap();
    let cell = |content: Vec<Block>, span: u16| TableCell {
        content,
        column_span: span,
        row_span: 1,
        header: false,
    };
    q.blocks = vec![
        Block::Paragraph {
            content: vec![
                Inline::Text {
                    text: "测得".into(),
                    style: TextStyle::Normal,
                },
                Inline::Formula { value: formula },
                Inline::Text {
                    text: " m，求面积.".into(),
                    style: TextStyle::Normal,
                },
            ],
        },
        Block::Table {
            value: Table {
                role: TableRole::Calculations,
                caption: None,
                columns_mm: vec![87.5, 87.5],
                rows: vec![
                    vec![
                        cell(
                            vec![Block::Paragraph {
                                content: vec![Inline::Text {
                                    text: "(1)x".into(),
                                    style: TextStyle::Normal,
                                }],
                            }],
                            1,
                        ),
                        cell(
                            vec![Block::Paragraph {
                                content: vec![Inline::Text {
                                    text: "(2)y".into(),
                                    style: TextStyle::Normal,
                                }],
                            }],
                            1,
                        ),
                    ],
                    vec![
                        cell(vec![Block::AnswerSpace { lines: 1 }], 1),
                        cell(vec![Block::AnswerSpace { lines: 1 }], 1),
                    ],
                    vec![cell(
                        vec![Block::Paragraph {
                            content: vec![Inline::Text {
                                text: "(3)较长混合计算式".into(),
                                style: TextStyle::Normal,
                            }],
                        }],
                        2,
                    )],
                    vec![cell(vec![Block::AnswerSpace { lines: 1 }], 2)],
                ],
            },
        },
    ];
    doc.validate().unwrap();
    let doc_xml = xml(&doc);
    assert!(doc_xml.contains("\u{00A0}m，求面积."), "DOCX must bind numeric formula and unit with NBSP: {doc_xml}");
    assert_eq!(doc_xml.matches("<w:gridSpan w:val=\"2\"/>").count(), 2, "{doc_xml}");
    assert_eq!(doc_xml.matches("<w:vAlign w:val=\"center\"/>").count(), 2, "Only paired row centers: {doc_xml}");
    let html = math_bank_render::print_html(&doc).unwrap();
    assert!(html.contains("<span class=\"math-unit\" style=\"white-space:nowrap\">"), "{html}");
    assert!(html.contains("\u{00A0}m</span>"), "{html}");
    assert_eq!(html.matches("colspan=\"2\"").count(), 2, "{html}");
    assert_eq!(html.matches("class=\"calc-prompt-center\"").count(), 1, "{html}");
}
