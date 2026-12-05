//! Small input for the existing native renderer; this is test data, not another export engine.
use math_bank_render::{
    Block, Inline, Table, TableCell, TableRole, TextStyle, parse_mathml, prototype_document,
};
use std::{io::Write, path::PathBuf};
fn cell(content: Vec<Block>, column_span: u16, row_span: u16) -> TableCell {
    TableCell {
        content,
        column_span,
        row_span,
        header: false,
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
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    if arguments.len() != 1 {
        return Err("expected one new absolute model JSON path".into());
    }
    let output = PathBuf::from(&arguments[0]);
    if !output.is_absolute() {
        return Err("model path must be absolute".into());
    }
    let mut document = prototype_document();
    document.questions.truncate(1);
    document.title = "公共模型：表格、公式与图片".into();
    let formula = document.questions[0]
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Formula { .. }))
        .ok_or("missing fixed math")?
        .clone();
    let figure = document.questions[0]
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Figure { .. }))
        .ok_or("missing fixed figure")?
        .clone();
    document.questions[0].answer_lines = 0;
    document.questions[0].blocks = vec![
        paragraph("表格中的公式与图片均来自同一个导出模型，左格纵向合并。"),
        Block::Table {
            value: Table {
                caption: None,
                role: TableRole::Data,
                columns_mm: vec![80., 95.],
                rows: vec![
                    vec![cell(vec![formula.clone()], 1, 2), cell(vec![figure], 1, 1)],
                    vec![cell(
                        vec![
                            paragraph("右侧独立单元格，手动留白 2 行。"),
                            Block::AnswerSpace { lines: 2 },
                        ],
                        1,
                        1,
                    )],
                ],
            },
        },
        paragraph("选择题选项共用物理列宽："),
        Block::Table {
            value: Table {
                caption: None,
                role: TableRole::Options,
                columns_mm: vec![87.5, 87.5],
                rows: vec![vec![
                    cell(vec![paragraph("A．可编辑文字选项")], 1, 1),
                    cell(vec![formula], 1, 1),
                ]],
            },
        },
        paragraph("计算小问及矩阵："),
        Block::Table {
            value: Table {
                caption: None,
                role: TableRole::Calculations,
                columns_mm: vec![87.5, 87.5],
                rows: vec![vec![
                    cell(
                        vec![
                            Block::Formula {
                                value: parse_mathml(
                                    "<math><mfrac><msup><mi>x</mi><mn>2</mn></msup><msqrt><mn>2</mn></msqrt></mfrac></math>",
                                )?,
                            },
                            Block::AnswerSpace { lines: 2 },
                        ],
                        1,
                        1,
                    ),
                    cell(
                        vec![Block::Formula {
                            value: parse_mathml(
                                "<math><mfenced open='[' close=']'><mtable><mtr><mtd><mi>a</mi></mtd><mtd><mi>b</mi></mtd></mtr><mtr><mtd><mi>c</mi></mtd><mtd><mi>d</mi></mtd></mtr></mtable></mfenced></math>",
                            )?,
                        }],
                        1,
                        1,
                    ),
                ]],
            },
        },
    ];
    document.validate()?;
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(output)?;
    file.write_all(&serde_json::to_vec_pretty(&document)?)?;
    file.sync_all()?;
    Ok(())
}
