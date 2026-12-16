use crate::{
    Block, ExportDocument, ExportQuestion, Figure, Inline, Math, QuestionKind, ReviewedAnswer,
    TextStyle, parse_mathml, print_html,
};

fn paragraph(text: &str) -> Block {
    Block::Paragraph {
        content: vec![Inline::Text {
            text: text.into(),
            style: TextStyle::Normal,
        }],
    }
}

pub fn prototype_document() -> ExportDocument {
    let formulas = [
        "<math><mfrac><mrow><mi>x</mi><mo>+</mo><mn>1</mn></mrow><msqrt><mrow><mi>y</mi><mo>+</mo><mn>2</mn></mrow></msqrt></mfrac></math>",
        "<math><msubsup><mi>a</mi><mi>n</mi><mn>2</mn></msubsup><mo>+</mo><mroot><mi>b</mi><mn>3</mn></mroot></math>",
        "<math><mfenced open=\"[\" close=\"]\"><mtable><mtr><mtd><mi>a</mi></mtd><mtd><mn>1</mn></mtd></mtr><mtr><mtd><mn>0</mn></mtd><mtd><mi>b</mi></mtd></mtr></mtable></mfenced></math>",
        "<math><mover><mrow><mi>A</mi><mi>B</mi></mrow><mo>¯</mo></mover><mo>=</mo><mn>3</mn><mtext> cm</mtext></math>",
    ];
    let mut content = vec![paragraph(
        "原型仅验证公共公式树、可编辑正文、原生公式与直接SVG渲染，未迁移完整课程排版规则。",
    )];
    content.extend(formulas.into_iter().map(|formula| Block::Formula {
        value: parse_mathml(formula).expect("static prototype formula"),
    }));
    content.push(Block::Paragraph {
        content: vec![
            Inline::Text {
                text: "变量 ".into(),
                style: TextStyle::Normal,
            },
            Inline::Text {
                text: "x".into(),
                style: TextStyle::Variable,
            },
            Inline::Text {
                text: "，单位 3 ".into(),
                style: TextStyle::Normal,
            },
            Inline::Text {
                text: "cm".into(),
                style: TextStyle::Unit,
            },
            Inline::Text {
                text: "，P".into(),
                style: TextStyle::Normal,
            },
            Inline::Text {
                text: "1".into(),
                style: TextStyle::Subscript,
            },
            Inline::Text {
                text: "，m".into(),
                style: TextStyle::Normal,
            },
            Inline::Text {
                text: "2".into(),
                style: TextStyle::Superscript,
            },
        ],
    });
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="240" viewBox="0 0 480 240"><defs><path id="triangle" d="M 20 210 L 220 30 L 440 210 Z"/></defs><use href="#triangle" fill="#eee" stroke="#000" stroke-width="3"/><path d="M 220 30 L 220 210" stroke="#000" stroke-width="2" stroke-dasharray="8 4"/><circle cx="220" cy="210" r="5" fill="#000"/></svg>"##;
    let png = crate::svg::svg_to_opaque_png(svg, &[]).expect("static prototype SVG");
    content.push(Block::Figure {
        value: Figure {
            png: png.into(),
            width_mm: 44.0,
            height_mm: 22.0,
            alt: "合成三角形与辅助线".into(),
        },
    });
    let mut continuation = vec![
        Block::PageBreak,
        paragraph("第二页用于核对离屏WebView的实际多页输出、页边距和公式。"),
    ];
    for number in 1..=18 {
        continuation.push(Block::Paragraph {
            content: vec![
                Inline::Text {
                    text: format!("第{number}个合成条件："),
                    style: TextStyle::Normal,
                },
                Inline::Formula {
                    value: Math::Fraction {
                        numerator: Box::new(Math::identifier("x")),
                        denominator: Box::new(Math::upright(number.to_string())),
                    },
                },
                Inline::Text {
                    text: "。保留可编辑的文字与数学结构。".into(),
                    style: TextStyle::Normal,
                },
            ],
        });
    }
    ExportDocument {
        auto_figures:vec![],auto_solutions:vec![],on_figure_answers:vec![],inline_short_single_figures:vec![],figure_choices_done:false,
        layout_spec: Default::default(),
        short_flows: vec![],
        answer_appendix: vec![],
        answer_appendix_spacing_reduction: 0,
        title: "Rust 数学导出技术原型".into(),
        generator_revision: option_env!("MATH_BANK_BUILD_REVISION")
            .unwrap_or("prototype-unversioned")
            .into(),
        mode: crate::PrintMode::Student,
        questions: vec![
            ExportQuestion {
                stable_id: "prototype-complex".into(),
                figure_group_start:false,figure_group_end:false,keep_figure_group:false,trim_figure_tail:false,compact_spacing:false,spacing_reduction:0,extra_leading_pt:0,extra_working_line_percent:0,tight_line_spacing:false,allow_neighbour_flow:false,tail_policy:crate::TailPolicy::Protected,flow_context:String::new(),keep_short_intro:false,keep_question_body:false,keep_trailing_answer_space:false,allow_body_split:false,
                original_number: "17".into(),
                display_number: None,
                number_embedded:false,
                section_heading:None,
                kind: QuestionKind::Solution,
                score: Some(8.0),
                blocks: content,
                answer_lines: 2,
                auto_answer_lines: false,
                answer: Some(ReviewedAnswer {
                    reviewed: false,
                    pending: false,
                    spacing_reduction: 0,
                    blocks: vec![paragraph("未审核答案不得输出")],
                }),
            },
            ExportQuestion {
                stable_id: "prototype-multipage".into(),
                figure_group_start:false,figure_group_end:false,keep_figure_group:false,trim_figure_tail:false,compact_spacing:false,spacing_reduction:0,extra_leading_pt:0,extra_working_line_percent:0,tight_line_spacing:false,allow_neighbour_flow:false,tail_policy:crate::TailPolicy::Protected,flow_context:String::new(),keep_short_intro:false,keep_question_body:false,keep_trailing_answer_space:false,allow_body_split:false,
                original_number: "18".into(),
                display_number: None,
                number_embedded:false,
                section_heading:None,
                kind: QuestionKind::Solution,
                score: None,
                blocks: continuation,
                answer_lines: 0,
                auto_answer_lines: false,
                answer: None,
            },
        ],
    }
}

pub fn prototype_print_html() -> String {
    print_html(&prototype_document()).expect("valid static prototype document")
}
