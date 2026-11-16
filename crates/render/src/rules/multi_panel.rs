//! Contiguous multi-diagram partition rules (`pictures-row`, `pictures-right`, `options-pictures-right`).

use super::{
    CandidateForm, PanelPlacement, ProposedCandidate, QuestionLayoutRule, RuleContext,
    standalone_row_allowed,
};
use crate::{
    Block, ExportQuestion, PrintLayoutSpec, QuestionKind, Table, TableRole,
    anatomy::{MultiFigureAnatomy, cell, resize_blocks},
};
use math_bank_core::print_rules::PrintMetrics;

pub(crate) struct MultiPanelRule;

impl QuestionLayoutRule for MultiPanelRule {
    fn id(&self) -> &'static str {
        "multi-panel"
    }

    fn propose(
        &self,
        ctx: &RuleContext<'_>,
        anchor: usize,
        out: &mut Vec<ProposedCandidate>,
    ) {
        let Some(panel) = ctx.anatomy.multi.get(&anchor) else {
            return;
        };
        for form in panel_forms(panel) {
            out.push(ProposedCandidate {
                first: anchor,
                end: anchor + 1,
                form,
            });
        }
    }
}

pub(crate) fn panel_forms(panel: &MultiFigureAnatomy) -> Vec<CandidateForm> {
    (0..1usize << (panel.items.len() - 1))
        .flat_map(|mask| {
            [
                PanelPlacement::Below,
                PanelPlacement::Right,
                PanelPlacement::Options,
            ]
            .map(|place| CandidateForm::Panel { mask, place })
        })
        .collect()
}

fn panel_width(panel: &MultiFigureAnatomy, mask: usize, row_gap_mm: f64) -> f64 {
    let (mut row, mut widest) = (0.0_f64, 0.0_f64);
    for (i, item) in panel.items.iter().enumerate() {
        if row > 0.0 {
            row += row_gap_mm;
        }
        row += MultiFigureAnatomy::item_width(item);
        if i + 1 == panel.items.len() || mask & (1 << i) != 0 {
            widest = widest.max(row);
            row = 0.0;
        }
    }
    widest
}

fn panel_rows(
    panel: &MultiFigureAnatomy,
    mask: usize,
    available: f64,
    row_gap_mm: f64,
) -> Option<Vec<Block>> {
    let mut ranges = Vec::new();
    let mut first = 0;
    for end in 1..=panel.items.len() {
        if end == panel.items.len() || mask & (1 << (end - 1)) != 0 {
            ranges.push((first, end));
            first = end;
        }
    }
    let mut out = Vec::new();
    for (a, b) in ranges {
        let widths: Vec<f64> = panel.items[a..b]
            .iter()
            .map(|item| MultiFigureAnatomy::item_width(item))
            .collect();
        let used = widths.iter().sum::<f64>() + row_gap_mm * (b - a - 1) as f64;
        if used > available + 1e-6 {
            return None;
        }
        let spare = (available - used).max(0.0) / (b - a) as f64;
        let (mut columns, mut row) = (Vec::new(), Vec::new());
        for (i, item) in panel.items[a..b].iter().enumerate() {
            if i > 0 {
                columns.push(row_gap_mm);
                row.push(cell(vec![]));
            }
            columns.push(widths[i] + spare);
            row.push(cell(item.clone()));
        }
        out.push(Block::Table {
            value: Table {
                role: TableRole::Figures,
                caption: None,
                columns_mm: columns,
                rows: vec![row],
            },
        });
    }
    out.extend(panel.after.clone());
    Some(out)
}

pub(crate) fn materialize_panel(
    question: &ExportQuestion,
    panel: &MultiFigureAnatomy,
    mask: usize,
    place: PanelPlacement,
    spec: &PrintLayoutSpec,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<Vec<Block>> {
    let body_width = spec.body_width_mm();
    let row_gap = spec.figure_row_gap_mm;
    let widest = panel_width(panel, mask, row_gap);
    if matches!(place, PanelPlacement::Below) {
        let mut first = 0;
        for end in 1..=panel.items.len() {
            if end == panel.items.len() || mask & (1 << (end - 1)) != 0 {
                if end - first == 1
                    && !standalone_row_allowed(
                        MultiFigureAnatomy::item_width(&panel.items[first]),
                        body_width,
                    )
                {
                    return None;
                }
                first = end;
            }
        }
        let width = if question.kind == QuestionKind::Solution {
            widest
        } else {
            body_width
        };
        let mut body = resize_blocks(&panel.text, body_width, metrics)?;
        body.extend(panel_rows(panel, mask, width, row_gap)?);
        return Some(body);
    }
    let left = body_width - spec.side_gap_mm - widest;
    let minimum = if question.kind == QuestionKind::Solution {
        spec.min_solution_prose_mm
    } else {
        spec.min_side_prose_mm
    };
    if left < minimum {
        return None;
    }
    let split = if matches!(place, PanelPlacement::Options) {
        panel
            .text
            .iter()
            .position(|b| matches!(b, Block::Table { value } if value.role == TableRole::Options))?
    } else {
        0
    };
    if matches!(place, PanelPlacement::Options)
        && !panel.text[split..]
            .iter()
            .all(|b| matches!(b, Block::Table { value } if value.role == TableRole::Options))
    {
        return None;
    }
    let mut body = resize_blocks(&panel.text[..split], body_width, metrics)?;
    body.push(Block::Table {
        value: Table {
            role: TableRole::Layout,
            caption: None,
            columns_mm: vec![left, spec.side_gap_mm, widest],
            rows: vec![vec![
                cell(resize_blocks(&panel.text[split..], left, metrics)?),
                cell(vec![]),
                cell(panel_rows(panel, mask, widest, row_gap)?),
            ]],
        },
    });
    Some(body)
}
