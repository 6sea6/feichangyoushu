//! Bounded frontier DP solver over pluggable layout candidates (`crates/render/src/rules/`).
//! Search states contain only dual-reader cursors, costs, and backlinks — never document copies.

use super::*;
use crate::{
    PrintLayoutSpec, QuestionKind, ShortQuestionFlow,
    anatomy::{DocumentAnatomy, plain_neighbour},
    rules::{
        CandidateForm, ProposedCandidate, RuleContext, RuleRegistry, local_flow,
        materialize_questions, shared_row, single_figure, solution_layout,
        standalone_row_allowed,
    },
};
use std::collections::{BTreeMap, HashMap, HashSet};

const STATE_LIMIT: usize = 256;
const ARENA_LIMIT: usize = 131_072;

pub(super) fn relax_solutions(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    solution_layout::relax_solutions(document, metrics, office)
}

pub(super) use crate::rules::solution_layout::page_side_candidates as solution_side_candidates;

pub(super) fn recover_solutions(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Value {
    solution_layout::recover_solutions(document, metrics)
}

pub(super) fn rebuild_pair(
    document: &ExportDocument,
    flow: &ShortQuestionFlow,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ShortQuestionFlow> {
    local_flow::rebuild_pair(document, flow, metrics)
}

pub(super) fn page_row_candidate(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<(ExportDocument, u8)> {
    shared_row::page_row_candidate(document, original, first, end, metrics)
}

pub(super) fn page_side_candidate(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ExportDocument> {
    single_figure::page_side_candidate(document, original, first, end, metrics)
}

pub(super) fn page_options_side_candidate(
    document: &ExportDocument,
    original: &ExportDocument,
    first: usize,
    end: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ExportDocument> {
    single_figure::page_options_side_candidate(document, original, first, end, metrics)
}

fn full_width_answer(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| match b {
        Block::Paragraph { content } => matches!(
            content.last(),
            Some(
                Inline::AnswerSlot {
                    parentheses: Some(_),
                    ..
                } | Inline::AnswerSlot {
                    right_align: Some(_),
                    ..
                }
            )
        ),
        Block::FlowBox { content, .. } => full_width_answer(content),
        _ => false,
    })
}

fn sparse_rows(blocks: &[Block], available: f64) -> usize {
    fn images(bs: &[Block], out: &mut Vec<f64>) {
        for b in bs {
            match b {
                Block::Figure { value } => out.push(value.width_mm),
                Block::Table { value } => {
                    for c in value.rows.iter().flatten() {
                        images(&c.content, out);
                    }
                }
                _ => {}
            }
        }
    }
    blocks
        .iter()
        .map(|b| match b {
            Block::Figure { value } => {
                usize::from(!standalone_row_allowed(value.width_mm, available))
            }
            Block::Table { value } if value.role == TableRole::Figures => value
                .rows
                .iter()
                .map(|row| {
                    let mut widths = vec![];
                    for c in row {
                        images(&c.content, &mut widths);
                    }
                    if widths.len() == 1 {
                        usize::from(!standalone_row_allowed(widths[0], available))
                    } else if row.len() == 1 {
                        sparse_rows(&row[0].content, available)
                    } else {
                        0
                    }
                })
                .sum(),
            _ => 0,
        })
        .sum()
}

fn completed_text(blocks: &[Block]) -> bool {
    blocks.last().is_some_and(|b| match b {
        Block::Paragraph { content } => matches!(content.last(), Some(Inline::AnswerSlot { .. })),
        Block::FlowBox { content, .. } => completed_text(content),
        Block::Table { value } if value.role == TableRole::Options => true,
        Block::Table { value } if value.role == TableRole::QuestionStack => value
            .rows
            .last()
            .and_then(|r| r.first())
            .is_some_and(|c| completed_text(&c.content)),
        _ => false,
    })
}

#[cfg(test)]
pub(super) fn text_void(
    body: &[Block],
    office: bool,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<f64> {
    text_void_with_spec(body, office, metrics, &PrintLayoutSpec::standard_a4())
}

/// Penalise only the avoidable part of a text-side hole, beyond two body
/// lines. This is separate from total occupied height and page-bottom blank.
pub(crate) fn text_void_with_spec(
    body: &[Block],
    office: bool,
    metrics: &(impl PrintMetrics + ?Sized),
    spec: &PrintLayoutSpec,
) -> Option<f64> {
    let height = |bs: &[Block], width: f64| -> Option<f64> {
        let units = page_tail::selection_blocks_with_spec(bs, width, 0, 1.0, office, metrics, spec)?;
        let (mut h, mut gap) = (0.0, 0.0_f64);
        for u in units {
            if u.page_break {
                return None;
            }
            if u.space {
                gap = gap.max(u.height);
            } else {
                h += gap + u.height;
                gap = 0.0;
            }
        }
        Some(h)
    };
    let sample = [Inline::Text {
        text: "正文".into(),
        style: crate::TextStyle::Normal,
    }];
    let allowance = 2.0
        * reader_lines(
            &sample,
            spec.body_width_mm(),
            spec.body_font_pt,
            &page_tail::Reader(metrics, office),
            false,
            office,
        )?[0];
    let mut excess = 0.0;
    for b in body {
        if let Block::Table { value } = b {
            if matches!(
                value.role,
                TableRole::Layout | TableRole::ShortFlow | TableRole::FlowGrid
            ) && value.columns_mm.len() == 3
            {
                let (mut left, mut right, mut complete) = (0.0, 0.0, false);
                for row in value.grid().ok()? {
                    let mut column = 0usize;
                    for slot in row {
                        let c = match slot {
                            crate::model::GridCell::Start(c) => c,
                            crate::model::GridCell::Continuation { column_span } => {
                                column += column_span as usize;
                                continue;
                            }
                        };
                        let position = column;
                        column += c.column_span as usize;
                        if position == 0 {
                            let visible = c
                                .content
                                .iter()
                                .filter(|b| {
                                    !matches!(b, Block::FlowBox { content, .. } if content.is_empty())
                                })
                                .cloned()
                                .collect::<Vec<_>>();
                            if !visible.is_empty() {
                                left += height(&visible, value.columns_mm[0])?;
                                complete = completed_text(&visible);
                            }
                        } else if position == 2 && !c.content.is_empty() {
                            right += height(&c.content, value.columns_mm[2])?;
                        }
                    }
                }
                excess += (right - left - if complete { 0.0 } else { allowance }).max(0.0);
            } else {
                for c in value.rows.iter().flatten() {
                    excess += text_void_with_spec(&c.content, office, metrics, spec)?;
                }
            }
        }
    }
    Some(excess)
}

#[derive(Clone)]
struct Step {
    unit: Unit,
    start: Option<usize>,
    pictures: Vec<usize>,
}

struct Variant {
    first: usize,
    end: usize,
    usable_height_mm: f64,
    sections: Vec<usize>,
    form: CandidateForm,
    fixed: bool,
    baseline: bool,
    steps: [Vec<Step>; 2],
    borrowed_prefix_end: [Option<usize>; 2],
    independent_prefix: Option<[Vec<Unit>; 2]>,
    height: [f64; 2],
    text_void: [f64; 2],
    recovered_answers: usize,
    sparse_rows: usize,
    short_owners: bool,
    solution_baseline: Option<[Vec<Unit>; 2]>,
    joins_following: bool,
}

fn build_variant(
    doc: &ExportDocument,
    anatomy: &DocumentAnatomy,
    metrics: &(impl PrintMetrics + ?Sized),
    first: usize,
    end: usize,
    form: CandidateForm,
    fixed: bool,
    baseline: bool,
) -> Option<Variant> {
    let spec = &doc.layout_spec;
    let body_width = spec.body_width_mm();
    let usable_height = spec.usable_height_mm();
    let answer_line_mm = spec.answer_line_height_mm;
    let questions =
        materialize_questions(doc, anatomy, metrics, first, end, &form, fixed, baseline)?;
    let mut profiles = [vec![], vec![]];
    let mut heights = [0.0, 0.0];
    let linked = matches!(form, CandidateForm::LinkedShared { .. });
    let flow = form.flow();
    let flow_join = !matches!(form, CandidateForm::CompactText(_))
        && flow.is_some_and(|f| {
            if linked {
                crate::short_flow::can_follow_parts(
                    doc.inline_teacher(),
                    f,
                    &questions[f.owner_offset],
                    questions.get(f.count),
                )
            } else {
                crate::short_flow::can_follow_flow(doc, f)
            }
        });
    let mut borrowed_prefix_end = [None; 2];
    for conservative in [false, true] {
        let mut result = vec![];
        if let Some(flow) = flow {
            if matches!(form, CandidateForm::Adjacent(_)) {
                result.push(Step {
                    unit: Unit::space(8.0 * PT_MM),
                    start: None,
                    pictures: vec![],
                });
            }
            let units = page_tail::selection_blocks_with_spec(
                &crate::short_flow::body(flow, flow_join),
                body_width,
                0,
                1.0,
                conservative,
                metrics,
                spec,
            )?;
            let owner = flow.first + flow.owner_offset;
            let mut started = false;
            let tail = conservative.then(|| crate::box_contract::ends_in_docx_table(&crate::short_flow::body(flow, flow_join)));
            for u in super::fitted_print_body(units, spec, tail) {
                let start = if linked && u.figure {
                    Some(first + 1)
                } else if linked && !started && !u.space {
                    Some(first)
                } else {
                    None
                };
                if !u.space && !u.page_break {
                    started = true;
                }
                result.push(Step {
                    start,
                    pictures: if u.figure {
                        if matches!(form, CandidateForm::Adjacent(_)) {
                            vec![first, end - 1]
                        } else {
                            vec![owner]
                        }
                    } else {
                        vec![]
                    },
                    unit: u,
                });
            }
            if linked {
                borrowed_prefix_end[usize::from(conservative)] = Some(result.len());
            }
        }
        if flow.is_none() || linked {
            for (offset, q) in questions.iter().enumerate() {
                if linked && offset < flow.unwrap().count {
                    continue;
                }
                let owner = first + offset;
                if q.starts_new_page() {
                    result.push(Step {
                        unit: Unit::page_break(),
                        start: None,
                        pictures: vec![],
                    });
                }
                let mut started = false;
                let leading = !(linked && offset == flow.unwrap().count && flow_join);
                let has_owner_diagram = anatomy.single.contains_key(&owner)
                    || anatomy.multi.contains_key(&owner)
                    || matches!(form, CandidateForm::Custom { .. });
                let shared = questions[..=offset].iter().rev().find(|q| q.figure_group_start).is_some_and(|q| q.keep_figure_group);
                for u in page_tail::measured_question_body_with_spec(
                    q,
                    owner + 1,
                    leading,
                    conservative,
                    metrics,
                    true,
                    spec,
                    !shared,
                )? {
                    let start = (!started && !u.space && !u.page_break && has_owner_diagram)
                        .then_some(owner);
                    if !u.space && !u.page_break {
                        started = true;
                    }
                    let pictures = if u.figure {
                        match &form {
                            CandidateForm::Shared(owners)
                            | CandidateForm::LinkedShared { owners, .. } => owners.clone(),
                            CandidateForm::IndependentShared(owners) if owner > first => {
                                owners.clone()
                            }
                            _ if has_owner_diagram => vec![owner],
                            _ => vec![],
                        }
                    } else {
                        vec![]
                    };
                    result.push(Step {
                        unit: u,
                        start,
                        pictures,
                    });
                }
                result.extend((0..q.working_line_count(doc.inline_teacher())).map(|_| Step {
                    unit: Unit::body(answer_line_mm, false),
                    start: None,
                    pictures: vec![],
                }));
                if doc.inline_teacher() {
                    if let Some(answer) = q.answer.as_ref().filter(|a| a.reviewed) {
                        for u in page_tail::selection_blocks_with_spec(
                            &answer.blocks,
                            body_width,
                            answer.spacing_reduction,
                            1.0,
                            conservative,
                            metrics,
                            spec,
                        )? {
                            result.push(Step {
                                unit: u,
                                start: None,
                                pictures: vec![],
                            });
                        }
                    }
                }
            }
        }
        let shared_start = match &form {
            _ if baseline && !questions.iter().any(|q| q.keep_figure_group) => None,
            CandidateForm::Shared(_) => Some(0),
            CandidateForm::IndependentShared(owners) => result
                .iter()
                .position(|s| s.start == owners.first().copied())
                .map(|i| {
                    if i > 0 && result[i - 1].unit.space {
                        i - 1
                    } else {
                        i
                    }
                }),
            _ => None,
        };
        if let Some(start) = shared_start {
            let tail = result.split_off(start);
            let (mut leading, mut height, mut gap, mut pictures, mut started) =
                (0.0_f64, 0.0_f64, 0.0_f64, 0usize, false);
            let mut owners = vec![];
            let mut owner = None;
            for step in tail {
                if step.unit.page_break {
                    return None;
                }
                owner = owner.or(step.start);
                owners.extend(step.pictures);
                if step.unit.space {
                    gap = gap.max(step.unit.height);
                } else {
                    if started {
                        height += gap;
                    } else {
                        leading = gap;
                        started = true;
                    }
                    height += step.unit.height;
                    gap = 0.0;
                    pictures += step.unit.pictures;
                }
            }
            if conservative {
                let mut row = [Unit::space(leading), Unit::with_pictures(height, pictures), Unit::space(gap)];
                super::keep_word_row_edges(&mut row, crate::box_contract::ends_in_docx_table(questions.last()?.body_blocks()));
                [leading, height, gap] = row.map(|u| u.height);
            }
            if height > usable_height - SAFE_BOTTOM {
                return None;
            }
            result.extend([
                Step {
                    unit: Unit::space(leading),
                    start: None,
                    pictures: vec![],
                },
                Step {
                    unit: Unit::with_pictures(height, pictures),
                    start: owner,
                    pictures: owners,
                },
                Step {
                    unit: Unit::space(gap),
                    start: None,
                    pictures: vec![],
                },
            ]);
        }
        let (mut occupied, mut gap) = (0.0, 0.0_f64);
        for step in &result {
            if step.unit.space {
                gap = gap.max(step.unit.height);
            } else {
                occupied += gap + step.unit.height;
                gap = 0.0;
            }
        }
        heights[usize::from(conservative)] = occupied;
        profiles[usize::from(conservative)] = result;
    }
    let joins_following = matches!(
        &form,
        CandidateForm::Local(flow) if crate::short_flow::can_follow_flow(doc, flow)
    );
    let mut holes = [0.0, 0.0];
    for (mode, hole) in holes.iter_mut().enumerate() {
        *hole = match &form {
            CandidateForm::Local(flow) | CandidateForm::Adjacent(flow) => {
                text_void_with_spec(&crate::short_flow::body(flow, false), mode == 1, metrics, spec)?
            }
            CandidateForm::LinkedShared { flow, .. } => {
                text_void_with_spec(&crate::short_flow::body(flow, flow_join), mode == 1, metrics, spec)?
                    + questions[flow.count..]
                        .iter()
                        .map(|q| text_void_with_spec(&q.blocks, mode == 1, metrics, spec))
                        .collect::<Option<Vec<_>>>()?
                        .iter()
                        .sum::<f64>()
            }
            _ => questions
                .iter()
                .filter(|q| q.tail_policy == crate::TailPolicy::AutoFigures)
                .map(|q| text_void_with_spec(&q.blocks, mode == 1, metrics, spec))
                .collect::<Option<Vec<_>>>()?
                .iter()
                .sum(),
        };
    }
    let recovered_answers = match &form {
        CandidateForm::Local(f) => usize::from(full_width_answer(&f.suffix)),
        CandidateForm::Below => usize::from(
            crate::short_flow::candidate(doc, first, first, first + 1, metrics)
                .is_some_and(|f| full_width_answer(&f.suffix)),
        ),
        _ => 0,
    };
    let solution_baseline = if doc.questions[first].kind == QuestionKind::Solution
        && matches!(form, CandidateForm::Panel { .. })
    {
        Some([
            page_tail::selection_question_body_with_spec(
                &doc.questions[first],
                first + 1,
                true,
                false,
                metrics,
                spec,
            )?,
            page_tail::selection_question_body_with_spec(
                &doc.questions[first],
                first + 1,
                true,
                true,
                metrics,
                spec,
            )?,
        ])
    } else {
        None
    };
    let sparse_rows = if doc.inline_teacher() {
        0
    } else {
        questions
            .iter()
            .filter(|q| {
                q.kind != QuestionKind::Solution && q.tail_policy == crate::TailPolicy::AutoFigures
            })
            .map(|q| sparse_rows(&q.blocks, body_width))
            .sum()
    };
    let independent_prefix = if linked {
        let independent = materialize_questions(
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
        Some([
            page_tail::selection_question_body_with_spec(
                &independent,
                first + 1,
                true,
                false,
                metrics,
                spec,
            )?,
            page_tail::selection_question_body_with_spec(
                &independent,
                first + 1,
                true,
                true,
                metrics,
                spec,
            )?,
        ])
    } else {
        None
    };
    Some(Variant {
        first,
        end,
        usable_height_mm: usable_height,
        sections: anatomy.sections[first..end].to_vec(),
        form,
        fixed,
        baseline,
        steps: profiles,
        borrowed_prefix_end,
        independent_prefix,
        height: heights,
        text_void: holes,
        recovered_answers,
        sparse_rows,
        short_owners: questions.iter().all(|q| {
            q.kind != QuestionKind::Solution
                && q.answer_lines == 0
                && q.tail_policy == crate::TailPolicy::AutoFigures
        }),
        solution_baseline,
        joins_following,
    })
}

#[derive(Clone, Copy, Default)]
struct SectionCost {
    separated: usize,
    shared: usize,
}

#[derive(Clone, Default)]
struct Cost {
    separated: [usize; 2],
    possible_separated: usize,
    short_separated: usize,
    shared_owners: usize,
    shared_pairs: usize,
    sections: BTreeMap<usize, SectionCost>,
    height: [f64; 2],
    blank: [f64; 2],
    text_void: [f64; 2],
    width_recoveries: usize,
    sparse_rows: usize,
    borrowed_questions: usize,
    changes: usize,
}

impl Cost {
    fn preferred_shared(&self) -> usize {
        self.sections
            .values()
            .filter(|s| s.separated > 0)
            .map(|s| s.shared)
            .sum()
    }
}

#[derive(Clone)]
struct State {
    cursor: [Cursor; 2],
    cost: Cost,
    previous: Option<usize>,
    variant: Option<usize>,
    after_flow: bool,
    pictures: [usize; 2],
}

#[cfg(test)]
fn apply(state: &State, v: &Variant) -> Option<State> {
    apply_with_page_guard(state, v, true)
}

#[cfg(test)]
fn apply_with_page_guard(state: &State, v: &Variant, enforce_page_guard: bool) -> Option<State> {
    apply_with_picture_guard(state, v, enforce_page_guard, None, None)
}

fn apply_with_picture_guard(
    state: &State,
    v: &Variant,
    enforce_page_guard: bool,
    limits: Option<&[Vec<usize>; 2]>,
    mut record: Option<&mut [Vec<usize>; 2]>,
) -> Option<State> {
    let mut next = state.clone();
    let usable_height = v.usable_height_mm;
    let mut possible_separated = HashSet::new();
    let (mut before_solution, mut after_solution) = ([0; 2], [0; 2]);
    if let Some(baseline) = &v.solution_baseline {
        for mode in 0..2 {
            let mut c = state.cursor[mode];
            before_solution[mode] = c
                .advance_in_page(&baseline[mode], usable_height, SAFE_BOTTOM)?
                .into_iter()
                .max()
                .unwrap_or(0);
        }
    }
    for profile in 0..2 {
        next.cost.text_void[profile] += v.text_void[profile];
        let initial = next.cursor[profile].page;
        let mut starts = HashMap::new();
        for (index, s) in v.steps[profile].iter().enumerate() {
            let before = next.cursor[profile];
            let mut unit = s.unit;
            if state.after_flow
                && !matches!(
                    v.form,
                    CandidateForm::Local(_) | CandidateForm::Adjacent(_)
                )
                && index == 0
                && unit.space
            {
                unit.height = 0.0;
            }
            next.cursor[profile].advance_in_page(&[unit], usable_height, SAFE_BOTTOM)?;
            let after = next.cursor[profile];
            if enforce_page_guard
                && v.borrowed_prefix_end[profile] == Some(index + 1)
                && after.page != initial
            {
                let mut independent = state.cursor[profile];
                if v.independent_prefix.as_ref().is_some_and(|units| {
                    independent
                        .advance_in_page(&units[profile], usable_height, SAFE_BOTTOM)
                        .is_some()
                        && independent.page == initial
                }) {
                    return None;
                }
            }
            let end = next.pictures[profile] + unit.pictures;
            if let Some(limits) = limits {
                let bound = limits[profile].get(next.pictures[profile]..end)?;
                if bound.iter().any(|p| after.page > *p) {
                    return None;
                }
            }
            if let Some(pages) = record.as_mut() {
                pages[profile].extend(std::iter::repeat_n(after.page, unit.pictures));
            }
            next.pictures[profile] = end;
            if before.page == after.page {
                next.cost.height[profile] += (after.used - before.used).max(0.0);
            } else {
                next.cost.height[profile] += after.used;
                next.cost.blank[profile] += (usable_height - before.used).max(0.0);
            }
            if let Some(owner) = s.start {
                starts.entry(owner).or_insert(after.page);
            }
            for owner in &s.pictures {
                if v.solution_baseline.is_some() {
                    after_solution[profile] = after_solution[profile].max(after.page);
                }
                if starts.get(owner).is_some_and(|p| *p != after.page) {
                    next.cost.separated[profile] += 1;
                    possible_separated.insert(*owner);
                }
            }
        }
        if enforce_page_guard
            && (matches!(v.form, CandidateForm::Local(_))
                || matches!(&v.form, CandidateForm::Adjacent(flow) if profile == 0 || !flow.suffix.is_empty()))
            && next.cursor[profile].page != initial
        {
            return None;
        }
    }
    if !v.baseline
        && matches!(
            v.form,
            CandidateForm::Shared(_)
                | CandidateForm::IndependentShared(_)
                | CandidateForm::LinkedShared { .. }
        )
        && !possible_separated.is_empty()
    {
        return None;
    }
    if v.solution_baseline.is_some()
        && ((0..2).any(|i| after_solution[i] > before_solution[i])
            || !(0..2).any(|i| after_solution[i] < before_solution[i]))
    {
        return None;
    }
    next.cost.possible_separated += possible_separated.len();
    if v.short_owners {
        next.cost.short_separated += possible_separated.len();
    }
    for owner in possible_separated {
        next.cost
            .sections
            .entry(v.sections[owner - v.first])
            .or_default()
            .separated += 1;
    }
    if let CandidateForm::Shared(owners)
    | CandidateForm::LinkedShared { owners, .. }
    | CandidateForm::IndependentShared(owners) = &v.form
    {
        next.cost.shared_owners += owners.len();
        // Count pairs so a single four-picture row outranks two pairs at
        // equal page budgets. Only measured, protected short-question rows qualify.
        if v.short_owners && !v.baseline {
            next.cost.shared_pairs += owners.len() * (owners.len() - 1) / 2;
        }
        for owner in owners {
            next.cost
                .sections
                .entry(v.sections[owner - v.first])
                .or_default()
                .shared += 1;
        }
    }
    next.cost.width_recoveries += v.recovered_answers;
    next.cost.sparse_rows += if v.form.flow().is_some() {
        0
    } else {
        v.sparse_rows
    };
    next.cost.borrowed_questions += match &v.form {
        CandidateForm::Local(f) => f.borrowed_above + f.borrowed_below,
        CandidateForm::Adjacent(f) | CandidateForm::LinkedShared { flow: f, .. } => {
            (f.borrowed_above + f.borrowed_below).max(1)
        }
        _ => 0,
    };
    next.cost.changes += usize::from(!v.baseline);
    next.after_flow = v.joins_following;
    Some(next)
}

fn selection_step(
    state: &State,
    v: &Variant,
    limits: &[Vec<usize>; 2],
    repair_first: Option<usize>,
) -> Option<State> {
    apply_with_picture_guard(state, v, true, Some(limits), None).or_else(|| {
        if state.cost.possible_separated > 0 || repair_first.is_none_or(|first| v.first < first) {
            return None;
        }
        apply_with_picture_guard(state, v, true, None, None).filter(|s| s.cost.possible_separated == 0)
    })
}

fn compare(a: &State, b: &State) -> std::cmp::Ordering {
    a.cursor[1]
        .page
        .cmp(&b.cursor[1].page)
        .then(a.cursor[0].page.cmp(&b.cursor[0].page))
        .then(a.cost.possible_separated.cmp(&b.cost.possible_separated))
        .then(b.cost.shared_pairs.cmp(&a.cost.shared_pairs))
        .then(a.cost.sparse_rows.cmp(&b.cost.sparse_rows))
        .then_with(|| b.cost.preferred_shared().cmp(&a.cost.preferred_shared()))
        .then(b.cost.width_recoveries.cmp(&a.cost.width_recoveries))
        .then_with(|| {
            let weighted =
                |cost: &Cost| (cost.height[0] + cost.text_void[0]).max(cost.height[1] + cost.text_void[1]);
            weighted(&a.cost).total_cmp(&weighted(&b.cost))
        })
        .then(a.cost.borrowed_questions.cmp(&b.cost.borrowed_questions))
        .then(
            a.cost.height[0]
                .max(a.cost.height[1])
                .total_cmp(&b.cost.height[0].max(b.cost.height[1])),
        )
        .then(
            a.cost.blank[0]
                .max(a.cost.blank[1])
                .total_cmp(&b.cost.blank[0].max(b.cost.blank[1])),
        )
        .then(a.cost.changes.cmp(&b.cost.changes))
}

fn same_cursor(a: Cursor, b: Cursor) -> bool {
    a.page == b.page && a.used == b.used && a.space == b.space && a.known == b.known
}

fn dominates(a: &State, b: &State) -> bool {
    a.after_flow == b.after_flow
        && a.pictures == b.pictures
        && a.cost.possible_separated <= b.cost.possible_separated
        && a.cost.shared_pairs >= b.cost.shared_pairs
        && a.cost.sparse_rows <= b.cost.sparse_rows
        && a.cost.width_recoveries >= b.cost.width_recoveries
        && a.cost.borrowed_questions <= b.cost.borrowed_questions
        && a.cost
            .sections
            .keys()
            .chain(b.cost.sections.keys())
            .all(|key| {
                let a = a.cost.sections.get(key).copied().unwrap_or_default();
                let b = b.cost.sections.get(key).copied().unwrap_or_default();
                a.separated <= b.separated && a.shared >= b.shared
            })
        && (0..2).all(|i| {
            same_cursor(a.cursor[i], b.cursor[i])
                && a.cost.height[i] <= b.cost.height[i]
                && a.cost.blank[i] <= b.cost.blank[i]
                && a.cost.text_void[i] <= b.cost.text_void[i]
        })
        && a.cost.changes <= b.cost.changes
}

fn initial(document: &ExportDocument, metrics: &(impl PrintMetrics + ?Sized)) -> Option<State> {
    let mut state = State {
        cursor: [Cursor {
            page: 1,
            used: 0.0,
            space: 0.0,
            known: true,
        }; 2],
        cost: Cost::default(),
        previous: None,
        variant: None,
        after_flow: false,
        pictures: [0; 2],
    };
    let physical = page_tail::initial(document, metrics)?;
    state.cursor = [physical[1], physical[0]];
    Some(state)
}

fn groups(document: &ExportDocument) -> Vec<(usize, usize)> {
    let mut result = vec![];
    let mut first = None;
    for (i, q) in document.questions.iter().enumerate() {
        if q.figure_group_start {
            first = Some(i);
        }
        if q.figure_group_end
            && let Some(start) = first.take()
        {
            result.push((start, i + 1));
        }
    }
    result
}

fn score(s: &State) -> Value {
    json!({
        "pages": {"natural": s.cursor[0].page, "conservative": s.cursor[1].page},
        "separated_figures": s.cost.separated,
        "possible_separated_figures": s.cost.possible_separated,
        "possible_separated_short_figures": s.cost.short_separated,
        "shared_row_owners": s.cost.shared_owners,
        "protected_shared_picture_pairs": s.cost.shared_pairs,
        "preferred_shared_row_owners": s.cost.preferred_shared(),
        "section_costs": s.cost.sections.iter().map(|(section, c)| json!({"section": section, "possible_separated": c.separated, "shared_owners": c.shared})).collect::<Vec<_>>(),
        "occupied_height_mm": s.cost.height,
        "nonfinal_blank_mm": s.cost.blank,
        "excess_text_blank_mm": s.cost.text_void,
        "width_recoveries": s.cost.width_recoveries,
        "sparse_single_rows": s.cost.sparse_rows,
        "borrowed_questions": s.cost.borrowed_questions,
        "changes": s.cost.changes
    })
}

fn commit(
    document: &mut ExportDocument,
    source: &ExportDocument,
    anatomy: &DocumentAnatomy,
    metrics: &(impl PrintMetrics + ?Sized),
    v: &Variant,
) {
    let questions = materialize_questions(
        source, anatomy, metrics, v.first, v.end, &v.form, v.fixed, v.baseline,
    )
    .expect("previously measured candidate");
    document.questions[v.first..v.end].clone_from_slice(&questions);
    if let Some(flow) = v.form.flow() {
        document.short_flows.push(flow.clone());
    }
}

fn earlier_pictures_without_regression(
    before: &([usize; 2], [Vec<usize>; 2]),
    after: &([usize; 2], [Vec<usize>; 2]),
) -> bool {
    (0..2).all(|mode| {
        after.0[mode] <= before.0[mode]
            && after.1[mode].len() == before.1[mode].len()
            && after.1[mode].iter().zip(&before.1[mode]).all(|(a, b)| a <= b)
    }) && (0..2).any(|mode| after.1[mode].iter().zip(&before.1[mode]).any(|(a, b)| a < b))
}

pub(super) fn select(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Value> {
    select_with_limit(document, metrics, STATE_LIMIT)
}

fn select_with_limit(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    limit: usize,
) -> Option<Value> {
    select_reporting(document, metrics, &RuleRegistry::standard(), limit, None, &mut |_, _| {}, false)
}

pub(super) fn select_with_progress(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    progress: &mut dyn FnMut(usize, usize),
) -> Option<Value> {
    select_reporting(document, metrics, &RuleRegistry::standard(), STATE_LIMIT, None, progress, false)
}

pub(super) fn select_scope(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    first: usize,
    end: usize,
) -> Option<Value> {
    select_reporting(
        document,
        metrics,
        &RuleRegistry::standard(),
        STATE_LIMIT,
        Some((first, end)),
        &mut |_, _| {},
        false,
    )
}

#[allow(dead_code)]
pub(crate) fn select_with_registry(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    registry: &RuleRegistry,
) -> Option<Value> {
    select_reporting(document, metrics, registry, STATE_LIMIT, None, &mut |_, _| {}, false)
}

fn select_reporting(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    registry: &RuleRegistry,
    limit: usize,
    scope: Option<(usize, usize)>,
    progress: &mut dyn FnMut(usize, usize),
    repair: bool,
) -> Option<Value> {
    if document.figure_choices_done {
        return None;
    }
    let original = document.clone();
    let anatomy = DocumentAnatomy::analyze(&original, scope, |i| {
        page_tail::separated_question(&original, i, metrics) == Some(true)
    });
    if !registry.has_custom_rules()
        && original.auto_figures.is_empty()
        && anatomy.multi.is_empty()
        && !(0..original.questions.len().saturating_sub(1))
            .any(|i| local_flow::compact_text_pair(&original, i, metrics).is_some())
    {
        return None;
    }

    let baseline_groups = groups(&original);
    let mut baseline = original.clone();
    baseline.auto_figures.clear();
    baseline.figure_choices_done = true;
    let mut base_forms = BTreeMap::new();
    let mut blocked = vec![false; original.questions.len()];
    if let Some((first, end)) = scope {
        blocked[..first].fill(true);
        blocked[end..].fill(true);
    }
    for (first, end) in &baseline_groups {
        if (*first..*end).any(|i| anatomy.units.contains_key(&i) && !anatomy.single.contains_key(&i))
        {
            blocked[*first..*end].fill(true);
            base_forms.insert(*first, (*end, CandidateForm::Keep, true));
            continue;
        }
        let owners = (*first..*end)
            .filter(|i| anatomy.single.contains_key(i))
            .collect::<Vec<_>>();
        if owners.len() >= 2 {
            let form = CandidateForm::Shared(owners);
            if let Some(q) =
                materialize_questions(&original, &anatomy, metrics, *first, *end, &form, false, true)
            {
                baseline.questions[*first..*end].clone_from_slice(&q);
                base_forms.insert(*first, (*end, form, false));
            }
            if !(*first..*end)
                .all(|i| anatomy.single.contains_key(&i) || plain_neighbour(&original.questions[i]))
            {
                blocked[*first..*end].fill(true);
            }
        } else {
            blocked[*first..*end].fill(true);
            base_forms.insert(*first, (*end, CandidateForm::Keep, true));
        }
    }
    if scope.is_none() {
        crate::short_flow::arrange(&mut baseline, metrics);
    }
    for flow in &baseline.short_flows {
        base_forms.insert(
            flow.first,
            (
                flow.first + flow.count,
                CandidateForm::Local(Box::new(flow.clone())),
                false,
            ),
        );
    }
    let fallback = |document: &mut ExportDocument, reason: &str, extra: Value| {
        *document = baseline.clone();
        json!({"status": "baseline-fallback", "reason": reason, "details": extra})
    };
    if limit == 0 {
        return Some(fallback(document, "state-budget-disabled", json!({})));
    }
    let protected_geometry = original
        .auto_figures
        .iter()
        .filter(|a| {
            scope.is_none_or(|(first, end)| a.question >= first && a.question < end)
                && !anatomy.single.contains_key(&a.question)
        })
        .map(|a| a.question)
        .collect::<Vec<_>>();
    for &owner in &protected_geometry {
        blocked[owner] = true;
    }
    let Some(start_state) = initial(&original, metrics) else {
        return Some(fallback(document, "unknown-header-metrics", json!({})));
    };
    let n = original.questions.len();
    let mut variants = Vec::<Variant>::new();
    let mut edges = vec![vec![]; n];
    let mut base_path = vec![];
    let mut at = 0;
    while at < n {
        let (end, form, fixed) = base_forms
            .get(&at)
            .cloned()
            .unwrap_or((at + 1, CandidateForm::Keep, false));
        let Some(v) = build_variant(&original, &anatomy, metrics, at, end, form, fixed, true) else {
            return Some(fallback(
                document,
                "unknown-baseline-metrics",
                json!({"first_question": at + 1}),
            ));
        };
        let id = variants.len();
        edges[at].push(id);
        variants.push(v);
        base_path.push(id);
        at = end;
    }
    let mut base_score = start_state.clone();
    let mut picture_limits: [Vec<usize>; 2] = [vec![], vec![]];
    let mut first_bad = None;
    for id in &base_path {
        let Some(next) = apply_with_picture_guard(
            &base_score,
            &variants[*id],
            false,
            None,
            Some(&mut picture_limits),
        ) else {
            return Some(fallback(
                document,
                "unknown-baseline-pagination",
                json!({"first_question": variants[*id].first + 1}),
            ));
        };
        if next.cost.short_separated > base_score.cost.short_separated {
            first_bad.get_or_insert(variants[*id].first);
        }
        base_score = next;
    }
    let apply_safe = |state: &State, v: &Variant| {
        selection_step(state, v, &picture_limits, if repair { first_bad } else { None })
    };

    // Propose & measure all candidate intervals via RuleRegistry.
    let metrics_bridge = MetricsRef(metrics);
    let rule_ctx = RuleContext {
        doc: &original,
        anatomy: &anatomy,
        blocked: &blocked,
        metrics: &metrics_bridge,
    };
    let mut proposed = Vec::<ProposedCandidate>::new();
    for i in 0..n {
        progress(i, 2 * n);
        if blocked[i] {
            continue;
        }
        if !edges[i].iter().any(|id| {
            matches!(variants[*id].form, CandidateForm::Keep) && variants[*id].end == i + 1
        }) {
            if let Some(v) =
                build_variant(&original, &anatomy, metrics, i, i + 1, CandidateForm::Keep, false, false)
            {
                edges[i].push(variants.len());
                variants.push(v);
            }
        }
        proposed.clear();
        for rule in registry.rules() {
            rule.propose(&rule_ctx, i, &mut proposed);
        }
        for proposal in proposed.drain(..) {
            if let Some(v) = build_variant(
                &original,
                &anatomy,
                metrics,
                proposal.first,
                proposal.end,
                proposal.form,
                false,
                false,
            ) {
                edges[proposal.first].push(variants.len());
                variants.push(v);
            }
        }
    }

    let mut arena = vec![start_state];
    let mut frontier = vec![vec![]; n + 1];
    frontier[0].push(0);
    let mut seed = arena[0].clone();
    let mut seeds = vec![];
    for id in &base_path {
        let Some(next) = apply_safe(&seed, &variants[*id]) else {
            seeds.clear();
            break;
        };
        seed = next;
        seeds.push((*id, seed.clone()));
    }
    let mut protected_states = HashSet::new();
    let mut previous = 0;
    for (variant, mut state) in seeds {
        state.previous = Some(previous);
        state.variant = Some(variant);
        let id = arena.len();
        arena.push(state);
        frontier[variants[variant].end].push(id);
        protected_states.insert(id);
        previous = id;
    }
    let mut explored = 0;
    let mut pruned = 0;
    for position in 0..n {
        progress(n + position, 2 * n);
        let states = std::mem::take(&mut frontier[position]);
        for state_id in states {
            for variant_id in &edges[position] {
                let v = &variants[*variant_id];
                if matches!(v.form, CandidateForm::IndependentShared(_)) {
                    continue;
                }
                let Some(mut next) = apply_safe(&arena[state_id], v) else {
                    continue;
                };
                explored += 1;
                let target = &mut frontier[v.end];
                if target.iter().any(|id| dominates(&arena[*id], &next)) {
                    continue;
                }
                target.retain(|id| protected_states.contains(id) || !dominates(&next, &arena[*id]));
                if target.len() >= limit {
                    let Some(worst) = target
                        .iter()
                        .enumerate()
                        .filter(|(_, id)| !protected_states.contains(id))
                        .max_by(|(_, a), (_, b)| compare(&arena[**a], &arena[**b]))
                        .map(|(i, _)| i)
                    else {
                        continue;
                    };
                    pruned += 1;
                    if !compare(&next, &arena[target[worst]]).is_lt() {
                        continue;
                    }
                    target.swap_remove(worst);
                }
                next.previous = Some(state_id);
                next.variant = Some(*variant_id);
                let id = arena.len();
                arena.push(next);
                target.push(id);
                if arena.len() > ARENA_LIMIT {
                    return Some(fallback(
                        document,
                        "state-budget-exceeded",
                        json!({"position": v.end, "frontier": target.len(), "explored": explored}),
                    ));
                }
            }
        }
    }
    let winner = frontier[n]
        .iter()
        .copied()
        .filter(|id| {
            arena[*id].pictures == base_score.pictures
                && (0..2).all(|p| arena[*id].cursor[p].page <= base_score.cursor[p].page)
        })
        .min_by(|a, b| compare(&arena[*a], &arena[*b]));
    let Some(winner) = winner else {
        return Some(fallback(
            document,
            "no-safe-terminal-state",
            json!({"explored": explored}),
        ));
    };
    if compare(&arena[winner], &base_score).is_gt() {
        return Some(fallback(
            document,
            "baseline-preferred-after-pruning",
            json!({"explored": explored, "pruned_states": pruned}),
        ));
    }
    let mut path = vec![];
    let mut cursor = winner;
    while let Some(id) = arena[cursor].variant {
        path.push(id);
        cursor = arena[cursor].previous.unwrap();
    }
    path.reverse();

    let evaluate = |ids: &[usize]| -> Option<State> {
        let mut state = arena[0].clone();
        for id in ids {
            state = apply_safe(&state, &variants[*id])?;
        }
        Some(state)
    };
    let mut selected_state = arena[winner].clone();
    let mut refinements = 0;
    for _ in 0..2 {
        let boundaries = path
            .iter()
            .enumerate()
            .map(|(i, id)| (variants[*id].first, i))
            .chain(std::iter::once((n, path.len())))
            .collect::<HashMap<_, _>>();
        let mut improved = None;
        for (id, v) in variants.iter().enumerate() {
            if matches!(v.form, CandidateForm::IndependentShared(_)) {
                continue;
            }
            let (Some(&a), Some(&b)) = (boundaries.get(&v.first), boundaries.get(&v.end)) else {
                continue;
            };
            if b == a + 1 && path[a] == id {
                continue;
            }
            let trial = path[..a]
                .iter()
                .copied()
                .chain(std::iter::once(id))
                .chain(path[b..].iter().copied())
                .collect::<Vec<_>>();
            let Some(state) = evaluate(&trial) else {
                continue;
            };
            if (0..2).any(|i| state.cursor[i].page > selected_state.cursor[i].page) {
                continue;
            }
            let old = improved
                .as_ref()
                .map_or(&selected_state, |(_, s): &(Vec<usize>, State)| s);
            if compare(&state, old).is_lt() {
                improved = Some((trial, state));
            }
        }
        let Some((ids, state)) = improved else {
            break;
        };
        path = ids;
        selected_state = state;
        refinements += 1;
    }

    let materialize = |ids: &[usize]| {
        let mut result = original.clone();
        result.short_flows.clear();
        for id in ids {
            commit(&mut result, &original, &anatomy, metrics, &variants[*id]);
        }
        result.auto_figures.clear();
        result.figure_choices_done = true;
        result
    };
    let mut chosen = materialize(&path);
    let mut physical_recoveries = vec![];
    for position in 0..path.len() {
        let linked = &variants[path[position]];
        let CandidateForm::LinkedShared { owners, .. } = &linked.form else {
            continue;
        };
        let Some(id) = edges[linked.first].iter().copied().find(|id| {
            let v = &variants[*id];
            v.end == linked.end
                && matches!(&v.form, CandidateForm::IndependentShared(other) if other == owners)
        }) else {
            continue;
        };
        let mut trial = path.clone();
        trial[position] = id;
        let Some(state) = evaluate(&trial) else {
            continue;
        };
        let candidate = materialize(&trial);
        let (Some(before), Some(after)) = (
            page_tail::selection_picture_pages(&chosen, metrics),
            page_tail::selection_picture_pages(&candidate, metrics),
        ) else {
            continue;
        };
        if !earlier_pictures_without_regression(&before, &after) {
            continue;
        }
        physical_recoveries.push(json!({
            "first_question": linked.first + 1,
            "last_question": linked.end,
            "layout": variants[id].form.name(),
            "pages_before": before.0,
            "pages_after": after.0,
            "picture_pages_before": before.1,
            "picture_pages_after": after.1
        }));
        path = trial;
        selected_state = state;
        chosen = candidate;
    }

    let details = crate::layout_engine::detailed_report().then(|| {
        let selected = path.iter().copied().collect::<HashSet<_>>();
        let mut prefix_states = HashMap::new();
        let mut prefix = arena[0].clone();
        for id in &path {
            prefix_states.insert(variants[*id].first, prefix.clone());
            prefix = apply_safe(&prefix, &variants[*id]).unwrap();
        }
        variants
            .iter()
            .enumerate()
            .map(|(id, v)| {
                let trial = prefix_states.get(&v.first).and_then(|s| apply_safe(s, v));
                json!({
                    "first_question": v.first + 1,
                    "last_question": v.end,
                    "layout": v.form.name(),
                    "baseline": v.baseline,
                    "selected": selected.contains(&id),
                    "height_mm": {"natural": v.height[0], "conservative": v.height[1]},
                    "picture_rows": match &v.form {
                        CandidateForm::Panel { mask, .. } => Some(mask.count_ones() + 1),
                        CandidateForm::Below => Some(1),
                        _ => None,
                    },
                    "outside_band": match &v.form {
                        CandidateForm::Local(f) => Some(json!({"prefix_blocks": f.prefix.len(), "suffix_blocks": f.suffix.len()})),
                        _ => None,
                    },
                    "at_selected_prefix": trial.as_ref().map(score),
                })
            })
            .collect::<Vec<_>>()
    });

    let mut retry_report = json!({"attempted": false});
    if !repair && selected_state.cost.short_separated > 0 {
        let mut retry = original.clone();
        if let Some(mut report) =
            select_reporting(&mut retry, metrics, registry, limit, scope, progress, true)
        {
            let s = &report["selected"];
            let accepted = s["possible_separated_short_figures"]
                .as_u64()
                .is_some_and(|n| n < (selected_state.cost.short_separated as u64))
                && s["possible_separated_figures"]
                    .as_u64()
                    .is_some_and(|n| n <= selected_state.cost.possible_separated as u64)
                && ["natural", "conservative"].iter().enumerate().all(|(i, key)| {
                    s["pages"][key]
                        .as_u64()
                        .is_some_and(|p| p <= selected_state.cursor[i].page as u64)
                });
            retry_report = json!({
                "attempted": true,
                "adopted": accepted,
                "first_question": first_bad.map(|i| i + 1),
                "prior_selected": score(&selected_state),
                "retried_selected": s,
            });
            if accepted {
                *document = retry;
                report["invalid_baseline_repair"] = retry_report;
                return Some(report);
            }
        }
    }

    *document = chosen;
    progress(2 * n, 2 * n);
    if original.auto_figures.is_empty()
        && document.questions == original.questions
        && document.short_flows == original.short_flows
    {
        *document = original.clone();
    }
    let mut report = json!({
        "status": "selected",
        "objective": "pages, possible separated owners (union of profiles), pairs of pictures in protected shared short-question rows, sparse standalone rows below sixty percent, shared-row owners within sections with residual separation, terminal answer width recovery, occupied height plus text-side blank beyond two body lines, least borrowing on equal geometry, occupied height, nonfinal blank, baseline tie",
        "baseline": score(&base_score),
        "selected": score(&selected_state),
        "invalid_baseline_repair": retry_report,
        "explored_states": explored,
        "retained_states": arena.len(),
        "search": {
            "frontier_limit": limit,
            "pruned_states": pruned,
            "protected_baseline_states": protected_states.len(),
            "protected_geometry": protected_geometry.iter().map(|i| i + 1).collect::<Vec<_>>(),
            "complete_path_refinements": refinements,
            "physical_page_tail_recoveries": physical_recoveries,
            "exact": pruned == 0,
        },
        "candidate_count": variants.len(),
    });
    if let Some(details) = details { report["candidates"] = details.into(); }
    else {
        report["placements"] = path.iter().filter_map(|&id| {
            let variant = &variants[id];
            (!variant.baseline).then(|| json!({"first_question":variant.first+1,"last_question":variant.end,"layout":variant.form.name()}))
        }).collect::<Vec<_>>().into();
    }
    Some(report)
}

/// Thin sized adapter allowing `&(impl PrintMetrics + ?Sized)` to coerce to `&dyn PrintMetrics`
/// inside `RuleContext`.
struct MetricsRef<'a, M: ?Sized>(&'a M);

impl<M: PrintMetrics + ?Sized> PrintMetrics for MetricsRef<'_, M> {
    fn text_width_pt(&self, text: &str, font_pt: f64) -> Option<f64> {
        self.0.text_width_pt(text, font_pt)
    }
    fn styled_text_width_pt(
        &self,
        text: &str,
        font_pt: f64,
        bold: bool,
        italic: bool,
    ) -> Option<f64> {
        self.0.styled_text_width_pt(text, font_pt, bold, italic)
    }
    fn char_width_pt(&self, ch: char, font_pt: f64, bold: bool, italic: bool) -> Option<f64> {
        self.0.char_width_pt(ch, font_pt, bold, italic)
    }
    fn text_height_pt(&self, text: &str, font_pt: f64) -> Option<f64> {
        self.0.text_height_pt(text, font_pt)
    }
    fn text_height_with_baseline_pt(&self, text: &str, font_pt: f64) -> Option<f64> {
        self.0.text_height_with_baseline_pt(text, font_pt)
    }
    fn char_height_pt(&self, ch: char, font_pt: f64, conservative: bool) -> Option<f64> {
        self.0.char_height_pt(ch, font_pt, conservative)
    }
    fn math_size_pt(&self, node: &export_tree::Node, font_pt: f64) -> Option<(f64, f64)> {
        self.0.math_size_pt(node, font_pt)
    }
    fn office_math_size_pt(&self, node: &export_tree::Node, font_pt: f64) -> Option<(f64, f64)> {
        self.0.office_math_size_pt(node, font_pt)
    }
    fn office_inline_math_size_pt(
        &self,
        node: &export_tree::Node,
        font_pt: f64,
    ) -> Option<(f64, f64)> {
        self.0.office_inline_math_size_pt(node, font_pt)
    }
    fn math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font_pt: f64,
    ) -> Option<(f64, f64)> {
        self.0.math_ast_size_pt(ast_hash, build_node, font_pt)
    }
    fn office_math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font_pt: f64,
    ) -> Option<(f64, f64)> {
        self.0.office_math_ast_size_pt(ast_hash, build_node, font_pt)
    }
    fn office_inline_math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font_pt: f64,
    ) -> Option<(f64, f64)> {
        self.0.office_inline_math_ast_size_pt(ast_hash, build_node, font_pt)
    }
    fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
        self.0.image_size_px(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Table, TableCell, anatomy::cell};

    fn prefix_fixture() -> (State, Variant) {
        let state = State {
            cursor: [Cursor {
                page: 1,
                used: PAGE_HEIGHT - SAFE_BOTTOM - 25.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures: [0; 2],
        };
        let flow = ShortQuestionFlow {
            first: 0,
            count: 2,
            owner_offset: 0,
            borrowed_above: 0,
            borrowed_below: 1,
            existing_space: false,
            prefix: vec![],
            suffix: vec![],
            table: Table {
                role: TableRole::FlowGrid,
                caption: None,
                columns_mm: vec![175.],
                rows: vec![vec![cell(vec![])]],
            },
        };
        let v = Variant {
            first: 0,
            end: 3,
            usable_height_mm: PAGE_HEIGHT,
            sections: vec![0; 3],
            form: CandidateForm::LinkedShared {
                owners: vec![1, 2],
                flow: Box::new(flow),
            },
            fixed: false,
            baseline: false,
            steps: std::array::from_fn(|_| {
                vec![
                    Step {
                        unit: Unit::body(20., true),
                        start: Some(0),
                        pictures: vec![0],
                    },
                    Step {
                        unit: Unit::with_pictures(40., 2),
                        start: Some(1),
                        pictures: vec![1, 2],
                    },
                ]
            }),
            borrowed_prefix_end: [Some(1); 2],
            independent_prefix: Some([vec![Unit::body(20., true)], vec![Unit::body(20., true)]]),
            height: [60.; 2],
            text_void: [0.; 2],
            recovered_answers: 0,
            short_owners: true,
            sparse_rows: 0,
            solution_baseline: None,
            joins_following: false,
        };
        (state, v)
    }

    #[test]
    fn composed_borrowing_guards_its_prefix_without_binding_the_shared_suffix() {
        let (state, v) = prefix_fixture();
        let next = apply(&state, &v).unwrap();
        assert_eq!(next.cursor.map(|c| c.page), [2, 2]);
        for mode in 0..2 {
            let (_, mut overflow) = prefix_fixture();
            overflow.steps[mode][0].unit.height = 30.;
            assert!(
                apply(&state, &overflow).is_none(),
                "Reader {mode} must retain its borrowed prefix on the current page"
            );
            assert!(
                apply_with_page_guard(&state, &overflow, false).is_some(),
                "An overflowing baseline must remain measurable for safe alternatives"
            );
        }
        let mut fresh = state;
        fresh.cursor.iter_mut().for_each(|c| {
            c.page = 3;
            c.used = 0.;
        });
        assert!(apply(&fresh, &v).is_some(), "A roomy new page remains eligible");
    }

    #[test]
    fn only_an_invalid_baseline_retry_can_reopen_later_image_pages() {
        let (state, v) = prefix_fixture();
        let limits = [vec![1, 1, 1], vec![1, 1, 1]];
        assert!(selection_step(&state, &v, &limits, None).is_none());
        let repaired = selection_step(&state, &v, &limits, Some(0)).unwrap();
        assert_eq!(repaired.cost.possible_separated, 0);
        assert!(selection_step(&state, &v, &limits, Some(1)).is_none());
        let mut invalid = state.clone();
        invalid.cost.possible_separated = 1;
        assert!(selection_step(&invalid, &v, &limits, Some(0)).is_none());
        let mut overflow = v;
        overflow.steps[0][0].unit.height = 30.;
        assert!(
            selection_step(&state, &overflow, &limits, Some(0)).is_none(),
            "Repair must retain the existing borrowed-prefix guard"
        );
    }

    #[test]
    fn long_solution_continuations_are_not_invalid_short_diagram_groups() {
        let (state, mut v) = prefix_fixture();
        v.form = CandidateForm::Keep;
        v.steps = std::array::from_fn(|_| {
            vec![
                Step {
                    unit: Unit::body(20., false),
                    start: Some(0),
                    pictures: vec![],
                },
                Step {
                    unit: Unit::body(40., true),
                    start: None,
                    pictures: vec![0],
                },
            ]
        });
        v.short_owners = false;
        let long = apply(&state, &v).unwrap();
        assert_eq!(long.cost.possible_separated, 1);
        assert_eq!(long.cost.short_separated, 0);
        v.short_owners = true;
        let short = apply(&state, &v).unwrap();
        assert_eq!(short.cost.short_separated, 1);
    }

    #[test]
    fn borrowing_can_start_a_new_page_when_the_owner_alone_cannot_fit() {
        let (state, mut v) = prefix_fixture();
        for mode in 0..2 {
            v.steps[mode][0].unit.height = 30.;
            v.independent_prefix.as_mut().unwrap()[mode][0].height = 28.;
        }
        assert!(
            apply(&state, &v).is_some(),
            "Legitimate fresh-page borrowing must retain its shared suffix"
        );
        v.independent_prefix.as_mut().unwrap()[0][0].height = 24.;
        assert!(
            apply(&state, &v).is_none(),
            "Avoidable displacement in either reader must reject the band"
        );
    }

    #[test]
    fn physical_recovery_requires_an_earlier_picture_without_any_later_instance() {
        let before = ([2, 3], [vec![1, 2, 2], vec![1, 2, 3]]);
        let earlier = ([2, 3], [vec![1, 1, 2], vec![1, 2, 3]]);
        assert!(earlier_pictures_without_regression(&before, &earlier));
        assert!(!earlier_pictures_without_regression(&before, &before));
        for after in [
            ([3, 3], earlier.1.clone()),
            ([2, 3], [vec![1, 1, 3], vec![1, 2, 3]]),
            ([2, 3], [vec![1, 1, 2], vec![1, 3, 3]]),
            ([2, 3], [vec![1, 1], vec![1, 2, 3]]),
        ] {
            assert!(!earlier_pictures_without_regression(&before, &after));
        }
    }

    #[test]
    fn legacy_local_overflow_is_a_measurable_bound_instead_of_an_early_search_abort() {
        let (state, mut v) = prefix_fixture();
        let CandidateForm::LinkedShared { flow, .. } = v.form else {
            unreachable!()
        };
        v.form = CandidateForm::Local(flow);
        v.borrowed_prefix_end = [None; 2];
        assert!(apply(&state, &v).is_none());
        assert_eq!(
            apply_with_page_guard(&state, &v, false)
                .unwrap()
                .cursor
                .map(|c| c.page),
            [2, 2]
        );
    }

    #[test]
    fn picture_page_bounds_track_every_instance_inside_an_atomic_shared_row() {
        let (state, v) = prefix_fixture();
        let limits = [vec![1, 2, 2], vec![1, 2, 2]];
        let next = apply_with_picture_guard(&state, &v, true, Some(&limits), None).unwrap();
        assert_eq!(next.pictures, [3, 3]);
        for mode in 0..2 {
            let mut earlier = limits.clone();
            earlier[mode][1] = 1;
            assert!(
                apply_with_picture_guard(&state, &v, true, Some(&earlier), None).is_none(),
                "The first image in a shared row cannot move later even if its last image retains its page"
            );
        }
    }

    #[test]
    fn fitting_answer_tails_release_width_but_never_override_pages_or_risk() {
        let side = State {
            cursor: [Cursor {
                page: 1,
                used: 80.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures: [0; 2],
        };
        let mut local = side.clone();
        local.cost.width_recoveries = 1;
        local.cost.changes = 1;
        assert!(compare(&local, &side).is_lt());
        assert!(
            !dominates(&side, &local),
            "An equivalent fixed column cannot discard width recovery"
        );
        local.cost.height = [0.1, 0.1];
        assert!(
            compare(&local, &side).is_lt(),
            "Normal outer question spacing cannot defeat the standard answer position"
        );
        for boundary in 0..3 {
            let mut worse = local.clone();
            match boundary {
                0 => worse.cursor[0].page += 1,
                1 => worse.cursor[1].page += 1,
                _ => worse.cost.possible_separated += 1,
            }
            assert!(compare(&side, &worse).is_lt(), "Higher-priority boundary {boundary}");
        }
    }

    #[test]
    fn residual_separation_prefers_shared_rows_without_overriding_pages_or_risk() {
        let mut side = State {
            cursor: [Cursor {
                page: 2,
                used: 80.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures: [0; 2],
        };
        side.cost.height = [90., 100.];
        let mut shared = side.clone();
        shared.cost.shared_owners = 2;
        shared.cost.sections.insert(
            0,
            SectionCost {
                separated: 0,
                shared: 2,
            },
        );
        shared.cost.height = [95., 105.];
        assert!(compare(&side, &shared).is_lt(), "No separation: keep height priority");
        side.cost.possible_separated = 1;
        shared.cost.possible_separated = 1;
        side.cost.sections.entry(0).or_default().separated = 1;
        shared.cost.sections.entry(0).or_default().separated = 1;
        assert!(
            compare(&shared, &side).is_lt(),
            "Residual separation: prefer a shared row"
        );
        assert!(
            !dominates(&side, &shared),
            "A compact prefix cannot discard a future shared-row choice"
        );
        let mut unrelated = shared.clone();
        unrelated.cost.sections.get_mut(&0).unwrap().shared = 0;
        unrelated.cost.sections.insert(
            1,
            SectionCost {
                separated: 0,
                shared: 2,
            },
        );
        assert!(
            compare(&side, &unrelated).is_lt(),
            "A choice-section risk must not force taller fill-section shared rows"
        );
        side.cost.possible_separated = 0;
        assert!(
            compare(&side, &shared).is_lt(),
            "Removing separation remains more important"
        );
        side.cost.possible_separated = 1;
        shared.cursor[1].page = 3;
        assert!(compare(&side, &shared).is_lt(), "Shared rows cannot increase pages");
    }

    #[test]
    fn uncertainty_cannot_reward_a_looser_prefix_with_the_same_at_risk_picture() {
        let mut compact = State {
            cursor: [Cursor {
                page: 2,
                used: 80.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures: [0; 2],
        };
        compact.cost.separated = [1, 1];
        compact.cost.possible_separated = 1;
        compact.cost.height = [100., 110.];
        let mut loose = compact.clone();
        loose.cost.separated = [1, 0];
        loose.cost.height = [118., 129.];
        assert!(
            compare(&compact, &loose).is_lt(),
            "A risk disappearing in only one budget is not a reliable layout improvement"
        );
        assert!(dominates(&compact, &loose));
        loose.cost.possible_separated = 0;
        assert!(
            compare(&loose, &compact).is_lt(),
            "Actually removing all estimated separation still outranks height"
        );
        loose.cursor[1].page = 3;
        assert!(compare(&compact, &loose).is_lt(), "The page limit retains priority");
    }

    #[test]
    fn possible_separation_counts_distinct_owners_across_budgets_once() {
        let state = State {
            cursor: [Cursor {
                page: 1,
                used: 0.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures: [0; 2],
        };
        let step = |height: f64, start: Option<usize>, picture: Option<usize>| Step {
            unit: Unit::body(height, picture.is_some()),
            start,
            pictures: picture.into_iter().collect(),
        };
        let natural = vec![
            step(240., Some(0), None),
            step(30., None, Some(0)),
            step(1., Some(1), None),
            step(1., None, Some(1)),
        ];
        let upper = vec![
            step(1., Some(0), None),
            step(1., None, Some(0)),
            step(240., Some(1), None),
            step(30., None, Some(1)),
        ];
        let mut v = Variant {
            first: 0,
            end: 2,
            usable_height_mm: PAGE_HEIGHT,
            sections: vec![0, 1],
            form: CandidateForm::Keep,
            fixed: false,
            baseline: false,
            steps: [natural.clone(), upper],
            borrowed_prefix_end: [None; 2],
            independent_prefix: None,
            height: [0.; 2],
            text_void: [0.; 2],
            recovered_answers: 0,
            short_owners: true,
            sparse_rows: 0,
            solution_baseline: None,
            joins_following: false,
        };
        let different = apply(&state, &v).unwrap();
        assert_eq!(different.cost.separated, [1, 1]);
        assert_eq!(different.cost.possible_separated, 2);
        assert_eq!(different.cost.sections[&0].separated, 1);
        assert_eq!(different.cost.sections[&1].separated, 1);
        v.steps[1] = natural;
        let same = apply(&state, &v).unwrap();
        assert_eq!(same.cost.separated, [1, 1]);
        assert_eq!(same.cost.possible_separated, 1);
    }

    struct Metrics;
    impl PrintMetrics for Metrics {
        fn text_width_pt(&self, s: &str, font: f64) -> Option<f64> {
            Some(s.chars().count() as f64 * font / 2.)
        }
        fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
            Some(font * 1.2)
        }
        fn math_size_pt(
            &self,
            _: &math_bank_core::export_tree::Node,
            font: f64,
        ) -> Option<(f64, f64)> {
            Some((font, font))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
            None
        }
    }

    #[test]
    fn equal_geometry_prefers_no_borrowing_and_full_width_answers_are_not_local_only() {
        let mut borrowed = initial(&crate::prototype_document(), &Metrics).unwrap();
        let direct = borrowed.clone();
        borrowed.cost.borrowed_questions = 1;
        assert!(compare(&direct, &borrowed).is_lt());
        assert!(!dominates(&borrowed, &direct));
        let answer = Block::Paragraph {
            content: vec![Inline::AnswerSlot {
                width_mm: 8.,
                fence_width_mm: 2.,
                parentheses: Some("()".into()),
                marker_width_mm: 0.,
                right_align: None,
            }],
        };
        assert!(full_width_answer(&[answer.clone()]));
        assert!(!full_width_answer(&[Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![100.],
                rows: vec![vec![cell(vec![answer])]],
            },
        }]));
    }

    #[test]
    fn text_side_holes_count_visible_grid_text_once_and_preserve_higher_priority_rules() {
        let image = crate::prototype_document().questions[0]
            .blocks
            .iter()
            .find(|b| matches!(b, Block::Figure { .. }))
            .unwrap()
            .clone();
        let Block::Figure { mut value } = image else {
            unreachable!()
        };
        value.height_mm = 40.;
        let paragraph = Block::Paragraph {
            content: vec![Inline::Text {
                text: "正文".into(),
                style: crate::TextStyle::Normal,
            }],
        };
        let mut right = cell(vec![Block::Figure { value }]);
        right.row_span = 3;
        let grid = Block::Table {
            value: Table {
                role: TableRole::FlowGrid,
                caption: None,
                columns_mm: vec![138., 3., 34.],
                rows: vec![
                    vec![
                        cell(vec![Block::FlowBox {
                            content: vec![paragraph.clone()],
                            height_mm: 8.,
                            gap_before_mm: 0.,
                        }]),
                        TableCell {
                            row_span: 3,
                            ..cell(vec![])
                        },
                        right,
                    ],
                    vec![cell(vec![Block::FlowBox {
                        content: vec![paragraph],
                        height_mm: 8.,
                        gap_before_mm: 0.,
                    }])],
                    vec![cell(vec![])],
                ],
            },
        };
        let hole = text_void(&[grid], true, &Metrics).unwrap();
        assert!(
            hole > 0. && hole < 20.,
            "Continuations and blank reserve rows cannot count as text or duplicate the picture: {hole}"
        );
        let mut a = initial(&crate::prototype_document(), &Metrics).unwrap();
        let mut b = a.clone();
        a.cost.text_void = [10.; 2];
        assert!(compare(&b, &a).is_lt());
        b.cost.possible_separated = 1;
        assert!(
            compare(&a, &b).is_lt(),
            "Picture association stays ahead of hole reduction"
        );
        a.cursor[1].page += 1;
        assert!(compare(&b, &a).is_lt(), "Page count stays ahead of hole reduction");
    }

    #[test]
    fn an_earlier_cursor_is_not_safe_dominance_for_nonfinal_blank() {
        let state = |used| State {
            cursor: [Cursor {
                page: 1,
                used,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures: [0; 2],
        };
        let early = state(100.);
        let late = state(200.);
        assert!(!dominates(&early, &late));
        let next_page = Variant {
            first: 0,
            end: 1,
            usable_height_mm: PAGE_HEIGHT,
            sections: vec![0],
            form: CandidateForm::Keep,
            fixed: false,
            baseline: true,
            borrowed_prefix_end: [None; 2],
            independent_prefix: None,
            steps: std::array::from_fn(|_| {
                vec![Step {
                    unit: Unit::page_break(),
                    start: None,
                    pictures: vec![],
                }]
            }),
            height: [0.; 2],
            text_void: [0.; 2],
            recovered_answers: 0,
            short_owners: true,
            sparse_rows: 0,
            solution_baseline: None,
            joins_following: false,
        };
        assert!(
            compare(
                &apply(&late, &next_page).unwrap(),
                &apply(&early, &next_page).unwrap()
            )
            .is_lt()
        );
        assert!(dominates(&early, &early));
        let mut joined = early.clone();
        joined.after_flow = true;
        assert!(
            !dominates(&early, &joined) && !dominates(&joined, &early),
            "Tail-clearance state changes the next question's cost and must survive pruning"
        );
    }

    #[test]
    fn a_shorter_sequence_that_adds_a_page_loses() {
        let state = State {
            cursor: [Cursor {
                page: 1,
                used: 230.,
                space: 0.,
                known: true,
            }; 2],
            cost: Cost::default(),
            previous: None,
            variant: None,
            after_flow: false,
            pictures: [0; 2],
        };
        let variant = |heights: &[f64]| Variant {
            first: 0,
            end: 2,
            usable_height_mm: PAGE_HEIGHT,
            sections: vec![0; 2],
            form: CandidateForm::Keep,
            fixed: false,
            baseline: false,
            borrowed_prefix_end: [None; 2],
            independent_prefix: None,
            height: [heights.iter().sum(); 2],
            text_void: [0.; 2],
            recovered_answers: 0,
            short_owners: true,
            sparse_rows: 0,
            solution_baseline: None,
            joins_following: false,
            steps: std::array::from_fn(|_| {
                heights
                    .iter()
                    .map(|h| Step {
                        unit: Unit::body(*h, false),
                        start: None,
                        pictures: vec![],
                    })
                    .collect()
            }),
        };
        let longer = apply(&state, &variant(&[30., 30., 20., 200.])).unwrap();
        let shorter = apply(&state, &variant(&[35., 35., 200.])).unwrap();
        assert_eq!(longer.cursor[0].page, 2);
        assert_eq!(shorter.cursor[0].page, 3);
        assert!(longer.cost.height[0] > shorter.cost.height[0]);
        assert!(compare(&longer, &shorter).is_lt());
    }

    #[test]
    fn bounded_search_finishes_instead_of_restoring_fixed_rows_and_disabled_search_is_safe() {
        let mut doc = crate::prototype_document();
        doc.questions.truncate(1);
        let picture = doc.questions[0]
            .blocks
            .iter()
            .find_map(|b| {
                if let Block::Figure { value } = b {
                    Some(value.clone())
                } else {
                    None
                }
            })
            .unwrap();
        let mut q = doc.questions[0].clone();
        q.kind = QuestionKind::Fill;
        q.answer_lines = 0;
        q.answer = None;
        q.allow_neighbour_flow = true;
        q.blocks = vec![Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![138., 3., 34.],
                rows: vec![vec![
                    cell(vec![Block::Paragraph {
                        content: vec![Inline::Text {
                            text: "Complete condition".into(),
                            style: crate::TextStyle::Normal,
                        }],
                    }]),
                    cell(vec![]),
                    cell(vec![
                        Block::Figure { value: picture },
                        Block::Caption {
                            content: vec![Inline::Text {
                                text: "Caption".into(),
                                style: crate::TextStyle::Normal,
                            }],
                        },
                    ]),
                ]],
            },
        }];
        doc.questions = vec![q.clone(), q];
        doc.questions[0].figure_group_start = true;
        doc.questions[1].figure_group_end = true;
        doc.auto_figures = (0..2)
            .map(|question| crate::AutoFigure {
                question,
                horizontal_units: 1,
            })
            .collect();
        let anatomy = DocumentAnatomy::analyze(&doc, None, |_| false);
        for baseline in [true, false] {
            let v = build_variant(
                &doc,
                &anatomy,
                &Metrics,
                0,
                2,
                CandidateForm::Shared(vec![0, 1]),
                false,
                baseline,
            )
            .unwrap();
            let mut emitted = doc.clone();
            commit(&mut emitted, &doc, &anatomy, &Metrics, &v);
            assert_eq!(
                emitted.questions[0].keep_figure_group, !baseline,
                "The emitted reading contract must match the measured candidate, including a legacy unbound baseline"
            );
        }
        let mut bounded = doc.clone();
        let report = select_with_limit(&mut bounded, &Metrics, 1).unwrap();
        assert_eq!(report["status"], "selected");
        assert!(report["search"]["pruned_states"].as_u64().unwrap() > 0);
        assert!(
            report["search"]["protected_baseline_states"].as_u64().unwrap() > 0,
            "A narrow frontier still retains the complete legal baseline"
        );
        assert_eq!(bounded.questions.len(), doc.questions.len());
        bounded.validate().unwrap();
        for profile in ["natural", "conservative"] {
            assert!(
                report["selected"]["pages"][profile].as_u64().unwrap()
                    <= report["baseline"]["pages"][profile].as_u64().unwrap()
            );
        }
        let mut renamed = doc.clone();
        for (i, q) in renamed.questions.iter_mut().enumerate() {
            q.stable_id = format!("renamed-{i}");
            q.original_number = format!("{}", i + 123);
        }
        let again = select_with_limit(&mut renamed, &Metrics, 1).unwrap();
        assert_eq!(report["selected"], again["selected"]);
        let mut scoped = doc.clone();
        for q in &mut scoped.questions {
            q.figure_group_start = false;
            q.figure_group_end = false;
        }
        let outside = scoped.questions[0].clone();
        select_scope(&mut scoped, &Metrics, 1, 2).unwrap();
        assert_eq!(scoped.questions[0], outside);
        assert!(
            scoped.short_flows.iter().all(|f| f.first >= 1),
            "Window selection cannot introduce a new flow outside its scope"
        );
        let report = select_with_limit(&mut doc, &Metrics, 0).unwrap();
        assert_eq!(report["reason"], "state-budget-disabled");
        assert!(doc.auto_figures.is_empty() && doc.figure_choices_done);
        assert!(doc.questions[0].figure_group_start && doc.questions[1].figure_group_end);
        doc.validate().unwrap();
    }
}
