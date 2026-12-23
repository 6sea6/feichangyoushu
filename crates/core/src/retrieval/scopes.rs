//! Single source of truth for question & draft subquestion scope extraction.
//! Shared by quality gates, profile/edge preview, geometry evidence, curriculum, and candidates.
use crate::export_tree;
use regex::Regex;
use serde_json::Value;
use std::{collections::BTreeSet, sync::LazyLock};

/// Extract the authoritative HTML (or plain_text fallback) of a question across all pages.
pub(crate) fn source_html(q: &Value) -> String {
    let from_pages = q["pages"]
        .as_array()
        .filter(|a| !a.is_empty())
        .map(|a| {
            a.iter()
                .filter_map(|p| p["html"].as_str())
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .filter(|s| !s.trim().is_empty());
    if let Some(html) = from_pages {
        return html;
    }
    let stem = q["stem_html"].as_str().unwrap_or("");
    if !stem.trim().is_empty() {
        return stem.to_owned();
    }
    q["plain_text"].as_str().unwrap_or("").to_owned()
}

/// Extract ordered subquestion labels with byte spans `(scope, start, end)` from HTML.
/// Filters worked examples, declarative procedure steps, figure references (`图①②`),
/// choice option labels (`A.(1)`), candidate conclusion lists (`填序号：①②`), and formula operands.
pub(crate) fn labels(html: &str) -> Vec<(String, usize, usize)> {
    let plain = super::quality::render(&export_tree::parse(html), true);
    static EXERCISE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:仿照|模仿|尝试|应用|练习|请完成)[^。；\n]{0,80}[：:]").unwrap()
    });
    static AFTER_STEPS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:根据|按照|由)上述").unwrap());
    let mut start = if ["示例", "阅读理解", "阅读材料", "解法示范"]
        .iter()
        .any(|s| plain.contains(s))
    {
        EXERCISE
            .find_iter(&plain)
            .last()
            .map(|m| m.end())
            .unwrap_or(0)
    } else {
        0
    };
    if ["过程如下", "步骤如下"]
        .iter()
        .any(|s| plain[start..].contains(s))
    {
        if let Some(m) = AFTER_STEPS.find(&plain[start..]) {
            start += m.start();
        } else if plain[start..].contains("步骤如下") {
            let raw = labels_plain(&plain[start..]);
            let has_declarative_step = raw.iter().enumerate().any(|(i, (_, _, end))| {
                let next = raw
                    .get(i + 1)
                    .map(|m| m.1)
                    .unwrap_or(plain[start..].len());
                let seg = &plain[start + *end..start + next];
                !seg.contains('_')
                    && !seg.contains('＿')
                    && !seg.contains('?')
                    && !seg.contains('？')
                    && !["求值", "求解", "求证:", "求证：", "计算", "请写出", "请证明"]
                        .iter()
                        .any(|k| seg.contains(k))
            });
            if has_declarative_step {
                return vec![];
            }
        }
    }
    labels_plain(&plain[start..])
        .into_iter()
        .map(|(label, s, e)| (label, start + s, start + e))
        .collect()
}

/// Extract subquestion labels with byte offsets from already-masked prose text.
pub(crate) fn labels_plain(plain: &str) -> Vec<(String, usize, usize)> {
    static MARK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[（(]\s*([1-9][0-9]?)\s*[）)]|[①②③④⑤⑥⑦⑧⑨⑩]").unwrap()
    });
    static FIG_REF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"图(?:(?:[（(][1-9][0-9]?[)）]|[①②③④⑤⑥⑦⑧⑨⑩])[、和与或至到\-—～]?)*$")
            .unwrap()
    });
    static CHOICE_LIST_CUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"填序号|选填|选择正确的|下列[^。\n]{0,12}(?:结论|说法|命题)|正确的结论|其中正确的")
            .unwrap()
    });
    let mut out = vec![];
    let mut parent = String::new();
    let mut parent_start = 0usize;
    let mut seen = BTreeSet::new();
    for c in MARK.captures_iter(plain) {
        let m = c.get(0).unwrap();
        let before_raw = &plain[..m.start()];
        let after_raw = &plain[m.end()..];
        let same_line_before = before_raw.rsplit('\n').next().unwrap_or("").trim_end();
        if before_raw.ends_with(|ch: char| ch.is_ascii_alphanumeric()) {
            continue;
        }
        // Backward references like `由(1)`, `根据(1)`, `图(1)`, `式(1)` stay on the same line
        // and never cross a newline or colon (`分解因式：\n(1)`, `如图：\n(1)` start subquestions).
        if !same_line_before.ends_with(['：', ':']) {
            if ["由", "根据", "利用", "结合", "第", "问", "见", "结论", "上述"]
                .iter()
                .any(|s| same_line_before.ends_with(s))
            {
                continue;
            }
            if same_line_before.ends_with('式')
                && ![
                    "因式", "各式", "分式", "整式", "根式", "公式", "等式", "不等式", "代数式",
                    "多项式", "单项式",
                ]
                .iter()
                .any(|noun| same_line_before.ends_with(noun))
            {
                continue;
            }
            if FIG_REF.is_match(same_line_before) {
                continue;
            }
        }
        if ["问", "的结论", "所得", "所示"]
            .iter()
            .any(|s| after_raw.trim_start().starts_with(s))
        {
            continue;
        }
        if c.get(1).is_none()
            && after_raw.split('\n').next().unwrap_or("").trim().is_empty()
        {
            continue;
        }
        let label = if let Some(n) = c.get(1) {
            let line_prefix = before_raw.rsplit('\n').next().unwrap_or("").trim_end();
            let opt_prefix = line_prefix.trim_end_matches(['.', '．', '、', ':', '：', ' ']);
            let is_option_item = line_prefix != opt_prefix
                && opt_prefix.ends_with(|ch: char| ('A'..='H').contains(&ch))
                && {
                    let before = opt_prefix[..opt_prefix.len() - 1].trim_end();
                    before.is_empty() || before.ends_with([')', '）', ';', '；'])
                };
            if line_prefix.ends_with([')', '）'])
                || is_option_item
                || after_raw.split('\n').next().unwrap_or("").trim().is_empty()
            {
                continue;
            }
            parent = format!("第（{}）问", n.as_str());
            parent_start = m.end();
            parent.clone()
        } else if !parent.is_empty() {
            if CHOICE_LIST_CUE.is_match(&plain[parent_start..m.start()]) {
                continue;
            }
            format!("{parent}·{}", &c[0])
        } else {
            continue;
        };
        if seen.insert(label.clone()) {
            out.push((label, m.start(), m.end()));
        }
    }
    out
}

/// Leaf subquestion scopes (parents that have `·①` children are replaced by their leaves).
pub(crate) fn leaves(found: &[(String, usize, usize)]) -> BTreeSet<String> {
    found
        .iter()
        .filter(|(s, _, _)| !found.iter().any(|(other, _, _)| other.starts_with(&format!("{s}·"))))
        .map(|(s, _, _)| s.clone())
        .collect()
}

/// All valid scopes (both top-level `第（N）问` and nested `第（N）问·①`), defaulting to `["整题"]`.
pub(crate) fn all_scopes(q: &Value) -> Vec<String> {
    let found = labels(&source_html(q));
    if found.is_empty() {
        vec!["整题".into()]
    } else {
        found.into_iter().map(|(s, _, _)| s).collect()
    }
}

/// Top-level scopes (`第（N）问`), defaulting to `["整题"]`.
pub(crate) fn top_level_scopes(q: &Value) -> Vec<String> {
    let found: Vec<String> = labels(&source_html(q))
        .into_iter()
        .map(|(s, _, _)| s)
        .filter(|s| !s.contains('·'))
        .collect();
    if found.is_empty() {
        vec!["整题".into()]
    } else {
        found
    }
}

/// Whether `parent` scope covers `scope` (`整题` covers everything; `第（1）问` covers `第（1）问·①`).
pub(crate) fn scope_covers(parent: &str, scope: &str) -> bool {
    parent == "整题"
        || parent == scope
        || scope
            .strip_prefix(parent)
            .is_some_and(|s| s.starts_with('·'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unified_scopes_handle_formula_operands_fig_refs_options_and_nested_leaves() {
        let q = json!({"stem_html":"旧题面","pages":[
            {"html":"<p>f(1) 和 <math><mn>(1)</mn></math>。</p><p>（1）说明图①②的理由。</p>"},
            {"html":"根据（1）的结论，完成以下要求。<p>（2）①求值；②证明。</p>"}
        ]});
        assert_eq!(top_level_scopes(&q), ["第（1）问", "第（2）问"]);
        assert_eq!(
            all_scopes(&q),
            ["第（1）问", "第（2）问", "第（2）问·①", "第（2）问·②"]
        );
        assert_eq!(
            leaves(&labels(&source_html(&q))),
            BTreeSet::from(["第（1）问".into(), "第（2）问·①".into(), "第（2）问·②".into()])
        );
        assert_eq!(
            all_scopes(&json!({"stem_html":"<p>下列图形是轴对称的是（ ）</p><p>A.（1）（2）</p>"})),
            ["整题"]
        );
        assert_eq!(
            all_scopes(&json!({"stem_html":"<p>（1）下列结论：①a=b；②c=d，选填正确序号。</p>"})),
            ["第（1）问"]
        );
        // Colons, newlines, and compound math nouns (`分解因式`, `如图：`) must NOT swallow 第（1）问.
        assert_eq!(
            all_scopes(&json!({
                "stem_html": "<p>分解因式：</p><div class=\"subitems\"><div class=\"math-item\">(1) x^2-1；</div><div class=\"math-item\">(2) a^2-4；</div></div>"
            })),
            ["第（1）问", "第（2）问"]
        );
        assert_eq!(
            all_scopes(&json!({
                "stem_html": "<p>如图：</p><p>（1）求证AB=CD；</p><p>（2）求∠A。</p>"
            })),
            ["第（1）问", "第（2）问"]
        );
        assert_eq!(
            all_scopes(&json!({
                "stem_html": "<p>计算下列各式：(1) 2a+3a；(2) 5b-b。</p>"
            })),
            ["第（1）问", "第（2）问"]
        );
        // True inline formula reference `式（1）` and figure reference `图（1）` stay filtered.
        assert_eq!(
            all_scopes(&json!({
                "stem_html": "<p>将式（1）代入图（1）中所示关系求值。</p>"
            })),
            ["整题"]
        );
    }
}
