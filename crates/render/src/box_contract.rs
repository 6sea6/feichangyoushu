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

#[inline]
fn single_prompt_cell(cell: &crate::TableCell) -> bool {
    !cell.header
        && cell.column_span == 1
        && cell.row_span == 1
        && matches!(
            cell.content.as_slice(),
            [Block::Paragraph { content }]
                if !content.is_empty()
                    && !content.iter().any(|inline| matches!(inline, crate::Inline::Break))
        )
}

/// Whether a two-column calculation prompt row should be vertically centered
/// (`middle`) so `(1)` and `(2)` align across asymmetric fraction/radical rows.
pub(crate) fn is_centered_calculation_prompt_row(table: &Table, row: &[crate::TableCell]) -> bool {
    table.role == TableRole::Calculations
        && table.caption.is_none()
        && table.columns_mm.len() == 2
        && row.len() == 2
        && row.iter().all(single_prompt_cell)
}

pub(crate) fn is_centered_calculation_prompt_grid_row(
    table: &Table,
    row: &[crate::model::GridCell<'_>],
) -> bool {
    table.role == TableRole::Calculations
        && table.caption.is_none()
        && table.columns_mm.len() == 2
        && row.len() == 2
        && row.iter().all(|slot| match slot {
            crate::model::GridCell::Start(cell) => single_prompt_cell(cell),
            crate::model::GridCell::Continuation { .. } => false,
        })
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
    } else if table.role == TableRole::Data {
        2.0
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
        && table.rows.get(row_index).is_some_and(|row| {
            row.iter().any(|c| {
                c.content
                    .iter()
                    .any(|b| !matches!(b, Block::AnswerSpace { .. }))
            })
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
/// and before standalone answer-space / heading paragraphs so WPS does not merge or glue them.
#[inline]
pub(crate) fn needs_docx_table_separator(before: &[Block], current: &Block) -> bool {
    !before.is_empty()
        && ends_in_docx_table(before)
        && (emits_docx_table(current)
            || matches!(current, Block::AnswerHeading { .. } | Block::AnswerKey { .. })
            || matches!(current, Block::AnswerSpace { lines } if *lines > 0))
}

fn contains_figure_block(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| match b {
        Block::Figure { .. } => true,
        Block::Table { value } => {
            value.uses_figure_rows()
                || value
                    .rows
                    .iter()
                    .flatten()
                    .any(|c| contains_figure_block(&c.content))
        }
        Block::FlowBox { content, .. } => contains_figure_block(content),
        _ => false,
    })
}

fn trailing_text_options_table(block: &Block) -> Option<&Table> {
    match block {
        Block::Table { value } if value.is_text_options() => Some(value),
        Block::FlowBox { content, .. } => content.last().and_then(trailing_text_options_table),
        _ => None,
    }
}

/// True when an independent non-solution `TableRole::Layout` question immediately
/// follows a full-width text-options choice question whose last option horizontally
/// overlaps the Layout's right figure panel. DOCX must raise the right panel's first
/// figure top clearance to at least the question's leading gap so it does not crowd
/// the previous question's last option (`D. ...`).
pub(crate) fn layout_right_figure_needs_question_leading_at(
    document: &crate::ExportDocument,
    index: usize,
) -> bool {
    if index == 0 || index >= document.questions.len() {
        return false;
    }
    let current = &document.questions[index];
    if current.kind == crate::QuestionKind::Solution
        || current.starts_new_page()
        || current.section_heading.is_some()
        || crate::short_flow::joins_after_flow(document, index)
        || document
            .short_flows
            .iter()
            .any(|f| index >= f.first && index < f.first + f.count)
    {
        return false;
    }
    let Some(Block::Table { value: cur_tbl }) = current.body_blocks().first() else {
        return false;
    };
    if cur_tbl.role != TableRole::Layout
        || cur_tbl.columns_mm.len() != 3
        || cur_tbl.rows.len() != 1
        || cur_tbl.rows[0].len() != 3
        || !contains_figure_block(&cur_tbl.rows[0][2].content)
    {
        return false;
    }
    let fig_left_mm = cur_tbl.columns_mm[0] + cur_tbl.columns_mm[1];
    let body_width_mm = document.layout_spec.body_width_mm();
    let prev_last = if let Some(flow) = document
        .short_flows
        .iter()
        .find(|f| f.first + f.count == index)
    {
        flow.suffix.last()
    } else {
        let prev = &document.questions[index - 1];
        if prev.working_line_count(document.inline_teacher()) > 0
            || (document.inline_teacher() && prev.answer.as_ref().is_some_and(|a| a.reviewed))
        {
            None
        } else {
            let (reading, working) = crate::model::split_working_tail(prev.body_blocks());
            if working.is_empty() {
                reading.last()
            } else {
                None
            }
        }
    };
    let Some(prev_tbl) = prev_last.and_then(trailing_text_options_table) else {
        return false;
    };
    if prev_tbl.columns_mm.iter().sum::<f64>() < body_width_mm - 5.0 {
        return false;
    }
    let Some(last_row) = prev_tbl.rows.last() else {
        return false;
    };
    let mut col = 0usize;
    let mut last_opt_span = None;
    for cell in last_row {
        let span = usize::from(cell.column_span).max(1);
        let end = (col + span).min(prev_tbl.columns_mm.len());
        if !cell.content.is_empty() && col < end {
            let left: f64 = prev_tbl.columns_mm[..col].iter().sum();
            let right: f64 = prev_tbl.columns_mm[..end].iter().sum();
            last_opt_span = Some((left, right));
        }
        col = end;
    }
    let Some((opt_left, opt_right)) = last_opt_span else {
        return false;
    };
    opt_right > fig_left_mm && opt_left >= fig_left_mm - 15.0
}

fn is_pure_answer_space_row(row: &[crate::TableCell]) -> bool {
    !row.is_empty()
        && row
            .iter()
            .any(|c| c.content.iter().any(|b| matches!(b, Block::AnswerSpace { .. })))
        && row.iter().all(|c| {
            c.content
                .iter()
                .all(|b| matches!(b, Block::AnswerSpace { .. }))
        })
}

/// Group a plain `TableRole::Calculations` table into logical calculation bands,
/// binding each prompt row together with all its immediately following pure
/// `AnswerSpace` rows so a page break never detaches prompts from their working space.
pub(crate) fn split_calculation_bands(table: &Table) -> Option<Vec<Table>> {
    if table.role != TableRole::Calculations || table.caption.is_some() || table.rows.is_empty() {
        return None;
    }
    if table.rows.iter().flatten().any(|c| c.row_span != 1) {
        return None;
    }
    let mut bands: Vec<Vec<Vec<crate::TableCell>>> = Vec::new();
    for row in &table.rows {
        if is_pure_answer_space_row(row) {
            if let Some(last) = bands.last_mut() {
                last.push(row.clone());
            } else {
                bands.push(vec![row.clone()]);
            }
        } else {
            bands.push(vec![row.clone()]);
        }
    }
    if bands.is_empty() {
        return None;
    }
    Some(
        bands
            .into_iter()
            .map(|rows| Table {
                role: table.role,
                caption: None,
                columns_mm: table.columns_mm.clone(),
                rows,
            })
            .collect(),
    )
}

fn block_plain_text(block: &Block, out: &mut String) {
    match block {
        Block::Paragraph { content }
        | Block::CalcStep { content, .. }
        | Block::AnswerHeading { content, .. }
        | Block::AnswerKey { content, .. }
        | Block::Caption { content } => {
            for inline in content {
                match inline {
                    crate::Inline::Text { text, .. } | crate::Inline::StyledText { text, .. } => {
                        out.push_str(text);
                    }
                    _ => {}
                }
            }
        }
        Block::FlowBox { content, .. } => {
            for b in content {
                block_plain_text(b, out);
            }
        }
        Block::Table { value } => {
            for cell in value.rows.iter().flatten() {
                for b in &cell.content {
                    block_plain_text(b, out);
                }
            }
        }
        _ => {}
    }
}

fn segment_mentions_figure(blocks: &[Block]) -> bool {
    let mut text = String::new();
    for b in blocks {
        block_plain_text(b, &mut text);
    }
    ["如图", "图1", "图2", "图3", "图4", "图①", "图②", "图③", "图④", "图中", "上图", "下图"]
        .iter()
        .any(|needle| text.contains(needle))
}

fn has_deferred_figure_reference(segments: &[Vec<Block>]) -> bool {
    for i in 0..segments.len() {
        if !segment_mentions_figure(&segments[i]) {
            continue;
        }
        if segments[i + 1..].iter().any(|later| contains_figure_block(later)) {
            return true;
        }
    }
    false
}

fn is_section_marker_paragraph(block: &Block) -> bool {
    let Block::Paragraph { content } = block else {
        return false;
    };
    let mut text = String::new();
    block_plain_text(block, &mut text);
    let trimmed = text.trim();
    if !trimmed.starts_with('【') {
        return false;
    }
    let Some(close) = trimmed.find('】') else {
        return false;
    };
    // Match short section markers like `【变式运用】`, `【拓展迁移】`, `【问题解决】`
    // (or `【...】` followed directly by that section's lead text), excluding source tags like `【2025期中】`.
    let inside = &trimmed['【'.len_utf8()..close];
    !inside.is_empty()
        && inside.chars().count() <= 8
        && !inside.chars().any(|c| c.is_ascii_digit())
        && !content.is_empty()
}

/// Partition a reading body into safe, atomic semantic segments when `allow_body_split`
/// is active:
/// 1. Plain calculation question `[heading, Table(Calculations(>=2 bands))]`:
///    each logical calculation row (prompt + all its working rows) forms one atomic segment,
///    with the opening prompt bound to band 0.
/// 2. Reading/example + trailing calculation table `[...prefix, calc_intro, Table(Calculations)]`:
///    the reading example stays intact as segment 0, `calc_intro + band 0` forms segment 1,
///    and remaining logical calculation bands form subsequent segments.
/// 3. Multi-section reading question split at explicit `【...】` section markers, ONLY when
///    no earlier segment references a figure placed in a later segment (protecting shared bottom
///    figure rows like `图1..图4`).
pub(crate) fn semantic_body_segments(reading: &[Block]) -> Option<Vec<Vec<Block>>> {
    if reading.len() < 2 || crate::model::contains_page_break(reading) {
        return None;
    }
    // Never split containers carrying merged data tables or short-question flow bands.
    if reading.iter().any(|b| {
        matches!(
            b,
            Block::Table { value }
                if matches!(
                    value.role,
                    TableRole::FlowGrid | TableRole::ShortFlow | TableRole::QuestionStack
                ) || (value.role == TableRole::Data
                    && value.rows.iter().flatten().any(|c| c.row_span != 1))
        )
    }) {
        return None;
    }

    // Case 1 & 2: reading ends with a plain calculation table preceded by its lead paragraph.
    if let [prefix @ .., lead @ Block::Paragraph { .. }, Block::Table { value: calc }] = reading
        && calc.is_plain_calculation()
        && let Some(bands) = split_calculation_bands(calc)
    {
        if prefix.is_empty() {
            if bands.len() < 2 {
                return None;
            }
            let mut segments = Vec::with_capacity(bands.len());
            let mut iter = bands.into_iter();
            if let Some(first) = iter.next() {
                segments.push(vec![lead.clone(), Block::Table { value: first }]);
            }
            for band in iter {
                segments.push(vec![Block::Table { value: band }]);
            }
            return Some(segments);
        } else if prefix.len() >= 2 {
            let mut segments = Vec::with_capacity(1 + bands.len());
            segments.push(prefix.to_vec());
            let mut iter = bands.into_iter();
            if let Some(first) = iter.next() {
                segments.push(vec![lead.clone(), Block::Table { value: first }]);
            }
            for band in iter {
                segments.push(vec![Block::Table { value: band }]);
            }
            if !has_deferred_figure_reference(&segments) {
                return Some(segments);
            }
        }
    }

    // Case 3: explicit multi-section `【...】` reading/application structure.
    let mut split_points = Vec::new();
    for (idx, block) in reading.iter().enumerate() {
        if idx >= 2 && is_section_marker_paragraph(block) {
            split_points.push(idx);
        }
    }
    if split_points.is_empty() {
        return None;
    }
    let mut segments = Vec::with_capacity(split_points.len() + 1);
    let mut start = 0usize;
    for end in split_points {
        segments.push(reading[start..end].to_vec());
        start = end;
    }
    segments.push(reading[start..].to_vec());
    // Require each segment to carry substantial content (not an isolated bare marker)
    // and never detach prose from a later shared figure row it references.
    if segments.len() < 2
        || segments.iter().any(|seg| {
            seg.is_empty()
                || (seg.len() == 1 && is_section_marker_paragraph(&seg[0]) && {
                    let mut t = String::new();
                    block_plain_text(&seg[0], &mut t);
                    t.trim().chars().count() <= 10
                })
        })
        || has_deferred_figure_reference(&segments)
    {
        return None;
    }
    Some(segments)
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

    #[test]
    fn layout_right_figure_leading_triggers_only_for_overlapping_short_question_after_options() {
        let mut doc = crate::prototype_document();
        doc.questions.truncate(2);
        let fig = doc.questions[0]
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Figure { value } => Some(value.clone()),
                Block::Table { value } => value.rows.iter().flatten().find_map(|c| {
                    c.content.iter().find_map(|b| match b {
                        Block::Figure { value } => Some(value.clone()),
                        _ => None,
                    })
                }),
                _ => None,
            })
            .expect("prototype figure");
        doc.questions[0].kind = crate::QuestionKind::Choice;
        doc.questions[0].answer_lines = 0;
        doc.questions[0].blocks = vec![
            Block::Paragraph { content: vec![Inline::Text { text: "选择：".into(), style: TextStyle::Normal }] },
            Block::Table {
                value: Table {
                    role: TableRole::Options,
                    caption: None,
                    columns_mm: vec![43.75, 43.75, 43.75, 43.75],
                    rows: vec![vec![text_cell("A.1"), text_cell("B.2"), text_cell("C.3"), text_cell("D.4")]],
                },
            },
        ];
        doc.questions[1].kind = crate::QuestionKind::Fill;
        doc.questions[1].answer_lines = 0;
        doc.questions[1].blocks = vec![Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![123.0, 3.0, 49.0],
                rows: vec![vec![
                    text_cell("如图，填空。"),
                    TableCell { content: vec![], column_span: 1, row_span: 1, header: false },
                    TableCell { content: vec![Block::Figure { value: fig }], column_span: 1, row_span: 1, header: false },
                ]],
            },
        }];
        assert!(layout_right_figure_needs_question_leading_at(&doc, 1));
        // Verify DOCX actually raises the right figure's w:before (and isn't consumed by the empty gap cell!)
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(crate::docx_bytes(&doc).unwrap())).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml).unwrap();
        assert!(
            xml.contains("w:before=\"160\""),
            "DOCX right-side figure after overlapping text options must raise w:before to 160 twips (8pt)"
        );

        // Solution questions must NOT be altered (protects excluded solution figure spacing)
        let mut sol = doc.clone();
        sol.questions[1].kind = crate::QuestionKind::Solution;
        assert!(!layout_right_figure_needs_question_leading_at(&sol, 1));

        // Section heading or page break cancels the rule
        let mut headed = doc.clone();
        headed.questions[1].section_heading = Some("二、填空题".into());
        assert!(!layout_right_figure_needs_question_leading_at(&headed, 1));
    }

    #[test]
    fn numeric_unit_binding_protects_units_and_skips_math_variables() {
        let eq_num = crate::parse_mathml("<math><mrow><mi>A</mi><mi>D</mi><mo>=</mo><mn>3</mn></mrow></math>").unwrap();
        let rad_num = crate::parse_mathml("<math><msqrt><mn>18</mn></msqrt></math>").unwrap();
        let eq_var = crate::parse_mathml("<math><mrow><mi>x</mi><mo>=</mo><mi>a</mi></mrow></math>").unwrap();

        let bind_m = [
            crate::Inline::Formula { value: eq_num.clone() },
            crate::Inline::Text { text: " m，".into(), style: crate::TextStyle::Normal },
        ];
        assert_eq!(numeric_unit_binding_len(&bind_m, 0), Some(2));
        assert_eq!(replace_ascii_spaces_with_nbsp(" m，", 2), "\u{00A0}m，");

        let bind_nm = [
            crate::Inline::Formula { value: eq_num.clone() },
            crate::Inline::Text { text: " n mile，".into(), style: crate::TextStyle::Normal },
        ];
        assert_eq!(numeric_unit_binding_len(&bind_nm, 0), Some(7));
        assert_eq!(replace_ascii_spaces_with_nbsp(" n mile，", 7), "\u{00A0}n\u{00A0}mile，");

        let bind_rad_cm = [
            crate::Inline::Formula { value: rad_num },
            crate::Inline::Text { text: " cm.".into(), style: crate::TextStyle::Normal },
        ];
        assert_eq!(numeric_unit_binding_len(&bind_rad_cm, 0), Some(3));

        // Reject italic variable `m`, variable predicate `m 为正整数`, non-numeric formula `x = a`, no-space `m`.
        let italic_m = [
            crate::Inline::Formula { value: eq_num.clone() },
            crate::Inline::Text { text: " m".into(), style: crate::TextStyle::Variable },
        ];
        assert_eq!(numeric_unit_binding_len(&italic_m, 0), None);

        let pred_m = [
            crate::Inline::Formula { value: eq_num.clone() },
            crate::Inline::Text { text: " m 为正整数".into(), style: crate::TextStyle::Normal },
        ];
        assert_eq!(numeric_unit_binding_len(&pred_m, 0), None);

        let var_lhs = [
            crate::Inline::Formula { value: eq_var },
            crate::Inline::Text { text: " m，".into(), style: crate::TextStyle::Normal },
        ];
        assert_eq!(numeric_unit_binding_len(&var_lhs, 0), None);

        let no_space = [
            crate::Inline::Formula { value: eq_num },
            crate::Inline::Text { text: "m，".into(), style: crate::TextStyle::Normal },
        ];
        assert_eq!(numeric_unit_binding_len(&no_space, 0), None);

        // Plain-text numeric + upright unit binding (e.g. `30 n mile`, `1 n mile/h`, `14 cm`).
        assert_eq!(
            bind_plain_numeric_units("且相距30 n mile，离开港口1 h后，长14 cm，宽48 cm."),
            "且相距30\u{00A0}n\u{00A0}mile，离开港口1\u{00A0}h后，长14\u{00A0}cm，宽48\u{00A0}cm."
        );
        assert_eq!(
            bind_plain_numeric_units("（1节=1 n mile/h）的速度航行"),
            "（1节=1\u{00A0}n\u{00A0}mile/h）的速度航行"
        );
        assert_eq!(
            bind_plain_numeric_units("若2 m 为正整数，点A1 m处"),
            "若2 m 为正整数，点A1 m处"
        );
    }
}

/// Word uses a single zero-inset row to keep heterogeneous reading blocks together.
pub(crate) fn needs_question_row(reading: &[Block]) -> bool {
    reading.iter().any(|block| !matches!(block, Block::Paragraph { .. } | Block::Formula { .. } | Block::Caption { .. }))
}

fn ends_with_numeric_value(math: &crate::Math) -> bool {
    use crate::{Math, MathTokenKind};
    match math {
        Math::Token {
            role: MathTokenKind::Number,
            text,
            ..
        } => {
            let t = text.trim();
            !t.is_empty()
                && t.chars().any(|c| c.is_ascii_digit())
                && t.chars().all(|c| c.is_ascii_digit() || c == '.')
        }
        Math::Row { children } => children
            .iter()
            .rev()
            .find(|child| !matches!(child, Math::Space { .. }))
            .is_some_and(ends_with_numeric_value),
        Math::Radical { value, .. } => ends_with_numeric_value(value),
        Math::Fraction {
            numerator,
            denominator,
        } => ends_with_numeric_value(numerator) && ends_with_numeric_value(denominator),
        _ => false,
    }
}

fn upright_inline_text(inline: &crate::Inline) -> Option<&str> {
    match inline {
        crate::Inline::Text {
            text,
            style: crate::TextStyle::Normal | crate::TextStyle::Unit,
        } => Some(text.as_str()),
        crate::Inline::StyledText { text, formatting }
            if !formatting.italic && formatting.script == crate::TextScript::Normal =>
        {
            Some(text.as_str())
        }
        _ => None,
    }
}

fn match_space_unit_prefix(text: &str) -> Option<usize> {
    let first_ch = text.chars().next()?;
    if first_ch != ' ' && first_ch != '\u{00A0}' {
        return None;
    }
    let lead_len = first_ch.len_utf8();
    let rest = &text[lead_len..];
    // Multi-character units ordered longest-first (case-sensitive).
    const MULTI_UNITS: &[&str] = &[
        "n mile/h", "n mile", "km/h", "m/s", "cm²", "m²", "mm²", "dm²", "km²", "cm³", "m³",
        "mm", "cm", "dm", "km", "kg", "mg", "min", "mL", "ml",
    ];
    for unit in MULTI_UNITS {
        if let Some(after) = rest.strip_prefix(unit) {
            if after
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric())
            {
                return Some(lead_len + unit.len());
            }
        }
    }
    // Single-letter upright units require clean non-variable boundary context.
    const SINGLE_UNITS: &[&str] = &["m", "g", "s", "h", "t", "L"];
    for unit in SINGLE_UNITS {
        if let Some(after) = rest.strip_prefix(unit) {
            let next_after = after.chars().next();
            if next_after.is_some_and(|c| c.is_ascii_alphanumeric()) {
                continue;
            }
            let first_non_ws = after.trim_start().chars().next();
            let looks_like_variable = first_non_ws.is_some_and(|c| {
                matches!(
                    c,
                    '为' | '的' | '是' | '满' | '取' | '值' | '等' | '大' | '小' | '表' | '代'
                        | '=' | '<' | '>' | '≤' | '≥' | '≠' | '+' | '-' | '−' | '×' | '÷'
                )
            });
            if !looks_like_variable {
                return Some(lead_len + unit.len());
            }
        }
    }
    None
}

/// If `content[formula_index]` is a formula ending in a numeric value and
/// `content[formula_index + 1]` begins with a space followed by an unambiguous
/// upright physical/geometric unit (e.g. ` m`, ` cm`, ` n mile`, ` km/h`),
/// return the byte length of that leading space + unit prefix in the next
/// inline's text so DOCX/HTML/measurement keep the number and unit together.
pub(crate) fn numeric_unit_binding_len(
    content: &[crate::Inline],
    formula_index: usize,
) -> Option<usize> {
    let crate::Inline::Formula { value } = content.get(formula_index)? else {
        return None;
    };
    if !ends_with_numeric_value(value) {
        return None;
    }
    let next_text = upright_inline_text(content.get(formula_index + 1)?)?;
    match_space_unit_prefix(next_text)
}

/// Bind plain-text numeric literals followed by an upright physical/geometric
/// unit (e.g. `30 n mile`, `14 cm`, `1 h`) with non-breaking spaces (`U+00A0`)
/// so line wraps do not orphan the unit at the start of the next line.
pub(crate) fn bind_plain_numeric_units(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.as_bytes().contains(&b' ') {
        return std::borrow::Cow::Borrowed(text);
    }
    let bytes = text.as_bytes();
    let mut out: Option<String> = None;
    let mut last_copied = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b' ' && i > 0 && bytes[i - 1].is_ascii_digit() {
            // Walk back across the numeric token to ensure it is not part of an
            // ASCII identifier like `A1` or `x2`.
            let mut num_start = i;
            while num_start > 0 && (bytes[num_start - 1].is_ascii_digit() || bytes[num_start - 1] == b'.') {
                num_start -= 1;
            }
            let preceded_by_ascii_alpha =
                num_start > 0 && bytes[num_start - 1].is_ascii_alphabetic();
            if !preceded_by_ascii_alpha
                && let Some(unit_len) = match_space_unit_prefix(&text[i..])
            {
                let buf = out.get_or_insert_with(|| String::with_capacity(text.len() + 8));
                buf.push_str(&text[last_copied..i]);
                for ch in text[i..i + unit_len].chars() {
                    buf.push(if ch == ' ' { '\u{00A0}' } else { ch });
                }
                i += unit_len;
                last_copied = i;
                continue;
            }
        }
        i += 1;
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&text[last_copied..]);
            std::borrow::Cow::Owned(buf)
        }
        None => std::borrow::Cow::Borrowed(text),
    }
}

pub(crate) fn formula_trailing_punct_len(
    content: &[crate::Inline],
    formula_index: usize,
) -> Option<usize> {
    let crate::Inline::Formula { .. } = content.get(formula_index)? else {
        return None;
    };
    if numeric_unit_binding_len(content, formula_index).is_some() {
        return None;
    }
    let next = content.get(formula_index + 1)?;
    let text = upright_inline_text(next)?;
    if let crate::Inline::StyledText { formatting, .. } = next
        && (formatting.bold || formatting.underline || formatting.size_pt.is_some())
    {
        return None;
    }
    let mut chars = text.chars();
    let first = chars.next()?;
    if !matches!(
        first,
        '.' | '。' | ',' | '，' | ';' | '；' | ':' | '：' | '!' | '！' | '?' | '？'
    ) {
        return None;
    }
    if first == '.'
        && let Some(second) = chars.next()
        && (second == '.' || second.is_ascii_digit())
    {
        return None;
    }
    Some(first.len_utf8())
}

pub(crate) fn replace_ascii_spaces_with_nbsp(text: &str, prefix_bytes: usize) -> String {
    let split = prefix_bytes.min(text.len());
    let mut out = String::with_capacity(text.len() + 4);
    for ch in text[..split].chars() {
        if ch == ' ' {
            out.push('\u{00A0}');
        } else {
            out.push(ch);
        }
    }
    out.push_str(&text[split..]);
    out
}
