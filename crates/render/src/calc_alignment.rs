//! Vertical equals-sign (`=`) alignment for consecutive `Block::CalcStep` lines.
//!
//! Within each solution container (main body, appendix, or side-panel table cell),
//! measures the exact rendered horizontal offset to the anchor expression's target
//! top-level `=` and applies that offset uniformly across the immediately following
//! `=`-leading `CalcStep` chain. Falls back cleanly to the default `2em` indent
//! whenever no valid anchor exists, the prefix exceeds `35%` of column width, or
//! any continuation line would wrap onto additional lines in either Word or PDF.

use crate::{
    Block, ExportDocument, Inline, Math, MathTokenKind, PrintLayoutSpec, TextScript, TextStyle,
    box_contract::measured_cell_horizontal_inset_mm,
    page_fit::reader_lines_with_spacing,
};
use math_bank_core::print_rules::{PT_MM, PrintMetrics};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

const MAX_ANCHOR_RATIO: f64 = 0.35;
const WRAP_SAFETY_MARGIN_MM: f64 = 1.0;
/// Infix relational `=` carries `5/18 em` left spacing (half of `10/18 em`
/// total operator spacing in `print_fonts.rs` and MathML `thickmathspace`),
/// whereas a leading `=` at the start of a `CalcStep` `<math>` has `0` left pad.
const INFIX_EQ_LEFT_EM: f64 = 5.0 / 18.0;

pub(crate) fn plan(
    document: &mut ExportDocument,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) {
    let spec = document.layout_spec.clone();
    let body_width = spec.body_width_mm();
    for q in &mut document.questions {
        if let Some(answer) = q.answer.as_mut() {
            plan_blocks(&mut answer.blocks, body_width, &spec, metrics, office);
        }
    }
    if !document.answer_appendix.is_empty() {
        plan_blocks(&mut document.answer_appendix, body_width, &spec, metrics, office);
    }
}

pub(crate) fn plan_blocks(
    blocks: &mut [Block],
    col_width_mm: f64,
    spec: &PrintLayoutSpec,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) {
    // First clear stale indents on this slice and recurse into nested containers.
    for block in blocks.iter_mut() {
        match block {
            Block::CalcStep { indent_mm, .. } => *indent_mm = None,
            Block::FlowBox { content, .. } => {
                plan_blocks(content, col_width_mm, spec, metrics, office);
            }
            Block::Table { value } => {
                let inset = measured_cell_horizontal_inset_mm(value, office);
                let col_widths = value.columns_mm.clone();
                for row in &mut value.rows {
                    let mut col = 0usize;
                    for cell in row.iter_mut() {
                        let span = usize::from(cell.column_span.max(1));
                        let cell_w: f64 = col_widths
                            .get(col..col.saturating_add(span).min(col_widths.len()))
                            .map(|s| s.iter().sum())
                            .unwrap_or(col_width_mm);
                        col = col.saturating_add(span);
                        plan_blocks(
                            &mut cell.content,
                            (cell_w - inset).max(10.0),
                            spec,
                            metrics,
                            office,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    let font_pt = spec.body_font_pt;
    let d0_mm = (2.0 * font_pt * PT_MM).min((col_width_mm - 10.0).max(0.0));

    let mut i = 0usize;
    let mut anchor_idx: Option<usize> = None;
    while i < blocks.len() {
        match &blocks[i] {
            Block::Paragraph { content } => {
                anchor_idx = has_visible_inline(content).then_some(i);
                i += 1;
            }
            Block::CalcStep { .. } => {
                let chain_start = i;
                while i < blocks.len() {
                    if let Block::CalcStep { content, .. } = &blocks[i]
                        && starts_with_equals(content)
                    {
                        i += 1;
                    } else {
                        break;
                    }
                }
                let chain_end = i;
                if chain_end == chain_start {
                    // Non-`=` CalcStep (e.g. `≈`): keep fallback `2em` and break anchor chain.
                    anchor_idx = None;
                    i += 1;
                    continue;
                }
                if let Some(a_idx) = anchor_idx.filter(|&a| a + 1 == chain_start)
                    && let Block::Paragraph { content: anchor } = &blocks[a_idx]
                    && let Some(d_mm) = compute_anchor_indent_mm(anchor, col_width_mm, spec, metrics, office)
                    && chain_fits_indent(&blocks[chain_start..chain_end], d_mm, d0_mm, col_width_mm, spec, metrics)
                {
                    let rounded = (d_mm * 100.0).round() / 100.0;
                    for b in &mut blocks[chain_start..chain_end] {
                        if let Block::CalcStep { indent_mm, .. } = b {
                            *indent_mm = Some(rounded);
                        }
                    }
                }
                anchor_idx = None;
            }
            _ => {
                anchor_idx = None;
                i += 1;
            }
        }
    }
}

fn has_visible_inline(inlines: &[Inline]) -> bool {
    inlines.iter().any(|inline| match inline {
        Inline::Text { text, .. } | Inline::StyledText { text, .. } => !text.trim().is_empty(),
        Inline::Break => false,
        Inline::Blank { .. } | Inline::AnswerSlot { .. } | Inline::Formula { .. } => true,
    })
}

fn starts_with_equals(inlines: &[Inline]) -> bool {
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => {
                let trimmed = text.trim_start();
                if trimmed.is_empty() {
                    continue;
                }
                return trimmed.starts_with('=') && !trimmed.starts_with("==");
            }
            Inline::Formula { value } => return math_starts_with_equals(value),
            Inline::Break => continue,
            _ => return false,
        }
    }
    false
}

fn math_starts_with_equals(math: &Math) -> bool {
    match math {
        Math::Row { children } => children
            .iter()
            .find(|c| !is_empty_math_space(c))
            .is_some_and(math_starts_with_equals),
        Math::Token { text, role, .. } => {
            *role == MathTokenKind::Operator && text.trim() == "="
        }
        _ => false,
    }
}

fn is_empty_math_space(math: &Math) -> bool {
    match math {
        Math::Space { .. } => true,
        Math::Token { text, .. } => text.trim().is_empty(),
        Math::Row { children } => children.iter().all(is_empty_math_space),
        _ => false,
    }
}

#[derive(Clone, Debug)]
enum EqInner {
    TextByte(usize),
    MathLeading,
    MathInfix(Vec<Math>),
}

#[derive(Clone, Debug)]
struct EqHit {
    clause_idx: usize,
    clause_prefix_prose: String,
    inline_idx: usize,
    inner: EqInner,
}

fn flatten_math_row(math: &Math, out: &mut Vec<Math>) {
    match math {
        Math::Row { children } => {
            for c in children {
                flatten_math_row(c, out);
            }
        }
        other => out.push(other.clone()),
    }
}

fn strip_leading_solution_intro(s: &str) -> &str {
    let mut t = s.trim_start();
    for intro in ["解：", "解:", "证明：", "证明:", "作法：", "作法:", "理由：", "理由:", "答：", "答:"] {
        if let Some(rest) = t.strip_prefix(intro) {
            t = rest.trim_start();
            break;
        }
    }
    if let Some(rest) = t.strip_prefix('（').or_else(|| t.strip_prefix('(')) {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if (1..=3).contains(&digits) {
            let after = rest[digits..].trim_start();
            if let Some(r2) = after.strip_prefix('）').or_else(|| after.strip_prefix(')')) {
                t = r2.trim_start();
            }
        }
    }
    if let Some(first) = t.chars().next()
        && ('①'..='⑳').contains(&first)
    {
        t = t[first.len_utf8()..].trim_start();
    }
    for intro in ["解：", "解:", "证明：", "证明:", "理由：", "理由:"] {
        if let Some(rest) = t.strip_prefix(intro) {
            t = rest.trim_start();
            break;
        }
    }
    t
}

fn is_strong_condition_clause(clause_prefix: &str, clause_full: &str) -> bool {
    let lead = strip_leading_solution_intro(clause_prefix);
    (lead.starts_with('当') && clause_full.contains('时'))
        || (lead.starts_with('若') && clause_full.contains('时'))
}

fn is_soft_condition_clause(clause_prefix: &str) -> bool {
    let lead = strip_leading_solution_intro(clause_prefix);
    lead.starts_with('当')
        || lead.starts_with('若')
        || lead.starts_with('令')
        || lead.starts_with('设')
        || lead.starts_with("已知")
}

fn find_target_equals(anchor: &[Inline]) -> Option<EqHit> {
    if anchor.iter().any(|i| matches!(i, Inline::Break)) {
        return None;
    }
    let mut hits: Vec<EqHit> = Vec::new();
    let mut clause_fulls: Vec<String> = vec![String::new()];
    let mut clause_idx = 0usize;
    let mut paren_depth = 0usize;

    for (idx, inline) in anchor.iter().enumerate() {
        match inline {
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => {
                for (byte_i, ch) in text.char_indices() {
                    match ch {
                        '(' | '（' | '[' | '【' | '{' => {
                            paren_depth += 1;
                            clause_fulls[clause_idx].push(ch);
                        }
                        ')' | '）' | ']' | '】' | '}' => {
                            paren_depth = paren_depth.saturating_sub(1);
                            clause_fulls[clause_idx].push(ch);
                        }
                        ',' | '，' | ';' | '；' if paren_depth == 0 => {
                            clause_idx += 1;
                            clause_fulls.push(String::new());
                        }
                        '=' if paren_depth == 0 => {
                            let prev = text[..byte_i].chars().next_back();
                            let next = text[byte_i + 1..].chars().next();
                            if !matches!(prev, Some('=' | '!' | '<' | '>' | '≈' | '≠' | '≤' | '≥'))
                                && !matches!(next, Some('='))
                            {
                                hits.push(EqHit {
                                    clause_idx,
                                    clause_prefix_prose: clause_fulls[clause_idx].clone(),
                                    inline_idx: idx,
                                    inner: EqInner::TextByte(byte_i),
                                });
                            }
                            clause_fulls[clause_idx].push(ch);
                        }
                        _ => clause_fulls[clause_idx].push(ch),
                    }
                }
            }
            Inline::Formula { value } => {
                let mut flat = Vec::new();
                flatten_math_row(value, &mut flat);
                let mut m_paren = paren_depth;
                for (ci, child) in flat.iter().enumerate() {
                    if let Math::Token { text, role, .. } = child {
                        let t = text.trim();
                        if *role == MathTokenKind::Operator {
                            if matches!(t, "(" | "[" | "{" | "（") {
                                m_paren += 1;
                                clause_fulls[clause_idx].push_str(t);
                                continue;
                            }
                            if matches!(t, ")" | "]" | "}" | "）") {
                                m_paren = m_paren.saturating_sub(1);
                                clause_fulls[clause_idx].push_str(t);
                                continue;
                            }
                            if m_paren == 0 && matches!(t, "," | "，" | ";" | "；") {
                                clause_idx += 1;
                                clause_fulls.push(String::new());
                                continue;
                            }
                            if m_paren == 0 && t == "=" {
                                let inner = if flat[..ci].iter().all(is_empty_math_space) {
                                    EqInner::MathLeading
                                } else {
                                    EqInner::MathInfix(flat[..ci].to_vec())
                                };
                                hits.push(EqHit {
                                    clause_idx,
                                    clause_prefix_prose: clause_fulls[clause_idx].clone(),
                                    inline_idx: idx,
                                    inner,
                                });
                            }
                        }
                        clause_fulls[clause_idx].push_str(t);
                    }
                }
            }
            _ => {}
        }
    }

    // Keep only the first `=` per clause (chained `原式 = a = b` aligns to its first `=`).
    let mut per_clause: Vec<EqHit> = Vec::new();
    for hit in hits {
        if per_clause.last().is_none_or(|prev| prev.clause_idx != hit.clause_idx) {
            per_clause.push(hit);
        }
    }
    if per_clause.is_empty() {
        return None;
    }
    // Exclude explicit condition clauses (`当...时`, `若...时`).
    let non_strong: Vec<EqHit> = per_clause
        .into_iter()
        .filter(|h| !is_strong_condition_clause(&h.clause_prefix_prose, &clause_fulls[h.clause_idx]))
        .collect();
    if non_strong.is_empty() {
        return None;
    }
    // Prefer the last non-soft-condition clause; if all are soft-condition (e.g. single clause),
    // allow a single non-strong clause only if it isn't a standalone `当`/`若`/`令` clause.
    if let Some(best) = non_strong
        .iter()
        .rev()
        .find(|h| !is_soft_condition_clause(&h.clause_prefix_prose))
    {
        return Some(best.clone());
    }
    None
}

fn measure_math_width_mm(
    math: &Math,
    font_pt: f64,
    office: bool,
    metrics: &(impl PrintMetrics + ?Sized),
) -> Option<f64> {
    let mut hasher = DefaultHasher::new();
    let mathml = math.to_mathml().ok()?;
    mathml.hash(&mut hasher);
    let ast_hash = hasher.finish();
    let mut build = || Some(math_bank_core::export_tree::parse(&mathml));
    let (w_pt, _) = if office {
        metrics.office_inline_math_ast_size_pt(ast_hash, &mut build, font_pt)?
    } else {
        metrics.math_ast_size_pt(ast_hash, &mut build, font_pt)?
    };
    (w_pt.is_finite() && w_pt >= 0.0).then_some(w_pt * PT_MM)
}

fn normalize_text_chunk(raw: &str, seen_non_ws: &mut bool, pending_space: &mut bool) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_whitespace() && ch != '\u{00a0}' && ch != '\u{3000}' {
            if *seen_non_ws {
                *pending_space = true;
            }
        } else {
            if *pending_space {
                out.push(' ');
                *pending_space = false;
            }
            *seen_non_ws = true;
            out.push(ch);
        }
    }
    out
}

fn compute_anchor_indent_mm(
    anchor: &[Inline],
    col_width_mm: f64,
    spec: &PrintLayoutSpec,
    metrics: &(impl PrintMetrics + ?Sized),
    office: bool,
) -> Option<f64> {
    let hit = find_target_equals(anchor)?;
    let font_pt = spec.body_font_pt;
    let mut width_mm = 0.0;
    let mut seen_non_ws = false;
    let mut pending_space = false;

    let measure_run = |chunk: &str, size_pt: f64, bold: bool, italic: bool| -> Option<f64> {
        if chunk.is_empty() {
            return Some(0.0);
        }
        let w = metrics.styled_text_width_pt(chunk, size_pt, bold, italic)?;
        (w.is_finite() && w >= 0.0).then_some(w * PT_MM)
    };

    for inline in &anchor[..hit.inline_idx] {
        match inline {
            Inline::Text { text, style } => {
                let chunk = normalize_text_chunk(text, &mut seen_non_ws, &mut pending_space);
                let size = match style {
                    TextStyle::Subscript | TextStyle::Superscript => font_pt * 0.75,
                    _ => font_pt,
                };
                let italic = matches!(style, TextStyle::Variable);
                width_mm += measure_run(&chunk, size, false, italic)?;
            }
            Inline::StyledText { text, formatting } => {
                let chunk = normalize_text_chunk(text, &mut seen_non_ws, &mut pending_space);
                let base = formatting.size_pt.unwrap_or(font_pt);
                let size = match formatting.script {
                    TextScript::Subscript | TextScript::Superscript => base * 0.75,
                    TextScript::Normal => base,
                };
                width_mm += measure_run(&chunk, size, formatting.bold, formatting.italic)?;
            }
            Inline::Formula { value } => {
                if pending_space {
                    width_mm += measure_run(" ", font_pt, false, false)?;
                    pending_space = false;
                }
                seen_non_ws = true;
                width_mm += measure_math_width_mm(value, font_pt, office, metrics)?;
            }
            Inline::Blank { width_mm: w } | Inline::AnswerSlot { width_mm: w, .. } => {
                if pending_space {
                    width_mm += measure_run(" ", font_pt, false, false)?;
                    pending_space = false;
                }
                seen_non_ws = true;
                width_mm += *w;
            }
            Inline::Break => return None,
        }
    }

    match &hit.inner {
        EqInner::TextByte(byte_pos) => {
            let (raw_prefix, size, bold, italic) = match &anchor[hit.inline_idx] {
                Inline::Text { text, style } => {
                    let sz = match style {
                        TextStyle::Subscript | TextStyle::Superscript => font_pt * 0.75,
                        _ => font_pt,
                    };
                    (&text[..*byte_pos], sz, false, matches!(style, TextStyle::Variable))
                }
                Inline::StyledText { text, formatting } => {
                    let base = formatting.size_pt.unwrap_or(font_pt);
                    let sz = match formatting.script {
                        TextScript::Subscript | TextScript::Superscript => base * 0.75,
                        TextScript::Normal => base,
                    };
                    (&text[..*byte_pos], sz, formatting.bold, formatting.italic)
                }
                _ => return None,
            };
            let chunk = normalize_text_chunk(raw_prefix, &mut seen_non_ws, &mut pending_space);
            width_mm += measure_run(&chunk, size, bold, italic)?;
            if pending_space {
                width_mm += measure_run(" ", size, bold, italic)?;
            }
        }
        EqInner::MathLeading => {
            if pending_space {
                width_mm += measure_run(" ", font_pt, false, false)?;
            }
        }
        EqInner::MathInfix(prefix_children) => {
            if pending_space {
                width_mm += measure_run(" ", font_pt, false, false)?;
            }
            let prefix_math = if prefix_children.len() == 1 {
                prefix_children[0].clone()
            } else {
                Math::Row {
                    children: prefix_children.clone(),
                }
            };
            width_mm += measure_math_width_mm(&prefix_math, font_pt, office, metrics)?;
            // In Office OMML, a leading `=` in <m:oMathPara> has zero left lspace while
            // an infix `=` carries ~5/18 em left space; in CSS/MathML both carry identical lspace.
            if office {
                width_mm += INFIX_EQ_LEFT_EM * font_pt * PT_MM;
            }
        }
    }

    if !width_mm.is_finite() || width_mm < 0.0 || width_mm > col_width_mm * MAX_ANCHOR_RATIO {
        return None;
    }
    Some(width_mm)
}

struct InlineAdapter<'a, M: PrintMetrics + ?Sized>(&'a M);

impl<M: PrintMetrics + ?Sized> PrintMetrics for InlineAdapter<'_, M> {
    fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> { self.0.text_width_pt(text, font) }
    fn styled_text_width_pt(&self, text: &str, font: f64, bold: bool, italic: bool) -> Option<f64> {
        self.0.styled_text_width_pt(text, font, bold, italic)
    }
    fn char_width_pt(&self, ch: char, font: f64, bold: bool, italic: bool) -> Option<f64> {
        self.0.char_width_pt(ch, font, bold, italic)
    }
    fn text_height_pt(&self, text: &str, font: f64) -> Option<f64> { self.0.text_height_pt(text, font) }
    fn text_height_with_baseline_pt(&self, text: &str, font: f64) -> Option<f64> {
        self.0.text_height_with_baseline_pt(text, font)
    }
    fn char_height_pt(&self, ch: char, font: f64, with_baseline: bool) -> Option<f64> {
        self.0.char_height_pt(ch, font, with_baseline)
    }
    fn math_size_pt(&self, node: &math_bank_core::export_tree::Node, font: f64) -> Option<(f64, f64)> {
        self.0.math_size_pt(node, font)
    }
    fn math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<math_bank_core::export_tree::Node>,
        font: f64,
    ) -> Option<(f64, f64)> {
        self.0.math_ast_size_pt(ast_hash, build_node, font)
    }
    fn office_math_size_pt(&self, node: &math_bank_core::export_tree::Node, font: f64) -> Option<(f64, f64)> {
        self.0.office_inline_math_size_pt(node, font)
    }
    fn office_math_ast_size_pt(
        &self,
        ast_hash: u64,
        build_node: &mut dyn FnMut() -> Option<math_bank_core::export_tree::Node>,
        font: f64,
    ) -> Option<(f64, f64)> {
        self.0.office_inline_math_ast_size_pt(ast_hash, build_node, font)
    }
    fn image_size_px(&self, src: &str) -> Option<(f64, f64)> { self.0.image_size_px(src) }
}

fn chain_fits_indent(
    chain: &[Block],
    d_mm: f64,
    d0_mm: f64,
    col_width_mm: f64,
    spec: &PrintLayoutSpec,
    metrics: &(impl PrintMetrics + ?Sized),
) -> bool {
    let inline_m = InlineAdapter(metrics);
    let avail_d = col_width_mm - d_mm - WRAP_SAFETY_MARGIN_MM;
    let avail_d0 = col_width_mm - d0_mm - WRAP_SAFETY_MARGIN_MM;
    if avail_d <= 15.0 {
        return false;
    }
    for block in chain {
        let Block::CalcStep { content, .. } = block else {
            continue;
        };
        for office in [true, false] {
            let Some(lines_d0) = reader_lines_with_spacing(
                content,
                avail_d0.max(10.0),
                spec.body_font_pt,
                &inline_m,
                false,
                office,
                spec.normal_line_spacing,
            ) else {
                return false;
            };
            let Some(lines_d) = reader_lines_with_spacing(
                content,
                avail_d,
                spec.body_font_pt,
                &inline_m,
                false,
                office,
                spec.normal_line_spacing,
            ) else {
                return false;
            };
            if lines_d.len() > lines_d0.len() {
                return false;
            }
        }
    }
    true
}
