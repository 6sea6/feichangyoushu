//! Preview/apply a reviewed crop batch through the normal Workspace service.
//! Never writes SQL, overwrites original assets, or generates print formats.
use math_bank_core::{Workspace,WorkspaceConfig,QuestionPatch};
use math_bank_core::export_input::{ExportRequest,ExportSource,ExportFormat};
use math_bank_render::{ExportFonts,validate_workspace_asset};
use math_bank_render::classroom::{ClassroomDocument,ClassroomAsset,classroom_html};
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use std::{path::{Path,PathBuf},io::Write};
fn asset_path(root:&Path,uri:&str)->Result<PathBuf,Box<dyn std::error::Error>>{
    let name=uri.strip_prefix("/assets/").ok_or("Only managed assets are allowed")?;
    if name.contains(['/', '\\'])||name.len()<68{return Err("Invalid managed asset name".into());}Ok(root.join("assets").join(name))
}
fn fresh(path:&Path,data:&[u8])->Result<(),Box<dyn std::error::Error>>{
    let mut f=std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;f.write_all(data)?;Ok(())
}
fn main()->Result<(),Box<dyn std::error::Error>>{
    let args=std::env::args().skip(1).collect::<Vec<_>>();
    let apply=args.first().map(String::as_str)==Some("--apply");
    if !matches!(args.first().map(String::as_str),Some("--preview"|"--apply"))||args.len()!=if apply{6}else{5}{return Err("Expected --preview workspace plan NEW-report NEW-html, or --apply workspace plan NEW-backup NEW-report NEW-html".into());}
    let paths=args[1..].iter().map(PathBuf::from).collect::<Vec<_>>();
    if paths.iter().any(|p|!p.is_absolute())||paths[2..].iter().any(|p|p.exists()){return Err("Use absolute inputs and NEW output paths".into());}
    let(root,plan_path)=(&paths[0],&paths[1]);let report_path=&paths[if apply{3}else{2}];let html_path=&paths[if apply{4}else{3}];
    let plan:Value=serde_json::from_slice(&std::fs::read(plan_path)?)?;
    let review:Vec<Value>=serde_json::from_slice(&std::fs::read(plan["review_assets"].as_str().ok_or("Missing review registry")?)?)?;
    let w=Workspace::open(WorkspaceConfig::new(root)?)?;
    let mut patches=vec![];
    for q in plan["questions"].as_array().ok_or("Missing questions")?{
        let patch:QuestionPatch=serde_json::from_value(q["patch"].clone())?;let before=w.question_get(patch.id)?;
        if before!=q["before"]{return Err(format!("Question {} changed after review; no database writes",patch.id).into());}patches.push(patch);
    }
    let mut verified=vec![];let mut pending=vec![];
    for a in plan["assets"].as_array().ok_or("Missing assets")?{
        let id=a["id"].as_str().ok_or("Missing asset id")?;let entry=review.iter().find(|x|x["id"]==id).ok_or("Missing review entry")?;
        let path=PathBuf::from(a["path"].as_str().ok_or("Missing candidate path")?);
        if !path.is_absolute()||entry["candidate"]!=a["path"]||entry["selfCheck"]!="passed"||entry["checkedRevision"]!=entry["candidateRevision"]{return Err("Current candidate self-check is missing or differs from the plan".into());}
        if apply&&(entry["userApproval"]!="approved"||entry["approvedRevision"]!=entry["candidateRevision"]){return Err(format!("Candidate {id} needs actual user approval before publication").into());}
        let raw=std::fs::read(&path)?;let uri=a["src"].as_str().ok_or("Missing candidate URI")?;
        if uri!=format!("/assets/{}.png",hex::encode(Sha256::digest(&raw))){return Err("Candidate content address differs".into());}
        let source_uri=a["source"].as_str().ok_or("Missing original URI")?;let source=std::fs::read(asset_path(root,source_uri)?)?;
        let original=validate_workspace_asset(&source,source_uri.trim_start_matches('/'))?;let candidate=validate_workspace_asset(&raw,uri.trim_start_matches('/'))?;
        if original.icc_profile_sha256!=candidate.icc_profile_sha256{return Err("Crop changed ICC profile".into());}
        let box_values=a["crop"].as_array().filter(|a|a.len()==4).ok_or("Missing crop rectangle")?;
        let values=box_values.iter().map(|v|v.as_u64().and_then(|x|u32::try_from(x).ok()).ok_or("Crop coordinates must be integers")).collect::<Result<Vec<_>,_>>()?;
        let(l,t,r,b)=(values[0],values[1],values[2],values[3]);
        if r<=l||b<=t||r>original.width||b>original.height{return Err("Crop rectangle is out of bounds".into());}
        let source_image=image::load_from_memory(&source)?;let crop=source_image.crop_imm(l,t,r-l,b-t).to_rgba8();let target=image::load_from_memory(&raw)?.to_rgba8();
        if crop!=target{return Err(format!("Retained pixels changed in {id}").into());}
        let target_path=asset_path(root,uri)?;
        if target_path.exists(){if std::fs::read(&target_path)?!=raw{return Err("Existing immutable asset differs".into());}}
        else{pending.push((target_path,raw));}
        verified.push(json!({"id":id,"src":uri,"source":source_uri,"source_size":[original.width,original.height],"crop":a["crop"],"retained_rgba_equal":true,"icc_equal":true,"revision":entry["candidateRevision"]}));
    }
    for patch in &patches{
        for split in patch.changes["figure_splits"].as_array().ok_or("Missing crop instructions")?{
            for part in split["parts"].as_array().ok_or("Missing crop parts")?{
                if !verified.iter().any(|a|a["src"]==part["src"]&&a["source"]==split["src"]&&a["source_size"]==split["source_size"]&&a["crop"]==part["crop"]){return Err("Figure patch is not bound to the reviewed original crop".into());}
            }
        }
    }
    // All identity/pixel/approval checks precede new content-addressed files.
    // Failed DB transactions can leave only unreferenced immutable crop files.
    for (path,raw) in &pending{fresh(path,raw)?;}
    let mut updated=patches.iter().map(|p|w.preview_figure_splits(p)).collect::<Result<Vec<_>,_>>()?;
    if apply{w.backup_base_database(&paths[2])?;updated=w.questions_split_figures(&patches)?;}
    let request=ExportRequest{source:ExportSource::Catalog{question_ids:patches.iter().map(|p|p.id).collect()},format:ExportFormat::Html,teacher:false,title:Some("历史题图关联复核".into()),settings:None};
    let mut input=w.export_input(&request)?;input.questions=updated.clone();
    let fonts_dir=PathBuf::from(plan["font_directory"].as_str().ok_or("Missing explicit font directory")?);
    let fonts=ExportFonts::bundled(&fonts_dir)?;
    let document=ClassroomDocument::from_input(&input,"reviewed-crop-maintenance-v1","historical-figure-review")?;
    let html=classroom_html(&document,&fonts,&mut |src|{
        let raw=std::fs::read(asset_path(root,src).map_err(|e|math_bank_render::RenderError::Invalid(e.to_string()))?)?;
        let a=validate_workspace_asset(&raw,src.trim_start_matches('/'))?;
        let mime=if src.ends_with(".png"){"image/png"}else if src.ends_with(".webp"){"image/webp"}else if src.ends_with(".svg"){"image/svg+xml"}else{return Err(math_bank_render::RenderError::Invalid("Unsupported crop preview asset".into()));};
        Ok(ClassroomAsset{bytes:raw,mime:mime.into(),width:a.width as f64,height:a.height as f64})
    })?;
    fresh(html_path,html.as_bytes())?;
    fresh(report_path,&serde_json::to_vec_pretty(&json!({"applied":apply,"assets":verified,"questions":updated,"html":html_path}))?)?;
    println!("{}",json!({"applied":apply,"questions":patches.len(),"assets":verified.len(),"html":html_path,"report":report_path}));Ok(())
}
