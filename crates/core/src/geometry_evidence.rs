//! Conservative, deterministic geometry evidence. No source catalog or identity enters this module.
mod relations;
use relations::Relations;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, sync::LazyLock};
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Profile {
    pub geometry: bool,
    pub parts: Vec<Part>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Part {
    pub scope: String,
    pub goal: String,
    pub features: BTreeSet<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Decision {
    pub eligible: bool,
    pub conflict: bool,
    pub reason: String,
    pub original_scope: String,
    pub candidate_scope: String,
    pub match_kind: String,
}
fn has(s: &str, p: &'static str) -> bool {
    static CACHE: LazyLock<std::sync::Mutex<std::collections::HashMap<&'static str, Regex>>> =
        LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut cache = CACHE.lock().expect("geometry rules");
    cache
        .entry(p)
        .or_insert_with(|| Regex::new(p).expect("geometry rule"))
        .is_match(s)
}
pub fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '＝' => '=',
            '＋' => '+',
            '－' => '-',
            '，' => ',',
            '⟂' => '⊥',
            _ => c,
        })
        .collect::<String>().replace("中垂线", "垂直平分线")
}
fn algebra_task(s: &str) -> bool {
    algebra_core(s) || has(
        s,
        r"函数|方程|不等式|因式分解|分解因式|十字相乘|整式|分式|二次根式|先化简|计算|抛物线|直线.{0,10}y=|单价|购买|售价|利润",
    )
}
fn algebra_core(s: &str) -> bool {
    has(s, r"因式分解|分解因式|十字相乘|化简.{0,6}求值|恒等式|数学等式|不同的方法.{0,10}面积|用含.{0,12}的式子表示|并化简|(?:验证|说明).{0,12}(?:关系式|等式)|关系式.{0,32}验证")
        || (has(s, r"三边长.{0,12}[a-z].{0,12}[a-z]")
            && has(s, r"[a-z][+\-0-9a-z²³^]+=[a-z0-9][+\-0-9a-z²³^]*")
            && has(s, r"[a-z][a-z]|[a-z][²³^]"))
}
pub fn is_geometry(s: &str) -> bool {
    if algebra_core(s) { return false; }
    // A coordinate background does not turn a function/equation exercise into geometry.
    has(
        s,
        r"三角形|四边形|矩形|菱形|正方形|梯形|多边形|圆心|切线|圆周|轴对称|关于.{0,12}对称|对称的点|折叠|平行线|垂直|垂足|勾股|[△∠⊥∥]|两岸|河岸|[点线]对称|距离之和最短|立方体|展开图|圆锥|圆柱|斜坡|夹角.{0,12}水平|正[东西].{0,20}正[南北]|正[南北].{0,20}正[东西]|楼顶.{0,12}绳",
    ) || has(s, r"平面直角坐标系|直角坐标系") && !algebra_task(s)
}

fn affirmative_givens(text: &str) -> String {
    // Prefix negations may enumerate comma-separated points. Postfix negations
    // remove their complete clause, including the entity before "不重合".
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(
        r"(?:不与|不在)[^;；。?？)）]*(?:重合|相交)|(?:不与|不在|不取|不经过|并非|并未|既不|不是|不为|非)[^;；。?？)）]*"
    ).unwrap());
    static POSTFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(
        r"[^,，;；。?？(（)）]*(?:不重合|不相交|不垂直|不平行|不相等|不等于|不成立|不正确|不属实|说法有误|说法不对|为假|是错误的|中点不是)[^,，;；。?？(（)）]*"
    ).unwrap());
    PREFIX.replace_all(&POSTFIX.replace_all(text, " "), " ").replace("直角坐标系", "坐标系")
}
fn median_altitude_task(givens:&str, conclusion:&str)->bool {
    Relations::parse(givens).proves_median_altitude(&Relations::parse(conclusion))
}
/// An auxiliary bisector used only by a later construction must not provide the
/// current angle task's evidence. Retain it if its auxiliary points participate in
/// the target or a non-numeric condition outside their own definition.
fn relevant_angle_givens(givens:&str, task:&str)->String {
    static AUX:LazyLock<Regex>=LazyLock::new(||Regex::new(r"垂直平分线([A-Z]{2})[^,；;。]*").unwrap());
    static NUMERIC:LazyLock<Regex>=LazyLock::new(||Regex::new(r"[A-Z]{2}=[0-9.]+").unwrap());
    let mut cleaned=givens.to_owned();
    for c in AUX.captures_iter(givens) {
        let names=&c[1];if names.chars().any(|p|task.contains(p)){continue;}
        let without=givens.replace(&c[0]," ");
        static CONNECT:LazyLock<Regex>=LazyLock::new(||Regex::new(r"连接[A-Z]{2}(?:[,、和及与][A-Z]{2})*").unwrap());
        let without=CONNECT.replace_all(&without," ");
        let used=without.split([',','；',';','。']).any(|clause| {
            !clause.starts_with("连接") && !clause.starts_with("交")
                && names.chars().any(|p| NUMERIC.replace_all(clause," ").contains(p))
        });
        if !used { cleaned=cleaned.replace(&c[0]," "); }
    }
    cleaned
}
fn part(text: &str, task: &str, scope: String) -> Part {
    // Shared context contributes givens only; the task belongs to this subquestion.
    let task_text = compact(task).replace("计算","求").replace("算出","求");
    let s = task_text.as_str();
    let target = s
        .rfind("则")
        .map(|i| &s[i..])
        .or_else(|| s.rfind("求").map(|i| &s[i..]))
        .unwrap_or(&s);
    let goal = if has(&s, r"最小|最短|最少|最小值") {
        if has(&s, r"面积.{0,8}最小|面积的最小") {
            "min_area"
        } else {
            "min_path"
        }
    } else if has(&s, r"最大|最长") {
        "maximize"
    } else if has(&s, r"求证|证明|试证|说明理由|数量关系|位置关系") {
        "prove"
    } else if has(&s, r"作出|画出|作图|画图|设计.{0,4}路线") {
        "construct"
    } else if has(target, r"坐标为|坐标是|求.{0,12}坐标|写出.{0,12}坐标") {
        "coordinate"
    } else if has(target, r"求.{0,12}周长|周长为|周长是|周长的") {
        "perimeter"
    } else if has(target, r"面积为|面积是|求.{0,12}面积") {
        "area"
    } else if has(target, r"求.{0,12}长|长为|长是|长度|[A-Z]{2}(?:[＋+][A-Z]{2})+的值|求[A-Z]{2}(?:[。.?？；;]|$)") {
        "length"
    } else if has(target, r"度数|求.{0,8}∠|∠[A-Z0-9]+的大小|角[的大小]{0,3}[为是]") {
        "angle"
    } else if has(&s, r"下列.{0,16}图形|轴对称的是|全等的是") {
        "recognize"
    } else {
        "unknown"
    };
    let s = compact(text);
    // Only affirmative givens contribute structural evidence. A desired conclusion is
    // a target, not a proven fact; uncertain/negative clauses are conservatively omitted.
    static ASK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"求证|试证|证明|则|求|计算|算出|下列|判断|探究").unwrap());
    // Resolve truth-negation before task splitting: “中点的判断不属实”
    // contains a task-like verb, but the complete clause is denied.
    let affirmative = affirmative_givens(&s);
    let givens = ASK.find(&affirmative).map(|m|&affirmative[..m.start()]).unwrap_or(&affirmative).to_owned();
    let givens = if goal=="angle" { relevant_angle_givens(&givens, &task_text) } else { givens };
    let relations=Relations::parse(&givens);
    let mut features = BTreeSet::new();
    for (name, pattern) in [
        ("moving", r"动点|任意一点|任一点|(?:边|线段?|射线|直线)[A-Za-z0-9_'′]{0,12}(?:边)?上(?:自由)?(?:运动|移动|滑动)|上(?:自由)?(?:移动|滑动)|沿(?:边|线段|射线|直线)[A-Za-z0-9_'′]{1,12}(?:自由)?(?:运动|移动|滑动)"),
        ("midpoint", r"中点|中位线|(?:^|的|为|是|三角形)中线"),
        ("midline", r"中位线|分别.{0,12}(?:两边|三边|四条边).{0,4}中点"),
        ("altitude", r"高[A-Z]{2}|高为|为高|作.{0,8}垂线|垂足"),
        ("perpendicular", r"垂直|⊥|直角|Rt△|90°"),
        ("parallel", r"平行|∥"),
        ("fold", r"折叠|翻折"),
        ("reflection", r"轴对称|对称点|反射"),
        ("equilateral", r"等边三角形"),
        ("isosceles", r"等腰三角形"),
        ("parallelogram", r"平行四边形"),
        ("rectangle", r"矩形"),
        ("rhombus", r"菱形"),
        ("square", r"正方形"),
        ("angle_bisector", r"角平分线|平分.{0,4}角"),
        ("perpendicular_bisector", r"垂直平分线"),
        ("diagonals", r"对角线"),
        ("coordinate", r"坐标"),
        ("circle", r"圆心|圆周|切线|半径|直径"),
        ("solid", r"立方体|长方体|圆锥|圆柱|展开图"),
        ("congruence", r"全等|≌"),
        ("hl", r"(?:^|[^A-Za-z])HL(?:[^A-Za-z]|$)|斜边.{0,4}直角边"),
        ("equal_segments", r"[A-Z]{2}=[A-Z]{2}"),
        ("length_sum", r"距离之和|周长|[A-Z]{2}\+[A-Z]{2}|路径|路程"),
    ] {
        if has(&givens, pattern) {
            features.insert(name.to_owned());
        }
    }
    if !relations.midpoints.is_empty() {features.insert("midpoint".into());}
    if !relations.equal.is_empty() {features.insert("equal_segments".into());}
    if !relations.perpendicular.is_empty() {features.insert("perpendicular".into());}
    if !relations.parallel.is_empty() {features.insert("parallel".into());}
    if features.contains("moving") {
        if has(&givens,r"(?:沿|在)射线") {features.insert("motion_domain:ray".into());}
        if has(&givens,r"(?:沿|在)直线") {features.insert("motion_domain:line".into());}
    }
    // Task direction belongs to a part. A named shape in a definition, a reverse
    // criterion or an area formula is not evidence that its properties are used.
    if has(&s,r"叫作|称为|定义|用.{0,4}表示") {features.insert("role:definition".into());}
    if has(&s,r"棋盘|分割.{0,12}全等图形|划分.{0,12}全等图形") && !has(&s,r"三角形|△") { features.insert("role:nontriangle_congruence".into()); }
    if has(&s,r"等腰直角") && has(&s,r"全等|≌|≅") && has(&s,r"一线三|全等结构|转化成.{0,10}全等|数量关系") {features.insert("role:congruence_background".into());}
    if algebra_core(&s) || has(&s,r"面积为S.{0,25}底边.{0,15}高为h") {features.insert("role:algebra".into());}
    if has(&task_text,r"全等|≌|≅|SSS|SAS|ASA|AAS")
        && has(&task_text,r"判定|添加.{0,8}条件|全等.{0,8}(?:条件|方法)|(?:证明|判断).{0,20}(?:全等|≌|≅)") {
        features.insert("role:criterion".into());
    }
    if has(&task_text,r"(?:使|确定|判定|证明|求证|就是|依据).{0,35}平行四边形|的四边形是平行四边形|画平行四边形") {
        features.insert("role:parallelogram_test".into());
    }
    if has(&task_text,r"(?:判定|确定|使|证明|求证).{0,25}等腰三角形") {features.insert("role:isosceles_test".into());}
    if features.contains("hl") || relations.hl_application(&givens,&task_text)
        || has(&givens,r"三角尺.{0,40}角平分线") && has(&givens,r"分别.{0,40}垂线") {
        features.insert("role:hl_only".into());
    }
    if features.contains("parallelogram") && features.contains("diagonals") && !relations.perpendicular.is_empty() {
        features.insert("diagonal_perpendicular".into());
    }
    if features.contains("moving") && features.contains("reflection") {
        features.insert("moving_reflection".into());
    }
    if has(&givens, r"等腰(?:直角三角形|Rt△|Rt三角形)") {
        features.insert("isosceles_right".into());
    }
    if givens.contains("桥") && has(&givens, r"河岸|两岸|两条河") {
        features.insert("fixed_bridge".into());
    }
    if features.contains("equilateral")
        && (features.contains("altitude") || features.contains("angle_bisector"))
    {
        features.insert("symmetry_axis".into());
    }
    // Bind the given fixed segment to the explicitly named pair of moving points.
    static MOVING_PAIR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"点([A-Z])[,、和与]([A-Z]).{0,30}(?:动点|(?:边|线段?)[A-Z0-9_'′]{0,12}(?:边)?上(?:自由)?(?:运动|移动|滑动)|上(?:自由)?(?:移动|滑动)|沿(?:边|线段)[A-Z0-9_'′]{2,12}(?:自由)?(?:运动|移动|滑动))").unwrap());
    for c in MOVING_PAIR.captures_iter(&givens) {
        let pair = format!("{}{}=", &c[1], &c[2]);
        let reverse = format!("{}{}=", &c[2], &c[1]);
        if [&pair, &reverse].iter().any(|name| {
            givens.split_once(name.as_str())
                .is_some_and(|(_, value)| value.starts_with(|c: char| c.is_ascii_digit()))
        }) {
            features.insert("fixed_moving_segment".into());
        }
    }
    if goal == "prove" {
        // These are desired conclusions, never affirmative givens. Keep them in a
        // separate namespace used only for task compatibility, not evidence counts.
        let conclusion = ASK.find(&task_text).map(|m| &task_text[m.start()..]).unwrap_or(&task_text);
        let conclusion = conclusion.split("提示").next().unwrap_or(conclusion);
        let kind = if has(conclusion, r"[A-Z]{2}=2[A-Z]{2}|2倍|两倍") { "double_length" }
            else if has(conclusion,r"角平分线|平分.{0,4}角") { "angle_bisector" }
            else if has(conclusion, r"⊥|垂直") { "perpendicular" }
            else if has(conclusion, r"全等|≌|≅") { "congruence" }
            else if has(conclusion,r"平行四边形") { "parallelogram" }
            else if has(conclusion, r"三角形.{0,5}(?:为|是)|等腰|等边|直角三角形") { "triangle_type" }
            else if has(conclusion, r"数量关系|[A-Z]{2}=[A-Z]{2}|[A-Z]{2}\+[A-Z]{2}") { "segment_relation" }
            else { "unknown" };
        features.insert(format!("target:{kind}"));
        if kind=="perpendicular" && median_altitude_task(&givens,conclusion){features.insert("median_altitude".into());}
    }
    Part {
        scope,
        goal: goal.into(),
        features,
    }
}
fn without_choices(text:&str,q:&Value)->String {
    use crate::export_tree::{self,Node,Tree};
    fn walk(n:&Node,removed:&mut bool)->String {
        if n.has_class("options") || n.has_class("option") || n.has_class("choices") || n.has_class("choice") { *removed=true;return String::new(); }
        if export_tree::SKIP_TAGS.contains(&n.tag.as_str()) || n.tag=="img" || n.has_class("figure-caption"){return String::new();}
        let mut s=n.children.iter().map(|ch|match ch{Tree::Text(t)=>t.clone(),Tree::Element(n)=>walk(n,removed)}).collect::<String>();
        if export_tree::BLOCK_TAGS.contains(&n.tag.as_str()){s.push('；');} s
    }
    let htmls=q["pages"].as_array().filter(|p|!p.is_empty()).map(|p|p.iter().filter_map(|p|p["html"].as_str()).collect::<Vec<_>>()).unwrap_or_else(||vec![q["stem_html"].as_str().unwrap_or("")]);
    let mut removed=false;let source=htmls.iter().map(|h|walk(&export_tree::parse(h),&mut removed)).collect::<String>();
    let text=if removed{source}else{text.to_owned()};
    static OPTIONS:LazyLock<Regex>=LazyLock::new(||Regex::new(r"(?:^|[\s；;。])A[.．、)）].*B[.．、)）]").unwrap());
    OPTIONS.find(&text).map(|m|text[..m.start()].to_owned()).unwrap_or(text)
}
pub fn analyze(text: &str, q: &Value) -> Profile {
    let whole_text = compact(text);
    let text = without_choices(text,q);
    let s = compact(&text);
    let visual = q["stem_html"].as_str().is_some_and(|s| s.contains("<img"))
        || q["pages"].as_array().is_some_and(|pages| {
            pages
                .iter()
                .any(|p| p["html"].as_str().is_some_and(|s| s.contains("<img")))
        });
    let geometry = is_geometry(&s) || (!algebra_task(&s) && (visual || is_geometry(&whole_text)));
    let scopes = crate::practice_matching::original_scopes(q);
    if scopes.len() == 1 && scopes[0] == "整题" {
        return Profile {
            geometry,
            parts: vec![part(&s, &s, "整题".into())],
        };
    }
    static MARK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[（(]([1-9][0-9]?)[）)]").unwrap());
    let mut starts = Vec::new();
    let mut seen = BTreeSet::new();
    for c in MARK.captures_iter(&s) {
        let m = c.get(0).unwrap();
        let scope = format!("第（{}）问", &c[1]);
        let prefix = &s[..m.start()];
        if scopes.contains(&scope)
            && !prefix.ends_with("根据")
            && !prefix.ends_with('由')
            && seen.insert(scope.clone())
        {
            starts.push((m.start(), m.end(), scope));
        }
    }
    if starts.is_empty() {
        return Profile {
            geometry,
            parts: vec![Part {
                scope: "整题".into(),
                goal: "unknown".into(),
                features: BTreeSet::new(),
            }],
        };
    }
    let context = &s[..starts[0].0];
    let parts = starts
        .iter()
        .enumerate()
        .map(|(i, (_, end, scope))| {
            let task = &s[*end..starts.get(i + 1).map(|x| x.0).unwrap_or(s.len())];
            let task = if has(context,r"(?:求证|证明|试证)[:：]?$") {
                format!("求证：{task}")
            } else { task.to_owned() };
            part(
                &format!(
                    "{context}{}",
                    &s[*end..starts.get(i + 1).map(|x| x.0).unwrap_or(s.len())]
                ),
                &task,
                scope.clone(),
            )
        })
        .collect();
    Profile { geometry, parts }
}
fn rejected(reason: &str, conflict: bool) -> Decision {
    Decision {
        eligible: false,
        conflict,
        reason: reason.into(),
        original_scope: "整题".into(),
        candidate_scope: "整题".into(),
        match_kind: "insufficient".into(),
    }
}
pub fn compare(a: &Profile, b: &Profile) -> Decision {
    if !a.geometry && !b.geometry {
        return Decision {
            eligible: true,
            conflict: false,
            reason: String::new(),
            original_scope: "整题".into(),
            candidate_scope: "整题".into(),
            match_kind: "text_reference".into(),
        };
    }
    if a.geometry != b.geometry {
        return rejected("题目领域不一致，不能仅凭公式或标签推荐", true);
    }
    let mut conflict = false;
    let mut best: Option<((usize,usize,usize),Decision)> = None;
    for x in &a.parts {
        for y in &b.parts {
            if x.goal == "unknown" || y.goal == "unknown" {
                continue;
            }
            if x.goal != y.goal {
                conflict = true;
                continue;
            }
            if x.goal == "prove" {
                let target = |p: &Part| p.features.iter().find(|f| f.starts_with("target:")).cloned();
                let xt = target(x); let yt = target(y);
                if xt != yt || xt.as_deref() == Some("target:unknown") {
                    conflict = true; continue;
                }
            }
            if x.goal=="angle" && x.features.contains("perpendicular_bisector")!=y.features.contains("perpendicular_bisector") {
                conflict=true;continue;
            }
            if x.features.contains("target:perpendicular") && (x.features.contains("midpoint") || y.features.contains("midpoint")) {
                let anchored=|p:&Part|p.features.contains("perpendicular_bisector") || p.features.contains("median_altitude");
                if !anchored(x)||!anchored(y) {continue;}
            }
            let mismatched = [
                "fixed_bridge",
                "fixed_moving_segment",
                "fold",
                "solid",
                "midpoint",
                "moving_reflection",
                "midline",
                "diagonal_perpendicular",
                "motion_domain:ray",
                "motion_domain:line",
            ]
            .iter()
            .any(|f| x.features.contains(*f) != y.features.contains(*f));
            let altitude_midpoint = (x.features.contains("altitude")
                && y.features.contains("midpoint")
                && !x.features.contains("midpoint"))
                || (y.features.contains("altitude")
                    && x.features.contains("midpoint")
                    && !y.features.contains("midpoint"));
            if mismatched || altitude_midpoint {
                conflict = true;
                continue;
            }
            let mut shared: Vec<_> = x
                .features
                .intersection(&y.features)
                .filter(|s| !s.starts_with("target:") && !s.starts_with("role:") && !matches!(s.as_str(), "coordinate" | "moving" | "length_sum" | "median_altitude"))
                .cloned()
                .collect();
            // Count independent facts, not the same condition and its built-in consequence.
            if shared.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "perpendicular_bisector" | "altitude" | "rectangle" | "square"
                )
            }) {
                shared.retain(|s| s != "perpendicular");
            }
            if shared.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "parallelogram" | "rectangle" | "rhombus" | "square"
                )
            }) {
                shared.retain(|s| s != "parallel");
            }
            // A midpoint in a moving configuration is not evidence for axis reflection.
            // Minimum paths need an explicit common transformation/axis constraint.
            let path_supported = x.goal != "min_path"
                || shared.iter().any(|s| {
                    matches!(
                        s.as_str(),
                        "symmetry_axis"
                            | "fixed_bridge"
                            | "fixed_moving_segment"
                            | "fold"
                            | "reflection"
                            | "perpendicular_bisector"
                    )
                });
            let specific = shared.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "fixed_bridge"
                        | "fixed_moving_segment"
                        | "fold"
                        | "symmetry_axis"
                        | "perpendicular_bisector"
                        | "midpoint"
                        | "diagonals"
                        | "congruence"
                        | "isosceles_right"
                )
            });
            // A single broad theorem, geometric object or background never establishes eligibility.
            let enough = shared.len() >= 2 && specific && path_supported;
            if enough {
                let decision = Decision {
                    eligible: true,
                    conflict: false,
                    reason: format!(
                        "同为{}，题干共同条件：{}；请核对具体分问",
                        goal_label(&x.goal),
                        shared
                            .iter()
                            .map(|s| feature_label(s))
                            .collect::<Vec<_>>()
                            .join("、")
                    ),
                    original_scope: x.scope.clone(),
                    candidate_scope: y.scope.clone(),
                    match_kind: if x.scope == "整题" && y.scope == "整题" {
                        "whole_variant"
                    } else {
                        "part_variant"
                    }
                    .into(),
                };
                let quality=(usize::from(decision.match_kind=="whole_variant"),shared.len(),100usize.saturating_sub(x.features.symmetric_difference(&y.features).count()));
                if best.as_ref().is_none_or(|(old,_)|quality>*old){best=Some((quality,decision));}
            }
        }
    }
    if let Some((_,decision))=best{return decision;}
    rejected(
        if conflict {
            "任务目标或关键条件不同，暂不作为同类题"
        } else {
            "题干尚不足以确认共同几何结构"
        },
        conflict,
    )
}
pub fn goal_label(s: &str) -> &str {
    match s {
        "min_path" => "最短路径或周长最值",
        "min_area" => "面积最值",
        "min_perimeter" => "周长最小",
        "calculate" => "代数计算",
        "factor" => "因式分解",
        "parameter" => "求参数",
        "domain" => "求取值范围",
        "model" => "代数建模",
        "maximize" => "求最大值",
        "prove" => "证明",
        "construct" => "几何作图",
        "coordinate" => "求点坐标",
        "perimeter" => "求周长",
        "area" => "求面积",
        "angle" => "求角",
        "length" => "求长度",
        "recognize" => "辨认或判断",
        "definition" => "概念定义填空",
        "recall_properties" => "性质知识填空",
        _ => "待确认任务",
    }
}
pub(crate) fn term_compatible(p: &Profile, term: &str) -> bool {
    let any=|f:&str|p.parts.iter().any(|p|p.features.contains(f));
    if !focused_concept(term).is_none_or(any) {return false;}
    p.parts.iter().any(|part| {
        let f=&part.features;
        match term_intent(term) {
            Some(TermIntent::PerpendicularProperty) => part.goal!="construct"
                && (part.goal=="perimeter" || f.contains("equal_segments") || f.contains("target:segment_relation")),
            Some(TermIntent::AngleProperty) => !matches!(part.goal.as_str(),"construct"|"min_path"|"angle")
                && (f.contains("perpendicular") || part.goal=="area"),
            Some(TermIntent::CongruenceTest) => p.geometry && !f.contains("role:algebra")
                && !f.contains("role:nontriangle_congruence")
                && !f.contains("role:hl_only") && !f.contains("role:definition")
                && (f.contains("target:congruence") || f.contains("role:criterion")),
            Some(TermIntent::IsoscelesProperty) => f.contains("isosceles")
                && !f.contains("role:congruence_background")
                && !f.contains("target:triangle_type") && !f.contains("role:isosceles_test")
                && !f.contains("role:definition") && !f.contains("coordinate")
                && matches!(part.goal.as_str(),"angle"|"length"|"perimeter"|"area"|"prove"|"min_path"),
            Some(TermIntent::ParallelogramProperty) => f.contains("parallelogram")
                && !f.contains("target:parallelogram") && !f.contains("role:parallelogram_test")
                && !f.contains("role:definition") && !f.contains("role:algebra")
                && matches!(part.goal.as_str(),"angle"|"length"|"perimeter"|"area"|"coordinate"|"prove"),
            Some(TermIntent::ParallelogramTest) => f.contains("target:parallelogram") || part.goal=="recognize",
            _ => true,
        }
    })
}
pub(crate) fn term_direction(term:&str)->&'static str {
    match term_intent(term) {
        Some(TermIntent::CongruenceTest)=>"正文要求使用或辨析一般三角形全等判定",
        Some(TermIntent::ParallelogramProperty)=>"已知平行四边形，要求用性质求值或证明",
        Some(TermIntent::IsoscelesProperty)=>"已知等腰三角形，要求使用等角、三线合一等性质",
        Some(TermIntent::PerpendicularProperty)=>"已知垂直平分线，要求利用到两端点等距",
        Some(TermIntent::AngleProperty)=>"已知角平分线，要求使用到角两边距离相等",
        Some(TermIntent::Hl)=>"直角三角形斜边与直角边的全等判定",
        _=>"正文任务方向与目标词条相符",
    }
}
#[derive(Clone,Copy)]
pub(crate) enum TermIntent {
    PerpendicularProperty, AngleProperty, AngleTest, CongruenceTest, Hl,
    IsoscelesProperty, ParallelogramProperty, ParallelogramTest,
}
pub(crate) fn term_intent(term:&str)->Option<TermIntent> {
    use TermIntent::*;
    if term.contains("垂直平分线") && term.contains("性质") {Some(PerpendicularProperty)}
    else if term.contains("角平分线") && term.contains("性质") {Some(AngleProperty)}
    else if term.contains("角平分线") && term.contains("判定") {Some(AngleTest)}
    else if term.contains("HL") && !term.contains("SAS") {Some(Hl)}
    else if term.contains("全等") && term.contains("判定") {Some(CongruenceTest)}
    else if term.contains("等腰三角形") && term.contains("性质") {Some(IsoscelesProperty)}
    else if term.contains("平行四边形") && term.contains("性质") {Some(ParallelogramProperty)}
    else if term.contains("平行四边形") && term.contains("判定") {Some(ParallelogramTest)}
    else {None}
}
pub(crate) fn focused_concept(term:&str)->Option<&'static str>{
    let main=term.split(['（','(']).next().unwrap_or(term);
    // A combined syllabus heading is a union, not a requirement to use every method.
    if main.contains('与') || main.contains('、'){return None;}
    if term.contains("垂直平分线"){Some("perpendicular_bisector")}
    else if term.contains("角平分线"){Some("angle_bisector")}
    else if term.contains("HL"){Some("hl")}else{None}
}
fn feature_label(s: &str) -> &str {
    match s {
        "midpoint" => "中点、中线或中位线",
        "equal_segments" => "线段相等条件",
        "altitude" => "三角形的高",
        "perpendicular" => "垂直或直角",
        "parallel" => "平行",
        "fold" => "折叠",
        "reflection" => "轴对称",
        "equilateral" => "等边三角形",
        "isosceles" => "等腰三角形",
        "parallelogram" => "平行四边形",
        "rectangle" => "矩形",
        "rhombus" => "菱形",
        "square" => "正方形",
        "angle_bisector" => "角平分线",
        "perpendicular_bisector" => "垂直平分线",
        "diagonal_perpendicular" => "过对角线的垂线构造",
        "diagonals" => "对角线",
        "circle" => "圆的关系",
        "solid" => "立体图形",
        "congruence" => "全等关系",
        "fixed_bridge" => "定长桥段",
        "fixed_moving_segment" => "定长动线段",
        "symmetry_axis" => "等边三角形的对称轴",
        "isosceles_right" => "等腰直角三角形",
        _ => s,
    }
}
/// Remove only search noise. Stored question HTML and literal duplicate fingerprints are untouched.
pub fn search_text(s: &str, geometry: bool) -> String {
    let mut text = s.to_owned();
    for phrase in [
        "如图所示",
        "如图",
        "在平面直角坐标系中",
        "平面直角坐标系",
        "直角坐标系",
        "为坐标原点",
        "为原点",
        "坐标分别为",
        "的坐标为",
        "的坐标分别是",
        "下列图形中",
    ] {
        text = text.replace(phrase, " ");
    }
    if geometry {
        static NAMES: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"[A-Za-z][A-Za-z0-9′'₁₂₃]*|\d+(?:\.\d+)?").unwrap());
        text = NAMES.replace_all(&text, " ").into_owned();
    }
    text
}
pub fn formula_role(raw: &str, geometry: bool) -> &'static str {
    if !geometry {
        return "algebra";
    }
    let s = compact(raw);
    // Real arithmetic remains available, including equations and radicals. Uppercase point strings,
    // scalar givens and coordinate tuples do not become generic var=# mathematical models.
    if has(&s, r"^[−\-]?\d+(?:\.\d+)?$")
        || has(&s, r"^[A-Z]+[′']?(?:[=⊥∥∠][A-Z0-9.,()\-−′']+)?$")
        || has(&s, r"^[A-Z]?[（(][^,，]+[,，][^,，]+[）)]$")
        || (!has(&s, r"[+*/×÷^√]|[a-z]") && has(&s, r"[A-Z]|[,，]"))
    {
        "geometric_data"
    } else {
        "algebra"
    }
}

#[cfg(test)]
mod term_role_tests {
    use super::*;
    #[test]
    fn given_properties_and_required_classifications_are_distinct() {
        let profile=|s:&str|analyze(s,&serde_json::json!({"stem_html":s}));
        let property=profile("平行四边形ABCD，对角线交于O，求证AO=CO。");
        let test=profile("四边形ABCD，AB∥CD且AB=CD，求证ABCD为平行四边形。");
        assert!(term_compatible(&property,"平行四边形的性质"));
        assert!(!term_compatible(&property,"平行四边形的判定"));
        assert!(!term_compatible(&test,"平行四边形的性质"));
        assert!(term_compatible(&test,"平行四边形的判定"));
        let distance=profile("P在AB的垂直平分线上，求证PA=PB。");
        assert!(term_compatible(&distance,"垂直平分线的性质"));
    }
}

#[cfg(test)]
mod lexical_generalization_tests {
    use super::*;
    fn profile(s:&str)->Profile{analyze(s,&serde_json::json!({"stem_html":s}))}
    #[test]
    fn affirmative_entities_survive_equivalence_but_not_clause_negation(){
        let base=profile("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。");
        for given in ["D将BC分为长度相等的两段","D把线段BC分成相等的两段","BC的中点是D","D平分线段BC"] {
            let q=profile(&format!("在△ABC中，AB与AC相等，{given}，求证BC⊥DA。"));
            assert!(compare(&base,&q).eligible,"{given}");
        }
        for given in ["D是BC的中点这一说法不成立","D是BC的中点这一说法不正确","D并非BC的中点","D不是BC的中点","D与BC的中点不重合","D不取B、C及BC中点","D不与点B,C及BC的中点重合","D不在B、C及BC中点处"] {
            let q=profile(&format!("在△ABC中，AB=AC，{given}，求证AD⊥BC。"));
            assert!(!q.parts[0].features.contains("midpoint"),"{given}");
            assert!(!q.parts[0].features.contains("median_altitude"),"{given}");
            assert!(!compare(&base,&q).eligible,"{given}");
        }
        for (given,conclusion,expected) in [("D′是BC的中点","AD′⊥BC",true),("D_1是BC的中点","BC⊥D1A",true),("D′是BC的中点","AD⊥BC",false)] {
            let q=profile(&format!("在△ABC中，CA=BA，{given}，求证{conclusion}。"));
            assert_eq!(compare(&base,&q).eligible,expected);
        }
    }
    #[test]
    fn motion_word_order_preserves_fixed_pair_and_local_questions_stay_local(){
        let mut expected=None;
        for moving in ["在OC边上运动","在边OC上运动","沿线段OC移动","可在线段OC上自由滑动","在线段OC上自由移动"]{
            let p=profile(&format!("在直角坐标系中，点P、Q{moving}，PQ=2，求AP+PQ+QE最小值。"));
            assert!(p.parts[0].features.contains("moving"));assert!(p.parts[0].features.contains("fixed_moving_segment"));
            if let Some(ref e)=expected {assert_eq!(e,&p.parts[0].features);}else{expected=Some(p.parts[0].features.clone());}
        }
        let p=profile("在△ABC中，AB=AC。（1）若D是BC的中点，求证AD⊥BC；（2）另取BC上点E，求证AE⊥BC。");
        assert!(p.parts[0].features.contains("median_altitude"));assert!(!p.parts[1].features.contains("midpoint"));
    }
    #[test]
    fn reverse_role_filters_concepts_criteria_hl_and_algebra_background(){
        for s in ["下列条件不能判定三角形是等腰三角形的是（）。","利用勾股逆定理判定直角三角形的一般方法。","下列关于平行四边形的判定不正确的是（）。","下列图形中全等形的是（）。","下列图形是轴对称图形的是（）。","用四个全等直角三角形验证面积恒等式。","在△ABC和△BAD中，∠C=∠D=90°，AC=BD，求证△ABC≅△BAD。"] {
            assert!(!term_compatible(&profile(s),"全等三角形的判定"),"{s}");
        }
        assert!(term_compatible(&profile("已知AB=DE，BC=EF，∠B=∠E，求证△ABC≌△DEF。"),"全等三角形的判定"));
        for s in ["对边分别平行的四边形叫作平行四边形。","对角线___的四边形是平行四边形。","请添加一个条件，使四边形ABCD是平行四边形。","平行四边形的面积为S，底边长为a，高为h，求a。"]{
            assert!(!term_compatible(&profile(s),"平行四边形的性质"),"{s}");
        }
        assert!(term_compatible(&profile("平行四边形ABCD，对角线相交于O，AO=3，BO=4，AB=5，求△AOB的周长。"),"平行四边形的性质"));
    }
}
