//! Apply reviewed caption-only asset replacements through the atomic Workspace
//! service, and produce classroom HTML only. Originals are never overwritten.
use math_bank_core::export_input::{ExportFormat, ExportRequest, ExportSource};
use math_bank_core::{QuestionPatch, Workspace, WorkspaceConfig};
use math_bank_render::classroom::{ClassroomAsset, ClassroomDocument, classroom_html};
use math_bank_render::{ExportFonts, validate_workspace_asset};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

fn path(root: &Path, uri: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let name = uri
        .strip_prefix("/assets/")
        .filter(|s| !s.contains(['/', '\\']) && s.len() >= 68)
        .ok_or("Managed asset required")?;
    Ok(root.join("assets").join(name))
}
fn fresh(path: &Path, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(bytes)?;
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let apply = args.first().map(String::as_str) == Some("--apply");
    let original = args.first().map(String::as_str) == Some("--original");
    if !matches!(
        args.first().map(String::as_str),
        Some("--preview" | "--apply" | "--original")
    ) || args.len() != if apply { 6 } else { 5 }
    {
        return Err("--preview/--original root plan NEW-report NEW-html | --apply root plan NEW-backup NEW-report NEW-html".into());
    }
    let paths = args[1..].iter().map(PathBuf::from).collect::<Vec<_>>();
    if paths.iter().any(|p| !p.is_absolute()) || paths[2..].iter().any(|p| p.exists()) {
        return Err("Absolute inputs and fresh outputs required".into());
    }
    let (root, plan_path) = (&paths[0], &paths[1]);
    let report = &paths[if apply { 3 } else { 2 }];
    let html_path = &paths[if apply { 4 } else { 3 }];
    let plan: Value = serde_json::from_slice(&std::fs::read(plan_path)?)?;
    if plan["authorization"].as_str().is_none_or(str::is_empty) {
        return Err("Explicit authorisation scope required".into());
    }
    let workspace = Workspace::open(WorkspaceConfig::new(root)?)?;
    let mut patches = vec![];
    let mut already = vec![];
    for q in plan["questions"].as_array().ok_or("Missing questions")? {
        if original {
            continue;
        }
        let patch: QuestionPatch = serde_json::from_value(q["patch"].clone())?;
        let current = workspace.question_get(patch.id)?;
        if current == q["before"] {
            patches.push(patch);
            continue;
        }
        let mut repeated = patch.clone();
        repeated.expected_revision = current["revision"]
            .as_i64()
            .ok_or("Missing current revision")?;
        if current["source_key"] == q["before"]["source_key"]
            && workspace.preview_external_figure_captions(&repeated)? == current
        {
            already.push(patch.id);
            continue;
        }
        return Err(format!("Question {} changed since review; batch stopped", patch.id).into());
    }
    let mut verified = vec![];
    let mut pending = vec![];
    for a in plan["assets"].as_array().ok_or("Missing assets")? {
        let candidate = PathBuf::from(a["path"].as_str().ok_or("Missing candidate")?);
        if !candidate.is_absolute() {
            return Err("Absolute candidate required".into());
        }
        let raw = std::fs::read(candidate)?;
        let digest = hex::encode(Sha256::digest(&raw));
        if apply && a["self_check_sha256"] != digest {
            return Err("Final candidate must have a matching visual self-check".into());
        }
        let uri = a["src"].as_str().ok_or("Missing target URI")?;
        let source_uri = a["source"].as_str().ok_or("Missing source URI")?;
        if uri != format!("/assets/{digest}.png") {
            return Err("Target address mismatch".into());
        }
        let source = std::fs::read(path(root, source_uri)?)?;
        if hex::encode(Sha256::digest(&source))
            != a["source_sha256"].as_str().ok_or("Missing source hash")?
        {
            return Err("Source bytes changed".into());
        }
        let old = validate_workspace_asset(&source, source_uri.trim_start_matches('/'))?;
        let new = validate_workspace_asset(&raw, uri.trim_start_matches('/'))?;
        if old.icc_profile_sha256 != new.icc_profile_sha256
            || json!([old.width, old.height]) != a["source_size"]
            || json!([new.width, new.height]) != a["image_size"]
            || old.width != new.width
        {
            return Err("Dimensions or ICC changed unexpectedly".into());
        }
        let original = image::load_from_memory(&source)?.to_rgba8();
        let target = image::load_from_memory(&raw)?.to_rgba8();
        let mut expected = original.clone();
        let rect = a["caption_rect"]
            .as_array()
            .filter(|a| a.len() == 4)
            .ok_or("Missing caption rectangle")?
            .iter()
            .map(|v| {
                v.as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or("Integer rectangle required")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (l, t, r, b) = (rect[0], rect[1], rect[2], rect[3]);
        if l >= r || t >= b || r > old.width || b > old.height || new.height > old.height {
            return Err("Caption rectangle invalid".into());
        }
        let alpha = original.pixels().any(|p| p[3] != 255);
        let background = image::Rgba(if alpha {
            [0, 0, 0, 0]
        } else {
            [255, 255, 255, 255]
        });
        for y in t..b {
            for x in l..r {
                expected.put_pixel(x, y, background);
            }
        }
        if image::imageops::crop_imm(&expected, 0, 0, new.width, new.height).to_image() != target {
            return Err("Graphic pixels outside the confirmed caption changed".into());
        }
        if (new.height..old.height).any(|y| {
            (0..old.width).any(|x| {
                let p = expected.get_pixel(x, y);
                if alpha { p[3] != 0 } else { *p != background }
            })
        }) {
            return Err("Bottom crop removed non-caption pixels".into());
        }
        let destination = path(root, uri)?;
        if destination.exists() {
            if std::fs::read(&destination)? != raw {
                return Err("Immutable asset collision".into());
            }
        } else {
            pending.push((destination, raw));
        }
        verified.push(json!({"id":a["id"],"source":source_uri,"src":uri,"graphic_pixels_equal":true,"icc_equal":true,"label":a["label"]}));
    }
    for patch in &patches {
        for spec in patch.changes["figure_caption_assets"]
            .as_array()
            .ok_or("Missing asset instructions")?
        {
            if !plan["assets"].as_array().unwrap().iter().any(|a| {
                a["source"] == spec["src"]
                    && a["src"] == spec["new_src"]
                    && a["source_size"] == spec["source_size"]
                    && a["image_size"] == spec["image_size"]
                    && a["label"] == spec["label"]
            }) {
                return Err("Patch is not bound to a verified caption replacement".into());
            }
        }
    }
    if apply && !patches.is_empty() {
        workspace.backup_base_database(&paths[2])?;
    }
    if !original {
        for (destination, raw) in pending {
            fresh(&destination, &raw)?;
        }
    }
    let mut updated = if original {
        plan["questions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["before"].clone())
            .collect()
    } else {
        patches
            .iter()
            .map(|p| workspace.preview_external_figure_captions(p))
            .collect::<Result<Vec<_>, _>>()?
    };
    if apply && !patches.is_empty() {
        updated = workspace.questions_externalize_figure_captions(&patches)?;
    }
    for id in &already {
        updated.push(workspace.question_get(*id)?);
    }
    let request = ExportRequest {
        source: ExportSource::Catalog {
            question_ids: updated.iter().map(|q| q["id"].as_i64().unwrap()).collect(),
        },
        format: ExportFormat::Html,
        teacher: false,
        title: Some("历史题图图注外置核对".into()),
        settings: None,
    };
    let mut input = workspace.export_input(&request)?;
    input.questions = updated.clone();
    let fonts = ExportFonts::bundled(Path::new(
        plan["font_directory"].as_str().ok_or("Missing fonts")?,
    ))?;
    let document = ClassroomDocument::from_input(
        &input,
        "external-caption-maintenance-v1",
        "external-caption-review",
    )?;
    let html = classroom_html(&document, &fonts, &mut |src| {
        let raw = std::fs::read(
            path(root, src).map_err(|e| math_bank_render::RenderError::Invalid(e.to_string()))?,
        )?;
        let info = validate_workspace_asset(&raw, src.trim_start_matches('/'))?;
        Ok(ClassroomAsset {
            bytes: raw,
            mime: if src.ends_with(".svg") {
                "image/svg+xml"
            } else if src.ends_with(".webp") {
                "image/webp"
            } else {
                "image/png"
            }
            .into(),
            width: info.width as f64,
            height: info.height as f64,
        })
    })?;
    fresh(html_path, html.as_bytes())?;
    fresh(
        report,
        &serde_json::to_vec_pretty(
            &json!({"applied":apply,"updated_count":patches.len(),"already_applied":already,"assets":verified,"questions":updated,"html":html_path}),
        )?,
    )?;
    println!(
        "{}",
        json!({"applied":apply,"updated":patches.len(),"already_applied":already.len(),"assets":verified.len(),"html":html_path})
    );
    Ok(())
}
