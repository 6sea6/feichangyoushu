//! Directed, content-bound judgements. These are business records, not projection cache.
use super::*;
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub source_key:String,pub source_scope:String,pub target_key:String,pub target_scope:String,
    pub tier:String,pub reason_zh:String,pub diff_zh:String,pub source_digest:String,
    pub source_asset_hashes:BTreeMap<String,String>,pub target_digest:String,
    pub target_asset_hashes:BTreeMap<String,String>,pub judged_at:String,pub provenance:String,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeFile {pub format:String,pub version:u32,pub entries:Vec<Edge>}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredEdge { edge:Edge }
fn key(e:&Edge)->String{format!("{}:{}",hash(&e.source_key),hash(serde_json::to_vec(&(&e.source_scope,&e.target_key,&e.target_scope)).unwrap()))}
pub fn parse(bytes:&[u8])->Result<EdgeFile,CoreError>{
    let s=serde_json::from_value(crate::strict_json::parse(bytes,128*1024*1024).map_err(|e|invalid(e.to_string()))?)?;
    validate(&s)?;Ok(s)
}
pub fn validate(s:&EdgeFile)->Result<(),CoreError>{
    if s.format!="math-bank-edges" || s.version!=1 || s.entries.len()>100000{return Err(invalid("静态边格式、版本或数量无效"));}
    let mut seen = BTreeSet::new();
    for edge in &s.entries {
        validate_edge(edge)?;
        if !seen.insert((&edge.source_key, &edge.source_scope, &edge.target_key, &edge.target_scope)) {
            return Err(invalid("静态边逻辑身份重复"));
        }
    }
    Ok(())
}
fn validate_edge(e: &Edge) -> Result<(), CoreError> {
    if e.source_key == e.target_key ||
        [&e.source_key,&e.target_key,&e.source_scope,&e.target_scope,&e.reason_zh,&e.judged_at,&e.provenance].iter().any(|v| !text(v))
        || e.diff_zh.chars().count() > 2000 || !sha(&e.source_digest) || !sha(&e.target_digest)
        || !matches!(e.tier.as_str(), "equivalent" | "variant" | "related" | "reject") {
        return Err(invalid("静态边身份、作用域、等级或摘要无效"));
    }
    for (name, hash) in e.source_asset_hashes.iter().chain(&e.target_asset_hashes) {
        if !sha(hash) || crate::course_validation::asset_name(name.trim_start_matches('/'), false).is_err() {
            return Err(invalid("静态边素材绑定无效"));
        }
    }
    Ok(())
}
pub(super) fn bound(q:&Value,digest:&str,hashes:&BTreeMap<String,String>,assets:&Path)->Result<(),CoreError>{
    let (d,h)=content_digest(q,assets)?;
    if &h!=hashes || d!=digest && legacy_digest(q,assets)?!=digest {return Err(invalid("静态边端点正文或批准图已变化"));}
    Ok(())
}
fn preview(db:&Connection,s:&EdgeFile,assets:&Path)->Result<Value,CoreError>{
    validate(s)?;let mut rows=vec![];let mut bases=vec![];
    let schema = schema_version(db)?;
    let mut questions:HashMap<String,Value>=HashMap::new();let mut checked=BTreeSet::new();
    let mut endpoint_scopes=HashMap::new();let mut endpoint_bases=HashMap::new();
    for e in &s.entries {
        for source in [&e.source_key,&e.target_key] {
            if !questions.contains_key(source){
                let q=question_by_source(db,source)?;
                endpoint_scopes.insert(source.clone(),scopes(&q));
                endpoint_bases.insert(source.clone(),source_basis(&q));
                questions.insert(source.clone(),q);
            }
        }
        let a=&questions[&e.source_key];let b=&questions[&e.target_key];
        for (q,source,digest,hashes) in [(a,&e.source_key,&e.source_digest,&e.source_asset_hashes),(b,&e.target_key,&e.target_digest,&e.target_asset_hashes)] {
            let binding=(source.clone(),digest.clone(),hash(serde_json::to_vec(hashes)?));
            if checked.insert(binding){bound(q,digest,hashes,assets)?;}
        }
        if e.source_scope!="整题" && !endpoint_scopes[&e.source_key].contains(&e.source_scope)
            || e.target_scope!="整题" && !endpoint_scopes[&e.target_key].contains(&e.target_scope){return Err(invalid("静态边引用不存在的分问"));}
        let old = find(db, schema, e)?.map(|(_, edge)| StoredEdge { edge });
        let unchanged=old.as_ref().is_some_and(|s|s.edge==*e);
        bases.push(json!([key(e),old,endpoint_bases[&e.source_key],endpoint_bases[&e.target_key]]));
        rows.push(json!({"source_key":e.source_key,"target_key":e.target_key,"status":if unchanged{"unchanged"}else{"ready"}}));
    }
    Ok(json!({"entries":rows,"token":hash(serde_json::to_vec(&(s,bases))?)}))
}
fn decision(e:&Edge)->crate::geometry_evidence::Decision {
    crate::geometry_evidence::Decision{
        eligible:matches!(e.tier.as_str(),"equivalent"|"variant"),conflict:e.tier=="reject",
        reason:if e.diff_zh.is_empty(){e.reason_zh.clone()}else{format!("{}；差异：{}",e.reason_zh,e.diff_zh)},
        original_scope:e.source_scope.clone(),candidate_scope:e.target_scope.clone(),
        match_kind:match e.tier.as_str(){
            "equivalent"|"variant"=>if e.source_scope=="整题" && e.target_scope=="整题" {"whole_variant"}else{"part_variant"},
            "related"=>"related",_=>"insufficient"
        }.into()
    }
}
pub(crate) type ScopeRejections=HashMap<i64,BTreeSet<(String,String)>>;
pub(crate) struct Judgements {
    pub selected:HashMap<i64,crate::geometry_evidence::Decision>,
    pub equivalent:BTreeSet<i64>,
    pub rejected:ScopeRejections,
    pub reverse_text_veto:BTreeSet<i64>,
}
/// A whole/parent scope covers its descendants only for unjudged fallback.
/// An explicitly positive distinct scope pair is retained by `decisions`.
pub(crate) fn scope_allowed(rejected:Option<&BTreeSet<(String,String)>>,a:&str,b:&str)->bool{
    let covers=|parent:&str,scope:&str|parent=="整题" || parent==scope || scope.strip_prefix(parent).is_some_and(|s|s.starts_with('·'));
    rejected.is_none_or(|rs|!rs.iter().any(|(x,y)|covers(x,a)&&covers(y,b)))
}
pub(crate) fn fallback(a:Option<&Profile>,b:Option<&Profile>,local_a:&crate::geometry_evidence::Profile,local_b:&crate::geometry_evidence::Profile,rejected:Option<&BTreeSet<(String,String)>>)->crate::geometry_evidence::Decision{
    if rejected.is_none_or(BTreeSet::is_empty){
        return super::supported_decision(a,b,crate::geometry_evidence::compare(local_a,local_b),local_a,local_b);
    }
    let scopes_a:Vec<_>=a.map(|p|p.parts.iter().map(|p|p.scope.as_str()).collect()).unwrap_or_else(||local_a.parts.iter().map(|p|p.scope.as_str()).collect());
    let scopes_b:Vec<_>=b.map(|p|p.parts.iter().map(|p|p.scope.as_str()).collect()).unwrap_or_else(||local_b.parts.iter().map(|p|p.scope.as_str()).collect());
    let mut best=None;
    for sa in scopes_a {for sb in &scopes_b {
        if !scope_allowed(rejected,sa,sb){continue;}
        let pa=a.map(|p|{let mut p=p.clone();p.parts.retain(|x|x.scope==sa);p});
        let pb=b.map(|p|{let mut p=p.clone();p.parts.retain(|x|x.scope==*sb);p});
        let mut la=local_a.clone();la.parts.retain(|x|x.scope==sa);
        let mut lb=local_b.clone();lb.parts.retain(|x|x.scope==*sb);
        let d=super::supported_decision(pa.as_ref(),pb.as_ref(),crate::geometry_evidence::compare(&la,&lb),&la,&lb);
        // Tags, postings and formula counts belong to the entire question. Once a
        // scope is vetoed they cannot establish a match for any remaining part.
        if d.match_kind == "text_reference" { continue; }
        let rank=(d.eligible,!d.conflict,match d.match_kind.as_str(){"whole_variant"=>3,"part_variant"=>2,"step_practice"=>1,_=>0});
        if best.as_ref().is_none_or(|(r,_)|rank>*r){best=Some((rank,d));}
    }}
    best.map(|(_,d)|d).unwrap_or_else(||crate::geometry_evidence::Decision{eligible:false,conflict:true,reason:"已有精判拒绝，其余分问缺少可配练的结构证据".into(),original_scope:"整题".into(),candidate_scope:"整题".into(),match_kind:"insufficient".into()})
}
pub(super) fn decisions(db:&Connection,id:i64,profiles:&HashMap<i64,std::sync::Arc<Profile>>)->Result<Judgements,CoreError>{
    let mut result=HashMap::new();
    let mut equivalent=BTreeSet::new();
    let mut rejected:ScopeRejections=HashMap::new();
    let mut reverse_text_veto=BTreeSet::new();
    let schema = schema_version(db)?;
    if schema == 0 {
        return Ok(Judgements { selected: result, equivalent, rejected, reverse_text_veto });
    }
    let source: String = db.query_row("SELECT source_key FROM questions WHERE id=?", [id], |r| r.get(0))?;
    let rows = outgoing(db, schema, &source)?;
    let reverse=reverse_rejects(db,schema,&source)?;
    let incoming=(!reverse.is_empty()).then_some(&reverse);
    if rows.is_empty() && incoming.is_none(){return Ok(Judgements{selected:result,equivalent,rejected,reverse_text_veto});}
    let assets=assets_for(db)?;let mut fresh=HashMap::new();
    let mut priority:HashMap<i64,i32>=HashMap::new();
    let mut whole_rejects=HashMap::new();
    for (target, edge) in rows {
        let e = &edge;
        let mut valid=true;
        for (qid,digest,hashes) in [(id,&e.source_digest,&e.source_asset_hashes),(target,&e.target_digest,&e.target_asset_hashes)] {
            let k=(qid,digest.clone(),hash(serde_json::to_vec(hashes)?));
            let yes=if let Some(v)=fresh.get(&k){*v}else{
                // read_profiles already checked the live USN/bytes for this operation.
                let v=profiles.get(&qid).is_some_and(|p|&p.content_digest==digest && &p.asset_hashes==hashes)
                    || bound(&question_record(db,qid)?,digest,hashes,&assets).is_ok();
                fresh.insert(k,v);v
            };valid &= yes;
        }
        if !valid{continue;}
        if e.tier=="reject" {
            rejected.entry(target).or_default().insert((e.source_scope.clone(),e.target_scope.clone()));
            if e.source_scope=="整题" && e.target_scope=="整题" {whole_rejects.insert(target,decision(e));}
            continue;
        }
        // The unique storage key includes both scopes: a veto cannot overwrite
        // an explicit positive judgement of a different part pair.
        let rank=match e.tier.as_str(){"equivalent"=>3,"variant"=>2,_=>1};
        if priority.get(&target).is_none_or(|r|rank>*r){
            priority.insert(target,rank);result.insert(target,decision(e));
            if e.tier=="equivalent"{equivalent.insert(target);}else{equivalent.remove(&target);}
        }
    }
    for (target,d) in whole_rejects {result.entry(target).or_insert(d);}
    if let Some(incoming)=incoming {
        for (other,e) in incoming {
            if *other==id || result.contains_key(other) {continue;}
            let mut valid=true;
            for (qid,digest,hashes) in [(*other,&e.source_digest,&e.source_asset_hashes),(id,&e.target_digest,&e.target_asset_hashes)] {
                let k=(qid,digest.clone(),hash(serde_json::to_vec(hashes)?));
                let yes=if let Some(v)=fresh.get(&k){*v}else{
                    let v=profiles.get(&qid).is_some_and(|p|&p.content_digest==digest && &p.asset_hashes==hashes)
                        || bound(&question_record(db,qid)?,digest,hashes,&assets).is_ok();
                    fresh.insert(k,v);v
                };valid &= yes;
            }
            if valid {reverse_text_veto.insert(*other);}
        }
    }
    Ok(Judgements{selected:result,equivalent,rejected,reverse_text_veto})
}
impl Workspace {
    pub fn retrieval_edges_preview(&self,s:&EdgeFile)->Result<Value,CoreError>{
        let db=self.connection()?;preview(&db,s,&self.config().assets_path())
    }
    pub fn retrieval_edges_apply(&self,s:&EdgeFile,token:&str)->Result<Value,CoreError>{
        let mut db=self.connection()?;let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let p=preview(&tx,s,&self.config().assets_path())?;
        if p["token"].as_str()!=Some(token){return Err(invalid("静态边预览已变化，请重新预览"));}
        let migrated = migrate(&tx)?;
        let mut applied = 0;
        let mut unchanged = 0;
        for edge in &s.entries {
            let old = find(&tx, 2, edge)?;
            if old.as_ref().is_some_and(|(_, prior)| prior == edge) {
                unchanged += 1;
                continue;
            }
            if let Some((row_id, _)) = old {
                tx.execute("DELETE FROM recommendation_edges WHERE rowid=?", [row_id])?;
            }
            insert(&tx, edge)?;
            applied += 1;
        }
        if applied > 0 {
            prune_dictionaries(&tx)?;
        }
        if applied > 0 || migrated.is_some() {
            crate::workspace::bump_workspace_revision(&tx)?;
        }
        tx.commit()?;
        Ok(json!({"applied": applied, "unchanged": unchanged}))
    }
    pub fn retrieval_edges_export(&self) -> Result<Value, CoreError> {
        let db = self.connection()?;
        let mut entries = all_edges(&db, schema_version(&db)?)?;
        entries.sort_by_cached_key(key);
        Ok(serde_json::to_value(EdgeFile {
            format: "math-bank-edges".into(),
            version: 1,
            entries,
        })?)
    }
}

pub(crate) const COMPACT_SCHEMA: [(&str, &str); 4] = [
    ("recommendation_edge_bindings", "CREATE TABLE recommendation_edge_bindings(
        id INTEGER PRIMARY KEY,
        source_key TEXT NOT NULL,
        content_digest TEXT NOT NULL,
        asset_hashes TEXT NOT NULL,
        UNIQUE(source_key, content_digest, asset_hashes)
    )"),
    ("recommendation_edge_provenances", "CREATE TABLE recommendation_edge_provenances(
        id INTEGER PRIMARY KEY,
        provenance TEXT NOT NULL UNIQUE
    )"),
    ("recommendation_edges", "CREATE TABLE recommendation_edges(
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
    )"),
    ("edge_reverse_reject", "CREATE INDEX edge_reverse_reject ON recommendation_edges(target_binding_id) WHERE tier = 'reject'"),
];

const COMPACT_JOINS: &str = "FROM recommendation_edges e
    JOIN recommendation_edge_bindings s ON s.id=e.source_binding_id
    JOIN recommendation_edge_bindings t ON t.id=e.target_binding_id
    JOIN recommendation_edge_provenances p ON p.id=e.provenance_id";
const EDGE_COLUMNS: &str = "s.source_key,e.source_scope,t.source_key,e.target_scope,
    e.tier,e.reason_zh,e.diff_zh,s.content_digest,s.asset_hashes,t.content_digest,
    t.asset_hashes,e.judged_at,p.provenance";

pub(crate) fn schema_version(db: &Connection) -> Result<u8, CoreError> {
    if crate::curriculum::exists(db, "recommendation_edge_bindings")? {
        Ok(2)
    } else if crate::curriculum::exists(db, "recommendation_edges")? {
        Ok(1)
    } else {
        Ok(0)
    }
}

pub(super) fn initialize(db: &Connection) -> Result<(), CoreError> {
    // Keep the legacy-compatible empty table for workspaces without edge data.
    // The first edge write, compact-db, and backup creation all use compact storage.
    if schema_version(db)? == 0 {
        db.execute_batch("CREATE TABLE recommendation_edges(id TEXT PRIMARY KEY,payload TEXT NOT NULL)")?;
    }
    Ok(())
}

fn create_compact(db: &Connection) -> Result<(), CoreError> {
    for (_, sql) in COMPACT_SCHEMA {
        db.execute_batch(sql)?;
    }
    Ok(())
}

fn read_compact(row: &rusqlite::Row<'_>, start: usize) -> rusqlite::Result<Edge> {
    let get = |index| row.get::<_, String>(start + index);
    let hashes = |index| {
        serde_json::from_str(&get(index)?).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(start + index, rusqlite::types::Type::Text, Box::new(err))
        })
    };
    Ok(Edge {
        source_key: get(0)?,
        source_scope: get(1)?,
        target_key: get(2)?,
        target_scope: get(3)?,
        tier: get(4)?,
        reason_zh: get(5)?,
        diff_zh: get(6)?,
        source_digest: get(7)?,
        source_asset_hashes: hashes(8)?,
        target_digest: get(9)?,
        target_asset_hashes: hashes(10)?,
        judged_at: get(11)?,
        provenance: get(12)?,
    })
}

fn parse_stored_edge(raw: &str) -> Result<Edge, CoreError> {
    Ok(serde_json::from_str::<StoredEdge>(raw)?.edge)
}

fn find(db: &Connection, schema: u8, edge: &Edge) -> Result<Option<(i64, Edge)>, CoreError> {
    match schema {
        0 => Ok(None),
        1 => Ok(read::<StoredEdge>(db, "recommendation_edges", &key(edge))?
            .map(|old| (0, old.edge))),
        _ => {
            let mut stmt = db.prepare_cached(&format!(
                "SELECT e.rowid,{EDGE_COLUMNS} {COMPACT_JOINS}
                 WHERE s.source_key=? AND e.source_scope=? AND t.source_key=? AND e.target_scope=?"
            ))?;
            let mut rows = stmt.query(params![edge.source_key, edge.source_scope, edge.target_key, edge.target_scope])?;
            let Some(row) = rows.next()? else { return Ok(None); };
            let found = (row.get(0)?, read_compact(row, 1)?);
            if rows.next()?.is_some() {
                return Err(invalid("静态边逻辑身份重复"));
            }
            Ok(Some(found))
        }
    }
}

fn all_edges(db: &Connection, schema: u8) -> Result<Vec<Edge>, CoreError> {
    if schema == 0 {
        return Ok(Vec::new());
    }
    if schema == 1 {
        let mut stmt = db.prepare("SELECT payload FROM recommendation_edges")?;
        return stmt.query_map([], |r| r.get::<_, String>(0))?
            .map(|r| parse_stored_edge(&r?)).collect();
    }
    let mut stmt = db.prepare(&format!("SELECT {EDGE_COLUMNS} {COMPACT_JOINS}"))?;
    Ok(stmt.query_map([], |r| read_compact(r, 0))?.collect::<Result<_, _>>()?)
}

fn outgoing(db: &Connection, schema: u8, source: &str) -> Result<Vec<(i64, Edge)>, CoreError> {
    if schema == 1 {
        let mut stmt = db.prepare_cached("SELECT q.id,e.payload FROM recommendation_edges e
            JOIN questions q ON q.source_key=json_extract(e.payload,'$.edge.target_key')
            WHERE e.id>=? AND e.id<? ORDER BY e.id")?;
        let prefix = format!("{}:", hash(source));
        return stmt.query_map([prefix.clone(), format!("{prefix}~")],
            |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
            .map(|row| {
                let (id, raw) = row?;
                Ok((id, parse_stored_edge(&raw)?))
            }).collect();
    }
    let mut stmt = db.prepare_cached(&format!("SELECT q.id,{EDGE_COLUMNS} {COMPACT_JOINS}
        JOIN questions q ON q.source_key=t.source_key WHERE s.source_key=?"))?;
    let mut rows = stmt.query_map([source], |r| Ok((r.get(0)?, read_compact(r, 1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    // Equal-priority judgements have always taken the first legacy key.
    rows.sort_by_cached_key(|(_, edge)| key(edge));
    Ok(rows)
}

pub(super) fn reverse_rejects(db: &Connection, schema:u8, target:&str) -> Result<Vec<(i64, Edge)>, CoreError> {
    match schema {
        0 => Ok(Vec::new()),
        1 => {
            let mut stmt = db.prepare("SELECT q.id,e.payload FROM recommendation_edges e
                JOIN questions q ON q.source_key=json_extract(e.payload,'$.edge.source_key')
                WHERE json_extract(e.payload,'$.edge.tier')='reject' AND json_extract(e.payload,'$.edge.target_key')=?")?;
            stmt.query_map([target], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?
                .map(|row| {
                    let (id, raw) = row?;
                    Ok((id, parse_stored_edge(&raw)?))
                }).collect()
        }
        _ => {
            let mut stmt = db.prepare(&format!("SELECT q.id,{EDGE_COLUMNS} {COMPACT_JOINS}
                JOIN questions q ON q.source_key=s.source_key WHERE e.tier='reject' AND t.source_key=?"))?;
            Ok(stmt.query_map([target], |r| Ok((r.get(0)?, read_compact(r, 1)?)))?
                .collect::<Result<_, _>>()?)
        }
    }
}

pub(crate) fn intern_binding(db: &Connection, source: &str, digest: &str, assets: &BTreeMap<String, String>) -> Result<i64, CoreError> {
    let assets = serde_json::to_string(assets)?;
    db.prepare_cached("INSERT INTO recommendation_edge_bindings(source_key,content_digest,asset_hashes)
        VALUES (?,?,?) ON CONFLICT(source_key,content_digest,asset_hashes) DO NOTHING")?
        .execute(params![source, digest, assets])?;
    Ok(db.prepare_cached("SELECT id FROM recommendation_edge_bindings
        WHERE source_key=? AND content_digest=? AND asset_hashes=?")?
        .query_row(params![source, digest, assets], |r| r.get(0))?)
}

pub(crate) fn intern_provenance(db: &Connection, provenance: &str) -> Result<i64, CoreError> {
    db.prepare_cached("INSERT INTO recommendation_edge_provenances(provenance) VALUES (?)
        ON CONFLICT(provenance) DO NOTHING")?.execute([provenance])?;
    Ok(db.prepare_cached("SELECT id FROM recommendation_edge_provenances WHERE provenance=?")?
        .query_row([provenance], |r| r.get(0))?)
}

fn insert(db: &Connection, edge: &Edge) -> Result<(), CoreError> {
    let source = intern_binding(db, &edge.source_key, &edge.source_digest, &edge.source_asset_hashes)?;
    let target = intern_binding(db, &edge.target_key, &edge.target_digest, &edge.target_asset_hashes)?;
    let provenance = intern_provenance(db, &edge.provenance)?;
    db.prepare_cached("INSERT INTO recommendation_edges VALUES (?,?,?,?,?,?,?,?,?)")?.execute(params![
        source, edge.source_scope, target, edge.target_scope, edge.tier,
        edge.reason_zh, edge.diff_zh, edge.judged_at, provenance
    ])?;
    Ok(())
}

pub(crate) fn prune_dictionaries(db: &Connection) -> Result<(usize, usize), CoreError> {
    let bindings = db.execute("DELETE FROM recommendation_edge_bindings WHERE id NOT IN
        (SELECT source_binding_id FROM recommendation_edges UNION SELECT target_binding_id FROM recommendation_edges)", [])?;
    let provenances = db.execute("DELETE FROM recommendation_edge_provenances WHERE id NOT IN
        (SELECT provenance_id FROM recommendation_edges)", [])?;
    Ok((bindings, provenances))
}

pub(crate) fn migrate(tx: &rusqlite::Transaction<'_>) -> Result<Option<usize>, CoreError> {
    match schema_version(tx)? {
        0 => { create_compact(tx)?; Ok(Some(0)) }
        2 => Ok(None),
        _ => {
            tx.execute_batch("ALTER TABLE recommendation_edges RENAME TO recommendation_edges_legacy")?;
            create_compact(tx)?;
            let mut count = 0;
            {
                let mut stmt = tx.prepare("SELECT id,payload FROM recommendation_edges_legacy ORDER BY id")?;
                let mut rows = stmt.query([])?;
                while let Some(row) = rows.next()? {
                    let id: String = row.get(0)?;
                    let edge = parse_stored_edge(row.get_ref(1)?.as_str().map_err(|_| invalid("旧静态边记录不是文本"))?)?;
                    if id != key(&edge) {
                        return Err(invalid("旧静态边记录主键无效"));
                    }
                    validate_edge(&edge)?;
                    insert(tx, &edge)?;
                    count += 1;
                }
            }
            tx.execute_batch("DROP TABLE recommendation_edges_legacy")?;
            Ok(Some(count))
        }
    }
}

pub(crate) fn validate_persisted(db: &Connection) -> Result<(), CoreError> {
    let schema = schema_version(db)?;
    if schema == 0 {
        return Ok(());
    }
    if schema == 1 {
        let mut stmt = db.prepare("SELECT id,payload FROM recommendation_edges")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let edge = parse_stored_edge(&row.get::<_, String>(1)?)?;
            if id != key(&edge) {
                return Err(invalid("静态边记录主键无效"));
            }
            validate_edge(&edge)?;
        }
        return Ok(());
    }

    let missing = db.prepare("PRAGMA foreign_key_check('recommendation_edges')")?.exists([])?;
    let orphan = db.query_row("SELECT
        EXISTS(SELECT id FROM recommendation_edge_bindings WHERE id NOT IN
            (SELECT source_binding_id FROM recommendation_edges UNION SELECT target_binding_id FROM recommendation_edges))
        OR EXISTS(SELECT id FROM recommendation_edge_provenances WHERE id NOT IN
            (SELECT provenance_id FROM recommendation_edges))", [], |r| r.get::<_, bool>(0))?;
    if missing || orphan {
        return Err(invalid("静态边字典引用不完整"));
    }
    let mut bindings = db.prepare("SELECT asset_hashes FROM recommendation_edge_bindings")?;
    let mut rows = bindings.query([])?;
    while let Some(row) = rows.next()? {
        let raw: String = row.get(0)?;
        let assets: BTreeMap<String, String> = serde_json::from_str(&raw)?;
        if serde_json::to_string(&assets)? != raw {
            return Err(invalid("静态边素材绑定没有使用规范 JSON"));
        }
    }
    let mut seen = BTreeSet::new();
    let mut stmt = db.prepare(&format!("SELECT {EDGE_COLUMNS} {COMPACT_JOINS}"))?;
    for edge in stmt.query_map([], |r| read_compact(r, 0))? {
        let edge = edge?;
        validate_edge(&edge)?;
        if !seen.insert((edge.source_key, edge.source_scope, edge.target_key, edge.target_scope)) {
            return Err(invalid("静态边逻辑身份重复"));
        }
    }
    Ok(())
}


#[test]
fn reverse_lookup_preserves_all_target_bindings_and_scopes(){
    let db=Connection::open_in_memory().unwrap();
    create_compact(&db).unwrap();
    db.execute_batch("CREATE TABLE questions(id INTEGER PRIMARY KEY,source_key TEXT UNIQUE);
        INSERT INTO questions VALUES(1,'source');
        INSERT INTO recommendation_edge_provenances VALUES(1,'test');
        INSERT INTO recommendation_edge_bindings VALUES
            (1,'source','a','{}'),(2,'target','b','{}'),(3,'target','c','{}'),(4,'other','d','{}');
        INSERT INTO recommendation_edges VALUES
            (1,'whole',2,'whole','reject','','','',1),
            (1,'part',3,'part','reject','','','',1),
            (1,'part',4,'part','reject','','','',1);").unwrap();
    assert!(reverse_rejects(&db,2,"empty").unwrap().is_empty());
    let mut wanted=all_edges(&db,2).unwrap().into_iter().filter(|e|e.target_key=="target").collect::<Vec<_>>();
    let mut actual=reverse_rejects(&db,2,"target").unwrap().into_iter().map(|(_,e)|e).collect::<Vec<_>>();
    wanted.sort_by_key(|e|e.target_digest.clone());
    actual.sort_by_key(|e|e.target_digest.clone());
    assert_eq!(actual,wanted);
    assert_eq!(actual.len(),2);
}
