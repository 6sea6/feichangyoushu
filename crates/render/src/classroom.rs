//! Offline classroom export preserving the reviewed course template/runtime.
use serde::{Serialize,Deserialize};
use serde_json::Value;
use crate::{ExportFonts,Result,RenderError};

#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct NavigationNode{pub id:String,pub title:String,pub kind:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct ClassroomSource{pub id:String,pub title:String}
#[derive(Clone,Copy,Debug,Default,PartialEq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum PageMode{Semantic,OriginalHtml,Authored,#[default] EditedLegacy}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct FigurePlacement{pub x:f64,pub y:f64,pub width:f64}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct FigureSpec{
    pub id:String,pub src:String,#[serde(default)]pub asset_id:String,#[serde(default)]pub alt:String,
    #[serde(default)]pub label:String,#[serde(default)]pub placement:Option<FigurePlacement>,
    #[serde(default)]pub layout_revision:String,#[serde(default)]pub role:Option<String>,
}
fn default_layout()->String{"text".into()}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct ClassroomPage{
    #[serde(default)]pub mode:PageMode,pub id:String,pub html:String,
    #[serde(default="default_layout")]pub layout:String,#[serde(default)]pub classes:Vec<String>,
    #[serde(default)]pub compact:bool,#[serde(default)]pub figures:Vec<FigureSpec>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct ClassroomQuestion{
    pub id:String,pub label:String,pub path:Vec<NavigationNode>,pub source:ClassroomSource,
    #[serde(default)]pub source_group:String,#[serde(default)]pub lesson_title:String,
    pub pages:Vec<ClassroomPage>,#[serde(default)]pub answer_html:String,
    #[serde(default)]pub answer_reviewed:bool,#[serde(default)]pub classroom_layout:Option<Value>,
    #[serde(default)]pub content_version:u64,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct ClassroomDocument{
    pub title:String,pub filename:String,pub generator_revision:String,pub course_id:String,
    pub teacher:bool,pub questions:Vec<ClassroomQuestion>,
}
#[derive(Clone,Debug)]
pub struct ClassroomAsset{pub bytes:Vec<u8>,pub mime:String,pub width:f64,pub height:f64}

#[path="classroom/engine.rs"]mod engine;
#[path="classroom/input.rs"]mod input;
pub fn canonical_classroom_pages(document:&ClassroomDocument,assets:&mut dyn FnMut(&str)->Result<ClassroomAsset>)->Result<Vec<Value>>{engine::canonical_pages(document,assets)}
pub fn classroom_html(document:&ClassroomDocument,fonts:&ExportFonts,assets:&mut dyn FnMut(&str)->Result<ClassroomAsset>)->Result<String>{engine::export(document,fonts,assets)}

#[cfg(test)]
mod tests{
    use super::*;
    use base64::{Engine,engine::general_purpose::STANDARD};
    use kuchikiki::traits::TendrilSink;
    #[test]
    fn option_slot_vectors_and_render_modes(){
        let vectors:Vec<(Vec<f64>,f64,f64,bool)>=serde_json::from_str(include_str!("../resources/classroom/option_slots.json")).unwrap();
        for (ratios,width,height,exceeded) in vectors {
            let slot=math_bank_core::asset_maintenance::compute_option_slot(&ratios,width).unwrap();
            assert!((slot.height-height).abs()<1e-8);
            assert_eq!(slot.floor_exceeded,exceeded);
        }
        for id in ["original","changed"]{
            let mut doc:ClassroomDocument=serde_json::from_value(serde_json::json!({"title":"test","filename":"test.html","generator_revision":"test","course_id":"qa","teacher":false,"questions":[{"id":id,"label":id,"path":[],"source":{"id":"qa","title":"test"},"pages":[{"id":"p","html":"","layout":"options","figures":[{"id":"a","label":"A","src":"/assets/a.png"},{"id":"b","label":"B","src":"/assets/b.png"}]}]}]})).unwrap();
            let mut assets=|_:&str|Ok(ClassroomAsset{bytes:vec![1],mime:"image/png".into(),width:120.,height:100.});
            for mode in [PageMode::Semantic,PageMode::EditedLegacy,PageMode::Authored,PageMode::OriginalHtml] {
                let p=&mut doc.questions[0].pages[0];
                p.mode=mode;
                if mode!=PageMode::Semantic{
                    p.html=["A","B"].map(|l|format!("<div class=\"figure-group\" data-figure-id=\"{l}\"><img src=\"/assets/a.png\"><div class=\"figure-caption\">{l}</div></div>")).join("");
                }
                let canonical=canonical_classroom_pages(&doc,&mut assets).unwrap();
                let html=canonical[0]["pages"][0]["html"].as_str().unwrap();
                assert_eq!(html.matches("--option-slot-ratio:1.200000").count(),if matches!(mode,PageMode::Semantic|PageMode::EditedLegacy){2}else{0},"{html}");
            }
        }
    }
    #[test]
    fn classroom_congruence_preserves_the_source_and_upright_math_tokens() {
        let source = "<p><i>A≅B</i>，C≌D，E≈F <math><mrow><mi>x</mi><mo mathvariant=\"italic\">≅</mo><mi>y</mi></mrow></math></p>";
        let document: ClassroomDocument = serde_json::from_value(serde_json::json!({
            "title":"test","filename":"test.html","generator_revision":"test","course_id":"qa","teacher":false,
            "questions":[{"id":"renamed","label":"1","path":[],"source":{"id":"qa","title":"test"},"pages":[{"id":"intro","html":source}]}]
        })).unwrap();
        let pages = canonical_classroom_pages(&document, &mut |_| panic!("unexpected image")).unwrap();
        let html = pages[0]["pages"][0]["html"].as_str().unwrap();
        assert_eq!(html.matches("class=\"congruent-symbol\"").count(), 3);
        assert!(html.contains("E≈F") && !html.contains('≅'));
        let dom = kuchikiki::parse_html().one(html).document_node;
        assert_eq!(dom.select_first("mo.congruent-symbol[mathvariant=normal]").unwrap().text_contents(), "≌");
        assert_eq!(document.questions[0].pages[0].html, source);
    }
    #[test]
    fn materialization_keeps_option_and_independent_instances_of_the_same_asset_distinct(){
        let mut document:ClassroomDocument=serde_json::from_value(serde_json::json!({"title":"用途保存","filename":"test.html","generator_revision":"test","course_id":"qa","teacher":false,"questions":[{"id":"renamed","label":"1","path":[],"source":{"id":"qa","title":"合成"},"pages":[{"id":"intro","html":"<p>两图引言.</p><div class=\"figure-group option-figure\"><img src=\"/assets/shared.png\"><div class=\"figure-caption\">图1</div></div>"},{"id":"next","html":"<p>后续独立图.</p><div class=\"figure-group\"><img src=\"/assets/shared.png\"></div>"}]}]})).unwrap();
        let before=serde_json::to_value(&document).unwrap();
        let mut assets=|_:&str|Ok(ClassroomAsset{bytes:vec![1],mime:"image/png".into(),width:200.,height:100.});
        let canonical=canonical_classroom_pages(&document,&mut assets).unwrap();
        assert!(canonical[0]["pages"][0]["html"].as_str().unwrap().contains("figure-group option-figure"));
        assert!(!canonical[0]["pages"][1]["html"].as_str().unwrap().contains("option-figure"));
        assert_eq!(serde_json::to_value(&document).unwrap(),before);
        document.questions[0].pages=canonical[0]["pages"].as_array().unwrap().iter().map(|p|{let mut p:ClassroomPage=serde_json::from_value(p.clone()).unwrap();p.mode=PageMode::Authored;p}).collect();document.questions[0].content_version=3;
        assert_eq!(canonical_classroom_pages(&document,&mut assets).unwrap(),canonical);
    }
    #[test]
    fn canonical_authored_pages_are_stable_across_reexport(){
        let fixture:Value=serde_json::from_str(include_str!("../resources/classroom/python-classroom.json")).unwrap();
        for case in fixture["cases"].as_array().unwrap(){
            let document:ClassroomDocument=serde_json::from_value(case["document"].clone()).unwrap();
            let mut assets=|source:&str|{let value=fixture["assets"].as_array().unwrap().iter().find(|v|v["src"]==source).unwrap();Ok(ClassroomAsset{bytes:STANDARD.decode(value["bytes"].as_str().unwrap()).unwrap(),mime:value["mime"].as_str().unwrap().into(),width:value["width"].as_f64().unwrap(),height:value["height"].as_f64().unwrap()})};
            let canonical=canonical_classroom_pages(&document,&mut assets).unwrap();
            let mut modern=document.clone();
            for (q,content) in modern.questions.iter_mut().zip(&canonical){
                q.pages=content["pages"].as_array().unwrap().iter().map(|page|{let mut p:ClassroomPage=serde_json::from_value(page.clone()).unwrap();p.mode=PageMode::Authored;p}).collect();
                q.label=content["number"].as_str().unwrap().into();q.content_version=3;
            }
            let repeated=canonical_classroom_pages(&modern,&mut assets).unwrap();assert_eq!(canonical,repeated);
        }
    }
    fn normalized(markup:&str)->String{let document=kuchikiki::parse_html().one(markup).document_node;for node in document.descendants(){if let Some(element)=node.as_element(){element.attributes.borrow_mut().map.sort_keys();}}document.to_string()}
    fn normalized_layout(markup:&str,preserve:bool,manual:&std::collections::HashSet<String>)->String {
        let doc=kuchikiki::parse_html().one(markup).document_node;
        for node in doc.descendants(){if let Some(element)=node.as_element(){let mut attrs=element.attributes.borrow_mut();attrs.remove("data-question-id");attrs.remove("data-source-page-id");}}
        // Empty blanks now use min-width. Compare the same declared length,
        // retaining every other style and all nonempty blank content.
        for blank in doc.select(".blank").unwrap(){
            if !blank.text_contents().trim().is_empty(){continue;}
            let mut attrs=blank.attributes.borrow_mut();
            if let Some(style)=attrs.get("style").map(str::to_owned){
                let declarations=style.split(';').map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>();
                if let [declaration]=declarations.as_slice(){if let Some((key,value))=declaration.split_once(':'){
                    if ["width","min-width"].contains(&key.trim()){attrs.insert("style",format!("min-width:{}",value.trim()));}
                }}
            }
        }
        // The options-row runtime contract adds metadata without changing the
        // retained coordinates. Check it explicitly, then compare the complete
        // legacy geometry, labels, editable body and asset references as before.
        for group in doc.select(".figure-group.option-figure").unwrap(){
            let mut attrs=group.attributes.borrow_mut();
            if attrs.get("data-auto-position")==Some("options-row"){
                assert!(!manual.contains(attrs.get("data-figure-id").unwrap_or("")));
                assert_eq!(attrs.get("data-layout-revision"),Some("options-row-v2"));
                assert_eq!(attrs.get("data-auto-top"),Some("285"));
                assert!(attrs.get("data-text-gap").and_then(|v|v.parse::<f64>().ok()).is_some_and(|v|v.is_finite()&&v>=0.));
                if let Some(slot)=attrs.get("data-base-slot-ratio"){
                    assert!(slot.parse::<f64>().unwrap()>0.);
                    let style=attrs.get("style").unwrap().strip_suffix(&format!(";--option-slot-ratio:{slot}")).unwrap().to_owned();
                    attrs.insert("style",style);
                    attrs.remove("data-base-slot-ratio");
                }
                for key in ["data-auto-position","data-auto-top","data-layout-revision","data-text-gap"]{attrs.remove(key);}
            }
        }
        if !preserve {for group in doc.select(".figure-group:not(.option-figure)").unwrap(){let mut attrs=group.attributes.borrow_mut();if !manual.contains(attrs.get("data-figure-id").unwrap_or("")){attrs.map.retain(|key,_|{let key=key.local.as_ref();key!="style"&&key!="data-layout-revision"&&!key.starts_with("data-auto-")});}}}
        for img in doc.select("img[data-pack-asset]").unwrap(){img.attributes.borrow_mut().insert("data-pack-asset","<asset>".into());}
        normalized(&doc.to_string())
    }
    #[test]
    fn retained_question_geometry_and_assets_match_legacy_while_scoped_navigation_is_checked(){
        let fixture:Value=serde_json::from_str(include_str!("../resources/classroom/python-classroom.json")).unwrap();
        for case in fixture["cases"].as_array().unwrap(){
            let document:ClassroomDocument=serde_json::from_value(case["document"].clone()).unwrap();
            let before=serde_json::to_value(&document).unwrap();
            let manual:std::collections::HashSet<String>=document.questions.iter().flat_map(|q|&q.pages).flat_map(|p|&p.figures).filter(|f|f.placement.is_some()).map(|f|f.id.clone()).collect();
            let mut assets=|source:&str|{let value=fixture["assets"].as_array().unwrap().iter().find(|value|value["src"]==source).ok_or_else(||RenderError::Invalid(format!("missing synthetic asset {source}")))?;Ok(ClassroomAsset{bytes:STANDARD.decode(value["bytes"].as_str().unwrap()).unwrap(),mime:value["mime"].as_str().unwrap().into(),width:value["width"].as_f64().unwrap(),height:value["height"].as_f64().unwrap()})};
            let html=classroom_html(&document,&ExportFonts::default(),&mut assets).unwrap();
            assert_eq!(serde_json::to_value(&document).unwrap(),before);
            let parsed=kuchikiki::parse_html().one(html.clone()).document_node;
            let actual:Value=serde_json::from_str(&parsed.select_first("#course-data").unwrap().text_contents()).unwrap();
            let scoped=actual["root"]!=case["course"]["root"];
            let mut expected=case["course"].clone();
            if scoped {
                expected["root"]=actual["root"].clone();
                expected["pages"]=actual["pages"].clone();
                let old=case["course"]["pages"].as_object().unwrap();
                for (id,page) in actual["pages"].as_object().unwrap() {
                    if let Some(parent)=page["parent"].as_str(){assert!(actual["pages"].get(parent).is_some());}
                    if page["kind"]=="question" {
                        let mut prior=old[id].clone();prior["parent"]=page["parent"].clone();assert_eq!(&prior,page);
                    }
                }
                assert_eq!(actual["pages"][actual["root"].as_str().unwrap()]["kind"],"lesson");
            }
            assert_eq!(actual,expected,"{} course-data",case["name"]);
            let pack:Value=serde_json::from_str(&parsed.select_first("#pack-data").unwrap().text_contents()).unwrap();
            assert_eq!(pack["version"], case["pack"]["version"]);
            assert_eq!(pack["maxMountedPages"], case["pack"]["maxMountedPages"]);
            let actual_instances:std::collections::BTreeSet<_>=pack["instances"].as_object().unwrap().keys().collect();
            let expected_instances:std::collections::BTreeSet<_>=case["pack"]["instances"].as_object().unwrap().keys().collect();
            assert_eq!(actual_instances, expected_instances, "{} pack instances", case["name"]);
            for key in pack["instances"].as_object().unwrap().values(){
                assert!(pack["assets"].get(key.as_str().unwrap()).is_some(), "{} missing packed asset {}", case["name"], key);
            }
            for page in parsed.select("#packed-pages > script").unwrap(){let id=page.attributes.borrow().get("id").unwrap().strip_prefix("packed-page-").unwrap().to_owned();let content:String=serde_json::from_str(&page.text_contents()).unwrap();
                if scoped&&actual["pages"][&id]["kind"]!="question"{continue;}
                let mut prior=case["pages"][&id].as_str().unwrap().replace('。',".");
                if scoped {prior=prior.replace(&format!("data-jump=\"{}\"",case["course"]["pages"][&id]["parent"].as_str().unwrap()),&format!("data-jump=\"{}\"",actual["pages"][&id]["parent"].as_str().unwrap()));}
                if id.ends_with("-answer") {
                    let actual_page=kuchikiki::parse_html().one(content.clone()).document_node;
                    let old_page=kuchikiki::parse_html().one(prior.clone()).document_node;
                    let scroller=actual_page.select_first(".answer-slide[data-question-id][data-group-id] .qtext").unwrap();
                    assert_eq!(scroller.text_contents(),old_page.select_first(".qtext").unwrap().text_contents());
                    assert_eq!(actual_page.select_first(".slide-title").unwrap().text_contents(),old_page.select_first(".slide-title").unwrap().text_contents().replace("参考答案","【参考答案】"));
                    let back=actual_page.select_first("button[data-jump]").unwrap();
                    assert_eq!(back.text_contents(),"返回原题");
                    let destination=back.attributes.borrow().get("data-jump").unwrap().to_string();
                    assert_eq!(actual["pages"][&destination]["kind"],"question");
                    assert_ne!(destination,id);
                    assert!(actual_page.select_first(".lesson-label").is_ok());
                    continue;
                }
                assert_eq!(normalized_layout(&content,case["name"]=="original_geometry",&manual),normalized_layout(&prior,case["name"]=="original_geometry",&manual),"{} / {id}",case["name"]);}
            assert_eq!(parsed.select("#packed-pages > script").unwrap().count(),actual["pages"].as_object().unwrap().len());
            for asset in parsed.select("#packed-assets > script").unwrap(){
                let id=asset.attributes.borrow().get("id").unwrap().strip_prefix("packed-asset-").unwrap().to_owned();
                let decoded=STANDARD.decode(asset.text_contents()).unwrap();
                let text=String::from_utf8(decoded).unwrap();
                assert!(text.contains(r#"d="M10 300L200 20 490 300Z""#), "{} unexpected svg for {id}: {text}", case["name"]);
            }
            assert!(html.contains(include_str!("../resources/classroom/runtime.js")));
            assert!(html.contains(include_str!("../resources/classroom/style.html")));
        }
    }

    #[test]
    fn teacher_classroom_prints_every_non_empty_answer_without_review(){
        let fixture:Value=serde_json::from_str(include_str!("../resources/classroom/python-classroom.json")).unwrap();
        let case=&fixture["cases"][0];
        let mut assets=|source:&str|{let value=fixture["assets"].as_array().unwrap().iter().find(|value|value["src"]==source).ok_or_else(||RenderError::Invalid(format!("missing synthetic asset {source}")))?;Ok(ClassroomAsset{bytes:STANDARD.decode(value["bytes"].as_str().unwrap()).unwrap(),mime:value["mime"].as_str().unwrap().into(),width:value["width"].as_f64().unwrap(),height:value["height"].as_f64().unwrap()})};
        let pages=|answer:&str,assets:&mut dyn FnMut(&str)->std::result::Result<ClassroomAsset,RenderError>|{
            let mut value=case["document"].clone();
            value["questions"][1]["answer_html"]=answer.into();value["questions"][1]["answer_reviewed"]=false.into();
            let document:ClassroomDocument=serde_json::from_value(value).unwrap();
            let html=classroom_html(&document,&ExportFonts::default(),assets).unwrap();
            let parsed=kuchikiki::parse_html().one(html).document_node;
            let course:Value=serde_json::from_str(&parsed.select_first("#course-data").unwrap().text_contents()).unwrap();
            course["pages"].clone()
        };
        assert!(pages("<p>教师版直接输出</p>",&mut assets).get("2-answer").is_some());
        assert!(pages("  ",&mut assets).get("2-answer").is_none());
    }

    #[test]
    fn classroom_equation_system_labels_align_idempotently_without_mutating_input() {
        let sample_page_html = r#"<div class="qtext"><p>(2)解方程组<math display="inline"><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mn>3</mn><mi>x</mi><mo>-</mo><mi>y</mi><mo>=</mo><mn>5</mn><mspace width="1em"/><mi>①</mi></mtd></mtr><mtr><mtd><mn>5</mn><mi>x</mi><mo>+</mo><mn>2</mn><mi>y</mi><mo>=</mo><mn>23</mn><mspace width="1em"/><mi>②</mi></mtd></mtr></mtable></mrow></math>.</p><p>对照组<math display="inline"><mrow><mo>{</mo><mtable columnalign="left"><mtr><mtd><mi>f</mi><mo>(</mo><mn>1</mn><mo>)</mo></mtd></mtr><mtr><mtd><mn>2</mn><mo>(</mo><mn>1</mn><mo>)</mo></mtd></mtr></mtable></mrow></math></p></div>"#;
        let sample_answer_html = r#"<p>由题意得<math display="inline"><mrow><mo>{</mo><mtable><mtr><mtd><mi>x</mi><mo>&gt;</mo><mn>1</mn><mspace width="1em"/><mo>(</mo><mn>1</mn><mo>)</mo></mtd></mtr><mtr><mtd><mi>x</mi><mo>&lt;</mo><mn>5</mn><mspace width="1em"/><mi>(2)</mi></mtd></mtr></mtable></mrow></math></p>"#;
        let doc_json = serde_json::json!({
            "title": "式号对齐课件测试",
            "filename": "align-test.html",
            "generator_revision": "test",
            "course_id": "qa",
            "teacher": true,
            "questions": [{
                "id": "q-orig",
                "label": "17",
                "path": [],
                "source": {"id": "qa", "title": "月考"},
                "pages": [{
                    "id": "p1",
                    "mode": "edited_legacy",
                    "html": sample_page_html
                }],
                "answer_html": sample_answer_html,
                "answer_reviewed": true
            }]
        });
        let document: ClassroomDocument = serde_json::from_value(doc_json).unwrap();
        let before = serde_json::to_value(&document).unwrap();
        let mut assets = |_: &str| Ok(ClassroomAsset { bytes: vec![1], mime: "image/png".into(), width: 100., height: 100. });

        let canonical = canonical_classroom_pages(&document, &mut assets).unwrap();
        assert_eq!(serde_json::to_value(&document).unwrap(), before, "input document must stay untouched");

        let page_out = canonical[0]["pages"][0]["html"].as_str().unwrap();
        assert!(page_out.contains("<mtable columnalign=\"left left\">"), "{page_out}");
        assert_eq!(page_out.matches("<mtd columnalign=\"left\">").count(), 4, "{page_out}");
        assert!(page_out.contains("mathvariant=\"normal\""), "{page_out}");
        assert!(!page_out.contains("<mspace width=\"1em\""), "{page_out}");
        assert_eq!(page_out.matches("<mtr><mtd><mi>f</mi>").count(), 1, "attached f(1) must stay 1 column: {page_out}");

        let full_html = classroom_html(&document, &ExportFonts::default(), &mut assets).unwrap();
        assert!(full_html.contains("mtable[columnalign=\"left\"]>mtr>mtd,mtd[columnalign=\"left\"]{text-align:-webkit-left;text-align:left}"));
        let parsed_html = kuchikiki::parse_html().one(full_html.clone()).document_node;
        let packed_answer = parsed_html
            .select("#packed-pages > script")
            .unwrap()
            .filter_map(|s| serde_json::from_str::<String>(&s.text_contents()).ok())
            .find(|s| s.contains("参考答案"))
            .expect("packed answer slide");
        assert!(packed_answer.contains("<mtable columnalign=\"left left\">"), "{packed_answer}");
        assert_eq!(packed_answer.matches("<mtd columnalign=\"left\">").count(), 4, "{packed_answer}");

        // Re-export / re-canonicalize idempotency & question identity invariance
        let mut doc2: ClassroomDocument = serde_json::from_value(serde_json::json!({
            "title": "式号对齐课件测试-改名",
            "filename": "align-test-2.html",
            "generator_revision": "test",
            "course_id": "qa2",
            "teacher": true,
            "questions": [{
                "id": "q-renamed-999",
                "label": "99",
                "path": [],
                "source": {"id": "qa2", "title": "作业"},
                "pages": [{
                    "id": "p1",
                    "mode": "edited_legacy",
                    "html": page_out
                }],
                "answer_html": packed_answer,
                "answer_reviewed": true
            }]
        })).unwrap();
        let mut assets2 = |_: &str| Ok(ClassroomAsset { bytes: vec![1], mime: "image/png".into(), width: 100., height: 100. });
        let canonical2 = canonical_classroom_pages(&doc2, &mut assets2).unwrap();
        assert_eq!(canonical2[0]["pages"][0]["html"].as_str().unwrap(), page_out);
        let full_html2 = classroom_html(&doc2, &ExportFonts::default(), &mut assets2).unwrap();
        let parsed_html2 = kuchikiki::parse_html().one(full_html2).document_node;
        let packed_answer2 = parsed_html2
            .select("#packed-pages > script")
            .unwrap()
            .filter_map(|s| serde_json::from_str::<String>(&s.text_contents()).ok())
            .find(|s| s.contains("参考答案"))
            .expect("packed answer slide 2");
        assert_eq!(
            packed_answer2.matches("<mtable columnalign=\"left left\">").count(),
            1
        );
        assert_eq!(packed_answer2.matches("<mtd columnalign=\"left\">").count(), 4);
        doc2.questions[0].pages[0].mode = PageMode::OriginalHtml;
        let canonical_orig = canonical_classroom_pages(&doc2, &mut assets2).unwrap();
        assert_eq!(canonical_orig[0]["pages"][0]["html"].as_str().unwrap(), page_out);
    }

    #[test]
    fn classroom_calibrates_svg_strokes_for_semantic_and_authored_pages_and_skips_logos() {
        let geom_svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200pt" height="100pt" viewBox="0 0 200 100"><path fill="none" stroke="#000" stroke-width="1.6" d="M10 90L100 10 190 90Z"/></svg>"##.to_vec();
        let logo_svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="91pt" height="89pt" viewBox="0 0 91 89"><path fill="#000" d="M10 10H80V80H10Z"/><path fill="none" stroke="#fff" stroke-width="8.2203" d="M20 45H70"/></svg>"##.to_vec();
        let doc: ClassroomDocument = serde_json::from_value(serde_json::json!({
            "title": "线宽校准测试",
            "filename": "stroke-test.html",
            "generator_revision": "test",
            "course_id": "stroke-qa",
            "teacher": false,
            "questions": [
                {
                    "id": "q1",
                    "label": "1",
                    "path": [],
                    "source": {"id": "qa", "title": "测试"},
                    "pages": [{
                        "id": "p1",
                        "mode": "semantic",
                        "html": "<p>语义页几何图.</p>",
                        "layout": "text",
                        "figures": [{
                            "id": "fig-sem",
                            "src": "/assets/geom.svg",
                            "placement": {"x": 960, "y": 280, "width": 420}
                        }]
                    }]
                },
                {
                    "id": "q2",
                    "label": "2",
                    "path": [],
                    "source": {"id": "qa", "title": "测试"},
                    "pages": [{
                        "id": "p2",
                        "mode": "authored",
                        "html": "<div class=\"qtext\"><p>方案三页两张同源不同宽几何图与标志.</p></div><div class=\"figure-group\" data-figure-id=\"fig-auth\" style=\"left:900px;top:240px;width:540px\"><img src=\"/assets/geom.svg\" alt=\"图\"></div><div class=\"figure-group\" data-figure-id=\"fig-logo\" style=\"left:200px;top:240px;width:300px\"><img src=\"/assets/logo.svg\" alt=\"标志\"></div>"
                    }]
                }
            ]
        })).unwrap();
        let mut assets = |src: &str| match src {
            "/assets/geom.svg" => Ok(ClassroomAsset {
                bytes: geom_svg.clone(),
                mime: "image/svg+xml".into(),
                width: 200.,
                height: 100.,
            }),
            "/assets/logo.svg" => Ok(ClassroomAsset {
                bytes: logo_svg.clone(),
                mime: "image/svg+xml".into(),
                width: 91.,
                height: 89.,
            }),
            other => Err(RenderError::Invalid(format!("unexpected {other}"))),
        };
        let html = classroom_html(&doc, &ExportFonts::default(), &mut assets).unwrap();
        let parsed = kuchikiki::parse_html().one(html).document_node;
        let pack: Value = serde_json::from_str(&parsed.select_first("#pack-data").unwrap().text_contents()).unwrap();
        let instances = pack["instances"].as_object().unwrap();
        let sem_key = instances["fig-sem"].as_str().unwrap();
        let auth_key = instances["fig-auth"].as_str().unwrap();
        let logo_key = instances["fig-logo"].as_str().unwrap();
        // Same source SVG at 420px (inner 400px) vs 540px (inner 520px) must produce two distinct calibrated assets.
        assert_ne!(sem_key, auth_key);
        let read_asset = |key: &str| -> Vec<u8> {
            let sel = format!("#packed-asset-{key}");
            STANDARD.decode(parsed.select_first(&sel).unwrap().text_contents()).unwrap()
        };
        let sem_svg = read_asset(sem_key);
        let auth_svg = read_asset(auth_key);
        let out_logo = read_asset(logo_key);
        assert_eq!(out_logo, logo_svg, "white-knockout emblem must stay byte-identical");
        let sem_sw = math_bank_core::svg_stroke::measure_primary_stroke(&sem_svg).unwrap().primary_stroke_width;
        let auth_sw = math_bank_core::svg_stroke::measure_primary_stroke(&auth_svg).unwrap().primary_stroke_width;
        // 420px card - 20px padding = 400px inner -> scale 400/200 = 2.0 -> 2.42 / 2.0 = 1.21
        assert!((sem_sw * 2.0 - math_bank_core::svg_stroke::TARGET_CLASSROOM_STROKE_PX).abs() < 0.01, "sem px={}", sem_sw * 2.0);
        // 540px card - 20px padding = 520px inner -> scale 520/200 = 2.6 -> 2.42 / 2.6 = 0.9308
        assert!((auth_sw * 2.6 - math_bank_core::svg_stroke::TARGET_CLASSROOM_STROKE_PX).abs() < 0.01, "auth px={}", auth_sw * 2.6);
    }

    #[test]
    fn classroom_html_annotates_unary_signs_prefix_without_touching_binary_minus() {
        let doc: ClassroomDocument = serde_json::from_value(serde_json::json!({
            "title": "负号测试",
            "filename": "unary-minus.html",
            "generator_revision": "test",
            "course_id": "unary-qa",
            "teacher": false,
            "questions": [{
                "id": "q1",
                "label": "1",
                "path": [],
                "source": {"id": "qa", "title": "测试"},
                "pages": [{
                    "id": "p1",
                    "mode": "semantic",
                    "layout": "text",
                    "html": "<p>已知 <math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mrow><mi>b</mi><mo>=</mo><mo>−</mo><mn>1</mn></mrow></math>，求 <math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mrow><mo>−</mo><msup><mn>1</mn><mn>2026</mn></msup><mo>+</mo><mo>(</mo><mi>a</mi><mo>−</mo><mn>1</mn><mo>)</mo><mo>−</mo><mn>2</mn></mrow></math>.</p>"
                }]
            }]
        })).unwrap();
        let mut assets = |_src: &str| Err(RenderError::Invalid("unexpected".into()));
        let html = classroom_html(&doc, &ExportFonts::default(), &mut assets).unwrap();
        let parsed = kuchikiki::parse_html().one(html).document_node;
        let page_json = parsed.select_first("#packed-page-p1").unwrap().text_contents();
        let page_html: String = serde_json::from_str(&page_json).unwrap();
        assert_eq!(page_html.matches("form=\"prefix\"").count(), 2, "expected 2 unary minus prefix attrs: {page_html}");
        assert!(page_html.contains("<mo form=\"prefix\">−</mo><mn>1</mn>"), "{page_html}");
        assert!(page_html.contains("<mo form=\"prefix\">−</mo><msup>"), "{page_html}");
        assert!(page_html.contains("<mi>a</mi><mo>−</mo><mn>1</mn>"), "binary minus must remain infix: {page_html}");
    }

    #[test]
    fn classroom_card_directory_adapts_layout_and_keeps_parent_links_and_identity_invariance() {
        let build_doc = |prefix: &str, lesson_count: usize, title_tpl: &str, direct_qs: usize| -> ClassroomDocument {
            let mut questions = Vec::new();
            for i in 1..=lesson_count {
                questions.push(serde_json::json!({
                    "id": format!("{prefix}-q{i}"),
                    "label": "1",
                    "path": [
                        {"id": format!("{prefix}-root"), "title": format!("{prefix}总目录"), "kind": "course"},
                        {"id": format!("{prefix}-l{i}"), "title": title_tpl.replace("{i}", &i.to_string()), "kind": "lesson"}
                    ],
                    "source": {"id": "src", "title": "原资料"},
                    "pages": [{"id": format!("{prefix}-p{i}"), "mode": "semantic", "html": "<p>测试题干.</p>"}]
                }));
            }
            for j in 1..=direct_qs {
                questions.push(serde_json::json!({
                    "id": format!("{prefix}-dq{j}"),
                    "label": format!("附{j}"),
                    "path": [
                        {"id": format!("{prefix}-root"), "title": format!("{prefix}总目录"), "kind": "course"}
                    ],
                    "source": {"id": "src", "title": "原资料"},
                    "pages": [{"id": format!("{prefix}-dp{j}"), "mode": "semantic", "html": "<p>直属题干.</p>"}]
                }));
            }
            serde_json::from_value(serde_json::json!({
                "title": format!("{prefix}总目录"),
                "filename": "dir-test.html",
                "generator_revision": "test",
                "course_id": format!("{prefix}-course"),
                "teacher": false,
                "questions": questions
            }))
            .unwrap()
        };
        let mut assets = |_src: &str| Err(RenderError::Invalid("unexpected".into()));

        // 17 lessons -> single page, 4 cols, no pager, every lesson returns to root-catalog-1
        let doc17 = build_doc("alpha", 17, "第{i}周练习", 0);
        let html17 = classroom_html(&doc17, &ExportFonts::default(), &mut assets).unwrap();
        let dom17 = kuchikiki::parse_html().one(html17).document_node;
        let data17: Value = serde_json::from_str(&dom17.select_first("#course-data").unwrap().text_contents()).unwrap();
        assert_eq!(data17["root"], "root-catalog-1");
        assert!(data17["pages"].get("root-catalog-2").is_none());
        assert_eq!(data17["counts"]["pages"], 17);
        let root17: String = serde_json::from_str(&dom17.select_first("#packed-page-root-catalog-1").unwrap().text_contents()).unwrap();
        assert!(root17.contains("--card-cols:4;--card-height:98px"), "{root17}");
        assert!(!root17.contains("page-links"));
        assert_eq!(root17.matches("class=\"card\"").count(), 17);
        for (id, meta) in data17["pages"].as_object().unwrap() {
            if meta["kind"] == "lesson" {
                assert_eq!(meta["parent"], "root-catalog-1", "lesson {id} parent mismatch");
            }
        }

        // Renaming IDs/prefixes with identical character lengths preserves identical layout attributes
        let doc17_b = build_doc("gamma", 17, "第{i}周训练", 0);
        let html17_b = classroom_html(&doc17_b, &ExportFonts::default(), &mut assets).unwrap();
        let dom17_b = kuchikiki::parse_html().one(html17_b).document_node;
        let root17_b: String = serde_json::from_str(&dom17_b.select_first("#packed-page-root-catalog-1").unwrap().text_contents()).unwrap();
        assert!(root17_b.contains("--card-cols:4;--card-height:98px"), "{root17_b}");

        // 36 items (34 lessons + 2 direct questions) -> balanced 2 pages (18 + 18) with accurate parents & prev/next
        let doc36 = build_doc("mix", 34, "第{i}周练习", 2);
        let html36 = classroom_html(&doc36, &ExportFonts::default(), &mut assets).unwrap();
        let dom36 = kuchikiki::parse_html().one(html36).document_node;
        let data36: Value = serde_json::from_str(&dom36.select_first("#course-data").unwrap().text_contents()).unwrap();
        assert_eq!(data36["pages"]["root-catalog-1"]["next"], "root-catalog-2");
        assert_eq!(data36["pages"]["root-catalog-2"]["prev"], "root-catalog-1");
        assert!(data36["pages"].get("root-catalog-3").is_none());
        assert_eq!(data36["counts"]["pages"], 36);
        let p1: String = serde_json::from_str(&dom36.select_first("#packed-page-root-catalog-1").unwrap().text_contents()).unwrap();
        let p2: String = serde_json::from_str(&dom36.select_first("#packed-page-root-catalog-2").unwrap().text_contents()).unwrap();
        assert_eq!(p1.matches("class=\"card\"").count(), 18);
        assert_eq!(p2.matches("class=\"card\"").count(), 18);
        assert!(p2.contains(">19</div>") && p2.contains(">36</div>"));
        // Direct questions #35 and #36 live on page 2 and must return to root-catalog-2
        assert_eq!(data36["pages"]["mix-dp1"]["parent"], "root-catalog-2");
        assert_eq!(data36["pages"]["mix-dp2"]["parent"], "root-catalog-2");
    }
}

/// Fingerprint only the classroom layout engine, fonts/styles and runtime contract.
pub fn layout_rules_revision()->String {
 use sha2::{Digest,Sha256};
 hex::encode(Sha256::digest(concat!(include_str!("classroom/engine.rs"),include_str!("../resources/classroom/option_policy.json"),include_str!("../resources/classroom/layout.js"),include_str!("../resources/classroom/runtime.js"),include_str!("../resources/classroom/style.html")).as_bytes()))
}
