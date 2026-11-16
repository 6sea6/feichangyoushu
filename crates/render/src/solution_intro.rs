//! Protect a measured one-line solution heading without binding a long stem.
use crate::{Block, ExportDocument, Inline, QuestionKind, TableRole};
use math_bank_core::print_rules::PrintMetrics;

/// Explicit bracketed stage labels are headings at any point in a solution.
/// No particular label, question identity or source filename is recognized.
pub(crate) fn section_heading(content:&[Inline])->bool {
    let mut text=String::new();
    for item in content {match item {
        Inline::Text{text:t,..}|Inline::StyledText{text:t,..}=>text.push_str(t),
        _=>return false,
    }}
    let text=text.trim();
    text.strip_prefix('【').and_then(|t|t.strip_suffix('】')).is_some_and(|t|
        !t.trim().is_empty() && t.chars().count()<=24 && !t.contains(['【','】','\n','\r']))
}

fn subquestion(content: &[Inline]) -> bool {
    let mut prefix = String::new();
    for item in content {
        match item {
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => {
                prefix.extend(text.chars().take(16 - prefix.chars().count().min(16)));
                if prefix.chars().count() >= 16 {
                    break;
                }
            }
            _ => break,
        }
    }
    let prefix = prefix.trim_start();
    if prefix.starts_with(['①', '②', '③', '④', '⑤', '⑥', '⑦', '⑧', '⑨', '⑩']) {
        return true;
    }
    let Some(rest) = prefix
        .strip_prefix('(')
        .or_else(|| prefix.strip_prefix('（'))
    else {
        return false;
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    (1..=3).contains(&digits) && rest[digits..].starts_with([')', '）'])
}

fn eligible(body: &[Block], width: f64, metrics: &(impl PrintMetrics + ?Sized)) -> bool {
    match body {
        [
            Block::Paragraph { content },
            Block::Paragraph { content: next },
            ..,
        ] => subquestion(next) && crate::page_fit::single_line(content, width, metrics),
        [Block::Table { value }, ..]
            if value.role == TableRole::Layout && value.rows.len() == 1 =>
        {
            value.rows[0].first().is_some_and(|cell| {
                cell.column_span == 1
                    && cell.row_span == 1
                    && value
                        .columns_mm
                        .first()
                        .is_some_and(|width| eligible(&cell.content, *width, metrics))
            })
        }
        _ => false,
    }
}

pub(crate) fn plan(document: &mut ExportDocument, metrics: &(impl PrintMetrics + ?Sized)) {
    let body_width = document.layout_spec.body_width_mm();
    for (i, q) in document.questions.iter_mut().enumerate() {
        q.keep_short_intro = q.kind == QuestionKind::Solution
            && eligible(&q.numbered_body_blocks(i + 1), body_width, metrics);
    }
}
