//! Shared box-style and pagination contract binding height measurement (`page_fit`),
//! Word OpenXML emission (`docx`), HTML/PDF emission (`html`), and answer-slot
//! alignment (`answer_alignment`) to a single consistent set of container rules.

use crate::{Block, Table, TableRole};

#[inline]
pub(crate) fn precedes_figure_band(next: Option<&Block>) -> bool {
    matches!(next, Some(Block::Figure { .. }))
        || matches!(
            next,
            Some(Block::Table { value })
                if value.uses_figure_rows()
                    || matches!(value.role, TableRole::Layout | TableRole::DataRow)
        )
}

#[inline]
pub(crate) fn precedes_atomic_band(next: Option<&Block>) -> bool {
    matches!(
        next,
        Some(
            Block::Figure { .. }
                | Block::Table {
                    value: Table {
                        role: TableRole::Layout | TableRole::DataRow,
                        ..
                    }
                }
        )
    )
}

#[inline]
pub(crate) fn is_side_panel_container(role: TableRole) -> bool {
    matches!(
        role,
        TableRole::Layout | TableRole::ShortFlow | TableRole::FlowGrid
    )
}

#[inline]
pub(crate) fn row_cant_split(role: TableRole) -> bool {
    role != TableRole::Layout
}

#[inline]
pub(crate) fn atomic_cell_role(role: TableRole) -> bool {
    matches!(role, TableRole::Calculations | TableRole::Options)
}

/// Per-side horizontal cell margin emitted in DOCX `w:tblCellMar` (in mm).
#[inline]
pub(crate) fn docx_cell_padding_x_mm(table: &Table) -> f64 {
    if table.role == TableRole::Options && !table.is_picture_options() {
        2.0
    } else if table.uses_figure_rows()
        || matches!(
            table.role,
            TableRole::Calculations
                | TableRole::Layout
                | TableRole::DataRow
                | TableRole::ShortFlow
                | TableRole::QuestionStack
                | TableRole::FlowGrid
        )
    {
        0.0
    } else {
        1.0
    }
}

/// Top/bottom cell margin emitted in DOCX `w:tblCellMar` (in mm).
#[inline]
pub(crate) fn docx_cell_padding_y_mm(table: &Table) -> f64 {
    if matches!(table.role, TableRole::Options | TableRole::Calculations) {
        0.0
    } else {
        docx_cell_padding_x_mm(table)
    }
}

/// Total horizontal inset subtracted from `cell_width` during `page_fit` line wrapping.
/// Word emits ordinary text options as tabbed paragraphs (0mm cell padding), whereas
/// real option tables and CSS cells subtract `2 * 2mm = 4mm`.
#[inline]
pub(crate) fn measured_cell_horizontal_inset_mm(table: &Table, office: bool) -> f64 {
    if table.role == TableRole::Options && !(office && table.is_text_options()) {
        4.0
    } else {
        0.0
    }
}

/// Total horizontal inset subtracted from `cell_width` when aligning right-anchored
/// choice answer slots inside table cells.
#[inline]
pub(crate) fn answer_slot_cell_inset_mm(role: TableRole) -> f64 {
    match role {
        TableRole::Options | TableRole::Calculations => 4.0,
        TableRole::Data => 2.0,
        _ => 0.0,
    }
}

/// Total vertical cell border/padding allowance added per row in `page_fit`.
#[inline]
pub(crate) fn data_row_vertical_padding_mm(role: TableRole) -> f64 {
    if role == TableRole::Data {
        2.0
    } else {
        0.0
    }
}

/// Whether an Office table cell retains the trailing paragraph gap at the bottom of the cell.
#[inline]
pub(crate) fn office_cell_retains_trailing_gap(table: &Table, row_index: usize) -> bool {
    matches!(
        table.role,
        TableRole::Layout | TableRole::ShortFlow | TableRole::QuestionStack
    ) || (table.role == TableRole::Calculations
        && table.rows.get(row_index + 1).is_some_and(|row| {
            row.iter()
                .all(|c| c.content.iter().all(|b| matches!(b, Block::AnswerSpace { .. })))
        }))
}

/// Whether the opening block of a question keeps with its immediate follower.
#[inline]
pub(crate) fn opening_prompt_keeps_with_next(
    next: Option<&Block>,
    keep_short_intro: bool,
    table_depth: usize,
) -> bool {
    match next {
        Some(Block::Paragraph { .. }) => keep_short_intro,
        Some(Block::Table { value }) if value.role == TableRole::Options => {
            table_depth == 0 || !value.is_text_options()
        }
        Some(Block::Table { value }) if value.role == TableRole::Calculations => true,
        Some(Block::Formula { .. }) => true,
        _ => false,
    }
}

#[inline]
pub(crate) fn emits_docx_table(block: &Block) -> bool {
    matches!(block, Block::Table { value } if !value.is_text_options())
}

#[inline]
pub(crate) fn ends_in_docx_table(body: &[Block]) -> bool {
    body.last().is_some_and(|block| {
        emits_docx_table(block)
            && matches!(block, Block::Table { value } if value.caption.is_none())
    })
}

/// ISO/IEC 29500 requires an intervening paragraph between independent tables
/// and before standalone answer-space paragraphs so WPS does not merge or glue them.
#[inline]
pub(crate) fn needs_docx_table_separator(before: &[Block], current: &Block) -> bool {
    !before.is_empty()
        && ends_in_docx_table(before)
        && (emits_docx_table(current)
            || matches!(current, Block::AnswerSpace { lines } if *lines > 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Inline, TableCell, TextStyle};

    fn text_cell(label: &str) -> TableCell {
        TableCell {
            content: vec![Block::Paragraph {
                content: vec![Inline::Text {
                    text: label.into(),
                    style: TextStyle::Normal,
                }],
            }],
            column_span: 1,
            row_span: 1,
            header: false,
        }
    }

    #[test]
    fn box_contract_aligns_docx_css_and_page_fit_paddings_across_all_roles() {
        let text_options = Table {
            role: TableRole::Options,
            caption: None,
            columns_mm: vec![87.5, 87.5],
            rows: vec![vec![text_cell("A. 1"), text_cell("B. 2")]],
        };
        assert!(text_options.is_text_options());
        // Word emits text options as tabbed paragraphs (0mm table inset), while CSS uses 2mm*2=4mm.
        assert_eq!(measured_cell_horizontal_inset_mm(&text_options, true), 0.0);
        assert_eq!(measured_cell_horizontal_inset_mm(&text_options, false), 4.0);
        assert_eq!(docx_cell_padding_x_mm(&text_options) * 2.0, 4.0);
        assert_eq!(docx_cell_padding_y_mm(&text_options), 0.0);

        let data_table = Table {
            role: TableRole::Data,
            caption: None,
            columns_mm: vec![80.0, 95.0],
            rows: vec![vec![text_cell("x"), text_cell("y")]],
        };
        assert_eq!(docx_cell_padding_x_mm(&data_table), 1.0);
        assert_eq!(docx_cell_padding_y_mm(&data_table) * 2.0, data_row_vertical_padding_mm(TableRole::Data));
        assert_eq!(docx_cell_padding_x_mm(&data_table) * 2.0, answer_slot_cell_inset_mm(TableRole::Data));

        for role in [
            TableRole::Layout,
            TableRole::DataRow,
            TableRole::Figures,
            TableRole::ShortFlow,
            TableRole::QuestionStack,
            TableRole::FlowGrid,
        ] {
            let t = Table {
                role,
                caption: None,
                columns_mm: vec![175.0],
                rows: vec![vec![text_cell("body")]],
            };
            assert_eq!(docx_cell_padding_x_mm(&t), 0.0);
            assert_eq!(measured_cell_horizontal_inset_mm(&t, true), 0.0);
            assert_eq!(measured_cell_horizontal_inset_mm(&t, false), 0.0);
            assert_eq!(row_cant_split(role), role != TableRole::Layout);
        }
    }

    #[test]
    fn figure_precedence_and_separator_rules_stay_consistent() {
        let layout_block = Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![138.0, 3.0, 34.0],
                rows: vec![vec![text_cell("stem"), text_cell(""), text_cell("")]],
            },
        };
        assert!(precedes_figure_band(Some(&layout_block)));
        assert!(precedes_atomic_band(Some(&layout_block)));
        assert!(needs_docx_table_separator(
            std::slice::from_ref(&layout_block),
            &Block::AnswerSpace { lines: 2 }
        ));
        assert!(!needs_docx_table_separator(
            std::slice::from_ref(&layout_block),
            &Block::AnswerSpace { lines: 0 }
        ));
    }
}

/// Word uses a single zero-inset row to keep heterogeneous reading blocks together.
pub(crate) fn needs_question_row(reading: &[Block]) -> bool {
    reading.iter().any(|block| !matches!(block, Block::Paragraph { .. } | Block::Formula { .. } | Block::Caption { .. }))
}
