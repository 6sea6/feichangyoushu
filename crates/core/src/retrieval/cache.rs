//! Rebuildable read caches. File identity and journal change sequence are checked on every hit;
//! neither a TTL nor the filename's claimed SHA is evidence of unchanged bytes.
use super::{StoredProfile, hash, invalid};
use crate::CoreError;
use rusqlite::Connection;
use serde_json::Value;
use std::{collections::{BTreeMap,HashMap}, fs::File, io::Read, path::{Path,PathBuf}, sync::{Arc,LazyLock,Mutex}};

type DigestValue=(String,BTreeMap<String,String>);
type ProfileRows=Arc<Vec<(i64,Value,StoredProfile<Arc<super::Profile>>,String)>>;
#[derive(Clone,PartialEq,Eq)]
struct Stamp(Vec<u64>);

#[cfg(windows)]
fn stamp(file:&File)->Result<Stamp,CoreError>{
    use std::os::windows::io::AsRawHandle;
    #[repr(C)] #[derive(Default)]
    struct Basic { created:i64, accessed:i64, written:i64, changed:i64, attributes:u32 }
    #[repr(C)] #[derive(Default)]
    struct Identity { volume:u64, id:[u8;16] }
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(handle:*mut std::ffi::c_void,class:i32,info:*mut std::ffi::c_void,size:u32)->i32;
        fn DeviceIoControl(handle:*mut std::ffi::c_void,code:u32,input:*const std::ffi::c_void,input_size:u32,output:*mut std::ffi::c_void,output_size:u32,returned:*mut u32,overlapped:*mut std::ffi::c_void)->i32;
    }
    let mut basic=Basic::default();let mut identity=Identity::default();
    // Windows FILE_BASIC_INFO includes ChangeTime, unlike std::modified(). An in-place
    // rewrite that restores LastWriteTime still invalidates this stamp.
    let ok=unsafe {GetFileInformationByHandleEx(file.as_raw_handle(),0,(&mut basic as *mut Basic).cast(),std::mem::size_of::<Basic>() as u32)!=0 && GetFileInformationByHandleEx(file.as_raw_handle(),18,(&mut identity as *mut Identity).cast(),std::mem::size_of::<Identity>() as u32)!=0};
    if !ok {return Err(std::io::Error::last_os_error().into());}
    // Timestamp granularity can merge successive equal-length writes. NTFS's file
    // USN changes even then; unsupported filesystems must hash rather than guess.
    let versions=[2u16,2u16];let mut record=[0u8;1024];let mut returned=0u32;
    let ok=unsafe {DeviceIoControl(file.as_raw_handle(),0x000900eb,versions.as_ptr().cast(),4,record.as_mut_ptr().cast(),record.len() as u32,&mut returned,std::ptr::null_mut())};
    if ok==0 || returned<32 || u16::from_le_bytes(record[4..6].try_into().unwrap())!=2 {
        return Err(invalid("题图文件系统缺少可靠变更序号，改用完整摘要"));
    }
    let usn=u64::from_le_bytes(record[24..32].try_into().unwrap());
    // Basic attributes and the live USN already came from this deny-write handle.
    // Do not ask std::metadata to issue a duplicate FileAllInformation query.
    if basic.attributes & (0x400|0x10)!=0 {return Err(invalid("题图不是普通文件"));}
    Ok(Stamp(vec![basic.created as u64,basic.written as u64,basic.changed as u64,identity.volume,u64::from_le_bytes(identity.id[..8].try_into().unwrap()),u64::from_le_bytes(identity.id[8..].try_into().unwrap()),usn]))
}
#[cfg(unix)]
fn stamp(file:&File)->Result<Stamp,CoreError>{
    use std::os::unix::fs::MetadataExt;
    let m=file.metadata()?;if !m.is_file(){return Err(invalid("题图不是普通文件"));}
    Ok(Stamp(vec![m.dev(),m.ino(),m.len(),m.mtime() as u64,m.mtime_nsec() as u64,m.ctime() as u64,m.ctime_nsec() as u64]))
}
#[cfg(not(any(windows,unix)))]
fn stamp(_: &File)->Result<Stamp,CoreError>{Err(invalid("文件变更标识不可用"))}
fn open(path:&Path)->Result<File,CoreError>{
    #[cfg(not(windows))] {
        let m=std::fs::symlink_metadata(path)?;
        if m.file_type().is_symlink(){return Err(invalid("题图不可为符号链接"));}
    }
    // Windows opens the reparse point itself, then checks attributes on that
    // same handle. A pre-open path stat is redundant and has a race window.
    let mut options=std::fs::OpenOptions::new(); options.read(true);
    #[cfg(windows)] { use std::os::windows::fs::OpenOptionsExt;options.share_mode(1).custom_flags(0x00200000); }
    let file=options.open(path)?;
    let metadata=file.metadata()?;
    if !metadata.is_file() {return Err(invalid("题图不是普通文件"));}
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 !=0 {return Err(invalid("题图不可为重解析点"));}
    }
    Ok(file)
}
static ASSETS:LazyLock<Mutex<HashMap<PathBuf,(Stamp,String)>>> = LazyLock::new(||Mutex::new(HashMap::new()));
static DIGESTS:LazyLock<Mutex<HashMap<String,DigestValue>>> = LazyLock::new(||Mutex::new(HashMap::new()));
/// A single read operation holds the common asset directory chain once. Each leaf
/// still gets a fresh non-reparse, deny-write/delete handle and a current USN.
/// This is a scoped guard, not a persistent/cross-process freshness cache.
pub(super) struct AssetBatch { root:PathBuf, _guard:crate::archive::DirectoryGuard }
impl AssetBatch {
    pub(super) fn new(root:&Path)->Result<Self,CoreError>{
        Ok(Self{root:root.to_owned(),_guard:crate::archive::guard_directories(root).map_err(|e|invalid(e.to_string()))?})
    }
    pub(super) fn hash(&self,name:&str)->Result<String,CoreError>{
        crate::course_validation::asset_name(&format!("assets/{name}"),false)?;
        hash_guarded(&self.root.join(name))
    }
}
pub(super) fn asset_hash(path:&Path)->Result<String,CoreError>{
    let _guard=crate::archive::guard_directories(path.parent().ok_or_else(||invalid("素材父目录缺失"))?).map_err(|e|invalid(e.to_string()))?;
    hash_guarded(path)
}
fn hash_guarded(path:&Path)->Result<String,CoreError>{
    let mut file=open(path)?;let before=stamp(&file).ok();
    if let Some(ref version)=before {
        if let Some((old,h))=ASSETS.lock().unwrap().get(path) { if old==version {return Ok(h.clone());} }
    }
    let mut bytes=vec![];file.read_to_end(&mut bytes)?;let h=hash(bytes);
    if let Some(before)=before {
        if stamp(&file).ok().as_ref()!=Some(&before){return Err(invalid("读取题图时内容发生变化，请重试"));}
        let mut cache=ASSETS.lock().unwrap();if cache.len()>8192 {cache.clear();}cache.insert(path.to_owned(),(before,h.clone()));
    }
    Ok(h)
}
pub(super) fn digest_key(htmls:&[&str],assets:&Path)->String{
    hash(serde_json::to_vec(&(assets.to_string_lossy(),htmls)).unwrap())
}
pub(super) fn cached_digest(key:&str,assets:&Path)->Option<DigestValue>{
    let value=DIGESTS.lock().unwrap().get(key)?.clone();
    for (name,expected) in &value.1 {
        let file=assets.join(name.strip_prefix("/assets/")?);
        if asset_hash(&file).ok().as_ref()!=Some(expected){return None;}
    }
    Some(value)
}
pub(super) fn store_digest(key:String,_assets:&Path,value:&DigestValue){
    let mut cache=DIGESTS.lock().unwrap();if cache.len()>8192{cache.clear();}cache.insert(key,value.clone());
}
type RowKey=(usize,String);
#[derive(Default)]
struct RowCache {
    evidence:Option<(u64,i64,Arc<crate::practice_matching::EvidenceRows>)>,
    generation:u64,
    snapshot:Option<(u64,i64,ProfileRows)>,
}
static ROWS:LazyLock<Mutex<HashMap<RowKey,RowCache>>> = LazyLock::new(||Mutex::new(HashMap::new()));
fn row_key(db:&Connection)->Result<RowKey,CoreError>{
    let path:String=db.query_row("SELECT file FROM pragma_database_list WHERE name='main'",[],|r|r.get(0))?;
    // Only an identity key; no access through the raw handle.
    Ok((unsafe{db.handle()} as usize,path))
}
pub(super) fn clear(db:&Connection)->Result<(),CoreError>{
    let k=row_key(db)?;
    ROWS.lock().unwrap().remove(&k);
    Ok(())
}

// Each connection owns its generation. SQLite update hooks also see writes
// inside transactions, so a rollback may cost a miss but cannot publish stale rows.
pub(super) fn track(db:&Connection)->Result<(),CoreError>{
    let key=row_key(db)?;
    clear(db)?;
    db.update_hook(Some(move |_:rusqlite::hooks::Action, _: &str, table:&str, _:i64| {
        if matches!(table,"question_documents"|"question_geometry"|"question_features"|"question_clusters"|"cluster_members"|"cluster_quotient_edges"|"practice_materials"|"questions"|"retrieval_profiles"|"recommendation_edges"|"recommendation_edge_bindings"|"recommendation_feedback"|"solution_drafts") {
            if let Some(entry)=ROWS.lock().unwrap().get_mut(&key){
                entry.generation=entry.generation.wrapping_add(1);
            }
        }
    }));
    Ok(())
}
use crate::practice_matching::EvidenceRows;
pub(crate) fn evidence(db:&Connection,load:impl FnOnce()->Result<EvidenceRows,CoreError>)->Result<Arc<EvidenceRows>,CoreError>{
    if unsafe{rusqlite::ffi::sqlite3_txn_state(db.handle(),c"main".as_ptr())}==2 {return load().map(Arc::new);}
    let key=row_key(db)?;
    let version:i64=db.query_row("PRAGMA data_version",[],|r|r.get(0))?;
    if let Some(entry)=ROWS.lock().unwrap().get(&key)
        && let Some((generation,v,rows))=&entry.evidence
        && *generation==entry.generation && *v==version {return Ok(rows.clone());}
    let rows=Arc::new(load()?);
    if let Some(entry)=ROWS.lock().unwrap().get_mut(&key){
        entry.evidence=Some((entry.generation,version,rows.clone()));
    }
    Ok(rows)
}
pub(super) fn profile_rows(db:&Connection)->Result<ProfileRows,CoreError>{
    let key=row_key(db)?;
    let writing=unsafe{rusqlite::ffi::sqlite3_txn_state(db.handle(),c"main".as_ptr())}==2;
    let version:i64=db.query_row("PRAGMA data_version",[],|r|r.get(0))?;
    if !writing && let Some(entry)=ROWS.lock().unwrap().get(&key)
        && let Some((generation,v,rows))=&entry.snapshot
        && *generation==entry.generation && *v==version {return Ok(rows.clone());}
    // Only source markup is needed for binding; do not repeatedly decode catalog,
    // answer and duplicated authored-layout payloads on a cold recommendation.
    let mut query=db.prepare("SELECT q.id,json_object('pages',json_extract(q.payload,'$.pages'),'stem_html',json_extract(q.payload,'$.stem_html')),p.payload FROM questions q JOIN retrieval_profiles p ON p.id=q.source_key")?;
    let mut rows=vec![];
    for row in query.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?{
        let (id,q,p)=row?;
        let mut q:Value=serde_json::from_str(&q)?;
        crate::hydrate_stem_html(&mut q);
        let basis=super::source_basis(&q);
        let mut stored:StoredProfile=serde_json::from_str(&p)?;
        // This cache is only a read projection for matching. Full drafts, facts
        // and authoring evidence remain in the business tables and review API.
        stored.profile.entities.clear();stored.profile.facts.clear();
        stored.profile.reasons.clear();stored.profile.provenance.clear();
        stored.profile.solution_draft=None;
        for part in &mut stored.profile.parts {for route in &mut part.routes {
            route.support_steps.clear();route.checks.clear();route.facts.clear();route.action_evidence.clear();
        }}
        let StoredProfile{profile,state,source_basis,canonical_digest}=stored;
        rows.push((id,q,StoredProfile{profile:Arc::new(profile),state,source_basis,canonical_digest},basis));
    }
    let rows=Arc::new(rows);
    if !writing {
        let mut cache=ROWS.lock().unwrap();
        if cache.len()>16 {cache.clear();}
        let entry=cache.entry(key).or_default();
        entry.snapshot=Some((entry.generation,version,rows.clone()));
    }
    Ok(rows)
}

#[test]
fn jobs_do_not_invalidate_profiles_but_question_changes_do(){
    let root=tempfile::tempdir().unwrap();
    let ws=crate::Workspace::open(crate::WorkspaceConfig::new(root.path().join("workspace")).unwrap()).unwrap();
    let first=profile_rows(&ws.connection().unwrap()).unwrap();
    let task=ws.task_create("export",serde_json::json!({})).unwrap();
    ws.task_update(task["task_id"].as_str().unwrap(),"running","test",1,true,None).unwrap();
    let mut db=ws.connection().unwrap();
    assert!(Arc::ptr_eq(&first,&profile_rows(&db).unwrap()));
    let tx=db.transaction().unwrap();
    tx.execute("INSERT INTO questions(source_key,payload) VALUES('test','{}')",[]).unwrap();
    assert!(!Arc::ptr_eq(&first,&profile_rows(&tx).unwrap()));
    tx.rollback().unwrap();
    assert!(!Arc::ptr_eq(&first,&profile_rows(&db).unwrap()));
}
