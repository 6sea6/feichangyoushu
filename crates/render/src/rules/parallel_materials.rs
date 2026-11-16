//! Recognise explicit, independently labelled alternatives (`方案`/`方法`/`解法`/`情形`/`情况` 1 & 2)
//! with numbered diagrams (`parallel-materials`, `parallel-materials-inline-steps`).
//! Only export copies change; ambiguous ownership keeps the existing layout.

use super::{CandidateForm, ProposedCandidate, QuestionLayoutRule, RuleContext};
use crate::{
    Block, Inline, PrintLayoutSpec, QuestionKind, Table, TableRole,
    anatomy::{MultiFigureAnatomy, cell},
};

pub(crate) struct ParallelMaterialsRule;

impl QuestionLayoutRule for ParallelMaterialsRule {
    fn id(&self) -> &'static str {
        "parallel-materials"
    }

    fn propose(
        &self,
        ctx: &RuleContext<'_>,
        anchor: usize,
        out: &mut Vec<ProposedCandidate>,
    ) {
        if !ctx.anatomy.multi.contains_key(&anchor)
            || ctx.doc.questions[anchor].kind != QuestionKind::Choice
        {
            return;
        }
        for compact in [false, true] {
            out.push(ProposedCandidate {
                first: anchor,
                end: anchor + 1,
                form: CandidateForm::ParallelMaterials { compact },
            });
        }
    }
}

fn text(block: &Block) -> Option<String> {
    let Block::Paragraph { content } = block else {
        return None;
    };
    content
        .iter()
        .map(|i| match i {
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Option<String>>()
}

fn label(block: &Block) -> Option<(String, usize)> {
    let text = text(block)?;
    let text = text.trim().trim_end_matches(['：', ':']).trim();
    for prefix in ["方案", "方法", "解法", "情形", "情况"] {
        let Some(number) = text.strip_prefix(prefix) else {
            continue;
        };
        let number = match number.trim() {
            "Ⅰ" | "I" | "一" | "1" | "①" => 1,
            "Ⅱ" | "II" | "二" | "2" | "②" => 2,
            _ => continue,
        };
        return Some((prefix.into(), number));
    }
    None
}

fn prompt(block: &Block) -> bool {
    matches!(
        block,
        Block::Paragraph { content } if content.iter().any(|i| matches!(i, Inline::AnswerSlot { .. }))
    )
}

fn references(text: &str) -> Vec<usize> {
    text.split('图')
        .skip(1)
        .filter_map(|s| {
            let number = s
                .trim_start_matches(['（', '('])
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>();
            number.parse().ok()
        })
        .collect()
}

fn inline_steps(material: &[Block]) -> Option<Vec<Block>> {
    let mut joined = Vec::new();
    for (i, block) in material.iter().enumerate() {
        let Block::Paragraph { content } = block else {
            return None;
        };
        if i > 0 {
            let marker = char::from_u32('①' as u32 + i as u32 - 1)?;
            if i > 10 || !text(block)?.trim_start().starts_with(marker) {
                return None;
            }
            joined.push(Inline::Text {
                text: " ".into(),
                style: crate::TextStyle::Normal,
            });
        }
        joined.extend(content.clone());
    }
    Some(vec![Block::Paragraph { content: joined }])
}

pub(crate) fn materialize_parallel_materials(
    panel: &MultiFigureAnatomy,
    compact: bool,
    spec: &PrintLayoutSpec,
) -> Option<Vec<Block>> {
    if panel.items.len() != 2 {
        return None;
    }
    let gap_mm = spec.figure_row_gap_mm;
    let column_mm = spec.equal_columns_width_mm(2, gap_mm);
    let headings = panel
        .text
        .iter()
        .enumerate()
        .filter_map(|(i, b)| label(b).map(|l| (i, l)))
        .collect::<Vec<_>>();
    let [(first, (a, 1)), (second, (b, 2))] = headings.as_slice() else {
        return None;
    };
    if first == &0 || a != b {
        return None;
    }
    // A real final question/option boundary is required: never guess where the
    // last material ends or move a genuine sentence-internal blank to a cell.
    let tail = (*second + 1..panel.text.len()).find(|i| prompt(&panel.text[*i]))?;
    if !panel.text[tail..]
        .iter()
        .any(|b| matches!(b, Block::Table { value } if value.role == TableRole::Options))
    {
        return None;
    }
    if panel.text[..*first].iter().any(prompt) || panel.text[*first..tail].iter().any(prompt) {
        return None;
    }
    let mut cells = Vec::new();
    for (ordinal, range) in [*first..*second, *second..tail].into_iter().enumerate() {
        let material = &panel.text[range];
        if material.len() < 2
            || !material
                .iter()
                .all(|b| matches!(b, Block::Paragraph { .. } | Block::Formula { .. }))
        {
            return None;
        }
        let prose = material
            .iter()
            .filter_map(text)
            .collect::<String>()
            .replace(char::is_whitespace, "");
        // Numbered references bind the two approved pictures to their material
        // in source order. Shared/cross-referenced diagrams remain untouched.
        let refs = references(&prose);
        if refs.is_empty()
            || refs.iter().any(|n| *n != ordinal + 1)
            || MultiFigureAnatomy::item_width(&panel.items[ordinal]) > column_mm
        {
            return None;
        }
        let mut content = if compact {
            inline_steps(material)?
        } else {
            material.to_vec()
        };
        content.push(Block::Table {
            value: Table {
                role: TableRole::Figures,
                caption: None,
                columns_mm: vec![column_mm],
                rows: vec![vec![cell(panel.items[ordinal].clone())]],
            },
        });
        cells.push(cell(content));
    }
    let mut body = panel.text[..*first].to_vec();
    body.push(Block::Table {
        value: Table {
            role: TableRole::DataRow,
            caption: None,
            columns_mm: vec![column_mm, gap_mm, column_mm],
            rows: vec![vec![cells.remove(0), cell(vec![]), cells.remove(0)]],
        },
    });
    body.extend_from_slice(&panel.text[tail..]);
    body.extend(panel.after.clone());
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn paragraph(s: &str) -> Block {
        Block::Paragraph {
            content: vec![Inline::Text {
                text: s.into(),
                style: crate::TextStyle::Normal,
            }],
        }
    }
    fn fixture() -> MultiFigureAnatomy {
        let mut q = crate::prototype_document().questions.remove(0);
        let figure = q
            .blocks
            .drain(..)
            .find(|b| matches!(b, Block::Figure { .. }))
            .unwrap();
        let mut text = vec![
            paragraph("Compare two independent methods."),
            paragraph("方法一"),
            paragraph("① 如图1，保留第一组完整条件。"),
            paragraph("方法二"),
            paragraph("① 如图2，保留第二组完整条件。"),
        ];
        text.push(Block::Paragraph {
            content: vec![
                Inline::Text {
                    text: "Choose the valid conclusion".into(),
                    style: crate::TextStyle::Normal,
                },
                Inline::AnswerSlot {
                    width_mm: 8.,
                    fence_width_mm: 3.,
                    parentheses: Some("()".into()),
                    marker_width_mm: 0.,
                    right_align: None,
                },
            ],
        });
        text.push(Block::Table {
            value: Table {
                role: TableRole::Options,
                caption: None,
                columns_mm: vec![175.],
                rows: vec![vec![cell(vec![paragraph("A. First  B. Second")])]],
            },
        });
        MultiFigureAnatomy {
            text,
            items: vec![vec![figure.clone()], vec![figure]],
            after: vec![paragraph("Shared figure label")],
        }
    }
    #[test]
    fn parallel_materials_preserve_source_order_pictures_and_final_prompt() {
        let p = fixture();
        let spec = PrintLayoutSpec::standard_a4();
        let result = materialize_parallel_materials(&p, false, &spec).unwrap();
        assert_eq!(result[0], p.text[0]);
        assert_eq!(
            &result[2..],
            &[p.text[5..].to_vec(), p.after.clone()].concat()
        );
        let Block::Table { value } = &result[1] else {
            panic!()
        };
        assert_eq!(value.columns_mm, vec![85.5, 4., 85.5]);
        for i in 0..2 {
            let c = &value.rows[0][i * 2].content;
            assert_eq!(&c[..2], &p.text[1 + i * 2..3 + i * 2]);
            let Block::Table { value } = &c[2] else {
                panic!()
            };
            assert_eq!(value.rows[0][0].content, p.items[i]);
        }
    }
    #[test]
    fn only_explicit_sequential_steps_can_use_natural_inline_wrapping() {
        let mut p = fixture();
        let spec = PrintLayoutSpec::standard_a4();
        assert!(materialize_parallel_materials(&p, true, &spec).is_some());
        p.text[2] = paragraph("完整的独立材料段落，如图1。");
        assert!(materialize_parallel_materials(&p, false, &spec).is_some());
        assert!(materialize_parallel_materials(&p, true, &spec).is_none());
        p.text[2] = paragraph("① 如图10，图号不是图1。");
        assert!(materialize_parallel_materials(&p, false, &spec).is_none());
    }
    #[test]
    fn uncertain_material_boundaries_and_cross_references_keep_existing_layout() {
        let spec = PrintLayoutSpec::standard_a4();
        for boundary in [
            "headings",
            "cross-reference",
            "missing-reference",
            "missing-prompt",
            "wide-picture",
            "extra-picture",
            "options",
        ] {
            let mut p = fixture();
            match boundary {
                "headings" => p.text[3] = paragraph("不同的标题二"),
                "cross-reference" => p.text[2] = paragraph("如图1和图2，共用两幅图"),
                "missing-reference" => p.text[2] = paragraph("没有明确的对应图号"),
                "missing-prompt" => p.text[5] = paragraph("Unmarked trailing prose"),
                "wide-picture" => {
                    if let Block::Figure { value } = &mut p.items[0][0] {
                        value.width_mm = 90.;
                    }
                }
                "extra-picture" => p.items.push(p.items[0].clone()),
                _ => {
                    p.text.pop();
                }
            }
            assert!(
                materialize_parallel_materials(&p, false, &spec).is_none(),
                "{boundary}"
            );
            assert!(
                materialize_parallel_materials(&p, true, &spec).is_none(),
                "{boundary}"
            );
        }
    }
}
