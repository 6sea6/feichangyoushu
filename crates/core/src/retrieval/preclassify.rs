//! Deterministic local pre-classification for incremental & batch question attribution.
//! Combines Math-AST motifs, geometry evidence, curriculum/lesson priors, alias matching,
//! and verified k-NN consensus over existing usable profiles (`V3_CONTRACT.md` Section 5.1).
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const HIGH_CONFIDENCE_MIN: f64 = 0.82;
const HIGH_MARGIN_MIN: f64 = 0.15;
const HIGH_KNN_AGREEMENT_MIN: f64 = 0.80;
const MEDIUM_CONFIDENCE_MIN: f64 = 0.50;
const MIN_KNN_FOR_HIGH: usize = 3;

fn round4(x: f64) -> f64 {
    (x.clamp(0.0, 1.0) * 10000.0).round() / 10000.0
}

struct VerifiedRef {
    domain: String,
    lex_len: f64,
    ast_motifs: BTreeMap<String, f64>,
    geom_feats: BTreeSet<String>,
    curriculum_nodes: Vec<String>,
    parts: Vec<(String, String, String, Vec<String>)>, // (scope, canonical_model_id, canonical_goal, technique_tags)
}

fn has_images(q: &Value, html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    if lower.contains("<img") || lower.contains("<svg") {
        return true;
    }
    q["pages"]
        .as_array()
        .is_some_and(|pages| {
            pages.iter().any(|p| {
                p["html"].as_str().is_some_and(|h| {
                    let l = h.to_ascii_lowercase();
                    l.contains("<img") || l.contains("<svg")
                })
            })
        })
}

/// Extract the text slice belonging to a specific subquestion scope (or full text for `整题`).
/// Uses `quality::label_mask` so byte offsets align 1:1 with `stem_sem` (`quality::render(tree, false)`).
fn scope_text(stem_sem: &str, html: &str, scope: &str) -> String {
    if scope == "整题" {
        return stem_sem.to_owned();
    }
    let tree = crate::export_tree::parse(html);
    let marks = scopes::labels_plain(&quality::label_mask(&tree));
    if let Some((idx, (_, _, begin))) = marks.iter().enumerate().find(|(_, (s, _, _))| s == scope) {
        let prefix = format!("{scope}·");
        let end = marks
            .iter()
            .skip(idx + 1)
            .find(|(s, _, _)| !s.starts_with(&prefix))
            .map(|m| m.1)
            .unwrap_or(stem_sem.len());
        let b = (*begin).min(stem_sem.len());
        let e = end.clamp(b, stem_sem.len());
        if e > b && stem_sem.is_char_boundary(b) && stem_sem.is_char_boundary(e) {
            return stem_sem[b..e].to_owned();
        }
    }
    stem_sem.to_owned()
}

fn infer_part_goal(part_txt: &str, dom: &str, motifs: &BTreeMap<String, f64>, geom_goal: Option<&str>) -> String {
    let compact: String = part_txt.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("叫作") || compact.contains("定义") || compact.contains("称为") {
        return "definition".into();
    }
    if compact.contains("下列说法")
        || compact.contains("正确的是")
        || compact.contains("错误的是")
        || compact.contains("判断正误")
        || compact.contains("假命题")
        || compact.contains("真命题")
    {
        return "judge_true_false".into();
    }
    if compact.contains("尺规作图") || compact.contains("保留作图痕迹") || compact.contains("画出") || compact.contains("作出") {
        return "construct".into();
    }
    if compact.contains("求证") || compact.contains("证明") || compact.contains("试说明") {
        return "prove".into();
    }
    if motifs.contains_key("#task_factor") || compact.contains("分解因式") || compact.contains("因式分解") {
        return "factor".into();
    }
    if motifs.contains_key("#task_domain")
        || compact.contains("有意义")
        || compact.contains("取值范围")
        || compact.contains("值为0")
        || compact.contains("值为零")
    {
        return "domain".into();
    }
    if compact.contains("解方程") || compact.contains("解不等式") || compact.contains("解这个方程") {
        return "solve".into();
    }
    if compact.contains("增根") || compact.contains("无解") || compact.contains("不含") || compact.contains("常数项") {
        return "parameter".into();
    }
    if compact.contains("最短") || compact.contains("最小路径") || compact.contains("距离之和最小") {
        return "min_path".into();
    }
    if compact.contains("最小值") || compact.contains("最大值") || compact.contains("最小") || compact.contains("最大") {
        return "extremum".into();
    }
    if let Some(gg) = geom_goal {
        let ng = models::normalize_goal(gg);
        if ng != "unknown" {
            return ng.to_owned();
        }
    }
    if dom == "geometry" {
        if compact.contains("坐标") {
            return "coordinate".into();
        }
        if compact.contains("面积") {
            return "area".into();
        }
        if compact.contains("周长") {
            return "perimeter".into();
        }
        if compact.contains("度数") || compact.contains("∠") {
            return "angle".into();
        }
        if compact.contains("的长") || compact.contains("长度") {
            return "length".into();
        }
    }
    if compact.contains("应用")
        || compact.contains("单价")
        || compact.contains("利润")
        || compact.contains("工程")
        || compact.contains("行程")
        || compact.contains("方案")
    {
        return "model".into();
    }
    if compact.contains("下列") && (compact.contains("图形") || compact.contains("属于") || compact.contains("是")) {
        return "recognize".into();
    }
    "calculate".into()
}

fn infer_domain(
    stem_sem: &str,
    motifs: &BTreeMap<String, f64>,
    geom: &crate::geometry_evidence::Profile,
    prior_nodes: &[String],
    knn_domains: &HashMap<String, f64>,
) -> (String, f64) {
    let mut scores: HashMap<&'static str, f64> = HashMap::from([
        ("geometry", 0.0),
        ("algebra", 0.0),
        ("statistics", 0.0),
        ("mixed", 0.0),
    ]);

    let stat_cues = motifs.contains_key("#stat_variance")
        || motifs.contains_key("#stat_central")
        || motifs.contains_key("#stat_prob")
        || ["方差", "平均数", "中位数", "众数", "概率", "统计图", "直方图", "扇形图", "抽样", "样本"]
            .iter()
            .any(|k| stem_sem.contains(k));
    if stat_cues {
        *scores.get_mut("statistics").unwrap() += 0.65;
    }

    let geom_cues = geom.geometry
        || motifs.contains_key("#geom_tri")
        || motifs.contains_key("#geom_angle")
        || motifs.contains_key("#geom_perp")
        || motifs.contains_key("#geom_para")
        || motifs.contains_key("#geom_cong")
        || motifs.contains_key("#geom_circle");
    if geom_cues {
        *scores.get_mut("geometry").unwrap() += 0.55;
    }

    let alg_cues = motifs.contains_key("#frac_var_denom")
        || motifs.contains_key("#rational_eq")
        || motifs.contains_key("#radical_expr")
        || motifs.contains_key("#task_factor")
        || motifs.contains_key("#sci_notation")
        || motifs.contains_key("#poly_diff_sq")
        || motifs.contains_key("#poly_perf_sq")
        || motifs.contains_key("#eq_linear")
        || motifs.contains_key("#eq_quadratic")
        || motifs.contains_key("#ineq")
        || motifs.contains_key("#func_linear")
        || motifs.contains_key("#func_quad")
        || motifs.contains_key("#func_inverse")
        || ["因式分解", "分解因式", "分式", "二次根式", "整式", "多项式", "科学记数法", "方程", "不等式", "函数"]
            .iter()
            .any(|k| stem_sem.contains(k));
    if alg_cues {
        *scores.get_mut("algebra").unwrap() += 0.55;
    }

    // Curriculum chapter domain prior via model hints.
    let cidx = features::curriculum_index();
    let mut hint_dom: HashMap<&str, f64> = HashMap::new();
    for m in models::catalogue() {
        if m.id == "composite_unassigned" || m.curriculum_node_hints.is_empty() {
            continue;
        }
        let sim = cidx.similarity(prior_nodes, &m.curriculum_node_hints);
        if sim >= 0.65 {
            let e = hint_dom.entry(m.domain.as_str()).or_default();
            if sim > *e {
                *e = sim;
            }
        }
    }
    for (dom, val) in hint_dom {
        if let Some(slot) = scores.get_mut(dom) {
            *slot += 0.35 * val;
        }
    }

    // Blend k-NN domain consensus.
    let knn_total: f64 = knn_domains.values().sum();
    if knn_total > 0.0 {
        for (dom, w) in knn_domains {
            if let Some(slot) = scores.get_mut(dom.as_str()) {
                *slot += 0.40 * (*w / knn_total);
            }
        }
    }

    let mut ranked: Vec<(&str, f64)> = scores.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let (best_dom, best_score) = ranked[0];
    let second_score = ranked[1].1;
    let total: f64 = ranked.iter().map(|(_, v)| *v).sum();
    if best_score <= 0.05 {
        return ("algebra".into(), 0.30);
    }
    // Only emit `mixed` when both geometry and algebra have strong co-occurring evidence and coordinate/function coupling.
    if best_dom != "mixed"
        && ((best_dom == "geometry" && ranked[1].0 == "algebra")
            || (best_dom == "algebra" && ranked[1].0 == "geometry"))
        && second_score >= 0.75 * best_score
        && (stem_sem.contains("函数") || stem_sem.contains("抛物线"))
    {
        return ("mixed".into(), round4((best_score / total.max(1e-6)).min(0.85)));
    }
    let conf = (best_score / total.max(1e-6)).clamp(0.0, 0.99);
    (best_dom.to_owned(), round4(conf))
}

/// Deterministic AST/text/geometry signal score for a single candidate model.
fn deterministic_model_signal(
    m: &models::Model,
    part_txt: &str,
    stem_sem: &str,
    motifs: &BTreeMap<String, f64>,
    geom_feats: &BTreeSet<String>,
    goal: &str,
) -> (f64, Vec<String>) {
    let mut score = 0.0f64;
    let mut signals = Vec::new();

    // Direct alias / label match in stem or part text.
    let folded_part = crate::projection::casefold(part_txt);
    let folded_stem = crate::projection::casefold(stem_sem);
    let label_f = crate::projection::casefold(&m.label);
    if !label_f.is_empty() && (folded_part.contains(&label_f) || folded_stem.contains(&label_f)) {
        score += 0.30;
        signals.push(format!("label:{}", m.id));
    } else {
        for alias in &m.aliases {
            let af = crate::projection::casefold(alias);
            if af.chars().count() >= 2 && (folded_part.contains(&af) || folded_stem.contains(&af)) {
                score += 0.28;
                signals.push(format!("alias:{alias}"));
                break;
            }
        }
    }

    // High-precision AST / geometry motif triggers for canonical models.
    let ast_hit: Option<(f64, &'static str)> = match m.id.as_str() {
        "scientific_notation" if motifs.contains_key("#sci_notation") => Some((0.45, "ast:sci_notation")),
        "exponent_laws"
            if motifs.contains_key("#exp_law")
                || motifs.contains_key("#exp_zero")
                || motifs.contains_key("#exp_neg")
                || motifs.contains_key("#exp_var") =>
        {
            Some((0.38, "ast:exponent"))
        }
        "diff_of_squares_formula"
            if !motifs.contains_key("#task_factor") && motifs.contains_key("#poly_diff_sq") =>
        {
            Some((0.34, "ast:diff_sq"))
        }
        "perfect_square_formula"
            if !motifs.contains_key("#task_factor")
                && (motifs.contains_key("#poly_perf_sq") || motifs.contains_key("#sqbin")) =>
        {
            Some((0.36, "ast:perf_sq"))
        }
        "factorization_concepts"
            if motifs.contains_key("#task_factor")
                && matches!(goal, "definition" | "recognize" | "judge_true_false") =>
        {
            Some((0.42, "ast:factor_concept"))
        }
        "factorization_diff_squares"
            if motifs.contains_key("#task_factor") && motifs.contains_key("#poly_diff_sq") =>
        {
            Some((0.40, "ast:factor_diff_sq"))
        }
        "factorization_perfect_square"
            if motifs.contains_key("#task_factor")
                && (motifs.contains_key("#poly_perf_sq") || motifs.contains_key("#sqbin")) =>
        {
            Some((0.40, "ast:factor_perf_sq"))
        }
        "factorization_common_factor"
            if motifs.contains_key("#task_factor") && stem_sem.contains("公因式") =>
        {
            Some((0.40, "ast:common_factor"))
        }
        "fraction_concept_domain"
            if motifs.contains_key("#frac_var_denom")
                && (motifs.contains_key("#task_domain") || goal == "domain") =>
        {
            Some((0.44, "ast:frac_domain"))
        }
        "rational_equation_solve"
            if motifs.contains_key("#rational_eq") && goal != "model" =>
        {
            Some((0.40, "ast:rational_eq"))
        }
        "rational_equation_application"
            if (motifs.contains_key("#rational_eq") || stem_sem.contains("分式方程"))
                && goal == "model" =>
        {
            Some((0.42, "ast:rational_app"))
        }
        "radical_concept_domain"
            if motifs.contains_key("#radical_var")
                && (motifs.contains_key("#task_domain") || goal == "domain") =>
        {
            Some((0.44, "ast:radical_domain"))
        }
        "radical_properties_abs"
            if motifs.contains_key("#radical_sq") || (motifs.contains_key("#radical_expr") && motifs.contains_key("#abs_val")) =>
        {
            Some((0.38, "ast:radical_abs"))
        }
        "radical_simplify_rationalize" if motifs.contains_key("#radical_denom") => {
            Some((0.40, "ast:radical_denom"))
        }
        "linear_system_solve" if motifs.contains_key("#eq_system") && goal != "model" => {
            Some((0.40, "ast:eq_system"))
        }
        "linear_inequality_solve"
            if (motifs.contains_key("#ineq") || motifs.contains_key("#ineq_system"))
                && goal != "model" =>
        {
            Some((0.38, "ast:ineq"))
        }
        "quadratic_equation_solve" if motifs.contains_key("#eq_quadratic") && goal != "model" => {
            Some((0.40, "ast:eq_quadratic"))
        }
        "linear_function_properties" if motifs.contains_key("#func_linear") => {
            Some((0.36, "ast:func_linear"))
        }
        "inverse_proportion_function" if motifs.contains_key("#func_inverse") => {
            Some((0.40, "ast:func_inverse"))
        }
        "quadratic_function_properties" if motifs.contains_key("#func_quad") => {
            Some((0.38, "ast:func_quad"))
        }
        "compass_construction" if motifs.contains_key("#task_construct") || goal == "construct" => {
            Some((0.42, "ast:construct"))
        }
        "coordinate_reflection"
            if geom_feats.contains("coordinate") && geom_feats.contains("reflection") =>
        {
            Some((0.40, "geom:coord_reflect"))
        }
        "reflection_shortest"
            if geom_feats.contains("moving") && geom_feats.contains("length_sum") && goal == "min_path" =>
        {
            Some((0.38, "geom:reflect_min"))
        }
        "translation_bridge" if geom_feats.contains("fixed_bridge") => {
            Some((0.44, "geom:bridge"))
        }
        "surface_unfolding" if geom_feats.contains("solid") => {
            Some((0.44, "geom:solid_unfold"))
        }
        "hl_congruence" if motifs.contains_key("#crit_HL") || geom_feats.contains("hl") => {
            Some((0.42, "geom:hl"))
        }
        "perpendicular_bisector"
            if geom_feats.contains("perpendicular_bisector") && goal != "prove" =>
        {
            Some((0.36, "geom:perp_bisector"))
        }
        "angle_bisector_distance"
            if geom_feats.contains("angle_bisector") && geom_feats.contains("perpendicular") =>
        {
            Some((0.36, "geom:angle_bisector"))
        }
        "folding_pythagoras" if geom_feats.contains("fold") && matches!(goal, "length" | "area" | "perimeter") => {
            Some((0.36, "geom:fold_length"))
        }
        "folding_angle" if geom_feats.contains("fold") && goal == "angle" => {
            Some((0.38, "geom:fold_angle"))
        }
        "triangle_midline" if geom_feats.contains("midline") => {
            Some((0.38, "geom:midline"))
        }
        "data_central_dispersion"
            if motifs.contains_key("#stat_variance") || motifs.contains_key("#stat_central") =>
        {
            Some((0.44, "ast:stat_measures"))
        }
        "probability_events_calc" if motifs.contains_key("#stat_prob") => {
            Some((0.45, "ast:stat_prob"))
        }
        _ => None,
    };
    if let Some((bonus, tag)) = ast_hit {
        score += bonus;
        signals.push(tag.to_owned());
    }

    (score.min(0.45), signals)
}

fn suggest_technique_tags(
    motifs: &BTreeMap<String, f64>,
    geom_feats: &BTreeSet<String>,
    stem_sem: &str,
) -> Vec<String> {
    let mut tags = Vec::new();
    let mut add = |t: &str| {
        if models::valid_technique_tag(t) && !tags.iter().any(|x| x == t) && tags.len() < 6 {
            tags.push(t.to_owned());
        }
    };
    if motifs.contains_key("#sci_notation") {
        add("sci_notation_shift");
    }
    if motifs.contains_key("#exp_zero") || motifs.contains_key("#exp_neg") {
        add("zero_neg_exponent");
    }
    if motifs.contains_key("#exp_law") {
        add("power_of_power");
    }
    if motifs.contains_key("#poly_diff_sq") {
        add("diff_of_squares");
    }
    if motifs.contains_key("#poly_perf_sq") || motifs.contains_key("#sqbin") {
        add("perfect_square_expand");
    }
    if motifs.contains_key("#frac_var_denom") && motifs.contains_key("#task_domain") {
        add("denom_nonzero_domain");
    }
    if motifs.contains_key("#rational_eq") {
        add("clear_denom_check");
    }
    if motifs.contains_key("#radical_var") && motifs.contains_key("#task_domain") {
        add("radical_nonneg_domain");
    }
    if motifs.contains_key("#radical_sq") {
        add("sqrt_square_abs");
    }
    if motifs.contains_key("#radical_denom") {
        add("rationalize_denom");
    }
    if motifs.contains_key("#crit_SAS") {
        add("sas_congruence");
    }
    if motifs.contains_key("#crit_ASA") || motifs.contains_key("#crit_AAS") {
        add("asa_aas_congruence");
    }
    if motifs.contains_key("#crit_SSS") {
        add("sss_congruence");
    }
    if motifs.contains_key("#crit_HL") || geom_feats.contains("hl") {
        add("hl_congruence");
    }
    if geom_feats.contains("fold") {
        add("fold_isometry");
    }
    if geom_feats.contains("midline") {
        add("midline_half_parallel");
    }
    if geom_feats.contains("coordinate") && geom_feats.contains("reflection") {
        add("axis_reflection_coord");
    }
    if motifs.contains_key("#ang30") || motifs.contains_key("#ang60") {
        add("angle_30_60_90");
    }
    if stem_sem.contains("三线合一") {
        add("isosceles_three_in_one");
    }
    if stem_sem.contains("十字相乘") {
        add("cross_factoring");
    }
    if motifs.contains_key("#stat_variance") || motifs.contains_key("#stat_central") {
        add("mean_median_variance");
    }
    if motifs.contains_key("#stat_prob") {
        add("tree_table_prob");
    }
    tags
}

pub(crate) fn run(db: &Connection, ids: &[i64]) -> Result<Value, CoreError> {
    let (profiles, _) = read_profiles(db)?;
    let cidx = features::curriculum_index();

    // Load cached features and geometry evidence for fast reference k-NN.
    let mut stored_features: HashMap<i64, features::QuestionFeatures> = HashMap::new();
    if crate::curriculum::exists(db, "question_features")? {
        let mut stmt = db.prepare("SELECT question_id, payload FROM question_features")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let qid: i64 = row.get(0)?;
            let raw: String = row.get(1)?;
            if let Ok(f) = serde_json::from_str::<features::QuestionFeatures>(&raw) {
                stored_features.insert(qid, f);
            }
        }
    }
    let mut stored_geom: HashMap<i64, crate::geometry_evidence::Profile> = HashMap::new();
    if crate::curriculum::exists(db, "question_geometry")? {
        let mut stmt = db.prepare("SELECT question_id, payload FROM question_geometry")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let qid: i64 = row.get(0)?;
            let raw: String = row.get(1)?;
            if let Ok(gp) = serde_json::from_str::<crate::geometry_evidence::Profile>(&raw) {
                stored_geom.insert(qid, gp);
            }
        }
    }

    // Build verified k-NN reference index from all usable profiles in DB.
    let mut refs: HashMap<i64, VerifiedRef> = HashMap::new();
    let mut postings: HashMap<String, Vec<(i64, f64)>> = HashMap::new();
    let mut ast_df: HashMap<String, usize> = HashMap::new();
    let mut total_lex_len = 0.0f64;

    for (&qid, prof) in &profiles {
        if prof.status != "usable" {
            continue;
        }
        let qf = if let Some(f) = stored_features.get(&qid) {
            f.clone()
        } else if let Ok(q) = question_record(db, qid) {
            features::extract_question_features(&q)
        } else {
            continue;
        };
        let mut lex_tokens = qf.stem_tokens;
        for pt in &prof.parts {
            for (k, v) in features::clean_tokens(&pt.solution_summary) {
                *lex_tokens.entry(k).or_insert(0.0) += 0.5 * v;
            }
        }
        let lex_len: f64 = lex_tokens.values().sum();
        total_lex_len += lex_len;
        for (w, &tf) in &lex_tokens {
            postings.entry(w.clone()).or_default().push((qid, tf));
        }
        for m in qf.ast_motifs.keys() {
            *ast_df.entry(m.clone()).or_default() += 1;
        }
        let geom_feats: BTreeSet<String> = stored_geom
            .get(&qid)
            .map(|gp| {
                gp.parts
                    .iter()
                    .flat_map(|pt| pt.features.iter().cloned())
                    .collect()
            })
            .unwrap_or_default();
        let parts: Vec<(String, String, String, Vec<String>)> = prof
            .parts
            .iter()
            .map(|pt| {
                let mid = pt
                    .model_id
                    .as_deref()
                    .and_then(models::get)
                    .map(|m| m.id.clone())
                    .unwrap_or_else(|| "composite_unassigned".into());
                (
                    pt.scope.clone(),
                    mid,
                    features::canonical_goal(&pt.goal).to_owned(),
                    pt.technique_tags.clone(),
                )
            })
            .collect();

        refs.insert(
            qid,
            VerifiedRef {
                domain: domain(prof).to_owned(),
                lex_len,
                ast_motifs: qf.ast_motifs,
                geom_feats,
                curriculum_nodes: prof.curriculum_nodes.clone(),
                parts,
            },
        );
    }

    let ref_n = refs.len() as f64;
    let avg_len = (total_lex_len / ref_n.max(1.0)).max(1.0);
    let ast_idf: HashMap<String, f64> = ast_df
        .into_iter()
        .map(|(k, df)| {
            (
                k,
                (1.0 + (ref_n - df as f64 + 0.5) / (df as f64 + 0.5))
                    .ln()
                    .max(0.1),
            )
        })
        .collect();

    // Preload non-chapter_range question_curriculum entries as priors.
    let mut existing_curr: HashMap<i64, Vec<(String, String)>> = HashMap::new();
    if crate::curriculum::exists(db, "question_curriculum")? {
        let mut stmt = db.prepare("SELECT question_id, node_id, origin FROM question_curriculum")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let qid: i64 = row.get(0)?;
            let nid: String = row.get(1)?;
            let origin: String = row.get(2)?;
            existing_curr.entry(qid).or_default().push((nid, origin));
        }
    }

    let target_ids: Vec<i64> = if ids.is_empty() {
        let mut stmt = db.prepare("SELECT id FROM questions ORDER BY id")?;
        stmt.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    } else {
        ids.to_vec()
    };

    let mut items = Vec::with_capacity(target_ids.len());
    for qid in target_ids {
        let Ok(q) = question_record(db, qid) else {
            continue;
        };
        let source_key = q["source_key"].as_str().unwrap_or("").to_owned();
        let html = scopes::source_html(&q);
        let stem_sem = semantic_text(&html);
        let qf = stored_features
            .get(&qid)
            .cloned()
            .unwrap_or_else(|| features::extract_question_features(&q));
        let geom = stored_geom
            .get(&qid)
            .cloned()
            .unwrap_or_else(|| crate::geometry_evidence::analyze(&stem_sem, &q));
        let geom_feats: BTreeSet<String> = geom
            .parts
            .iter()
            .flat_map(|pt| pt.features.iter().cloned())
            .collect();
        let imgs = has_images(&q, &html);

        // Build curriculum prior from lesson/teacher bindings + automatic lesson parser.
        let mut prior_node_scores: HashMap<String, (f64, &'static str)> = HashMap::new();
        if let Some(entries) = existing_curr.get(&qid) {
            for (nid, origin) in entries {
                let (w, src) = match origin.as_str() {
                    "question_explicit" | "lesson_confirmed" => (0.95, "teacher_binding"),
                    "lesson_inherited" => (0.88, "lesson_prior"),
                    "retrieval_v2" => (0.75, "profile_prior"),
                    "chapter_range" => (0.35, "chapter_prior"),
                    _ => (0.50, "table_prior"),
                };
                let e = prior_node_scores.entry(nid.clone()).or_insert((0.0, src));
                if w > e.0 {
                    *e = (w, src);
                }
            }
        }
        let (auto_nodes, auto_origin) = crate::curriculum::automatic_nodes(&q);
        for nid in auto_nodes {
            let (w, src) = if auto_origin == "lesson_inherited" {
                (0.88, "lesson_prior")
            } else {
                (0.35, "chapter_prior")
            };
            let e = prior_node_scores.entry(nid).or_insert((0.0, src));
            if w > e.0 {
                *e = (w, src);
            }
        }
        let prior_nodes: Vec<String> = prior_node_scores.keys().cloned().collect();

        // Retrieve k-NN neighbors over verified usable profiles (excluding self).
        let mut bm25_hits: HashMap<i64, f64> = HashMap::new();
        for w in qf.stem_tokens.keys() {
            let Some(plist) = postings.get(w) else { continue; };
            let idf = (1.0 + (ref_n - plist.len() as f64 + 0.5) / (plist.len() as f64 + 0.5)).ln();
            for &(other, tf) in plist {
                if other != qid {
                    *bm25_hits.entry(other).or_default() +=
                        idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * refs[&other].lex_len / avg_len));
                }
            }
        }
        // Also seed candidates sharing exact curriculum node with prior_nodes if bm25 sparse.
        if bm25_hits.len() < 20 && !prior_nodes.is_empty() {
            for (&other, rf) in &refs {
                if other != qid && cidx.similarity(&prior_nodes, &rf.curriculum_nodes) >= 0.65 {
                    bm25_hits.entry(other).or_default();
                }
            }
        }

        let mut knn_ranked: Vec<(f64, i64)> = Vec::new();
        for (other, bm25_raw) in bm25_hits {
            let rf = &refs[&other];
            let lex_s = (bm25_raw / (bm25_raw + 10.0)).clamp(0.0, 1.0);
            let ast_s = features::weighted_cosine(&qf.ast_motifs, &rf.ast_motifs, &ast_idf);
            let curr_s = cidx.similarity(&prior_nodes, &rf.curriculum_nodes);
            let geom_s = if geom.geometry || rf.domain == "geometry" {
                features::jaccard(&geom_feats, &rf.geom_feats)
            } else {
                0.0
            };
            let sim = if geom.geometry || rf.domain == "geometry" {
                0.35 * lex_s + 0.25 * ast_s + 0.20 * curr_s + 0.20 * geom_s
            } else {
                0.40 * lex_s + 0.35 * ast_s + 0.25 * curr_s
            };
            if sim >= 0.18 {
                knn_ranked.push((sim, other));
            }
        }
        knn_ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        knn_ranked.truncate(12);

        let mut knn_domains: HashMap<String, f64> = HashMap::new();
        for &(sim, nid) in &knn_ranked {
            *knn_domains.entry(refs[&nid].domain.clone()).or_default() += sim;
            for cn in &refs[&nid].curriculum_nodes {
                let e = prior_node_scores.entry(cn.clone()).or_insert((0.0, "knn_prior"));
                let v = (0.72 * sim).clamp(0.0, 0.85);
                if v > e.0 {
                    *e = (v, if e.1 == "lesson_prior" { "lesson_prior+knn" } else { "knn_prior" });
                }
            }
        }

        let (pred_domain, domain_conf) = infer_domain(&stem_sem, &qf.ast_motifs, &geom, &prior_nodes, &knn_domains);

        // Determine part scopes from unified `scopes.rs`.
        let leaf_scopes = scopes::leaves(&scopes::labels(&html));
        let part_scopes: Vec<String> = if leaf_scopes.is_empty() {
            vec!["整题".into()]
        } else {
            // Preserve document appearance order.
            let mut ordered = Vec::new();
            for (s, _, _) in scopes::labels(&html) {
                if leaf_scopes.contains(&s) && !ordered.contains(&s) {
                    ordered.push(s);
                }
            }
            if ordered.is_empty() {
                vec!["整题".into()]
            } else {
                ordered
            }
        };

        let mut parts_out = Vec::with_capacity(part_scopes.len());
        let mut all_parts_high = true;
        let mut min_part_conf = 1.0f64;
        let mut any_unassigned = false;
        let mut escalate_reasons: Vec<String> = Vec::new();
        let mut add_reason = |r: &str| {
            if !escalate_reasons.iter().any(|x| x == r) {
                escalate_reasons.push(r.to_owned());
            }
        };
        if imgs {
            all_parts_high = false;
            add_reason("has_images");
        }
        if part_scopes.len() > 2 {
            all_parts_high = false;
            add_reason("multi_part_complex");
        }

        let mut best_model_hints_nodes: Vec<String> = Vec::new();

        for scope in &part_scopes {
            let ptxt = scope_text(&stem_sem, &html, scope);
            let geom_part_goal = geom
                .parts
                .iter()
                .find(|gp| &gp.scope == scope || (scope == "整题" && gp.scope == "整题"))
                .map(|gp| gp.goal.as_str());
            let mut sug_goal = infer_part_goal(&ptxt, &pred_domain, &qf.ast_motifs, geom_part_goal);

            // Aggregate k-NN part votes (domain-compatible neighbors).
            let mut knn_model_weight: HashMap<String, f64> = HashMap::new();
            let mut knn_model_count: HashMap<String, usize> = HashMap::new();
            let mut knn_goal_weight: HashMap<String, f64> = HashMap::new();
            let mut knn_neighbors_list: Vec<(f64, i64, String, String)> = Vec::new();
            let mut knn_total_weight = 0.0f64;
            let mut knn_total_count = 0usize;

            for &(sim, other_id) in &knn_ranked {
                let rf = &refs[&other_id];
                if !features::domains_compatible(&pred_domain, &rf.domain) {
                    continue;
                }
                // Prefer matching scope if multi-part, else first real part.
                let matched_part = rf
                    .parts
                    .iter()
                    .find(|(sc, _, _, _)| sc == scope)
                    .or_else(|| rf.parts.first());
                let Some((r_scope, r_mid, r_goal, _)) = matched_part else { continue; };
                if r_mid == "composite_unassigned" {
                    continue;
                }
                *knn_model_weight.entry(r_mid.clone()).or_default() += sim;
                *knn_model_count.entry(r_mid.clone()).or_default() += 1;
                *knn_goal_weight.entry(r_goal.clone()).or_default() += sim;
                knn_total_weight += sim;
                knn_total_count += 1;
                knn_neighbors_list.push((sim, other_id, r_scope.clone(), r_mid.clone()));
            }

            if sug_goal == "calculate" {
                if let Some((top_g, &top_gw)) = knn_goal_weight
                    .iter()
                    .max_by(|a, b| a.1.total_cmp(b.1).then_with(|| a.0.cmp(b.0)))
                {
                    if knn_total_weight > 0.0 && top_gw / knn_total_weight >= 0.70 && top_g != "unknown" {
                        sug_goal = top_g.clone();
                    }
                }
            }

            // Score every domain-compatible atomic model in the 120-model catalogue.
            let mut model_scores: Vec<(f64, &'static models::Model, Vec<String>)> = Vec::new();
            for m in models::catalogue() {
                if m.id == "composite_unassigned" {
                    continue;
                }
                if !features::domains_compatible(&pred_domain, &m.domain) {
                    continue;
                }
                let mut sigs = Vec::new();
                let (det_s, det_sigs) =
                    deterministic_model_signal(m, &ptxt, &stem_sem, &qf.ast_motifs, &geom_feats, &sug_goal);
                sigs.extend(det_sigs);

                let node_s = cidx.similarity(&prior_nodes, &m.curriculum_node_hints);
                if node_s >= 0.60 {
                    if let Some(best_n) = prior_nodes
                        .iter()
                        .max_by(|a, b| {
                            cidx.similarity(&[(*a).clone()], &m.curriculum_node_hints)
                                .total_cmp(&cidx.similarity(&[(*b).clone()], &m.curriculum_node_hints))
                        })
                    {
                        sigs.push(format!("node:{best_n}"));
                    }
                }

                let knn_w = knn_model_weight.get(&m.id).copied().unwrap_or(0.0);
                let knn_c = knn_model_count.get(&m.id).copied().unwrap_or(0);
                let knn_share = if knn_total_weight > 0.0 {
                    knn_w / knn_total_weight
                } else {
                    0.0
                };
                let avg_sim = if knn_c > 0 {
                    (knn_w / knn_c as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let knn_s = (knn_share * (0.45 + 0.55 * avg_sim)).clamp(0.0, 1.0);
                if knn_c > 0 {
                    sigs.push(format!("knn:{knn_c}/{knn_total_count}"));
                }

                // Weighted fusion: calibrated so high (>= 0.82) requires multi-view reinforcement.
                let mut total = det_s + 0.32 * node_s + 0.48 * knn_s;
                if !m.allowed_goals.is_empty() && !m.allowed_goals.iter().any(|g| g == &sug_goal) {
                    total *= 0.72;
                }
                let total = total.clamp(0.0, 0.99);
                if total >= 0.12 {
                    model_scores.push((total, m, sigs));
                }
            }
            model_scores.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));

            let (top_model_id, top_model_opt, conf, margin, knn_agree) =
                if let Some(&(s1, m1, _)) = model_scores.first() {
                    let s2 = model_scores.get(1).map(|x| x.0).unwrap_or(0.0);
                    let agree = if knn_total_count > 0 {
                        knn_model_count.get(&m1.id).copied().unwrap_or(0) as f64
                            / knn_total_count as f64
                    } else {
                        0.0
                    };
                    (m1.id.clone(), Some(m1), s1, (s1 - s2).max(0.0), agree)
                } else {
                    ("composite_unassigned".into(), None, 0.0, 0.0, 0.0)
                };

            if top_model_id == "composite_unassigned" {
                any_unassigned = true;
                all_parts_high = false;
                add_reason("unassigned_model");
            }
            min_part_conf = min_part_conf.min(conf);

            // Enforce allowed_goals on suggested_goal if top model is known and goal is generic.
            if let Some(tm) = top_model_opt {
                if !tm.allowed_goals.is_empty() && !tm.allowed_goals.iter().any(|g| g == &sug_goal) {
                    sug_goal = tm.allowed_goals[0].clone();
                }
                for h in &tm.curriculum_node_hints {
                    if !best_model_hints_nodes.contains(h) {
                        best_model_hints_nodes.push(h.clone());
                    }
                }
            }

            // Strict high-confidence gating checks per V3_CONTRACT Section 5.1.
            if conf < HIGH_CONFIDENCE_MIN {
                all_parts_high = false;
                add_reason("low_confidence");
            }
            if margin < HIGH_MARGIN_MIN {
                all_parts_high = false;
                add_reason("narrow_margin");
            }
            if knn_total_count < MIN_KNN_FOR_HIGH || knn_agree < HIGH_KNN_AGREEMENT_MIN {
                all_parts_high = false;
                add_reason("weak_knn_consensus");
            }

            let secondary: Vec<String> = model_scores
                .iter()
                .skip(1)
                .filter(|(s, m, _)| {
                    *s >= 0.50
                        && top_model_opt.is_none_or(|tm| m.family_id != tm.family_id)
                })
                .take(2)
                .map(|(_, m, _)| m.id.clone())
                .collect();

            let sug_task_kind = top_model_opt
                .map(|tm| match sug_goal.as_str() {
                    "definition" | "recall_properties" | "recognize" | "judge_true_false" => "concept",
                    "construct" => "construction",
                    "prove" => "proof",
                    _ => tm.task_kind.as_str(),
                })
                .unwrap_or("mixed");

            let sug_intents: Vec<String> = top_model_opt
                .map(|tm| tm.default_taxonomy_intents.clone())
                .unwrap_or_default();

            let sug_tags = suggest_technique_tags(&qf.ast_motifs, &geom_feats, &ptxt);

            let sug_part_nodes: Vec<String> = if let Some(tm) = top_model_opt {
                let matching: Vec<String> = prior_nodes
                    .iter()
                    .filter(|n| cidx.similarity(&[(*n).clone()], &tm.curriculum_node_hints) >= 0.65)
                    .cloned()
                    .collect();
                if !matching.is_empty() {
                    matching
                } else {
                    tm.curriculum_node_hints.iter().take(2).cloned().collect()
                }
            } else {
                prior_nodes.iter().take(2).cloned().collect()
            };

            let model_cands_json: Vec<Value> = model_scores
                .iter()
                .take(8)
                .map(|(sc, m, sigs)| {
                    json!({
                        "model_id": m.id,
                        "score": round4(*sc),
                        "signals": sigs,
                    })
                })
                .collect();

            let knn_json: Vec<Value> = knn_neighbors_list
                .iter()
                .take(5)
                .map(|(sim, nid, r_scope, r_mid)| {
                    json!({
                        "id": nid,
                        "scope": r_scope,
                        "model_id": r_mid,
                        "score": round4(*sim),
                    })
                })
                .collect();

            parts_out.push(json!({
                "scope": scope,
                "suggested_model_id": top_model_id,
                "suggested_secondary_models": secondary,
                "suggested_goal": sug_goal,
                "suggested_task_kind": sug_task_kind,
                "suggested_taxonomy_intents": sug_intents,
                "suggested_technique_tags": sug_tags,
                "suggested_part_curriculum_nodes": sug_part_nodes,
                "confidence_score": round4(conf),
                "margin": round4(margin),
                "knn_agreement": round4(knn_agree),
                "model_candidates": model_cands_json,
                "knn_neighbors": knn_json,
            }));
        }

        // Consolidate node_candidates (prior + kNN + top model hints).
        for hn in best_model_hints_nodes {
            let e = prior_node_scores.entry(hn).or_insert((0.0, "model_hint"));
            if 0.55 > e.0 {
                *e = (0.55, if e.1 == "lesson_prior" { "lesson_prior+ast" } else { "model_hint" });
            }
        }
        let mut node_cands: Vec<(String, f64, &'static str)> = prior_node_scores
            .into_iter()
            .filter(|(nid, _)| {
                cidx.kind_by_id
                    .get(nid)
                    .is_some_and(|k| !matches!(k.as_str(), "edition" | "volume"))
            })
            .map(|(nid, (sc, src))| (nid, sc, src))
            .collect();
        node_cands.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        node_cands.truncate(5);

        let chosen_nodes: Vec<String> = node_cands
            .iter()
            .filter(|(_, sc, _)| *sc >= 0.55)
            .take(3)
            .map(|(nid, _, _)| nid.clone())
            .collect();

        let (confidence_band, needs_llm) = if all_parts_high {
            ("high", false)
        } else if !any_unassigned && min_part_conf >= MEDIUM_CONFIDENCE_MIN {
            ("medium", true)
        } else {
            ("low", true)
        };

        items.push(json!({
            "id": qid,
            "source_key": source_key,
            "domain": pred_domain,
            "domain_confidence": domain_conf,
            "has_images": imgs,
            "curriculum_nodes": chosen_nodes,
            "node_candidates": node_cands.into_iter().map(|(nid, sc, src)| json!({
                "node_id": nid,
                "score": round4(sc),
                "source": src,
            })).collect::<Vec<_>>(),
            "confidence_band": confidence_band,
            "confidence_score": round4(min_part_conf),
            "needs_llm": needs_llm,
            "escalate_reasons": escalate_reasons,
            "parts": parts_out,
        }));
    }

    Ok(json!({
        "format": "math-bank-preclassify",
        "version": 1,
        "catalogue_version": models::seed().version,
        "thresholds": {
            "high_confidence_min": HIGH_CONFIDENCE_MIN,
            "high_margin_min": HIGH_MARGIN_MIN,
            "high_knn_agreement_min": HIGH_KNN_AGREEMENT_MIN,
            "medium_confidence_min": MEDIUM_CONFIDENCE_MIN,
        },
        "items": items,
    }))
}

impl Workspace {
    pub fn retrieval_preclassify(&self, ids: &[i64]) -> Result<Value, CoreError> {
        let db = self.connection()?;
        run(&db, ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_text_aligns_byte_offsets_with_mathml_render() {
        let html = "<p>在△ABC中，已知 <math><mfrac><mrow><mi>A</mi><mi>B</mi><mo>+</mo><mi>B</mi><mi>C</mi></mrow><mn>2</mn></mfrac><mo>=</mo><mn>5</mn></math>。</p><p>（1）求证：△ABC≌△DEF；</p><p>（2）用尺规作图作出线段AB的垂直平分线，保留作图痕迹。</p>";
        let stem_sem = semantic_text(html);
        let p1 = scope_text(&stem_sem, html, "第（1）问");
        let p2 = scope_text(&stem_sem, html, "第（2）问");
        assert!(p1.contains("求证") && !p1.contains("尺规作图"), "p1={p1:?}");
        assert!(p2.contains("尺规作图") && !p2.contains("求证"), "p2={p2:?}");
    }
}
