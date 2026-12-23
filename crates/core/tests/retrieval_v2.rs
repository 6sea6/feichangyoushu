use math_bank_core::{Workspace,WorkspaceConfig,ReadOnlySnapshot,retrieval::{self,Sidecar,edges::{Edge,EdgeFile}}};
use serde_json::{Value,json};
fn setup()->(tempfile::TempDir,Workspace){
    let d=tempfile::tempdir().unwrap();let w=Workspace::open(WorkspaceConfig::new(d.path().join("workspace")).unwrap()).unwrap();(d,w)
}
fn add(w:&Workspace,key:&str,n:i32)->Value{
    w.question_insert(json!({"source_key":key,"stem_html":format!("<p>点A坐标为（{n}，3），求它关于x轴的对称点坐标。</p>"),"knowledge":[],"methods":[]})).unwrap()
}
fn profile(w:&Workspace,q:&Value,model:&str)->Value{
    let v=w.retrieval_question(q["id"].as_i64().unwrap()).unwrap();
    json!({"source_key":v["source_key"],"expected_revision":v["expected_revision"],"binding_mode":"content","profile_revision":1,
    "content_digest":v["content_digest"],"asset_hashes":v["asset_hashes"],"answer_digest":v["answer_digest"],"status":"usable",
    "domain":"geometry","curriculum_nodes":[],"parts":[{"scope":"整题","goal":"find_coordinate","model_id":model,"solution_summary":"横坐标不变，纵坐标变号。"}],
    "provenance":"independent synthetic self-check; not teacher approval","solution_draft":{"html":"<p>解：关于x轴对称，横坐标不变，纵坐标变号。</p>","origin":"no_reference_solve","verification":"self_checked"}})
}
fn side(entries:Vec<Value>)->Sidecar{retrieval::parse(&serde_json::to_vec(&json!({"format":"math-bank-retrieval","version":2,"entries":entries})).unwrap()).unwrap()}
fn apply(w:&Workspace,s:&Sidecar)->Value{let p=w.retrieval_preview(s).unwrap();w.retrieval_apply(s,p["token"].as_str().unwrap()).unwrap()}
fn edge(a:&Value,b:&Value,tier:&str)->Edge{serde_json::from_value(json!({
    "source_key":a["source_key"],"source_scope":"整题","target_key":b["source_key"],"target_scope":"整题","tier":tier,
    "reason_zh":"两题均用坐标轴反射规则。","diff_zh":"点坐标数值不同。","source_digest":a["content_digest"],"target_digest":b["content_digest"],
    "source_asset_hashes":a["asset_hashes"],"target_asset_hashes":b["asset_hashes"],"judged_at":"2026-12-05","provenance":"synthetic judged pair"
})).unwrap()}
fn edges(e:Edge)->EdgeFile{EdgeFile{format:"math-bank-edges".into(),version:1,entries:vec![e]}}
fn apply_edges(w:&Workspace,s:&EdgeFile)->Value{let p=w.retrieval_edges_preview(s).unwrap();w.retrieval_edges_apply(s,p["token"].as_str().unwrap()).unwrap()}
fn contains(r:&Value,field:&str,id:i64)->bool{r[field].as_array().unwrap().iter().any(|v|v["id"]==id)}
#[test]
fn lean_protocol_model_pairing_and_quality_gates(){
    let (_d,w)=setup();let a=add(&w,"first",2);let b=add(&w,"other",7);
    let pa=profile(&w,&a,"distance_pythagoras");let pb=profile(&w,&b,"distance_pythagoras");
    let s=side(vec![pa.clone(),pb]);assert!(s.entries[0].facts.is_empty());assert!(s.entries[0].parts[0].routes.is_empty());
    assert_eq!(apply(&w,&s)["applied"],2);assert_eq!(apply(&w,&s)["unchanged"],2);
    assert!(contains(&w.recommendations_list(a["id"].as_i64().unwrap(),50).unwrap(),"items",b["id"].as_i64().unwrap()));
    for (field,value) in [("model_id",json!("made_up")),("solution_summary",json!(""))] {
        let mut bad=pa.clone();bad["parts"][0][field]=value;
        assert!(retrieval::parse(&serde_json::to_vec(&json!({"format":"math-bank-retrieval","version":2,"entries":[bad]})).unwrap()).is_err());
    }
    let mut bad=pa.clone();bad["solution_draft"]["html"]="<p>解：<math><msub><mi>A</mi></msub></math></p>".into();
    assert!(retrieval::parse(&serde_json::to_vec(&json!({"format":"math-bank-retrieval","version":2,"entries":[bad]})).unwrap()).is_err());
    let catalogue=retrieval::models::catalogue();
    assert!((95..=140).contains(&catalogue.len()));
    assert!(!retrieval::models::get("composite_unassigned").unwrap().auto_pair_default);
}
#[test]
fn static_edge_priority_directedness_quarantine_and_preview_atomicity(){
    let (_d,w)=setup();let a=add(&w,"left",2);let b=add(&w,"right",7);
    let ai=a["id"].as_i64().unwrap();let bi=b["id"].as_i64().unwrap();
    let pa=profile(&w,&a,"distance_pythagoras");let pb=profile(&w,&b,"distance_pythagoras");
    apply(&w,&side(vec![pa.clone(),pb.clone()]));
    // Default (!directed) reject applies symmetrically to both directions.
    let reject=edges(edge(&pa,&pb,"reject"));assert_eq!(apply_edges(&w,&reject)["applied"],1);assert_eq!(apply_edges(&w,&reject)["unchanged"],1);
    let r=w.recommendations_list(ai,50).unwrap();assert!(!contains(&r,"items",bi));assert!(!contains(&r,"references",bi));
    assert!(!contains(&w.recommendations_list(bi,50).unwrap(),"items",ai),"undirected reject must apply symmetrically");
    // Explicit directed: true reject applies strictly one-way (source -> target only).
    let mut directed_reject=edge(&pa,&pb,"reject");directed_reject.directed=true;
    apply_edges(&w,&EdgeFile{format:"math-bank-edges".into(),version:2,entries:vec![directed_reject]});
    let r=w.recommendations_list(ai,50).unwrap();assert!(!contains(&r,"items",bi));assert!(!contains(&r,"references",bi));
    assert!(contains(&w.recommendations_list(bi,50).unwrap(),"items",ai),"directed reject must not invent reverse judgement");
    let related=edges(edge(&pa,&pb,"related"));let preview=w.retrieval_edges_preview(&related).unwrap();
    let variant=edges(edge(&pa,&pb,"variant"));apply_edges(&w,&variant);
    let r=w.recommendations_list(ai,50).unwrap();
    assert_eq!(r["items"].as_array().unwrap().iter().find(|q|q["id"]==bi).unwrap()["match_kind"],"whole_variant","edge tier must not be confused with part scope");
    assert!(w.retrieval_edges_apply(&related,preview["token"].as_str().unwrap()).is_err());
    apply_edges(&w,&related);
    let r=w.recommendations_list(ai,50).unwrap();assert!(!contains(&r,"items",bi));assert!(contains(&r,"references",bi));
    let feedback:retrieval::Feedback=serde_json::from_value(json!({"original":ai,"candidate":bi,"original_digest":pa["content_digest"],"candidate_digest":pb["content_digest"],"original_scope":"整题","candidate_scope":"整题","verdict":"pair"})).unwrap();
    w.recommendation_feedback(&feedback).unwrap();
    assert!(contains(&w.recommendations_list(ai,50).unwrap(),"items",bi));
    let mut blocked=pa.clone();blocked["profile_revision"]=2.into();blocked["status"]="needs_review".into();blocked["reasons"]=json!(["原始条件待核验"]);
    apply(&w,&side(vec![blocked]));
    let r=w.recommendations_list(ai,50).unwrap();assert_eq!(r["items"],json!([]));assert_eq!(r["references"],json!([]));
    let r=w.recommendations_list(bi,50).unwrap();assert!(!contains(&r,"items",ai));assert!(!contains(&r,"references",ai));
}
#[test]
fn static_edge_both_endpoints_and_asset_bytes_expire_and_restore(){
    let (_d,w)=setup();let assets=w.config().assets_path();std::fs::create_dir_all(&assets).unwrap();
    use sha2::Digest;
    let original=b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/></svg>";
    let mut records=vec![];let mut originals=vec![];
    for (key,n) in [("one",2),("two",4)]{
        let bytes=String::from_utf8(original.to_vec()).unwrap().replace("width='10'",&format!("width='{n}0'" )).into_bytes();
        let name=format!("{}.svg",hex::encode(sha2::Sha256::digest(&bytes)));let path=assets.join(&name);std::fs::write(&path,&bytes).unwrap();
        originals.push((path,bytes));
        records.push(w.question_insert(json!({"source_key":key,"stem_html":format!("<p>计算图中长度{n}<img src='/assets/{name}'></p>")})).unwrap());
    }
    let a=&records[0];let b=&records[1];let ai=a["id"].as_i64().unwrap();let bi=b["id"].as_i64().unwrap();
    let pa=profile(&w,a,"composite_unassigned");let pb=profile(&w,b,"composite_unassigned");
    apply(&w,&side(vec![pa.clone(),pb.clone()]));apply_edges(&w,&edges(edge(&pa,&pb,"variant")));
    assert!(edge_used(&w.recommendations_list(ai,50).unwrap(),bi));
    for (path,original) in originals {
      let modified=std::fs::metadata(&path).unwrap().modified().unwrap();
      for byte in 0..40u8 {
        std::fs::write(&path,vec![byte;original.len()]).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_times(std::fs::FileTimes::new().set_modified(modified)).unwrap();
        assert!(!edge_used(&w.recommendations_list(ai,50).unwrap(),bi));
        std::fs::write(&path,&original).unwrap();
        assert!(edge_used(&w.recommendations_list(ai,50).unwrap(),bi));
      }
    }
    for q in records {
        let id=q["id"].as_i64().unwrap();let current=w.question_get(id).unwrap();let html=current["stem_html"].clone();
        w.question_update(id,current["revision"].as_i64().unwrap(),json!({"stem_html":"<p>源内容发生实质变化。</p>"}).as_object().unwrap().clone()).unwrap();
        assert!(!edge_used(&w.recommendations_list(ai,50).unwrap(),bi));
        let current=w.question_get(id).unwrap();
        w.question_update(id,current["revision"].as_i64().unwrap(),json!({"stem_html":html}).as_object().unwrap().clone()).unwrap();
        assert!(edge_used(&w.recommendations_list(ai,50).unwrap(),bi),"restored endpoint revives only content-bound edge");
    }
}
#[test]
fn candidates_are_readonly_compact_and_quarantined_sources_absent(){
    let (_d,w)=setup();let a=add(&w,"alpha",2);let b=add(&w,"beta",7);
    let pa=profile(&w,&a,"coordinate_reflection");let mut pb=profile(&w,&b,"coordinate_reflection");
    apply(&w,&side(vec![pa.clone(),pb.clone()]));
    let v=w.retrieval_candidates(&[],12).unwrap();assert_eq!(v["sources"].as_array().unwrap().len(),2);assert_eq!(v["documents"].as_array().unwrap().len(),2);
    assert_eq!(v,w.retrieval_candidates(&[],12).unwrap(),"candidate scores and ordering must be deterministic");
    let mut newer=pa.clone();newer["profile_revision"]=2.into();
    apply(&w,&side(vec![newer.clone()]));
    // Model a legacy/mismatched persisted draft without weakening import gates.
    let db=rusqlite::Connection::open(w.config().database_path()).unwrap();
    let source = pa["source_key"].as_str().unwrap();
    let mut legacy: Value = serde_json::from_slice(&read_draft_bytes(&db, source)).unwrap();
    legacy["profile_revision"] = 1.into();
    db.execute("UPDATE solution_drafts SET payload=? WHERE id=?", (legacy.to_string(), source)).unwrap();
    drop(db);
    let v=w.retrieval_candidates(&[],12).unwrap();assert_eq!(v["sources"].as_array().unwrap().len(),1,"an older draft cannot supply a newer profile's recall text");
    newer["profile_revision"]=3.into();newer["solution_draft"]=pa["solution_draft"].clone();apply(&w,&side(vec![newer]));
    pb["status"]="abstained".into();pb["reasons"]=json!(["条件不足"]);pb["profile_revision"]=2.into();apply(&w,&side(vec![pb]));
    assert_eq!(w.retrieval_candidates(&[],12).unwrap()["sources"].as_array().unwrap().len(),1);
    let cfg=w.config().clone();drop(w);
    let snap=ReadOnlySnapshot::open(cfg.clone()).unwrap();snap.retrieval_candidates(&[],12).unwrap();
    assert!(!cfg.database_path().with_extension("sqlite3-wal").exists());assert!(!cfg.database_path().with_extension("sqlite3-shm").exists());
}

fn edge_used(r:&Value,id:i64)->bool{r["items"].as_array().unwrap().iter().any(|q|q["id"]==id && q["recommendation_reason"].as_str().unwrap_or("").starts_with("两题均用坐标轴反射规则"))}
#[test]
fn compact_backup_roundtrip_and_legacy_restore(){
    use math_bank_core::{archive::AbsoluteFile,backup_restore::{ValidatedBackup,BackupBinaryValidator},CoreError};
    use std::io::{Read,Write};
    struct NoMedia;
    impl BackupBinaryValidator for NoMedia{
        fn validate_asset(&self,_:&str,_:std::fs::File)->Result<(),CoreError>{panic!("fixture has no images")}
        fn validate_original(&self,_:&str,_:std::fs::File)->Result<(),CoreError>{panic!("fixture has no originals")}
    }
    let (d,w)=setup();let a=add(&w,"backup-a",2);let b=add(&w,"backup-b",3);
    let pa=profile(&w,&a,"coordinate_reflection");let pb=profile(&w,&b,"coordinate_reflection");
    apply(&w,&side(vec![pa.clone(),pb.clone()]));let file=edges(edge(&pa,&pb,"variant"));apply_edges(&w,&file);
    let path=d.path().join("four.zip");w.backup_create(&path,||false).unwrap();
    let backup=ValidatedBackup::open(&mut AbsoluteFile::open(&path).unwrap(),d.path(),&NoMedia,||false).unwrap();
    apply_edges(&w,&edges(edge(&pa,&pb,"reject")));w.backup_restore(&backup,||false).unwrap();
    assert_eq!(w.retrieval_edges_export().unwrap()["entries"][0]["tier"],"variant");
    for version in [Some(2u32), Some(1), None] {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let legacy = d.path().join(format!("legacy-{version:?}.zip"));
        let mut out = zip::ZipWriter::new(std::fs::File::create(&legacy).unwrap());
        for i in 0..zip.len() {
            let mut input = zip.by_index(i).unwrap();
            let name = input.name().to_owned();
            let mut bytes = Vec::new();
            input.read_to_end(&mut bytes).unwrap();
            if name == "manifest.json" {
                let mut manifest: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(manifest["edges_version"], 3);
                if let Some(version) = version {
                    manifest["edges_version"] = version.into();
                } else {
                    manifest.as_object_mut().unwrap().remove("edges_version");
                }
                bytes = serde_json::to_vec(&manifest).unwrap();
            }
            if name == "bank.sqlite3" {
                let database = d.path().join(format!("legacy-{version:?}.sqlite3"));
                std::fs::write(&database, &bytes).unwrap();
                let c = rusqlite::Connection::open(&database).unwrap();
                if version == Some(2) {
                    revert_edge_schema_v2(&c);
                } else {
                    revert_edge_schema(&c, version.map(|_| &file.entries[0]));
                    for source in [&pa["source_key"], &pb["source_key"]] {
                        let source = source.as_str().unwrap();
                        let draft = String::from_utf8(read_draft_bytes(&c, source)).unwrap();
                        c.execute("UPDATE solution_drafts SET payload=? WHERE id=?", (draft, source)).unwrap();
                    }
                }
                drop(c);
                bytes = std::fs::read(database).unwrap();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(&bytes).unwrap();
        }
        out.finish().unwrap();
        let backup = ValidatedBackup::open(&mut AbsoluteFile::open(legacy).unwrap(), d.path(), &NoMedia, ||false).unwrap();
        w.backup_restore(&backup, ||false).unwrap();
        let expected = if version.is_some() { json!(file.entries) } else { json!([]) };
        assert_eq!(w.retrieval_edges_export().unwrap()["entries"], expected);
        assert_eq!(w.retrieval_question(a["id"].as_i64().unwrap()).unwrap()["profile"]["state"], "usable");
    }
}

#[test]
fn scoped_reject_preserves_other_positive_and_unjudged_parts(){
    let (_d,w)=setup();
    let a=w.question_insert(json!({"source_key":"multi-scope","stem_html":"<p>（1）求点A（2，3）关于x轴的对称点坐标。</p><p>（2）求点B（4，5）关于y轴的对称点坐标。</p>"})).unwrap();
    let b=add(&w,"single-scope",8);let ai=a["id"].as_i64().unwrap();let bi=b["id"].as_i64().unwrap();
    let mut pa=profile(&w,&a,"distance_pythagoras");let pb=profile(&w,&b,"distance_pythagoras");
    let mut p1=pa["parts"][0].clone();p1["scope"]="第（1）问".into();
    let mut p2=p1.clone();p2["scope"]="第（2）问".into();pa["parts"]=json!([p1,p2]);
    pa["solution_draft"]["html"]="<p>解：（1）横坐标不变，纵坐标变号。</p><p>（2）横坐标变号，纵坐标不变。</p>".into();
    apply(&w,&side(vec![pa.clone(),pb.clone()]));
    let mut reject=edge(&pa,&pb,"reject");reject.source_scope="第（1）问".into();apply_edges(&w,&edges(reject.clone()));
    let check=||{let r=w.recommendations_list(ai,50).unwrap();let q=r["items"].as_array().unwrap().iter().find(|q|q["id"]==bi).unwrap();assert_eq!(q["original_scope"],"第（2）问");assert_eq!(q["match_kind"],"part_variant");};
    check(); // Rejection of part one must not disable unjudged part two.
    let mut positive=edge(&pa,&pb,"variant");positive.source_scope="第（2）问".into();apply_edges(&w,&edges(positive.clone()));check();
    positive.tier="related".into();apply_edges(&w,&edges(positive.clone()));
    let r=w.recommendations_list(ai,50).unwrap();assert!(!contains(&r,"items",bi));
    let reference=r["references"].as_array().unwrap().iter().find(|q|q["id"]==bi).unwrap();
    assert_eq!(reference["original_scope"],"第（2）问");
    assert!(reference["recommendation_reason"].as_str().unwrap().starts_with("静态精判参考："));
    positive.tier="variant".into();apply_edges(&w,&edges(positive.clone()));
    apply_edges(&w,&edges(edge(&pa,&pb,"reject")));check(); // Explicit positive part overrides broad fallback veto.
    positive.tier="reject".into();apply_edges(&w,&edges(positive));
    let r=w.recommendations_list(ai,50).unwrap();assert!(!contains(&r,"items",bi));assert!(!contains(&r,"references",bi));
}

#[test]
fn whole_question_algebra_evidence_cannot_move_to_an_unjudged_part() {
    let (_dir, w) = setup();
    let shared = "一个长方形的长与宽均为整式，用完全平方公式化简它的面积表达式";
    let source = w.question_insert(json!({"source_key":"area-a", "stem_html":format!("<p>{shared}，已知边长和为14。</p>")})).unwrap();
    let target = w.question_insert(json!({"source_key":"area-b", "stem_html":format!("<p>{shared}。</p><p>（1）求边长和。</p><p>（2）求边长差。</p><p>（3）求周长。</p>")})).unwrap();
    let a = source["id"].as_i64().unwrap();
    let b = target["id"].as_i64().unwrap();
    let mut pa = profile(&w, &source, "algebra_parameters");
    pa["domain"] = "algebra".into();
    pa["parts"] = json!([{"scope":"整题","goal":"find_area","model_id":"algebra_parameters","solution_summary":"用边长参数表示面积。"}]);
    pa["solution_draft"]["html"] = "<p>解：将边长代入面积式。</p>".into();
    let mut pb = profile(&w, &target, "algebra_parameters");
    pb["domain"] = "algebra".into();
    pb["parts"] = (1..=3).map(|n| json!({"scope":format!("第（{n}）问"),"goal":"find_length","model_id":"algebra_parameters","solution_summary":"先化简边长表达式再代入。"})).collect();
    pb["solution_draft"]["html"] = "<p>解：（1）两边相加。（2）两边相减。（3）边长和乘二。</p>".into();
    apply(&w, &side(vec![pa.clone(), pb.clone()]));
    assert!(contains(&w.recommendations_list(a, 50).unwrap(), "items", b));

    for scope in ["第（1）问", "第（2）问"] {
        let mut veto = edge(&pa, &pb, "reject");
        veto.target_scope = scope.into();
        apply_edges(&w, &edges(veto));
        let result = w.recommendations_list(a, 50).unwrap();
        assert!(!contains(&result, "items", b));
        assert!(!contains(&result, "references", b));
    }
    let mut positive = edge(&pa, &pb, "variant");
    positive.target_scope = "第（3）问".into();
    apply_edges(&w, &edges(positive));
    let result = w.recommendations_list(a, 50).unwrap();
    let item = result["items"].as_array().unwrap().iter().find(|q| q["id"] == b).unwrap();
    assert_eq!(item["candidate_scope"], "第（3）问");
    assert_eq!(item["match_kind"], "part_variant");
}

#[test]
fn unjudged_browsing_is_opt_in_bounded_and_not_cross_model(){
    assert!(!retrieval::models::get("pythagoras_converse").unwrap().auto_pair_default);
    assert!(!retrieval::models::get("multiplication_identity").unwrap().auto_pair_default);
    assert!(!retrieval::models::get("coordinate_reflection").unwrap().auto_pair_default);
    assert!(!retrieval::models::get("geometry_concepts").unwrap().allow_unjudged_reference);
    let (_d,w)=setup();let mut ps=vec![];let mut qs=vec![];
    for i in 1..=8 {let q=add(&w,&format!("browse-{i}"),i);ps.push(profile(&w,&q,"aas_perpendiculars"));qs.push(q);}
    apply(&w,&side(ps));
    let r=w.recommendations_list(qs[0]["id"].as_i64().unwrap(),50).unwrap();
    assert_eq!(r["items"],json!([]));assert_eq!(r["references"].as_array().unwrap().len(),3);
    assert!(r["references"].as_array().unwrap().iter().all(|q|q["recommendation_reason"].as_str().unwrap().starts_with("未精判同模型浏览：")));
    let ps=qs.iter().map(|q|{let mut p=profile(&w,q,"geometry_concepts");p["profile_revision"]=2.into();p}).collect();apply(&w,&side(ps));
    let r=w.recommendations_list(qs[0]["id"].as_i64().unwrap(),50).unwrap();assert_eq!(r["items"],json!([]));assert_eq!(r["references"],json!([]));
}

#[test]
fn part_taxonomy_intent_is_strict_and_pair_reject_is_not_term_reject(){
    use math_bank_core::taxonomy_workflow::LookupRequest;
    let (_d,w)=setup();let a=add(&w,"example",1);let b=add(&w,"capability",2);
    let ai=a["id"].as_i64().unwrap();let bi=b["id"].as_i64().unwrap();
    let pa=profile(&w,&a,"hl_congruence");let mut pb=profile(&w,&b,"hl_congruence");
    pb["parts"][0]["taxonomy_intents"]=json!(["hl"]);
    let request=LookupRequest{term_id:"T16.03".into(),keywords:vec![],example_ids:vec![ai],limit:Some(50)};
    let hit=|r:&Value,col:&str|r[col].as_array().unwrap().iter().any(|q|q["question"]["id"]==bi);
    apply(&w,&side(vec![pa.clone(),pb.clone()]));apply_edges(&w,&edges(edge(&pa,&pb,"variant")));
    assert!(hit(&w.taxonomy_reverse_lookup(&request).unwrap(),"items"));
    apply_edges(&w,&edges(edge(&pa,&pb,"reject")));
    let r=w.taxonomy_reverse_lookup(&request).unwrap();assert!(!hit(&r,"items"));assert!(hit(&r,"references"));
    // Explicit empty suppresses a catalogue default; omitted remains readable.
    pb["parts"][0]["taxonomy_intents"]=json!([]);pb["profile_revision"]=2.into();apply(&w,&side(vec![pb.clone()]));
    let r=w.taxonomy_reverse_lookup(&request).unwrap();assert!(!hit(&r,"items"));assert!(!hit(&r,"references"));
    for v in [json!(["made_up"]),json!(["hl","hl"])]{
        pb["parts"][0]["taxonomy_intents"]=v;
        assert!(retrieval::parse(&serde_json::to_vec(&json!({"format":"math-bank-retrieval","version":2,"entries":[pb.clone()]})).unwrap()).is_err());
    }
    for m in retrieval::models::catalogue(){assert!(m.default_taxonomy_intents.iter().all(|s|retrieval::models::TAXONOMY_INTENTS.contains(&s.as_str())));}
}

#[test]
fn reverse_promotion_uses_the_same_part_as_the_declared_intent(){
    use math_bank_core::taxonomy_workflow::LookupRequest;
    let (_d,w)=setup();let a=add(&w,"scoped-example",1);
    let b=w.question_insert(json!({"source_key":"scoped-capability","stem_html":"<p>（1）证明两个直角三角形全等。</p><p>（2）求点关于x轴的对称点坐标。</p>"})).unwrap();
    let pa=profile(&w,&a,"hl_congruence");let mut pb=profile(&w,&b,"hl_congruence");
    pb["parts"]=json!([
        {"scope":"第（1）问","goal":"prove","model_id":"hl_congruence","solution_summary":"使用HL判定全等。","taxonomy_intents":["hl"]},
        {"scope":"第（2）问","goal":"find_coordinate","model_id":"coordinate_reflection","solution_summary":"纵坐标变号。","taxonomy_intents":[]}
    ]);
    pb["solution_draft"]["html"]="<p>解：（1）斜边和直角边分别相等，由HL得全等。</p><p>（2）横坐标不变，纵坐标变号。</p>".into();
    apply(&w,&side(vec![pa.clone(),pb.clone()]));
    let mut positive=edge(&pa,&pb,"variant");positive.target_scope="第（2）问".into();apply_edges(&w,&edges(positive));
    let r=w.taxonomy_reverse_lookup(&LookupRequest{term_id:"T16.03".into(),keywords:vec![],example_ids:vec![a["id"].as_i64().unwrap()],limit:Some(50)}).unwrap();
    assert!(!r["items"].as_array().unwrap().iter().any(|q|q["question"]["id"]==b["id"]));
    let hit=r["references"].as_array().unwrap().iter().find(|q|q["question"]["id"]==b["id"]).unwrap();
    assert!(hit["reasons"][0].as_str().unwrap().contains("第（1）问"));
}

#[test]
fn v2_reverse_lookup_supports_non_intent_algebra_and_geometry_terms() {
    use math_bank_core::taxonomy_workflow::LookupRequest;
    let (_d, w) = setup();
    let alg_ex = w.question_insert(json!({"source_key":"alg-ex","stem_html":"<p>用提公因式法分解因式：3x²+6x。</p>","knowledge":["T04.02"],"methods":[]})).unwrap();
    let alg_cand = w.question_insert(json!({"source_key":"alg-cand","stem_html":"<p>用提公因式法分解因式：4y²+8y。</p>","knowledge":[],"methods":[]})).unwrap();
    let geom_ex = w.question_insert(json!({"source_key":"geom-ex","stem_html":"<p>下列图形中是轴对称图形的是三角形吗。</p>","knowledge":["T22.02"],"methods":[]})).unwrap();
    let geom_v2 = w.question_insert(json!({"source_key":"geom-v2","stem_html":"<p>判断轴对称图形的对称轴条数。</p>","knowledge":[],"methods":[]})).unwrap();
    let geom_legacy = w.question_insert(json!({"source_key":"geom-legacy","stem_html":"<p>识别轴对称图形及其对称轴。</p>","knowledge":[],"methods":[]})).unwrap();

    let mut pa = profile(&w, &alg_ex, "factorization_common_factor");
    pa["domain"] = "algebra".into(); pa["parts"][0]["goal"] = "factor".into();
    let mut pb = profile(&w, &alg_cand, "factorization_common_factor");
    pb["domain"] = "algebra".into(); pb["parts"][0]["goal"] = "factor".into();
    let mut pg1 = profile(&w, &geom_ex, "symmetry_concepts");
    pg1["parts"][0]["goal"] = "recognize".into();
    let mut pg2 = profile(&w, &geom_v2, "symmetry_concepts");
    pg2["parts"][0]["goal"] = "recognize".into();
    apply(&w, &side(vec![pa, pb, pg1, pg2]));

    let alg_r = w.taxonomy_reverse_lookup(&LookupRequest{
        term_id: "T04.02".into(), keywords: vec![], example_ids: vec![alg_ex["id"].as_i64().unwrap()], limit: Some(50)
    }).unwrap();
    assert!(alg_r["items"].as_array().unwrap().iter().any(|q| q["question"]["id"] == alg_cand["id"]), "V2 algebra must be recalled for non-intent term T04.02");

    let geom_r = w.taxonomy_reverse_lookup(&LookupRequest{
        term_id: "T22.02".into(), keywords: vec![], example_ids: vec![geom_ex["id"].as_i64().unwrap()], limit: Some(50)
    }).unwrap();
    let ref_ids: Vec<i64> = geom_r["references"].as_array().unwrap().iter().map(|q| q["question"]["id"].as_i64().unwrap()).collect();
    assert!(ref_ids.contains(&geom_v2["id"].as_i64().unwrap()), "V2 geometry must not be dropped on non-intent term T22.02");
    assert!(ref_ids.contains(&geom_legacy["id"].as_i64().unwrap()), "Legacy geometry must not be wiped by V2 geometry example on T22.02");
    assert!(!ref_ids.contains(&alg_cand["id"].as_i64().unwrap()), "Algebra question must stay excluded from geometry term");
}

#[test]
fn v2_algebra_blocks_topic_flood_concept_cross_pairing_and_reverse_reject_fallback() {
    let (_d, w) = setup();
    let def_q = w.question_insert(json!({"source_key":"def-q","stem_html":"<p>把多项式化成几个整式积的形式叫作因式分解。</p>","knowledge":["T04"],"methods":[]})).unwrap();
    let cf_q = w.question_insert(json!({"source_key":"cf-q","stem_html":"<p>把多项式 5a²+10a 提公因式分解因式。</p>","knowledge":["T04"],"methods":[]})).unwrap();
    let ds_q = w.question_insert(json!({"source_key":"ds-q","stem_html":"<p>把多项式 x²-9 用平方差公式分解因式。</p>","knowledge":["T04"],"methods":[]})).unwrap();
    let cf_q2 = w.question_insert(json!({"source_key":"cf-q2","stem_html":"<p>把多项式 7b²+14b 提公因式分解因式。</p>","knowledge":["T04"],"methods":[]})).unwrap();
    let cf_bare = w.question_insert(json!({"source_key":"cf-bare","stem_html":"<p>观察算式并化简。</p>","knowledge":["T04"],"methods":[]})).unwrap();

    let mk = |q: &Value, model: &str, goal: &str| {
        let mut p = profile(&w, q, model);
        p["domain"] = "algebra".into();
        p["parts"][0]["goal"] = goal.into();
        p
    };
    let p_def = mk(&def_q, "factorization_concepts", "definition");
    let p_cf = mk(&cf_q, "factorization_common_factor", "factor");
    let p_ds = mk(&ds_q, "factorization_diff_squares", "factor");
    let p_cf2 = mk(&cf_q2, "factorization_common_factor", "factor");
    let p_bare = mk(&cf_bare, "factorization_common_factor", "factor");
    apply(&w, &side(vec![p_def.clone(), p_cf.clone(), p_ds.clone(), p_cf2.clone(), p_bare.clone()]));

    let def_id = def_q["id"].as_i64().unwrap();
    let cf_id = cf_q["id"].as_i64().unwrap();
    let ds_id = ds_q["id"].as_i64().unwrap();
    let cf2_id = cf_q2["id"].as_i64().unwrap();
    let bare_id = cf_bare["id"].as_i64().unwrap();

    let r_def = w.recommendations_list(def_id, 50).unwrap();
    assert!(!contains(&r_def, "items", cf_id), "definition question must not pull procedural factorization via text fallback");
    let r_cf = w.recommendations_list(cf_id, 50).unwrap();
    assert!(!contains(&r_cf, "items", ds_id), "different V2 algebra sub-models must not pair via broad Topic T04 fallback");
    assert!(!contains(&r_cf, "items", bare_id), "bare shared Topic tag without lexical/formula evidence must not flood V2 algebra defaults");
    assert!(contains(&r_cf, "items", cf2_id), "same-model lexical text match remains eligible when unrejected");

    // Reverse reject (cf2 -> cf) suppresses unjudged text_reference fallback on cf -> cf2
    apply_edges(&w, &edges(edge(&p_cf2, &p_cf, "reject")));
    assert!(!contains(&w.recommendations_list(cf_id, 50).unwrap(), "items", cf2_id), "reverse reject must suppress unjudged text fallback");
    // Explicit positive edge on cf -> cf2 still overrides
    apply_edges(&w, &edges(edge(&p_cf, &p_cf2, "variant")));
    assert!(contains(&w.recommendations_list(cf_id, 50).unwrap(), "items", cf2_id), "explicit positive edge must still win");
}

#[test]
fn candidates_normalizes_goal_aliases_and_scores_math_motifs() {
    let (_d, w) = setup();
    let a = w.question_insert(json!({"source_key":"cand-a","stem_html":"<p>分解因式：x²−9。</p>","knowledge":[],"methods":[]})).unwrap();
    let b = w.question_insert(json!({"source_key":"cand-b","stem_html":"<p>分解因式：y²−16。</p>","knowledge":[],"methods":[]})).unwrap();
    let mut pa = profile(&w, &a, "factorization_diff_squares");
    pa["domain"] = "algebra".into();
    pa["parts"][0]["goal"] = "length".into();
    pa["parts"][0]["solution_summary"] = "套用平方差公式。".into();
    pa["solution_draft"]["html"] = "<p><math><msup><mi>x</mi><mn>2</mn></msup><mo>-</mo><mn>9</mn><mo>=</mo><mo>(</mo><mi>x</mi><mo>+</mo><mn>3</mn><mo>)</mo><mo>(</mo><mi>x</mi><mo>-</mo><mn>3</mn><mo>)</mo></math></p>".into();
    let mut pb = profile(&w, &b, "factorization_diff_squares");
    pb["domain"] = "algebra".into();
    pb["parts"][0]["goal"] = "find_length".into();
    pb["parts"][0]["solution_summary"] = "利用平方差。".into();
    pb["solution_draft"]["html"] = "<p><math><msup><mi>y</mi><mn>2</mn></msup><mo>-</mo><mn>16</mn><mo>=</mo><mo>(</mo><mi>y</mi><mo>+</mo><mn>4</mn><mo>)</mo><mo>(</mo><mi>y</mi><mo>-</mo><mn>4</mn><mo>)</mo></math></p>".into();
    apply(&w, &side(vec![pa, pb]));
    let out = w.retrieval_candidates(&[], 12).unwrap();
    let first_cand = &out["sources"][0]["candidates"][0];
    let signals: Vec<&str> = first_cand["signals"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(signals.contains(&"目标相同"), "length and find_length must normalize to same goal: {signals:?}");
    assert!(signals.contains(&"解析BM25"), "structural math tokens and summary must produce positive BM25: {signals:?}");
}

#[test]
fn geometry_evidence_domain_handles_line_reflection_compass_shopping_and_area_identity() {
    use math_bank_core::geometry_evidence::analyze;
    assert!(analyze("已知点P(8,10)关于直线x=m对称的点的坐标为(6,10)，求m。", &json!({"stem_html":"<p>已知点P(8,10)关于直线x=m对称的点的坐标为(6,10)，求m。</p>"})).geometry);
    assert!(analyze("甲朝正北方向走80m，乙朝正东方向走60m，求两人相距多少。", &json!({"stem_html":"<p>甲朝正北方向走80m，乙朝正东方向走60m，求两人相距多少。</p>"})).geometry);
    assert!(analyze("斜坡总长10m，坡与地面夹角为30°，水平方向前进了多少。", &json!({"stem_html":"<p>斜坡总长10m，坡与地面夹角为30°，水平方向前进了多少。</p>"})).geometry);
    assert!(!analyze("A型号纪念品单价比B型号多30元，用880元购买A型号的数量与290元购买B型号相同。", &json!({"stem_html":"<p>A型号纪念品单价比B型号多30元，用880元购买A型号的数量与290元购买B型号相同。<img src='/assets/x.png'></p>"})).geometry);
    assert!(!analyze("用含x，y的式子表示阴影部分的面积并化简。", &json!({"stem_html":"<p>用含x，y的式子表示阴影部分的面积并化简。<img src='/assets/x.png'></p>"})).geometry);
    assert!(!analyze("通过不同的方法计算图形的面积，可以得到一个数学等式。", &json!({"stem_html":"<p>通过不同的方法计算图形的面积，可以得到一个数学等式。<img src='/assets/x.png'></p>"})).geometry);
}

fn read_draft_bytes(db: &rusqlite::Connection, key: &str) -> Vec<u8> {
    use std::io::Read;
    db.query_row("SELECT payload FROM solution_drafts WHERE id=?", [key], |row| {
        use rusqlite::types::ValueRef;
        Ok(match row.get_ref(0)? {
            ValueRef::Text(text) => text.to_vec(),
            ValueRef::Blob(blob) => {
                assert!(blob.starts_with(&[0x1f, 0x8b]));
                let mut bytes = Vec::new();
                flate2::read::GzDecoder::new(blob).read_to_end(&mut bytes).unwrap();
                bytes
            }
            _ => panic!("unexpected draft storage"),
        })
    }).unwrap()
}

fn revert_edge_schema_v2(db: &rusqlite::Connection) {
    db.execute_batch(
        "DROP INDEX IF EXISTS edge_target_lookup;
         ALTER TABLE recommendation_edges RENAME TO recommendation_edges_v3;
         CREATE TABLE recommendation_edges(
            source_binding_id INTEGER NOT NULL REFERENCES recommendation_edge_bindings(id),
            source_scope TEXT NOT NULL,
            target_binding_id INTEGER NOT NULL REFERENCES recommendation_edge_bindings(id),
            target_scope TEXT NOT NULL,
            tier TEXT NOT NULL,
            reason_zh TEXT NOT NULL,
            diff_zh TEXT NOT NULL,
            judged_at TEXT NOT NULL,
            provenance_id INTEGER NOT NULL REFERENCES recommendation_edge_provenances(id),
            UNIQUE(source_binding_id, source_scope, target_binding_id, target_scope)
        );
        CREATE INDEX edge_reverse_reject ON recommendation_edges(target_binding_id) WHERE tier = 'reject';
        INSERT INTO recommendation_edges SELECT source_binding_id,source_scope,target_binding_id,target_scope,tier,reason_zh,diff_zh,judged_at,provenance_id FROM recommendation_edges_v3;
        DROP TABLE recommendation_edges_v3;"
    ).unwrap();
}

fn revert_edge_schema(db: &rusqlite::Connection, edge: Option<&Edge>) {
    db.execute_batch("DROP TABLE recommendation_edges;
        DROP TABLE IF EXISTS recommendation_edge_bindings; DROP TABLE IF EXISTS recommendation_edge_provenances;").unwrap();
    if let Some(edge) = edge {
        db.execute_batch("CREATE TABLE recommendation_edges(id TEXT PRIMARY KEY,payload TEXT NOT NULL)").unwrap();
        insert_legacy_edge(db, edge);
    }
}

fn insert_legacy_edge(db: &rusqlite::Connection, edge: &Edge) {
    use sha2::{Digest, Sha256};
    let logical = serde_json::to_vec(&(&edge.source_scope, &edge.target_key, &edge.target_scope)).unwrap();
    let id = format!("{}:{}", hex::encode(Sha256::digest(&edge.source_key)), hex::encode(Sha256::digest(logical)));
    db.execute("INSERT INTO recommendation_edges VALUES (?,?)",
        (id, json!({"edge": edge}).to_string())).unwrap();
}

#[test]
fn compact_preserves_legacy_bytes_and_overwrites_changed_endpoint_binding() {
    let (_dir, w) = setup();
    let a = add(&w, "compact-a", 2);
    let b = add(&w, "compact-b", 3);
    let ai = a["id"].as_i64().unwrap();
    let pa = profile(&w, &a, "coordinate_reflection");
    let pb = profile(&w, &b, "coordinate_reflection");
    apply(&w, &side(vec![pa.clone(), pb.clone()]));
    let old = edge(&pa, &pb, "variant");
    let source = pa["source_key"].as_str().unwrap();
    let db = rusqlite::Connection::open(w.config().database_path()).unwrap();
    revert_edge_schema(&db, Some(&old));
    let legacy = format!(" {}\n", String::from_utf8(read_draft_bytes(&db, source)).unwrap());
    db.execute("UPDATE solution_drafts SET payload=? WHERE id=?", (&legacy, source)).unwrap();
    let results = w.recommendations_list(ai, 12).unwrap();
    let preview = w.retrieval_edges_preview(&edges(old.clone())).unwrap();
    let draft = w.retrieval_question(ai).unwrap();
    let revision = w.workspace_revision().unwrap();
    assert_eq!(w.compact_database(true).unwrap()["before"]["edges_schema"], "v1");
    assert_eq!(w.workspace_revision().unwrap(), revision);
    let report = w.compact_database(false).unwrap();
    assert_eq!(report["migrated_edge_rows"], 1);
    assert_eq!(report["compressed_draft_rows"], 1);
    assert_eq!(report["after"]["freelist_count"], 0);
    assert_eq!(read_draft_bytes(&db, source), legacy.as_bytes());
    assert_eq!(w.retrieval_question(ai).unwrap(), draft);
    assert_eq!(w.retrieval_edges_export().unwrap()["entries"], json!([old]));
    assert_eq!(w.recommendations_list(ai, 12).unwrap(), results);
    assert_eq!(w.retrieval_edges_preview(&edges(old)).unwrap(), preview);
    let revision = w.workspace_revision().unwrap();
    assert_eq!(w.compact_database(false).unwrap()["migrated_edge_rows"], 0);
    assert_eq!(w.workspace_revision().unwrap(), revision);

    use sha2::{Digest, Sha256};
    let artwork = b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/></svg>";
    let name = format!("{}.svg", hex::encode(Sha256::digest(artwork)));
    std::fs::write(w.config().assets_path().join(&name), artwork).unwrap();
    let a = w.question_update(ai, a["revision"].as_i64().unwrap(),
        json!({"stem_html": format!("<p>求坐标。<img src='/assets/{name}'></p>")}).as_object().unwrap().clone()).unwrap();
    let mut replacement = edge(&profile(&w, &a, "coordinate_reflection"), &pb, "reject");
    assert_eq!(replacement.source_asset_hashes.len(), 1);
    assert_ne!(replacement.source_digest, pa["content_digest"].as_str().unwrap());
    replacement.provenance = "replacement provenance".into();
    let file = edges(replacement.clone());
    assert_eq!(apply_edges(&w, &file)["applied"], 1);
    assert_eq!(apply_edges(&w, &file)["unchanged"], 1);
    assert_eq!(w.retrieval_edges_export().unwrap()["entries"], json!([replacement]));
    for (table, expected) in [("recommendation_edges", 1), ("recommendation_edge_bindings", 2), ("recommendation_edge_provenances", 1)] {
        let count: i64 = db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap();
        assert_eq!(count, expected);
    }
}

#[test]
fn gzip_draft_limit_rejects_in_runtime_and_backup_validation() {
    use std::io::Write;
    let (dir, w) = setup();
    let q = add(&w, "gzip-limit", 2);
    let profile = profile(&w, &q, "coordinate_reflection");
    apply(&w, &side(vec![profile]));
    let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    for _ in 0..16 {
        zip.write_all(&vec![b' '; 1024 * 1024]).unwrap();
    }
    zip.write_all(b"x").unwrap();
    let db = rusqlite::Connection::open(w.config().database_path()).unwrap();
    db.execute("UPDATE solution_drafts SET payload=?", [zip.finish().unwrap()]).unwrap();
    let err = w.retrieval_question(q["id"].as_i64().unwrap()).unwrap_err().to_string();
    assert!(err.contains("解压限制"), "{err}");
    let err = w.backup_create(&dir.path().join("too-large.zip"), ||false).unwrap_err().to_string();
    assert!(err.contains("解压限制"), "{err}");
}

#[test]
fn asset_optimization_rebinds_current_enrichment_without_reviving_stale_records() {
    use math_bank_core::asset_maintenance::{AssetMigrationNormalizer, MigratedAssetOutput};
    use sha2::{Digest, Sha256};

    struct TestNormalizer(Vec<u8>);
    impl AssetMigrationNormalizer for TestNormalizer {
        fn normalize(&self, _bytes: &[u8], extension: &str) -> Result<MigratedAssetOutput, math_bank_core::CoreError> {
            Ok(MigratedAssetOutput {
                bytes: self.0.clone(), extension: if extension == "png" { "png" } else { "svg" }, route: "test".into(),
                locked_peaks: vec![], white_cutoff: None,
            })
        }
    }

    for (legacy, extension) in [(true, "svg"), (false, "svg"), (false, "png")] {
        let (_dir, w) = setup();
        let (artwork, optimized_bytes) = if extension == "png" {
            // Identical 2×2 pixels, encoded with different zlib compression settings.
            (
                hex::decode("89504e470d0a1a0a0000000d494844520000000200000002080000000057dd52f800000011494441547801010600f9ff00ff000000ff060001ff4d0753090000000049454e44ae426082").unwrap(),
                hex::decode("89504e470d0a1a0a0000000d494844520000000200000002080000000057dd52f80000000e4944415478da63f8cfc0c0f01f00060001ff6534f8f70000000049454e44ae426082").unwrap(),
            )
        } else {
            let input = "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10' fill='#000000'/></svg>";
            (input.as_bytes().to_vec(), input.replace("#000000", "#000").into_bytes())
        };
        let name = format!("{}.{extension}", hex::encode(Sha256::digest(&artwork)));
        std::fs::write(w.config().assets_path().join(&name), artwork).unwrap();
        let stem = |n| format!("<p>点A坐标为（{n}，3），求它关于x轴的对称点坐标。<img src='/assets/{name}'></p>");
        let add_svg = |source, n| w.question_insert(json!({"source_key":source,"stem_html":stem(n)})).unwrap();
        let a = add_svg("fresh", 2);
        let b = w.question_insert(json!({
            "source_key":"target",
            "stem_html":"<p>点A坐标为（7，3），求它关于x轴的对称点坐标。</p>",
            "answer_html":format!("<p>正式答案。</p><p><img src='/assets/{name}'></p>"),
        })).unwrap();
        let stale = add_svg("stale", 4);
        let [ai, bi, si] = [&a, &b, &stale].map(|q| q["id"].as_i64().unwrap());
        let pa = profile(&w, &a, "coordinate_reflection");
        let pb = profile(&w, &b, "coordinate_reflection");
        let ps = profile(&w, &stale, "coordinate_reflection");
        apply(&w, &side(vec![pa.clone(), pb.clone(), ps.clone()]));
        let fresh_edge = edge(&pa, &pb, "variant");
        let stale_edge = edge(&ps, &pb, "reject");
        let db = rusqlite::Connection::open(w.config().database_path()).unwrap();
        if legacy {
            revert_edge_schema(&db, Some(&fresh_edge));
            insert_legacy_edge(&db, &stale_edge);
        } else {
            apply_edges(&w, &edges(fresh_edge.clone()));
            apply_edges(&w, &edges(stale_edge.clone()));
        }
        assert!(edge_used(&w.recommendations_list(ai, 12).unwrap(), bi));
        for (id, p) in [(ai, &pa), (si, &ps)] {
            w.recommendation_feedback(&retrieval::Feedback {
                original: id, candidate: bi, original_scope: "整题".into(), candidate_scope: "整题".into(),
                original_digest: p["content_digest"].as_str().unwrap().into(),
                candidate_digest: pb["content_digest"].as_str().unwrap().into(), verdict: "pair".into(),
            }).unwrap();
        }
        let fresh = w.retrieval_question(ai).unwrap();
        assert!(fresh["teacher_answer_html"].as_str().unwrap().contains(retrieval::NOTE));
        w.question_update(si, stale["revision"].as_i64().unwrap(),
            json!({"stem_html":stem(9)}).as_object().unwrap().clone()).unwrap();
        // Exercise stale content even if the stored status flags have not been refreshed.
        db.execute("UPDATE retrieval_profiles SET payload=json_set(payload,'$.state','usable') WHERE id='stale'", []).unwrap();
        let stale_draft: Value = serde_json::from_slice(&read_draft_bytes(&db, "stale")).unwrap();
        let mut stale_draft = stale_draft;
        stale_draft["state"] = "pending".into();
        db.execute("UPDATE solution_drafts SET payload=? WHERE id='stale'", [stale_draft.to_string()]).unwrap();
        let stale_before = w.retrieval_question(si).unwrap();
        assert_eq!(stale_before["profile"]["state"], "stale");
        let recs = [ai, bi, si].map(|id| w.recommendations_list(id, 12).unwrap());
        let optimized = w.optimize_assets(&TestNormalizer(optimized_bytes), false).unwrap();
        assert_eq!(optimized["changed_assets"], 1);
        let replacement_path = optimized["old_to_new"][format!("assets/{name}")]["new_path"]
            .as_str().unwrap().strip_prefix("assets/").unwrap();

        let after = w.retrieval_question(ai).unwrap();
        assert_ne!(after["content_digest"], fresh["content_digest"]);
        assert_eq!(after["profile"]["state"], "usable");
        assert_eq!(after["profile"]["canonical_digest"], after["content_digest"]);
        assert_ne!(after["profile"]["source_basis"], fresh["profile"]["source_basis"]);
        let after_target = w.retrieval_question(bi).unwrap();
        assert_ne!(after_target["answer_digest"], pb["answer_digest"]);
        assert_eq!(after_target["profile"]["profile"]["answer_digest"], after_target["answer_digest"]);
        assert_eq!(after["profile"]["profile"]["content_digest"], after["content_digest"]);
        assert_eq!(after["draft"]["content_digest"], after["content_digest"]);
        assert_eq!(after["teacher_answer_html"], fresh["teacher_answer_html"]);
        let stale_after = w.retrieval_question(si).unwrap();
        assert_eq!(stale_after["profile"]["state"], "stale");
        assert_eq!(stale_after["draft"]["state"], "stale");
        assert_eq!(stale_after["profile"]["profile"]["content_digest"], ps["content_digest"]);
        assert_eq!(stale_after["draft"]["content_digest"], ps["content_digest"]);
        assert_eq!(stale_after["teacher_answer_html"], Value::Null);
        let remapped: Value = serde_json::from_str(&serde_json::to_string(&recs).unwrap()
            .replace(&name, replacement_path)).unwrap();
        assert_eq!(json!([ai, bi, si].map(|id| w.recommendations_list(id, 12).unwrap())), remapped);

        let output = w.retrieval_edges_export().unwrap();
        let lookup = |key| output["entries"].as_array().unwrap().iter().find(|edge| edge["source_key"] == key).unwrap();
        assert_eq!(lookup("fresh")["source_digest"], after["content_digest"]);
        assert_eq!(lookup("fresh")["source_asset_hashes"], after["asset_hashes"]);
        assert_eq!(lookup("stale")["source_digest"], ps["content_digest"]);
        for (id, expected) in [(ai, &after["content_digest"]), (si, &ps["content_digest"])] {
            let payload: String = db.query_row("SELECT payload FROM recommendation_feedback WHERE id=?",
                [format!("{id}:{bi}")], |r| r.get(0)).unwrap();
            assert_eq!(&serde_json::from_str::<Value>(&payload).unwrap()["original_digest"], expected);
        }
    }
}

#[test]
#[ignore = "requires explicit isolated baseline and optimized workspaces"]
fn isolated_asset_rebinding_audit() {
    use std::{collections::BTreeMap, path::PathBuf};
    let root = PathBuf::from(std::env::var_os("T94_REBIND_AUDIT").expect("isolated audit root"));
    assert!(root.is_absolute() && root.ends_with("t94_verify"));
    for (stage, folder) in [("before", "p0-baseline"), ("after", "p0-working")] {
        let snapshot = ReadOnlySnapshot::open(WorkspaceConfig::new(root.join(folder)).unwrap()).unwrap();
        let database_path = root.join(folder).join("bank.sqlite3");
        let uri_path = database_path.to_string_lossy().replace('\\', "/");
        let escaped: String = uri_path.bytes().map(|b| {
            if b.is_ascii_alphanumeric() || b"/:._-".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        }).collect();
        let database = rusqlite::Connection::open_with_flags(format!("file:{escaped}?mode=ro&immutable=1"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI).unwrap();
        let ids = database.prepare("SELECT id FROM questions ORDER BY id").unwrap()
            .query_map([], |row| row.get::<_, i64>(0)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        drop(database);
        let mut current = BTreeMap::new();
        let mut records = BTreeMap::new();
        for id in ids {
            let record = snapshot.retrieval_question(id).unwrap();
            let source = record["source_key"].as_str().unwrap();
            let profile = &record["profile"];
            let draft = &record["draft"];
            let paired = !draft.is_null() && !profile.is_null()
                && profile["profile"]["profile_revision"] == draft["profile_revision"]
                && profile["profile"]["content_digest"] == draft["content_digest"];
            records.insert(id, json!({
                "profile_state": profile["state"],
                "draft_state": draft["state"],
                "draft_matches_profile": paired,
                "teacher_note": record["teacher_answer_html"].as_str().is_some_and(|s| s.contains(retrieval::NOTE)),
            }));
            current.insert(source.to_owned(), (record["content_digest"].clone(), record["asset_hashes"].clone()));
        }
        let export: EdgeFile = serde_json::from_value(snapshot.retrieval_edges_export().unwrap()).unwrap();
        let mut edge_statuses = BTreeMap::new();
        for e in export.entries {
            let id = serde_json::to_string(&(&e.source_key, &e.source_scope, &e.target_key, &e.target_scope)).unwrap();
            let canonical = [
                (&e.source_key, &e.source_digest, &e.source_asset_hashes),
                (&e.target_key, &e.target_digest, &e.target_asset_hashes)
            ].into_iter().all(|(key, digest, hashes)| {
                current.get(key).is_some_and(|(old, bound)| old == digest && *bound == json!(hashes))
            });
            // Preview uses production binding rules and also accepts legitimate legacy digests.
            let valid = canonical || snapshot.retrieval_edges_preview(&edges(e)).is_ok();
            edge_statuses.insert(id, valid);
        }
        let report = json!({"questions": records, "edges": edge_statuses});
        std::fs::write(root.join(format!("p0-audit-{stage}.json")), serde_json::to_vec(&report).unwrap()).unwrap();
    }
}
