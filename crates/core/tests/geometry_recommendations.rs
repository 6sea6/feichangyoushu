use math_bank_core::{
    Workspace, WorkspaceConfig,
    geometry_evidence::{analyze, compare, formula_role},
};
use rusqlite::Connection;
use serde_json::{Value, json};
const PATH_A: &str = "如图，AD是等边三角形ABC的角平分线，点E是边AB的中点，点P是AD上一动点，连接PB、PE，已知AD=6，则PB+PE最小值为？";
const PATH_B: &str = "等边三角形EFG的高EH=10，点M是EF的中点，点Q是EH上一动点，求QM+QG的最小值。";
fn profile(s: &str) -> math_bank_core::geometry_evidence::Profile {
    analyze(s, &json!({"stem_html":s}))
}
#[test]
fn affirmative_conditions_are_separate_from_negations_choices_and_targets() {
    for (text, absent) in [
        ("三角形ABC，点P在BC上且不与BC中点重合，求AP长。", "midpoint"),
        ("三角形ABC，探究图中线段AB和AC的关系。", "midpoint"),
        ("在直角坐标系中，点A的坐标为(2,3)。", "perpendicular"),
        ("三角形ABC，D在BC上，求证D是BC的中点。", "midpoint"),
        ("三角形ABC，AB=AC，求证AD垂直BC。", "perpendicular"),
    ] { assert!(!profile(text).parts[0].features.contains(absent),"{text}"); }
    let html="<p>下列命题正确的是？</p><div class='options'><p>A.三角形的高垂直底边</p><p>B.中点是任一点</p></div>";
    let p=analyze("下列命题正确的是？ A.三角形的高垂直底边 B.中点是任一点",&json!({"stem_html":html}));
    assert!(p.geometry, "选项可识别领域，但不能充当已知条件");
    assert!(p.parts[0].features.is_empty());
    assert_eq!(profile("已知直角三角形的两边长为3和5，则第三边的长为？").parts[0].goal,"length");
    assert!(profile("三角形ABC，D是BC中点，求AD长。").parts[0].features.contains("midpoint"));
    assert!(!analyze("如图利用正方形面积拼图分解因式",&json!({"stem_html":"<img src='x'>"})).geometry);
    assert!(!analyze("十字相乘分解因式",&json!({"stem_html":"<img src='x'>"})).geometry);
}
fn add(ws: &Workspace, key: &str, stem: &str, tags: bool) -> Value {
    ws.question_insert(json!({"source_key":key,"stem_html":stem,"knowledge":if tags{vec!["T19"]}else{vec![]},"methods":[],"chapter":"任意来源","lesson":"任意课时"})).unwrap()
}
#[test]
fn roles_reject_geometric_givens_but_keep_algebra_arithmetic() {
    for s in ["OA=6", "PQ=2", "AOBC", "A(0,4)", "(8,2)"] {
        assert_eq!(formula_role(s, true), "geometric_data", "{s}");
    }
    for s in ["x^2+2x+1", "(a+b)(a-b)", "/x+1x-1", "√2+√8", "2x+3=7"] {
        assert_eq!(formula_role(s, true), "algebra");
        assert_eq!(formula_role(s, false), "algebra");
    }
}
#[test]
fn common_geometry_rules_accept_actual_motif_and_reject_goal_or_condition_conflicts() {
    assert!(compare(&profile(PATH_A), &profile(PATH_B)).eligible);
    let bridge = "河两岸村庄之间修一座桥，桥与河岸垂直，求路程最短的桥位置。";
    let recognition = "下列图形中，与三角形ABC关于直线MN成轴对称的是？";
    assert!(!compare(&profile(bridge), &profile(recognition)).eligible);
    let moving = "在平面直角坐标系中，O为原点，点A、C、E坐标为(0,4)、(8,0)、(8,2)，点P、Q是OC边上两个动点，且PQ=2，求四边形APQE周长最小值。";
    let fixed = "平行四边形AOBC放在平面直角坐标系中，OA=6，OB=5，OD:BD=3:4，则点C的坐标为？";
    assert!(
        profile(moving).parts[0]
            .features
            .contains("fixed_moving_segment")
    );
    assert!(!compare(&profile(moving), &profile(fixed)).eligible);
    let altitude = "三角形ABC，AB=15，AC=13，高AD=12，求三角形周长。";
    let midpoint = "四边形ABCD中BD⊥CD，AD=7，BD=4，CD=3，E、F、G、H是四条边中点，求周长。";
    assert!(!compare(&profile(altitude), &profile(midpoint)).eligible);
    assert!(!compare(&profile("三角形ABC如图"), &profile("三角形DEF如图")).eligible);
}
#[test]
fn consistent_point_renaming_and_part_scopes_are_identity_independent() {
    let renamed: String = PATH_A
        .chars()
        .map(|c| {
            if c.is_ascii_uppercase() {
                char::from_u32(c as u32 + 6).unwrap()
            } else {
                c
            }
        })
        .collect();
    let a = profile(PATH_A);
    let b = profile(&renamed);
    assert_eq!(
        serde_json::to_value(&a).unwrap(),
        serde_json::to_value(&b).unwrap()
    );
    let multi = format!(
        "等边三角形ABC，AD为高，E为AB中点，P为AD上一动点。（1）证明三角形全等；（2）求PB+PE最小值。"
    );
    let result = compare(&profile(&multi), &profile(PATH_B));
    assert!(result.eligible, "{result:?}");
    assert_eq!(result.original_scope, "第（2）问");
}
#[test]
fn shared_projection_ignores_alt_preserves_source_and_serves_both_recommendations() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(dir.path()).unwrap()).unwrap();
    let a = add(&ws, "source", PATH_A, true);
    let b = add(&ws, "candidate", PATH_B, true);
    let noise = add(
        &ws,
        "noise",
        &format!(
            "<p>三角形的顶点坐标为多少？</p><img alt='{PATH_A} {PATH_A}' src='/assets/x.png'>"
        ),
        true,
    );
    let id = a["id"].as_i64().unwrap();
    let result = ws.recommendations_list(id, 12).unwrap();
    assert!(
        result["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["id"] == b["id"]),
        "{result}"
    );
    assert!(
        !result["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["id"] == noise["id"])
    );
    let mid = ws.mistake_create(&json!({"question_id":id})).unwrap()["id"]
        .as_i64()
        .unwrap();
    let rec = ws.mistake_practice_list(mid).unwrap();
    assert_eq!(
        result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["id"].clone())
            .collect::<Vec<_>>(),
        rec["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["question_id"].clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        ws.question_get(noise["id"].as_i64().unwrap()).unwrap(),
        noise
    );
    let db = Connection::open(ws.config().database_path()).unwrap();
    let words: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM question_postings WHERE question_id=? AND term='等边'",
            [noise["id"].as_i64().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(words, 0);
}
#[test]
fn mathml_and_html_algebra_remain_equivalent_and_geometric_assignments_are_not_strong() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(dir.path()).unwrap()).unwrap();
    let a = add(&ws, "html", "<p>计算 x<sup>2</sup>+2x+1</p>", false);
    let b = add(
        &ws,
        "mathml",
        "<p>计算 <math><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><mn>2</mn><mi>x</mi><mo>+</mo><mn>1</mn></math></p>",
        false,
    );
    let c = add(
        &ws,
        "geo",
        "<p>平行四边形<math><mrow><mi>AOBC</mi></mrow></math>中，<math><mi>OA</mi><mo>=</mo><mn>6</mn></math>，点A坐标为<math><mrow><mo>(</mo><mn>0</mn><mo>,</mo><mn>4</mn><mo>)</mo></mrow></math>。</p>",
        false,
    );
    let db = Connection::open(ws.config().database_path()).unwrap();
    let fp = |id: i64| {
        db.query_row::<String, _, _>(
            "SELECT reprint FROM question_documents WHERE question_id=?",
            [id],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(fp(a["id"].as_i64().unwrap()), fp(b["id"].as_i64().unwrap()));
    let roles: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM question_formula_roles WHERE question_id=? AND role='algebra'",
            [c["id"].as_i64().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(roles, 0);
}

#[test]
fn reverse_lookup_requires_supported_geometry_and_keeps_weak_hits_separate() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::open(WorkspaceConfig::new(dir.path()).unwrap()).unwrap();
    ws.taxonomy_create(serde_json::from_value(json!({"id":"local-path","kind":"subtopic","parent_id":"T19","name":"最短路径研究","curriculum_tier":"core"})).unwrap()).unwrap();
    let source = add(&ws, "example-path", PATH_A, false);
    let same = add(&ws, "same-path", PATH_B, false);
    let wrong = add(
        &ws,
        "wrong-path",
        "在平面直角坐标系中，平行四边形ABCD中AB=6，点D的坐标为多少？",
        false,
    );
    let lookup = |ids: Vec<i64>| {
        ws.taxonomy_reverse_lookup(&serde_json::from_value(json!({"term_id":"local-path","example_ids":ids,"keywords":["等边三角形","最小"],"limit":50})).unwrap()).unwrap()
    };
    let result = lookup(vec![source["id"].as_i64().unwrap()]);
    assert!(
        result["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["question"]["id"] == same["id"]),
        "{result}"
    );
    assert!(
        !result["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["question"]["id"] == wrong["id"])
    );
    let result = lookup(vec![]);
    assert!(result["items"].as_array().unwrap().is_empty(), "{result}");
    assert!(!result["references"].as_array().unwrap().is_empty());
}

#[test]
fn coordinate_background_keeps_algebra_domains_and_givens_do_not_replace_the_task() {
    for text in [
        "在平面直角坐标系中，求一次函数y=2x+1与y=x+3的交点坐标。",
        "分解因式x²-1",
        "计算分式的乘除",
        "计算二次根式√8+√2",
        "解方程2x+3=7",
    ] {
        assert!(!profile(text).geometry, "{text}");
    }
    let p = profile("平行四边形ABCD，点A的坐标为(2,3)，求四边形的面积。");
    assert_eq!(p.parts[0].goal, "area");
    let hidden = analyze(
        "如图，求x的值。",
        &json!({"stem_html":"如图，求x的值。<img src='/assets/a.png'>"}),
    );
    assert!(hidden.geometry);
    assert!(!compare(&hidden, &hidden).eligible);
}

#[test]
fn an_incidental_midpoint_is_not_a_reflection_path_and_implied_conditions_count_once() {
    let other =
        "如图，等边三角形ABC的边长为4，E为边BC上的动点，F为AE的中点，连接BF、CF，求BF+CF最小值。";
    assert!(!compare(&profile(PATH_A), &profile(other)).eligible);
    let a = "三角形ABC中，AB的垂直平分线交AC于D，求角B的度数。";
    let b = "三角形DEF中，DE的垂直平分线交DF于G，求角E的度数。";
    assert!(
        !compare(&profile(a), &profile(b)).eligible,
        "垂直和平分线不能重复计作两个独立条件"
    );
}

#[test]
fn negated_lists_and_subquestion_targets_have_independent_scopes() {
    for clause in ["不与点A,B及AB的中点重合", "不与点A、B以及AB的中点重合", "不在点A,B或AB的中点"] {
        let p=profile(&format!("直角三角形ABC中，D为AB上的动点（{clause}），点A关于CD的对称点为E。（1）已知∠ACD=15°，求∠BFC的度数；（2）探究BF与AF的数量关系，并说明理由。"));
        assert!(p.parts.iter().all(|p|!p.features.contains("midpoint")),"{p:?}");
        assert_eq!(p.parts[0].goal,"angle");assert_eq!(p.parts[1].goal,"prove");
        assert!(p.parts.iter().all(|p|p.features.contains("moving_reflection")));
    }
    let p=profile("三角形ABC中AB=AC，∠1=30°。（1）求∠B的度数；（2）D为BC中点，探究AD、BD与CD的数量关系并说明理由。");
    assert_eq!(p.parts[1].goal,"prove");
    let p=profile("三角形ABC中D不与A,B及AB中点重合，E是AC中点，求DE的长。");
    assert!(p.parts[0].features.contains("midpoint"),"a later positive clause must survive");
}
#[test]
fn proof_tasks_do_not_promote_broad_midpoint_overlap() {
    let p=profile("三角形ABC中，AB的垂直平分线交BC于E，D为CE中点，BE=AC，求证AD⊥BC。");
    let positive=profile("三角形KLM中，KL=KM，N为LM中点，求证KN⊥LM。");
    assert!(compare(&p,&positive).eligible);
    for text in [
        "直角三角形ABC中E,F分别是BC,AC中点，延长BA至D，求证AP=FP。",
        "三角形ABC与ADE中AB=AC，AD=AE，F为BE中点，求证CD=2AF。",
        "直角三角形ABC中，AC=BC，D为AB动点，A关于CD的对称点为E，求证BF=AF。",
    ] { assert!(!compare(&p,&profile(text)).eligible,"{text}"); }
}
#[test]
fn motion_word_order_and_geometric_algebra_background_are_stable() {
    let mut previous=None;
    for moving in ["是OC边上两个动点","在OC边上运动","在边OC上运动"] {
        let p=profile(&format!("在平面直角坐标系中，点P、Q{moving}，PQ=3，求AP+PQ+QE最小值。"));
        assert!(p.parts[0].features.contains("fixed_moving_segment"));
        if let Some(ref prior)=previous{assert_eq!(&p.parts[0].features,prior);} previous=Some(p.parts[0].features.clone());
    }
    for text in [
        "用四个正方形和两个长方形拼成图1和图2，下列关系式中能利用图1和图2验证的是？",
        "三角形ABC的三边长分别为a,b,c，且a+3ab=c+3bc，则三角形ABC是什么三角形？",
    ]{assert!(!profile(text).geometry,"{text}");}
    assert!(profile("三角形ABC的三边长为a,b,c，求其周长。").geometry);
}
#[test]
fn reverse_lookup_rejects_other_named_bisectors_and_general_congruence() {
    let (_d,w)={let d=tempfile::tempdir().unwrap();let w=Workspace::open(WorkspaceConfig::new(d.path()).unwrap()).unwrap();(d,w)};
    w.taxonomy_create(serde_json::from_value(json!({"id":"test-bisector","kind":"subtopic","parent_id":"T19","name":"垂直平分线应用","curriculum_tier":"core"})).unwrap()).unwrap();
    let q=add(&w,"angle-only","三角形ABC中AD是角平分线，AB=AC，D为BC中点，求∠B的度数。",false);
    let r=w.taxonomy_reverse_lookup(&serde_json::from_value(json!({"term_id":"test-bisector","example_ids":[],"keywords":["平分线","三角形"],"limit":50})).unwrap()).unwrap();
    for bucket in ["items","references"] {assert!(!r[bucket].as_array().unwrap().iter().any(|v|v["question"]["id"]==q["id"]),"{r}");}
    w.taxonomy_create(serde_json::from_value(json!({"id":"test-hl","kind":"subtopic","parent_id":"T19","name":"HL全等判定","curriculum_tier":"core"})).unwrap()).unwrap();
    let general=add(&w,"sas-only","三角形ABC与DEF全等，AB=DE，AC=DF，夹角相等，可用SAS，求BC。",false);
    let hl=add(&w,"hl-condition","直角三角形两组斜边和直角边相等，可用HL判定全等，求BC的长。",false);
    let r=w.taxonomy_reverse_lookup(&serde_json::from_value(json!({"term_id":"test-hl","example_ids":[],"keywords":["全等","三角形"],"limit":50})).unwrap()).unwrap();
    for bucket in ["items","references"] {assert!(!r[bucket].as_array().unwrap().iter().any(|v|v["question"]["id"]==general["id"]),"{r}");}
    assert!(r["references"].as_array().unwrap().iter().any(|v|v["question"]["id"]==hl["id"]),"no example means weak evidence only: {r}");
}
#[test]
fn equivalent_relation_grammar_negation_and_identity_are_stable() {
    let base="在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。";
    for text in [
        "在△ABC中，CA=BA，D为边CB的中点，求证CB⊥DA。",
        "在△ABC中，AB=CA，BC的中点为D，求证BC垂直于AD。",
        "在△ABC中，AC=AB，D把线段BC分成相等的两段，求证AD⊥BC。",
        "在△ABC中，AB=AC，D平分线段BC，求证BC⊥DA。",
    ] {
        assert!(compare(&profile(base),&profile(text)).eligible,"{text}");
        let renamed:String=text.chars().map(|c|if c.is_ascii_uppercase(){(b'K'+c as u8-b'A') as char}else{c}).collect();
        assert!(compare(&profile(base),&analyze(&renamed,&json!({"stem_html":renamed,"source_key":"unrelated","id":765,"knowledge":[]}))).eligible);
    }
    assert!(!compare(&profile(base),&profile("在△ABC中，AB=AC，D是AC的中点，求证AD⊥BC。")).eligible);
    for negative in ["不与A、B及AB中点重合","不取A、B及AB中点","D与AB的中点不重合","D不是AB的中点","D为非中点","不取A,B以及AB的中点"] {
        let p=profile(&format!("在Rt△ABC中AC=BC，D为AB上动点（{negative}），求∠ACD的度数。"));
        assert!(!p.parts[0].features.contains("midpoint"),"{negative}");
    }
    let motion=|s:&str|profile(&format!("直角坐标系中，点P、Q{s}，PQ=2，求AP+PQ+QE的最小值。"));
    let a=motion("在OC边上运动");
    for s in ["在边OC上运动","沿线段OC移动","沿边OC运动"]{
        let b=motion(s);assert_eq!(a.parts[0].features,b.parts[0].features);
        assert!(!compare(&a,&b).conflict);
    }
    let a=profile("三角形ABC，AB=AC，AB的中垂线交AC于D，计算∠ADB的度数。");
    let b=profile("三角形ABC，AB=CA，AB的垂直平分线交AC于D，求∠ADB的度数。");
    assert_eq!(a.parts[0].features,b.parts[0].features);assert_eq!(a.parts[0].goal,b.parts[0].goal);
    for verb in ["求","计算","算出"]{assert_eq!(profile(&format!("直角三角形ABC，AB=3，AC=5，{verb}BC。")).parts[0].goal,"length");}
}
#[test]
fn inactive_auxiliary_branch_and_perimeter_conversion_do_not_supply_shared_evidence() {
    let a=profile("三角形ABC，AB的垂直平分线EF交BC于E，交AB于F，D为CE中点，BE=AC。（1）求证AD⊥BC；（2）∠BAC=75°，求∠B的度数。");
    let b=profile("三角形ABC，AB=AC，∠BAC=120°，AD为BC中线，BD=BE，CD的垂直平分线MF交AC于F，交BC于M，MF=2，连接DE，DF。（1）求∠ADE的度数；（2）求证三角形ADF是等边三角形；（3）求AB的长。");
    assert!(!b.parts[0].features.contains("perpendicular_bisector"));
    assert!(b.parts[1].features.contains("perpendicular_bisector"));
    assert!(!compare(&a,&b).eligible);
    let direct=profile("平行四边形ABCD的对角线相交于O，AC=8，BD=10，CD=6，求三角形COD周长。");
    let converted=profile("平行四边形ABCD的对角线相交于O，过O作OM⊥AC交AD于M，三角形CDM周长14，求平行四边形ABCD的周长。");
    assert!(!compare(&direct,&converted).eligible);
}
#[test]
fn local_compare_selects_the_best_pair_after_examining_all_parts() {
    let a=profile("（1）平行四边形ABCD的对角线相交，求周长；（2）平行四边形ABCD的对角线相交，AB=CD，E是BC中点，求周长。");
    let b=profile("（1）平行四边形KLMN的对角线相交，求周长；（2）平行四边形KLMN的对角线相交，KL=MN，F是LM中点，求周长。");
    let result=compare(&a,&b);assert!(result.eligible);
    assert_eq!(result.original_scope,"第（2）问");assert_eq!(result.candidate_scope,"第（2）问");
}

#[test]
fn textbook_lexical_equivalence_and_adversarial_negations_table() {
    let cases=[
        ("在直角坐标系中，A(0,4)，C(8,0)，E(8,2)，点P、Q在OC边上运动，PQ=2，求AP+PQ+QE的最小值。","在直角坐标系中，A(0,4)，C(8,0)，E(8,2)，点P、Q在边OC上运动，PQ=2，求AP+PQ+QE的最小值。",false),
        ("在直角坐标系中，A(0,4)，C(8,0)，E(8,2)，点P、Q在OC边上运动，PQ=2，求AP+PQ+QE的最小值。","在直角坐标系中，A(0,4)，C(8,0)，E(8,2)，点P、Q沿线段OC移动，PQ=2，求AP+PQ+QE的最小值。",false),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D为边BC的中点，求证AD⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D把线段BC分成相等的两段，求证AD⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D是BC的中点，求证BC⊥AD。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，BC的中点为D，求证AD⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=CA，D是BC的中点，求证AD⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D是AC的中点，求证AD⊥BC。",false),
        ("在Rt△ABC中，AC=BC，D为边AB上的动点（不与A、B及AB中点重合），求∠ACD的度数。","在Rt△ABC中，AC=BC，D为边AB上的动点（不取A、B及AB中点），求∠ACD的度数。",false),
        ("在Rt△ABC中，AC=BC，D为边AB上的动点（不与AB中点重合），求∠ACD的度数。","在Rt△ABC中，AC=BC，D为边AB上的动点，D与AB的中点不重合，求∠ACD的度数。",false),
        ("在△ABC中，AB=AC，AB的垂直平分线与AC交于D，求∠ADB的度数。","在△ABC中，AB=AC，AB的中垂线与AC交于D，求∠ADB的度数。",true),
        ("在直角三角形ABC中，AB=3，AC=5，求BC的长。","在直角三角形ABC中，AB=3，AC=5，算出BC。",false),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△PQR中，PQ=PR，S是QR的中点，求证PS⊥QR。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，CA=BA，CB的中点是D，求证CB垂直于DA。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D将BC分为长度相等的两段，求证AD⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D并非BC的中点，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D在BC上但并不是BC的中点，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D是BC的中点这一说法不成立，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D'是BC的中点，求证AD'⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D_1是BC的中点，求证AD_1⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC，D'是BC的中点，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB=AC。（1）若D是BC的中点，求证AD⊥BC；（2）另取BC上点E，求证AE⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。","在△ABC中，AB和AC的长度相等，D是BC的中点，求证AD⊥BC。",true),
        ("在直角坐标系中，A(0,4)，C(8,0)，E(8,2)，点P、Q在OC边上运动，PQ=2，求AP+PQ+QE的最小值。","在直角坐标系中，A(0,4)，C(8,0)，E(8,2)，点P、Q可在线段OC上自由滑动，PQ=2，求AP+PQ+QE的最小值。",false),
    ];
    assert_eq!(cases.len(),24);
    for (a,b,expected) in cases {let left=profile(a);let right=profile(b);let d=compare(&left,&right);assert_eq!(d.eligible,expected,"{a} => {b}: {d:?}");if !b.contains("错误") && b.contains("自由滑动"){assert_eq!(left.parts[0].features,right.parts[0].features);}}
}

#[test]
fn truth_negation_incidence_equal_length_and_unbounded_motion_generalize(){
    let standard=profile("在△ABC中，AB=AC，D是BC的中点，求证AD⊥BC。");
    let cases=[
        ("在△A''BC中，A''B=A''C，D''是BC的中点，求证A''D''⊥BC。",true),
        ("在△ABC中，AB=AC，D_1'是BC的中点，求证AD_1'⊥BC。",true),
        ("在△ABC中，线段AB与线段AC等长，D是BC的中点，求证AD⊥BC。",true),
        ("在△ABC中，AB=AC，D是BC的中点的判断不属实，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，D并未平分BC，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，D既不是BC的中点也不与BC垂直，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，BC的中点不是D，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，D是BC的中点并不成立，求证AD⊥BC。",false),
        ("在△ABC中，AB=AC，BD=DC，D在BC上，求证AD⊥BC。",true),
        ("在△ABC中，AB=AC。（1）D是BC的中点，求证AD⊥BC；（2）E在BC上且并未平分BC，求证AE⊥BC。",true),
    ];
    for (text,yes) in cases {let p=profile(text);assert_eq!(compare(&standard,&p).eligible,yes,"{text}: {p:?}");if !yes {assert!(!p.parts[0].features.contains("midpoint"),"{text}");}}
    for text in ["点P、Q沿射线OC滑动，PQ=2，求AP+PQ+QE的最小值。","点P在直线l上运动，求AP+PB的最小值。"] {
        let p=profile(text);assert!(p.parts[0].features.contains("moving"),"{text}");
        assert!(p.parts[0].features.iter().any(|s|s.starts_with("motion_domain:")));
    }
    for predicate in ["的说法有误","的说法不对","为假","的判断不属实","不成立","不正确"] {
        let p=profile(&format!("在△ABC中，AB=AC，D是BC的中点{predicate}，求证AD⊥BC。"));
        assert!(!p.parts[0].features.contains("midpoint"),"{predicate}: {p:?}");
    }
    for text in ["AB与AC等长，BD=CD，D在线段BC上，求证AD⊥BC。","线段AB与线段AC等长，D在边BC上，CD=BD，求证AD⊥BC。"] {
        assert!(compare(&standard,&profile(text)).eligible,"{text}");
    }
    for text in ["AB=AC，BD=DC，D在BC延长线上，求证AD⊥BC。","AB=AC，BE=EC，D在BC上，求证AD⊥BC。"] {
        assert!(!compare(&standard,&profile(text)).eligible,"{text}");
    }
}

#[test]
fn taxonomy_intents_separate_shape_partition_hl_background_and_equal_area_use(){
    use math_bank_core::{Workspace,WorkspaceConfig};
    use serde_json::json;
    let dir=tempfile::tempdir().unwrap();let w=Workspace::open(WorkspaceConfig::new(dir.path()).unwrap()).unwrap();
    let stems=[
        "将棋盘沿格线分割成两个全等图形，请画出不同分法。",
        "等腰直角三角形的全等结构：分别作直线l的垂线，探究线段数量关系，并证明两三角形全等。",
        "△RST是等腰三角形，点P在底边ST上，PQ、PM分别与两腰垂直，腰长为8，面积为20，则PQ＋PM的值为____。",
    ];
    let qs=stems.iter().enumerate().map(|(i,s)|w.question_insert(json!({"source_key":format!("intent-{i}"),"stem_html":format!("<p>{s}</p>"),"knowledge":[],"methods":[]})).unwrap()).collect::<Vec<_>>();
    let lookup=|term:&str|w.taxonomy_reverse_lookup(&serde_json::from_value(json!({"term_id":term,"example_ids":[],"keywords":[],"limit":50})).unwrap()).unwrap();
    let r=lookup("T16.02");assert!(!r.to_string().contains("intent-0"));
    let r=lookup("T17.03");let ids=r["items"].as_array().unwrap().iter().chain(r["references"].as_array().unwrap()).map(|v|v["question"]["id"].clone()).collect::<Vec<_>>();
    assert!(!ids.contains(&qs[1]["id"]));assert!(ids.contains(&qs[2]["id"]),"{r}");
}
