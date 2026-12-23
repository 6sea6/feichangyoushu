use math_bank_core::{
    QuestionFilter, ReadOnlySnapshot, Workspace, WorkspaceConfig,
    retrieval::{
        self, CandidateOptions, Sidecar,
        edges::{Edge, EdgeFile},
    },
};
use serde_json::{Value, json};

fn setup() -> (tempfile::TempDir, Workspace) {
    let d = tempfile::tempdir().unwrap();
    let w = Workspace::open(WorkspaceConfig::new(d.path().join("workspace")).unwrap()).unwrap();
    (d, w)
}

fn parse_sidecar(version: u32, entries: Vec<Value>) -> Sidecar {
    retrieval::parse(
        &serde_json::to_vec(&json!({
            "format": "math-bank-retrieval",
            "version": version,
            "entries": entries,
        }))
        .unwrap(),
    )
    .unwrap()
}

fn apply_sidecar(w: &Workspace, s: &Sidecar) -> Value {
    let p = w.retrieval_preview(s).unwrap();
    assert_eq!(p["conflicts"], 0, "unexpected preview conflicts: {p}");
    w.retrieval_apply(s, p["token"].as_str().unwrap()).unwrap()
}

fn make_v3_profile(
    w: &Workspace,
    q: &Value,
    domain: &str,
    nodes: Vec<&str>,
    parts: Vec<Value>,
    draft_html: Option<&str>,
) -> Value {
    let info = w.retrieval_question(q["id"].as_i64().unwrap()).unwrap();
    let mut obj = json!({
        "source_key": info["source_key"],
        "expected_revision": info["expected_revision"],
        "binding_mode": "content",
        "profile_revision": 1,
        "content_digest": info["content_digest"],
        "asset_hashes": info["asset_hashes"],
        "answer_digest": info["answer_digest"],
        "semantic_version": 3,
        "quality_version": if draft_html.is_some() { 1 } else { 2 },
        "status": "usable",
        "domain": domain,
        "curriculum_nodes": nodes,
        "parts": parts,
        "provenance": "v3 unit test",
    });
    if let Some(html) = draft_html {
        obj["solution_draft"] = json!({
            "html": html,
            "origin": "no_reference_solve",
            "verification": "self_checked",
        });
    }
    obj
}

fn make_edge(
    a: &Value,
    a_scope: &str,
    b: &Value,
    b_scope: &str,
    tier: &str,
    directed: bool,
    origin: Option<&str>,
    inferred_from: Option<&str>,
) -> Edge {
    let mut v = json!({
        "source_key": a["source_key"],
        "source_scope": a_scope,
        "target_key": b["source_key"],
        "target_scope": b_scope,
        "tier": tier,
        "reason_zh": "两题使用相同的核心解题步骤与结构。",
        "diff_zh": "系数略有不同。",
        "source_digest": a["content_digest"],
        "target_digest": b["content_digest"],
        "source_asset_hashes": a["asset_hashes"],
        "target_asset_hashes": b["asset_hashes"],
        "judged_at": "2026-12-21T00:00:00Z",
        "provenance": "v3 test judge",
        "directed": directed,
    });
    if let Some(o) = origin {
        v["origin"] = o.into();
    }
    if let Some(inf) = inferred_from {
        v["inferred_from"] = inf.into();
    }
    serde_json::from_value(v).unwrap()
}

fn apply_edges(w: &Workspace, version: u32, entries: Vec<Edge>) -> Value {
    let ef = EdgeFile {
        format: "math-bank-edges".into(),
        version,
        entries,
    };
    let p = w.retrieval_edges_preview(&ef).unwrap();
    w.retrieval_edges_apply(&ef, p["token"].as_str().unwrap())
        .unwrap()
}

#[test]
fn v3_lean_sidecar_statistics_domain_validation_and_curriculum_refinement() {
    let (_d, w) = setup();
    let q_stat = w
        .question_insert(json!({
            "source_key": "v3:stat:1",
            "lesson": "15.3 等腰三角形",
            "stem_html": "<p>某组数据 2，4，6，8 的平均数与方差分别是多少？</p>",
            "answer_html": "<p>解：平均数为5，方差为5。</p>"
        }))
        .unwrap();
    let qid = q_stat["id"].as_i64().unwrap();

    // Lean V3 (quality_version=2, no solution_draft, no dead V1 fields, statistics domain).
    let p_stat = make_v3_profile(
        &w,
        &q_stat,
        "statistics",
        vec!["pep:8b:23.2"],
        vec![json!({
            "scope": "整题",
            "goal": "calculate",
            "model_id": "data_central_dispersion",
            "solution_summary": "直接套用平均数与方差定义公式计算。",
            "taxonomy_intents": ["statistical_measures"],
            "technique_tags": ["mean_median_variance"],
            "part_curriculum_nodes": ["pep:8b:23.2"],
            "attribution_source": "local_rule",
        })],
        None,
    );
    let sidecar = parse_sidecar(3, vec![p_stat.clone()]);
    assert_eq!(apply_sidecar(&w, &sidecar)["applied"], 1);
    assert_eq!(apply_sidecar(&w, &sidecar)["unchanged"], 1);

    // Disallowed goal on V3 model must be rejected.
    let mut bad_goal = p_stat.clone();
    bad_goal["parts"][0]["goal"] = json!("construct");
    assert!(
        retrieval::parse(
            &serde_json::to_vec(&json!({
                "format": "math-bank-retrieval",
                "version": 3,
                "entries": [bad_goal]
            }))
            .unwrap()
        )
        .is_err()
    );

    // Volume-level curriculum node and duplicate curriculum nodes must be rejected.
    for bad_nodes in [json!(["pep:8a"]), json!(["pep:8b:23.2", "pep:8b:23.2"])] {
        let mut bad = p_stat.clone();
        bad["curriculum_nodes"] = bad_nodes;
        assert!(
            retrieval::parse(
                &serde_json::to_vec(&json!({
                    "format": "math-bank-retrieval",
                    "version": 3,
                    "entries": [bad]
                }))
                .unwrap()
            )
            .is_err()
        );
    }

    // Legacy V2 alias model ID must be rejected in V3 sidecars, yet accepted in V2 sidecars.
    let mut bad_legacy = p_stat.clone();
    bad_legacy["domain"] = json!("algebra");
    bad_legacy["parts"][0]["model_id"] = json!("fraction_operations");
    assert!(
        retrieval::parse(
            &serde_json::to_vec(&json!({
                "format": "math-bank-retrieval",
                "version": 3,
                "entries": [bad_legacy]
            }))
            .unwrap()
        )
        .is_err()
    );
    assert!(retrieval::models::is_legacy_alias("fraction_operations"));
    assert_eq!(
        retrieval::models::get("fraction_operations")
            .unwrap()
            .id,
        "fraction_concept_domain"
    );

    // Curriculum refinement: lesson_inherited `pep:8a:15.3` is refined by usable profile `pep:8a:15.3.1`.
    let q_iso = w
        .question_insert(json!({
            "source_key": "v3:iso:1",
            "lesson": "15.3 等腰三角形",
            "stem_html": "<p>在等腰三角形ABC中，AB=AC，∠B=50°，求∠A。</p>",
            "answer_html": "<p>解：∠A=80°。</p>"
        }))
        .unwrap();
    let iso_id = q_iso["id"].as_i64().unwrap();
    let p_iso = make_v3_profile(
        &w,
        &q_iso,
        "geometry",
        vec!["pep:8a:15.3.1"],
        vec![json!({
            "scope": "整题",
            "goal": "angle",
            "model_id": "isosceles_angles",
            "solution_summary": "由等边对等角及内角和求顶角。",
        })],
        None,
    );
    apply_sidecar(&w, &parse_sidecar(3, vec![p_iso]));
    let page = w
        .questions_list(&QuestionFilter {
            curriculum_node: "pep:8a:15.3.1".into(),
            ..Default::default()
        })
        .unwrap();
    assert!(
        page.items.iter().any(|item| item["id"] == iso_id),
        "finer usable profile node must refine coarse lesson_inherited node"
    );

    // Stale profile after body edit must NOT leak into preview_models or search.
    let cur = w.question_get(qid).unwrap();
    w.question_update(
        qid,
        cur["revision"].as_i64().unwrap(),
        json!({"stem_html": "<p>修改后的全新题干内容。</p>"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    let info_after = w.retrieval_question(qid).unwrap();
    assert_eq!(info_after["profile"]["state"], "stale");
    assert_eq!(info_after["model_labels"], json!([]));
}

#[test]
fn adopted_draft_and_official_answer_survive_candidate_recall() {
    let (_d, w) = setup();
    let a = w
        .question_insert(json!({
            "source_key": "adopt:a",
            "stem_html": "<p>用科学记数法表示 0.00025。</p>"
        }))
        .unwrap();
    let b = w
        .question_insert(json!({
            "source_key": "adopt:b",
            "stem_html": "<p>用科学记数法表示 0.00038。</p>",
            "answer_html": "<p>解：3.8×10^(−4)。</p>"
        }))
        .unwrap();
    let aid = a["id"].as_i64().unwrap();
    let pa = make_v3_profile(
        &w,
        &a,
        "algebra",
        vec!["pep:8a:18.4"],
        vec![json!({
            "scope": "整题",
            "goal": "calculate",
            "model_id": "scientific_notation",
            "solution_summary": "小数点右移4位记作2.5×10^(-4)。",
        })],
        Some("<p>解：2.5×10^(−4)。</p>"),
    );
    let pb = make_v3_profile(
        &w,
        &b,
        "algebra",
        vec!["pep:8a:18.4"],
        vec![json!({
            "scope": "整题",
            "goal": "calculate",
            "model_id": "scientific_notation",
            "solution_summary": "小数点右移4位记作3.8×10^(-4)。",
        })],
        None,
    );
    apply_sidecar(&w, &parse_sidecar(3, vec![pa.clone(), pb]));

    // Adopt draft on question A -> state becomes "adopted" and answer_html gets populated.
    let info_a = w.retrieval_question(aid).unwrap();
    w.solution_review(&retrieval::Review {
        id: aid,
        source_key: "adopt:a".into(),
        expected_revision: info_a["expected_revision"].as_i64().unwrap(),
        content_digest: info_a["content_digest"].as_str().unwrap().into(),
        profile_revision: 1,
        action: "adopt".into(),
        html: None,
    })
    .unwrap();

    let out = w.retrieval_candidates(&[], 12).unwrap();
    assert_eq!(
        out["sources"].as_array().unwrap().len(),
        2,
        "both adopted-draft question and official-answer V3 question must stay in candidate recall"
    );
}

#[test]
fn symmetric_edges_forward_grade_firewall_and_guarded_cluster_closure() {
    let (_d, w) = setup();
    let q_a = w
        .question_insert(json!({
            "source_key": "clu:a",
            "stem_html": "<p>用完全平方公式化简 <math><msup><mrow><mo>(</mo><mi>x</mi><mo>+</mo><mn>2</mn><mo>)</mo></mrow><mn>2</mn></msup></math>。</p>",
            "answer_html": "<p>解：x²+4x+4。</p>"
        }))
        .unwrap();
    let q_b = w
        .question_insert(json!({
            "source_key": "clu:b",
            "stem_html": "<p>用完全平方公式化简 <math><msup><mrow><mo>(</mo><mi>y</mi><mo>+</mo><mn>3</mn><mo>)</mo></mrow><mn>2</mn></msup></math>。</p>",
            "answer_html": "<p>解：y²+6y+9。</p>"
        }))
        .unwrap();
    let q_c = w
        .question_insert(json!({
            "source_key": "clu:c",
            "stem_html": "<p>用完全平方公式化简 <math><msup><mrow><mo>(</mo><mi>a</mi><mo>+</mo><mn>5</mn><mo>)</mo></mrow><mn>2</mn></msup></math>。</p>",
            "answer_html": "<p>解：a²+10a+25。</p>"
        }))
        .unwrap();
    let q_d = w
        .question_insert(json!({
            "source_key": "clu:d",
            "stem_html": "<p>已知 a+b=5, ab=3，利用完全平方公式求 a²+b²。</p>",
            "answer_html": "<p>解：(a+b)²-2ab=19。</p>"
        }))
        .unwrap();
    let q_8b = w
        .question_insert(json!({
            "source_key": "clu:8b",
            "stem_html": "<p>八下综合：利用二次根式与完全平方公式化简 <math><msup><mrow><mo>(</mo><msqrt><mn>2</mn></msqrt><mo>+</mo><mn>1</mn><mo>)</mo></mrow><mn>2</mn></msup></math>。</p>",
            "answer_html": "<p>解：3+2√2。</p>"
        }))
        .unwrap();

    let [ai, bi, ci, di, gi] = [&q_a, &q_b, &q_c, &q_d, &q_8b].map(|q| q["id"].as_i64().unwrap());
    let mk_p = |q: &Value, node: &str, model: &str, goal: &str| {
        make_v3_profile(
            &w,
            q,
            "algebra",
            vec![node],
            vec![json!({
                "scope": "整题",
                "goal": goal,
                "model_id": model,
                "solution_summary": "套用完全平方公式展开并合并同类项。",
            })],
            None,
        )
    };
    let pa = mk_p(&q_a, "pep:8a:16.3", "perfect_square_formula", "calculate");
    let pb = mk_p(&q_b, "pep:8a:16.3", "perfect_square_formula", "calculate");
    let pc = mk_p(&q_c, "pep:8a:16.3", "perfect_square_formula", "calculate");
    let pd = mk_p(&q_d, "pep:8a:16.3", "formula_identity_transform", "calculate");
    let p8b = mk_p(&q_8b, "pep:8b:19.2", "radical_add_sub_mixed", "calculate");
    apply_sidecar(
        &w,
        &parse_sidecar(3, vec![pa.clone(), pb.clone(), pc.clone(), pd.clone(), p8b.clone()]),
    );

    // Undirected A ~eq~ B, B ~eq~ C, B ~var~ D, plus 8b -> 8a (undirected to verify forward-grade mirror guard).
    apply_edges(
        &w,
        2,
        vec![
            make_edge(&pa, "整题", &pb, "整题", "equivalent", false, Some("llm_judge"), None),
            make_edge(&pb, "整题", &pc, "整题", "equivalent", false, Some("llm_judge"), None),
            make_edge(&pb, "整题", &pd, "整题", "variant", false, Some("llm_judge"), None),
            make_edge(&p8b, "整题", &pa, "整题", "variant", false, Some("llm_judge"), None),
        ],
    );

    // 1. Symmetric resolution + guarded 1-hop closure:
    //    For A: B is direct equivalent, C is inferred_equivalent, D is inferred_variant,
    //    and 8b MUST NOT leak forward to 8a!
    let rec_a = w.recommendations_list(ai, 20).unwrap();
    let items_a = rec_a["items"].as_array().unwrap();
    let find_a = |id: i64| items_a.iter().find(|it| it["id"] == id);
    assert_eq!(find_a(bi).unwrap()["edge_tier"], "equivalent");
    assert_eq!(find_a(ci).unwrap()["edge_tier"], "inferred_equivalent");
    assert_eq!(find_a(di).unwrap()["edge_tier"], "inferred_variant");
    assert!(
        find_a(gi).is_none(),
        "8b->8a edge must NOT mirror forward into 8a->8b default recommendations"
    );

    // 8b CAN see 8a as a direct variant (downward grade is allowed).
    let rec_8b = w.recommendations_list(gi, 20).unwrap();
    assert!(
        rec_8b["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|it| it["id"] == ai)
    );

    // 2. Priority ordering: direct equivalent (B) before inferred equivalent (C) before inferred variant (D).
    let pos_b = items_a.iter().position(|it| it["id"] == bi).unwrap();
    let pos_c = items_a.iter().position(|it| it["id"] == ci).unwrap();
    let pos_d = items_a.iter().position(|it| it["id"] == di).unwrap();
    assert!(pos_b < pos_c && pos_c < pos_d, "priority order B < C < D violated: {pos_b}, {pos_c}, {pos_d}");

    // 3. Enhanced candidates with --cluster-aware --exclude-judged --per-part:
    //    Cluster {A,B,C} collapses to 1 medoid prototype of size 3!
    let cand_v2 = w
        .retrieval_candidates_v2(
            &[di],
            CandidateOptions {
                top_k: 12,
                cluster_aware: true,
                exclude_judged: false,
                per_part: true,
            },
        )
        .unwrap();
    assert_eq!(cand_v2["version"], 2);
    let clus = cand_v2["clusters"].as_object().unwrap();
    assert!(
        clus.values().any(|c| c["member_count"] == 3),
        "expected size-3 equivalence cluster in candidates output: {clus:?}"
    );
    let d_parts = cand_v2["sources"][0]["part_candidates"].as_array().unwrap();
    assert_eq!(d_parts.len(), 1);
    // Because B ~var~ D is already judged, cluster {A,B,C} is marked auto_skip(already_judged) when cluster_aware=true.
    let clu_hit = d_parts[0]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["cluster_size"] == 3)
        .expect("cluster prototype must appear in part_candidates");
    assert_eq!(clu_hit["route"], "auto_skip");
    assert_eq!(clu_hit["already_judged_tier"], "variant");

    // 4. Reject conflict guardrail: if A ~reject~ D is added, cluster quotient has conflict_count > 0,
    //    so C MUST NOT inherit variant -> D!
    apply_edges(
        &w,
        2,
        vec![make_edge(&pa, "整题", &pd, "整题", "reject", false, Some("llm_judge"), None)],
    );
    let rec_c = w.recommendations_list(ci, 20).unwrap();
    assert!(
        !rec_c["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|it| it["id"] == di),
        "quotient conflict must block inferred variant C -> D"
    );

    // 5. Edge V2 metadata (`origin`, `inferred_from`, `directed`) survives export roundtrip.
    apply_edges(
        &w,
        2,
        vec![make_edge(
            &p8b,
            "整题",
            &pb,
            "整题",
            "related",
            true,
            Some("cluster_inherit"),
            Some("C:1:整题"),
        )],
    );
    let exported = w.retrieval_edges_export().unwrap();
    assert_eq!(exported["version"], 2);
    let found = exported["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["source_key"] == "clu:8b" && e["target_key"] == "clu:b")
        .unwrap();
    assert_eq!(found["directed"], true);
    assert_eq!(found["origin"], "cluster_inherit");
    assert_eq!(found["inferred_from"], "C:1:整题");
}

#[test]
fn preclassify_high_confidence_gating_and_audit_graph_contract() {
    let (_d, w) = setup();

    // Seed 4 verified scientific_notation examples in DB.
    let mut seed_profiles = Vec::new();
    for (i, num) in [(1, "0.00012"), (2, "0.00045"), (3, "0.00089"), (4, "0.00031")] {
        let q = w
            .question_insert(json!({
                "source_key": format!("sci:seed:{i}"),
                "lesson": "18.4 整数指数幂",
                "stem_html": format!("<p>用科学记数法表示 {num}，写成 <math><mi>a</mi><mo>×</mo><msup><mn>10</mn><mrow><mo>−</mo><mi>n</mi></mrow></msup></math> 的形式。</p>"),
                "answer_html": "<p>解：利用负整数指数幂与科学记数法表示。</p>"
            }))
            .unwrap();
        seed_profiles.push(make_v3_profile(
            &w,
            &q,
            "algebra",
            vec!["pep:8a:18.4"],
            vec![json!({
                "scope": "整题",
                "goal": "calculate",
                "model_id": "scientific_notation",
                "solution_summary": "将小数点右移确定负指数并用科学记数法表示。",
                "technique_tags": ["sci_notation_shift"],
            })],
            None,
        ));
    }
    apply_sidecar(&w, &parse_sidecar(3, seed_profiles.clone()));

    // New unprofiled clean text question -> should hit `high` confidence, `needs_llm == false`!
    let q_new = w
        .question_insert(json!({
            "source_key": "sci:new:clean",
            "lesson": "18.4 整数指数幂",
            "stem_html": "<p>用科学记数法表示 0.00067，写成 <math><mi>a</mi><mo>×</mo><msup><mn>10</mn><mrow><mo>−</mo><mi>n</mi></mrow></msup></math> 的形式。</p>"
        }))
        .unwrap();
    // New unprofiled question with an image -> MUST escalate (`needs_llm == true`, `has_images`).
    let q_img = w
        .question_insert(json!({
            "source_key": "sci:new:img",
            "lesson": "18.4 整数指数幂",
            "stem_html": "<p>如图，用科学记数法表示 0.00067。<svg width='10' height='10'></svg></p>"
        }))
        .unwrap();

    let nid = q_new["id"].as_i64().unwrap();
    let iid = q_img["id"].as_i64().unwrap();
    let pre = w.retrieval_preclassify(&[nid, iid]).unwrap();
    assert_eq!(pre["format"], "math-bank-preclassify");
    assert_eq!(pre["version"], 1);
    assert_eq!(pre["catalogue_version"], 2);
    let items = pre["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);

    let clean_item = &items[0];
    assert_eq!(clean_item["id"], nid);
    assert_eq!(clean_item["domain"], "algebra");
    assert_eq!(clean_item["confidence_band"], "high", "clean item: {clean_item}");
    assert_eq!(clean_item["needs_llm"], false);
    assert_eq!(clean_item["parts"][0]["suggested_model_id"], "scientific_notation");
    assert_eq!(clean_item["parts"][0]["suggested_goal"], "calculate");

    let img_item = &items[1];
    assert_eq!(img_item["id"], iid);
    assert_eq!(img_item["has_images"], true);
    assert_eq!(img_item["needs_llm"], true);
    assert!(
        img_item["escalate_reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == "has_images")
    );

    // Offline read-only snapshot audit-graph check.
    let cfg = w.config().clone();
    drop(w);
    let snap = ReadOnlySnapshot::open(cfg.clone()).unwrap();
    let audit = snap.retrieval_audit_graph().unwrap();
    assert_eq!(audit["format"], "math-bank-graph-audit");
    assert_eq!(audit["version"], 1);
    assert_eq!(audit["summary"]["questions"], 6);
    assert_eq!(audit["summary"]["usable_profiles"], 4);
    assert_eq!(audit["attribution"]["legacy_model_id_parts"], 0);
    assert_eq!(audit["attribution"]["disallowed_goal_parts"], 0);
    assert_eq!(audit["edges"]["cross_grade_upward_default_edges"], 0);
    // Also verify ReadOnlySnapshot::retrieval_preclassify works without creating WAL/SHM.
    let snap_pre = snap.retrieval_preclassify(&[nid]).unwrap();
    assert_eq!(snap_pre["items"][0]["confidence_band"], "high");
    assert!(!cfg.database_path().with_extension("sqlite3-wal").exists());
}

#[test]
fn verifier_phase3a_regressions_quotient_conflict_quarantine_audit_and_multipart_math_scope() {
    let (_d, w) = setup();

    // 1. Mixed-directed quotient conflict + related non-overwrite + undirected cross-grade audit + quarantined related edge.
    let qa = w.question_insert(json!({"source_key":"reg:a","stem_html":"<p>化简 <math><msup><mrow><mo>(</mo><mi>x</mi><mo>+</mo><mn>1</mn><mo>)</mo></mrow><mn>2</mn></msup></math></p>","answer_html":"<p>x²+2x+1</p>"})).unwrap();
    let qb = w.question_insert(json!({"source_key":"reg:b","stem_html":"<p>化简 <math><msup><mrow><mo>(</mo><mi>y</mi><mo>+</mo><mn>2</mn><mo>)</mo></mrow><mn>2</mn></msup></math></p>","answer_html":"<p>y²+4y+4</p>"})).unwrap();
    let qc = w.question_insert(json!({"source_key":"reg:c","stem_html":"<p>化简 <math><msup><mrow><mo>(</mo><mi>m</mi><mo>+</mo><mn>3</mn><mo>)</mo></mrow><mn>2</mn></msup></math></p>","answer_html":"<p>m²+6m+9</p>"})).unwrap();
    let qd = w.question_insert(json!({"source_key":"reg:d","stem_html":"<p>化简 <math><msup><mrow><mo>(</mo><mi>a</mi><mo>−</mo><mn>4</mn><mo>)</mo></mrow><mn>2</mn></msup></math></p>","answer_html":"<p>a²-8a+16</p>"})).unwrap();
    let qe = w.question_insert(json!({"source_key":"reg:e","stem_html":"<p>化简 <math><msup><mrow><mo>(</mo><mi>b</mi><mo>−</mo><mn>5</mn><mo>)</mo></mrow><mn>2</mn></msup></math></p>","answer_html":"<p>b²-10b+25</p>"})).unwrap();
    let q8b = w.question_insert(json!({"source_key":"reg:8b","stem_html":"<p>八下化简 <math><msup><mrow><mo>(</mo><msqrt><mn>3</mn></msqrt><mo>+</mo><mn>1</mn><mo>)</mo></mrow><mn>2</mn></msup></math></p>","answer_html":"<p>4+2√3</p>"})).unwrap();
    let q_nr = w.question_insert(json!({"source_key":"reg:nr","stem_html":"<p>原题条件待核验。</p>"})).unwrap();

    let [_ai, _bi, ci, di, ei, _gi, _nri] = [&qa, &qb, &qc, &qd, &qe, &q8b, &q_nr]
        .map(|q| q["id"].as_i64().unwrap());

    let mk = |q: &Value, node: &str, model: &str| {
        make_v3_profile(
            &w,
            q,
            "algebra",
            vec![node],
            vec![json!({
                "scope": "整题",
                "goal": "calculate",
                "model_id": model,
                "solution_summary": "套用完全平方公式展开化简。",
            })],
            None,
        )
    };
    let pa = mk(&qa, "pep:8a:16.3", "perfect_square_formula");
    let pb = mk(&qb, "pep:8a:16.3", "perfect_square_formula");
    let pc = mk(&qc, "pep:8a:16.3", "perfect_square_formula");
    let pd = mk(&qd, "pep:8a:16.3", "perfect_square_formula");
    let pe = mk(&qe, "pep:8a:16.3", "perfect_square_formula");
    let p8b = mk(&q8b, "pep:8b:19.2", "radical_add_sub_mixed");
    let mut p_nr = mk(&q_nr, "pep:8a:16.3", "perfect_square_formula");
    p_nr["status"] = json!("needs_review");
    p_nr["reasons"] = json!(["题干条件缺失"]);

    apply_sidecar(
        &w,
        &parse_sidecar(
            3,
            vec![
                pa.clone(),
                pb.clone(),
                pc.clone(),
                pd.clone(),
                pe.clone(),
                p8b.clone(),
                p_nr.clone(),
            ],
        ),
    );

    // Cluster1 = {A, B, C}; Cluster2 = {D}; Cluster3 = {E}.
    // Undirected B~var~D + DIRECTED A~rej~D -> mixed-directed conflict MUST block C -> D inference & auto_inherit!
    // Undirected B~var~E + undirected A~rel~E -> `related` MUST NOT overwrite `variant` auto_inherit for C -> E!
    // Undirected 8b~var~A -> downward undirected cross-grade leak flagged in audit-graph.
    // Fresh `related` edge between A and needs_review Q -> MUST NOT inflate `stale_binding_edges`!
    apply_edges(
        &w,
        2,
        vec![
            make_edge(&pa, "整题", &pb, "整题", "equivalent", false, Some("llm_judge"), None),
            make_edge(&pb, "整题", &pc, "整题", "equivalent", false, Some("llm_judge"), None),
            make_edge(&pb, "整题", &pd, "整题", "variant", false, Some("llm_judge"), None),
            make_edge(&pa, "整题", &pd, "整题", "reject", true, Some("llm_judge"), None),
            make_edge(&pb, "整题", &pe, "整题", "variant", false, Some("llm_judge"), None),
            make_edge(&pa, "整题", &pe, "整题", "related", false, Some("llm_judge"), None),
            make_edge(&p8b, "整题", &pa, "整题", "variant", false, Some("llm_judge"), None),
            make_edge(&pa, "整题", &p_nr, "整题", "related", false, Some("llm_judge"), None),
        ],
    );

    // Mixed-directed reject MUST block 1-hop runtime inferred_variant C -> D!
    let rec_c = w.recommendations_list(ci, 20).unwrap();
    let items_c = rec_c["items"].as_array().unwrap();
    assert!(
        !items_c.iter().any(|it| it["id"] == di && it["edge_tier"] == "inferred_variant"),
        "directed reject A->D must set conflict_count>0 and block inferred_variant C->D"
    );
    assert!(
        items_c.iter().any(|it| it["id"] == ei && it["edge_tier"] == "inferred_variant"),
        "clean variant B->E alongside related A->E must still infer C->E"
    );

    // In candidates --cluster-aware, C->D must NOT be auto_inherit (conflict), while C->E MUST be auto_inherit (`related` must not overwrite `variant`)!
    let cand_c = w
        .retrieval_candidates_v2(
            &[ci],
            CandidateOptions {
                top_k: 12,
                cluster_aware: true,
                exclude_judged: false,
                per_part: true,
            },
        )
        .unwrap();
    let c_list = cand_c["sources"][0]["part_candidates"][0]["candidates"]
        .as_array()
        .unwrap();
    let hit_d = c_list.iter().find(|x| x["id"] == di).unwrap();
    assert_ne!(
        hit_d["route"], "auto_inherit",
        "mixed-directed reject conflict must prevent auto_inherit on C->D"
    );
    let hit_e = c_list.iter().find(|x| x["id"] == ei).unwrap();
    assert_eq!(
        hit_e["route"], "auto_inherit",
        "related quotient edge must NOT overwrite variant auto_inherit on C->E"
    );

    // audit-graph: valid `related` edge on needs_review Q MUST NOT be counted as stale_binding_edges;
    // downward undirected 8b->8a default edge MUST be flagged as undirected_cross_grade_leaks.
    let audit = w.retrieval_audit_graph().unwrap();
    assert_eq!(
        audit["summary"]["stale_binding_edges"], 0,
        "fresh related edge on needs_review Q must not be counted as stale: {audit}"
    );
    assert_eq!(
        audit["edges"]["undirected_cross_grade_leaks"], 1,
        "downward undirected 8b->8a default edge must be flagged: {audit}"
    );

    // 2. Multi-part question with heavy MathML before/between parts must slice exact per-part scopes in preclassify.
    let q_mp = w
        .question_insert(json!({
            "source_key": "reg:mp:math",
            "stem_html": "<p>在△ABC中，已知 <math><mfrac><mrow><mi>A</mi><mi>B</mi><mo>+</mo><mi>B</mi><mi>C</mi></mrow><mn>2</mn></mfrac><mo>=</mo><mn>5</mn></math>。</p><p>（1）求证：△ABC≌△DEF；</p><p>（2）用尺规作图作出线段AB的垂直平分线，保留作图痕迹。</p>"
        }))
        .unwrap();
    let mpid = q_mp["id"].as_i64().unwrap();
    let pre = w.retrieval_preclassify(&[mpid]).unwrap();
    let parts = pre["items"][0]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["scope"], "第（1）问");
    assert_eq!(parts[0]["suggested_goal"], "prove", "part 1 must slice prove text accurately: {parts:?}");
    assert_eq!(parts[1]["scope"], "第（2）问");
    assert_eq!(parts[1]["suggested_goal"], "construct", "part 2 must slice construct text accurately: {parts:?}");
}
