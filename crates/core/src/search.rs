//! Controlled tiered fuzzy search over structured curriculum nodes, Retrieval V3 models,
//! curated math-teaching aliases (absorbing micro-technique teaching phrases), and V3 solution summaries.
use crate::{
    CoreError,
    projection::casefold,
    retrieval::models::{self, Model},
};
use rusqlite::{Connection, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SearchSuggestion {
    pub kind: String,
    pub id: String,
    pub label: String,
    pub display: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_alias: Option<String>,
    pub match_kind: String,
    pub count: i64,
}

#[derive(Clone, Debug)]
pub(crate) struct TermEntryHit {
    pub kind: &'static str,
    pub ref_id: String,
    pub score: i64,
}

#[derive(Clone, Debug)]
pub(crate) struct TermResolution {
    pub raw_term: String,
    pub entry_hits: Vec<TermEntryHit>,
    pub summary_hit: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct SearchPlan {
    pub terms: Vec<TermResolution>,
    pub suggestions: Vec<SearchSuggestion>,
}

/// Curated, pedagogically verified Chinese middle-school math aliases for active Retrieval V3 models.
/// Absorbs micro-technique teaching phrases directly onto their active models so teachers only see
/// clean `[模型]` and `[教材]` facets. Every key MUST exist in active `models::catalogue()`
/// (verified by unit test; zero dead legacy IDs).
const MODEL_ALIAS_TABLE: &[(&str, &[&str])] = &[
    // Numbers, equations & inequalities
    ("rational_number_concepts", &["相反数", "绝对值", "绝对值分类讨论", "数轴"]),
    ("rational_number_ops", &["有理数混合运算", "有理数加减乘除"]),
    ("algebraic_expression_model", &["代数式求值"]),
    ("linear_equation_solve", &["一元一次方程", "解一元一次方程", "一元一次方程含参"]),
    ("linear_equation_application", &["一元一次方程应用题", "方程应用题"]),
    ("real_numbers_roots", &["算术平方根", "平方根", "立方根", "实数运算", "无理数估算"]),
    ("linear_system_solve", &["二元一次方程组", "三元一次方程组", "代入消元", "加减消元"]),
    ("linear_system_application", &["二元一次方程组应用题"]),
    ("linear_inequality_solve", &["不等式", "一元一次不等式组", "解不等式"]),
    ("linear_inequality_application", &["不等式应用题", "方案设计"]),
    // Polynomials, exponents, identities & factorization (replaces dead `polynomial_operations`)
    ("exponent_laws", &["整式乘除", "整式运算", "幂运算", "整数指数幂", "同底数幂运算", "零指数幂", "负整数指数幂"]),
    ("scientific_notation", &["科学记数法", "科学计数法"]),
    ("polynomial_concepts", &["单项式", "多项式", "整式概念"]),
    ("polynomial_add_sub", &["整式加减", "整式化简", "去括号", "合并同类项"]),
    ("polynomial_mul_div", &["整式乘除", "整式乘法", "整式化简", "多项式展开", "多项式除法"]),
    ("polynomial_eval_sub", &["整式化简", "整式化简求值", "化简求值", "整体代入", "整体代入法", "整体思想", "换元法"]),
    ("diff_of_squares_formula", &["平方差", "平方差公式", "乘法公式"]),
    ("perfect_square_formula", &["完全平方", "完全平方式", "配方法", "配方", "配方求最值", "乘法公式"]),
    ("formula_identity_transform", &["知二求二", "整体代入", "对称式变形", "和差积变形", "和积转化", "倒数对", "乘法公式变形", "完全平方变形", "整体求值"]),
    ("formula_mixed_simplify", &["整式化简", "乘法公式化简", "乘法公式混合运算"]),
    ("bracketing_grouping", &["添括号", "添括号分组", "去添括号"]),
    ("area_identity", &["数形结合拼图", "几何背景乘法公式", "面积法验证公式"]),
    ("algebra_parameters", &["不含某项", "待定系数", "待定系数法", "系数比较", "整式定参"]),
    ("factorization", &["分解因式", "因式分解应用"]),
    ("factorization_concepts", &["分解因式", "因式分解定义", "公因式"]),
    ("factorization_common_factor", &["因式分解", "分解因式", "提公因式", "提取公因式"]),
    ("factorization_diff_squares", &["因式分解", "分解因式", "平方差分解"]),
    ("factorization_perfect_square", &["因式分解", "分解因式", "完全平方分解"]),
    ("factorization_multi_step", &["因式分解", "分解因式", "十字相乘", "十字相乘法", "分组分解", "分组分解法"]),
    // Fractions & rational equations (replaces dead `fraction_operations` & `rational_equations`)
    ("fraction_concept_domain", &["分式概念", "分母不为零", "分式取值范围", "分式无意义"]),
    ("fraction_reduce_common", &["约分通分", "分式约分", "分式通分", "约分", "通分", "最简公分母"]),
    ("fraction_mul_div", &["分式乘除", "分式运算"]),
    ("fraction_add_sub_eval", &["分式化简求值", "分式混合运算", "分式化简", "分式运算", "分式求值"]),
    ("rational_equation_solve", &["解分式方程", "分式方程", "分式方程无解", "增根", "去分母验根", "验根", "分式方程验根"]),
    ("rational_equation_application", &["分式方程应用题", "分式方程应用"]),
    // Radicals (replaces dead `radical_operations`)
    ("radical_concept_domain", &["二次根式有意义", "根式有意义", "被开方数非负", "根式取值范围"]),
    ("radical_properties_abs", &["二次根式性质", "双重非负性", "根号平方化绝对值", "根式化简"]),
    ("radical_simplify_rationalize", &["二次根式化简", "根式化简", "分母有理化", "有理化", "共轭有理化"]),
    ("radical_mul_div", &["根式运算", "二次根式运算", "根式乘除"]),
    ("radical_add_sub_mixed", &["二次根式混合运算", "根式运算", "二次根式运算", "二次根式加减", "合并同类二次根式", "同类二次根式", "根式化简求值"]),
    // Functions & quadratics
    ("function_graph", &["函数图像", "函数图像与坐标关系", "函数图象"]),
    ("linear_function_properties", &["一次函数", "一次函数图像", "一次函数性质"]),
    ("linear_function_application", &["一次函数应用题", "分段函数"]),
    ("quadratic_equation_solve", &["一元二次方程", "韦达定理", "判别式", "根与系数关系", "求根公式"]),
    ("quadratic_equation_application", &["一元二次方程应用题"]),
    ("quadratic_function_properties", &["二次函数", "抛物线", "二次函数图像"]),
    ("quadratic_function_application", &["二次函数应用题", "二次函数最值"]),
    ("quadratic_geometry_comprehensive", &["二次函数综合", "二次函数动点"]),
    ("inverse_proportion_function", &["反比例函数图像", "双曲线"]),
    // Geometry — lines, coordinates, triangles, congruence, symmetry, shortest paths
    ("basic_figures_segments", &["线段中点", "立体图形展开"]),
    ("basic_angles_complement", &["余角与补角", "角平分线计算"]),
    ("intersecting_parallel_lines", &["平行线性质", "平行线判定", "平行倒角", "相交线", "猪蹄模型", "铅笔模型"]),
    ("coordinate_plane_basics", &["平面直角坐标系", "象限", "坐标系"]),
    ("coordinate_translation", &["坐标平移", "图形平移", "点的平移"]),
    ("triangle_inequality", &["三角形三边关系", "两边之和大于第三边"]),
    ("angle_chasing", &["三角形内角和", "外角定理", "外角性质", "飞镖模型", "八字模型", "倒角"]),
    ("area_transformation", &["等面积法", "面积法", "同底等高", "割补法", "外接矩形割补求面积", "格点求面积", "网格求面积"]),
    ("compass_construction", &["尺规作图", "基本作图"]),
    ("congruence_correspondence", &["全等三角形性质"]),
    ("congruence_criteria", &["全等条件辨析", "全等判定条件"]),
    ("triangle_congruence", &["全等三角形证明", "三角形全等", "sas", "asa", "aas", "sss", "边角边", "角边角", "角角边", "边边边"]),
    ("hl_congruence", &["hl", "hl全等", "hl判定", "斜边直角边", "直角三角形全等"]),
    ("aas_perpendiculars", &["一线三垂直", "k字型", "k字模型", "一线三垂直模型", "一线三等角"]),
    ("median_extension", &["倍长中线", "倍长中线法", "倍长中线模型"]),
    ("rotation_congruence", &["手拉手", "手拉手模型", "手拉手旋转全等", "共顶点旋转全等"]),
    ("cut_extend_congruence", &["截长补短", "截长补短法", "截长补短模型"]),
    ("midpoint_aas", &["八字全等", "倍长中线平行"]),
    ("angle_bisector_distance", &["角平分线性质"]),
    ("angle_bisector_test", &["角平分线判定"]),
    ("symmetry_concepts", &["轴对称图形", "对称轴"]),
    ("symmetry_construction", &["轴对称作图", "画对称图形"]),
    ("paper_folding_holes", &["剪纸展开", "翻折剪纸"]),
    ("folding_angle", &["翻折求角", "翻折问题", "折叠问题", "折叠求角"]),
    ("coordinate_reflection", &["关于坐标轴对称", "关于x轴对称", "关于y轴对称", "轴对称坐标"]),
    ("perpendicular_bisector", &["中垂线", "中垂线性质", "垂直平分线性质"]),
    ("perpendicular_bisector_test", &["中垂线", "中垂线判定", "垂直平分线判定"]),
    ("isosceles_angles", &["等边对等角"]),
    ("isosceles_cases", &["等腰三角形分类讨论", "等腰分类讨论", "几何分类讨论"]),
    ("isosceles_axis", &["三线合一", "等腰三角形三线合一"]),
    ("isosceles_parallel", &["角平分线加平行出等腰", "平行加角平分线出等腰", "角平分线+平行出等腰"]),
    ("equilateral_properties", &["正三角形", "含30°直角三角形", "含30度直角三角形", "30度直角三角形", "30度角", "30°所对直角边"]),
    ("reflection_shortest", &["将军饮马", "饮马问题", "轴对称最短路径", "最短路", "线段和最值", "最值"]),
    ("double_reflection_shortest", &["将军饮马", "双反射最短路径", "两动点最短路径", "最短路", "线段和最值", "最值"]),
    ("translation_bridge", &["造桥选址", "平移最短路径", "最短路", "线段和最值", "最值"]),
    // Geometry — Pythagoras, quadrilaterals, circles, similarity, trig, statistics
    ("pythagoras_application", &["勾股定理实际应用", "勾股实际应用", "梯子问题"]),
    ("pythagoras_converse", &["勾股定理逆定理", "勾股定理的逆定理"]),
    ("pythagoras_cases", &["勾股分类讨论", "直角边斜边分类"]),
    ("altitude_pythagoras", &["双勾股", "作高用勾股", "作高辅助线"]),
    ("distance_pythagoras", &["两点间距离", "勾股求距离"]),
    ("folding_pythagoras", &["翻折勾股", "翻折问题", "折叠问题", "折叠勾股", "折叠保距", "设元列勾股方程"]),
    ("surface_unfolding", &["蚂蚁爬行", "最短路径", "侧面展开最短路径", "立体展开最短路径", "最值"]),
    ("pythagorean_triples_formula", &["海伦公式", "秦九韶公式", "勾股数"]),
    ("polygon_angles", &["多边形内角和", "多边形外角和"]),
    ("parallelogram_properties", &["平行四边形性质"]),
    ("parallelogram_diagonals", &["平行四边形性质", "平行四边形对角线", "对角线互相平分"]),
    ("parallelogram_test", &["平行四边形判定"]),
    ("parallelogram_coordinates", &["平行四边形坐标"]),
    ("triangle_midline", &["中位线定理", "中位线"]),
    ("midpoint_quadrilateral", &["中点四边形"]),
    ("rectangle_properties", &["斜边中线", "斜边上的中线"]),
    ("rhombus_properties", &["菱形性质", "菱形面积"]),
    ("square_properties", &["正方形性质"]),
    ("central_symmetry_rotation", &["中心对称", "原点对称"]),
    ("circle_chords_angles", &["垂径定理", "圆周角", "圆心角"]),
    ("circle_arc_sector_polygon", &["弧长", "扇形面积", "圆锥侧面积"]),
    ("circle_tangent_relations", &["连半径证切线", "切线", "切线长", "内切圆"]),
    ("similar_triangles_criteria", &["相似三角形判定", "a字形", "八字形"]),
    ("similar_triangles_properties", &["相似三角形性质", "相似比", "位似"]),
    ("trig_ratios_right_triangle", &["三角函数", "锐角三角函数", "解直角三角形"]),
    ("trig_application_survey", &["解直角三角形应用"]),
    ("projection_three_views", &["三视图", "投影"]),
    ("statistical_survey_charts", &["统计图", "抽样调查", "频数分布直方图"]),
    ("data_central_dispersion", &["平均数", "中位数", "众数", "方差", "四分位数"]),
    ("probability_events_calc", &["概率", "树状图", "列表法"]),
];

pub(crate) fn model_aliases(model_id: &str) -> &'static [&'static str] {
    MODEL_ALIAS_TABLE
        .iter()
        .find(|&&(id, _)| id == model_id)
        .map_or(&[], |&(_, aliases)| aliases)
}

/// Verified reciprocal mathematical synonyms for curriculum node titles.
pub(crate) fn curriculum_aliases(title: &str) -> Vec<String> {
    let mut out = Vec::new();
    if title.contains("垂直平分线") {
        out.push("中垂线".to_owned());
    }
    if title.contains("分解因式") {
        out.push("因式分解".to_owned());
    }
    if title.contains("因式分解") {
        out.push("分解因式".to_owned());
    }
    if title.contains("等边三角形") {
        out.push("正三角形".to_owned());
    }
    if title.contains("勾股定理的逆定理") {
        out.push("勾股逆定理".to_owned());
    }
    if title.contains("图象") {
        out.push(title.replace("图象", "图像"));
    }
    if title.contains("x²+(p+q)x+pq") {
        out.push("十字相乘".to_owned());
        out.push("十字相乘法".to_owned());
    }
    out
}

fn is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c)
}

fn is_numeric_code(chars: &[char]) -> bool {
    !chars.is_empty() && chars.iter().all(|c| c.is_ascii_digit() || *c == '.')
}

/// Ordered in-phrase subsequence with a tight span bound so abbreviations like
/// `旋转全等` -> `旋转拼接全等` or `分式化简` -> `分式运算与化简求值` match cleanly
/// without matching unrelated scattered characters or 2-char queries like `分式` in `分解因式`.
fn bounded_subsequence(term: &[char], cand: &[char]) -> bool {
    if term.len() < 3 || cand.len() <= term.len() {
        return false;
    }
    let cjk = term.iter().filter(|&&c| is_cjk(c)).count();
    if cjk < 2 {
        return false;
    }
    let max_skips = if term.len() == 3 { 2 } else { 3 };
    let max_span = term.len() + max_skips;
    for start in 0..cand.len() {
        if cand[start] != term[0] {
            continue;
        }
        let mut ti = 1usize;
        let mut ci = start + 1;
        while ti < term.len() && ci < cand.len() && (ci - start) < max_span {
            if cand[ci] == term[ti] {
                ti += 1;
            }
            ci += 1;
        }
        if ti == term.len() {
            return true;
        }
    }
    false
}

/// Exact Damerau-Levenshtein distance <= 1 check (substitution, insertion, deletion, or adjacent swap).
fn damerau_le_1(a: &[char], b: &[char]) -> bool {
    let la = a.len();
    let lb = b.len();
    if la.abs_diff(lb) > 1 {
        return false;
    }
    if la == lb {
        let mut diffs = Vec::with_capacity(2);
        for i in 0..la {
            if a[i] != b[i] {
                diffs.push(i);
                if diffs.len() > 2 {
                    return false;
                }
            }
        }
        return match diffs.len() {
            0 | 1 => true,
            2 => diffs[1] == diffs[0] + 1 && a[diffs[0]] == b[diffs[1]] && a[diffs[1]] == b[diffs[0]],
            _ => false,
        };
    }
    // Insertion / deletion of 1 character
    let (short, long) = if la < lb { (a, b) } else { (b, a) };
    let mut si = 0;
    let mut li = 0;
    let mut skipped = false;
    while si < short.len() && li < long.len() {
        if short[si] == long[li] {
            si += 1;
            li += 1;
        } else if !skipped {
            skipped = true;
            li += 1;
        } else {
            return false;
        }
    }
    true
}

/// Controlled 1-char typo match against windows of a single phrase.
/// Never runs on numeric codes (e.g. `15.9`) or terms shorter than 3 characters.
fn typo_window_match(term: &[char], cand: &[char]) -> bool {
    if term.len() < 3 || is_numeric_code(term) || cand.len() < 3 {
        return false;
    }
    let cjk = term.iter().filter(|&&c| is_cjk(c)).count();
    if cjk < 2 && term.len() < 4 {
        return false;
    }
    let min_w = if term.len() == 3 { 3 } else { term.len() - 1 };
    let max_w = if term.len() == 3 { 3 } else { (term.len() + 1).min(cand.len()) };
    for w in min_w..=max_w {
        if w > cand.len() {
            continue;
        }
        for start in 0..=(cand.len() - w) {
            if damerau_le_1(term, &cand[start..start + w]) {
                return true;
            }
        }
    }
    false
}

#[derive(Clone, Debug)]
struct CandidateMeta {
    kind: &'static str,
    id: String,
    label: String,
    display: String,
    folded_label: String,
    folded_code: Option<String>,
    aliases: Vec<(String, String)>, // (original_alias, folded_alias)
}

#[derive(Clone, Debug)]
struct CandidateMatch {
    score: i64,
    match_kind: &'static str,
    matched_alias: Option<String>,
}

fn eval_candidate_primary(term: &str, term_chars: &[char], cand: &CandidateMeta) -> Option<CandidateMatch> {
    if cand.folded_label == term || cand.folded_code.as_deref() == Some(term) {
        return Some(CandidateMatch { score: 100, match_kind: "exact", matched_alias: None });
    }
    // Exact curated alias match (`score = 95`) outranks plain substring (`score = 80`),
    // ensuring canonical nicknames like `手拉手` / `将军饮马` / `中垂线` / `十字相乘` rank at the top.
    for (orig, folded) in &cand.aliases {
        if folded == term {
            return Some(CandidateMatch {
                score: 95,
                match_kind: "alias",
                matched_alias: Some(orig.clone()),
            });
        }
    }
    if cand.folded_label.contains(term)
        || cand.folded_code.as_deref().is_some_and(|c| c.contains(term))
    {
        return Some(CandidateMatch { score: 80, match_kind: "exact", matched_alias: None });
    }
    for (orig, folded) in &cand.aliases {
        if term_chars.len() >= 2 && folded.contains(term) {
            return Some(CandidateMatch {
                score: 70,
                match_kind: "alias",
                matched_alias: Some(orig.clone()),
            });
        }
    }
    let label_chars: Vec<char> = cand.folded_label.chars().collect();
    if bounded_subsequence(term_chars, &label_chars) {
        return Some(CandidateMatch { score: 50, match_kind: "fuzzy", matched_alias: None });
    }
    for (orig, folded) in &cand.aliases {
        let alias_chars: Vec<char> = folded.chars().collect();
        if bounded_subsequence(term_chars, &alias_chars) {
            return Some(CandidateMatch {
                score: 45,
                match_kind: "fuzzy",
                matched_alias: Some(orig.clone()),
            });
        }
    }
    None
}

fn eval_candidate_typo(term_chars: &[char], cand: &CandidateMeta) -> Option<CandidateMatch> {
    let label_chars: Vec<char> = cand.folded_label.chars().collect();
    if typo_window_match(term_chars, &label_chars) {
        return Some(CandidateMatch { score: 35, match_kind: "typo", matched_alias: None });
    }
    for (orig, folded) in &cand.aliases {
        let alias_chars: Vec<char> = folded.chars().collect();
        if typo_window_match(term_chars, &alias_chars) {
            return Some(CandidateMatch {
                score: 30,
                match_kind: "typo",
                matched_alias: Some(orig.clone()),
            });
        }
    }
    None
}

fn load_candidates(db: &Connection) -> Result<Vec<CandidateMeta>, CoreError> {
    let mut out = Vec::with_capacity(420);
    for m in models::catalogue() {
        if m.id == "composite_unassigned" {
            continue;
        }
        out.push(model_candidate(m));
    }
    if crate::curriculum::exists(db, "curriculum_nodes")? {
        let mut stmt = db.prepare_cached("SELECT id, payload FROM curriculum_nodes")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let nid: String = row.get(0)?;
            let payload: String = row.get(1)?;
            let Ok(v) = serde_json::from_str::<Value>(&payload) else {
                continue;
            };
            let kind = v["kind"].as_str().unwrap_or("");
            if matches!(kind, "edition" | "volume" | "") {
                continue;
            }
            let title = v["title"].as_str().unwrap_or("").trim();
            if title.is_empty() {
                continue;
            }
            let code = v["code"].as_str().map(str::trim).filter(|s| !s.is_empty());
            let display = match code {
                Some(c) if !title.starts_with(c) => format!("{c} {title}"),
                _ => title.to_owned(),
            };
            let aliases = curriculum_aliases(title)
                .into_iter()
                .map(|a| {
                    let f = casefold(&a);
                    (a, f)
                })
                .collect();
            out.push(CandidateMeta {
                kind: "curriculum",
                id: nid,
                label: title.to_owned(),
                display,
                folded_label: casefold(title),
                folded_code: code.map(casefold),
                aliases,
            });
        }
    }
    Ok(out)
}

fn model_candidate(m: &Model) -> CandidateMeta {
    let mut seen = std::collections::BTreeSet::new();
    let mut aliases = Vec::new();
    for alias in m.aliases.iter().map(String::as_str).chain(model_aliases(&m.id).iter().copied()) {
        let trimmed = alias.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
            aliases.push((trimmed.to_owned(), casefold(trimmed)));
        }
    }
    CandidateMeta {
        kind: "model",
        id: m.id.clone(),
        label: m.label_zh.clone(),
        display: m.label_zh.clone(),
        folded_label: casefold(&m.label_zh),
        folded_code: None,
        aliases,
    }
}

/// Build the structured + summary search plan and live-counted dropdown suggestions for `terms`.
pub(crate) fn build_search_plan(db: &Connection, terms: &[String]) -> Result<SearchPlan, CoreError> {
    if terms.is_empty() {
        return Ok(SearchPlan {
            terms: Vec::new(),
            suggestions: Vec::new(),
        });
    }
    let candidates = load_candidates(db)?;
    let has_summary_table = crate::curriculum::exists(db, "question_search_summary")?;
    let has_entries_table = crate::curriculum::exists(db, "question_search_entries")?;

    let mut resolutions = Vec::with_capacity(terms.len());
    // Track suggestion matches for the last (or sole) term so multi-word typing still suggests cleanly.
    let mut last_term_matches: Vec<(usize, CandidateMatch)> = Vec::new();

    for (t_idx, term) in terms.iter().enumerate() {
        let term_chars: Vec<char> = term.chars().collect();
        let mut matched: Vec<(usize, CandidateMatch)> = Vec::new();
        for (idx, cand) in candidates.iter().enumerate() {
            if let Some(m) = eval_candidate_primary(term, &term_chars, cand) {
                matched.push((idx, m));
            }
        }
        let summary_hit = if has_summary_table && term_chars.len() >= 2 {
            db.prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM question_search_summary WHERE instr(summary_text,?)>0)",
            )?
            .query_row([term.as_str()], |r| r.get::<_, bool>(0))?
        } else {
            false
        };

        // Controlled 1-char typo fallback ONLY when exact / alias / bounded-subsequence / summary all missed.
        if matched.is_empty() && !summary_hit {
            for (idx, cand) in candidates.iter().enumerate() {
                if let Some(m) = eval_candidate_typo(&term_chars, cand) {
                    matched.push((idx, m));
                }
            }
        }

        let entry_hits = matched
            .iter()
            .map(|(idx, m)| TermEntryHit {
                kind: candidates[*idx].kind,
                ref_id: candidates[*idx].id.clone(),
                score: m.score,
            })
            .collect();

        if t_idx + 1 == terms.len() {
            last_term_matches = matched;
        }
        resolutions.push(TermResolution {
            raw_term: term.clone(),
            entry_hits,
            summary_hit,
        });
    }

    // Build top-8 live-counted suggestions from the active search term (only when workspace has entries).
    let mut suggestions = Vec::new();
    if has_entries_table && !last_term_matches.is_empty() {
        let mut counts: HashMap<(&'static str, String), i64> = HashMap::new();
        let mut by_kind: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
        for (idx, _) in &last_term_matches {
            let c = &candidates[*idx];
            by_kind.entry(c.kind).or_default().push(c.id.clone());
        }
        for (kind, ids) in by_kind {
            for chunk in ids.chunks(400) {
                let ph = vec!["?"; chunk.len()].join(",");
                let mut stmt = db.prepare(&format!(
                    "SELECT ref_id, COUNT(DISTINCT question_id) FROM question_search_entries \
                     WHERE kind=? AND ref_id IN ({ph}) GROUP BY ref_id"
                ))?;
                let mut params_vec: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() + 1);
                params_vec.push(kind.to_owned().into());
                for id in chunk {
                    params_vec.push(id.clone().into());
                }
                let mut rows = stmt.query(params_from_iter(params_vec.iter()))?;
                while let Some(row) = rows.next()? {
                    counts.insert((kind, row.get::<_, String>(0)?), row.get::<_, i64>(1)?);
                }
            }
        }

        let mut ranked: Vec<(i64, u8, i64, SearchSuggestion)> = Vec::new();
        let mut seen_display: HashMap<(&'static str, String), usize> = HashMap::new();
        for (idx, m) in last_term_matches {
            let c = &candidates[idx];
            let cnt = counts.get(&(c.kind, c.id.clone())).copied().unwrap_or(0);
            if cnt <= 0 {
                continue;
            }
            let kind_prio: u8 = if c.kind == "model" { 1 } else { 0 };
            let key = (c.kind, c.display.clone());
            if let Some(&prev_pos) = seen_display.get(&key) {
                if m.score > ranked[prev_pos].0 || (m.score == ranked[prev_pos].0 && cnt > ranked[prev_pos].2) {
                    ranked[prev_pos] = (
                        m.score,
                        kind_prio,
                        cnt,
                        SearchSuggestion {
                            kind: c.kind.to_owned(),
                            id: c.id.clone(),
                            label: c.label.clone(),
                            display: c.display.clone(),
                            matched_alias: m.matched_alias,
                            match_kind: m.match_kind.to_owned(),
                            count: cnt,
                        },
                    );
                }
                continue;
            }
            seen_display.insert(key, ranked.len());
            ranked.push((
                m.score,
                kind_prio,
                cnt,
                SearchSuggestion {
                    kind: c.kind.to_owned(),
                    id: c.id.clone(),
                    label: c.label.clone(),
                    display: c.display.clone(),
                    matched_alias: m.matched_alias,
                    match_kind: m.match_kind.to_owned(),
                    count: cnt,
                },
            ));
        }
        ranked.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.3.display.cmp(&b.3.display))
        });
        suggestions = ranked.into_iter().take(8).map(|x| x.3).collect();
    }

    Ok(SearchPlan {
        terms: resolutions,
        suggestions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        casefold(s).chars().collect()
    }

    #[test]
    fn bounded_subsequence_accepts_abbreviations_and_rejects_two_char_noise() {
        assert!(bounded_subsequence(&chars("旋转全等"), &chars("旋转拼接全等")));
        assert!(bounded_subsequence(&chars("坐标对称"), &chars("坐标轴对称求坐标")));
        assert!(bounded_subsequence(&chars("分式化简"), &chars("分式运算与化简求值")));
        assert!(bounded_subsequence(&chars("直角全等"), &chars("斜边直角边全等")));
        // 2-char terms must NEVER skip characters (prevents `分式` matching `分解因式`)
        assert!(!bounded_subsequence(&chars("分式"), &chars("分解因式")));
        assert!(!bounded_subsequence(&chars("勾股"), &chars("勾股定理"))); // exact handles this, not subsequence
        assert!(!bounded_subsequence(&chars("15.3"), &chars("15.1.3")));
    }

    #[test]
    fn typo_matcher_catches_real_typos_and_blocks_numeric_or_short_noise() {
        assert!(typo_window_match(&chars("勾古定理"), &chars("勾股定理")));
        assert!(typo_window_match(&chars("全等三角行"), &chars("全等三角形")));
        assert!(typo_window_match(&chars("垂真平分线"), &chars("垂直平分线保距转化")));
        assert!(typo_window_match(&chars("将军饮吗"), &chars("将军饮马")));
        assert!(typo_window_match(&chars("轴对城"), &chars("轴对称")));
        assert!(typo_window_match(&chars("二次根试"), &chars("二次根式运算")));
        // Reject numeric codes & 2-char strings
        assert!(!typo_window_match(&chars("15.9"), &chars("15.3")));
        assert!(!typo_window_match(&chars("勾古"), &chars("勾股定理")));
    }

    #[test]
    fn curated_aliases_stay_accurate_and_valid() {
        // Every key in MODEL_ALIAS_TABLE MUST exist as an active exact model ID in models::catalogue()
        // (zero dead legacy aliases can ever drift in again).
        let mut seen_keys = std::collections::BTreeSet::new();
        for &(id, aliases) in MODEL_ALIAS_TABLE {
            assert!(
                seen_keys.insert(id),
                "duplicate model key in MODEL_ALIAS_TABLE: {id}"
            );
            assert!(
                models::get_exact(id).is_some(),
                "dead/unknown model key in MODEL_ALIAS_TABLE: {id}"
            );
            assert!(!aliases.is_empty(), "empty alias list on {id}");
            for &alias in aliases {
                assert!(!alias.trim().is_empty(), "empty alias on {id}");
            }
        }
        // Explicitly guard that the 5 removed legacy V2 mega-bucket IDs are absent
        for dead in [
            "polynomial_operations",
            "fraction_operations",
            "radical_operations",
            "linear_equations",
            "rational_equations",
        ] {
            assert!(
                model_aliases(dead).is_empty(),
                "dead legacy key should not exist in model_aliases(): {dead}"
            );
        }
        // Key active V3 split model oral aliases
        assert!(model_aliases("reflection_shortest").contains(&"将军饮马"));
        assert!(model_aliases("translation_bridge").contains(&"造桥选址"));
        assert!(model_aliases("surface_unfolding").contains(&"蚂蚁爬行"));
        assert!(model_aliases("rotation_congruence").contains(&"手拉手"));
        assert!(!model_aliases("rotation_congruence").contains(&"半角"));
        assert!(model_aliases("aas_perpendiculars").contains(&"k字型"));
        assert!(model_aliases("perpendicular_bisector").contains(&"中垂线"));
        assert!(model_aliases("hl_congruence").contains(&"hl"));
        assert!(model_aliases("factorization_multi_step").contains(&"十字相乘"));
        assert!(model_aliases("fraction_reduce_common").contains(&"约分通分"));
        assert!(model_aliases("fraction_add_sub_eval").contains(&"分式化简求值"));
        assert!(model_aliases("fraction_add_sub_eval").contains(&"分式混合运算"));
        assert!(model_aliases("rational_equation_solve").contains(&"解分式方程"));
        assert!(model_aliases("rational_equation_application").contains(&"分式方程应用题"));
        assert!(model_aliases("radical_simplify_rationalize").contains(&"二次根式化简"));
        assert!(model_aliases("radical_add_sub_mixed").contains(&"根式运算"));
        assert!(model_aliases("radical_add_sub_mixed").contains(&"二次根式混合运算"));
        assert!(model_aliases("polynomial_mul_div").contains(&"整式乘除"));
        assert!(model_aliases("polynomial_eval_sub").contains(&"整式化简"));
        assert!(model_aliases("linear_equation_solve").contains(&"一元一次方程"));
        assert!(model_aliases("linear_system_solve").contains(&"二元一次方程组"));
        // Absorbed micro-technique & oral V3 model aliases
        assert!(model_aliases("scientific_notation").contains(&"科学记数法"));
        assert!(model_aliases("bracketing_grouping").contains(&"添括号"));
        assert!(model_aliases("compass_construction").contains(&"尺规作图"));
        assert!(model_aliases("coordinate_translation").contains(&"坐标平移"));
        assert!(model_aliases("radical_simplify_rationalize").contains(&"分母有理化"));
        assert!(model_aliases("rational_equation_solve").contains(&"增根"));
        assert!(model_aliases("rational_equation_solve").contains(&"去分母验根"));
        assert!(model_aliases("isosceles_axis").contains(&"三线合一"));
        assert!(model_aliases("perfect_square_formula").contains(&"配方法"));
        assert!(model_aliases("formula_identity_transform").contains(&"知二求二"));
        assert!(model_aliases("formula_identity_transform").contains(&"整体代入"));
        assert!(model_aliases("polynomial_eval_sub").contains(&"整体代入"));
        assert!(model_aliases("area_transformation").contains(&"割补法"));
        assert!(model_aliases("area_transformation").contains(&"等面积法"));
        assert!(model_aliases("median_extension").contains(&"倍长中线"));
        assert!(model_aliases("cut_extend_congruence").contains(&"截长补短"));
        assert!(model_aliases("aas_perpendiculars").contains(&"一线三垂直"));
        assert!(model_aliases("equilateral_properties").contains(&"含30°直角三角形"));
        assert!(model_aliases("equilateral_properties").contains(&"30度角"));
    }

    #[test]
    fn exact_curated_alias_outranks_plain_substring() {
        let m_double = models::get_exact("double_reflection_shortest").unwrap();
        let cand_double = model_candidate(m_double);
        let term = casefold("将军饮马");
        let term_chars: Vec<char> = term.chars().collect();
        let hit = eval_candidate_primary(&term, &term_chars, &cand_double).unwrap();
        assert_eq!(hit.score, 95);
        assert_eq!(hit.match_kind, "alias");

        let m_rot = models::get_exact("rotation_congruence").unwrap();
        let cand_rot = model_candidate(m_rot);
        let t_sls = casefold("手拉手");
        let c_sls: Vec<char> = t_sls.chars().collect();
        let hit_sls = eval_candidate_primary(&t_sls, &c_sls, &cand_rot).unwrap();
        assert_eq!(hit_sls.score, 95);
    }
}
