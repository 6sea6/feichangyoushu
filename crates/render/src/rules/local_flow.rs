//! Cross-question local borrowing & compact-pair rules (`short-fill-pair`,
//! `adjacent-sides`, `local-band`) controlled by [`PrintLayoutSpec::allow_neighbour_borrowing`].

use super::{CandidateForm, ProposedCandidate, QuestionLayoutRule, RuleContext};
use crate::{
    Block, ExportDocument, Inline, QuestionKind, ShortQuestionFlow, Table, TableRole,
    anatomy::{
        DocumentAnatomy, SingleFigureAnatomy, cell, plain_neighbour, resize_blocks, same_context,
        text_allowed,
    },
    page_fit::{self, SAFE_BOTTOM},
};
use math_bank_core::print_rules::{PT_MM, PrintMetrics};
use std::collections::BTreeMap;

pub(crate) struct CompactFillPairRule;

impl QuestionLayoutRule for CompactFillPairRule {
    fn id(&self) -> &'static str {
        "compact-fill-pair"
    }

    fn propose(
        &self,
        ctx: &RuleContext<'_>,
        anchor: usize,
        out: &mut Vec<ProposedCandidate>,
    ) {
        if anchor + 1 >= ctx.doc.questions.len() || ctx.blocked[anchor + 1] {
            return;
        }
        if let Some(flow) = compact_text_pair(ctx.doc, anchor, ctx.metrics) {
            out.push(ProposedCandidate {
                first: anchor,
                end: anchor + 2,
                form: CandidateForm::CompactText(Box::new(flow)),
            });
        }
    }
}

pub(crate) struct AdjacentSidesRule;

impl QuestionLayoutRule for AdjacentSidesRule {
    fn id(&self) -> &'static str {
        "adjacent-sides"
    }

    fn propose(
        &self,
        ctx: &RuleContext<'_>,
        anchor: usize,
        out: &mut Vec<ProposedCandidate>,
    ) {
        if !ctx.anatomy.single.contains_key(&anchor)
            || anchor + 1 >= ctx.doc.questions.len()
            || ctx.blocked[anchor + 1]
        {
            return;
        }
        if let Some(flow) = adjacent_sides(ctx.doc, ctx.anatomy, anchor, ctx.metrics) {
            out.push(ProposedCandidate {
                first: anchor,
                end: anchor + 2,
                form: CandidateForm::Adjacent(Box::new(flow)),
            });
        }
    }
}

pub(crate) struct LocalBandRule;

impl QuestionLayoutRule for LocalBandRule {
    fn id(&self) -> &'static str {
        "local-band"
    }

    fn propose(
        &self,
        ctx: &RuleContext<'_>,
        anchor: usize,
        out: &mut Vec<ProposedCandidate>,
    ) {
        if !ctx.doc.layout_spec.allow_neighbour_borrowing
            || !ctx.anatomy.single.contains_key(&anchor)
        {
            return;
        }
        let n = ctx.doc.questions.len();
        let body_width = ctx.doc.layout_spec.body_width_mm();
        let usable_height = ctx.doc.layout_spec.usable_height_mm();
        let (mut first, mut end) = (anchor, anchor + 1);
        while first > 0
            && !ctx.blocked[first - 1]
            && !ctx.anatomy.single.contains_key(&(first - 1))
            && plain_neighbour(&ctx.doc.questions[first - 1])
            && same_context(ctx.doc, anchor, first - 1)
        {
            first -= 1;
        }
        while end < n
            && !ctx.blocked[end]
            && !ctx.anatomy.single.contains_key(&end)
            && plain_neighbour(&ctx.doc.questions[end])
            && same_context(ctx.doc, anchor, end)
        {
            end += 1;
        }
        let mut lower_heights = vec![0.0];
        let mut unknown = vec![0usize];
        for q in first..end {
            let body = if q == anchor {
                ctx.anatomy.single[&anchor].text.as_slice()
            } else {
                ctx.doc.questions[q].blocks.as_slice()
            };
            let measured = page_fit::height_mm(body, body_width, ctx.metrics, false);
            lower_heights
                .push(lower_heights.last().unwrap() + measured.unwrap_or(0.0) + 8.0 * PT_MM);
            unknown.push(unknown.last().unwrap() + usize::from(measured.is_none()));
        }
        let draft_holder;
        let eval_doc = if crate::short_flow::has_side_layout(&ctx.doc.questions[anchor].blocks) {
            ctx.doc
        } else if let Some(mut whole) = super::materialize_questions(
            ctx.doc,
            ctx.anatomy,
            ctx.metrics,
            anchor,
            anchor + 1,
            &CandidateForm::Whole,
            false,
            false,
        ) {
            let mut d = ctx.doc.clone();
            d.questions[anchor] = whole.remove(0);
            draft_holder = Some(d);
            draft_holder.as_ref().unwrap()
        } else {
            return;
        };
        let mut locals = BTreeMap::<(usize, usize), ShortQuestionFlow>::new();
        let rank = |f: &ShortQuestionFlow| {
            (
                !f.existing_space,
                f.borrowed_above + f.borrowed_below,
                f.borrowed_above.abs_diff(f.borrowed_below),
                f.borrowed_above,
            )
        };
        let mut insert_flow = |flow: ShortQuestionFlow| {
            let key = (flow.first, flow.first + flow.count);
            if locals.get(&key).is_none_or(|old| rank(&flow) < rank(old)) {
                locals.insert(key, flow);
            }
        };
        for a in (first..=anchor).rev() {
            for b in anchor + 1..=end {
                if unknown[b - first] != unknown[a - first]
                    || lower_heights[b - first] - lower_heights[a - first]
                        > usable_height - SAFE_BOTTOM
                {
                    break;
                }
                if let Some(flow) = crate::short_flow::candidate(eval_doc, anchor, a, b, ctx.metrics)
                {
                    insert_flow(flow);
                }
                if b > anchor + 1
                    && let Some(flow) = crate::short_flow::candidate_covering_neighbour(
                        eval_doc,
                        anchor,
                        a,
                        b,
                        b,
                        ctx.metrics,
                    )
                {
                    insert_flow(flow);
                }
            }
        }
        for ((a, b), flow) in locals {
            out.push(ProposedCandidate {
                first: a,
                end: b,
                form: CandidateForm::Local(Box::new(flow)),
            });
        }
    }
}

pub(crate) fn compact_text_pair(
    document: &ExportDocument,
    first: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ShortQuestionFlow> {
    let spec = &document.layout_spec;
    let qs = document.questions.get(first..first + 2)?;
    if document.inline_teacher()
        || !spec.allow_neighbour_borrowing
        || !same_context(document, first, first + 1)
        || qs.iter().any(|q| {
            q.kind != QuestionKind::Fill
                || q.tail_policy != crate::TailPolicy::AutoFigures
                || !q.allow_neighbour_flow
                || q.answer_lines > 0
                || q.starts_new_page()
                || q.figure_group_start
                || q.figure_group_end
                || q.number_embedded
                || !matches!(q.blocks.as_slice(), [Block::Paragraph { .. }])
                || !text_allowed(&q.blocks)
        })
    {
        return None;
    }
    let gap_mm = spec.figure_row_gap_mm;
    let col_mm = spec.equal_columns_width_mm(2, gap_mm);
    let measure_width = col_mm - 1.0;
    let font_pt = spec.body_font_pt;
    let mut contents = Vec::new();
    for (offset, q) in qs.iter().enumerate() {
        let body = q.numbered_body_blocks(first + offset + 1);
        let [Block::Paragraph { content }] = body.as_slice() else {
            return None;
        };
        let mut height = 0.0_f64;
        for office in [false, true] {
            let lines = page_fit::reader_lines(
                content,
                measure_width,
                font_pt,
                &page_fit::page_tail::Reader(metrics, office),
                false,
                office,
            )?;
            if lines.len() != 1 {
                return None;
            }
            height = height.max(lines[0]);
        }
        contents.push(vec![Block::FlowBox {
            content: body,
            height_mm: height,
            gap_before_mm: 8.0 * PT_MM,
        }]);
    }
    Some(ShortQuestionFlow {
        first,
        count: 2,
        owner_offset: 0,
        borrowed_above: 0,
        borrowed_below: 0,
        existing_space: true,
        prefix: vec![],
        suffix: vec![],
        table: Table {
            role: TableRole::FlowGrid,
            caption: None,
            columns_mm: vec![col_mm, gap_mm, col_mm],
            rows: vec![vec![
                cell(contents.remove(0)),
                cell(vec![]),
                cell(contents.remove(0)),
            ]],
        },
    })
}

pub(crate) fn adjacent_sides(
    doc: &ExportDocument,
    anatomy: &DocumentAnatomy,
    first: usize,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ShortQuestionFlow> {
    let spec = &doc.layout_spec;
    if doc.inline_teacher() || !spec.allow_neighbour_borrowing {
        return None;
    }
    let end = first.checked_add(2)?;
    if end > doc.questions.len() || !same_context(doc, first, first + 1) {
        return None;
    }
    let owners = &doc.questions[first..end];
    if owners.iter().any(|q| {
        q.kind == QuestionKind::Solution
            || !q.allow_neighbour_flow
            || q.answer_lines > 0
            || q.starts_new_page()
    }) {
        return None;
    }
    let multi = !anatomy.single.contains_key(&(first + 1));
    let neighbour = anatomy
        .single
        .get(&(first + 1))
        .or_else(|| anatomy.multi_side.get(&(first + 1)))?;
    let parts = [anatomy.single.get(&first)?, neighbour];
    let picture_width = parts.iter().map(|p| p.width).fold(0.0_f64, f64::max);
    let body_width = spec.body_width_mm();
    let side_gap = spec.side_gap_mm;
    let width = body_width - side_gap - picture_width;
    if picture_width > 80.0 || width < spec.min_side_prose_mm {
        return None;
    }
    if multi {
        return prefix_neighbour(doc, first, parts[0], parts[1], width, metrics);
    }
    let mut text = Vec::new();
    let mut pictures = Vec::new();
    let mut photo_heights = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if !matches!(
            p.picture.as_slice(),
            [Block::Figure { .. }, Block::Caption { .. }]
        ) {
            return None;
        }
        photo_heights.push(crate::short_flow::picture_height(&p.picture)?);
        let mut q = owners[i].clone();
        q.blocks = resize_blocks(&p.text, width, metrics)?;
        let body = q.numbered_body_blocks(first + i + 1);
        page_fit::height_mm(&body, width, metrics, true)?;
        text.push(body);
        pictures.push(Block::Table {
            value: Table {
                role: TableRole::Figures,
                caption: None,
                columns_mm: vec![p.width],
                rows: vec![vec![cell(p.picture.clone())]],
            },
        });
    }
    for conservative in [false, true] {
        let t0 = page_fit::height_mm(&text[0], width, metrics, conservative)?;
        let t1 = page_fit::height_mm(&text[1], width, metrics, conservative)?;
        let p0 = page_fit::height_mm(&parts[0].picture, parts[0].width, metrics, conservative)?;
        let p1 = page_fit::height_mm(&parts[1].picture, parts[1].width, metrics, conservative)?;
        let gap = 8.0 * PT_MM;
        let starts = [gap, gap + t0 + gap];
        let ends = [gap + t0, gap + t0 + gap + t1];
        let centers = [
            1.0 + photo_heights[0] / 2.0,
            p0 + 2.0 + 1.0 + photo_heights[1] / 2.0,
        ];
        if (0..2).any(|i| centers[i] < starts[i] || centers[i] > ends[i]) {
            return None;
        }
        if p0 - t0 < spec.answer_line_height_mm {
            return None;
        }
        let paired = (t0 + gap + t1).max(p0 + 2.0 + p1) + gap;
        let separate = p0.max(t0) + p1.max(t1) + 2.0 * gap;
        if paired > 80.0 || paired + 0.1 >= separate {
            return None;
        }
    }
    Some(ShortQuestionFlow {
        first,
        count: 2,
        owner_offset: 0,
        borrowed_above: 0,
        borrowed_below: 0,
        existing_space: false,
        prefix: vec![],
        suffix: vec![],
        table: Table {
            role: TableRole::ShortFlow,
            caption: None,
            columns_mm: vec![width, side_gap, picture_width],
            rows: vec![vec![
                cell(vec![Block::Table {
                    value: Table {
                        role: TableRole::QuestionStack,
                        caption: None,
                        columns_mm: vec![width],
                        rows: text.into_iter().map(|body| vec![cell(body)]).collect(),
                    },
                }]),
                cell(vec![]),
                cell(pictures),
            ]],
        },
    })
}

fn prefix_neighbour(
    doc: &ExportDocument,
    first: usize,
    owner: &SingleFigureAnatomy,
    next: &SingleFigureAnatomy,
    width: f64,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ShortQuestionFlow> {
    let spec = &doc.layout_spec;
    let body_width = spec.body_width_mm();
    let side_gap = spec.side_gap_mm;
    let usable_height = spec.usable_height_mm();
    let mut q = doc.questions[first].clone();
    q.blocks = resize_blocks(&owner.text, width, metrics)?;
    let own = q.numbered_body_blocks(first + 1);
    let center = 1.0 + crate::short_flow::picture_height(&owner.picture)? / 2.0;
    for conservative in [false, true] {
        let own_height = page_fit::height_mm(&own, width, metrics, conservative)?;
        if center < 8.0 * PT_MM || center > 8.0 * PT_MM + own_height {
            return None;
        }
    }
    let original_width = body_width - side_gap - next.width;
    q = doc.questions[first + 1].clone();
    q.blocks = resize_blocks(&next.text, original_width, metrics)?;
    let next_body = q.numbered_body_blocks(first + 2);
    let mut best: Option<((f64, f64, usize), ShortQuestionFlow)> = None;
    for cut in 1..next_body.len() {
        if !next_body[..cut]
            .iter()
            .all(|b| matches!(b, Block::Paragraph { .. }))
        {
            break;
        }
        let prefix = resize_blocks(&next_body[..cut], width, metrics)?;
        let remainder = next_body[cut..].to_vec();
        let band = Table {
            role: TableRole::ShortFlow,
            caption: None,
            columns_mm: vec![width, side_gap, owner.width],
            rows: vec![vec![
                cell(vec![Block::Table {
                    value: Table {
                        role: TableRole::QuestionStack,
                        caption: None,
                        columns_mm: vec![width],
                        rows: vec![vec![cell(own.clone())], vec![cell(prefix.clone())]],
                    },
                }]),
                cell(vec![]),
                cell(owner.picture.clone()),
            ]],
        };
        let suffix = vec![Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![original_width, side_gap, next.width],
                rows: vec![vec![
                    cell(remainder),
                    cell(vec![]),
                    cell(next.picture.clone()),
                ]],
            },
        }];
        let mut body = vec![Block::Table { value: band.clone() }];
        body.extend(suffix.clone());
        let mut fits = true;
        let (mut weights, mut holes) = ([0.0; 2], [0.0; 2]);
        for (mode, office) in [false, true].into_iter().enumerate() {
            let height = |bs: &[Block], w| -> Option<f64> {
                let us = page_fit::page_tail::selection_blocks_with_spec(
                    bs, w, 0, 1.0, office, metrics, spec,
                )?;
                let (mut h, mut gap) = (0.0, 0.0_f64);
                for u in us {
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
                Some(h + if office { gap } else { 0.0 })
            };
            let gap = 8.0 * PT_MM;
            let prose = height(&own, width)?;
            let picture = height(&owner.picture, owner.width)?;
            let sample = [Inline::Text {
                text: "正文".into(),
                style: crate::TextStyle::Normal,
            }];
            let lines = page_fit::reader_lines(
                &sample,
                body_width,
                spec.body_font_pt,
                &page_fit::page_tail::Reader(metrics, office),
                false,
                office,
            )?[0];
            let filled = prose + gap + height(&prefix, width)?;
            let separate = height(&owner.picture, owner.width)?.max(prose)
                + height(&next_body, original_width)?.max(height(&next.picture, next.width)?)
                + 2.0 * gap;
            let joined = height(&body, body_width)? + gap;
            fits &= picture - prose > 2.0 * lines
                && filled > prose + lines
                && joined + 0.1 < separate
                && joined <= usable_height - SAFE_BOTTOM;
            holes[mode] =
                page_fit::figure_choices::text_void_with_spec(&body, office, metrics, spec)?;
            weights[mode] = joined + holes[mode];
        }
        if fits {
            let rank = (holes[0].max(holes[1]), weights[0].max(weights[1]), cut);
            if best.as_ref().is_none_or(|(old, _)| rank < *old) {
                best = Some((
                    rank,
                    ShortQuestionFlow {
                        first,
                        count: 2,
                        owner_offset: 0,
                        borrowed_above: 0,
                        borrowed_below: 1,
                        existing_space: false,
                        prefix: vec![],
                        table: band,
                        suffix,
                    },
                ));
            }
        }
    }
    best.map(|(_, flow)| flow)
}

pub(crate) fn rebuild_pair(
    document: &ExportDocument,
    flow: &ShortQuestionFlow,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ShortQuestionFlow> {
    let first = flow.first;
    let mut single = std::collections::HashMap::new();
    let mut multi_side = std::collections::HashMap::new();
    for idx in first..(first + 2).min(document.questions.len()) {
        if let Some(p) = SingleFigureAnatomy::parse(&document.questions[idx]) {
            single.insert(idx, p);
        } else if let Some(ms) = SingleFigureAnatomy::parse_multi_side(&document.questions[idx]) {
            multi_side.insert(idx, ms);
        }
    }
    let mut anatomy =
        DocumentAnatomy::from_parts(document.questions.len(), single, std::collections::HashMap::new());
    anatomy.multi_side = multi_side;
    adjacent_sides(document, &anatomy, first, metrics)
}
