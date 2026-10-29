//! Opt-in synthetic transfer benchmark; never opens an existing workspace.
use math_bank_core::{CoreError, Workspace, WorkspaceConfig, archive::AbsoluteFile,
    course_import::CourseImports, course_package::CourseBinaryValidator};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs::File, io::{Read, Write}, path::Path, time::Instant};

struct NoBinaries;
impl CourseBinaryValidator for NoBinaries {
    fn validate_asset(&self, _: &str, _: File) -> Result<(), CoreError> {
        panic!("The synthetic benchmark has no assets")
    }
    fn validate_original(&self, _: &str, _: File) -> Result<(), CoreError> {
        panic!("The synthetic benchmark has no originals")
    }
}
fn manifest(count: usize, partial: bool) -> Value {
    let ids: Vec<usize> = if partial {vec![count / 2]} else {(0..count).collect()};
    let body = "<p>已知两个数的和与差，求这两个数，并写出完整的推导过程。</p>".repeat(12);
    json!({"format":"math-bank-course","version":3,
        "course":{"id":"synthetic-transfer","title":"独立性能样本","revision":if partial {2} else {1}},
        "chapters":[{"id":"ch","title":"章","lessons":[{"id":"lesson","title":"课时","sections":[{
            "id":"section","title":"解答题","question_ids":ids.iter().map(|id|format!("q{id}")).collect::<Vec<_>>()
        }]}]}],
        "questions":ids.iter().map(|id|json!({"id":format!("q{id}"),"source_key":format!("course:synthetic-transfer:q{id}"),"number":id.to_string(),
            "pages":[{"id":format!("p{id}"),"html":format!("{body}<p>条件 {}。</p>",if partial {"修订".into()} else {id.to_string()})}],
            "knowledge":["方程"],"methods":["代入"],"difficulty":3})).collect::<Vec<_>>(),
        "assets":[],"originals":[]})
}
fn package(path: &Path, manifest: &Value) {
    let mut zip=zip::ZipWriter::new(File::create(path).unwrap());
    zip.start_file("manifest.json",zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
    serde_json::to_writer(&mut zip,manifest).unwrap();
    zip.finish().unwrap();
}
fn preview(imports:&CourseImports,workspace:&Workspace,path:&Path)->(Value,Value){
    let started=Instant::now();let mut stages=Vec::new();let mut previous=0;
    let result=imports.preview_with_progress(workspace,&mut AbsoluteFile::open(path).unwrap(),&NoBinaries,||false,&mut|stage,percent|{
        if percent!=previous {stages.push(json!({"stage":stage,"progress":percent,"seconds":started.elapsed().as_secs_f64()}));previous=percent;}
    }).unwrap();
    (result,json!(stages))
}
fn sample(count:usize)->Value{
    let isolated=tempfile::tempdir().unwrap();
    let workspace=Workspace::open(WorkspaceConfig::new(isolated.path().join("workspace")).unwrap()).unwrap();
    let staging=isolated.path().join("staging");std::fs::create_dir(&staging).unwrap();
    let imports=CourseImports::new(&staging).unwrap();
    let full=isolated.path().join("full.zip");package(&full,&manifest(count,false));
    let partial=isolated.path().join("partial.zip");package(&partial,&manifest(count,true));
    let mut timing=serde_json::Map::new();
    let start=Instant::now();let (first,first_stages)=preview(&imports,&workspace,&full);timing.insert("new_preview".into(),start.elapsed().as_secs_f64().into());
    assert_eq!(first["counts"]["new"],count);
    let start=Instant::now();let saved=imports.apply(&workspace,first["preview_id"].as_str().unwrap(),&[],||false).unwrap();timing.insert("first_apply".into(),start.elapsed().as_secs_f64().into());assert_eq!(saved["new"],count);
    let start=Instant::now();let (repeat,_)=preview(&imports,&workspace,&full);timing.insert("repeat_preview".into(),start.elapsed().as_secs_f64().into());assert_eq!(repeat["counts"]["unchanged"],count);imports.cancel(repeat["preview_id"].as_str().unwrap()).unwrap();
    let start=Instant::now();let (patch,partial_stages)=preview(&imports,&workspace,&partial);timing.insert("partial_preview".into(),start.elapsed().as_secs_f64().into());assert_eq!(patch["counts"]["updated"],1);
    let structure_hash=math_bank_core::course_merge::baseline(&patch["structure"]).unwrap();
    let start=Instant::now();let updated=imports.apply(&workspace,patch["preview_id"].as_str().unwrap(),&[],||false).unwrap();timing.insert("partial_apply".into(),start.elapsed().as_secs_f64().into());assert_eq!(updated["updated"],1);
    let output=isolated.path().join("export.zip");
    let start=Instant::now();let exported=workspace.library_export(&output,&NoBinaries,||false).unwrap();timing.insert("library_export".into(),start.elapsed().as_secs_f64().into());assert_eq!(exported["count"],count);
    let mut zip=zip::ZipArchive::new(File::open(&output).unwrap()).unwrap();let mut bytes=vec![];zip.by_name("manifest.json").unwrap().read_to_end(&mut bytes).unwrap();
    let hash=hex::encode(Sha256::digest(&bytes));
    json!({"questions":count,"seconds":timing,"first_stages":first_stages,"partial_stages":partial_stages,
        "export_manifest_sha256":hash,"partial_structure_sha256":structure_hash,"zip_bytes":exported["bytes"]})
}
fn main(){
    let output=std::env::args_os().nth(1).expect("Explicit new output JSON path is required");
    let mut file=std::fs::OpenOptions::new().write(true).create_new(true).open(output).unwrap();
    let mut samples=vec![];
    let single=std::env::args().nth(2).map(|value|value.parse::<usize>().expect("Positive question count")).filter(|count|*count>0);
    let sizes=single.map(|count|vec![count]).unwrap_or_else(||vec![200,1600]);
    for count in sizes{for run in 0..if single.is_some(){1}else{3}{let result=sample(count);println!("questions={count} run={run} {}",result["seconds"]);samples.push(result);}}
    let result=json!({"scope":"synthetic text-only packages; normal core preview/apply/library-export; no native binary decoding or document rendering","profile":"debug","samples":samples});
    serde_json::to_writer_pretty(&mut file,&result).unwrap();file.flush().unwrap();
}
