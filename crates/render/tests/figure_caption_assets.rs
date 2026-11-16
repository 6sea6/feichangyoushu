use math_bank_core::{QuestionPatch, Workspace, WorkspaceConfig};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{io::Cursor, path::Path};

fn png(root: &Path, height: u32, caption: bool) -> String {
    let mut im = image::RgbaImage::from_pixel(8, height, image::Rgba([255, 255, 255, 255]));
    im.put_pixel(2, 2, image::Rgba([0, 0, 0, 255]));
    if caption {
        im.put_pixel(4, height - 2, image::Rgba([0, 0, 0, 255]));
    }
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(im)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let bytes = bytes.into_inner();
    let name = format!("{}.png", hex::encode(Sha256::digest(&bytes)));
    std::fs::write(root.join(&name), bytes).unwrap();
    format!("/assets/{name}")
}
fn fixture(
    w: &Workspace,
    assets: &Path,
    id: &str,
    authored: bool,
    edited: bool,
    hints: bool,
) -> (Value, QuestionPatch) {
    let source = png(assets, 12, true);
    let target = png(assets, 8, false);
    let text = "<p>保留条件<math><msup><mi>x</mi><mn>2</mn></msup></math>和空位.</p>";
    let image = format!(
        "<div class=\"figure-group anchored-figure\" data-figure-id=\"{id}\" style=\"left:100px;top:200px;width:400px\"><img src=\"{source}\" alt=\"保留点名\" width=\"8\" height=\"12\"></div>"
    );
    let layout = json!({"id":"stable-page","layout":if authored{"authored"}else{"right"},"html":if authored{format!("{text}{image}")}else{text.into()},"figures":[{"id":id,"src":source,"label":"","alt":"保留点名","asset_id":"old-approved","placement":{"x":100,"y":200,"width":400}}]});
    let pages = if edited {
        json!([{"id":"stable-page","html":format!("{text}{image}<p>用户新条件不改.</p>")}])
    } else {
        math_bank_core::course_merge::compatibility_pages(&[layout.clone()]).unwrap()
    };
    let q=w.question_insert(json!({"source_key":format!("caption-test:{id}"),"revision":1,"content_version":3,"question_type":"解答题","body_edited":edited,"reviewed":true,"answer_reviewed":true,"transcription_status":"reviewed","transcription":{"proof":"保留"},"source_pages":[{"id":"evidence","html":"原稿只读"}],"answer_html":"<p>原答案</p>","notes":"用户记录","future":{"keep":true},"pages":pages,"stem_html":format!("<div class=\"source-page\">{}</div>",pages[0]["html"].as_str().unwrap()),"course_layout":[layout],"print_layout":if hints{json!({"figures":[{"id":id,"role":"grid","complexity":"complex","width_mm":52}]})}else{Value::Null}})).unwrap();
    let patch=QuestionPatch{id:q["id"].as_i64().unwrap(),expected_revision:1,changes:json!({"figure_caption_assets":[{"id":id,"src":source,"new_src":target,"source_size":[8,12],"image_size":[8,8],"label":"图②"}]}).as_object().unwrap().clone()};
    (q, patch)
}
#[test]
fn caption_asset_maintenance_preserves_identity_geometry_evidence_and_manual_hints() {
    for (authored, edited, hints, id) in [
        (true, false, true, "unrelated-a"),
        (false, false, false, "renamed-b"),
        (false, true, true, "other-c"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let w = Workspace::open(WorkspaceConfig::new(dir.path().to_owned()).unwrap()).unwrap();
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let (before, patch) = fixture(&w, &assets, id, authored, edited, hints);
        let preview = w.preview_external_figure_captions(&patch).unwrap();
        assert_eq!(w.question_get(patch.id).unwrap(), before);
        let after = w
            .questions_externalize_figure_captions(&[patch.clone()])
            .unwrap()
            .remove(0);
        for key in [
            "source_key",
            "source_pages",
            "reviewed",
            "answer_reviewed",
            "answer_html",
            "transcription_status",
            "transcription",
            "body_edited",
            "notes",
            "future",
        ] {
            assert_eq!(after[key], before[key], "{key}");
        }
        assert_eq!(after["pages"], preview["pages"]);
        assert_eq!(after["course_layout"][0]["figures"][0]["id"], id);
        assert_eq!(
            after["course_layout"][0]["figures"][0]["placement"],
            before["course_layout"][0]["figures"][0]["placement"]
        );
        if hints {
            for key in ["role", "complexity", "width_mm"] {
                assert_eq!(
                    after["print_layout"]["figures"][0][key],
                    before["print_layout"]["figures"][0][key]
                );
            }
        } else {
            assert!(after["print_layout"].is_null());
        }
        let body = after["pages"][0]["html"].as_str().unwrap();
        fn contents(
            n: &math_bank_core::export_tree::Node,
            maths: &mut Vec<String>,
            styles: &mut Vec<String>,
        ) {
            if n.tag == "math" {
                maths.push(n.serialize());
            }
            if n.has_class("figure-group") {
                styles.push(n.attr("style").unwrap_or("").into());
            }
            for c in n
                .children
                .iter()
                .filter_map(math_bank_core::export_tree::Tree::element)
            {
                contents(c, maths, styles);
            }
        }
        let (mut old_math, mut old_style, mut new_math, mut new_style) =
            (vec![], vec![], vec![], vec![]);
        contents(
            &math_bank_core::export_tree::parse(before["pages"][0]["html"].as_str().unwrap()),
            &mut old_math,
            &mut old_style,
        );
        contents(
            &math_bank_core::export_tree::parse(body),
            &mut new_math,
            &mut new_style,
        );
        assert_eq!(new_math, old_math);
        assert_eq!(new_style, old_style);
        assert_eq!(body.matches("图②").count(), 1);
        let mut repeated = patch.clone();
        repeated.expected_revision = 2;
        assert_eq!(
            w.preview_external_figure_captions(&repeated).unwrap(),
            after
        );
        assert!(w.questions_externalize_figure_captions(&[patch]).is_err());
    }
}
#[test]
fn caption_asset_batches_roll_back_on_missing_assets_composites_and_stale_versions() {
    let dir = tempfile::tempdir().unwrap();
    let w = Workspace::open(WorkspaceConfig::new(dir.path().to_owned()).unwrap()).unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let (a, pa) = fixture(&w, &assets, "first", true, false, true);
    let (b, pb) = fixture(&w, &assets, "second", true, false, true);
    for mode in ["stale", "source", "dimensions", "label", "extra"] {
        let mut bad = pb.clone();
        match mode {
            "stale" => bad.expected_revision = 2,
            "source" => {
                bad.changes["figure_caption_assets"][0]["src"] = "/assets/missing.png".into()
            }
            "dimensions" => bad.changes["figure_caption_assets"][0]["image_size"] = json!([7, 8]),
            "label" => bad.changes["figure_caption_assets"][0]["label"] = "<script>".into(),
            _ => bad.changes["figure_caption_assets"][0]["unexpected"] = true.into(),
        }
        assert!(
            w.questions_externalize_figure_captions(&[pa.clone(), bad])
                .is_err(),
            "{mode}"
        );
        assert_eq!(w.question_get(pa.id).unwrap(), a);
        assert_eq!(w.question_get(pb.id).unwrap(), b);
    }
    w.question_update_preserving_review(pb.id,1,json!({"print_layout":{"figures":[{"id":"second","role":"composite","panel_grid":{"rows":1,"columns":2},"complexity":"standard"}]}}).as_object().unwrap().clone()).unwrap();
    let mut bad = pb;
    bad.expected_revision = 2;
    assert!(w.preview_external_figure_captions(&bad).is_err());
}

#[test]
fn caption_asset_reuse_across_continuations_is_updated_without_accepting_same_page_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let w = Workspace::open(WorkspaceConfig::new(dir.path().to_owned()).unwrap()).unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let (before, mut patch) = fixture(&w, &assets, "reused-independent", false, true, false);
    let mut pages = before["pages"].as_array().unwrap().clone();
    let mut continuation = pages[0].clone();
    continuation["id"] = "other-continuation".into();
    pages.push(continuation);
    let stem = pages
        .iter()
        .map(|p| {
            format!(
                "<div class=\"source-page\">{}</div>",
                p["html"].as_str().unwrap()
            )
        })
        .collect::<String>();
    w.question_update_preserving_review(
        patch.id,
        1,
        json!({"pages":pages,"stem_html":stem})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    patch.expected_revision = 2;
    let after = w
        .questions_externalize_figure_captions(&[patch.clone()])
        .unwrap()
        .remove(0);
    assert_eq!(after["pages"].as_array().unwrap().len(), 2);
    assert_eq!(
        after["course_layout"][0]["figures"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for p in after["pages"].as_array().unwrap() {
        let body = p["html"].as_str().unwrap();
        assert_eq!(body.matches("图②").count(), 1);
        assert!(
            body.contains(
                patch.changes["figure_caption_assets"][0]["new_src"]
                    .as_str()
                    .unwrap()
            )
        );
    }
    let mut repeated = patch.clone();
    repeated.expected_revision = 3;
    assert_eq!(
        w.preview_external_figure_captions(&repeated).unwrap(),
        after
    );
    let mut pages = after["pages"].as_array().unwrap().clone();
    let body = pages[0]["html"].as_str().unwrap().repeat(2);
    pages[0]["html"] = body.into();
    let stem = pages
        .iter()
        .map(|p| {
            format!(
                "<div class=\"source-page\">{}</div>",
                p["html"].as_str().unwrap()
            )
        })
        .collect::<String>();
    w.question_update_preserving_review(
        patch.id,
        3,
        json!({"pages":pages,"stem_html":stem})
            .as_object()
            .unwrap()
            .clone(),
    )
    .unwrap();
    repeated.expected_revision = 4;
    assert!(w.preview_external_figure_captions(&repeated).is_err());
}
