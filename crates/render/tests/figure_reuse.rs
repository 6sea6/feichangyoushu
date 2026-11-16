use math_bank_core::{
    course_merge::compatibility_pages,
    export_input::{ExportFormat, ExportInput, ExportRequest, ExportSource},
    export_tree::Node,
    print_content::prepare_print_questions,
    print_rules::PrintMetrics,
};
use math_bank_render::{Block, ExportDocument, docx_bytes, print_html, prototype_document};
use serde_json::json;
use std::io::Read;
struct Metrics;
#[test]
fn edited_continuation_keeps_composite_panel_count_through_both_writers() {
    let mut bytes=std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(1000,400,image::Rgb([255,255,255])).write_to(&mut bytes,image::ImageFormat::Png).unwrap();
    let png=bytes.into_inner();
    struct CompositeMetrics;
    impl PrintMetrics for CompositeMetrics {
        fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count()as f64*font)}
        fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{Some((1000.,400.))}
    }
    let layouts=json!([{"id":"a","html":"<p>根据两幅图完成问题.</p>","figures":[{"id":"a-figure","src":"/assets/combined.png"}]},{"id":"b","html":"<p>(1)结合统计数据说明.</p>","figures":[{"id":"b-figure","src":"/assets/combined.png"}]}]);
    let mut pages=compatibility_pages(layouts.as_array().unwrap()).unwrap();
    for page in pages.as_array_mut().unwrap(){page["html"]=page["html"].as_str().unwrap().replace(" data-figure-id=\"a-figure\"","").replace(" data-figure-id=\"b-figure\"","").into();}
    let q=json!({"id":66,"source_key":"synthetic:two-panels","question_type":"解答题","course_layout":layouts,"pages":pages,"body_edited":true,"print_layout":{"figures":[{"id":"a-figure","role":"composite","complexity":"complex","panel_grid":{"rows":1,"columns":2}},{"id":"b-figure","role":"composite","complexity":"complex","panel_grid":{"rows":1,"columns":2}}]}});
    let settings=json!({"space_mode":"manual","answer_space":0});
    let prepared=prepare_print_questions(&[q.clone()],&settings,&CompositeMetrics,&mut |_|panic!()).unwrap();
    let input=ExportInput{request:ExportRequest{source:ExportSource::Catalog{question_ids:vec![66]},format:ExportFormat::Docx,teacher:false,title:None,settings:None},title:"组合图属性回归".into(),filename:"fixture.docx".into(),settings,questions:vec![q]};
    let doc=ExportDocument::from_prepared(&input,&prepared.questions,"test",&mut |_|Ok(png.clone())).unwrap();
    let figures=pictures(&doc.questions[0].blocks);assert_eq!(figures.len(),1);assert_eq!(figures[0].width_mm,88.);assert_eq!(figures[0].png,png);
    assert!(print_html(&doc).unwrap().contains("width:88mm"));
    let bytes=docx_bytes(&doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut xml=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();assert!(xml.contains("cx=\"3168000\""));
}
impl PrintMetrics for Metrics {
    fn text_width_pt(&self, text: &str, font: f64) -> Option<f64> {
        Some(text.chars().count() as f64 * font)
    }
    fn text_height_pt(&self, _: &str, font: f64) -> Option<f64> {
        Some(font * 1.3)
    }
    fn math_size_pt(&self, _: &Node, font: f64) -> Option<(f64, f64)> {
        Some((font, font))
    }
    fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
        Some(if source.ends_with("base.png") {
            (300., 180.)
        } else {
            (220., 240.)
        })
    }
}
fn pictures(blocks: &[Block]) -> Vec<&math_bank_render::Figure> {
    blocks
        .iter()
        .flat_map(|b| match b {
            Block::Figure { value } => vec![value],
            Block::Table { value } => value
                .rows
                .iter()
                .flatten()
                .flat_map(|c| pictures(&c.content))
                .collect(),
            Block::FlowBox { content, .. } => pictures(content),
            _ => vec![],
        })
        .collect()
}
#[test]
fn both_writers_keep_two_equal_pictures_one_external_caption_and_original_bytes() {
    let png = prototype_document().questions[0]
        .blocks
        .iter()
        .find_map(|b| {
            if let Block::Figure { value } = b {
                Some(value.png.clone())
            } else {
                None
            }
        })
        .unwrap();
    for prefix in ["original", "renamed"] {
        let base = format!("{prefix}-base");
        let spare = format!("{prefix}-copy");
        let layouts = json!([
            {"id":"one","html":format!("<p>材料甲条件.</p><div class=\"figure-anchor\" data-figure-id=\"{base}\"></div>"),"figures":[{"id":base,"src":"/assets/base.png"}]},
            {"id":"two","html":format!("<p>材料乙探究.</p><div class=\"figure-anchor\" data-figure-id=\"{spare}\"></div><p>后续问题.</p>"),"figures":[{"id":spare,"src":"/assets/old-spare.png"}]}
        ]);
        let q = json!({"id":if prefix=="original"{13}else{907},"source_key":prefix,"source_file":format!("{prefix}.pdf"),"number":if prefix=="original"{"9"}else{"999"},"question_type":"解答题","course_layout":layouts,"pages":compatibility_pages(layouts.as_array().unwrap()).unwrap(),"print_layout":{"figures":[{"id":base},{"id":spare,"reuse_of":base,"repeat":true,"label":"备用图"}]}});
        let settings = json!({"space_mode":"manual","answer_space":0});
        let prepared = prepare_print_questions(&[q.clone()], &settings, &Metrics, &mut |_| {
            panic!("No source body images")
        })
        .unwrap();
        let input = ExportInput {
            request: ExportRequest {
                source: ExportSource::Catalog {
                    question_ids: vec![q["id"].as_i64().unwrap()],
                },
                format: ExportFormat::Docx,
                teacher: false,
                title: None,
                settings: None,
            },
            title: "独立复用回归".into(),
            filename: "fixture.docx".into(),
            settings,
            questions: vec![q],
        };
        let doc =
            ExportDocument::from_prepared(&input, &prepared.questions, "test", &mut |source| {
                assert_eq!(source, "/assets/base.png");
                Ok(png.to_vec())
            })
            .unwrap();
        let figures = pictures(&doc.questions[0].blocks);
        assert_eq!(figures.len(), 2);
        assert_eq!(
            (figures[0].width_mm, figures[0].height_mm),
            (figures[1].width_mm, figures[1].height_mm)
        );
        assert!(figures.iter().all(|f| f.png == png));
        let html = print_html(&doc).unwrap();
        assert_eq!(html.matches("data:image/png").count(), 2);
        assert_eq!(html.matches("备用图").count(), 1);
        assert!(html.find("材料乙").unwrap() < html.rfind("<img ").unwrap());
        assert!(html.rfind("<img ").unwrap() < html.find("后续问题").unwrap());
        let bytes = docx_bytes(&doc).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut xml = String::new();
        zip.by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert_eq!(xml.matches("<w:drawing>").count(), 2);
        assert_eq!(xml.matches("备用图").count(), 1);
        assert!(xml.contains("<w:keepNext"));
        let mut extents = vec![];
        let mut rest = xml.as_str();
        while let Some(start) = rest.find("<wp:extent ") {
            rest = &rest[start..];
            let end = rest.find("/>").unwrap() + 2;
            extents.push(&rest[..end]);
            rest = &rest[end..];
        }
        assert_eq!(extents.len(), 2);
        assert_eq!(extents[0], extents[1]);
        for i in 0..zip.len() {
            let mut file = zip.by_index(i).unwrap();
            if file.name().starts_with("word/media/") {
                let mut bytes = vec![];
                file.read_to_end(&mut bytes).unwrap();
                assert_eq!(bytes, png);
            }
        }
    }
}
