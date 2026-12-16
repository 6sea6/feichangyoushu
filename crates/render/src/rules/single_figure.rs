//! Single-question automatic diagram placement rules (`question-right`, `options-right`, `picture-below`)
//! and page-boundary side-panel reopening helpers.

use super::{
    CandidateForm, ProposedCandidate, QuestionLayoutRule, RuleContext, standalone_row_allowed,
};
use crate::{
    Block, ExportDocument, ExportQuestion, PrintLayoutSpec, QuestionKind, Table, TableRole,
    anatomy::{
        DocumentAnatomy, SingleFigureAnatomy, cell, plain_neighbour, resize_blocks, same_context,
    },
};
use math_bank_core::print_rules::PrintMetrics;
use std::collections::HashMap;

pub(crate) struct SingleFigureRule;

impl QuestionLayoutRule for SingleFigureRule {
    fn id(&self) -> &'static str {
        "single-figure"
    }

    fn propose(
        &self,
        ctx: &RuleContext<'_>,
        anchor: usize,
        out: &mut Vec<ProposedCandidate>,
    ) {
        if !ctx.anatomy.single.contains_key(&anchor) {
            return;
        }
        for form in [
            CandidateForm::Whole,
            CandidateForm::Options,
            CandidateForm::Below,
        ] {
            out.push(ProposedCandidate {
                first: anchor,
                end: anchor + 1,
                form,
            });
        }
    }
}

pub(crate) fn materialize_below(
    parts: &SingleFigureAnatomy,
    spec: &PrintLayoutSpec,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Vec<Block>> {
    let body_width = spec.body_width_mm();
    if !standalone_row_allowed(parts.width, body_width) {
        return None;
    }
    let mut body = resize_blocks(&parts.text, body_width, metrics)?;
    body.push(Block::Table {
        value: Table {
            role: TableRole::Figures,
            caption: None,
            columns_mm: vec![body_width],
            rows: vec![vec![cell(parts.picture.clone())]],
        },
    });
    Some(body)
}

pub(crate) fn materialize_side(
    question: &ExportQuestion,
    parts: &SingleFigureAnatomy,
    options_mode: bool,
    spec: &PrintLayoutSpec,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Vec<Block>> {
    let body_width = spec.body_width_mm();
    let left_width = body_width - parts.width - spec.side_gap_mm;
    let split = if options_mode {
        parts
            .text
            .iter()
            .position(|b| matches!(b, Block::Table { value } if value.role == TableRole::Options))?
    } else {
        0
    };
    // The prose minimum applies when prose is narrowed. With a full-width stem
    // and only options beside the image, their measured atomic widths decide
    // feasibility instead.
    let options_only = options_mode
        && parts.text[split..]
            .iter()
            .all(|b| matches!(b, Block::Table { value } if value.role == TableRole::Options));
    let prose_min = if question.kind == QuestionKind::Solution {
        spec.min_solution_prose_mm
    } else {
        spec.min_side_prose_mm
    };
    if left_width <= 4.0 || !options_only && (parts.width > 80.0 || left_width < prose_min) {
        return None;
    }
    let mut body = resize_blocks(&parts.text[..split], body_width, metrics)?;
    let left = resize_blocks(&parts.text[split..], left_width, metrics)?;
    // Preserve the same atomic picture/caption panel as normal preparation;
    // flattening it loses the Word pagination unit.
    let panel = Block::Table {
        value: Table {
            role: TableRole::Figures,
            caption: None,
            columns_mm: vec![parts.width],
            rows: vec![vec![cell(parts.picture.clone())]],
        },
    };
    body.push(Block::Table {
        value: Table {
            role: TableRole::Layout,
            caption: None,
            columns_mm: vec![left_width, spec.side_gap_mm, parts.width],
            rows: vec![vec![cell(left), cell(vec![]), cell(vec![panel])]],
        },
    });
    Some(body)
}

/// Reopen a complete automatic group at the page boundary so each owner gets
/// its original diagram and caption in its own reading unit.
pub(crate) fn page_side_candidate(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ExportDocument> {
    page_side_candidate_with_form(document, original, first, end, metrics, CandidateForm::Whole)
}

pub(crate) fn page_options_side_candidate(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ExportDocument> {
    page_side_candidate_with_form(
        document,
        original,
        first,
        end,
        metrics,
        CandidateForm::Options,
    )
}

fn page_side_candidate_with_form(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &(impl PrintMetrics + ?Sized),
    side_form: CandidateForm,
) -> Option<ExportDocument> {
    if document.inline_teacher()
        || !(1..=4).contains(&(end - first))
        || document
            .short_flows
            .iter()
            .any(|flow| flow.first < end && flow.first + flow.count > first)
    {
        return None;
    }
    let units = original
        .auto_figures
        .iter()
        .map(|a| (a.question, a.horizontal_units))
        .collect::<HashMap<_, _>>();
    if !units.contains_key(&first) {
        return None;
    }
    let mut candidate = document.clone();
    let mut part_map = HashMap::new();
    for index in first..end {
        let current = &document.questions[index];
        if !current.allow_neighbour_flow
            || current.kind == QuestionKind::Solution
            || current.tail_policy != crate::TailPolicy::AutoFigures
            || current.answer_lines != 0
            || current.starts_new_page()
            || !same_context(document, first, index)
        {
            return None;
        }
        let mut restored = original.questions[index].clone();
        restored.spacing_reduction = current.spacing_reduction;
        restored.compact_spacing = current.compact_spacing;
        restored.trim_figure_tail = false;
        if units.contains_key(&index) {
            part_map.insert(index, SingleFigureAnatomy::parse(&restored)?);
        } else if !plain_neighbour(&restored) {
            return None;
        }
        candidate.questions[index] = restored;
    }
    let anatomy = DocumentAnatomy::from_parts(document.questions.len(), part_map, units);
    let mut questions = Vec::with_capacity(end - first);
    for index in first..end {
        let form = if anatomy.single.contains_key(&index) {
            &side_form
        } else {
            &CandidateForm::Keep
        };
        questions.extend(super::materialize_questions(
            &candidate, &anatomy, metrics, index, index + 1, form, false, false,
        )?);
    }
    candidate.questions[first..end].clone_from_slice(&questions);
    Some(candidate)
}
