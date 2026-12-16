//! Pluggable exam-paper layout rule registry (`crates/render/src/rules/`).
//!
//! Each rule module proposes candidate question/group intervals (`ProposedCandidate`)
//! from an immutable [`DocumentAnatomy`] and [`PrintLayoutSpec`]. The DP frontier
//! solver in `figure_choices` scores all proposed candidates uniformly under both
//! Word and PDF reader budgets without knowing rule-internal block construction.

pub(crate) mod local_flow;
pub(crate) mod multi_panel;
pub(crate) mod parallel_materials;
pub(crate) mod shared_row;
pub(crate) mod single_figure;
pub(crate) mod solution_layout;

use crate::{
    ExportDocument, ExportQuestion, ShortQuestionFlow,
    anatomy::DocumentAnatomy,
};
use math_bank_core::print_rules::PrintMetrics;
use std::sync::Arc;

#[inline]
pub(crate) fn standalone_row_allowed(width: f64, available: f64) -> bool {
    width + 1e-6 >= 0.6 * available
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelPlacement {
    Below,
    Right,
    Options,
}

impl PanelPlacement {
    pub fn name(self) -> &'static str {
        match self {
            Self::Below => "pictures-row",
            Self::Right => "pictures-right",
            Self::Options => "options-pictures-right",
        }
    }
}

#[derive(Clone)]
pub(crate) enum CandidateForm {
    Keep,
    Whole,
    Options,
    Below,
    Panel {
        mask: usize,
        place: PanelPlacement,
    },
    ParallelMaterials {
        compact: bool,
    },
    Shared(Vec<usize>),
    LinkedShared {
        owners: Vec<usize>,
        flow: Box<ShortQuestionFlow>,
    },
    IndependentShared(Vec<usize>),
    Local(Box<ShortQuestionFlow>),
    Adjacent(Box<ShortQuestionFlow>),
    CompactText(Box<ShortQuestionFlow>),
    /// Extension variant allowing pluggable custom rules to materialize bespoke
    /// question blocks or local flows without modifying built-in solver enums.
    #[allow(dead_code)]
    Custom {
        name: &'static str,
        questions: Vec<ExportQuestion>,
        flow: Option<Box<ShortQuestionFlow>>,
    },
}

impl CandidateForm {
    pub fn flow(&self) -> Option<&ShortQuestionFlow> {
        match self {
            Self::Local(f)
            | Self::Adjacent(f)
            | Self::CompactText(f)
            | Self::LinkedShared { flow: f, .. } => Some(f),
            Self::Custom { flow, .. } => flow.as_deref(),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Keep => "existing-single",
            Self::CompactText(_) => "short-fill-pair",
            Self::Whole => "question-right",
            Self::Options => "options-right",
            Self::Below => "picture-below",
            Self::Panel { place, .. } => place.name(),
            Self::ParallelMaterials { compact: false } => "parallel-materials",
            Self::ParallelMaterials { compact: true } => "parallel-materials-inline-steps",
            Self::Shared(_) => "shared-row",
            Self::LinkedShared { .. } => "side-to-shared-row",
            Self::IndependentShared(_) => "independent-side-and-shared-row",
            Self::Local(_) => "local-band",
            Self::Adjacent(_) => "adjacent-sides",
            Self::Custom { name, .. } => name,
        }
    }
}

pub(crate) struct ProposedCandidate {
    pub first: usize,
    pub end: usize,
    pub form: CandidateForm,
}

pub(crate) struct RuleContext<'a> {
    pub doc: &'a ExportDocument,
    pub anatomy: &'a DocumentAnatomy,
    pub blocked: &'a [bool],
    pub metrics: &'a dyn PrintMetrics,
}

/// Pluggable layout rule interface. To support a new exam layout pattern, implement
/// [`QuestionLayoutRule`] in a new submodule and register it in [`RuleRegistry`].
pub(crate) trait QuestionLayoutRule: Send + Sync {
    #[allow(dead_code)]
    fn id(&self) -> &'static str;

    fn propose(
        &self,
        ctx: &RuleContext<'_>,
        anchor: usize,
        out: &mut Vec<ProposedCandidate>,
    );
}

#[derive(Clone)]
pub(crate) struct RuleRegistry {
    rules: Vec<Arc<dyn QuestionLayoutRule>>,
}

impl Default for RuleRegistry {
    fn default() -> Self {
        Self::standard()
    }
}

impl RuleRegistry {
    /// Canonical built-in rule set in exact tie-breaking priority order.
    pub fn standard() -> Self {
        Self {
            rules: vec![
                Arc::new(multi_panel::MultiPanelRule),
                Arc::new(parallel_materials::ParallelMaterialsRule),
                Arc::new(local_flow::CompactFillPairRule),
                Arc::new(single_figure::SingleFigureRule),
                Arc::new(local_flow::AdjacentSidesRule),
                Arc::new(shared_row::SharedRowRule),
                Arc::new(local_flow::LocalBandRule),
            ],
        }
    }

    #[allow(dead_code)]
    pub fn with_rule(mut self, rule: impl QuestionLayoutRule + 'static) -> Self {
        self.rules.push(Arc::new(rule));
        self
    }

    pub fn rules(&self) -> &[Arc<dyn QuestionLayoutRule>] {
        &self.rules
    }

    pub fn has_custom_rules(&self) -> bool {
        self.rules.len() > 7
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn materialize_questions(
    doc: &ExportDocument,
    anatomy: &DocumentAnatomy,
    metrics: &(impl PrintMetrics + ?Sized),
    first: usize,
    end: usize,
    form: &CandidateForm,
    fixed: bool,
    baseline: bool,
) -> Option<Vec<ExportQuestion>> {
    let mut result = doc.questions[first..end].to_vec();
    if !fixed {
        for q in &mut result {
            q.figure_group_start = false;
            q.figure_group_end = false;
            q.keep_figure_group = false;
        }
    }
    let spec = &doc.layout_spec;
    match form {
        CandidateForm::Keep
        | CandidateForm::Adjacent(_)
        | CandidateForm::CompactText(_) => {}
        CandidateForm::Local(flow) => {
            let owner = first + flow.owner_offset;
            if owner < end
                && !crate::short_flow::has_side_layout(&result[flow.owner_offset].blocks)
                && anatomy.single.contains_key(&owner)
            {
                result[flow.owner_offset] = materialize_questions(
                    doc,
                    anatomy,
                    metrics,
                    owner,
                    owner + 1,
                    &CandidateForm::Whole,
                    false,
                    false,
                )?
                .remove(0);
            }
        }
        CandidateForm::Custom { questions, .. } => {
            if questions.len() != end - first {
                return None;
            }
            result.clone_from_slice(questions);
        }
        CandidateForm::LinkedShared { owners, flow } => {
            let shared = materialize_questions(
                doc,
                anatomy,
                metrics,
                first + 1,
                end,
                &CandidateForm::Shared(owners.clone()),
                false,
                false,
            )?;
            result[1..].clone_from_slice(&shared);
            result[1].figure_group_start = false;
            result[flow.count].figure_group_start = true;
            result[1].keep_figure_group = false;
        }
        CandidateForm::IndependentShared(owners) => {
            result[0] = materialize_questions(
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
            let shared = materialize_questions(
                doc,
                anatomy,
                metrics,
                first + 1,
                end,
                &CandidateForm::Shared(owners.clone()),
                false,
                false,
            )?;
            result[1..].clone_from_slice(&shared);
        }
        CandidateForm::Panel { mask, place } => {
            result[0].blocks = multi_panel::materialize_panel(
                &result[0],
                anatomy.multi.get(&first)?,
                *mask,
                *place,
                spec,
                metrics,
            )?;
        }
        CandidateForm::ParallelMaterials { compact } => {
            result[0].blocks = parallel_materials::materialize_parallel_materials(
                anatomy.multi.get(&first)?,
                *compact,
                spec,
            )?;
        }
        CandidateForm::Below => {
            result[0].blocks =
                single_figure::materialize_below(anatomy.single.get(&first)?, spec, metrics)?;
        }
        CandidateForm::Whole | CandidateForm::Options => {
            result[0].blocks = single_figure::materialize_side(
                &result[0],
                anatomy.single.get(&first)?,
                matches!(form, CandidateForm::Options),
                spec,
                metrics,
            )?;
        }
        CandidateForm::Shared(owners) => {
            shared_row::apply_shared_row(&mut result, first, owners, anatomy, doc, metrics)?;
        }
    }
    if baseline {
        for (q, old) in result.iter_mut().zip(&doc.questions[first..end]) {
            q.keep_figure_group = old.keep_figure_group;
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, Inline, QuestionKind, Table, TableCell, TableRole, TextStyle};
    use math_bank_core::export_tree::Node;

    struct UniformMetrics;
    impl PrintMetrics for UniformMetrics {
        fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
            Some(text.chars().map(|c| if c.is_ascii() { font * 0.5 } else { font }).sum())
        }
        fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
            Some(font * 1.2)
        }
        fn text_height_with_baseline_pt(&self, _: &str, font: f64) -> Option<f64> {
            Some(font * 1.3)
        }
        fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
            Some((font, font * 1.2))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> {
            None
        }
    }

    struct TwoColumnShortPairRule;
    impl QuestionLayoutRule for TwoColumnShortPairRule {
        fn id(&self) -> &'static str {
            "custom-two-column-pair"
        }

        fn propose(
            &self,
            ctx: &RuleContext<'_>,
            anchor: usize,
            out: &mut Vec<ProposedCandidate>,
        ) {
            if anchor + 2 > ctx.doc.questions.len() || ctx.blocked[anchor] || ctx.blocked[anchor + 1] {
                return;
            }
            let q0 = &ctx.doc.questions[anchor];
            let q1 = &ctx.doc.questions[anchor + 1];
            if q0.kind != QuestionKind::Fill || q1.kind != QuestionKind::Fill {
                return;
            }
            let w = ctx.doc.layout_spec.equal_columns_width_mm(2, 5.0);
            let table = Table {
                role: TableRole::FlowGrid,
                caption: None,
                columns_mm: vec![w, 5.0, w],
                rows: vec![vec![
                    TableCell {
                        content: q0.blocks.clone(),
                        column_span: 1,
                        row_span: 1,
                        header: false,
                    },
                    TableCell {
                        content: vec![],
                        column_span: 1,
                        row_span: 1,
                        header: false,
                    },
                    TableCell {
                        content: q1.blocks.clone(),
                        column_span: 1,
                        row_span: 1,
                        header: false,
                    },
                ]],
            };
            let flow = ShortQuestionFlow {
                first: anchor,
                count: 2,
                owner_offset: 0,
                borrowed_above: 0,
                borrowed_below: 0,
                existing_space: false,
                prefix: vec![],
                suffix: vec![],
                table,
            };
            out.push(ProposedCandidate {
                first: anchor,
                end: anchor + 2,
                form: CandidateForm::Custom {
                    name: "custom-two-column-pair",
                    questions: vec![q0.clone(), q1.clone()],
                    flow: Some(Box::new(flow)),
                },
            });
        }
    }

    #[test]
    fn custom_question_layout_rule_integrates_with_dp_solver_without_core_edits() {
        let mut doc = crate::prototype_document();
        let template = doc.questions[0].clone();
        doc.questions.clear();
        doc.auto_figures.clear();
        doc.short_flows.clear();
        doc.figure_choices_done = false;
        for idx in 0..2 {
            let mut q = template.clone();
            q.stable_id = format!("custom-q-{idx}");
            q.original_number = (idx + 1).to_string();
            q.kind = QuestionKind::Fill;
            q.answer_lines = 0;
            q.answer = None;
            q.score = None;
            q.allow_neighbour_flow = false;
            q.figure_group_start = false;
            q.figure_group_end = false;
            q.blocks = vec![Block::Paragraph {
                content: vec![Inline::Text {
                    text: "若 x = 2，则代数式 3x + 1 的值为 ______.".into(),
                    style: TextStyle::Normal,
                }],
            }];
            doc.questions.push(q);
        }

        let registry = RuleRegistry::standard().with_rule(TwoColumnShortPairRule);
        assert!(registry.has_custom_rules());
        let report = crate::page_fit::figure_choices::select_with_registry(
            &mut doc,
            &UniformMetrics,
            &registry,
        )
        .expect("custom rule registry should run DP selection");

        assert_eq!(report["status"], "selected");
        assert!(
            report["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["layout"] == "custom-two-column-pair" && c["selected"] == true),
            "custom rule candidate should be selected by the DP solver"
        );
        assert_eq!(doc.short_flows.len(), 1);
        assert_eq!(doc.short_flows[0].first, 0);
        assert_eq!(doc.short_flows[0].count, 2);
    }
}
