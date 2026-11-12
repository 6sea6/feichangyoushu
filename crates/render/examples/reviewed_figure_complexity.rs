//! Metadata-only, source-verified figure complexity maintenance and HTML preview.
//! Uses normal Workspace validation, optimistic revision checks and atomic updates.
use math_bank_core::{Workspace,WorkspaceConfig,QuestionPatch};
use math_bank_core::export_input::{ExportRequest,ExportSource,ExportFormat};
use math_bank_render::{ExportFonts,validate_workspace_asset};
use math_bank_render::classroom::{ClassroomDocument,ClassroomAsset,classroom_html};
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use std::{path::{Path,PathBuf},io::Write,collections::HashMap};
fn fresh(path:&Path,bytes:&[u8])->Result<(),Box<dyn std::error::Error>>{
    std::fs::OpenOptions::new().create_new(true).write(true).open(path)?.write_all(bytes)?;Ok(())
}
fn main()->Result<(),Box<dyn std::error::Error>>{
    let args=std::env::args().skip(1).collect::<Vec<_>>();let apply=args.first().map(String::as_str)==Some("--apply");
    if !matches!(args.first().map(String::as_str),Some("--preview"|"--apply"))||args.len()!=if apply{6}else{5}{return Err("Expected --preview workspace plan NEW-report NEW-html, or --apply workspace plan NEW-backup NEW-report NEW-html".into());}
    let paths=args[1..].iter().map(PathBuf::from).collect::<Vec<_>>();
    if paths.iter().any(|p|!p.is_absolute())||paths[2..].iter().any(|p|p.exists()){return Err("Use absolute inputs and new outputs".into());}
    let w=Workspace::open(WorkspaceConfig::new(&paths[0])?)?;
    let plan:Value=serde_json::from_slice(&std::fs::read(&paths[1])?)?;let mut patches=vec![];let mut preview=vec![];
    let mut levels=HashMap::<String,String>::new();
    for item in plan["questions"].as_array().ok_or("Missing questions")?{
        let before=&item["before"];let id=before["id"].as_i64().ok_or("Missing question id")?;
        if w.question_get(id)?!=*before{return Err(format!("Question {id} changed since review").into());}
        let mut old_plan=before["print_layout"].clone();let next=&item["print_layout"];
        let old=old_plan["figures"].as_array_mut().ok_or("Missing original figures")?;
        let figures=next["figures"].as_array().ok_or("Missing new figures")?;
        if old.len()!=figures.len(){return Err("Figure count changed".into());}
        for (old,new) in old.iter_mut().zip(figures){
            let level=new["complexity"].as_str().filter(|s|["simple","standard","complex"].contains(s)).ok_or("Invalid complexity")?;
            old["complexity"]=level.into();
            if old!=new{return Err("Only figure complexity may change".into());}
            let instance=new["id"].as_str().ok_or("Missing figure identity")?;
            let source=before["course_layout"].as_array().into_iter().flatten().flat_map(|p|p["figures"].as_array().into_iter().flatten()).find(|f|f["id"]==instance).and_then(|f|f["src"].as_str()).ok_or("Unknown figure source")?;
            if levels.insert(source.into(),level.into()).is_some_and(|previous|previous!=level){return Err("Identical assets have conflicting complexity".into());}
        }
        if old_plan!=*next{return Err("Other print metadata changed".into());}
        let mut after=before.clone();after["print_layout"]=next.clone();
        if before["print_layout"]!=*next{
            let changes=json!({"print_layout":next}).as_object().unwrap().clone();
            let mut normalized=math_bank_core::question_edit::normalize_question_edit(before,&changes,&paths[0].join("assets"))?;
            for key in ["reviewed","answer_reviewed","transcription_status","transcription"]{if let Some(value)=before.get(key){normalized[key]=value.clone();}else{normalized.as_object_mut().unwrap().remove(key);}}
            if normalized!=after{return Err(format!("Normal edit would change non-complexity fields in {id}").into());}
            patches.push(QuestionPatch{id,expected_revision:before["revision"].as_i64().unwrap_or(1),changes});
        }
        preview.push(after);
    }
    // Every affected crop is bound to immutable, content-addressed source bytes.
    for source in levels.keys(){
        let name=source.strip_prefix("/assets/").filter(|s|!s.contains(['/', '\\'])).ok_or("Invalid managed source")?;
        let raw=std::fs::read(paths[0].join("assets").join(name))?;
        if name.split('.').next()!=Some(hex::encode(Sha256::digest(&raw)).as_str()){return Err("Asset content address differs".into());}
        validate_workspace_asset(&raw,source.trim_start_matches('/'))?;
    }
    // Render before committing, so validation/export failures cannot publish a partial batch.
    let request=ExportRequest{source:ExportSource::Catalog{question_ids:preview.iter().map(|q|q["id"].as_i64().unwrap()).collect()},format:ExportFormat::Html,teacher:false,title:Some("历史题图关联复核".into()),settings:None};
    let mut input=w.export_input(&request)?;input.questions=preview;
    let fonts=ExportFonts::bundled(Path::new(plan["font_directory"].as_str().ok_or("Missing fonts")?))?;
    let document=ClassroomDocument::from_input(&input,"reviewed-crop-maintenance-v1","historical-figure-review")?;
    let html=classroom_html(&document,&fonts,&mut |src|{
        let raw=std::fs::read(paths[0].join(src.trim_start_matches('/')))?;
        let a=validate_workspace_asset(&raw,src.trim_start_matches('/'))?;
        Ok(ClassroomAsset{bytes:raw,mime:if src.ends_with(".svg"){"image/svg+xml"}else{"image/png"}.into(),width:a.width as f64,height:a.height as f64})
    })?;
    if apply{w.backup_base_database(&paths[2])?;w.questions_update_preserving_review(&patches)?;}
    let report=&paths[if apply{3}else{2}];let html_path=&paths[if apply{4}else{3}];
    let questions=if apply{input.questions.iter().map(|q|w.question_get(q["id"].as_i64().unwrap())).collect::<Result<Vec<_>,_>>()?}else{input.questions};
    fresh(html_path,html.as_bytes())?;
    fresh(report,&serde_json::to_vec_pretty(&json!({"applied":apply,"changed_questions":patches.len(),"assets":levels.len(),"questions":questions,"html":html_path}))?)?;
    println!("{}",json!({"applied":apply,"changed_questions":patches.len(),"reviewed_assets":levels.len(),"html":html_path}));Ok(())
}
