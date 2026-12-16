//! Conservative, bounded page-tail adjustments shared by Word and PDF.
//! This selects export-copy geometry; each output engine still paginates naturally.

use crate::{
    Block, ExportDocument, ExportQuestion, Inline, PrintLayoutSpec, TableRole,
    box_contract::{
        data_row_vertical_padding_mm, is_side_panel_container, measured_cell_horizontal_inset_mm,
        office_cell_retains_trailing_gap, precedes_figure_band,
    },
};
use math_bank_core::{
    export_tree,
    print_rules::{PT_MM, PrintMetrics},
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashMap};

#[path = "figure_choices.rs"]
pub(crate) mod figure_choices;
#[path = "page_tail.rs"]
pub(crate) mod page_tail;

pub(crate) const PAGE_HEIGHT: f64 = 297. - 16.5 - 15.5;
#[cfg(test)]
pub(crate) const PAGE_TAIL_TARGET_MM: f64 = 5.;
// Keep the established conservative margin for selection and legacy recovery.
pub(crate) const SAFE_BOTTOM: f64 = 1.0;
// The final natural-geometry supplement can use the measured body area, with
// one point reserved for CSS/Office rounding. It must not loosen earlier rules.
const PHYSICAL_BOTTOM: f64 = PT_MM;

/// Pass-scoped zero-allocation memoizer wrapping `&impl PrintMetrics` for the duration of one
/// layout pass. Eliminates repeated per-character string formatting and repeated MathML AST
/// serialisation/parsing across DP and page-tail trials without global state.
#[derive(Default)]
struct PassMetricStore {
    char_widths: HashMap<(char, u64, u8), Option<f64>>,
    char_heights: HashMap<(char, u64, u8), Option<f64>>,
    str_values: HashMap<(u64, u8), HashMap<Box<str>, Option<f64>>>,
    math_sizes: HashMap<(u64, u64, u8), Option<(f64, f64)>>,
}

thread_local! {
    static PASS_UNIT_CACHES: RefCell<Vec<HashMap<[u8; 32], Option<Vec<Unit>>>>> =
        const { RefCell::new(Vec::new()) };
}

pub(crate) fn cached_pass_units(
    key: [u8; 32],
    compute: impl FnOnce() -> Option<Vec<Unit>>,
) -> Option<Vec<Unit>> {
    let hit = PASS_UNIT_CACHES.with(|stack| {
        stack
            .borrow()
            .last()
            .and_then(|cache| cache.get(&key).cloned())
    });
    if let Some(found) = hit {
        return found;
    }
    let computed = compute();
    PASS_UNIT_CACHES.with(|stack| {
        if let Some(cache) = stack.borrow_mut().last_mut() {
            if cache.len() < 16_384 {
                cache.insert(key, computed.clone());
            }
        }
    });
    computed
}

pub(crate) struct PassMetrics<'a, M: ?Sized> {
    inner: &'a M,
    store: RefCell<PassMetricStore>,
}

impl<'a, M: ?Sized> PassMetrics<'a, M> {
    pub fn new(inner: &'a M) -> Self {
        PASS_UNIT_CACHES.with(|stack| stack.borrow_mut().push(HashMap::with_capacity(256)));
        Self {
            inner,
            store: RefCell::new(PassMetricStore::default()),
        }
    }
}

impl<M: ?Sized> Drop for PassMetrics<'_, M> {
    fn drop(&mut self) {
        PASS_UNIT_CACHES.with(|stack| {
            let _ = stack.borrow_mut().pop();
        });
    }
}

impl<M: PrintMetrics + ?Sized> PrintMetrics for PassMetrics<'_, M> {
    fn text_width_pt(&self, text: &str, font_pt: f64) -> Option<f64> {
        let mut chars = text.chars();
        if let Some(ch) = chars.next()
            && chars.next().is_none()
        {
            return self.char_width_pt(ch, font_pt, false, false);
        }
        let bucket = (font_pt.to_bits(), 0);
        if let Some(&cached) = self
            .store
            .borrow()
            .str_values
            .get(&bucket)
            .and_then(|map| map.get(text))
        {
            return cached;
        }
        let value = self.inner.text_width_pt(text, font_pt);
        self.store
            .borrow_mut()
            .str_values
            .entry(bucket)
            .or_default()
            .insert(text.into(), value);
        value
    }

    fn styled_text_width_pt(
        &self,
        text: &str,
        font_pt: f64,
        bold: bool,
        italic: bool,
    ) -> Option<f64> {
        let mut chars = text.chars();
        if let Some(ch) = chars.next()
            && chars.next().is_none()
        {
            return self.char_width_pt(ch, font_pt, bold, italic);
        }
        let tag = 1 + u8::from(bold) + (u8::from(italic) << 1);
        let bucket = (font_pt.to_bits(), tag);
        if let Some(&cached) = self
            .store
            .borrow()
            .str_values
            .get(&bucket)
            .and_then(|map| map.get(text))
        {
            return cached;
        }
        let value = self.inner.styled_text_width_pt(text, font_pt, bold, italic);
        self.store
            .borrow_mut()
            .str_values
            .entry(bucket)
            .or_default()
            .insert(text.into(), value);
        value
    }

    fn char_width_pt(&self, ch: char, font_pt: f64, bold: bool, italic: bool) -> Option<f64> {
        let style = u8::from(bold) | (u8::from(italic) << 1);
        let key = (ch, font_pt.to_bits(), style);
        if let Some(&cached) = self.store.borrow().char_widths.get(&key) {
            return cached;
        }
        let value = self.inner.char_width_pt(ch, font_pt, bold, italic);
        self.store.borrow_mut().char_widths.insert(key, value);
        value
    }

    fn text_height_pt(&self, text: &str, font_pt: f64) -> Option<f64> {
        let mut chars = text.chars();
        if let Some(ch) = chars.next()
            && chars.next().is_none()
        {
            return self.char_height_pt(ch, font_pt, false);
        }
        let bucket = (font_pt.to_bits(), 5);
        if let Some(&cached) = self
            .store
            .borrow()
            .str_values
            .get(&bucket)
            .and_then(|map| map.get(text))
        {
            return cached;
        }
        let value = self.inner.text_height_pt(text, font_pt);
        self.store
            .borrow_mut()
            .str_values
            .entry(bucket)
            .or_default()
            .insert(text.into(), value);
        value
    }

    fn text_height_with_baseline_pt(&self, text: &str, font_pt: f64) -> Option<f64> {
        let mut chars = text.chars();
        if let Some(ch) = chars.next()
            && chars.next().is_none()
        {
            return self.char_height_pt(ch, font_pt, true);
        }
        let bucket = (font_pt.to_bits(), 6);
        if let Some(&cached) = self
            .store
            .borrow()
            .str_values
            .get(&bucket)
            .and_then(|map| map.get(text))
        {
            return cached;
        }
        let value = self.inner.text_height_with_baseline_pt(text, font_pt);
        self.store
            .borrow_mut()
            .str_values
            .entry(bucket)
            .or_default()
            .insert(text.into(), value);
        value
    }

    fn char_height_pt(&self, ch: char, font_pt: f64, conservative: bool) -> Option<f64> {
        let key = (ch, font_pt.to_bits(), u8::from(conservative));
        if let Some(&cached) = self.store.borrow().char_heights.get(&key) {
            return cached;
        }
        let value = self.inner.char_height_pt(ch, font_pt, conservative);
        self.store.borrow_mut().char_heights.insert(key, value);
        value
    }

    fn math_size_pt(&self, node: &export_tree::Node, font_pt: f64) -> Option<(f64, f64)> {
        self.inner.math_size_pt(node, font_pt)
    }

    fn office_math_size_pt(&self, node: &export_tree::Node, font_pt: f64) -> Option<(f64, f64)> {
        self.inner.office_math_size_pt(node, font_pt)
    }

    fn office_inline_math_size_pt(
        &self,
        node: &export_tree::Node,
        font_pt: f64,
    ) -> Option<(f64, f64)> {
        self.inner.office_inline_math_size_pt(node, font_pt)
    }

    fn math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font_pt: f64,
    ) -> Option<(f64, f64)> {
        let key = (ast_hash, font_pt.to_bits(), 0);
        if let Some(&cached) = self.store.borrow().math_sizes.get(&key) {
            return cached;
        }
        let value = self.inner.math_ast_size_pt(ast_hash, build_node, font_pt);
        self.store.borrow_mut().math_sizes.insert(key, value);
        value
    }

    fn office_math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font_pt: f64,
    ) -> Option<(f64, f64)> {
        let key = (ast_hash, font_pt.to_bits(), 1);
        if let Some(&cached) = self.store.borrow().math_sizes.get(&key) {
            return cached;
        }
        let value = self
            .inner
            .office_math_ast_size_pt(ast_hash, build_node, font_pt);
        self.store.borrow_mut().math_sizes.insert(key, value);
        value
    }

    fn office_inline_math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<export_tree::Node>,
        font_pt: f64,
    ) -> Option<(f64, f64)> {
        let key = (ast_hash, font_pt.to_bits(), 2);
        if let Some(&cached) = self.store.borrow().math_sizes.get(&key) {
            return cached;
        }
        let value = self
            .inner
            .office_inline_math_ast_size_pt(ast_hash, build_node, font_pt);
        self.store.borrow_mut().math_sizes.insert(key, value);
        value
    }

    fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
        self.inner.image_size_px(source)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Spacing {
    pub leading_pt: f64,
    pub after_pt: f64,
    pub figure_before: f64,
    pub caption_gap: f64,
    pub figure_after: f64,
    pub paragraph_mm: f64,
    pub office: bool,
    pub side_panel: bool,
    pub flow_text: bool,
    pub reserve_flow_reference: bool,
    pub tight_line_spacing: bool,
    pub right_figure_leading: f64,
}

impl Spacing {
    pub fn new(compact: bool) -> Self {
        Self::reduced(if compact { 20 } else { 0 }, false)
    }
    pub fn reduced(percent: u8, office: bool) -> Self {
        let k = 1. - f64::from(percent.min(20)) / 100.;
        Self {
            leading_pt: 8. * k,
            after_pt: 3. * k,
            figure_before: k,
            caption_gap: k,
            figure_after: 2. * k,
            paragraph_mm: if office { 3. * PT_MM * k } else { 2. * k },
            office,
            side_panel: false,
            flow_text: false,
            reserve_flow_reference: false,
            tight_line_spacing: false,
            right_figure_leading: 0.,
        }
    }
}

pub(crate) fn figure_sequence_after(next: Option<&Block>, s: Spacing) -> Option<f64> {
    match next {
        Some(Block::Table { value }) if value.role == TableRole::Figures => {
            Some((s.figure_after - s.figure_before).max(0.))
        }
        Some(Block::Caption { .. }) => Some(s.caption_gap),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Unit {
    pub height: f64,
    pub space: bool,
    pub figure: bool,
    pub pictures: usize,
    pub page_break: bool,
    whole_body: bool,
    pub keep_next: bool,
}

impl Unit {
    pub fn body(height: f64, figure: bool) -> Self {
        Self::with_pictures(height, usize::from(figure))
    }
    pub fn with_pictures(height: f64, pictures: usize) -> Self {
        Self {
            height,
            space: false,
            figure: pictures > 0,
            pictures,
            page_break: false,
            whole_body: false,
            keep_next: false,
        }
    }
    pub fn space(height: f64) -> Self {
        Self {
            height,
            space: true,
            figure: false,
            pictures: 0,
            page_break: false,
            whole_body: false,
            keep_next: false,
        }
    }
    pub fn page_break() -> Self {
        Self {
            height: 0.,
            space: false,
            figure: false,
            pictures: 0,
            page_break: true,
            whole_body: false,
            keep_next: false,
        }
    }
}

fn picture_count(body: &[Block]) -> usize {
    body.iter()
        .map(|b| match b {
            Block::Figure { .. } => 1,
            Block::Table { value } => value
                .rows
                .iter()
                .flatten()
                .map(|c| picture_count(&c.content))
                .sum(),
            Block::FlowBox { content, .. } => picture_count(content),
            _ => 0,
        })
        .sum()
}

#[derive(Clone, Copy)]
pub(crate) struct Cursor {
    pub page: usize,
    pub used: f64,
    pub space: f64,
    pub known: bool,
}

impl Cursor {
    #[allow(dead_code)]
    pub fn advance(&mut self, units: &[Unit]) -> Option<Vec<usize>> {
        self.advance_in_page(units, PAGE_HEIGHT, SAFE_BOTTOM)
    }
    #[allow(dead_code)]
    pub fn advance_with_bottom(&mut self, units: &[Unit], bottom: f64) -> Option<Vec<usize>> {
        self.advance_in_page(units, PAGE_HEIGHT, bottom)
    }
    pub fn advance_in_page(
        &mut self,
        units: &[Unit],
        page_height: f64,
        bottom: f64,
    ) -> Option<Vec<usize>> {
        let mut figures = vec![];
        for (idx, unit) in units.iter().enumerate() {
            if unit.page_break {
                self.page += 1;
                self.used = 0.;
                self.space = 0.;
                self.known = true;
                continue;
            }
            if !self.known {
                return None;
            }
            if unit.space {
                self.space = self.space.max(unit.height);
                continue;
            }
            // The bottom reserve protects cumulative rounding. A complete question
            // that physically fits an empty sheet does not need an extra page.
            let limit = if unit.whole_body && unit.height > page_height - bottom {
                page_height
            } else { page_height - bottom };
            if !unit.height.is_finite() || unit.height > limit {
                return None;
            }
            // Model OOXML keepNext / CSS break-after: avoid for answer headings & keys:
            // if the indivisible keep-with-next prefix fits a fresh sheet but overflows
            // the current page, break before the first kept unit so no orphan remains.
            let mut required_h = unit.height;
            if unit.keep_next && self.used > 0. {
                let mut chain_h = unit.height;
                let mut pending_gap = 0.0_f64;
                let mut j = idx + 1;
                while j < units.len() {
                    let next = units[j];
                    if next.page_break {
                        break;
                    }
                    if next.space {
                        pending_gap = pending_gap.max(next.height);
                        j += 1;
                        continue;
                    }
                    chain_h += pending_gap + next.height;
                    pending_gap = 0.;
                    j += 1;
                    if !next.keep_next {
                        break;
                    }
                }
                if chain_h.is_finite() && chain_h <= limit {
                    required_h = chain_h;
                }
            }
            let gap = if self.used > 0. { self.space } else { 0. };
            if self.used + gap + required_h > limit {
                self.page += 1;
                self.used = 0.;
                self.space = 0.;
            } else {
                self.used += gap;
            }
            self.used += unit.height;
            self.space = 0.;
            figures.extend(std::iter::repeat_n(self.page, unit.pictures));
        }
        Some(figures)
    }
}

fn finite(value: f64) -> Option<f64> {
    (value.is_finite() && value >= 0.).then_some(value)
}

/// Trial order shared by exam pagination and the standalone template adapter.
pub(crate) fn recovery_steps(
    max_red: u8,
    min_scale: u8,
    scalable: bool,
) -> impl Iterator<Item = (u8, u8)> {
    (1..=max_red).map(|p| (p, 100)).chain(
        (min_scale..100)
            .rev()
            .filter(move |_| scalable)
            .map(move |s| (max_red, s)),
    )
}

/// Feed actual ink/group measurements to the same cursor used for exam page tails.
pub fn measured_group_trials(
    page_height: f64,
    remaining: f64,
    group: f64,
    picture_height: f64,
    reducible_spacing: f64,
    line_saving: f64,
) -> Vec<serde_json::Value> {
    let spec = crate::PrintLayoutSpec::standard_a4();
    let mut out = Vec::new();
    for (reduction, scale) in std::iter::once((0, 100)).chain(recovery_steps(
        spec.max_spacing_reduction_pct,
        spec.auto_picture_scale_range.0,
        true,
    )) {
        for tight in [false, true]
            .into_iter()
            .filter(|tight| !tight || spec.allow_tight_line_spacing)
        {
            let saved = reducible_spacing * f64::from(reduction) / 100.
                + if tight { line_saving } else { 0. };
            let height = (group - picture_height * (1. - f64::from(scale) / 100.)).max(0.);
            let fits = [SAFE_BOTTOM, PHYSICAL_BOTTOM].map(|bottom| {
                let mut c = Cursor {
                    page: 1,
                    used: (page_height - remaining - saved).max(0.),
                    space: 0.,
                    known: true,
                };
                c.advance_in_page(&[Unit::body(height, true)], page_height, bottom)
                    .is_some()
                    && c.page == 1
            });
            out.push(
                serde_json::json!({"reduction":reduction,"scale":scale,"tight":tight,"fits":fits}),
            );
        }
    }
    out
}

fn lines(
    items: &[Inline],
    width: f64,
    font: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
) -> Option<Vec<f64>> {
    reader_lines(items, width, font, metrics, conservative, false)
}

#[inline]
fn east_asian(c: char) -> bool {
    matches!(
        c as u32,
        0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef | 0x20000..=0x323af
    ) || crate::relation_glyph(c).is_some()
}

pub(crate) fn reader_lines(
    items: &[Inline],
    width: f64,
    font: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
    office: bool,
) -> Option<Vec<f64>> {
    reader_lines_with_spacing(items, width, font, metrics, conservative, office, 1.2)
}

// A Word single-spaced paragraph can contain ordinary powers without gaining
// a full script box above the font line for every nesting level. Fractions,
// roots, limits, lower scripts and deeper stacks keep their measured height.
fn fits_compact_word_line(math: &crate::Math, remaining_scripts: u8) -> bool {
    use crate::Math;
    match math {
        Math::Token { .. } | Math::Space { .. } => true,
        Math::Row { children } | Math::Fenced { children, .. } => children
            .iter()
            .all(|child| fits_compact_word_line(child, remaining_scripts)),
        Math::Script {
            base,
            subscript: None,
            superscript: Some(power),
        } if remaining_scripts > 0 => {
            !matches!(
                base.as_ref(),
                Math::Token {
                    role: crate::MathTokenKind::Operator,
                    ..
                }
            ) && fits_compact_word_line(base, remaining_scripts - 1)
                && fits_compact_word_line(power, remaining_scripts - 1)
        }
        _ => false,
    }
}

/// True when `math` has no nested vertical structures or scripts (a flat token/row
/// inside a simple fraction numerator or denominator).
fn is_flat_math(math: &crate::Math) -> bool {
    use crate::Math;
    match math {
        Math::Token { .. } | Math::Space { .. } => true,
        Math::Row { children } | Math::Fenced { children, .. } => {
            children.iter().all(is_flat_math)
        }
        _ => false,
    }
}

/// True when `math` contains a radical wrapping a simple fraction (e.g. `√(9/20)`),
/// which Word/WPS scales by `w:lineRule="auto"` (`line_spacing`) rather than capping
/// at the compound script-fraction floor.
fn contains_simple_radical_fraction(math: &crate::Math) -> bool {
    use crate::Math;
    fn has_simple_frac(m: &Math) -> bool {
        match m {
            Math::Fraction {
                numerator,
                denominator,
            } => is_flat_math(numerator) && is_flat_math(denominator),
            Math::Row { children } | Math::Fenced { children, .. } => {
                children.iter().any(has_simple_frac)
            }
            _ => false,
        }
    }
    match math {
        Math::Radical { value, degree } => {
            degree.is_none() && has_simple_frac(value)
                || contains_simple_radical_fraction(value)
        }
        Math::Row { children } | Math::Fenced { children, .. } => {
            children.iter().any(contains_simple_radical_fraction)
        }
        Math::Fraction {
            numerator,
            denominator,
        } => contains_simple_radical_fraction(numerator) || contains_simple_radical_fraction(denominator),
        Math::Script {
            base,
            subscript,
            superscript,
        } => {
            contains_simple_radical_fraction(base)
                || subscript.as_deref().is_some_and(contains_simple_radical_fraction)
                || superscript.as_deref().is_some_and(contains_simple_radical_fraction)
        }
        Math::Bar { value, .. } | Math::Accent { value, .. } => {
            contains_simple_radical_fraction(value)
        }
        Math::Limit { value, label, .. } => {
            contains_simple_radical_fraction(value) || contains_simple_radical_fraction(label)
        }
        Math::Matrix { rows, .. } => rows.iter().flatten().any(contains_simple_radical_fraction),
        Math::Token { .. } | Math::Space { .. } => false,
    }
}

/// True when `math` contains a fraction whose numerator or denominator carries
/// scripts or nested vertical math (compound script-fractions already hold
/// conservative script padding exceeding a 1.2x auto line box).
fn contains_compound_fraction(math: &crate::Math) -> bool {
    use crate::Math;
    match math {
        Math::Fraction {
            numerator,
            denominator,
        } => !is_flat_math(numerator) || !is_flat_math(denominator),
        Math::Row { children } | Math::Fenced { children, .. } => {
            children.iter().any(contains_compound_fraction)
        }
        Math::Radical { value, degree } => {
            contains_compound_fraction(value)
                || degree.as_deref().is_some_and(contains_compound_fraction)
        }
        Math::Script {
            base,
            subscript,
            superscript,
        } => {
            contains_compound_fraction(base)
                || subscript.as_deref().is_some_and(contains_compound_fraction)
                || superscript.as_deref().is_some_and(contains_compound_fraction)
        }
        Math::Bar { value, .. } | Math::Accent { value, .. } => contains_compound_fraction(value),
        Math::Limit { value, label, .. } => {
            contains_compound_fraction(value) || contains_compound_fraction(label)
        }
        Math::Matrix { rows, .. } => rows.iter().flatten().any(contains_compound_fraction),
        Math::Token { .. } | Math::Space { .. } => false,
    }
}

pub(crate) fn reader_lines_with_spacing(
    items: &[Inline],
    width: f64,
    font: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
    office: bool,
    line_spacing: f64,
) -> Option<Vec<f64>> {
    reader_lines_with_spacing_and_wrap(
        items,
        width,
        font,
        metrics,
        conservative,
        office,
        line_spacing,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn reader_lines_with_spacing_and_wrap(
    items: &[Inline],
    width: f64,
    font: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
    office: bool,
    line_spacing: f64,
    allow_formula_wrap: bool,
) -> Option<Vec<f64>> {
    let asian = office
        && items.iter().any(|item| match item {
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => {
                text.chars().any(east_asian)
            }
            Inline::Formula { value } => value.contains_char(east_asian),
            _ => false,
        });
    // Office's East Asian automatic lines include the face's internal leading
    // in addition to its natural line box. Latin-only paragraphs do not. Keep
    // the allowance font-derived and separate from picture baseline descent.
    let measured_str = |text: &str, size: f64| {
        let height = if conservative {
            metrics.text_height_with_baseline_pt(text, size)
        } else {
            metrics.text_height_pt(text, size)
        }?;
        Some(if office && text.chars().any(east_asian) {
            height + (height - size).max(0.)
        } else {
            height
        })
    };
    let measured_char = |ch: char, size: f64| {
        let height = metrics.char_height_pt(ch, size, conservative)?;
        Some(if office && east_asian(ch) {
            height + (height - size).max(0.)
        } else {
            height
        })
    };
    let base = finite(measured_str(if office && !asian { "Ag" } else { "国Ag" }, font)?)?.max(font)
        * line_spacing
        * PT_MM;

    struct LineAcc {
        result: Vec<f64>,
        used: f64,
        height: f64,
        width: f64,
        base: f64,
        formulas_on_line: usize,
        styled_symbols_on_line: usize,
        scripts_on_line: usize,
    }
    impl LineAcc {
        #[inline]
        fn push_box(&mut self, w: f64, h: f64) -> bool {
            if w > self.width {
                return false;
            }
            if self.used > 0. && self.used + w > self.width {
                self.result.push(self.height);
                self.used = 0.;
                self.height = self.base;
                self.formulas_on_line = 0;
                self.styled_symbols_on_line = 0;
                self.scripts_on_line = 0;
            }
            self.used += w;
            self.height = self.height.max(h);
            true
        }
        #[inline]
        fn break_line(&mut self) {
            self.result.push(self.height);
            self.used = 0.;
            self.height = self.base;
            self.formulas_on_line = 0;
            self.styled_symbols_on_line = 0;
            self.scripts_on_line = 0;
        }
    }

    let mut acc = LineAcc {
        result: Vec::with_capacity(4),
        used: 0.0_f64,
        height: base,
        width,
        base,
        formulas_on_line: 0,
        styled_symbols_on_line: 0,
        scripts_on_line: 0,
    };

    let mut item_idx = 0;
    while item_idx < items.len() {
        let item = &items[item_idx];
        match item {
            Inline::Break => {
                acc.break_line();
            }
            Inline::Blank { width_mm } => {
                if !acc.push_box(*width_mm, base) {
                    return None;
                }
            }
            Inline::AnswerSlot {
                width_mm,
                fence_width_mm,
                right_align,
                ..
            } => {
                let slot_w = width_mm + fence_width_mm;
                if let Some(pos) = right_align {
                    let eps = crate::short_flow::terminal_slot_uncertainty_mm(
                        acc.formulas_on_line,
                        acc.styled_symbols_on_line,
                        acc.scripts_on_line,
                    );
                    let required = if pos.shared_column {
                        slot_w + pos.inset_mm + eps
                    } else {
                        slot_w + eps
                    };
                    let effective_width = pos.column_width_mm.map_or(acc.width, |w| w.min(acc.width));
                    if acc.used > 0. && acc.used + required > effective_width + 1e-8 {
                        acc.break_line();
                    }
                }
                if !acc.push_box(slot_w, base) {
                    return None;
                }
            }
            Inline::Formula { value } => {
                let ast_hash = value.ast_hash64();
                let mut build_node = || {
                    let tree = export_tree::parse(&value.to_mathml().ok()?);
                    tree.children.iter().find_map(|child| child.element()).cloned()
                };
                let (w, h) = if office {
                    metrics.office_math_ast_size_pt(ast_hash, &mut build_node, font)?
                } else {
                    metrics.math_ast_size_pt(ast_hash, &mut build_node, font)?
                };
                let h = finite(h)?;
                let h = if office && fits_compact_word_line(value, 2) {
                    // Word/WPS 1.0x and 1.2x automatic line boxes accommodate ordinary
                    // single-level superscripts (`x^3`, `(a+b)^2`) within the base text
                    // line height without inflating every power line by +0.5mm.
                    h.min(font * 1.2)
                } else if office && line_spacing > 1. && !fits_compact_word_line(value, 2) {
                    // Word/WPS automatic line spacing (`w:lineRule="auto"`, e.g. 1.2x)
                    // scales simple radicals (`1.40 em -> 1.68 em`), simple fractions
                    // (`1.83 em -> 2.20 em`), and simple radical-fractions (`√(a/b)`,
                    // `2.19 em -> 2.63 em`), whereas compound script-fractions (`> 1.9 em`)
                    // already carry script padding exceeding the 1.2x WPS line box.
                    if h <= font * 1.9
                        || (contains_simple_radical_fraction(value)
                            && !contains_compound_fraction(value))
                    {
                        h * line_spacing
                    } else {
                        h.max(font * 1.9 * line_spacing)
                    }
                } else {
                    h
                };
                let formula_scripts = crate::short_flow::math_script_count(value);
                let formula_w = finite(w)? * PT_MM;
                let formula_h = (h * PT_MM).max(base);
                let unit_bind = crate::box_contract::numeric_unit_binding_len(items, item_idx);
                if let Some(bind_len) = unit_bind {
                    let next_item = &items[item_idx + 1];
                    let (next_text, next_size, next_bold, next_italic) = match next_item {
                        Inline::StyledText { text, formatting } => (
                            text.as_str(),
                            formatting.size_pt.unwrap_or(font),
                            formatting.bold,
                            formatting.italic,
                        ),
                        Inline::Text { text, style } => (
                            text.as_str(),
                            font,
                            false,
                            *style == crate::TextStyle::Variable,
                        ),
                        _ => ("", font, false, false),
                    };
                    let mut unit_w = 0.0_f64;
                    let mut unit_h = base;
                    for ch in next_text[..bind_len].chars() {
                        unit_h = unit_h.max(
                            finite(measured_char(ch, next_size)?)?.max(next_size)
                                * line_spacing
                                * PT_MM,
                        );
                        unit_w += finite(metrics.char_width_pt(ch, next_size, next_bold, next_italic)?)?
                            * PT_MM;
                    }
                    if formula_w + unit_w <= acc.width {
                        if !acc.push_box(formula_w + unit_w, formula_h.max(unit_h)) {
                            return None;
                        }
                        acc.formulas_on_line += 1;
                        acc.scripts_on_line += formula_scripts;
                        let mut counted_italic_run = false;
                        for character in next_text[bind_len..].chars() {
                            let ch_height =
                                finite(measured_char(character, next_size)?)?.max(next_size)
                                    * line_spacing
                                    * PT_MM;
                            let ch_width = finite(metrics.char_width_pt(
                                character,
                                next_size,
                                next_bold,
                                next_italic,
                            )?)? * PT_MM;
                            if !acc.push_box(ch_width, ch_height) {
                                return None;
                            }
                            if crate::short_flow::is_fallback_math_symbol(character) {
                                acc.styled_symbols_on_line += 1;
                            } else if next_italic && !counted_italic_run && character.is_ascii_alphabetic() {
                                acc.styled_symbols_on_line += 1;
                                counted_italic_run = true;
                            }
                        }
                        item_idx += 2;
                        continue;
                    }
                }
                if formula_w > acc.width {
                    if !allow_formula_wrap || acc.width <= 0. {
                        return None;
                    }
                    if acc.used > 0. {
                        acc.break_line();
                    }
                    let lines = (formula_w / acc.width).ceil().max(1.0) as usize;
                    for _ in 1..lines {
                        acc.result.push(formula_h);
                    }
                    acc.used = (formula_w - (lines - 1) as f64 * acc.width)
                        .clamp(f64::EPSILON, acc.width);
                    acc.height = acc.base.max(formula_h);
                    acc.formulas_on_line = 1;
                    acc.scripts_on_line = formula_scripts;
                } else if !acc.push_box(formula_w, formula_h) {
                    return None;
                } else {
                    acc.formulas_on_line += 1;
                    acc.scripts_on_line += formula_scripts;
                }
            }
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => {
                let size = if let Inline::StyledText { formatting, .. } = item {
                    formatting.size_pt.unwrap_or(font)
                } else {
                    font
                };
                let (bold, italic) = match item {
                    Inline::StyledText { formatting, .. } => (formatting.bold, formatting.italic),
                    Inline::Text { style, .. } => (false, *style == crate::TextStyle::Variable),
                    _ => (false, false),
                };
                let mut counted_italic_run = false;
                for character in text.chars() {
                    let ch_height =
                        finite(measured_char(character, size)?)?.max(size) * line_spacing * PT_MM;
                    let ch_width =
                        finite(metrics.char_width_pt(character, size, bold, italic)?)? * PT_MM;
                    if !acc.push_box(ch_width, ch_height) {
                        return None;
                    }
                    if crate::short_flow::is_fallback_math_symbol(character) {
                        acc.styled_symbols_on_line += 1;
                    } else if italic && !counted_italic_run && character.is_ascii_alphabetic() {
                        acc.styled_symbols_on_line += 1;
                        counted_italic_run = true;
                    }
                }
            }
        }
        item_idx += 1;
    }
    acc.result.push(acc.height);
    Some(acc.result)
}

pub(crate) fn single_line(
    items: &[Inline],
    width: f64,
    metrics: &(impl PrintMetrics + ?Sized),
) -> bool {
    width > 0.
        && lines(items, width, 10.5, metrics, true).is_some_and(|heights| heights.len() == 1)
}

pub(crate) fn height_mm(
    contents: &[Block],
    width: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
) -> Option<f64> {
    let units = blocks(contents, width, Spacing::new(false), 1., metrics, conservative)?;
    let (mut height, mut gap) = (0f64, 0f64);
    for unit in units {
        if unit.page_break {
            return None;
        }
        if unit.space {
            gap = gap.max(unit.height);
        } else {
            height += gap + unit.height;
            gap = 0.;
        }
    }
    Some(height)
}

fn height_mm_of_content(
    contents: &[Block],
    width: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
    spacing: Spacing,
    spec: &PrintLayoutSpec,
) -> Option<f64> {
    let units = blocks_with_cell_leading_and_spec(
        contents,
        width,
        Spacing {
            side_panel: spacing.side_panel,
            flow_text: spacing.flow_text,
            reserve_flow_reference: spacing.reserve_flow_reference,
            ..Spacing::reduced(0, spacing.office)
        },
        1.,
        metrics,
        conservative,
        0.,
        spec,
        None,
    )?;
    let (mut height, mut gap) = (0f64, 0f64);
    for unit in units {
        if unit.page_break {
            return None;
        }
        if unit.space {
            gap = gap.max(unit.height);
        } else {
            height += gap + unit.height;
            gap = 0.;
        }
    }
    Some(height)
}

fn flow_box_height(
    content: &[Block],
    width: f64,
    reference: f64,
    spacing: Spacing,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
    spec: &PrintLayoutSpec,
) -> Option<f64> {
    if content.is_empty() {
        return finite(reference);
    }
    let measured = height_mm_of_content(
        content,
        width,
        metrics,
        conservative,
        Spacing {
            flow_text: !spacing.reserve_flow_reference,
            ..spacing
        },
        spec,
    )?;
    if spacing.reserve_flow_reference {
        Some(measured.max(finite(reference)?))
    } else {
        Some(measured)
    }
}

/// Conservative baseline pages bound neighbour searches without a question cap.
pub(crate) fn baseline_pages(
    document: &ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Vec<Option<usize>> {
    let spec = &document.layout_spec;
    let body_width = spec.body_width_mm();
    let usable_height = spec.usable_height_mm();
    let mut cursor = Cursor {
        page: 1,
        used: 0.,
        space: 0.,
        known: true,
    };
    let title = vec![Inline::Text {
        text: document.title.clone(),
        style: crate::TextStyle::Normal,
    }];
    let mut header = lines(&title, body_width, spec.title_font_pt, metrics, true)
        .map(|h| vec![Unit::body(h.iter().sum(), false), Unit::space(5.)]);
    if document.student_front() {
        let student = vec![Inline::Text {
            text: "姓名：____________　班级：____________　日期：____________".into(),
            style: crate::TextStyle::Normal,
        }];
        header = header.and_then(|mut units| {
            let h = lines(&student, body_width, spec.body_font_pt, metrics, true)?;
            units.extend([Unit::body(h.iter().sum(), false), Unit::space(5.)]);
            Some(units)
        });
    }
    if header
        .and_then(|h| cursor.advance_in_page(&h, usable_height, SAFE_BOTTOM))
        .is_none()
    {
        cursor.known = false;
    }
    document
        .questions
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let before = cursor.page;
            let known = group(
                std::slice::from_ref(q),
                i,
                false,
                1.,
                document.inline_teacher(),
                metrics,
                true,
                spec,
            )
            .and_then(|u| cursor.advance_in_page(&u, usable_height, SAFE_BOTTOM))
            .is_some();
            if !known {
                cursor.known = false;
            }
            (known && cursor.page == before).then_some(cursor.page)
        })
        .collect()
}

fn paragraph(out: &mut Vec<Unit>, heights: Vec<f64>) {
    if heights.len() <= 3 {
        out.push(Unit::body(heights.iter().sum(), false));
        return;
    }
    out.push(Unit::body(heights[..2].iter().sum(), false));
    for height in &heights[2..heights.len() - 2] {
        out.push(Unit::body(*height, false));
    }
    out.push(Unit::body(heights[heights.len() - 2..].iter().sum(), false));
}

fn blocks(
    contents: &[Block],
    width: f64,
    spacing: Spacing,
    scale: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
) -> Option<Vec<Unit>> {
    blocks_with_cell_leading_and_spec(
        contents,
        width,
        spacing,
        scale,
        metrics,
        conservative,
        0.,
        &PrintLayoutSpec::standard_a4(),
        None,
    )
}

#[cfg(test)]
fn caption_font(content: &[Inline], office: bool) -> f64 {
    caption_font_with_spec(content, office, &PrintLayoutSpec::standard_a4())
}

fn caption_font_with_spec(content: &[Inline], office: bool, spec: &PrintLayoutSpec) -> f64 {
    if office
        && content.iter().all(|i| {
            matches!(i, Inline::StyledText { formatting, .. } if formatting.size_pt.is_some_and(|s| s <= spec.caption_font_pt))
                || matches!(i, Inline::Break)
        })
    {
        spec.caption_font_pt
    } else {
        spec.body_font_pt
    }
}

#[allow(dead_code, clippy::too_many_arguments)]
pub(crate) fn blocks_with_cell_leading(
    contents: &[Block],
    width: f64,
    spacing: Spacing,
    scale: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
    first_cell_leading: f64,
) -> Option<Vec<Unit>> {
    blocks_with_cell_leading_and_spec(
        contents,
        width,
        spacing,
        scale,
        metrics,
        conservative,
        first_cell_leading,
        &PrintLayoutSpec::standard_a4(),
        None,
    )
}

fn unbroken_units(units: &[Unit]) -> Option<[Unit; 3]> {
    let mut height = 0.;
    let mut gap: f64 = 0.;
    let mut leading = 0.;
    let mut pictures = 0;
    let mut started = false;
    for unit in units {
        if unit.page_break { return None; }
        if unit.space {
            gap = gap.max(unit.height);
        } else {
            if started { height += gap; } else { leading = gap; }
            started = true;
            height += unit.height;
            pictures += unit.pictures;
            gap = 0.;
        }
    }
    Some([Unit::space(leading), Unit::with_pictures(height, pictures), Unit::space(gap)])
}

fn fitted_body(units: &[Unit], spec: &PrintLayoutSpec) -> Option<[Unit; 3]> {
    let mut row = unbroken_units(units)?;
    if row[1].height <= 0. || row[1].height > spec.usable_height_mm() { return None; }
    row[1].whole_body = true;
    Some(row)
}

/// A section heading and its first physical reading unit share a page when they fit.
fn with_section_heading(q: &ExportQuestion, mut units: Vec<Unit>, spec: &PrintLayoutSpec,
    metrics: &(impl PrintMetrics + ?Sized)) -> Option<Vec<Unit>> {
    let Some(title) = &q.section_heading else { return Some(units); };
    let text = [Inline::StyledText { text: title.clone(),
        formatting: crate::TextFormatting { bold: true, ..Default::default() } }];
    let height: f64 = lines(&text, spec.body_width_mm(), spec.body_font_pt, metrics, false)?.iter().sum();
    let before = Unit::space(f64::from(crate::layout_spec::SECTION_BEFORE_PT) * PT_MM);
    let gap = f64::from(crate::layout_spec::SECTION_AFTER_PT) * PT_MM;
    if let Some(i) = units.iter().position(|u| !u.space) {
        let leading = units[..i].iter().map(|u| u.height).fold(gap, f64::max);
        let first = units[i];
        let joined = height + leading + first.height;
        if !first.page_break && joined <= spec.usable_height_mm() - SAFE_BOTTOM {
            let mut group = Unit::with_pictures(joined, first.pictures);
            group.whole_body = first.whole_body;
            units.splice(..=i, [before, group]);
            return Some(units);
        }
    }
    units.splice(..0, [before, Unit::body(height, false), Unit::space(gap)]);
    Some(units)
}

#[cfg(test)]
fn keep_fitting_body(units: Vec<Unit>, spec: &PrintLayoutSpec) -> Vec<Unit> {
    fitted_print_body(units, spec, None)
}

/// A paragraph outside a table shares its boundary gap with its neighbour.
/// Inside Word's keep row both end gaps belong to the cell. A terminal nested
/// table also requires the one-twip paragraph emitted by the DOCX writer.
fn fitted_print_body(units: Vec<Unit>, spec: &PrintLayoutSpec, word_row_tail: Option<bool>) -> Vec<Unit> {
    let Some(mut row) = fitted_body(&units, spec) else { return units };
    if let Some(ends_in_table) = word_row_tail {
        keep_word_row_edges(&mut row, ends_in_table);
        if row[1].height > spec.usable_height_mm() { return units; }
    }
    row.to_vec()
}

fn keep_word_row_edges(row: &mut [Unit; 3], ends_in_table: bool) {
    row[1].height += row[0].height + row[2].height + if ends_in_table { PT_MM / 20. } else { 0. };
    row[0].height = 0.;
    row[2].height = 0.;
}

fn word_question_row_tail(reading: &[Block], office: bool) -> Option<bool> {
    (office && crate::box_contract::needs_question_row(reading))
        .then(|| crate::box_contract::ends_in_docx_table(reading))
}

#[allow(clippy::too_many_arguments)]
fn blocks_with_cell_leading_and_spec(
    contents: &[Block],
    width: f64,
    spacing: Spacing,
    scale: f64,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
    first_cell_leading: f64,
    spec: &PrintLayoutSpec,
    question: Option<&ExportQuestion>,
) -> Option<Vec<Unit>> {
    let body_width = spec.body_width_mm();
    let body_font_pt = spec.body_font_pt;
    let mut out = vec![];
    let mut index = 0;
    let mut keep_from = None;
    while index < contents.len() {
        let start = out.len();
        let block = &contents[index];
        let next = contents.get(index + 1);
        match block {
            Block::FlowBox {
                content,
                height_mm,
                gap_before_mm,
            } => {
                let measured = flow_box_height(
                    content,
                    width,
                    *height_mm,
                    spacing,
                    metrics,
                    conservative,
                    spec,
                )?;
                out.push(Unit::space(*gap_before_mm));
                out.push(Unit::with_pictures(measured, picture_count(content)));
            }
            Block::Paragraph { content } | Block::CalcStep { content, .. } => {
                let line_spacing = if spacing.tight_line_spacing {
                    spec.tight_line_spacing
                } else {
                    spec.normal_line_spacing
                };
                let indent_mm = match block {
                    Block::CalcStep { indent_mm: Some(mm), .. } => *mm,
                    Block::CalcStep { indent_mm: None, .. } => 2.0 * body_font_pt * PT_MM,
                    _ => 0.0,
                };
                let eff_width = (width - indent_mm).max(body_font_pt * PT_MM);
                let allow_formula_wrap = !spacing.side_panel && width + 1e-6 >= body_width;
                paragraph(
                    &mut out,
                    reader_lines_with_spacing_and_wrap(
                        content,
                        eff_width,
                        body_font_pt,
                        metrics,
                        conservative,
                        spacing.office,
                        line_spacing,
                        allow_formula_wrap,
                    )?,
                );
                let before_figure = precedes_figure_band(next);
                if !before_figure && !spacing.flow_text {
                    out.push(Unit::space(spacing.paragraph_mm));
                }
            }
            Block::AnswerHeading { content, keep_next } => {
                let k = spacing.leading_pt / 8.0;
                let before_mm = 8.0 * PT_MM * k;
                let after_mm = 2.25 * PT_MM * k;
                if before_mm > 0. {
                    out.push(Unit::space(before_mm));
                }
                let start_len = out.len();
                paragraph(
                    &mut out,
                    reader_lines_with_spacing_and_wrap(
                        content,
                        width,
                        body_font_pt,
                        metrics,
                        conservative,
                        spacing.office,
                        spec.normal_line_spacing,
                        !spacing.side_panel && width + 1e-6 >= body_width,
                    )?,
                );
                if *keep_next {
                    for u in &mut out[start_len..] {
                        if !u.space && !u.page_break {
                            u.keep_next = true;
                        }
                    }
                }
                if !spacing.flow_text {
                    out.push(Unit::space(after_mm));
                }
            }
            Block::AnswerKey { content, keep_next } => {
                let start_len = out.len();
                paragraph(
                    &mut out,
                    reader_lines_with_spacing_and_wrap(
                        content,
                        width,
                        body_font_pt,
                        metrics,
                        conservative,
                        spacing.office,
                        spec.normal_line_spacing,
                        !spacing.side_panel && width + 1e-6 >= body_width,
                    )?,
                );
                if *keep_next {
                    for u in &mut out[start_len..] {
                        if !u.space && !u.page_break {
                            u.keep_next = true;
                        }
                    }
                }
                let before_figure = precedes_figure_band(next);
                if !before_figure && !spacing.flow_text {
                    out.push(Unit::space(spacing.paragraph_mm));
                }
            }
            Block::Caption { content } => {
                paragraph(
                    &mut out,
                    reader_lines(
                        content,
                        width,
                        caption_font_with_spec(content, spacing.office, spec),
                        metrics,
                        conservative,
                        spacing.office,
                    )?,
                );
                out.push(Unit::space(spacing.figure_after));
            }
            Block::Formula { value } => {
                let items = [Inline::Formula {
                    value: value.clone(),
                }];
                let allow_formula_wrap = !spacing.side_panel && width + 1e-6 >= body_width;
                paragraph(
                    &mut out,
                    reader_lines_with_spacing_and_wrap(
                        &items,
                        width,
                        body_font_pt,
                        metrics,
                        conservative,
                        spacing.office,
                        1.2,
                        allow_formula_wrap,
                    )?,
                );
                out.push(Unit::space(spacing.after_pt * PT_MM));
            }
            Block::Figure { value } => {
                let mut height = value.height_mm * scale + spacing.figure_before;
                if let Some(Block::Caption { content }) = next {
                    height += spacing.caption_gap
                        + reader_lines(
                            content,
                            width,
                            caption_font_with_spec(content, spacing.office, spec),
                            metrics,
                            conservative,
                            spacing.office,
                        )?
                        .iter()
                        .sum::<f64>();
                    index += 1;
                }
                out.push(Unit::body(height, true));
                out.push(Unit::space(
                    if spacing.office && spacing.side_panel && index + 1 == contents.len() {
                        0.
                    } else {
                        spacing.figure_after
                    },
                ));
            }
            Block::PageBreak => out.push(Unit::page_break()),
            Block::AnswerSpace { lines } => {
                out.extend((0..*lines).map(|_| Unit::body(spec.answer_line_height_mm, false)));
            }
            Block::Table { value } => {
                let cell_spacing = Spacing {
                    side_panel: spacing.side_panel || is_side_panel_container(value.role),
                    right_figure_leading: 0.,
                    ..spacing
                };
                let text_options_before_figure =
                    spacing.office && value.is_text_options() && precedes_figure_band(next);
                if value.role == TableRole::FlowGrid {
                    let mut height = 0f64;
                    let mut picture = 0f64;
                    for row in value.grid().ok()? {
                        let mut line = 0f64;
                        let mut column = 0usize;
                        for slot in row {
                            let cell = match slot {
                                crate::model::GridCell::Start(cell) => cell,
                                crate::model::GridCell::Continuation { column_span } => {
                                    column += column_span as usize;
                                    continue;
                                }
                            };
                            let span = cell.column_span as usize;
                            let cell_width = value
                                .columns_mm
                                .get(column..column + span)?
                                .iter()
                                .sum::<f64>();
                            column += span;
                            if crate::short_flow::picture_height(&cell.content).is_some() {
                                picture = picture.max(height_mm_of_content(
                                    &cell.content,
                                    *value.columns_mm.last()?,
                                    metrics,
                                    conservative,
                                    cell_spacing,
                                    spec,
                                )?);
                            } else if cell
                                .content
                                .iter()
                                .any(|b| matches!(b, Block::FlowBox { .. }))
                            {
                                for b in &cell.content {
                                    if let Block::FlowBox {
                                        content,
                                        height_mm,
                                        gap_before_mm,
                                    } = b
                                    {
                                        let measured = flow_box_height(
                                            content,
                                            cell_width,
                                            *height_mm,
                                            cell_spacing,
                                            metrics,
                                            conservative,
                                            spec,
                                        )?;
                                        line = line.max(measured + gap_before_mm);
                                    }
                                }
                            } else if cell.row_span > 1
                                || cell
                                    .content
                                    .iter()
                                    .any(|b| matches!(b, Block::Figure { .. }))
                            {
                                picture = picture.max(height_mm_of_content(
                                    &cell.content,
                                    *value.columns_mm.last()?,
                                    metrics,
                                    conservative,
                                    cell_spacing,
                                    spec,
                                )?);
                            }
                        }
                        height += line;
                    }
                    let count = value
                        .rows
                        .iter()
                        .flatten()
                        .map(|c| picture_count(&c.content))
                        .sum();
                    out.push(Unit::with_pictures(height.max(picture), count));
                    index += 1;
                    continue;
                }
                if value.rows.iter().flatten().any(|cell| cell.row_span != 1) {
                    if value.role != TableRole::Data {
                        return None;
                    }
                    let grid = value.grid_with_max_width(spec.body_width_mm() + 1.0).ok()?;
                    let row_count = grid.len();
                    if row_count == 0 {
                        index += 1;
                        continue;
                    }
                    let vpad = data_row_vertical_padding_mm(TableRole::Data);
                    let hpad = measured_cell_horizontal_inset_mm(value, spacing.office);
                    let mut row_heights = vec![0.0_f64; row_count];
                    let mut row_pictures = vec![0usize; row_count];
                    let mut spans: Vec<(usize, usize, f64, usize)> = Vec::new();
                    for (r, expanded) in grid.iter().enumerate() {
                        let mut column = 0usize;
                        for slot in expanded {
                            match *slot {
                                crate::model::GridCell::Continuation { column_span } => {
                                    column += column_span;
                                }
                                crate::model::GridCell::Start(cell) => {
                                    let cspan = cell.column_span as usize;
                                    let rspan = cell.row_span as usize;
                                    let cell_width = value
                                        .columns_mm
                                        .get(column..column + cspan)?
                                        .iter()
                                        .sum::<f64>();
                                    column += cspan;
                                    let (cell_h, cell_pics) = if cell.content.is_empty() {
                                        (vpad, 0)
                                    } else {
                                        let units = blocks_with_cell_leading_and_spec(
                                            &cell.content,
                                            (cell_width - hpad).max(1.0),
                                            cell_spacing,
                                            scale,
                                            metrics,
                                            conservative,
                                            0.,
                                            spec,
                                            None,
                                        )?;
                                        if units.iter().any(|unit| unit.page_break) {
                                            return None;
                                        }
                                        let (mut ch, mut gap) = (0f64, 0f64);
                                        for unit in &units {
                                            if unit.space {
                                                gap = gap.max(unit.height);
                                            } else {
                                                ch += gap + unit.height;
                                                gap = 0.;
                                            }
                                        }
                                        if spacing.office && office_cell_retains_trailing_gap(value, r) {
                                            ch += gap;
                                        }
                                        let pics = units.iter().map(|u| u.pictures).sum::<usize>();
                                        (ch + vpad, pics)
                                    };
                                    if rspan == 1 {
                                        row_heights[r] = row_heights[r].max(cell_h);
                                        row_pictures[r] += cell_pics;
                                    } else {
                                        spans.push((r, r + rspan, cell_h, cell_pics));
                                    }
                                }
                            }
                        }
                    }
                    spans.sort_by_key(|&(s, e, _, _)| e - s);
                    for &(s, e, need_h, pics) in &spans {
                        row_pictures[s] += pics;
                        let have_h: f64 = row_heights[s..e].iter().sum();
                        if need_h > have_h {
                            row_heights[e - 1] += need_h - have_h;
                        }
                    }
                    // Group overlapping row-span intervals (and bind leading header rows to first body row).
                    let mut group_end: Vec<usize> = (1..=row_count).collect();
                    for &(s, e, _, _) in &spans {
                        for r in s..e {
                            group_end[r] = group_end[r].max(e);
                        }
                    }
                    let leading_headers = value
                        .rows
                        .iter()
                        .take_while(|row| !row.is_empty() && row.iter().all(|c| c.header))
                        .count();
                    if leading_headers > 0 && leading_headers < row_count {
                        group_end[0] = group_end[0].max(leading_headers + 1);
                    }
                    let table_start = out.len();
                    let mut r = 0;
                    while r < row_count {
                        let mut end = group_end[r];
                        let mut cur = r + 1;
                        while cur < end {
                            end = end.max(group_end[cur]);
                            cur += 1;
                        }
                        let gh: f64 = row_heights[r..end].iter().sum();
                        let gp: usize = row_pictures[r..end].iter().sum();
                        if gh > 0. {
                            out.push(Unit::with_pictures(gh, gp));
                        }
                        r = end;
                    }
                    if let Some(content) = &value.caption {
                        let ch = reader_lines(
                            content,
                            value.columns_mm.iter().sum(),
                            spec.caption_font_pt,
                            metrics,
                            conservative,
                            spacing.office,
                        )?
                        .iter()
                        .sum::<f64>()
                            + 1.;
                        if out.len() > table_start {
                            out.last_mut().unwrap().height += ch;
                        } else {
                            out.push(Unit::body(ch, false));
                        }
                    }
                    index += 1;
                    continue;
                }
                let table_start = out.len();
                for (row_index, row) in value.rows.iter().enumerate() {
                    if value.role == TableRole::QuestionStack && row_index > 0 {
                        out.push(Unit::space(spacing.leading_pt * PT_MM));
                    }
                    if value.uses_figure_rows()
                        && row.iter().all(|cell| {
                            !cell.header
                                && matches!(
                                    cell.content.as_slice(),
                                    []
                                        | [Block::Figure { .. }]
                                        | [Block::Figure { .. }, Block::Caption { .. }]
                                )
                        })
                    {
                        let (mut picture_height, mut caption_height, mut column) =
                            (0f64, 0f64, 0usize);
                        let mut has_caption = false;
                        for cell in row {
                            let span = cell.column_span as usize;
                            let cell_width = value
                                .columns_mm
                                .get(column..column + span)?
                                .iter()
                                .sum::<f64>();
                            column += span;
                            if let Some(Block::Figure { value }) = cell.content.first() {
                                picture_height = picture_height.max(value.height_mm * scale);
                            }
                            if let Some(Block::Caption { content }) = cell.content.get(1) {
                                has_caption = true;
                                caption_height = caption_height.max(
                                    reader_lines(
                                        content,
                                        cell_width,
                                        caption_font_with_spec(content, spacing.office, spec),
                                        metrics,
                                        conservative,
                                        spacing.office,
                                    )?
                                    .iter()
                                    .sum(),
                                );
                            }
                        }
                        let sequence_after = ((!has_caption
                            || spacing.office && spacing.side_panel)
                            && width < body_width)
                            .then(|| figure_sequence_after(next, spacing))
                            .flatten();
                        if picture_height > 0. {
                            out.push(Unit::with_pictures(
                                picture_height
                                    + spacing.figure_before
                                    + if has_caption {
                                        spacing.caption_gap + caption_height
                                    } else {
                                        0.
                                    }
                                    + sequence_after.unwrap_or(
                                        if spacing.office && !spacing.side_panel {
                                            spacing.figure_after
                                        } else {
                                            0.
                                        },
                                    ),
                                row.iter().map(|c| picture_count(&c.content)).sum(),
                            ));
                        }
                        if !spacing.office && sequence_after.is_none() {
                            out.push(Unit::space(spacing.figure_after));
                        }
                        continue;
                    }
                    let (mut height, mut column, mut pictures) = (0f64, 0usize, 0usize);
                    for cell in row {
                        let first_column = column == 0;
                        let span = cell.column_span as usize;
                        let cell_width = value
                            .columns_mm
                            .get(column..column + span)?
                            .iter()
                            .sum::<f64>();
                        column += span;
                        if cell.content.is_empty() {
                            continue;
                        }
                        let padding = measured_cell_horizontal_inset_mm(value, spacing.office);
                        let units = blocks_with_cell_leading_and_spec(
                            &cell.content,
                            cell_width - padding,
                            cell_spacing,
                            scale,
                            metrics,
                            conservative,
                            0.,
                            spec,
                            None,
                        )?;
                        if units.iter().any(|unit| unit.page_break) {
                            return None;
                        }
                        let (mut cell_height, mut gap) = (0f64, 0f64);
                        for unit in &units {
                            if unit.space {
                                gap = gap.max(unit.height);
                            } else {
                                cell_height += gap + unit.height;
                                gap = 0.;
                            }
                        }
                        if spacing.office && office_cell_retains_trailing_gap(value, row_index) {
                            cell_height += gap;
                        }
                        if spacing.office
                            && index == 0
                            && row_index == 0
                            && value.role == TableRole::Layout
                        {
                            if first_column {
                                cell_height += first_cell_leading;
                            } else if spacing.right_figure_leading > 0. {
                                cell_height += (spacing.right_figure_leading - spacing.figure_before).max(0.);
                            }
                        }
                        if spacing.office
                            && cell.content.last().is_some_and(
                                |b| matches!(b, Block::Table { value } if value.role != TableRole::Options),
                            )
                        {
                            cell_height += if cell_spacing.side_panel {
                                PT_MM / 20.
                            } else {
                                PT_MM
                            };
                        }
                        pictures += units.iter().map(|unit| unit.pictures).sum::<usize>();
                        height = height.max(cell_height);
                    }
                    height += data_row_vertical_padding_mm(value.role);
                    if height > 0. {
                        out.push(Unit::with_pictures(height, pictures));
                    }
                    if spacing.office
                        && !spacing.flow_text
                        && value.role == TableRole::Options
                        && !(text_options_before_figure && row_index + 1 == value.rows.len())
                    {
                        out.push(Unit::space(spacing.after_pt * PT_MM));
                    }
                }
                if let Some(content) = &value.caption {
                    let height = reader_lines(
                        content,
                        value.columns_mm.iter().sum(),
                        spec.caption_font_pt,
                        metrics,
                        conservative,
                        spacing.office,
                    )?
                    .iter()
                    .sum::<f64>()
                        + 1.;
                    if out.len() > table_start {
                        out.last_mut().unwrap().height += height;
                    } else {
                        out.push(Unit::body(height, false));
                    }
                }
                if value.uses_figure_rows()
                    && !spacing.office
                    && !(width < body_width && figure_sequence_after(next, spacing).is_some())
                {
                    out.push(Unit::space(spacing.figure_after));
                }
            }
        }
        if let Some(question) = question {
            if let Some(from) = keep_from.take() {
                // Only the first printable fragment of the follower is bound.
                // Keep its outside margins and all subsequent rows intact.
                if let Some(offset) = out[start..].iter().position(|u| !u.space && !u.page_break) {
                    let end = start + offset;
                    if let Some([_, joined, _]) = unbroken_units(&out[from..=end])
                        && joined.height <= spec.usable_height_mm() - SAFE_BOTTOM {
                        out.splice(from..=end, [joined]);
                    }
                }
            }
            let opening = index == 0 && matches!(block, Block::Paragraph { .. })
                && crate::box_contract::opening_prompt_keeps_with_next(next, question.keep_short_intro, 0);
            if opening {
                keep_from = out.iter().position(|u| !u.space);
            } else if crate::box_contract::precedes_atomic_band(next) {
                // The first short-question paragraph has break-after:auto in
                // the PDF stylesheet. Word also emits keepNext for equations.
                let keep = match block {
                    Block::Paragraph { .. } | Block::Caption { .. } =>
                        spacing.office || index != 0 || question.kind == crate::QuestionKind::Solution,
                    Block::Formula { .. } => spacing.office,
                    _ => false,
                };
                if keep { keep_from = out.iter().rposition(|u| !u.space && !u.page_break); }
            }
        }
        index += 1;
    }
    coalesce_keep_next(&mut out, spec.usable_height_mm() - SAFE_BOTTOM);
    Some(out)
}

pub(crate) fn coalesce_keep_next(units: &mut Vec<Unit>, limit: f64) {
    let mut i = 0;
    while i < units.len() {
        if units[i].space || units[i].page_break || !units[i].keep_next {
            i += 1;
            continue;
        }
        let mut end = None;
        let mut j = i + 1;
        while j < units.len() {
            if units[j].page_break {
                break;
            }
            if units[j].space {
                j += 1;
                continue;
            }
            end = Some(j);
            if !units[j].keep_next {
                break;
            }
            j += 1;
        }
        if let Some(end_idx) = end
            && let Some([_, joined, _]) = unbroken_units(&units[i..=end_idx])
            && joined.height <= limit
        {
            units.splice(i..=end_idx, [joined]);
        }
        i += 1;
    }
}

fn append_working_lines(units: &mut Vec<Unit>, question: &ExportQuestion, inline_teacher: bool, line_height: f64) {
    // Working lines can start a new page independently of the last reading unit.
    units.extend((0..question.working_line_count(inline_teacher)).map(|_| Unit::body(question.working_line_height(line_height), false)));
}

#[allow(clippy::too_many_arguments)]
fn group(
    questions: &[ExportQuestion],
    first: usize,
    compact: bool,
    scale: f64,
    inline_teacher: bool,
    metrics: &(impl PrintMetrics + ?Sized),
    conservative: bool,
    spec: &PrintLayoutSpec,
) -> Option<Vec<Unit>> {
    let body_width = spec.body_width_mm();
    let spacing = Spacing::new(compact);
    let mut units = vec![];
    for (offset, question) in questions.iter().enumerate() {
        if question.starts_new_page() {
            units.push(Unit::page_break());
        }
        let body_start = units.len();
        if question.section_heading.is_none() {
            units.push(Unit::space(spacing.leading_pt * PT_MM));
        }
        let body = question.numbered_body_blocks(first + offset + 1);
        let reading = blocks_with_cell_leading_and_spec(
            crate::model::split_working_tail(&body).0,
            body_width,
            spacing,
            scale,
            metrics,
            conservative,
            0.,
            spec,
            Some(question),
        )?;
        units.extend(fitted_print_body(reading, spec, word_question_row_tail(crate::model::split_working_tail(&body).0, spacing.office)));
        if question.section_heading.is_some() {
            let body = units.split_off(body_start);
            units.extend(with_section_heading(question, body, spec, metrics)?);
        }
        append_working_lines(&mut units, question, inline_teacher, spec.answer_line_height_mm);
        if inline_teacher {
            if let Some(answer) = question.answer.as_ref().filter(|answer| answer.reviewed) {
                let ans_red = answer.spacing_reduction.max(if compact { 20 } else { 0 });
                let ans_spacing = Spacing::reduced(ans_red, spacing.office);
                units.extend(blocks_with_cell_leading_and_spec(
                    &answer.blocks,
                    body_width,
                    ans_spacing,
                    1.,
                    metrics,
                    conservative,
                    0.,
                    spec,
                    None,
                )?);
            }
        }
    }
    Some(units)
}

fn scale_figures(blocks: &mut [Block], scale: f64) {
    for block in blocks {
        match block {
            Block::Figure { value } => {
                value.width_mm *= scale;
                value.height_mm *= scale;
            }
            Block::Table { value } => {
                for cell in value.rows.iter_mut().flatten() {
                    scale_figures(&mut cell.content, scale);
                }
            }
            _ => {}
        }
    }
}

/// Shared conservative selection followed by restoration for the actual output
/// reader. `office` is true for Word, false for the native PDF/CSS renderer.
pub fn fit_print_pages_for_output(
    document: &mut ExportDocument,
    metrics: &impl PrintMetrics,
    office: bool,
) -> Value {
    fit_print_pages_for_output_with_progress(document, metrics, office, &mut |_| {})
}

pub struct LayoutProgress {
    pub stage: &'static str,
    pub percent: u8,
    pub done: usize,
    pub total: usize,
}

pub(crate) fn layout_audit(
    document: &ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Value {
    let pass_metrics = PassMetrics::new(metrics);
    page_tail::audit(document, &pass_metrics)
}

pub fn fit_print_pages_for_output_with_progress(
    document: &mut ExportDocument,
    metrics: &impl PrintMetrics,
    office: bool,
    progress: &mut dyn FnMut(LayoutProgress),
) -> Value {
    fit_cancellable(document,metrics,office,progress,&||false)
}

pub(crate) fn fit_cancellable(
    document: &mut ExportDocument,
    metrics: &impl PrintMetrics,
    office: bool,
    progress: &mut dyn FnMut(LayoutProgress),
    cancelled: &dyn Fn()->bool,
) -> Value {
    let pass_metrics = PassMetrics::new(metrics);
    let metrics = &pass_metrics;
    let preexisting = document
        .questions
        .iter()
        .any(|q| q.compact_spacing || q.spacing_reduction > 0 || q.tight_line_spacing || q.extra_leading_pt > 0 || q.extra_working_line_percent > 0);
    crate::calc_alignment::plan(document, metrics, office);
    let original = document.clone();
    let (mut report, reserved) = fit_reporting(document, metrics, progress,cancelled);
    if cancelled(){return Value::Null;}
    if !preexisting {
        report["on_figure_answer_adaptation"] =
            page_tail::adapt_on_figure_answers(document, metrics, office);
        progress(LayoutProgress {
            stage: "恢复无效压缩",
            percent: 95,
            done: 0,
            total: 0,
        });
        report["unused_tightening_restoration"] =
            page_tail::restore_after_joint(document, &original, metrics, office, &reserved);
        report["shared_group_pagination"] = page_tail::keep_shared_groups(document, metrics, office);
        progress(LayoutProgress { stage: "检查输出页尾", percent: 96, done: 0, total: 0 });
        report["output_tail_recovery"] =
            page_tail::recover_output_tail(document, &original, metrics, office);
        progress(LayoutProgress {
            stage: "均衡页面题图",
            percent: 97,
            done: 0,
            total: 0,
        });
        report["page_picture_balance"] =
            page_tail::balance_tail(document, &original, metrics, office);
    }
    if preexisting {
        report["shared_group_pagination"] = page_tail::keep_shared_groups(document, metrics, office);
    }
    progress(LayoutProgress { stage: "复核解答题正文", percent: 99, done: 0, total: 0 });
    report["solution_text_preference"] = figure_choices::relax_solutions(document, metrics, office);
    if !preexisting {
        report["inline_short_single_figures"] =
            page_tail::place_inline_short_single_figures(document, metrics, office);
    }
    // Side-figure resizing in restoration, tail recovery, picture balancing, or
    // solution relaxation can narrow or widen prose columns; re-plan calc-step
    // anchors, terminal choice slots and short intros before final tail passes.
    crate::calc_alignment::plan(document, metrics, office);
    crate::answer_alignment::plan(document, metrics);
    crate::solution_intro::plan(document, metrics);
    if !preexisting {
        report["conditional_fill_pairs"] = page_tail::recover_conditional_fill_pairs(document, metrics, office);
        report["blank_tail_recovery"] = page_tail::recover_blank_tail_page(document, metrics, office);
        report["orphan_tail_recovery"] = page_tail::recover_orphan_tail(document, metrics, office);
        report["page_spacing_expansion"] = page_tail::expand_output_tail(document, metrics, office);
        report["blank_tail_boundary_guard"] = page_tail::guard_blank_tail_boundary(document, metrics, office);
        report["answer_section_recovery"] = page_tail::recover_answer_sections(document, metrics, office);
    }
    page_tail::mark_fitting_bodies(document, metrics, office);
    progress(LayoutProgress {
        stage: "排版完成",
        percent: 100,
        done: document.questions.len(),
        total: document.questions.len(),
    });
    report
}

pub fn fit_print_pages(document: &mut ExportDocument, metrics: &impl PrintMetrics) -> Value {
    let pass_metrics = PassMetrics::new(metrics);
    fit_reporting(document, &pass_metrics, &mut |_| {},&||false).0
}

fn fit_reporting(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    progress: &mut dyn FnMut(LayoutProgress),
    cancelled: &dyn Fn()->bool,
) -> (Value, Vec<(usize, usize)>) {
    let body_font_pt = document.layout_spec.body_font_pt;
    let mut report = json!({
        "adjustments": [],
        "unknown_groups": 0,
        "uncertain_groups": 0,
        "estimated_geometry": true
    });
    report["font_geometry"] = json!({
        "body_natural_pt": metrics.text_height_pt("国Ag", body_font_pt),
        "body_with_baseline_pt": metrics.text_height_with_baseline_pt("国Ag", body_font_pt)
    });
    if document
        .questions
        .iter()
        .any(|question| question.compact_spacing || question.spacing_reduction > 0 || question.tight_line_spacing)
    {
        crate::solution_intro::plan(document, metrics);
        return (report, Vec::new());
    }
    let automatic = document
        .questions
        .iter()
        .enumerate()
        .filter_map(|(i, q)| (q.tail_policy == crate::TailPolicy::AutoFigures).then_some(i))
        .collect();
    let original_choices = document.clone();
    progress(LayoutProgress {
        stage: "比较图文布局",
        percent: 0,
        done: 0,
        total: 0,
    });
    if let Some(selection) = figure_choices::select_with_progress(
        document,
        metrics,
        &mut |done, total| {
            progress(LayoutProgress {
                stage: "比较图文布局",
                percent: (done * 35 / total.max(1)) as u8,
                done,
                total,
            });
        },
    ) {
        report["figure_layout"] = selection;
    }
    if !document.figure_choices_done {
        crate::short_flow::arrange(document, metrics);
    }
    if cancelled(){return (Value::Null,vec![]);}
    let free_automatic = page_tail::resizable_owners(&original_choices);
    let whole = page_tail::arrange_with_progress(
        document,
        metrics,
        &automatic,
        false,
        false,
        Some(&free_automatic),
        &mut |done, total| {
            progress(LayoutProgress {
                stage: "检查图片分页",
                percent: 35 + (done * 20 / total.max(1)) as u8,
                done,
                total,
            });
        },
    );
    report["whole_page_tail"] = whole.report;
    let mut reselections = vec![];
    if cancelled(){return (Value::Null,vec![]);}
    for failed in whole.exhausted {
        progress(LayoutProgress {
            stage: "复核页尾排版方案",
            percent: 55,
            done: 0,
            total: 0,
        });
        let mut diagnostic = Value::Null;
        if let Some((alternative, selection, tail)) = page_tail::reselect(
            &original_choices,
            document,
            metrics,
            &automatic,
            &mut diagnostic,
            failed,
        ) {
            let prior = report["whole_page_tail"].take();
            *document = alternative;
            report["figure_layout"] = selection;
            report["whole_page_tail"] = tail;
            if crate::layout_engine::detailed_report() { report["whole_page_tail"]["prior_page_tail"] = prior; }
        }
        reselections.push(diagnostic);
    }
    if crate::layout_engine::detailed_report() && let Some(first) = reselections.first() {
        report["whole_page_tail"]["layout_reselection_attempt"] = first.clone();
    }
    report["whole_page_tail"]["layout_reselection_attempts"] = reselections.into();
    progress(LayoutProgress { stage: "检查解答题分页", percent: 58, done: 0, total: 0 });
    if cancelled(){return (Value::Null,vec![]);}
    report["individual_solution_recovery"] = figure_choices::recover_solutions(document, metrics);
    if cancelled(){return (Value::Null,vec![]);}
    report["additional_page_tail"] = page_tail::arrange_with_progress(
        document,
        metrics,
        &automatic,
        true,
        false,
        None,
        &mut |done, total| {
            progress(LayoutProgress {
                stage: "检查正文分页",
                percent: 60 + (done * 15 / total.max(1)) as u8,
                done,
                total,
            });
        },
    ).report;
    if cancelled(){return (Value::Null,vec![]);}
    report["single_reader_page_tail"] = page_tail::arrange_with_progress(
        document,
        metrics,
        &automatic,
        false,
        true,
        None,
        &mut |done, total| {
            progress(LayoutProgress {
                stage: "复核页尾空间",
                percent: 75 + (done * 8 / total.max(1)) as u8,
                done,
                total,
            });
        },
    ).report;
    if cancelled(){return (Value::Null,vec![]);}
    report["combined_page_tail"] = page_tail::combine_with_progress(
        document,
        metrics,
        &automatic,
        &mut |done, total| {
            progress(LayoutProgress {
                stage: "组合检查页尾空间",
                percent: 83 + (done * 10 / total.max(1)) as u8,
                done,
                total,
            });
        },
    );
    if cancelled(){return (Value::Null,vec![]);}
    let joint = page_tail::joint_reselect(
        document,
        metrics,
        &free_automatic,
        &original_choices,
        &mut |done, total| {
            progress(LayoutProgress {
                stage: "联合调整页面题图",
                percent: 93 + (done / total.max(1)) as u8,
                done,
                total,
            });
        },
    );
    if cancelled(){return (Value::Null,vec![]);}
    report["joint_page_tail"] = joint.report;
    if crate::layout_engine::detailed_report() {
        report["page_tail_trace"] = report["whole_page_tail"]["trace"].clone();
    }
    progress(LayoutProgress { stage: "对齐作答区", percent: 94, done: 0, total: 0 });
    crate::answer_alignment::plan(document, metrics);
    crate::solution_intro::plan(document, metrics);
    report["short_question_flows"] = document
        .short_flows
        .iter()
        .map(|f| json!({"first_question": f.first + 1, "last_question": f.first + f.count}))
        .collect::<Vec<_>>()
        .into();
    (report, joint.reserved)
}

#[cfg(test)]
mod radical_fraction_tests {
    use super::*;

    struct FixedMathMetrics;
    impl PrintMetrics for FixedMathMetrics {
        fn text_width_pt(&self, text: &str, font_pt: f64) -> Option<f64> {
            Some(text.chars().count() as f64 * font_pt * 0.5)
        }
        fn text_height_pt(&self, _: &str, font_pt: f64) -> Option<f64> { Some(font_pt) }
        fn math_size_pt(&self, _: &export_tree::Node, font_pt: f64) -> Option<(f64, f64)> {
            Some((font_pt * 2.0, font_pt * 2.19))
        }
        fn office_math_size_pt(&self, _: &export_tree::Node, font_pt: f64) -> Option<(f64, f64)> {
            Some((font_pt * 2.0, font_pt * 2.19))
        }
        fn image_size_px(&self, _: &str) -> Option<(f64, f64)> { None }
    }

    #[test]
    fn simple_radical_fraction_scales_with_auto_line_spacing_while_compound_script_fraction_keeps_floor() {
        let rad_frac = crate::parse_mathml("<math><msqrt><mfrac><mn>9</mn><mn>20</mn></mfrac></msqrt></math>").unwrap();
        let script_frac = crate::parse_mathml("<math><mfrac><msup><mi>a</mi><mn>2</mn></msup><msup><mi>b</mi><mn>2</mn></msup></mfrac></math>").unwrap();
        assert!(contains_simple_radical_fraction(&rad_frac));
        assert!(!contains_compound_fraction(&rad_frac));
        assert!(!contains_simple_radical_fraction(&script_frac));
        assert!(contains_compound_fraction(&script_frac));

        let rf_lines = reader_lines_with_spacing(
            &[Inline::Formula { value: rad_frac }],
            175.0,
            10.5,
            &FixedMathMetrics,
            false,
            true,
            1.2,
        )
        .unwrap();
        let sf_lines = reader_lines_with_spacing(
            &[Inline::Formula { value: script_frac }],
            175.0,
            10.5,
            &FixedMathMetrics,
            false,
            true,
            1.2,
        )
        .unwrap();
        assert!(
            (rf_lines[0] - 10.5 * 2.19 * 1.2 * PT_MM).abs() < 1e-4,
            "Simple √(frac) must scale by 1.2x: got {}",
            rf_lines[0]
        );
        assert!(
            (sf_lines[0] - 10.5 * 1.9 * 1.2 * PT_MM).abs() < 1e-4,
            "Compound script-fraction must stay on 1.9*spacing floor: got {}",
            sf_lines[0]
        );
    }
}
