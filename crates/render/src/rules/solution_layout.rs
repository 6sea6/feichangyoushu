//! Solution-specific layout rules:
//! 1. `recover_solutions`: recover separated automatic solution diagrams into `question-right`.
//! 2. `relax_solutions`: promote narrowed solution prose paragraphs back to full width when
//!    the complete working-line budget fits without increasing question height or pages.

use super::CandidateForm;
use crate::{
    Block, ExportDocument, ExportQuestion, PrintLayoutSpec, QuestionKind, Table, TableRole,
    anatomy::{DocumentAnatomy, SingleFigureAnatomy, cell, resize_blocks},
    page_fit,
};
use math_bank_core::print_rules::PrintMetrics;
use serde_json::{Value, json};
use std::collections::HashMap;

pub(crate) fn recover_solutions(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Value {
    let mut adjustments = Vec::new();
    if document.inline_teacher() {
        return json!({"adjustments": adjustments});
    }
    let spec = document.layout_spec.clone();
    let min_prose = spec.min_solution_prose_mm;
    let usable_side = document.layout_spec.body_width_mm() - document.layout_spec.side_gap_mm;
    for owner in 0..document.questions.len() {
        let q = &document.questions[owner];
        if q.kind != QuestionKind::Solution
            || q.tail_policy != crate::TailPolicy::AutoFigures
            || q.answer_lines > 0
            || q.spacing_reduction > 0
            || q.compact_spacing
            || q.starts_new_page()
            || document.on_figure_answers.iter().any(|o| o.question == owner)
        {
            continue;
        }
        let Some((separated, deferred)) = page_fit::page_tail::picture_boundary(document, owner, metrics) else { continue };
        if !separated && !deferred {
            continue;
        }
        let Some(p) = SingleFigureAnatomy::parse(q)
            .filter(|p| !p.text.is_empty() && usable_side - p.width >= min_prose)
        else {
            continue;
        };
        // Moving a bottom band beside prose consumes part of its writing area.
        // Recovery may keep zero added lines only if that budget still fits.
        if let Some(context) = document.auto_solutions.iter().find(|s| s.question == owner) {
            let free = usable_side - p.width;
            let enough = [false,true].into_iter().all(|office| {
                page_fit::page_tail::solution_overlap_height_with_spec(q,&p.text,free,metrics,office,&spec)
                    .is_some_and(|overlap| solution_lines(context.target_lines,p.height-overlap,free,&spec)==0)
            });
            if !enough { continue; }
        }
        let anatomy = DocumentAnatomy::from_parts(
            document.questions.len(),
            HashMap::from([(owner, p)]),
            HashMap::new(),
        );
        let Some(mut changed) = super::materialize_questions(
            document,
            &anatomy,
            metrics,
            owner,
            owner + 1,
            &CandidateForm::Whole,
            false,
            false,
        ) else {
            continue;
        };
        let Some((before_pages, before_pictures)) =
            page_fit::page_tail::selection_picture_pages(document, metrics)
        else {
            continue;
        };
        let mut candidate = document.clone();
        candidate.questions[owner] = changed.remove(0);
        if page_fit::page_tail::separated_question(&candidate, owner, metrics) != Some(false) {
            continue;
        }
        let Some((pages, pictures)) =
            page_fit::page_tail::selection_picture_pages(&candidate, metrics)
        else {
            continue;
        };
        if (0..2).any(|i| {
            pages[i] > before_pages[i]
                || pictures[i].len() != before_pictures[i].len()
                || pictures[i]
                    .iter()
                    .zip(&before_pictures[i])
                    .any(|(a, b)| a > b)
        }) {
            continue;
        }
        if !separated && !(0..2).any(|mode| pictures[mode].iter().zip(&before_pictures[mode]).any(|(a, b)| a < b)) {
            continue;
        }
        if !separated && !page_fit::page_tail::balanced_solution_reflow(document, &candidate, metrics) {
            continue;
        }
        *document = candidate;
        adjustments.push(json!({
            "question": owner + 1,
            "layout": "question-right",
            "pages_before": before_pages,
            "pages_after": pages,
            "outside_scope": "retained selected layout"
        }));
    }
    json!({"adjustments": adjustments})
}

fn solution_lines(target: u8, height: f64, free_width: f64, spec: &PrintLayoutSpec) -> u8 {
    use math_bank_core::print_rules::answer_space::{remaining_lines, writable_credit_mm};
    let credit = writable_credit_mm(height, free_width, spec.body_width_mm(), spec.answer_line_height_mm);
    remaining_lines(target.into(), credit, spec.answer_line_height_mm) as u8
}

fn split_body(
    question: &ExportQuestion,
    parts: &SingleFigureAnatomy,
    split: usize,
    spec: &PrintLayoutSpec,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<ExportQuestion> {
    let body_width = spec.body_width_mm();
    let side_gap = spec.side_gap_mm;
    let mut result = question.clone();
    let mut head = resize_blocks(&parts.text[..split], body_width, metrics)?;
    let picture = Block::Table {
        value: Table {
            role: TableRole::Figures,
            caption: None,
            columns_mm: vec![parts.width],
            rows: vec![vec![cell(parts.picture.clone())]],
        },
    };
    if split == parts.text.len() {
        head.push(picture);
    } else {
        let width = body_width - side_gap - parts.width;
        if width < spec.min_solution_prose_mm {
            return None;
        }
        let text = resize_blocks(&parts.text[split..], width, metrics)?;
        head.push(Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![width, side_gap, parts.width],
                rows: vec![vec![cell(text), cell(vec![]), cell(vec![picture])]],
            },
        });
    }
    result.blocks = head;
    Some(result)
}

/// Page-boundary alternatives keep the original diagram and writing count.
pub(crate) fn page_side_candidates(
    document: &ExportDocument, owner: usize, metrics: &(impl PrintMetrics + ?Sized),
) -> Vec<ExportDocument> {
    let question = &document.questions[owner];
    if !document.auto_solutions.iter().any(|s| s.question == owner) || document.inline_teacher()
        || question.tail_policy == crate::TailPolicy::Protected || question.starts_new_page()
        || question.figure_group_start || question.figure_group_end
    { return Vec::new(); }
    let (reading, working) = crate::model::split_working_tail(question.body_blocks());
    let mut body = question.clone();
    body.blocks = reading.to_vec();
    let Some(parts) = SingleFigureAnatomy::parse(&body) else {return Vec::new();};
    let old = if matches!(body.blocks.last(), Some(Block::Table {value}) if value.role == TableRole::Layout) {
        body.blocks.len() - 1
    } else { parts.text.len() };
    (0..old).rev().filter_map(|split| {
        let mut revised = split_body(&body, &parts, split, &document.layout_spec, metrics)?;
        revised.blocks.extend_from_slice(working);
        let mut candidate = document.clone();
        candidate.questions[owner] = revised;
        Some(candidate)
    }).collect()
}

pub(crate) fn relax_solutions(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Value {
    let mut changes = Vec::new();
    if document.inline_teacher() {
        return json!({"adjustments": changes});
    }
    let spec = document.layout_spec.clone();
    let usable_side = spec.body_width_mm() - spec.side_gap_mm;
    for context in document.auto_solutions.clone() {
        let owner = context.question;
        let original = document.questions[owner].clone();
        if original.kind != QuestionKind::Solution
            || original.tail_policy == crate::TailPolicy::Protected
            || original.starts_new_page()
            || original.figure_group_start
            || original.figure_group_end
        {
            continue;
        }
        let Some(p) = SingleFigureAnatomy::parse(&original) else {
            continue;
        };
        if p.text.is_empty()
            || p.text
                .iter()
                .any(|b| !matches!(b, Block::Paragraph { .. }))
        {
            continue;
        }
        let old_split = if matches!(
            original.blocks.last(),
            Some(Block::Table { value }) if value.role == TableRole::Layout
        ) {
            original.blocks.len() - 1
        } else {
            p.text.len()
        };
        let Some(old_height) =
            page_fit::page_tail::complete_solution_height_with_spec(&original, owner, metrics, office, &spec)
        else {
            continue;
        };
        let side_width = usable_side - p.width;
        let body_width = spec.body_width_mm();
        let mut numbered_q = original.clone();
        numbered_q.blocks = original.numbered_body_blocks(owner + 1);
        let numbered_text = SingleFigureAnatomy::parse(&numbered_q)
            .map(|np| np.text)
            .filter(|t| t.len() == p.text.len())
            .unwrap_or_else(|| p.text.clone());
        let figure_height = p.height;
        let mut best: Option<(usize, f64, ExportQuestion)> = None;
        let mut trials = Vec::new();
        for split in old_split + 1..=p.text.len() {
            // Only promote up to a paragraph that actually wraps more in the narrow side column;
            // pushing unwrapped single-line prose above the diagram leaves a hollow top-right corner.
            let Some(narrow_h) = page_fit::page_tail::solution_overlap_height_with_spec(
                &original,
                &numbered_text[split - 1..split],
                side_width,
                metrics,
                office,
                &spec,
            ) else {
                continue;
            };
            let Some(full_h) = page_fit::page_tail::solution_overlap_height_with_spec(
                &original,
                &numbered_text[split - 1..split],
                body_width,
                metrics,
                office,
                &spec,
            ) else {
                continue;
            };
            if narrow_h <= full_h + 0.1 {
                continue;
            }
            let Some(mut candidate) = split_body(&original, &p, split, &spec, metrics) else {
                continue;
            };
            let overlap = if split == p.text.len() {
                0.0
            } else {
                let Some(value) = page_fit::page_tail::solution_overlap_height_with_spec(
                    &original,
                    &p.text[split..],
                    side_width,
                    metrics,
                    office,
                    &spec,
                ) else {
                    continue;
                };
                value
            };
            candidate.answer_lines = solution_lines(context.target_lines,figure_height-overlap,side_width,&spec);
            let Some(height) = page_fit::page_tail::complete_solution_height_with_spec(
                &candidate, owner, metrics, office, &spec,
            ) else {
                continue;
            };
            let mut trial = document.clone();
            trial.questions[owner] = candidate.clone();
            let fits = height <= old_height + 0.1
                && page_fit::page_tail::solution_layout_guard(
                    document, &trial, owner, metrics, office,
                ) == Some(true);
            trials.push(json!({
                "full_width_paragraphs": split,
                "height_mm": height,
                "answer_lines": candidate.answer_lines,
                "fits": fits
            }));
            if !fits {
                continue;
            }
            if best
                .as_ref()
                .is_none_or(|(rank, h, _)| split > *rank || split == *rank && height < *h)
            {
                best = Some((split, height, candidate));
            }
        }
        if let Some((split, height, candidate)) = best {
            changes.push(json!({
                "question": owner + 1,
                "full_width_paragraphs": split,
                "height_before_mm": old_height,
                "height_after_mm": height,
                "answer_lines_before": original.answer_lines,
                "answer_lines_after": candidate.answer_lines,
                "requested_lines": context.target_lines,
                "layout": if split == p.text.len() { "text-above-picture" } else { "full-stem-lower-right" },
                "trials": trials
            }));
            document.questions[owner] = candidate;
        } else if !trials.is_empty() {
            changes.push(json!({
                "question": owner + 1,
                "retained": true,
                "height_before_mm": old_height,
                "trials": trials
            }));
        }
    }
    json!({
        "adjustments": changes,
        "output_profile": if office { "word" } else { "native-pdf" }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Inline;

    struct Metrics;
    impl PrintMetrics for Metrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Some(text.chars().count() as f64 * font * 0.5)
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

    fn p(s: &str) -> Block {
        Block::Paragraph {
            content: vec![Inline::Text {
                text: s.into(),
                style: crate::TextStyle::Normal,
            }],
        }
    }

    fn fixture(long: bool) -> ExportDocument {
        let mut d = crate::prototype_document();
        d.questions.truncate(1);
        d.short_flows.clear();
        d.auto_figures.clear();
        let mut fig = d.questions[0]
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
        fig.width_mm = 40.;
        fig.height_mm = 23.;
        let q = &mut d.questions[0];
        q.kind = QuestionKind::Solution;
        q.answer = None;
        q.answer_lines = if long { 2 } else { 0 };
        q.score = None;
        q.tail_policy = crate::TailPolicy::SpacingOnly;
        q.spacing_reduction = 0;
        q.compact_spacing = false;
        q.tight_line_spacing = false;
        q.figure_group_start = false;
        q.figure_group_end = false;
        q.blocks = vec![Block::Table {
            value: Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![132., 3., 40.],
                rows: vec![vec![
                    cell(vec![
                        p(&if long {
                            "a".repeat(80)
                        } else {
                            "short".into()
                        }),
                        p("Unnumbered task."),
                    ]),
                    cell(vec![]),
                    cell(vec![Block::Table {
                        value: Table {
                            role: TableRole::Figures,
                            caption: None,
                            columns_mm: vec![40.],
                            rows: vec![vec![cell(vec![Block::Figure { value: fig }])]],
                        },
                    }]),
                ]],
            },
        }];
        d.auto_solutions = vec![crate::AutoSolution {
            question: 0,
            target_lines: if long { 3 } else { 0 },
            logical_columns: 1,
        }];
        d
    }

    #[test]
    fn complete_budget_can_make_full_width_prose_fit_without_growing_the_question() {
        let spec = PrintLayoutSpec::standard_a4();
        for office in [false, true] {
            for identity in ["original", "different-identity"] {
                let mut d = fixture(true);
                d.questions[0].stable_id = identity.into();
                let before = d.clone();
                let old = page_fit::page_tail::complete_solution_height_with_spec(
                    &d.questions[0],
                    0,
                    &Metrics,
                    office,
                    &spec,
                )
                .unwrap();
                let report = relax_solutions(&mut d, &Metrics, office);
                assert!(
                    report["adjustments"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|a| a["layout"].as_str().is_some()),
                    "{office}: {report}"
                );
                assert!(matches!(
                    d.questions[0].blocks.first(),
                    Some(Block::Paragraph { .. })
                ));
                assert!(
                    page_fit::page_tail::complete_solution_height_with_spec(
                        &d.questions[0],
                        0,
                        &Metrics,
                        office,
                        &spec
                    )
                    .unwrap()
                        <= old + 0.1
                );
                assert_eq!(d.auto_solutions, before.auto_solutions);
                assert_eq!(d.questions[0].stable_id, before.questions[0].stable_id);
                // Short trailing task did not wrap in the narrow column, so only the wrapped stem promotes.
                assert_eq!(
                    report["adjustments"][0]["layout"],
                    "full-stem-lower-right",
                    "{office}: {report}"
                );
                assert_eq!(report["adjustments"][0]["full_width_paragraphs"], 1);
                let selected = d.clone();
                relax_solutions(&mut d, &Metrics, office);
                assert_eq!(d, selected, "Repeated layout must be stable");
            }
        }
    }

    #[test]
    fn unwrapped_short_paragraphs_keep_figure_at_top_right_even_with_working_budget() {
        for office in [false, true] {
            for identity in ["orig-id", "swapped-id-999"] {
                let mut d = fixture(true);
                d.questions[0].stable_id = identity.into();
                d.questions[0].answer_lines = 3;
                d.auto_solutions[0].target_lines = 3;
                let fig = d.questions[0]
                    .blocks
                    .iter()
                    .find_map(|b| match b {
                        Block::Table { value } => value.rows[0][2].content.first().cloned(),
                        _ => None,
                    })
                    .unwrap();
                // Three single-line paragraphs (none wrapping in 126.6mm narrow column) beside a 45.4x24.2mm figure.
                let mut fig_block = fig;
                if let Block::Table { value } = &mut fig_block
                    && let Block::Figure { value: f } = &mut value.rows[0][0].content[0]
                {
                    f.width_mm = 45.4;
                    f.height_mm = 24.2;
                    value.columns_mm = vec![45.4];
                }
                d.questions[0].blocks = vec![Block::Table {
                    value: Table {
                        role: TableRole::Layout,
                        caption: None,
                        columns_mm: vec![126.6, 3.0, 45.4],
                        rows: vec![vec![
                            cell(vec![
                                p(&"a".repeat(52)),
                                p("(1) short task one."),
                                p("(2) short task two."),
                            ]),
                            cell(vec![]),
                            cell(vec![fig_block]),
                        ]],
                    },
                }];
                let before = d.clone();
                let report = relax_solutions(&mut d, &Metrics, office);
                assert_eq!(
                    d, before,
                    "unwrapped paragraphs must keep figure at top-right ({office}): {report}"
                );
            }
        }
    }

    #[test]
    fn a_taller_lower_picture_unknown_budget_and_protected_layout_keep_the_baseline() {
        for office in [false, true] {
            let mut d = fixture(false);
            let old = d.clone();
            relax_solutions(&mut d, &Metrics, office);
            assert_eq!(d, old);
            for protected in [false, true] {
                let mut d = fixture(true);
                if protected {
                    d.questions[0].tail_policy = crate::TailPolicy::Protected;
                } else {
                    d.auto_solutions.clear();
                }
                let old = d.clone();
                relax_solutions(&mut d, &Metrics, office);
                assert_eq!(d, old);
            }
        }
    }

    #[test]
    fn budget_overlap_uses_the_same_current_reader_spacing_as_the_candidate() {
        let spec = PrintLayoutSpec::standard_a4();
        for office in [false, true] {
            let mut d = fixture(true);
            let body = vec![p("First paragraph."), p("Unnumbered final task.")];
            let normal = page_fit::page_tail::solution_overlap_height_with_spec(
                &d.questions[0],
                &body,
                132.,
                &Metrics,
                office,
                &spec,
            )
            .unwrap();
            d.questions[0].spacing_reduction = 20;
            let compact = page_fit::page_tail::solution_overlap_height_with_spec(
                &d.questions[0],
                &body,
                132.,
                &Metrics,
                office,
                &spec,
            )
            .unwrap();
            assert!(
                compact < normal,
                "The retained compact paragraph gaps must participate in picture credit"
            );
        }
    }
}
