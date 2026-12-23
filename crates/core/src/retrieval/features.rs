//! Deterministic Math-AST, stopword-filtered lexical, 6-volume curriculum hierarchy,
//! and bounded 5-view similarity features for retrieval & local pre-classification.
use crate::export_tree::{self, Node, Tree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{LazyLock, OnceLock},
};

/// Persisted in rebuildable projection table `question_features`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct QuestionFeatures {
    pub ast_motifs: BTreeMap<String, f64>,
    pub stem_tokens: BTreeMap<String, f64>,
    pub max_degree: u8,
    pub var_count: u8,
    pub has_figure: bool,
    pub part_count: u8,
}

/// High-frequency Chinese discourse / boilerplate bigrams that inflate BM25 across unrelated questions.
fn is_boilerplate_bigram(tok: &str) -> bool {
    matches!(
        tok,
        "所以" | "因此" | "因为" | "可得" | "由此" | "可知" | "如图" | "所示" | "故选" | "应选"
            | "选择" | "答案" | "题意" | "根据" | "利用" | "于是" | "从而" | "综上" | "所述"
            | "并且" | "而且" | "那么" | "其中" | "下列" | "下面" | "的是" | "一个" | "这个"
            | "那个" | "两个" | "可以" | "就是" | "不是" | "或者" | "以及" | "如果" | "时候"
            | "已知" | "求证" | "证明" | "解得" | "原式" | "整理" | "如图所示" | "符合"
            | "题意得" | "由题" | "即可" | "分别" | "如图所" | "下列各" | "正确的" | "错误的"
            | "说法" | "正确" | "错误" | "选项" | "本题" | "题目" | "问题" | "解答" | "过程"
            | "如下" | "如图在" | "如图已" | "在中" | "的是若"
    )
}

/// Extract stopword-filtered Chinese bigrams + domain math keywords (never raw numbers or option letters).
pub(crate) fn clean_tokens(s: &str) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    let mut prior: Option<char> = None;
    for c in s.chars() {
        if ('\u{3400}'..='\u{9fff}').contains(&c) {
            if let Some(p) = prior {
                let bg = format!("{p}{c}");
                if !is_boilerplate_bigram(&bg) {
                    *out.entry(bg).or_insert(0.0) += 1.0;
                }
            }
            prior = Some(c);
        } else {
            prior = None;
        }
    }
    // Preserve short meaningful mathematical tokens that carry high discriminative signal.
    for word in s.split(|c: char| !c.is_ascii_alphabetic()) {
        if matches!(
            word,
            "SSS" | "SAS" | "ASA" | "AAS" | "HL" | "Rt" | "sin" | "cos" | "tan" | "cot"
        ) {
            *out.entry(format!("#{word}")).or_insert(0.0) += 1.0;
        }
    }
    out
}

fn contains_lowercase_var(node: &Node) -> bool {
    if node.tag == "mi" {
        let t = node.text();
        let t = t.trim();
        let upright = node.attr("mathvariant") == Some("normal")
            && matches!(
                t,
                "sin" | "cos" | "tan" | "cot" | "lg" | "ln" | "log" | "min" | "max" | "Rt"
                    | "cm" | "mm" | "km" | "dm" | "kg" | "m" | "s" | "h"
            );
        if !upright && t.len() == 1 && t.bytes().all(|b| b.is_ascii_lowercase()) {
            return true;
        }
    }
    node.children.iter().any(|ch| match ch {
        Tree::Element(e) => contains_lowercase_var(e),
        Tree::Text(_) => false,
    })
}

fn contains_tag(node: &Node, tag: &str) -> bool {
    node.tag == tag
        || node
            .children
            .iter()
            .any(|ch| matches!(ch, Tree::Element(e) if contains_tag(e, tag)))
}

fn node_text_compact(node: &Node) -> String {
    super::quality::render(node, false)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn walk_ast(
    node: &Node,
    motifs: &mut BTreeMap<String, f64>,
    vars: &mut BTreeSet<char>,
    max_degree: &mut u8,
    has_figure: &mut bool,
    in_math: bool,
) {
    let tag = node.tag.as_str();
    if export_tree::SKIP_TAGS.contains(&tag) {
        return;
    }
    if matches!(tag, "img" | "svg") {
        *has_figure = true;
        return;
    }
    let math = in_math || tag == "math";
    let elems: Vec<&Node> = node.children.iter().filter_map(Tree::element).collect();
    match tag {
        "mi" if math => {
            let t = node.text();
            let t = t.trim();
            let is_unit_or_fn = node.attr("mathvariant") == Some("normal")
                || matches!(
                    t,
                    "sin" | "cos" | "tan" | "cot" | "lg" | "ln" | "log" | "min" | "max" | "Rt"
                        | "cm" | "mm" | "km" | "dm" | "kg" | "m" | "s" | "h"
                );
            if !is_unit_or_fn {
                for ch in t.chars() {
                    if ch.is_ascii_lowercase() {
                        vars.insert(ch);
                    }
                }
            }
        }
        "mfrac" if elems.len() == 2 => {
            *motifs.entry("#frac".into()).or_insert(0.0) += 1.0;
            if contains_lowercase_var(elems[1]) {
                *motifs.entry("#frac_var_denom".into()).or_insert(0.0) += 1.0;
            }
            if contains_tag(elems[1], "msqrt") || contains_tag(elems[1], "mroot") {
                *motifs.entry("#radical_denom".into()).or_insert(0.0) += 1.0;
            }
        }
        "msqrt" | "mroot" => {
            *motifs.entry("#radical_expr".into()).or_insert(0.0) += 1.0;
            if contains_lowercase_var(node) {
                *motifs.entry("#radical_var".into()).or_insert(0.0) += 1.0;
            }
            if contains_tag(node, "msup") {
                *motifs.entry("#radical_sq".into()).or_insert(0.0) += 1.0;
            }
        }
        "msup" if elems.len() == 2 => {
            let exp_txt = node_text_compact(elems[1]).replace('−', "-");
            let base_txt = node_text_compact(elems[0]);
            if let Ok(deg) = exp_txt.parse::<i32>() {
                if deg >= 0 {
                    *max_degree = (*max_degree).max(deg.min(6) as u8);
                }
                match deg {
                    0 => *motifs.entry("#exp_zero".into()).or_insert(0.0) += 1.0,
                    2 => *motifs.entry("#pow2".into()).or_insert(0.0) += 1.0,
                    3 => *motifs.entry("#pow3".into()).or_insert(0.0) += 1.0,
                    d if d >= 4 => *motifs.entry("#pow4p".into()).or_insert(0.0) += 1.0,
                    d if d < 0 => *motifs.entry("#exp_neg".into()).or_insert(0.0) += 1.0,
                    _ => {}
                }
                if base_txt == "10" {
                    *motifs.entry("#sci_notation".into()).or_insert(0.0) += 1.0;
                }
            } else if contains_lowercase_var(elems[1]) {
                *motifs.entry("#exp_var".into()).or_insert(0.0) += 1.0;
            }
            if contains_tag(elems[0], "msup") {
                *motifs.entry("#exp_law".into()).or_insert(0.0) += 1.0;
            }
            if contains_tag(elems[0], "msqrt") && exp_txt == "2" {
                *motifs.entry("#radical_sq".into()).or_insert(0.0) += 1.0;
            }
            if base_txt.ends_with(')') && exp_txt == "2" {
                *motifs.entry("#sqbin".into()).or_insert(0.0) += 1.0;
            }
        }
        "mtable" if math => {
            let txt = node_text_compact(node);
            if txt.contains('<') || txt.contains('>') || txt.contains('≤') || txt.contains('≥') {
                *motifs.entry("#ineq_system".into()).or_insert(0.0) += 1.0;
            } else if txt.contains('=') {
                *motifs.entry("#eq_system".into()).or_insert(0.0) += 1.0;
            }
        }
        _ => {
            if node.has_class("fraction") && elems.len() == 2 {
                *motifs.entry("#frac".into()).or_insert(0.0) += 1.0;
                let den = node_text_compact(elems[1]);
                if den.chars().any(|c| c.is_ascii_lowercase()) {
                    *motifs.entry("#frac_var_denom".into()).or_insert(0.0) += 1.0;
                }
                if den.contains('√') {
                    *motifs.entry("#radical_denom".into()).or_insert(0.0) += 1.0;
                }
            }
        }
    }
    for ch in &node.children {
        if let Tree::Element(e) = ch {
            walk_ast(e, motifs, vars, max_degree, has_figure, math);
        }
    }
}

/// Extract normalized Math-AST + structural motifs from HTML (combining MathML DOM & normalized text).
pub(crate) fn extract_math_motifs(html: &str) -> (BTreeMap<String, f64>, u8, u8, bool) {
    let mut motifs = BTreeMap::new();
    let mut vars = BTreeSet::new();
    let mut max_degree = 0u8;
    let mut has_figure = false;

    let tree = export_tree::parse(html);
    walk_ast(&tree, &mut motifs, &mut vars, &mut max_degree, &mut has_figure, false);

    let sem = super::quality::semantic_text(html);
    let norm: String = sem
        .replace('−', "-")
        .replace('－', "-")
        .replace('＝', "=")
        .replace('＋', "+")
        .replace('×', "*")
        .replace('÷', "/")
        .replace('⟂', "⊥")
        .replace('≅', "≌")
        .replace("leqslant", "≤")
        .replace('⩽', "≤")
        .replace('⩾', "≥");
    let compact: String = norm.chars().filter(|c| !c.is_whitespace()).collect();

    // Normalized symbolic & textual math motifs (complements MathML DOM for inline text math).
    static DIFF_SQ: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:[a-z0-9)]+(?:\^\(2\)|²))-(?:[a-z0-9(]+(?:\^\(2\)|²)|\d+)").unwrap()
    });
    static PERF_SQ: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\([^()]{2,20}[+\-][^()]{1,20}\)(?:\^\(2\)|²)|(?:\^\(2\)|²)[+\-]2[a-z]").unwrap()
    });
    static QUAD_TRI: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[a-z](?:\^\(2\)|²)[+\-]\d*[a-z][+\-]\d+").unwrap()
    });
    static SCI_NOT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\d(?:\.\d+)?\*10\^\(?-?\d+\)?|科学记数法").unwrap()
    });
    static FUNC_LIN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"y=[+\-]?(?:k|a|\d+(?:/\d+)?)x|一次函数|正比例函数").unwrap()
    });
    static FUNC_INV: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"y=\([^)]*\)/\(x\)|y=[k\d]/x|反比例函数").unwrap()
    });
    static FUNC_QUAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"y=[+\-]?(?:a|\d*)x(?:\^\(2\)|²)|二次函数|抛物线").unwrap()
    });
    static COORD_PAIR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[（(][+\-]?\d+(?:\.\d+)?[,，][+\-]?\d+(?:\.\d+)?[）)]").unwrap()
    });
    static ABS_VAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\|[^|]{1,24}\||绝对值").unwrap()
    });

    for (tag, pat) in [
        ("#pow2", "^(2)"),
        ("#pow2", "²"),
        ("#pow3", "^(3)"),
        ("#pow3", "³"),
        ("#pow4p", "^(4)"),
        ("#radical_expr", "√"),
        ("#frac", ")/("),
        ("#poly_mul_binom", ")("),
        ("#sqbin", ")^(2)"),
        ("#sqbin", ")²"),
        ("#geom_tri", "△"),
        ("#geom_angle", "∠"),
        ("#geom_perp", "⊥"),
        ("#geom_para", "∥"),
        ("#geom_cong", "≌"),
        ("#geom_sim", "∽"),
        ("#geom_circle", "⊙"),
        ("#ang30", "30°"),
        ("#ang45", "45°"),
        ("#ang60", "60°"),
        ("#ang90", "90°"),
        ("#ang120", "120°"),
        ("#ang135", "135°"),
        ("#ang150", "150°"),
    ] {
        let count = compact.matches(pat).count();
        if count > 0 {
            let entry = motifs.entry(tag.into()).or_insert(0.0);
            *entry = (*entry).max(count as f64);
        }
    }

    if compact.contains("^(2)") || compact.contains('²') {
        max_degree = max_degree.max(2);
    }
    if compact.contains("^(3)") || compact.contains('³') {
        max_degree = max_degree.max(3);
    }

    if DIFF_SQ.is_match(&compact) {
        *motifs.entry("#poly_diff_sq".into()).or_insert(0.0) += 1.0;
    }
    if PERF_SQ.is_match(&compact) {
        *motifs.entry("#poly_perf_sq".into()).or_insert(0.0) += 1.0;
    }
    if QUAD_TRI.is_match(&compact) {
        *motifs.entry("#poly_quad_tri".into()).or_insert(0.0) += 1.0;
    }
    if SCI_NOT.is_match(&compact) {
        *motifs.entry("#sci_notation".into()).or_insert(0.0) += 1.0;
    }
    if FUNC_LIN.is_match(&compact) {
        *motifs.entry("#func_linear".into()).or_insert(0.0) += 1.0;
    }
    if FUNC_INV.is_match(&compact) {
        *motifs.entry("#func_inverse".into()).or_insert(0.0) += 1.0;
    }
    if FUNC_QUAD.is_match(&compact) {
        *motifs.entry("#func_quad".into()).or_insert(0.0) += 1.0;
    }
    if COORD_PAIR.is_match(&compact) {
        *motifs.entry("#coord_pair".into()).or_insert(0.0) += 1.0;
    }
    if ABS_VAL.is_match(&compact) {
        *motifs.entry("#abs_val".into()).or_insert(0.0) += 1.0;
    }

    // Check inline variable denominator `/(...x...)` if not already caught by MathML `<mfrac>`.
    if !motifs.contains_key("#frac_var_denom") && compact.contains(")/(") {
        if compact.split(")/(").skip(1).any(|den| {
            den.split(')')
                .next()
                .unwrap_or("")
                .chars()
                .any(|c| c.is_ascii_lowercase())
        }) {
            *motifs.entry("#frac_var_denom".into()).or_insert(0.0) += 1.0;
        }
    }
    if compact.contains('=') {
        if motifs.contains_key("#frac_var_denom") || compact.contains("分式方程") {
            *motifs.entry("#rational_eq".into()).or_insert(0.0) += 1.0;
        } else if max_degree >= 2 && compact.contains("方程") {
            *motifs.entry("#eq_quadratic".into()).or_insert(0.0) += 1.0;
        } else if compact.contains("方程") {
            *motifs.entry("#eq_linear".into()).or_insert(0.0) += 1.0;
        }
    }
    if compact.contains('<')
        || compact.contains('>')
        || compact.contains('≤')
        || compact.contains('≥')
        || compact.contains("不等式")
    {
        *motifs.entry("#ineq".into()).or_insert(0.0) += 1.0;
    }
    if compact.contains("因式分解") || compact.contains("分解因式") {
        *motifs.entry("#task_factor".into()).or_insert(0.0) += 1.0;
    }
    if compact.contains("增根") || compact.contains("无解") {
        *motifs.entry("#rational_param".into()).or_insert(0.0) += 1.0;
    }
    if compact.contains("有意义") || compact.contains("取值范围") || compact.contains("值为0") || compact.contains("值为零") {
        *motifs.entry("#task_domain".into()).or_insert(0.0) += 1.0;
    }
    if compact.contains("方差") || compact.contains("标准差") || compact.contains("离差") {
        *motifs.entry("#stat_variance".into()).or_insert(0.0) += 1.0;
    }
    if compact.contains("平均数") || compact.contains("中位数") || compact.contains("众数") || compact.contains("四分位数") {
        *motifs.entry("#stat_central".into()).or_insert(0.0) += 1.0;
    }
    if compact.contains("概率") || compact.contains("随机事件") || compact.contains("树状图") || compact.contains("频率估计") {
        *motifs.entry("#stat_prob".into()).or_insert(0.0) += 1.0;
    }
    if compact.contains("尺规作图") || compact.contains("保留作图痕迹") {
        *motifs.entry("#task_construct".into()).or_insert(0.0) += 1.0;
    }

    for word in norm.split(|c: char| !c.is_ascii_alphabetic()) {
        match word {
            "SSS" | "SAS" | "ASA" | "AAS" | "HL" => {
                *motifs.entry(format!("#crit_{word}")).or_insert(0.0) += 1.0;
            }
            "Rt" => *motifs.entry("#geom_rt".into()).or_insert(0.0) += 1.0,
            "sin" | "cos" | "tan" => {
                *motifs.entry(format!("#trig_{word}")).or_insert(0.0) += 1.0;
            }
            _ => {}
        }
    }

    (motifs, max_degree, vars.len().min(255) as u8, has_figure)
}

/// Build `QuestionFeatures` for a question JSON record.
pub(crate) fn extract_question_features(q: &serde_json::Value) -> QuestionFeatures {
    let html = super::scopes::source_html(q);
    let (ast_motifs, max_degree, var_count, has_figure) = extract_math_motifs(&html);
    let stem_sem = super::quality::semantic_text(&html);
    let stem_tokens = clean_tokens(&stem_sem);
    let part_count = super::scopes::leaves(&super::scopes::labels(&html))
        .len()
        .max(1)
        .min(255) as u8;
    QuestionFeatures {
        ast_motifs,
        stem_tokens,
        max_degree,
        var_count,
        has_figure,
        part_count,
    }
}

/// 6-volume curriculum hierarchy index built once from `curriculum::seed()`.
pub(crate) struct CurriculumIndex {
    pub volume_rank: HashMap<String, u8>,
    pub kind_by_id: HashMap<String, String>,
    pub ancestors: HashMap<String, Vec<String>>,
    pub chapter_of: HashMap<String, String>,
    pub section_of: HashMap<String, String>,
}

pub(crate) fn volume_ordinal(vol: &str) -> u8 {
    match vol {
        "7a" => 1,
        "7b" => 2,
        "8a" => 3,
        "8b" => 4,
        "9a" => 5,
        "9b" => 6,
        _ => 0,
    }
}

pub(crate) fn curriculum_index() -> &'static CurriculumIndex {
    static IDX: OnceLock<CurriculumIndex> = OnceLock::new();
    IDX.get_or_init(|| {
        let seed = crate::curriculum::seed();
        let by_id: HashMap<&str, &crate::curriculum::Node> =
            seed.iter().map(|n| (n.id.as_str(), n)).collect();
        let mut volume_rank = HashMap::new();
        let mut kind_by_id = HashMap::new();
        let mut ancestors = HashMap::new();
        let mut chapter_of = HashMap::new();
        let mut section_of = HashMap::new();

        for node in seed {
            let vrank = node.volume.as_deref().map(volume_ordinal).unwrap_or(0);
            volume_rank.insert(node.id.clone(), vrank);
            kind_by_id.insert(node.id.clone(), node.kind.clone());

            let mut chain = Vec::new();
            let mut cur = Some(node);
            while let Some(n) = cur {
                if matches!(n.kind.as_str(), "edition" | "volume") {
                    break;
                }
                chain.push(n.id.clone());
                if n.kind == "chapter" || n.kind == "integrated_practice" {
                    chapter_of.entry(node.id.clone()).or_insert_with(|| n.id.clone());
                }
                if matches!(n.kind.as_str(), "section" | "integrated_practice") {
                    section_of.entry(node.id.clone()).or_insert_with(|| n.id.clone());
                }
                cur = n.parent_id.as_deref().and_then(|pid| by_id.get(pid).copied());
            }
            ancestors.insert(node.id.clone(), chain);
        }

        CurriculumIndex {
            volume_rank,
            kind_by_id,
            ancestors,
            chapter_of,
            section_of,
        }
    })
}

impl CurriculumIndex {
    /// True if `candidate` is strictly finer than or adds cross-topic nodes alongside `coarse`,
    /// where every `coarse` node is preserved as itself or as an ancestor of a node in `candidate`.
    pub(crate) fn refines(&self, candidate: &[String], coarse: &[String]) -> bool {
        if candidate.is_empty() || coarse.is_empty() {
            return false;
        }
        let all_covered = coarse.iter().all(|c| {
            candidate.iter().any(|f| {
                self.ancestors
                    .get(f)
                    .is_some_and(|chain| chain.iter().any(|anc| anc == c))
            })
        });
        if !all_covered {
            return false;
        }
        let cset: BTreeSet<&str> = coarse.iter().map(String::as_str).collect();
        let fset: BTreeSet<&str> = candidate.iter().map(String::as_str).collect();
        fset != cset
    }

    /// Hierarchical curriculum similarity in `[0.0, 1.0]`:
    /// exact leaf/section/subsection = 1.0, shared section/subsection ancestor = 0.65, shared chapter = 0.25.
    pub(crate) fn similarity(&self, a: &[String], b: &[String]) -> f64 {
        if a.is_empty() || b.is_empty() {
            return 0.0;
        }
        let mut best: f64 = 0.0;
        for na in a {
            let Some(ca) = self.ancestors.get(na) else { continue; };
            for nb in b {
                if na == nb {
                    let kind = self.kind_by_id.get(na).map(String::as_str).unwrap_or("");
                    best = best.max(if kind == "chapter" { 0.35 } else { 1.0 });
                    continue;
                }
                let Some(cb) = self.ancestors.get(nb) else { continue; };
                // Direct ancestor/descendant (e.g. section 15.3 vs subsection 15.3.2)
                if ca.iter().any(|x| x == nb) || cb.iter().any(|x| x == na) {
                    let shared_kind = if ca.iter().any(|x| x == nb) {
                        self.kind_by_id.get(nb).map(String::as_str).unwrap_or("")
                    } else {
                        self.kind_by_id.get(na).map(String::as_str).unwrap_or("")
                    };
                    best = best.max(if shared_kind == "chapter" { 0.30 } else { 0.75 });
                    continue;
                }
                if self.section_of.get(na).is_some()
                    && self.section_of.get(na) == self.section_of.get(nb)
                {
                    best = best.max(0.65);
                } else if self.chapter_of.get(na).is_some()
                    && self.chapter_of.get(na) == self.chapter_of.get(nb)
                {
                    best = best.max(0.25);
                }
            }
        }
        best
    }

    /// Max volume rank across a question's curriculum nodes (`1=7a .. 6=9b`).
    pub(crate) fn max_volume(&self, nodes: &[String]) -> Option<u8> {
        nodes
            .iter()
            .filter_map(|id| self.volume_rank.get(id).copied())
            .filter(|&r| r > 0)
            .max()
    }

    /// True if recommending `target` for `source` leaps forward to a strictly higher textbook volume
    /// (e.g., `8a -> 8b`, `7b -> 8a`, `8b -> 9a`).
    pub(crate) fn forward_grade_violation(&self, source_nodes: &[String], target_nodes: &[String]) -> bool {
        match (self.max_volume(source_nodes), self.max_volume(target_nodes)) {
            (Some(s), Some(t)) => t > s,
            _ => false,
        }
    }
}

/// Whether two domains can match (`mixed` bridges `geometry`, `algebra`, and `statistics`).
pub(crate) fn domains_compatible(a: &str, b: &str) -> bool {
    a == b || a == "mixed" || b == "mixed"
}

/// Canonical goal normalization unifying V1, V2, V3, and geometry_evidence goal names.
pub(crate) fn canonical_goal(g: &str) -> &str {
    super::models::normalize_goal(g)
}

/// Effective curriculum nodes for a part: part-scoped override if present, else question-level nodes.
pub(crate) fn effective_curriculum_nodes<'a>(
    part: &'a super::Part,
    profile: &'a super::Profile,
) -> &'a [String] {
    if !part.part_curriculum_nodes.is_empty() {
        &part.part_curriculum_nodes
    } else {
        &profile.curriculum_nodes
    }
}

/// Whether a goal represents pure conceptual / definitional / T-F recognition rather than procedural solving.
pub(crate) fn is_concept_goal(g: &str) -> bool {
    matches!(
        canonical_goal(g),
        "definition" | "recall_properties" | "recognize" | "judge_true_false"
    )
}

/// Normalized goal compatibility in `[0.0, 1.0]` enforcing concept/domain/proof firewalls.
pub(crate) fn goal_similarity(a: &str, b: &str) -> f64 {
    let ca = canonical_goal(a);
    let cb = canonical_goal(b);
    if ca == "unknown" || cb == "unknown" {
        return 0.0;
    }
    if ca == cb {
        return 1.0;
    }
    if matches!(
        (ca, cb),
        ("recognize", "judge_true_false") | ("judge_true_false", "recognize")
    ) {
        return 0.90;
    }
    if matches!(
        (ca, cb),
        ("definition", "recall_properties") | ("recall_properties", "definition")
    ) {
        return 0.85;
    }
    if is_concept_goal(ca) || is_concept_goal(cb) {
        return 0.0;
    }
    if matches!((ca, cb), ("min_path", "extremum") | ("extremum", "min_path")) {
        return 0.80;
    }
    if matches!(ca, "prove" | "construct" | "domain" | "factor")
        || matches!(cb, "prove" | "construct" | "domain" | "factor")
    {
        return 0.0;
    }
    let quant = |g: &str| {
        matches!(
            g,
            "calculate"
                | "solve"
                | "length"
                | "area"
                | "perimeter"
                | "angle"
                | "coordinate"
                | "parameter"
                | "model"
                | "extremum"
                | "min_path"
        )
    };
    if quant(ca) && quant(cb) {
        0.45
    } else {
        0.0
    }
}

/// IDF-weighted L2-normalized cosine similarity in `[0.0, 1.0]` between two sparse bags.
pub(crate) fn weighted_cosine(
    a: &BTreeMap<String, f64>,
    b: &BTreeMap<String, f64>,
    idf_map: &HashMap<String, f64>,
) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0;
    let mut na = 0.0;
    let mut nb = 0.0;
    for (k, &va) in a {
        let w = idf_map.get(k).copied().unwrap_or(1.0);
        let wa = (1.0 + va.ln().max(0.0)) * w;
        na += wa * wa;
        if let Some(&vb) = b.get(k) {
            let wb = (1.0 + vb.ln().max(0.0)) * w;
            dot += wa * wb;
        }
    }
    if dot <= 0.0 {
        return 0.0;
    }
    for (k, &vb) in b {
        let w = idf_map.get(k).copied().unwrap_or(1.0);
        let wb = (1.0 + vb.ln().max(0.0)) * w;
        nb += wb * wb;
    }
    let denom = (na * nb).sqrt();
    if denom <= f64::EPSILON {
        0.0
    } else {
        (dot / denom).clamp(0.0, 1.0)
    }
}

/// Jaccard similarity in `[0.0, 1.0]` between two string sets.
pub(crate) fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    if inter == 0.0 {
        return 0.0;
    }
    let union = (a.len() + b.len()) as f64 - inter;
    (inter / union).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_ast_distinguishes_rational_radical_factor_and_system_structures() {
        let (rat, _, _, _) = extract_math_motifs(
            "<p>解方程 <math><mfrac><mn>1</mn><mrow><mi>x</mi><mo>−</mo><mn>1</mn></mrow></mfrac><mo>=</mo><mn>2</mn></math></p>",
        );
        assert!(rat.contains_key("#frac_var_denom"));
        assert!(rat.contains_key("#rational_eq"));

        let (num_frac, _, _, _) = extract_math_motifs(
            "<p>计算 <math><mfrac><mn>1</mn><mn>2</mn></mfrac><mo>+</mo><mfrac><mn>1</mn><mn>3</mn></mfrac></math></p>",
        );
        assert!(num_frac.contains_key("#frac"));
        assert!(!num_frac.contains_key("#frac_var_denom"));

        let (rad, _, _, _) = extract_math_motifs(
            "<p>化简 <math><mfrac><mn>1</mn><msqrt><mn>2</mn></msqrt></mfrac><mo>+</mo><msqrt><msup><mi>x</mi><mn>2</mn></msup></msqrt></math></p>",
        );
        assert!(rad.contains_key("#radical_denom"));
        assert!(rad.contains_key("#radical_var"));
        assert!(rad.contains_key("#radical_sq"));

        let (sys, _, _, _) = extract_math_motifs(
            "<p>解方程组 <math><mrow><mo>{</mo><mtable><mtr><mtd><mi>x</mi><mo>+</mo><mi>y</mi><mo>=</mo><mn>3</mn></mtd></mtr></mtable></mrow></math></p>",
        );
        assert!(sys.contains_key("#eq_system"));
    }

    #[test]
    fn curriculum_hierarchy_scores_siblings_refinements_and_forward_grades() {
        let idx = curriculum_index();
        // Exact match = 1.0
        assert!((idx.similarity(&["pep:8a:15.3".into()], &["pep:8a:15.3".into()]) - 1.0).abs() < 1e-9);
        // Same chapter = 0.25
        assert!((idx.similarity(&["pep:8a:15.1".into()], &["pep:8a:15.3".into()]) - 0.25).abs() < 1e-9);
        // Subsection refines parent section
        assert!(idx.refines(&["pep:8a:15.3.1".into()], &["pep:8a:15.3".into()]));
        assert!(!idx.refines(&["pep:8a:14.2".into()], &["pep:8a:15.3".into()]));
        // Forward grade check across all 6 volumes
        assert!(idx.forward_grade_violation(&["pep:8a:15.3".into()], &["pep:8b:20.1".into()]));
        assert!(!idx.forward_grade_violation(&["pep:8b:20.1".into()], &["pep:8a:15.3".into()]));
        assert!(idx.forward_grade_violation(&["pep:7b:ch7".into()], &["pep:9a:ch25".into()]));
    }

    #[test]
    fn stopwords_removed_and_goal_firewall_enforced() {
        let toks = clean_tokens("如图所示，因为已知条件，所以可得选B。勾股定理求斜边长");
        assert!(!toks.contains_key("如图"));
        assert!(!toks.contains_key("所以"));
        assert!(!toks.contains_key("可得"));
        assert!(toks.contains_key("勾股"));
        assert_eq!(goal_similarity("definition", "calculate"), 0.0);
        assert_eq!(goal_similarity("domain", "calculate"), 0.0);
        assert_eq!(goal_similarity("find_length", "length"), 1.0);
        assert!(goal_similarity("judge_true_false", "recognize") >= 0.85);
        assert_eq!(goal_similarity("factor_identity", "factor"), 1.0);
        assert!(domains_compatible("mixed", "geometry"));
        assert!(domains_compatible("mixed", "algebra"));
        assert!(!domains_compatible("geometry", "algebra"));
    }
}
