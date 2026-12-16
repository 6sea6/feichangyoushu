//! Shared multi-question diagram row rules (`shared-row`, `side-to-shared-row`,
//! `independent-side-and-shared-row`) and page-boundary row reopening helpers.

use super::{CandidateForm, ProposedCandidate, QuestionLayoutRule, RuleContext};
use crate::{
    Block, ExportDocument, ExportQuestion, QuestionKind, Table, TableRole,
    anatomy::{
        DocumentAnatomy, SingleFigureAnatomy, cell, plain_neighbour, resize_blocks, same_context,
    },
};
use math_bank_core::print_rules::PrintMetrics;
use math_bank_core::print_rules::short_figure_rows::{MAX_SHARED_PICTURES, MAX_SHARED_SPAN};
use std::collections::HashMap;

pub(crate) struct SharedRowRule;

impl QuestionLayoutRule for SharedRowRule {
    fn id(&self) -> &'static str {
        "shared-row"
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
        let n = ctx.doc.questions.len();
        let mut owners = vec![anchor];
        for end in anchor + 2..=(anchor + MAX_SHARED_SPAN).min(n) {
            let j = end - 1;
            if ctx.blocked[j]
                || !same_context(ctx.doc, anchor, j)
                || ctx.doc.questions[j].starts_new_page()
            {
                break;
            }
            if ctx.anatomy.single.contains_key(&j) {
                if owners.len() == MAX_SHARED_PICTURES { break; }
                owners.push(j);
            } else if !plain_neighbour(&ctx.doc.questions[j]) {
                break;
            }
            if owners.len() >= 2 && ctx.anatomy.single.contains_key(&j) {
                out.push(ProposedCandidate {
                    first: anchor,
                    end,
                    form: CandidateForm::Shared(owners.clone()),
                });
            }
        }

        if !ctx.doc.layout_spec.allow_neighbour_borrowing {
            return;
        }

        // Compose a local band with a proposed following shared row.
        let mut owners = Vec::new();
        for end in anchor + 2..=(anchor + 1 + MAX_SHARED_SPAN).min(n) {
            let j = end - 1;
            if ctx.blocked[j]
                || !same_context(ctx.doc, anchor, j)
                || ctx.doc.questions[j].starts_new_page()
            {
                break;
            }
            if ctx.anatomy.single.contains_key(&j) {
                if owners.len() == MAX_SHARED_PICTURES { break; }
                owners.push(j);
            } else if !plain_neighbour(&ctx.doc.questions[j]) {
                break;
            }
            if owners.len() >= 2 && ctx.anatomy.single.contains_key(&j) {
                if let Some(form) =
                    linked_shared(ctx.doc, ctx.anatomy, ctx.metrics, anchor, end, &owners)
                {
                    out.push(ProposedCandidate {
                        first: anchor,
                        end,
                        form,
                    });
                    out.push(ProposedCandidate {
                        first: anchor,
                        end,
                        form: CandidateForm::IndependentShared(owners.clone()),
                    });
                }
            }
        }
    }
}

pub(crate) fn linked_shared(
    doc: &ExportDocument,
    anatomy: &DocumentAnatomy,
    metrics: &(impl PrintMetrics + ?Sized),
    first: usize,
    end: usize,
    owners: &[usize],
) -> Option<CandidateForm> {
    if doc.inline_teacher()
        || !doc.layout_spec.allow_neighbour_borrowing
        || owners.len() < 2
        || owners.first().copied() != Some(first + 1)
    {
        return None;
    }
    if doc.questions[first..end].iter().enumerate().any(|(offset, q)| {
        q.kind == QuestionKind::Solution
            || !q.allow_neighbour_flow
            || q.tail_policy != crate::TailPolicy::AutoFigures
            || q.answer_lines > 0
            || q.starts_new_page()
            || !same_context(doc, first, first + offset)
    }) {
        return None;
    }
    let mut draft = doc.clone();
    let shared = super::materialize_questions(
        doc,
        anatomy,
        metrics,
        first + 1,
        end,
        &CandidateForm::Shared(owners.to_vec()),
        false,
        false,
    )?;
    draft.questions[first + 1..end].clone_from_slice(&shared);
    draft.questions[first] = super::materialize_questions(
        doc,
        anatomy,
        metrics,
        first,
        first + 1,
        &CandidateForm::Whole,
        false,
        false,
    )?
    .remove(0);
    let flow =
        crate::short_flow::candidate_including(&draft, first, first, first + 2, first + 2, metrics)?;
    if flow.first != first || flow.count != 2 {
        return None;
    }
    Some(CandidateForm::LinkedShared {
        owners: owners.to_vec(),
        flow: Box::new(flow),
    })
}

pub(crate) fn apply_shared_row(
    result: &mut [ExportQuestion],
    first: usize,
    owners: &[usize],
    anatomy: &DocumentAnatomy,
    doc: &ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<()> {
    let body_width = doc.layout_spec.body_width_mm();
    let row_gap = doc.layout_spec.figure_row_gap_mm;
    let widths = owners
        .iter()
        .map(|i| anatomy.single.get(i).map(|p| p.width))
        .collect::<Option<Vec<_>>>()?;
    let units = owners
        .iter()
        .map(|i| anatomy.units.get(i).copied())
        .collect::<Option<Vec<_>>>()?;
    // Keep all automatic diagrams inside their allocated cells. Try the
    // largest permitted whole-percent scale only when their native widths
    // plus the three (or fewer) gutters exceed the text column.
    let picture_width = body_width - row_gap * (owners.len() - 1) as f64;
    let scale = ((100. * picture_width / widths.iter().sum::<f64>()) + 1e-8).floor().min(100.) as u8;
    if scale < doc.layout_spec.auto_picture_scale_range.0 || (scale < 100 && owners.len() < MAX_SHARED_PICTURES) {
        return None;
    }
    let widths = widths.iter().map(|w| w * f64::from(scale) / 100.).collect::<Vec<_>>();
    let columns =
        math_bank_core::print_rules::figure_size::spread_figure_columns_with_gap_mm(&widths, &units, body_width, row_gap)?;
    let mut row = Vec::new();
    let mut grid = Vec::new();
    for (offset, q) in result.iter_mut().enumerate() {
        if !owners.contains(&(first + offset)) {
            q.blocks = resize_blocks(&q.blocks, body_width, metrics)?;
        }
    }
    for (i, owner) in owners.iter().enumerate() {
        let p = &anatomy.single[owner];
        result[*owner - first].blocks = resize_blocks(&p.text, body_width, metrics)?;
        if i > 0 {
            grid.push(row_gap);
            row.push(cell(vec![]));
        }
        grid.push(columns[i]);
        row.push(cell(p.scaled(scale).picture));
    }
    result[0].figure_group_start = true;
    result[0].keep_figure_group = true;
    result.last_mut()?.figure_group_end = true;
    result.last_mut()?.blocks.push(Block::Table {
        value: Table {
            role: TableRole::Figures,
            caption: None,
            columns_mm: grid,
            rows: vec![row],
        },
    });
    Some(())
}

pub(crate) fn page_row_candidate(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<(ExportDocument, u8)> {
    if !(2..=MAX_SHARED_SPAN).contains(&(end - first)) || document.inline_teacher() {
        return None;
    }
    let (mut start, mut stop) = (first, end);
    loop {
        let previous = (start, stop);
        for f in &document.short_flows {
            if f.first < stop && f.first + f.count > start {
                start = start.min(f.first);
                stop = stop.max(f.first + f.count);
            }
        }
        let mut at = 0;
        while at < document.questions.len() {
            let mut next = at + 1;
            if document.questions[at].figure_group_start {
                while next < document.questions.len() && !document.questions[next - 1].figure_group_end {
                    next += 1;
                }
            }
            if at < stop && next > start {
                start = start.min(at);
                stop = stop.max(next);
            }
            at = next;
        }
        if previous == (start, stop) {
            break;
        }
    }
    if stop - start > 8 {
        return None;
    }
    let units = original
        .auto_figures
        .iter()
        .map(|a| (a.question, a.horizontal_units))
        .collect::<HashMap<_, _>>();
    let mut candidate = document.clone();
    let mut part_map = HashMap::new();
    let mut owners = Vec::new();
    for i in start..stop {
        let current = &document.questions[i];
        let q = &original.questions[i];
        if !current.allow_neighbour_flow
            || current.tail_policy != crate::TailPolicy::AutoFigures
            || current.kind == QuestionKind::Solution
            || current.answer_lines > 0
            || current.starts_new_page()
            || !same_context(document, first, i)
        {
            return None;
        }
        let mut restored = q.clone();
        restored.figure_group_start = false;
        restored.figure_group_end = false;
        restored.keep_figure_group = false;
        restored.trim_figure_tail = false;
        restored.spacing_reduction = current.spacing_reduction;
        restored.compact_spacing = current.compact_spacing;
        if units.contains_key(&i) {
            part_map.insert(i, SingleFigureAnatomy::parse(&restored)?);
            if first <= i && i < end {
                owners.push(i);
            }
        } else if first <= i && i < end && !plain_neighbour(&restored) {
            return None;
        }
        candidate.questions[i] = restored;
    }
    if !(2..=MAX_SHARED_PICTURES).contains(&owners.len())
        || owners.first().copied() != Some(first)
        || owners.last().copied() != Some(end - 1)
    {
        return None;
    }
    candidate
        .short_flows
        .retain(|f| f.first >= stop || f.first + f.count <= start);
    let anatomy = DocumentAnatomy::from_parts(document.questions.len(), part_map, units);
    let qs = super::materialize_questions(
        &candidate,
        &anatomy,
        metrics,
        first,
        end,
        &CandidateForm::Shared(owners),
        false,
        false,
    )?;
    let mut restored = Vec::new();
    for i in start..stop {
        if i < first || i >= end {
            let form = if anatomy.single.contains_key(&i) {
                &CandidateForm::Whole
            } else {
                &CandidateForm::Keep
            };
            restored.push((
                i,
                super::materialize_questions(&candidate, &anatomy, metrics, i, i + 1, form, false, false)?
                    .remove(0),
            ));
        }
    }
    candidate.questions[first..end].clone_from_slice(&qs);
    for (i, q) in restored {
        candidate.questions[i] = q;
    }
    Some((candidate, document.layout_spec.auto_picture_scale_range.1))
}
