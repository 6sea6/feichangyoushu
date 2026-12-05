use math_bank_core::{
    Workspace, WorkspaceConfig,
    export_input::{ExportFormat, ExportRequest, ExportSource},
    retrieval::{self, Profile, Sidecar},
};
use serde_json::{Value, json};
#[test]
fn authoring_quarantine_is_not_missing_enrichment_and_expires_with_binding() {
    let (_d,w)=setup();let a=add(&w,"pending-source");let b=add(&w,"usable-neighbor");
    let ai=a["id"].as_i64().unwrap();let bi=b["id"].as_i64().unwrap();
    let mut pa=profile(&w,&a);let pb=profile(&w,&b);
    for status in ["needs_review","abstained"] {
        pa.status=status.into();pa.reasons=vec!["给定条件尚待核实".into()];pa.profile_revision+=1;
        apply(&w,&side(vec![pa.clone(),pb.clone()]));
        let r=w.recommendations_list(ai,50).unwrap();
        assert_eq!(r["items"],json!([]));assert_eq!(r["references"],json!([]));
        let r=w.recommendations_list(bi,50).unwrap();
        assert!(!r["items"].as_array().unwrap().iter().chain(r["references"].as_array().unwrap()).any(|q|q["id"]==ai));
    }
    w.question_update(ai,a["revision"].as_i64().unwrap(),json!({"stem_html":"<p>修改后的代数题：分解因式 x²−1。</p>"}).as_object().unwrap().clone()).unwrap();
    assert_eq!(w.retrieval_question(ai).unwrap()["profile"]["state"],"stale");
    assert!(!w.recommendations_list(ai,50).unwrap()["message"].as_str().unwrap().contains("待复核"));
}
#[test]
fn source_math_semantics_and_full_compound_choice_cannot_be_bypassed() {
    let (_d,w)=setup();
    let source="<p>正方形的面积为（ ）</p><p>A.<math><msqrt><mn>3</mn></msqrt></math></p><p>B.<math><msqrt><mn>5</mn></msqrt></math></p><p>C.3</p><p>D.5</p>";
    let q=w.question_insert(json!({"source_key":"compound-result","stem_html":source,"knowledge":[],"methods":[]})).unwrap();
    let mut p=profile(&w,&q);p.anchors.clear();
    p.solution_draft.as_mut().unwrap().html="<p>解：过P作垂线，由全等得两直角边分别为2和1。于是<math><mi>PQ</mi><mo>²</mo><mo>=</mo><mn>2</mn><mo>²</mo><mo>+</mo><mn>1</mn><mo>²</mo><mo>=</mo><mn>5</mn></math>，正方形面积为5，故选 B。</p>".into();
    let full=math_bank_core::retrieval::semantic_text(&p.solution_draft.as_ref().unwrap().html);
    for r in &mut p.parts[0].routes {r.action_evidence=std::collections::BTreeMap::from([("reflect_endpoint".into(),vec![full.clone()]),("straighten_path".into(),vec![full.clone()])]);}
    assert!(w.retrieval_preview(&side(vec![p])).unwrap_err().to_string().contains("选择字母"));
    let q=w.question_insert(json!({"source_key":"root-triples","stem_html":"<p>以下各组数为边长，能够组成直角三角形的是（ ）</p><p>A.1，<math><msqrt><mn>2</mn></msqrt></math>，<math><msqrt><mn>3</mn></msqrt></math></p><p>B.3，4，6</p>","knowledge":[],"methods":[]})).unwrap();
    let mut p=profile(&w,&q);p.anchors.clear();p.solution_draft.as_mut().unwrap().html="<p>解：故选 B。</p>".into();
    assert!(w.retrieval_preview(&side(vec![p])).unwrap_err().to_string().contains("源题三边"));
    let q=w.question_insert(json!({"source_key":"root-coordinate","stem_html":"<p>在坐标系中，点R的坐标为<math><mrow><mo>(</mo><mn>1</mn><mo>,</mo><msqrt><mn>3</mn></msqrt><mo>)</mo></mrow></math>，则OR的长为____。</p>","knowledge":[],"methods":[]})).unwrap();
    let mut p=profile(&w,&q);p.anchors.clear();p.solution_draft.as_mut().unwrap().html="<p>解：OR=√10。</p>".into();
    assert!(w.retrieval_preview(&side(vec![p.clone()])).unwrap_err().to_string().contains("原点距离"));
    p.solution_draft.as_mut().unwrap().html="<p>解：OR=2。</p>".into();assert!(w.retrieval_preview(&side(vec![p])).is_ok());
    assert!(retrieval::semantic_text("<math><mfrac><mn>1</mn><msqrt><mn>3</mn></msqrt></mfrac></math>").contains("(1)/(√(3))"));
    assert_eq!(retrieval::semantic_text("<span class=\"fraction\"><span>5</span><span>4</span></span>"),"(5)/(4)");
    assert_eq!(retrieval::semantic_text("<math><mo>(</mo><mi>x</mi><mo>+</mo><mn>1</mn><msup><mo>)</mo><mn>2</mn></msup></math>"),"(x+1)^(2)");
}
fn setup() -> (tempfile::TempDir, Workspace) {
    let d = tempfile::tempdir().unwrap();
    let w = Workspace::open(WorkspaceConfig::new(d.path().join("workspace")).unwrap()).unwrap();
    (d, w)
}
fn add(w: &Workspace, key: &str) -> Value {
    w.question_insert(json!({"source_key":key,"stem_html":"<p>点P在直线l上，求PA+PB最小值。</p>","answer_html":"","knowledge":[],"methods":[]})).unwrap()
}
fn profile(w: &Workspace, q: &Value) -> Profile {
    let v = w.retrieval_question(q["id"].as_i64().unwrap()).unwrap();
    serde_json::from_value(json!({
 "source_key":v["source_key"],"expected_revision":v["expected_revision"],"binding_mode":"revision","profile_revision":1,"content_digest":v["content_digest"],"asset_hashes":v["asset_hashes"],"answer_digest":v["answer_digest"],"status":"usable","curriculum_nodes":[],
 "entities":[{"id":"P","kind":"point","label":"动点"}],"facts":[{"id":"f","origin":"stem","relation":"on_line","entities":["P"],"statement":"动点在线上","support":[]}],
 "parts":[{"scope":"整题","goal":"min_path","conditions":["one_boundary","same_side"],"routes":[{"id":"r","core_actions":["反射一端","拉直路径"],"theorems":["轴对称保距","两点之间线段最短"],"support_steps":[],"facts":["f"],"checks":["交点位于规定直线上"],"status":"checked"}]}],
 "anchors":[{"id":"A05","scope":"整题","relation":"exact_variant"}],"reasons":[],"provenance":"isolated synthetic test",
 "solution_draft":{"html":"<p>解：作对称点，连接后与直线相交。</p>","origin":"no_reference_solve","verification":"self_checked"}
})).unwrap()
}
fn side(entries: Vec<Profile>) -> Sidecar {
    Sidecar {
        format: "math-bank-retrieval".into(),
        version: 1,
        entries,
    }
}
fn apply(w: &Workspace, s: &Sidecar) -> Value {
    let v = w.retrieval_preview(s).unwrap();
    w.retrieval_apply(s, v["token"].as_str().unwrap()).unwrap()
}
fn export(w: &Workspace, id: i64, teacher: bool) -> Value {
    w.export_input(&ExportRequest {
        source: ExportSource::Catalog {
            question_ids: vec![id],
        },
        format: ExportFormat::Docx,
        teacher,
        title: None,
        settings: None,
    })
    .unwrap()
    .questions
    .remove(0)
}
#[test]
fn separate_authorities_idempotence_adoption_rejection_and_student_erasure() {
    let (_d, w) = setup();
    let q = add(&w, "fixture");
    let id = q["id"].as_i64().unwrap();
    let p = profile(&w, &q);
    let s = side(vec![p.clone()]);
    assert_eq!(apply(&w, &s)["applied"], 1);
    assert_eq!(apply(&w, &s)["unchanged"], 1);
    assert_eq!(w.question_get(id).unwrap()["answer_html"], "");
    assert!(
        export(&w, id, true)["answer_html"]
            .as_str()
            .unwrap()
            .starts_with(&format!("<p>{}</p>", retrieval::NOTE))
    );
    assert!(export(&w, id, false).get("answer_html").is_none());
    let mut r:retrieval::Review=serde_json::from_value(json!({"id":id,"source_key":p.source_key,"expected_revision":q["revision"],"content_digest":p.content_digest,"profile_revision":1,"action":"adopt","html":"<p>解：教师修订后的正式推导。</p>"})).unwrap();
    r.expected_revision += 1;
    assert!(w.solution_review(&r).is_err());
    r.expected_revision -= 1;
    w.solution_review(&r).unwrap();
    assert!(w.solution_review(&r).is_err());
    assert!(
        !export(&w, id, true)["answer_html"]
            .as_str()
            .unwrap()
            .contains(retrieval::NOTE)
    );
    assert!(export(&w, id, false).get("answer_html").is_none());
    assert_eq!(w.question_get(id).unwrap()["answer_reviewed"], true);
    assert!(w.question_get(id).unwrap()["updated_at"].as_str().is_some_and(|s| !s.is_empty()));
    assert_eq!(apply(&w, &s)["unchanged"], 1);
    w.rebuild_projections().unwrap();
    assert_eq!(
        w.retrieval_question(id).unwrap()["draft"]["state"],
        "adopted"
    );
    let q2 = add(&w, "reject");
    let p2 = profile(&w, &q2);
    apply(&w, &side(vec![p2.clone()]));
    let r:retrieval::Review=serde_json::from_value(json!({"id":q2["id"],"source_key":p2.source_key,"expected_revision":q2["revision"],"content_digest":p2.content_digest,"profile_revision":1,"action":"reject","html":null})).unwrap();
    w.solution_review(&r).unwrap();
    let mut newer = p2;
    newer.profile_revision = 2;
    apply(&w, &side(vec![newer]));
    assert!(
        export(&w, q2["id"].as_i64().unwrap(), true)
            .get("answer_html")
            .is_none()
    );
}
#[test]
fn digest_ignores_layout_and_alt_but_tracks_semantics_and_image_bytes() {
    let (d, w) = setup();
    let assets = w.config().assets_path();
    std::fs::create_dir_all(&assets).unwrap();
    let file = assets.join(format!("{}.png", "a".repeat(64)));
    std::fs::write(&file, b"approved bytes").unwrap();
    let mut q = json!({"stem_html":format!("<p style='left:3px'>求 x+2<img src='/assets/{}.png' alt='旧图注'></p>","a".repeat(64))});
    let first = retrieval::content_digest(&q, &assets).unwrap().0;
    q["stem_html"] = q["stem_html"]
        .as_str()
        .unwrap()
        .replace("3px", "100px")
        .replace("旧图注", "新来源图注")
        .into();
    q["id"] = 9.into();
    q["answer_html"] = "答案16".into();
    q["source_key"] = "new-source".into();
    assert_eq!(first, retrieval::content_digest(&q, &assets).unwrap().0);
    std::fs::write(&file, b"changed figure").unwrap();
    assert_ne!(first, retrieval::content_digest(&q, &assets).unwrap().0);
    let mut last = retrieval::content_digest(&q, &assets).unwrap().0;
    for byte in 0..40u8 {
        std::fs::write(&file, [byte;14]).unwrap();
        let next=retrieval::content_digest(&q,&assets).unwrap().0;
        assert_ne!(last,next,"equal-length rapid rewrites must invalidate");last=next;
    }
    let before = retrieval::content_digest(&q, &assets).unwrap().0;
    q["stem_html"] = q["stem_html"]
        .as_str()
        .unwrap()
        .replace("x+2", "x+3")
        .into();
    assert_ne!(before, retrieval::content_digest(&q, &assets).unwrap().0);
    drop(d);
}
#[test]
fn body_changes_stale_drafts_and_atomic_import_rejects_all_on_one_conflict() {
    let (_d, w) = setup();
    let a = add(&w, "a");
    let b = add(&w, "b");
    let pa = profile(&w, &a);
    let pb = profile(&w, &b);
    let s = side(vec![pa.clone(), pb]);
    let preview = w.retrieval_preview(&s).unwrap();
    w.question_update(
        b["id"].as_i64().unwrap(),
        b["revision"].as_i64().unwrap(),
        json!({"stem_html":"<p>计算另外的式子。</p>"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    assert!(
        w.retrieval_apply(&s, preview["token"].as_str().unwrap())
            .is_err()
    );
    assert!(w.retrieval_question(a["id"].as_i64().unwrap()).unwrap()["profile"].is_null());
    apply(&w, &side(vec![pa]));
    w.question_update(
        a["id"].as_i64().unwrap(),
        a["revision"].as_i64().unwrap(),
        json!({"stem_html":"<p>改成求面积。</p>"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    let i = w.retrieval_question(a["id"].as_i64().unwrap()).unwrap();
    assert_eq!(i["profile"]["state"], "stale");
    assert_eq!(i["draft"]["state"], "stale");
    assert!(
        export(&w, a["id"].as_i64().unwrap(), true)
            .get("answer_html")
            .is_none()
    );
}
#[test]
fn checked_routes_teacher_veto_and_rebuild_have_content_scoped_authority() {
    let (_d, w) = setup();
    let a = add(&w, "left");
    let mut b = add(&w, "right");
    b = w
        .question_update(
            b["id"].as_i64().unwrap(),
            b["revision"].as_i64().unwrap(),
            json!({"stem_html":"<p>在直线上找到一点，使到两个固定地点路程总和最短。</p>"})
                .as_object()
                .unwrap()
                .clone(),
        )
        .unwrap();
    let pa = profile(&w, &a);
    let mut pb = profile(&w, &b);
    let ai = a["id"].as_i64().unwrap();
    let bi = b["id"].as_i64().unwrap();
    apply(&w, &side(vec![pa.clone(), pb.clone()]));
    let r = w.recommendations_list(ai, 10).unwrap();
    assert!(
        r["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["id"] == bi && q["match_kind"] == "whole_variant")
    );
    let lookup = || {
        w.taxonomy_reverse_lookup(
            &serde_json::from_value(json!({"term_id":"T01","keywords":[],"example_ids":[ai]}))
                .unwrap(),
        )
        .unwrap()
    };
    assert!(
        lookup()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["question"]["id"] == bi)
    );
    let f:retrieval::Feedback=serde_json::from_value(json!({"original":ai,"candidate":bi,"original_digest":pa.content_digest,"candidate_digest":pb.content_digest,"original_scope":"整题","candidate_scope":"整题","verdict":"reject"})).unwrap();
    w.recommendation_feedback(&f).unwrap();
    let reverse = lookup();
    assert!(
        !reverse["items"]
            .as_array()
            .unwrap()
            .iter()
            .chain(reverse["references"].as_array().unwrap())
            .any(|r| r["question"]["id"] == bi)
    );

    w.rebuild_projections().unwrap();
    pb.profile_revision = 2;
    apply(&w, &side(vec![pb]));
    assert!(
        !w.recommendations_list(ai, 10).unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["id"] == bi)
    );
}
#[test]
fn strict_protocol_rejects_unknown_keys_unchecked_routes_and_circular_facts() {
    let (_d, w) = setup();
    let q = add(&w, "s");
    let p = profile(&w, &q);
    let s = side(vec![p]);
    assert_eq!(retrieval::anchors().as_array().unwrap().len(), 14);
    let mut v = serde_json::to_value(&s).unwrap();
    v["entries"][0]["extra"] = true.into();
    assert!(retrieval::parse(&serde_json::to_vec(&v).unwrap()).is_err());
    let mut unsafe_html = s.clone();
    unsafe_html.entries[0].solution_draft.as_mut().unwrap().html =
        "<script>alert(1)</script><p>解：正文</p>".into();
    assert!(retrieval::validate(&unsafe_html).is_err());
    let mut broken = s.clone();
    broken.entries[0].parts[0].routes[0].checks.clear();
    assert!(retrieval::validate(&broken).is_err());
    let mut broken = s;
    broken.entries[0].facts[0].origin = "derived".into();
    broken.entries[0].facts[0].support = vec!["f".into()];
    assert!(retrieval::validate(&broken).is_err());
}
#[test]
fn backup_contains_business_tables_and_legacy_without_them_upgrades() {
    let (d, w) = setup();
    let q = add(&w, "saved");
    let id = q["id"].as_i64().unwrap();
    apply(&w, &side(vec![profile(&w, &q)]));
    let target = d.path().join("backup.zip");
    w.backup_create(&target, || false).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(target).unwrap()).unwrap();
    let db = d.path().join("restored.sqlite3");
    std::io::copy(
        &mut zip.by_name("bank.sqlite3").unwrap(),
        &mut std::fs::File::create(&db).unwrap(),
    )
    .unwrap();
    let c = rusqlite::Connection::open(db).unwrap();
    assert_eq!(
        c.query_row::<i64, _, _>("SELECT count(*) FROM solution_drafts", [], |r| r.get(0))
            .unwrap(),
        1
    );
    assert_eq!(
        c.query_row::<i64, _, _>("SELECT count(*) FROM retrieval_profiles", [], |r| r.get(0))
            .unwrap(),
        1
    );
    let cfg = w.config().clone();
    drop(w);
    let c = rusqlite::Connection::open(cfg.database_path()).unwrap();
    c.execute_batch("DROP TABLE solution_drafts;DROP TABLE retrieval_profiles;DROP TABLE recommendation_feedback;").unwrap();
    drop(c);
    let w = Workspace::open(cfg).unwrap();
    assert!(w.retrieval_question(id).unwrap()["draft"].is_null());
}

#[test]
fn enriching_an_algebra_source_alone_does_not_promote_unqualified_candidates() {
    let (_d, w) = setup();
    let a = w
        .question_insert(json!({"source_key":"algebra","stem_html":"<p>计算 (a+b)(a-b)。</p>"}))
        .unwrap();
    for (key, body) in [
        ("similar", "<p>计算 (x+y)(x-y)。</p>"),
        ("other", "<p>解方程 x+2=9。</p>"),
    ] {
        w.question_insert(json!({"source_key":key,"stem_html":body}))
            .unwrap();
    }
    let id = a["id"].as_i64().unwrap();
    let before = w.recommendations_list(id, 50).unwrap();
    let mut p = profile(&w, &a);
    p.parts[0].goal = "calculate".into();
    p.parts[0].routes[0].core_actions = vec!["平方差展开".into()];
    p.anchors.clear();
    apply(&w, &side(vec![p]));
    let after = w.recommendations_list(id, 50).unwrap();
    assert_eq!(before["items"], after["items"]);
    assert_eq!(before["total"], after["total"]);
}

#[test]
fn portable_package_binding_still_locks_receiving_revision_and_never_overwrites_formal_answer() {
    let (_d, w) = setup();
    let a = add(&w, "portable");
    let mut p = profile(&w, &a);
    p.binding_mode = "content".into();
    p.expected_revision = 99;
    let s = side(vec![p]);
    let plan = w.retrieval_preview(&s).unwrap();
    assert_eq!(plan["conflicts"], 0);
    w.question_update(
        a["id"].as_i64().unwrap(),
        a["revision"].as_i64().unwrap(),
        json!({"notes":"教师备注改变版本，正文未变"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    assert!(
        w.retrieval_apply(&s, plan["token"].as_str().unwrap())
            .is_err()
    );
    apply(&w, &s);
    let current = w.question_get(a["id"].as_i64().unwrap()).unwrap();
    w.question_update(
        a["id"].as_i64().unwrap(),
        current["revision"].as_i64().unwrap(),
        json!({"answer_html":"<p>原稿答案</p>"})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    let info = w.retrieval_question(a["id"].as_i64().unwrap()).unwrap();
    let r=serde_json::from_value(json!({"id":a["id"],"source_key":a["source_key"],"expected_revision":info["expected_revision"],"content_digest":info["content_digest"],"profile_revision":1,"action":"adopt","html":null})).unwrap();
    assert!(w.solution_review(&r).is_err());
    assert_eq!(
        export(&w, a["id"].as_i64().unwrap(), true)["answer_html"],
        "<p>原稿答案</p>"
    );
}

#[test]
fn backup_restore_reopens_drafts_profiles_and_teacher_feedback() {
    struct NoBinaries;
    impl math_bank_core::backup_restore::BackupBinaryValidator for NoBinaries {
        fn validate_asset(
            &self,
            _: &str,
            _: std::fs::File,
        ) -> Result<(), math_bank_core::CoreError> {
            panic!("fixture has no assets")
        }
        fn validate_original(
            &self,
            _: &str,
            _: std::fs::File,
        ) -> Result<(), math_bank_core::CoreError> {
            panic!("fixture has no originals")
        }
    }
    let (d, w) = setup();
    let q = add(&w, "restore");
    let id = q["id"].as_i64().unwrap();
    apply(&w, &side(vec![profile(&w, &q)]));
    let other = add(&w, "restore-feedback");
    let other_id = other["id"].as_i64().unwrap();
    let a = w.retrieval_question(id).unwrap();
    let b = w.retrieval_question(other_id).unwrap();
    w.recommendation_feedback(&serde_json::from_value(json!({"original":id,"candidate":other_id,"original_digest":a["content_digest"],"candidate_digest":b["content_digest"],"original_scope":"整题","candidate_scope":"整题","verdict":"reject"})).unwrap()).unwrap();
    let before = w.retrieval_question(id).unwrap();
    let file = d.path().join("verified.zip");
    w.backup_create(&file, || false).unwrap();
    let b = math_bank_core::backup_restore::ValidatedBackup::open(
        &mut math_bank_core::archive::AbsoluteFile::open(file).unwrap(),
        d.path(),
        &NoBinaries,
        || false,
    )
    .unwrap();
    let fresh = Workspace::open(WorkspaceConfig::new(d.path().join("fresh")).unwrap()).unwrap();
    fresh.backup_restore(&b, || false).unwrap();
    assert_eq!(before, fresh.retrieval_question(id).unwrap());
    assert!(
        !fresh.recommendations_list(id, 10).unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|q| q["id"] == other_id)
    );
    assert!(
        export(&fresh, id, true)["answer_html"]
            .as_str()
            .unwrap()
            .contains(retrieval::NOTE)
    );
}

#[test]
fn teacher_confirmation_preserves_subquestion_scope_and_expires_on_content_change(){
 let (_d,w)=setup();
 let a=w.question_insert(json!({"source_key":"scoped-feedback","stem_html":"<p>（1）判断给定数是否为正数。</p><p>（2）计算整式。</p>"})).unwrap();
 let b=add(&w,"scoped-candidate");let ai=a["id"].as_i64().unwrap();let bi=b["id"].as_i64().unwrap();
 let x=w.retrieval_question(ai).unwrap();let y=w.retrieval_question(bi).unwrap();
 w.recommendation_feedback(&serde_json::from_value(json!({"original":ai,"candidate":bi,"original_digest":x["content_digest"],"candidate_digest":y["content_digest"],"original_scope":"第（1）问","candidate_scope":"整题","verdict":"pair"})).unwrap()).unwrap();
 let result=w.recommendations_list(ai,10).unwrap();
 let row=result["items"].as_array().unwrap().iter().find(|q|q["id"]==bi).unwrap();
 assert_eq!(row["match_kind"],"part_variant");assert_eq!(row["original_scope"],"第（1）问");
 w.question_update(ai,a["revision"].as_i64().unwrap(),json!({"stem_html":"<p>计算一个整式。</p>"}).as_object().unwrap().clone()).unwrap();
 assert!(!w.recommendations_list(ai,10).unwrap()["items"].as_array().unwrap().iter().any(|q|q["id"]==bi));
}

#[test]
fn controlled_synonyms_variants_and_one_sided_boundaries() {
    let (_d,w)=setup();
    let a=add(&w,"batch-a");
    let b=w.question_insert(json!({"source_key":"batch-b","stem_html":"<p>两定点同侧，动点在直线上，求两段距离和最小。</p>"})).unwrap();
    let c=w.question_insert(json!({"source_key":"legacy","stem_html":"<p>等腰三角形有中点，求证两直角三角形全等。</p>"})).unwrap();
    let mut pa=profile(&w,&a);let mut pb=profile(&w,&b);
    for p in [&mut pa,&mut pb]{p.semantic_version=1;p.domain="geometry".into();p.parts[0].conditions=vec!["单直线约束".into(),"两定点同侧".into()];}
    pb.parts[0].conditions=vec!["同侧两定点".into(),"单直线约束".into()];
    pb.parts[0].routes[0].core_actions[0]="作对称点".into();
    apply(&w,&side(vec![pa.clone(),pb.clone()]));
    let ai=a["id"].as_i64().unwrap();let bi=b["id"].as_i64().unwrap();
    let items=||w.recommendations_list(ai,20).unwrap()["items"].as_array().unwrap().clone();
    assert!(items().iter().any(|q|q["id"]==bi));
    assert!(!items().iter().any(|q|q["id"]==c["id"]));
    pb.profile_revision=2;pb.parts[0].goal="min_perimeter".into();pb.parts[0].variants=vec!["fixed_base".into()];
    apply(&w,&side(vec![pb.clone()]));
    assert!(items().iter().any(|q|q["id"]==bi && q["match_kind"]=="step_practice" && q["recommendation_reason"].as_str().unwrap().contains("变式差异")));
    pb.profile_revision=3;pb.parts[0].conditions=vec!["opposite_side".into(),"one_line".into()];
    apply(&w,&side(vec![pb.clone()]));assert!(!items().iter().any(|q|q["id"]==bi));
    pb.parts[0].routes[0].core_actions=vec!["未登记的任意构造".into()];assert!(retrieval::validate(&side(vec![pb])).is_err());
}
#[test]
fn controlled_algebra_overrides_visual_geometry_without_zero_score_fallback() {
    let (_d,w)=setup();
    let a=w.question_insert(json!({"source_key":"pictured-a","stem_html":"<p>正方形图形辅助分解因式 x²-4，写出乘积。</p>"})).unwrap();
    let b=w.question_insert(json!({"source_key":"pictured-b","stem_html":"<p>十字交叉示意图，分解因式 x²-9。</p>"})).unwrap();
    let c=w.question_insert(json!({"source_key":"unrelated","stem_html":"<p>等腰三角形有中点，求三角形的面积。</p>"})).unwrap();
    let mut entries=vec![profile(&w,&a),profile(&w,&b)];
    for p in &mut entries{p.semantic_version=1;p.domain="algebra".into();p.parts[0].goal="factor".into();p.parts[0].conditions=vec!["polynomial_factor".into()];p.parts[0].routes[0].core_actions=vec!["factor_formula".into()];p.parts[0].routes[0].theorems=vec!["difference_squares".into()];}
    apply(&w,&side(entries));
    let r=w.recommendations_list(a["id"].as_i64().unwrap(),10).unwrap();
    assert!(r["items"].as_array().unwrap().iter().any(|q|q["id"]==b["id"]));
    assert!(!r["items"].as_array().unwrap().iter().any(|q|q["id"]==c["id"]));
}
#[test]
fn read_cache_detects_same_size_rewrite_with_restored_mtime_without_writing_database() {
    let (_d,w)=setup();let assets=w.config().assets_path();std::fs::create_dir_all(&assets).unwrap();
    let name=format!("{}.png","b".repeat(64));let file=assets.join(&name);std::fs::write(&file,b"first-image").unwrap();
    let q=w.question_insert(json!({"source_key":"asset-cache","stem_html":format!("<p>动点路径求最小<img src='/assets/{name}'></p>")})).unwrap();
    let p=profile(&w,&q);apply(&w,&side(vec![p]));let id=q["id"].as_i64().unwrap();
    let before=std::fs::read(w.config().database_path()).unwrap();
    for _ in 0..3{assert_eq!(w.retrieval_question(id).unwrap()["profile"]["state"],"usable");w.recommendations_list(id,10).unwrap();}
    let time=std::fs::metadata(&file).unwrap().modified().unwrap();
    for _ in 0..40 {
        std::fs::write(&file,b"other-image").unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_times(std::fs::FileTimes::new().set_modified(time)).unwrap();
        assert_eq!(w.retrieval_question(id).unwrap()["profile"]["state"],"stale");
        assert_eq!(w.retrieval_question(id).unwrap()["draft"]["state"],"stale");
        assert!(w.retrieval_question(id).unwrap()["teacher_answer_html"].is_null());
        std::fs::write(&file,b"first-image").unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_times(std::fs::FileTimes::new().set_modified(time)).unwrap();
        assert_eq!(w.retrieval_question(id).unwrap()["profile"]["state"],"usable");
    }
    assert_eq!(before,std::fs::read(w.config().database_path()).unwrap());
}

#[test]
fn all_subquestions_are_ranked_before_choosing_a_pair_and_reference_explains_differences() {
    let (_d,w)=setup();
    let a=w.question_insert(json!({"source_key":"multi-source","stem_html":"<p>（1）求路径最小值。（2）求路径最小值。</p>"})).unwrap();
    let b=w.question_insert(json!({"source_key":"multi-target","stem_html":"<p>（1）求周长最小值。（2）求路径最小值。</p>"})).unwrap();
    let mut pa=profile(&w,&a);let mut pb=profile(&w,&b);
    for p in [&mut pa,&mut pb]{p.solution_draft.as_mut().unwrap().html="<p>解：（1）作对称点后拉直路径。</p><p>（2）作对称点后拉直路径。</p>".into();p.anchors.clear();let mut first=p.parts[0].clone();first.scope="第（1）问".into();first.goal="min_perimeter".into();first.variants=vec!["fixed_base".into()];let mut second=p.parts[0].clone();second.scope="第（2）问".into();p.parts=vec![first,second];}
    pa.parts[0].goal="min_path".into();pa.parts[0].variants.clear();
    apply(&w,&side(vec![pa.clone(),pb.clone()]));
    let ai=a["id"].as_i64().unwrap();
    let r=w.recommendations_list(ai,10).unwrap();let item=r["items"].as_array().unwrap().iter().find(|v|v["id"]==b["id"]).unwrap();
    assert_eq!(item["match_kind"],"part_variant");assert_eq!(item["candidate_scope"],"第（2）问");
    // Only a reference is allowed when the same construction has different core constraints.
    pb.profile_revision=2;for p in &mut pb.parts{p.conditions=vec!["one_line".into(),"opposite_side".into()];p.goal="angle".into();}
    apply(&w,&side(vec![pb]));let r=w.recommendations_list(ai,10).unwrap();
    let text=r.to_string();assert!(text.contains("求角"),"{r}");assert!(text.contains("两定点同侧") && text.contains("两定点异侧"),"{r}");assert!(text.contains("核心条件"),"{r}");
}
#[test]
fn reverse_lookup_uses_checked_capabilities_without_examples_and_keeps_curriculum_references() {
    let (_d,w)=setup();
    let make=|key:&str,stem:&str,goal:&str,conditions:Vec<&str>,actions:Vec<&str>,theorems:Vec<&str>|{
        let q=w.question_insert(json!({"source_key":key,"stem_html":stem,"knowledge":[],"methods":[]})).unwrap();
        let mut p=profile(&w,&q);p.semantic_version=1;p.domain="geometry".into();p.anchors.clear();
        p.parts[0].goal=goal.into();p.parts[0].conditions=conditions.into_iter().map(str::to_owned).collect();
        p.parts[0].routes[0].core_actions=actions.into_iter().map(str::to_owned).collect();
        p.parts[0].routes[0].theorems=theorems.into_iter().map(str::to_owned).collect();
        apply(&w,&side(vec![p]));q
    };
    let hl=make("implicit-criterion","两个直角三角形共用斜边，一组直角边相等，求另一边长。","length",vec!["right_triangle"],vec!["common_hypotenuse","congruence_hl"],vec!["hl"]);
    let peri=make("distance-perimeter","E为AB垂直平分线上的点，B、E、C共线，求三角形周长。","perimeter",vec!["perpendicular_bisector","collinear_interior"],vec!["perpendicular_bisector","perimeter_substitute"],vec!["perpendicular_bisector"]);
    let length=make("distance-length","等腰三角形中的垂直平分线将周长化为线段，求长度。","length",vec!["perpendicular_bisector","isosceles_triangle"],vec!["perpendicular_bisector","perimeter_substitute"],vec!["perpendicular_bisector"]);
    let lookup=|term:&str,examples:Vec<i64>|w.taxonomy_reverse_lookup(&serde_json::from_value(json!({"term_id":term,"example_ids":examples,"keywords":[],"limit":50})).unwrap()).unwrap();
    let r=lookup("T16.03",vec![]);
    assert!(r["references"].as_array().unwrap().iter().any(|v|v["question"]["id"]==hl["id"]),"{r}");
    let r=lookup("T17.01",vec![length["id"].as_i64().unwrap()]);
    assert!(r["references"].as_array().unwrap().iter().any(|v|v["question"]["id"]==peri["id"]),"{r}");
    assert!(r["items"].as_array().unwrap().is_empty());
    let p=w.question_get(peri["id"].as_i64().unwrap()).unwrap();
    w.question_update(p["id"].as_i64().unwrap(),p["revision"].as_i64().unwrap(),json!({"knowledge":["T17.01"]}).as_object().unwrap().clone()).unwrap();
    let r=lookup("T17.01",vec![]);
    assert!(!r["references"].as_array().unwrap().iter().any(|v|v["question"]["id"]==peri["id"]));
}
#[test]
fn frozen_snapshot_queries_have_no_filesystem_writes_and_refuse_live_journals() {
    let (dir,w)=setup();let q=add(&w,"offline-reader");let id=q["id"].as_i64().unwrap();
    apply(&w,&side(vec![profile(&w,&q)]));
    let config=w.config().clone();drop(w);
    let db=config.database_path();let before=std::fs::read(&db).unwrap();let modified=std::fs::metadata(&db).unwrap().modified().unwrap();
    let files=std::fs::read_dir(config.root()).unwrap().map(|e|e.unwrap().file_name()).collect::<std::collections::BTreeSet<_>>();
    {
        let r=math_bank_core::ReadOnlySnapshot::open(config.clone()).unwrap();
        for _ in 0..3{r.retrieval_question(id).unwrap();r.recommendations_list(id,12).unwrap();}
        assert_eq!(std::fs::read_dir(config.root()).unwrap().map(|e|e.unwrap().file_name()).collect::<std::collections::BTreeSet<_>>(),files);
    }
    assert_eq!(std::fs::read(&db).unwrap(),before);assert_eq!(std::fs::metadata(&db).unwrap().modified().unwrap(),modified);
    std::fs::write(config.root().join("bank.sqlite3-wal"),b"unfinished").unwrap();
    assert!(math_bank_core::ReadOnlySnapshot::open(config).is_err());
    drop(dir);
}

#[test]
fn source_bound_quality_rejects_second_page_omission_wrong_option_and_cross_part_evidence(){
    let (_d,w)=setup();
    let q=w.question_insert(json!({"source_key":"multi-page-gate","stem_html":"<p>(1)求边长。</p>","pages":[{"html":"<p>(1)求边长。</p>"},{"html":"<p>(2)求面积。</p>"}],"knowledge":[],"methods":[]})).unwrap();
    let mut p=profile(&w,&q);p.anchors.clear();p.parts[0].scope="第（1）问".into();p.solution_draft.as_mut().unwrap().html="<p>解：（1）边长为2。</p>".into();
    assert!(w.retrieval_preview(&side(vec![p.clone()])).unwrap_err().to_string().contains("遗漏"));
    let mut second=p.parts[0].clone();second.scope="第（2）问".into();p.parts.push(second);
    assert!(w.retrieval_preview(&side(vec![p.clone()])).unwrap_err().to_string().contains("解析遗漏"));
    p.solution_draft.as_mut().unwrap().html.push_str("<p>（2）面积为4。</p>");
    assert!(w.retrieval_preview(&side(vec![p.clone()])).is_ok());
    p.quality_version=1;
    for part in &mut p.parts {for r in &mut part.routes{r.action_evidence=std::collections::BTreeMap::from([("reflect_endpoint".into(),vec!["面积为4".into()]),("straighten_path".into(),vec!["面积为4".into()])]);}}
    assert!(retrieval::validate(&side(vec![p])).unwrap_err().to_string().contains("可回溯"));
    // Legacy HTML subscripts and fractions must not change byte offsets between
    // the readable text and the subquestion mask.
    let q=w.question_insert(json!({"source_key":"legacy-math-labels","stem_html":"<p>教材P<sub>9</sub>：（1）求值。</p><p>（2）求值。</p>","knowledge":[],"methods":[]})).unwrap();
    let mut p=profile(&w,&q);p.anchors.clear();p.parts[0].scope="第（1）问".into();let mut second=p.parts[0].clone();second.scope="第（2）问".into();p.parts.push(second);
    p.solution_draft.as_mut().unwrap().html="<p>（1）解：结果为<span class=\"fraction\"><span>1</span><span>2</span></span>。</p><p>（2）解：结果为2。</p>".into();
    assert!(w.retrieval_preview(&side(vec![p])).is_ok());
    let q=w.question_insert(json!({"source_key":"choice-gate","stem_html":"<p>面积为（ ）</p><p>A.√3</p><p>B.√5</p><p>C.3</p><p>D.5</p>","question_type":"选择题","knowledge":[],"methods":[]})).unwrap();
    let mut p=profile(&w,&q);p.solution_draft.as_mut().unwrap().html="<p>解：面积=5。</p><p>故选B。</p>".into();
    assert!(w.retrieval_preview(&side(vec![p.clone()])).unwrap_err().to_string().contains("选择字母"));
    p.solution_draft.as_mut().unwrap().html=p.solution_draft.as_ref().unwrap().html.replace("故选B","故选D");
    assert_eq!(apply(&w,&side(vec![p]))["applied"],1);
}
#[test]
fn empty_layout_wrapper_is_equivalent_but_numeric_change_invalidates(){
    let (d,w)=setup();let mut q=json!({"stem_html":"<p>边长10，求面积。</p>"});
    let first=retrieval::content_digest(&q,d.path()).unwrap().0;
    q["stem_html"]="<div><div style='left:10px'><p>边长10，求面积。</p></div></div>".into();
    assert_eq!(first,retrieval::content_digest(&q,d.path()).unwrap().0);
    q["stem_html"]="<div><p>边长11，求面积。</p></div>".into();
    assert_ne!(first,retrieval::content_digest(&q,d.path()).unwrap().0);drop(w);
}

#[test]
fn related_never_duplicates_final_local_algebra_results_and_generic_geometry_is_not_related(){
    let (_d,w)=setup();
    let make=|key:&str,domain:&str,stem:&str,goal:&str,conditions:Vec<&str>,actions:Vec<&str>,theorems:Vec<&str>|{
        let q=w.question_insert(json!({"source_key":key,"stem_html":stem,"knowledge":[],"methods":[]})).unwrap();
        let mut p=profile(&w,&q);p.semantic_version=1;p.domain=domain.into();p.anchors.clear();
        p.parts[0].goal=goal.into();p.parts[0].conditions=conditions.into_iter().map(str::to_owned).collect();
        p.parts[0].routes[0].core_actions=actions.into_iter().map(str::to_owned).collect();
        p.parts[0].routes[0].theorems=theorems.into_iter().map(str::to_owned).collect();
        apply(&w,&side(vec![p]));q["id"].as_i64().unwrap()
    };
    let a=make("local-a","algebra","计算多项式平方差 (x+1)(x-1)，展开化简。","calculate",vec!["polynomial_product"],vec!["expand_formula"],vec!["difference_squares"]);
    let b=make("local-b","algebra","计算多项式平方差 (x+2)(x-2)，展开化简。","calculate",vec!["known_linear_combination"],vec!["whole_substitution"],vec!["difference_squares"]);
    let r=w.recommendations_list(a,20).unwrap();
    let ids=r["items"].as_array().unwrap().iter().map(|v|v["id"].as_i64().unwrap()).collect::<std::collections::BTreeSet<_>>();
    assert!(ids.contains(&b),"fixture must exercise the local algebra default path: {r}");
    assert!(r["references"].as_array().unwrap().iter().all(|v|!ids.contains(&v["id"].as_i64().unwrap())),"{r}");
    let x=make("bare-pythagoras","geometry","直角三角形给两边求另一边。","length",vec!["right_triangle","two_legs"],vec!["pythagoras"],vec!["pythagoras"]);
    let y=make("different-model","geometry","平行四边形有中点，求面积。","area",vec!["parallelogram","midline"],vec!["pythagoras","segment_subtract"],vec!["pythagoras"]);
    let r=w.recommendations_list(x,20).unwrap();
    for col in ["items","references"] {assert!(!r[col].as_array().unwrap().iter().any(|v|v["id"]==y),"{r}");}
}

#[test]
fn formula_operands_do_not_steal_nested_part_evidence_and_wrapper_keeps_active_binding(){
    let (_d,w)=setup();let q=w.question_insert(json!({"source_key":"nested-proof","stem_html":"<p>（1）①求长；②求面积。（2）说明理由。</p>"})).unwrap();
    let mut p=profile(&w,&q);p.anchors.clear();p.quality_version=1;
    p.solution_draft.as_mut().unwrap().html="<p>（1）①边长用<math><mfrac><mn>4</mn><mn>2</mn></mfrac></math>计算。</p><p>②作对称点并拉直路径。</p><p>（2）作对称点并拉直路径。</p>".into();
    p.parts.clear();
    for (scope,quote) in [("第（1）问·①","边长用(4)/(2)计算"),("第（1）问·②","作对称点并拉直路径"),("第（2）问","作对称点并拉直路径")]{
        let mut part=profile(&w,&q).parts.remove(0);part.scope=scope.into();
        part.routes[0].action_evidence=std::collections::BTreeMap::from([("reflect_endpoint".into(),vec![quote.into()]),("straighten_path".into(),vec![quote.into()])]);p.parts.push(part);
    }
    apply(&w,&side(vec![p]));let id=q["id"].as_i64().unwrap();
    let q=w.question_get(id).unwrap();w.question_update(id,q["revision"].as_i64().unwrap(),json!({"stem_html":"<div><p>（1）①求长；②求面积。（2）说明理由。</p></div>"}).as_object().unwrap().clone()).unwrap();
    assert_eq!(w.retrieval_question(id).unwrap()["profile"]["state"],"usable");
    let q=w.question_get(id).unwrap();w.question_update(id,q["revision"].as_i64().unwrap(),json!({"stem_html":"<div><p>（1）①求长；②求周长。（2）说明理由。</p></div>"}).as_object().unwrap().clone()).unwrap();
    assert_eq!(w.retrieval_question(id).unwrap()["profile"]["state"],"stale");
}

#[test]
fn transparent_multi_block_div_wrappers_preserve_semantics_and_order(){
    let (d,_w)=setup();let body="<p>（1）求5的平方。</p><p>（2）证明线段相等。</p>";
    let digest=|s:&str|retrieval::content_digest(&json!({"stem_html":s}),d.path()).unwrap().0;
    assert_eq!(digest(body),digest(&format!("<div><div>{body}</div></div>")));
    assert_ne!(digest(body),digest(&body.replace('5',"6")));
    assert_ne!(digest(body),digest("<p>（2）证明线段相等。</p><p>（1）求5的平方。</p>"));
}
