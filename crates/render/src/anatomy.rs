//! Immutable structural anatomy of [`ExportQuestion`]s for layout rule generation.
//!
//! Parses each question once into canonical stem/options (`text`) and diagram (`picture` /
//! `items`) components, storing original physical figure dimensions so candidate rules and
//! page-tail trials never repeatedly deconstruct `Block::Table` trees or accumulate floating-point
//! scaling drift.

use crate::{Block, ExportDocument, ExportQuestion, QuestionKind, Table, TableCell, TableRole};
use math_bank_core::print_rules::PrintMetrics;
use std::collections::HashMap;

#[inline]
pub(crate) fn cell(content: Vec<Block>) -> TableCell {
    TableCell {
        content,
        column_span: 1,
        row_span: 1,
        header: false,
    }
}

pub(crate) fn picture_content(body: &[Block], out: &mut Vec<Block>) -> bool {
    for block in body {
        match block {
            Block::Figure { .. } | Block::Caption { .. } => out.push(block.clone()),
            Block::Table { value }
                if value.role == TableRole::Figures && value.caption.is_none() =>
            {
                for cell in value.rows.iter().flatten() {
                    if cell.row_span != 1 || !picture_content(&cell.content, out) {
                        return false;
                    }
                }
            }
            _ => return false,
        }
    }
    true
}

pub(crate) fn text_allowed(body: &[Block]) -> bool {
    body.iter().all(|block| match block {
        Block::Paragraph { content } => !crate::short_flow::heading(content),
        Block::Formula { .. } => true,
        Block::Table { value } => {
            value.role == TableRole::Options
                && value.caption.is_none()
                && !value.is_picture_options()
        }
        _ => false,
    })
}

pub(crate) fn plain_neighbour(question: &ExportQuestion) -> bool {
    question.allow_neighbour_flow
        && !question.starts_new_page()
        && question.answer_lines == 0
        && text_allowed(&question.blocks)
}

#[inline]
pub(crate) fn same_context(document: &ExportDocument, a: usize, b: usize) -> bool {
    let left = &document.questions[a];
    let right = &document.questions[b];
    left.kind == right.kind && left.flow_context == right.flow_context
}

pub(crate) fn resize_blocks(
    body: &[Block],
    width: f64,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Vec<Block>> {
    body.iter()
        .map(|block| match block {
            Block::Table { value } if value.role == TableRole::Options => Some(Block::Table {
                value: crate::short_flow::resize_options(value, width, metrics)?,
            }),
            _ => Some(block.clone()),
        })
        .collect()
}

/// Immutable single-diagram decomposition of a question (or a multi-image side panel neighbour).
#[derive(Clone, Debug)]
pub(crate) struct SingleFigureAnatomy {
    pub text: Vec<Block>,
    pub picture: Vec<Block>,
    pub width: f64,
    pub height: f64,
}

impl SingleFigureAnatomy {
    pub fn parse(question: &ExportQuestion) -> Option<Self> {
        let mut text = question.blocks.clone();
        // A free automatic diagram can precede the options. Keep the prose and
        // option order while exposing the same diagram to normal layout rules.
        let options = if matches!(
            text.last(),
            Some(Block::Table { value })
                if value.role == TableRole::Options
                    && value.caption.is_none()
                    && !value.is_picture_options()
        ) {
            text.pop()
        } else {
            None
        };
        let mut picture = Vec::new();
        if let Some(Block::Table { value }) = text.last() {
            if value.role == TableRole::Layout
                && value.columns_mm.len() == 3
                && value.rows.len() == 1
                && value.rows[0].len() == 3
                && value.rows[0][1].content.is_empty()
                && value.rows[0]
                    .iter()
                    .all(|c| c.row_span == 1 && c.column_span == 1)
            {
                if !picture_content(&value.rows[0][2].content, &mut picture) {
                    return None;
                }
                let left = value.rows[0][0].content.clone();
                text.pop();
                text.extend(left);
            } else if value.role == TableRole::Figures {
                if !picture_content(&[text.last()?.clone()], &mut picture) {
                    return None;
                }
                text.pop();
            } else {
                return None;
            }
        } else {
            if matches!(text.last(), Some(Block::Caption { .. })) {
                picture.insert(0, text.pop()?);
            }
            if matches!(text.last(), Some(Block::Figure { .. })) {
                picture.insert(0, text.pop()?);
            } else {
                return None;
            }
        }
        text.extend(options);
        if !text_allowed(&text)
            || picture
                .iter()
                .filter(|b| matches!(b, Block::Figure { .. }))
                .count()
                != 1
        {
            return None;
        }
        let (width, height) = picture.iter().find_map(|block| {
            if let Block::Figure { value } = block {
                Some((value.width_mm, value.height_mm))
            } else {
                None
            }
        })?;
        Some(Self {
            text,
            picture,
            width,
            height,
        })
    }

    /// A multi-picture side panel is not a free shared-row candidate, but may keep its
    /// vertical panel alongside a preceding tall automatic panel (`prefix_neighbour`).
    pub fn parse_multi_side(question: &ExportQuestion) -> Option<Self> {
        if question.tail_policy != crate::TailPolicy::AutoFigures {
            return None;
        }
        let [Block::Table { value }] = question.blocks.as_slice() else {
            return None;
        };
        if value.role != TableRole::Layout
            || value.caption.is_some()
            || value.columns_mm.len() != 3
            || value.rows.len() != 1
            || value.rows[0].len() != 3
            || !value.rows[0][1].content.is_empty()
            || value.rows[0]
                .iter()
                .any(|c| c.row_span != 1 || c.column_span != 1)
        {
            return None;
        }
        let row = &value.rows[0];
        let mut flat = Vec::new();
        if !text_allowed(&row[0].content)
            || !picture_content(&row[2].content, &mut flat)
            || flat
                .iter()
                .filter(|b| matches!(b, Block::Figure { .. }))
                .count()
                < 2
        {
            return None;
        }
        Some(Self {
            text: row[0].content.clone(),
            picture: row[2].content.clone(),
            width: value.columns_mm[2],
            height: 0.0,
        })
    }

    /// Idempotent scaling from base physical dimensions (`scale_pct` in percent, e.g. `90..=115`).
    #[allow(dead_code)]
    pub fn scaled(&self, scale_pct: u8) -> Self {
        if scale_pct == 100 {
            return self.clone();
        }
        let factor = f64::from(scale_pct) / 100.0;
        let mut picture = self.picture.clone();
        for block in &mut picture {
            if let Block::Figure { value } = block {
                value.width_mm = self.width * factor;
                value.height_mm = self.height * factor;
            }
        }
        Self {
            text: self.text.clone(),
            picture,
            width: self.width * factor,
            height: self.height * factor,
        }
    }
}

/// Immutable multi-diagram (2..=4 items) decomposition of a question.
#[derive(Clone, Debug)]
pub(crate) struct MultiFigureAnatomy {
    pub text: Vec<Block>,
    pub items: Vec<Vec<Block>>,
    pub after: Vec<Block>,
}

fn panel_items(
    body: &[Block],
    items: &mut Vec<Vec<Block>>,
    after: &mut Vec<Block>,
    root: bool,
) -> Option<()> {
    let mut at = 0;
    while at < body.len() {
        match &body[at] {
            Block::Figure { .. } => {
                if !after.is_empty() {
                    return None;
                }
                let mut item = vec![body[at].clone()];
                if matches!(body.get(at + 1), Some(Block::Caption { .. })) {
                    at += 1;
                    item.push(body[at].clone());
                }
                items.push(item);
            }
            Block::Table { value }
                if value.role == TableRole::Figures && value.caption.is_none() =>
            {
                if !after.is_empty() {
                    return None;
                }
                for cell in value.rows.iter().flatten() {
                    if cell.row_span != 1 || cell.column_span != 1 || cell.header {
                        return None;
                    }
                    panel_items(&cell.content, items, after, false)?;
                }
            }
            Block::Caption { .. } if root => after.push(body[at].clone()),
            _ => return None,
        }
        at += 1;
    }
    Some(())
}

impl MultiFigureAnatomy {
    pub fn parse(question: &ExportQuestion) -> Option<Self> {
        if question.tail_policy != crate::TailPolicy::AutoFigures
            || question.answer_lines > 0
            || question.starts_new_page()
            || question.figure_group_start
            || question.figure_group_end
        {
            return None;
        }
        let (mut text, mut picture) = (question.blocks.clone(), Vec::new());
        if let Some(Block::Table { value }) = text
            .last()
            .filter(|b| matches!(b, Block::Table { value } if value.role == TableRole::Layout))
        {
            if value.caption.is_some()
                || value.columns_mm.len() != 3
                || value.rows.len() != 1
                || value.rows[0].len() != 3
                || !value.rows[0][1].content.is_empty()
                || value.rows[0]
                    .iter()
                    .any(|c| c.column_span != 1 || c.row_span != 1 || c.header)
            {
                return None;
            }
            picture = value.rows[0][2].content.clone();
            let left = value.rows[0][0].content.clone();
            text.pop();
            text.extend(left);
        } else {
            while matches!(
                text.last(),
                Some(
                    Block::Figure { .. }
                        | Block::Caption { .. }
                        | Block::Table {
                            value: Table {
                                role: TableRole::Figures,
                                ..
                            }
                        }
                )
            ) {
                picture.insert(0, text.pop()?);
            }
        }
        if text.is_empty()
            || !text_allowed(&text)
            || text.iter().any(|b| {
                matches!(b, Block::Paragraph { content } if crate::solution_intro::section_heading(content))
            })
        {
            return None;
        }
        let (mut items, mut after) = (Vec::new(), Vec::new());
        panel_items(&picture, &mut items, &mut after, true)?;
        (2..=4).contains(&items.len()).then_some(Self { text, items, after })
    }

    #[inline]
    pub fn item_width(item: &[Block]) -> f64 {
        match &item[0] {
            Block::Figure { value } => value.width_mm,
            _ => unreachable!(),
        }
    }
}

/// Pre-parsed structural index for a document or scoped window.
pub(crate) struct DocumentAnatomy {
    pub single: HashMap<usize, SingleFigureAnatomy>,
    pub multi: HashMap<usize, MultiFigureAnatomy>,
    pub multi_side: HashMap<usize, SingleFigureAnatomy>,
    pub units: HashMap<usize, usize>,
    pub sections: Vec<usize>,
}

impl DocumentAnatomy {
    pub fn analyze(
        document: &ExportDocument,
        scope: Option<(usize, usize)>,
        mut solution_separated: impl FnMut(usize) -> bool,
    ) -> Self {
        let in_scope = |i: usize| scope.is_none_or(|(first, end)| i >= first && i < end);
        let multi = if document.inline_teacher() {
            HashMap::new()
        } else {
            document
                .questions
                .iter()
                .enumerate()
                .filter_map(|(i, q)| {
                    if !in_scope(i) {
                        return None;
                    }
                    let parsed = MultiFigureAnatomy::parse(q)?;
                    if q.kind == QuestionKind::Solution && !solution_separated(i) {
                        return None;
                    }
                    Some((i, parsed))
                })
                .collect()
        };
        let single: HashMap<usize, SingleFigureAnatomy> = document
            .auto_figures
            .iter()
            .filter(|a| in_scope(a.question))
            .filter_map(|a| {
                SingleFigureAnatomy::parse(&document.questions[a.question]).map(|p| (a.question, p))
            })
            .collect();
        let multi_side = if document.inline_teacher() {
            HashMap::new()
        } else {
            document
                .questions
                .iter()
                .enumerate()
                .filter_map(|(i, q)| {
                    if !in_scope(i) || single.contains_key(&i) {
                        return None;
                    }
                    SingleFigureAnatomy::parse_multi_side(q).map(|p| (i, p))
                })
                .collect()
        };
        let units = document
            .auto_figures
            .iter()
            .map(|a| (a.question, a.horizontal_units))
            .collect();
        let mut section = 0;
        let sections = (0..document.questions.len())
            .map(|i| {
                if i > 0 && !same_context(document, i - 1, i) {
                    section += 1;
                }
                section
            })
            .collect();
        Self {
            single,
            multi,
            multi_side,
            units,
            sections,
        }
    }

    pub fn from_parts(
        question_count: usize,
        single: HashMap<usize, SingleFigureAnatomy>,
        units: HashMap<usize, usize>,
    ) -> Self {
        Self {
            single,
            multi: HashMap::new(),
            multi_side: HashMap::new(),
            units,
            sections: vec![0; question_count],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_figure_anatomy_parses_and_scales_idempotently_without_drift() {
        let doc = crate::prototype_document();
        let anatomy = SingleFigureAnatomy::parse(&doc.questions[0]).unwrap();
        let base_w = anatomy.width;
        let base_h = anatomy.height;
        let shrunk = anatomy.scaled(90);
        let grown = anatomy.scaled(115);
        let restored = anatomy.scaled(100);
        assert!((shrunk.width - base_w * 0.9).abs() < 1e-12);
        assert!((grown.height - base_h * 1.15).abs() < 1e-12);
        assert_eq!(restored.width, base_w);
        assert_eq!(restored.height, base_h);
    }
}
