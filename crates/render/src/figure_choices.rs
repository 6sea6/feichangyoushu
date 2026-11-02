//! Exact search over bounded layout alternatives, using both reader budgets.
//! Search states contain cursors/costs/backlinks, never copies of a document.
use super::*;
use crate::{QuestionKind, ShortQuestionFlow, Table, TableCell};
use std::collections::{BTreeMap, HashMap, HashSet};

const STATE_LIMIT: usize = 8192;
const ARENA_LIMIT: usize = 131_072;
fn cell(content: Vec<Block>) -> TableCell {
    TableCell {
        content,
        column_span: 1,
        row_span: 1,
        header: false,
    }
}
#[derive(Clone)]
struct Parts {
    text: Vec<Block>,
    picture: Vec<Block>,
    width: f64,
}
fn picture_content(body: &[Block], out: &mut Vec<Block>) -> bool {
    for b in body {
        match b {
            Block::Figure { .. } | Block::Caption { .. } => out.push(b.clone()),
            Block::Table { value }
                if value.role == TableRole::Figures && value.caption.is_none() =>
            {
                for c in value.rows.iter().flatten() {
                    if c.row_span != 1 || !picture_content(&c.content, out) {
                        return false;
                    }
                }
            }
            _ => return false,
        }
    }
    true
}
fn text_allowed(body: &[Block]) -> bool {
    body.iter().all(|b| match b {
        Block::Paragraph { content } => !crate::short_flow::heading(content),
        Block::Formula { .. } => true,
        Block::Table { value } => value.role == TableRole::Options && value.caption.is_none(),
        _ => false,
    })
}
fn parts(q: &ExportQuestion) -> Option<Parts> {
    let mut text = q.blocks.clone();
    let mut picture = vec![];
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
    if !text_allowed(&text)
        || picture
            .iter()
            .filter(|b| matches!(b, Block::Figure { .. }))
            .count()
            != 1
    {
        return None;
    }
    let width = picture.iter().find_map(|b| {
        if let Block::Figure { value } = b {
            Some(value.width_mm)
        } else {
            None
        }
    })?;
    Some(Parts {
        text,
        picture,
        width,
    })
}
fn resize(body: &[Block], width: f64, metrics: &impl PrintMetrics) -> Option<Vec<Block>> {
    body.iter()
        .map(|b| match b {
            Block::Table { value } if value.role == TableRole::Options => Some(Block::Table {
                value: crate::short_flow::resize_options(value, width, metrics)?,
            }),
            _ => Some(b.clone()),
        })
        .collect()
}
#[derive(Clone)]
enum Form {
    Keep,
    Whole,
    Options,
    Shared(Vec<usize>),
    Local(Box<ShortQuestionFlow>),
    Adjacent(Box<ShortQuestionFlow>),
}
impl Form {
    fn name(&self) -> &'static str {
        match self {
            Self::Keep => "existing-single",
            Self::Whole => "question-right",
            Self::Options => "options-right",
            Self::Shared(_) => "shared-row",
            Self::Local(_) => "local-band",
            Self::Adjacent(_) => "adjacent-sides",
        }
    }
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
    form: Form,
    fixed: bool,
    baseline: bool,
    steps: [Vec<Step>; 2],
    height: [f64; 2],
    joins_following: bool,
}
struct Factory<'a, M> {
    doc: &'a ExportDocument,
    parts: HashMap<usize, Parts>,
    units: HashMap<usize, usize>,
    metrics: &'a M,
}
impl<M: PrintMetrics> Factory<'_, M> {
    fn adjacent(&self, first: usize) -> Option<ShortQuestionFlow> {
        if self.doc.teacher {
            return None;
        }
        let end = first.checked_add(2)?;
        if end > self.doc.questions.len() || !same_context(self.doc, first, first + 1) {
            return None;
        }
        let owners = &self.doc.questions[first..end];
        if owners.iter().any(|q| {
            q.kind == QuestionKind::Solution
                || !q.allow_neighbour_flow
                || q.answer_lines > 0
                || q.starts_new_page()
        }) {
            return None;
        }
        let parts = [self.parts.get(&first)?, self.parts.get(&(first + 1))?];
        let picture_width = parts.iter().map(|p| p.width).fold(0f64, f64::max);
        let width = 175. - 3. - picture_width;
        if picture_width > 80. || width < 90. {
            return None;
        }
        let mut text = vec![];
        let mut pictures = vec![];
        let mut photo_heights = vec![];
        for (i, p) in parts.iter().enumerate() {
            if !matches!(
                p.picture.as_slice(),
                [Block::Figure { .. }, Block::Caption { .. }]
            ) {
                return None;
            }
            let Block::Figure { value } = &p.picture[0] else {
                return None;
            };
            photo_heights.push(value.height_mm);
            let mut q = owners[i].clone();
            q.blocks = resize(&p.text, width, self.metrics)?;
            let body = q.numbered_body_blocks(first + i + 1);
            // Unknown or over-wide atomic formulas keep their existing layout.
            height_mm(&body, width, self.metrics, true)?;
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
            let t0 = height_mm(&text[0], width, self.metrics, conservative)?;
            let t1 = height_mm(&text[1], width, self.metrics, conservative)?;
            let p0 = height_mm(
                &parts[0].picture,
                parts[0].width,
                self.metrics,
                conservative,
            )?;
            let p1 = height_mm(
                &parts[1].picture,
                parts[1].width,
                self.metrics,
                conservative,
            )?;
            let gap = 8. * PT_MM;
            let starts = [gap, gap + t0 + gap];
            let ends = [gap + t0, gap + t0 + gap + t1];
            let centers = [
                1. + photo_heights[0] / 2.,
                p0 + 2. + 1. + photo_heights[1] / 2.,
            ];
            if (0..2).any(|i| centers[i] < starts[i] || centers[i] > ends[i]) {
                return None;
            }
            // Only address a visible text-side hole. Existing compact rows
            // and candidates whose reflow costs more retain their layout.
            if p0 - t0 < 5.5 {
                return None;
            }
            let paired = (t0 + gap + t1).max(p0 + 2. + p1) + gap;
            let separate = p0.max(t0) + p1.max(t1) + 2. * gap;
            if paired > 80. || paired + 0.1 >= separate {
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
                columns_mm: vec![width, 3., picture_width],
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
    fn questions(
        &self,
        first: usize,
        end: usize,
        form: &Form,
        fixed: bool,
    ) -> Option<Vec<ExportQuestion>> {
        let mut result = self.doc.questions[first..end].to_vec();
        if !fixed {
            for q in &mut result {
                q.figure_group_start = false;
                q.figure_group_end = false;
            }
        }
        match form {
            Form::Keep | Form::Local(_) | Form::Adjacent(_) => {}
            Form::Whole | Form::Options => {
                let p = self.parts.get(&first)?;
                if p.width > 80. || 175. - p.width - 3. < 90. {
                    return None;
                }
                let left_width = 175. - p.width - 3.;
                let split = if matches!(form, Form::Options) {
                    p.text.iter().position(
                        |b| matches!(b,Block::Table{value}if value.role==TableRole::Options),
                    )?
                } else {
                    0
                };
                let mut body = resize(&p.text[..split], 175., self.metrics)?;
                let left = resize(&p.text[split..], left_width, self.metrics)?;
                // Preserve the same atomic picture/caption panel as normal
                // preparation; flattening it loses the Word pagination unit.
                let panel = Block::Table {
                    value: Table {
                        role: TableRole::Figures,
                        caption: None,
                        columns_mm: vec![p.width],
                        rows: vec![vec![cell(p.picture.clone())]],
                    },
                };
                body.push(Block::Table {
                    value: Table {
                        role: TableRole::Layout,
                        caption: None,
                        columns_mm: vec![left_width, 3., p.width],
                        rows: vec![vec![cell(left), cell(vec![]), cell(vec![panel])]],
                    },
                });
                result[0].blocks = body;
            }
            Form::Shared(owners) => {
                let widths = owners
                    .iter()
                    .map(|i| self.parts.get(i).map(|p| p.width))
                    .collect::<Option<Vec<_>>>()?;
                let units = owners.iter().map(|i| self.units[i]).collect::<Vec<_>>();
                let columns = math_bank_core::print_rules::figure_size::spread_figure_columns_mm(
                    &widths, &units, 175.,
                )?;
                let mut row = vec![];
                let mut grid = vec![];
                for (i, owner) in owners.iter().enumerate() {
                    let p = &self.parts[owner];
                    result[*owner - first].blocks = resize(&p.text, 175., self.metrics)?;
                    if i > 0 {
                        grid.push(4.);
                        row.push(cell(vec![]));
                    }
                    grid.push(columns[i]);
                    row.push(cell(p.picture.clone()));
                }
                result[0].figure_group_start = true;
                result.last_mut()?.figure_group_end = true;
                result.last_mut()?.blocks.push(Block::Table {
                    value: Table {
                        role: TableRole::Figures,
                        caption: None,
                        columns_mm: grid,
                        rows: vec![row],
                    },
                });
            }
        }
        Some(result)
    }
    fn variant(
        &self,
        first: usize,
        end: usize,
        form: Form,
        fixed: bool,
        baseline: bool,
    ) -> Option<Variant> {
        let questions = self.questions(first, end, &form, fixed)?;
        let mut profiles = [vec![], vec![]];
        let mut heights = [0., 0.];
        for conservative in [false, true] {
            let mut result = vec![];
            if let Form::Local(flow) | Form::Adjacent(flow) = &form {
                if matches!(form, Form::Adjacent(_)) {
                    result.push(Step {
                        unit: Unit::space(8. * PT_MM),
                        start: None,
                        pictures: vec![],
                    });
                }
                let units = blocks(
                    &crate::short_flow::body(
                        flow,
                        crate::short_flow::can_follow_flow(self.doc, flow),
                    ),
                    175.,
                    Spacing::new(false),
                    1.,
                    self.metrics,
                    conservative,
                )?;
                let owner = flow.first + flow.owner_offset;
                for u in units {
                    result.push(Step {
                        start: None,
                        pictures: if u.figure {
                            if matches!(form, Form::Adjacent(_)) {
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
            } else {
                for (offset, q) in questions.iter().enumerate() {
                    let owner = first + offset;
                    if q.starts_new_page() {
                        result.push(Step {
                            unit: Unit::page_break(),
                            start: None,
                            pictures: vec![],
                        });
                    }
                    result.push(Step {
                        unit: Unit::space(8. * PT_MM),
                        start: None,
                        pictures: vec![],
                    });
                    let body = q.numbered_body_blocks(owner + 1);
                    let mut started = false;
                    for u in blocks(
                        &body,
                        175.,
                        Spacing::new(false),
                        1.,
                        self.metrics,
                        conservative,
                    )? {
                        let start = (!started
                            && !u.space
                            && !u.page_break
                            && self.parts.contains_key(&owner))
                        .then_some(owner);
                        if !u.space && !u.page_break {
                            started = true;
                        }
                        let pictures = if u.figure {
                            match &form {
                                Form::Shared(owners) => owners.clone(),
                                _ if self.parts.contains_key(&owner) => vec![owner],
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
                    if self.doc.teacher {
                        if let Some(answer) = q.answer.as_ref().filter(|a| a.reviewed) {
                            for u in blocks(
                                &answer.blocks,
                                175.,
                                Spacing::new(false),
                                1.,
                                self.metrics,
                                conservative,
                            )? {
                                result.push(Step {
                                    unit: u,
                                    start: None,
                                    pictures: vec![],
                                });
                            }
                        }
                    } else if q.kind == QuestionKind::Solution && q.answer_lines > 0 {
                        result.push(Step {
                            unit: Unit::body(q.answer_lines as f64 * 5.5, false),
                            start: None,
                            pictures: vec![],
                        });
                    }
                }
            }
            let (mut occupied, mut gap) = (0., 0f64);
            for step in &result {
                if step.unit.space {
                    gap = gap.max(step.unit.height);
                } else {
                    occupied += gap + step.unit.height;
                    gap = 0.;
                }
            }
            heights[usize::from(conservative)] = occupied;
            profiles[usize::from(conservative)] = result;
        }
        let joins_following =
            matches!(&form,Form::Local(flow) if crate::short_flow::can_follow_flow(self.doc,flow));
        Some(Variant {
            first,
            end,
            form,
            fixed,
            baseline,
            steps: profiles,
            height: heights,
            joins_following,
        })
    }
}
#[derive(Clone, Copy, Default)]
struct Cost {
    separated: [usize; 2],
    height: [f64; 2],
    blank: [f64; 2],
    changes: usize,
}
#[derive(Clone)]
struct State {
    cursor: [Cursor; 2],
    cost: Cost,
    previous: Option<usize>,
    variant: Option<usize>,
    after_flow: bool,
}
fn apply(state: &State, v: &Variant) -> Option<State> {
    let mut next = state.clone();
    for profile in 0..2 {
        let initial = next.cursor[profile].page;
        let mut starts = HashMap::new();
        for (index, s) in v.steps[profile].iter().enumerate() {
            let before = next.cursor[profile];
            let mut unit = s.unit;
            if state.after_flow
                && !matches!(v.form, Form::Local(_) | Form::Adjacent(_))
                && index == 0
                && unit.space
            {
                unit.height = 0.;
            }
            next.cursor[profile].advance(&[unit])?;
            let after = next.cursor[profile];
            if before.page == after.page {
                next.cost.height[profile] += (after.used - before.used).max(0.);
            } else {
                next.cost.height[profile] += after.used;
                next.cost.blank[profile] += (PAGE_HEIGHT - before.used).max(0.);
            }
            if let Some(owner) = s.start {
                starts.entry(owner).or_insert(after.page);
            }
            for owner in &s.pictures {
                if starts.get(owner).is_some_and(|p| *p != after.page) {
                    next.cost.separated[profile] += 1;
                }
            }
        }
        // Existing local borrowing keeps its two-profile current-page guard.
        // The new atomic pair must fit on the natural current page. Baseline
        // allowance in both profiles still bounds the complete-document result;
        // conservative leading may project this whole pair onto the next page.
        if (matches!(v.form, Form::Local(_)) || matches!(v.form, Form::Adjacent(_)) && profile == 0)
            && next.cursor[profile].page != initial
        {
            return None;
        }
    }
    next.cost.changes += usize::from(!v.baseline);
    next.after_flow = v.joins_following;
    Some(next)
}
fn compare(a: &State, b: &State) -> std::cmp::Ordering {
    a.cursor[1]
        .page
        .cmp(&b.cursor[1].page)
        .then(a.cursor[0].page.cmp(&b.cursor[0].page))
        .then(a.cost.separated[1].cmp(&b.cost.separated[1]))
        .then(a.cost.separated[0].cmp(&b.cost.separated[0]))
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
    // Free space is part of the future cost: an earlier cursor can leave MORE
    // unused space at the next forced/page break. It is not a dominance proof.
    // Equal cursors guarantee identical pagination for every common suffix.
    a.page == b.page && a.used == b.used && a.space == b.space && a.known == b.known
}
fn dominates(a: &State, b: &State) -> bool {
    a.after_flow == b.after_flow
        && (0..2).all(|i| {
            same_cursor(a.cursor[i], b.cursor[i])
                && a.cost.separated[i] <= b.cost.separated[i]
                && a.cost.height[i] <= b.cost.height[i]
                && a.cost.blank[i] <= b.cost.blank[i]
        })
        && a.cost.changes <= b.cost.changes
}
fn initial(document: &ExportDocument, metrics: &impl PrintMetrics) -> Option<State> {
    let mut state = State {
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
    };
    for conservative in [false, true] {
        let title = vec![Inline::Text {
            text: document.title.clone(),
            style: crate::TextStyle::Normal,
        }];
        let h = lines(&title, 175., 16., metrics, conservative)?;
        let mut header = vec![Unit::body(h.iter().sum(), false), Unit::space(5.)];
        if !document.teacher {
            let text = vec![Inline::Text {
                text: "姓名：____________　班级：____________　日期：____________".into(),
                style: crate::TextStyle::Normal,
            }];
            header.extend([
                Unit::body(
                    lines(&text, 175., 10.5, metrics, conservative)?
                        .iter()
                        .sum(),
                    false,
                ),
                Unit::space(5.),
            ]);
        }
        state.cursor[usize::from(conservative)].advance(&header)?;
    }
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
fn same_context(document: &ExportDocument, a: usize, b: usize) -> bool {
    let x = &document.questions[a];
    let y = &document.questions[b];
    x.kind == y.kind && x.flow_context == y.flow_context
}
fn plain(q: &ExportQuestion) -> bool {
    q.allow_neighbour_flow && !q.starts_new_page() && q.answer_lines == 0 && text_allowed(&q.blocks)
}
fn score(s: &State) -> Value {
    json!({"pages":{"natural":s.cursor[0].page,"conservative":s.cursor[1].page},"separated_figures":s.cost.separated,"occupied_height_mm":s.cost.height,"nonfinal_blank_mm":s.cost.blank,"changes":s.cost.changes})
}
fn commit(document: &mut ExportDocument, factory: &Factory<'_, impl PrintMetrics>, v: &Variant) {
    let questions = factory
        .questions(v.first, v.end, &v.form, v.fixed)
        .expect("previously measured candidate");
    document.questions[v.first..v.end].clone_from_slice(&questions);
    if let Form::Local(flow) | Form::Adjacent(flow) = &v.form {
        document.short_flows.push((**flow).clone());
    }
}

pub(super) fn select(document: &mut ExportDocument, metrics: &impl PrintMetrics) -> Option<Value> {
    select_with_limit(document, metrics, STATE_LIMIT)
}
fn select_with_limit(
    document: &mut ExportDocument,
    metrics: &impl PrintMetrics,
    limit: usize,
) -> Option<Value> {
    if document.auto_figures.is_empty() || document.figure_choices_done {
        return None;
    }
    let original = document.clone();
    let part_map = original
        .auto_figures
        .iter()
        .filter_map(|a| parts(&original.questions[a.question]).map(|p| (a.question, p)))
        .collect::<HashMap<_, _>>();
    let units = original
        .auto_figures
        .iter()
        .map(|a| (a.question, a.horizontal_units))
        .collect::<HashMap<_, _>>();
    let factory = Factory {
        doc: &original,
        parts: part_map,
        units,
        metrics,
    };
    let baseline_groups = groups(&original);
    let mut baseline = original.clone();
    baseline.auto_figures.clear();
    baseline.figure_choices_done = true;
    let mut base_forms = BTreeMap::new();
    let mut blocked = vec![false; original.questions.len()];
    for (first, end) in &baseline_groups {
        let owners = (*first..*end)
            .filter(|i| factory.parts.contains_key(i))
            .collect::<Vec<_>>();
        if owners.len() >= 2 {
            let form = Form::Shared(owners);
            if let Some(q) = factory.questions(*first, *end, &form, false) {
                baseline.questions[*first..*end].clone_from_slice(&q);
                base_forms.insert(*first, (*end, form, false));
            }
            if !(*first..*end)
                .all(|i| factory.parts.contains_key(&i) || plain(&original.questions[i]))
            {
                for b in &mut blocked[*first..*end] {
                    *b = true;
                }
            }
        } else {
            for b in &mut blocked[*first..*end] {
                *b = true;
            }
            base_forms.insert(*first, (*end, Form::Keep, true));
        }
    }
    crate::short_flow::arrange(&mut baseline, metrics);
    for flow in &baseline.short_flows {
        base_forms.insert(
            flow.first,
            (
                flow.first + flow.count,
                Form::Local(Box::new(flow.clone())),
                false,
            ),
        );
    }
    let fallback = |document: &mut ExportDocument, reason: &str, extra: Value| {
        *document = baseline.clone();
        json!({"status":"baseline-fallback","reason":reason,"details":extra})
    };
    if factory.parts.len() != original.auto_figures.len() {
        return Some(fallback(
            document,
            "unsupported-protected-geometry",
            json!({}),
        ));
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
        let (end, form, fixed) =
            base_forms
                .get(&at)
                .cloned()
                .unwrap_or((at + 1, Form::Keep, false));
        let Some(v) = factory.variant(at, end, form, fixed, true) else {
            return Some(fallback(
                document,
                "unknown-baseline-metrics",
                json!({"first_question":at+1}),
            ));
        };
        let id = variants.len();
        edges[at].push(id);
        variants.push(v);
        base_path.push(id);
        at = end;
    }
    let mut base_score = start_state.clone();
    for id in &base_path {
        let Some(next) = apply(&base_score, &variants[*id]) else {
            return Some(fallback(
                document,
                "baseline-local-flow-does-not-fit",
                json!({"first_question":variants[*id].first+1}),
            ));
        };
        base_score = next;
    }
    // Cache each geometry once; DP states only refer to these records.
    for i in 0..n {
        if blocked[i] {
            continue;
        }
        if !edges[i]
            .iter()
            .any(|id| matches!(variants[*id].form, Form::Keep) && variants[*id].end == i + 1)
        {
            if let Some(v) = factory.variant(i, i + 1, Form::Keep, false, false) {
                edges[i].push(variants.len());
                variants.push(v);
            }
        }
        if !factory.parts.contains_key(&i) {
            continue;
        }
        for form in [Form::Whole, Form::Options] {
            if let Some(v) = factory.variant(i, i + 1, form, false, false) {
                edges[i].push(variants.len());
                variants.push(v);
            }
        }
        if i + 1 < n && !blocked[i + 1] {
            if let Some(flow) = factory.adjacent(i) {
                if let Some(v) =
                    factory.variant(i, i + 2, Form::Adjacent(Box::new(flow)), false, false)
                {
                    edges[i].push(variants.len());
                    variants.push(v);
                }
            }
        }
        let mut owners = vec![i];
        for end in i + 2..=(i + 4).min(n) {
            let j = end - 1;
            if blocked[j]
                || !same_context(&original, i, j)
                || original.questions[j].starts_new_page()
            {
                break;
            }
            if factory.parts.contains_key(&j) {
                owners.push(j);
            } else if !plain(&original.questions[j]) {
                break;
            }
            if owners.len() >= 2 && factory.parts.contains_key(&j) {
                if let Some(v) = factory.variant(i, end, Form::Shared(owners.clone()), false, false)
                {
                    edges[i].push(variants.len());
                    variants.push(v);
                }
            }
        }
        // Search image-free neighbours without a fixed question-count cap.
        let (mut first, mut end) = (i, i + 1);
        while first > 0
            && !blocked[first - 1]
            && !factory.parts.contains_key(&(first - 1))
            && plain(&original.questions[first - 1])
            && same_context(&original, i, first - 1)
        {
            first -= 1;
        }
        while end < n
            && !blocked[end]
            && !factory.parts.contains_key(&end)
            && plain(&original.questions[end])
            && same_context(&original, i, end)
        {
            end += 1;
        }
        let mut lower_heights = vec![0.];
        let mut unknown = vec![0usize];
        for q in first..end {
            let body = if q == i {
                factory.parts[&i].text.as_slice()
            } else {
                original.questions[q].blocks.as_slice()
            };
            let measured = height_mm(body, 175., metrics, false);
            lower_heights.push(lower_heights.last().unwrap() + measured.unwrap_or(0.) + 8. * PT_MM);
            unknown.push(unknown.last().unwrap() + usize::from(measured.is_none()));
        }
        let mut locals = BTreeMap::<(usize, usize), ShortQuestionFlow>::new();
        for a in (first..=i).rev() {
            for b in i + 1..=end {
                // Full-width text is a lower bound on any narrowed local band.
                if unknown[b - first] != unknown[a - first]
                    || lower_heights[b - first] - lower_heights[a - first]
                        > PAGE_HEIGHT - SAFE_BOTTOM
                {
                    break;
                }
                if let Some(flow) = crate::short_flow::candidate(&original, i, a, b, metrics) {
                    let key = (flow.first, flow.first + flow.count);
                    let rank = |f: &ShortQuestionFlow| {
                        (
                            !f.existing_space,
                            f.borrowed_above + f.borrowed_below,
                            f.borrowed_above.abs_diff(f.borrowed_below),
                            f.borrowed_above,
                        )
                    };
                    if locals.get(&key).is_none_or(|old| rank(&flow) < rank(old)) {
                        locals.insert(key, flow);
                    }
                }
            }
        }
        for ((a, b), flow) in locals {
            if let Some(v) = factory.variant(a, b, Form::Local(Box::new(flow)), false, false) {
                edges[a].push(variants.len());
                variants.push(v);
            }
        }
    }
    let mut arena = vec![start_state];
    let mut frontier = vec![vec![]; n + 1];
    frontier[0].push(0);
    let mut explored = 0;
    for position in 0..n {
        let states = std::mem::take(&mut frontier[position]);
        for state_id in states {
            for variant_id in &edges[position] {
                let v = &variants[*variant_id];
                let Some(mut next) = apply(&arena[state_id], v) else {
                    continue;
                };
                explored += 1;
                let target = &mut frontier[v.end];
                if target.iter().any(|id| dominates(&arena[*id], &next)) {
                    continue;
                }
                target.retain(|id| !dominates(&next, &arena[*id]));
                next.previous = Some(state_id);
                next.variant = Some(*variant_id);
                let id = arena.len();
                arena.push(next);
                target.push(id);
                if target.len() > limit || arena.len() > ARENA_LIMIT {
                    return Some(fallback(
                        document,
                        "state-budget-exceeded",
                        json!({"position":v.end,"frontier":target.len(),"explored":explored}),
                    ));
                }
            }
        }
    }
    let winner = frontier[n]
        .iter()
        .copied()
        .filter(|id| (0..2).all(|p| arena[*id].cursor[p].page <= base_score.cursor[p].page))
        .min_by(|a, b| compare(&arena[*a], &arena[*b]));
    let Some(winner) = winner else {
        return Some(fallback(
            document,
            "no-safe-terminal-state",
            json!({"explored":explored}),
        ));
    };
    let mut path = vec![];
    let mut cursor = winner;
    while let Some(id) = arena[cursor].variant {
        path.push(id);
        cursor = arena[cursor].previous.unwrap();
    }
    path.reverse();
    let selected = path.iter().copied().collect::<HashSet<_>>();
    let mut prefix_states = HashMap::new();
    let mut prefix = arena[0].clone();
    for id in &path {
        prefix_states.insert(variants[*id].first, prefix.clone());
        prefix = apply(&prefix, &variants[*id]).unwrap();
    }
    let details=variants.iter().enumerate().map(|(id,v)|{
        let trial=prefix_states.get(&v.first).and_then(|s|apply(s,v));
        json!({"first_question":v.first+1,"last_question":v.end,"layout":v.form.name(),"baseline":v.baseline,"selected":selected.contains(&id),"height_mm":{"natural":v.height[0],"conservative":v.height[1]},"at_selected_prefix":trial.as_ref().map(score)})
    }).collect::<Vec<_>>();
    document.short_flows.clear();
    for id in &path {
        commit(document, &factory, &variants[*id]);
    }
    document.auto_figures.clear();
    document.figure_choices_done = true;
    Some(
        json!({"status":"selected","objective":"pages, separated figures, occupied height, nonfinal blank, baseline tie","baseline":score(&base_score),"selected":score(&arena[winner]),"explored_states":explored,"retained_states":arena.len(),"candidates":details}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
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
        };
        let early = state(100.);
        let late = state(200.);
        assert!(!dominates(&early, &late));
        let next_page = Variant {
            first: 0,
            end: 1,
            form: Form::Keep,
            fixed: false,
            baseline: true,
            steps: std::array::from_fn(|_| {
                vec![Step {
                    unit: Unit::page_break(),
                    start: None,
                    pictures: vec![],
                }]
            }),
            height: [0.; 2],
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
        };
        let variant = |heights: &[f64]| Variant {
            first: 0,
            end: 2,
            form: Form::Keep,
            fixed: false,
            baseline: false,
            height: [heights.iter().sum(); 2],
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
    fn budget_exhaustion_restores_the_whole_baseline() {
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
        let report = select_with_limit(&mut doc, &Metrics, 0).unwrap();
        assert_eq!(report["reason"], "state-budget-exceeded");
        assert!(doc.auto_figures.is_empty() && doc.figure_choices_done);
        assert!(doc.questions[0].figure_group_start && doc.questions[1].figure_group_end);
        doc.validate().unwrap();
    }
}
