//! Teacher-facing controlled model catalogue (V3 `version=2`, 120 models, 4 domains,
//! 34 taxonomy intents, 60 technique tags), with 100% backward-compatible V2 legacy resolution.
use super::{Part, Profile, features, invalid};
use crate::{
    CoreError,
    geometry_evidence::{Decision, TermIntent},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::OnceLock,
};

fn default_auto_pair_policy() -> String {
    "never".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub label_zh: String,
    pub domain: String,
    #[serde(default)]
    pub family_id: String,
    #[serde(default)]
    pub task_kind: String,
    #[serde(default)]
    pub curriculum_node_hints: Vec<String>,
    #[serde(default, alias = "taxonomy_intents")]
    pub default_taxonomy_intents: Vec<String>,
    #[serde(default)]
    pub allowed_goals: Vec<String>,
    #[serde(default = "default_auto_pair_policy")]
    pub auto_pair_policy: String,
    #[serde(default)]
    pub auto_pair_default: bool,
    /// Absent in older catalogues means no unjudged browsing, not permission.
    #[serde(default)]
    pub allow_unjudged_reference: bool,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub legacy_aliases: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ModelsSeed {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub domains: Vec<String>,
    #[serde(default)]
    pub task_kinds: Vec<String>,
    #[serde(default)]
    pub auto_pair_policies: Vec<String>,
    #[serde(default)]
    pub canonical_goals: Vec<String>,
    #[serde(default)]
    pub concept_goals: Vec<String>,
    #[serde(default)]
    pub goal_aliases: BTreeMap<String, String>,
    #[serde(default)]
    pub taxonomy_intents: Vec<String>,
    #[serde(default)]
    pub technique_tags: Vec<String>,
    pub models: Vec<Model>,
}

pub const UNJUDGED_REFERENCE_LIMIT: usize = 3;

pub const TAXONOMY_INTENTS: &[&str] = &[
    // Original 8 (100% preserved)
    "perpendicular_property",
    "angle_property",
    "angle_test",
    "hl",
    "congruence_test",
    "isosceles_property",
    "parallelogram_property",
    "parallelogram_test",
    // Geometry +13
    "perpendicular_test",
    "isosceles_test",
    "equilateral_property",
    "symmetry_transform",
    "shortest_path",
    "pythagoras_theorem",
    "pythagoras_converse",
    "special_quad_property",
    "special_quad_test",
    "line_angle_relation",
    "area_method",
    "compass_draw",
    "circle_similarity_trig",
    // Algebra +10
    "number_arithmetic",
    "exponent_notation",
    "polynomial_manipulation",
    "algebraic_identity",
    "factorization_method",
    "fraction_manipulation",
    "radical_manipulation",
    "equation_inequality_solve",
    "function_analysis",
    "algebraic_modeling",
    // Statistics +3
    "data_chart_survey",
    "statistical_measures",
    "probability_reasoning",
];

pub const ATTRIBUTION_SOURCES: &[&str] = &["local_rule", "llm_inline", "llm_audit", "manual"];

struct ModelIndex {
    seed: ModelsSeed,
    by_exact: HashMap<String, usize>,
    by_legacy: HashMap<String, usize>,
    intents_set: BTreeSet<String>,
    tags_set: BTreeSet<String>,
}

fn index() -> &'static ModelIndex {
    static IDX: OnceLock<ModelIndex> = OnceLock::new();
    IDX.get_or_init(|| {
        let seed: ModelsSeed = serde_json::from_str(include_str!(
            "../../../../content/retrieval.models.seed.json"
        ))
        .expect("retrieval.models.seed.json");
        let mut by_exact = HashMap::with_capacity(seed.models.len());
        let mut by_legacy = HashMap::new();
        for (i, m) in seed.models.iter().enumerate() {
            by_exact.insert(m.id.clone(), i);
            for alias in &m.legacy_aliases {
                by_legacy.insert(alias.clone(), i);
            }
        }
        let intents_set = seed.taxonomy_intents.iter().cloned().collect();
        let tags_set = seed.technique_tags.iter().cloned().collect();
        ModelIndex {
            seed,
            by_exact,
            by_legacy,
            intents_set,
            tags_set,
        }
    })
}

pub fn seed() -> &'static ModelsSeed {
    &index().seed
}

pub fn catalogue() -> &'static Vec<Model> {
    &index().seed.models
}

pub fn get_exact(id: &str) -> Option<&'static Model> {
    let idx = index();
    idx.by_exact.get(id).map(|&i| &idx.seed.models[i])
}

/// Canonical lookup with deterministic V2 `legacy_aliases` fallback.
pub fn get(id: &str) -> Option<&'static Model> {
    let idx = index();
    idx.by_exact
        .get(id)
        .or_else(|| idx.by_legacy.get(id))
        .map(|&i| &idx.seed.models[i])
}

pub fn is_legacy_alias(id: &str) -> bool {
    let idx = index();
    !idx.by_exact.contains_key(id) && idx.by_legacy.contains_key(id)
}

pub fn valid_taxonomy_intent(intent: &str) -> bool {
    index().intents_set.contains(intent)
}

pub fn valid_technique_tag(tag: &str) -> bool {
    index().tags_set.contains(tag)
}

pub(super) fn normalize_input(raw: &mut Value) -> Result<(), CoreError> {
    let version = raw["version"].as_u64().unwrap_or(0);
    if version != 2 && version != 3 {
        return Ok(());
    }
    let entries = raw["entries"]
        .as_array_mut()
        .ok_or_else(|| invalid("缺少entries"))?;
    for p in entries {
        let p = p.as_object_mut().ok_or_else(|| invalid("描述须为对象"))?;
        if version == 2 {
            if p.get("semantic_version").is_some_and(|v| v != 2)
                || p.get("quality_version").is_some_and(|v| v != 1)
            {
                return Err(invalid("V2必须使用语义版本2与质量门禁1"));
            }
            p.insert("semantic_version".into(), json!(2));
            p.insert("quality_version".into(), json!(1));
        } else {
            if p.get("semantic_version").is_some_and(|v| v != 3) {
                return Err(invalid("V3必须使用语义版本3"));
            }
            let qv = p.get("quality_version").and_then(Value::as_u64);
            if let Some(q) = qv {
                if !matches!(q, 1 | 2) {
                    return Err(invalid("V3质量门禁版本必须为1或2"));
                }
            } else {
                p.insert("quality_version".into(), json!(2));
            }
            p.insert("semantic_version".into(), json!(3));
        }
        for key in ["entities", "facts", "anchors", "reasons"] {
            p.entry(key).or_insert(json!([]));
        }
        if let Some(parts) = p.get_mut("parts").and_then(Value::as_array_mut) {
            for part in parts {
                let part = part.as_object_mut().ok_or_else(|| invalid("分问须为对象"))?;
                for key in ["conditions", "routes"] {
                    part.entry(key).or_insert(json!([]));
                }
            }
        }
    }
    Ok(())
}

/// Deterministic normalization of all legacy/alias goals to the 20-value V3 canonical enum.
pub fn normalize_goal(g: &str) -> &str {
    match g {
        "find_length" => "length",
        "find_angle" => "angle",
        "find_area" => "area",
        "find_perimeter" => "perimeter",
        "find_coordinate" => "coordinate",
        "max" | "maximize" | "min" | "minimize" | "min_area" | "min_perimeter" => "extremum",
        "factor_identity" => "factor",
        _ => g,
    }
}

pub fn valid_goal(s: &str) -> bool {
    matches!(
        normalize_goal(s),
        "calculate"
            | "solve"
            | "factor"
            | "parameter"
            | "domain"
            | "prove"
            | "construct"
            | "length"
            | "angle"
            | "area"
            | "perimeter"
            | "coordinate"
            | "min_path"
            | "extremum"
            | "model"
            | "definition"
            | "recall_properties"
            | "recognize"
            | "judge_true_false"
            | "unknown"
    )
}

pub fn effective_task_kind<'a>(part: &Part, model: &'a Model) -> &'a str {
    match normalize_goal(&part.goal) {
        "definition" | "recall_properties" | "recognize" | "judge_true_false" => "concept",
        "construct" => "construction",
        "prove" => "proof",
        _ => {
            if model.task_kind.is_empty() {
                "procedural"
            } else {
                model.task_kind.as_str()
            }
        }
    }
}

/// Hard concept/task-kind firewall per V3_CONTRACT Section 2.2 (checked at bound part scopes).
pub fn concept_firewall_blocks(tier: &str, goal_a: &str, goal_b: &str) -> bool {
    if !matches!(tier, "equivalent" | "variant") {
        return false;
    }
    let ga = normalize_goal(goal_a);
    let gb = normalize_goal(goal_b);
    let is_mem = |g: &str| matches!(g, "definition" | "recall_properties");
    let is_rec = |g: &str| matches!(g, "recognize" | "judge_true_false");
    let is_concept = |g: &str| is_mem(g) || is_rec(g);
    if is_mem(ga) != is_mem(gb) {
        return true;
    }
    if tier == "equivalent" && is_concept(ga) != is_concept(gb) {
        return true;
    }
    if tier == "variant"
        && ((is_rec(ga) && matches!(gb, "prove" | "construct" | "model"))
            || (is_rec(gb) && matches!(ga, "prove" | "construct" | "model")))
    {
        return true;
    }
    false
}

pub(super) fn validate(p: &Profile, sidecar_version: u32) -> Result<(), CoreError> {
    let valid_ver = match sidecar_version {
        2 => p.semantic_version == 2 && p.quality_version == 1,
        3 => p.semantic_version == 3 && matches!(p.quality_version, 1 | 2),
        _ => false,
    };
    let domain_ok = if p.status == "usable" {
        matches!(
            p.domain.as_str(),
            "geometry" | "algebra" | "statistics" | "mixed"
        )
    } else {
        matches!(
            p.domain.as_str(),
            "geometry" | "algebra" | "statistics" | "mixed" | "unknown"
        )
    };
    if !valid_ver || !domain_ok {
        return Err(invalid("V2/V3领域或门禁版本无效"));
    }
    if p.status == "usable" && p.parts.is_empty() {
        return Err(invalid("可用V2/V3描述缺少分问归属"));
    }
    if p.curriculum_nodes.len() > 20 {
        return Err(invalid("教材节点数量超出上限"));
    }
    let is_v3 = sidecar_version == 3;
    for part in &p.parts {
        if let Some(intents) = &part.taxonomy_intents {
            if intents.iter().collect::<BTreeSet<_>>().len() != intents.len()
                || intents.iter().any(|i| !valid_taxonomy_intent(i))
            {
                return Err(invalid("未知或重复的分问词条意图"));
            }
        }
        if !part.technique_tags.is_empty() {
            let unique_tags: BTreeSet<_> = part.technique_tags.iter().collect();
            if unique_tags.len() != part.technique_tags.len()
                || part.technique_tags.len() > 6
                || part.technique_tags.iter().any(|t| !valid_technique_tag(t))
            {
                return Err(invalid("分问技巧标签重复、过多或不在受控词表中"));
            }
        }
        if !part.part_curriculum_nodes.is_empty() {
            let unique_pnodes: BTreeSet<_> = part.part_curriculum_nodes.iter().collect();
            if unique_pnodes.len() != part.part_curriculum_nodes.len()
                || part.part_curriculum_nodes.len() > 8
                || part.part_curriculum_nodes.iter().any(|id| {
                    !crate::curriculum::seed()
                        .iter()
                        .any(|n| &n.id == id && !matches!(n.kind.as_str(), "edition" | "volume"))
                })
            {
                return Err(invalid("分问教材节点不存在、重复、过多或层级过宽"));
            }
        }
        if let Some(src) = &part.attribution_source {
            if !ATTRIBUTION_SOURCES.contains(&src.as_str()) {
                return Err(invalid("分问归属来源枚举无效"));
            }
        }
        let m = part
            .model_id
            .as_deref()
            .and_then(|id| if is_v3 { get_exact(id) } else { get(id) })
            .ok_or_else(|| invalid("未知核心模型"))?;
        if m.domain != "mixed" && p.domain != "mixed" && m.domain != p.domain {
            return Err(invalid("模型与领域不一致"));
        }
        if !super::text(&part.solution_summary)
            || part.solution_summary.chars().count() > 400
            || part.goal == "unknown" && p.status == "usable"
        {
            return Err(invalid("V2/V3须提供明确任务和一句解法摘要"));
        }
        let norm_goal = normalize_goal(&part.goal);
        if is_v3
            && p.status == "usable"
            && !m.allowed_goals.is_empty()
            && !m.allowed_goals.iter().any(|g| g == norm_goal)
        {
            return Err(invalid(format!(
                "V3分问目标 {norm_goal} 不在模型 {} 的允许目标集合内",
                m.id
            )));
        }
        let secondary: BTreeSet<_> = part.secondary_models.iter().collect();
        if secondary.len() != part.secondary_models.len()
            || secondary.len() > 2
            || secondary.iter().any(|id| {
                let resolved = if is_v3 { get_exact(id) } else { get(id) };
                resolved.is_none()
                    || resolved.is_some_and(|rm| rm.id == m.id)
                    || id.as_str() == "composite_unassigned"
            })
        {
            return Err(invalid("次要模型须为0至2个不同的有效模型"));
        }
        if part
            .anchors
            .iter()
            .any(|id| !super::anchors().as_array().unwrap().iter().any(|a| a["id"] == *id))
        {
            return Err(invalid("未知教材锚点"));
        }
    }
    Ok(())
}

fn goal(g: &str) -> &str {
    normalize_goal(g)
}

pub(crate) fn is_concept_only(p: &Profile) -> bool {
    !p.parts.is_empty() && p.parts.iter().all(|x| features::is_concept_goal(&x.goal))
}

pub(crate) fn shares_compatible_primary_model_and_goal(a: &Profile, b: &Profile) -> bool {
    a.parts.iter().any(|x| {
        let Some(ma) = x
            .model_id
            .as_deref()
            .and_then(get)
            .filter(|m| m.id != "composite_unassigned")
        else {
            return false;
        };
        b.parts.iter().any(|y| {
            let Some(mb) = y.model_id.as_deref().and_then(get) else {
                return false;
            };
            mb.id == ma.id && features::goal_similarity(&x.goal, &y.goal) > 0.0
        })
    })
}

pub(super) fn compare(a: &Profile, b: &Profile, automatic: bool) -> Option<Decision> {
    compare_filtered(a, b, automatic, &|_, _| true)
}

pub(super) fn compare_filtered(
    a: &Profile,
    b: &Profile,
    automatic: bool,
    allowed: &impl Fn(&str, &str) -> bool,
) -> Option<Decision> {
    if a.semantic_version < 2
        || b.semantic_version < 2
        || !features::domains_compatible(&a.domain, &b.domain)
    {
        return None;
    }
    let cidx = features::curriculum_index();
    let mut best = None;
    for x in &a.parts {
        for y in &b.parts {
            if !allowed(&x.scope, &y.scope) {
                continue;
            }
            let mx = x.model_id.as_deref().and_then(get)?;
            let my = y.model_id.as_deref().and_then(get)?;
            if mx.id == "composite_unassigned" || my.id == "composite_unassigned" {
                continue;
            }
            let same = mx.id == my.id;
            // Secondary labels are recall hints, not proof of a shared main method.
            if !same {
                continue;
            }
            let compatible = goal(&x.goal) == goal(&y.goal);
            if automatic {
                if !(same && compatible && mx.auto_pair_default) {
                    continue;
                }
                if concept_firewall_blocks("variant", &x.goal, &y.goal) {
                    continue;
                }
                if cidx.forward_grade_violation(
                    features::effective_curriculum_nodes(x, a),
                    features::effective_curriculum_nodes(y, b),
                ) {
                    continue;
                }
            } else if !(mx.allow_unjudged_reference && compatible) {
                continue;
            }
            let whole = a.parts.len() == 1
                && b.parts.len() == 1
                && x.scope == "整题"
                && y.scope == "整题";
            let key = (same, compatible, whole);
            let reason = if automatic {
                format!("共同解题模型：{}；目标相同（制包自检归属）", mx.label_zh)
            } else {
                format!(
                    "未精判同模型浏览：{}；目标相同（{}）；尚未逐对核验条件与解法",
                    mx.label_zh,
                    goal_label(&x.goal)
                )
            };
            let d = Decision {
                eligible: automatic,
                conflict: false,
                reason,
                original_scope: x.scope.clone(),
                candidate_scope: y.scope.clone(),
                match_kind: if !automatic {
                    "related"
                } else if whole {
                    "whole_variant"
                } else {
                    "part_variant"
                }
                .into(),
            };
            if best.as_ref().is_none_or(|(k, _)| key > *k) {
                best = Some((key, d));
            }
        }
    }
    best.map(|(_, d)| d)
}

pub fn goal_label(s: &str) -> &str {
    match normalize_goal(s) {
        "judge_true_false" => "判断命题真假",
        "extremum" => "求最值",
        "solve" => "解方程或不等式",
        "factor" => "分解因式",
        _ => crate::geometry_evidence::goal_label(goal(s)),
    }
}

pub(super) fn term_support(p: &Profile, term: &str) -> Option<Vec<String>> {
    let intent = match crate::geometry_evidence::term_intent(term)? {
        TermIntent::PerpendicularProperty => "perpendicular_property",
        TermIntent::AngleProperty => "angle_property",
        TermIntent::AngleTest => "angle_test",
        TermIntent::Hl => "hl",
        TermIntent::CongruenceTest => "congruence_test",
        TermIntent::IsoscelesProperty => "isosceles_property",
        TermIntent::ParallelogramProperty => "parallelogram_property",
        TermIntent::ParallelogramTest => "parallelogram_test",
    };
    Some(
        p.parts
            .iter()
            .filter(|part| {
                part.taxonomy_intents
                    .as_ref()
                    .map(|v| v.iter().any(|i| i == intent))
                    .unwrap_or_else(|| {
                        part.model_id
                            .as_deref()
                            .and_then(get)
                            .is_some_and(|m| m.default_taxonomy_intents.iter().any(|i| i == intent))
                    })
            })
            .map(|p| p.scope.clone())
            .collect(),
    )
}
