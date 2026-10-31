//! Export the current library through the same checked v3 package contract as import.
use crate::{
    CoreError, Workspace,
    archive::AbsoluteFile,
    course_catalog::LegacyCatalog,
    course_package::{CourseBinaryValidator, ValidatedCoursePackage},
    originals::OriginalMetadata,
};
use kuchikiki::traits::TendrilSink;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

const COURSE_ID: &str = "math-bank-library";
fn invalid(error: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidInput(error.to_string())
}
fn identity(prefix: &str, value: &str) -> String {
    format!("{prefix}{}", hex::encode(Sha256::digest(value.as_bytes())))
}
fn valid_content_id(id:&str)->bool{!id.is_empty()&&id.bytes().all(|c|c.is_ascii_alphanumeric()||b"_.-".contains(&c))}
fn checkpoint(cancel: &mut impl FnMut() -> bool) -> Result<(), CoreError> {
    if cancel() {
        Err(CoreError::Cancelled)
    } else {
        Ok(())
    }
}

fn remap(value: &mut Value, ids: &HashMap<String, String>) {
    match value {
        Value::String(_) => {}
        Value::Array(values) => {
            for value in values {
                remap(value, ids);
            }
        }
        Value::Object(values) => {
            for (key,value) in values.iter_mut() {
                if key=="id"||key=="reuse_of" {if let Some(next)=value.as_str().and_then(|id|ids.get(id)){*value=next.clone().into();}}
                else if key=="html" {if let Some(text)=value.as_str(){let mut text=text.to_owned();for (old,new) in ids {for quote in ['\"','\'']{text=text.replace(&format!("data-figure-id={quote}{old}{quote}"),&format!("data-figure-id={quote}{new}{quote}"));}}*value=text.into();}}
                else {remap(value, ids);}
            }
        }
        _ => {}
    }
}
fn html_assets(html: &str, assets: &mut HashSet<String>) -> Result<(), CoreError> {
    let document = kuchikiki::parse_html().one(html).document_node;
    for image in document
        .select("img")
        .map_err(|_| invalid("题图引用无效"))?
    {
        let attrs = image.attributes.borrow();
        let name = attrs
            .get("src")
            .and_then(|src| src.strip_prefix('/'))
            .ok_or_else(|| invalid("题图须为受管素材"))?;
        crate::course_validation::asset_name(name, false)?;
        assets.insert(name.into());
    }
    Ok(())
}

/// Classroom serialization does not need print annotations. Retain the current
/// body's annotations as instance hints when materializing authored pages.
fn print_hints(question:&Value,pages:&Value)->Result<Option<Value>,CoreError>{
    use crate::export_tree::{Node,Tree};
    let mut by_source=HashMap::<String,Value>::new();
    fn visit(node:&Node,inherited:&Value,result:&mut HashMap<String,Value>)->Result<(),CoreError>{
        let mut hints=inherited.clone();
        for (attr,key) in [("data-print-role","role"),("data-print-complexity","complexity")] {
            if let Some(value)=node.attr(attr){hints[key]=value.into();}
        }
        for (attr,key) in [("data-print-panel-rows","rows"),("data-print-panel-columns","columns")] {
            if let Some(value)=node.attr(attr){hints["panel_grid"][key]=value.parse::<u64>().map_err(|_|invalid("组合图行列标记无效"))?.into();}
        }
        if node.tag=="img"&&!hints.as_object().unwrap().is_empty(){
            let source=node.attr("src").ok_or_else(||invalid("打印标记缺少图片来源"))?;
            if result.get(source).is_some_and(|prior|prior!=&hints){return Err(invalid("同题相同素材存在不同打印标记，请按实例确认后再导出"));}
            result.insert(source.into(),hints.clone());
        }
        for child in node.children.iter().filter_map(Tree::element){visit(child,&hints,result)?;}
        Ok(())
    }
    let fallback=vec![json!({"html":question["stem_html"]})];
    let source_pages=question["pages"].as_array().filter(|p|!p.is_empty()).unwrap_or(&fallback);
    for page in source_pages{visit(&crate::export_tree::parse(page["html"].as_str().unwrap_or("")),&json!({}),&mut by_source)?;}
    let mut plan=question.get("print_layout").filter(|p|!p.is_null()).cloned().unwrap_or_else(||json!({}));
    let mut specs=plan["figures"].as_array().cloned().unwrap_or_default();
    for figure in pages.as_array().into_iter().flatten().flat_map(|p|p["figures"].as_array().into_iter().flatten()){
        if let Some(hints)=figure["src"].as_str().and_then(|source|by_source.get(source)){
            if let Some(existing)=specs.iter_mut().find(|spec|spec["id"]==figure["id"]){
                if existing.get("reuse_of").is_none(){for (key,value) in hints.as_object().unwrap(){if existing.get(key).is_none(){existing[key]=value.clone();}}}
            }else{let mut spec=hints.clone();spec["id"]=figure["id"].clone();specs.push(spec);}
        }
    }
    if !specs.is_empty(){plan["figures"]=specs.into();}
    Ok((!plan.as_object().unwrap().is_empty()).then_some(plan))
}

#[cfg(test)]
mod print_hint_tests{
    use super::*;
    #[test]
    fn materialized_reuse_retains_inheritance_and_remaps_both_instance_links(){
        let question=json!({"pages":[{"html":"<div class=\"figure-group\"><img src=\"/assets/main.png\" data-print-role=\"diagram\" data-print-complexity=\"standard\"></div><div class=\"figure-group\"><img src=\"/assets/spare.png\" data-print-role=\"diagram\" data-print-complexity=\"standard\"></div>"}],"print_layout":{"figures":[{"id":"main"},{"id":"spare","reuse_of":"main","repeat":true,"label":"main"}]}});
        let mut pages=json!([{"figures":[{"id":"main","src":"/assets/main.png"},{"id":"spare","src":"/assets/spare.png"}]}]);
        let mut plan=print_hints(&question,&pages).unwrap().unwrap();
        crate::course_validation::validate_print_layout(&plan,pages.as_array().unwrap()).unwrap();
        let ids=HashMap::from([("main".to_owned(),"renamed-main".to_owned()),("spare".to_owned(),"renamed-spare".to_owned())]);
        remap(&mut plan,&ids);remap(&mut pages,&ids);
        assert_eq!(plan["figures"][1]["id"],"renamed-spare");assert_eq!(plan["figures"][1]["reuse_of"],"renamed-main");assert_eq!(plan["figures"][1]["label"],"main");
        crate::course_validation::validate_print_layout(&plan,pages.as_array().unwrap()).unwrap();
    }
    #[test]
    fn materialized_pages_keep_composite_roles_and_grid_without_changing_source(){
        let question=json!({"source_key":"independent:original","pages":[{"html":"<div class=\"figure-group\"><img src=\"/assets/example.png\" data-print-role=\"composite\" data-print-complexity=\"standard\" data-print-panel-rows=\"1\" data-print-panel-columns=\"2\"></div>"}]});
        let before=question.clone();let pages=json!([{"figures":[{"id":"materialized-instance","src":"/assets/example.png"}]}]);
        let plan=print_hints(&question,&pages).unwrap().unwrap();
        assert_eq!(plan,json!({"figures":[{"id":"materialized-instance","role":"composite","complexity":"standard","panel_grid":{"rows":1,"columns":2}}]}));
        assert_eq!(question,before);
    }
}

impl Workspace {
    pub fn library_export(
        &self,
        target: &Path,
        validator: &dyn CourseBinaryValidator,
        mut cancel: impl FnMut() -> bool,
    ) -> Result<Value, CoreError> {
        self.library_export_with_pages(target,validator,&mut cancel,&mut |question| {
            let semantic=question.get("course_layout").and_then(Value::as_array).filter(|p|!p.is_empty());
            if let Some(pages)=semantic {if question["body_edited"]!=true && crate::course_merge::matches_compatibility_pages(&question["pages"],pages)? {return Ok(json!({"pages":pages}));}}
            let mut pages=question.get("pages").and_then(Value::as_array).cloned().unwrap_or_else(||vec![json!({"id":"body","html":question["stem_html"]})]);
            for (i,page) in pages.iter_mut().enumerate(){
                let mut root=crate::export_tree::parse(page["html"].as_str().unwrap_or(""));
                fn strip(node:&mut crate::export_tree::Node){node.children.retain(|child| !["slide-head","source-note","back-link","fig-tools","page-links"].iter().any(|name|child.has_class(name)));for child in node.children.iter_mut().filter_map(crate::export_tree::Tree::element_mut){strip(child);}}
                strip(&mut root);page["html"]=root.serialize().into();page["layout"]="authored".into();
                if let Some(old)=semantic.and_then(|p|p.get(i)).and_then(|p|p.get("figures")){page["figures"]=old.clone();}
            }
            Ok(json!({"pages":pages}))
        })
    }

    pub fn library_export_with_pages(
        &self,target:&Path,validator:&dyn CourseBinaryValidator,mut cancel:impl FnMut()->bool,
        page_source:&mut dyn FnMut(&Value)->Result<Value,CoreError>,
    )->Result<Value,CoreError>{
        let _destination = crate::output::target_guard(self.config(), target, true)?;
        checkpoint(&mut cancel)?;
        // Keep the workspace writer lock until binaries have been pinned into the ZIP.
        // This prevents edits/restores from mixing database and file revisions.
        let connection = self.connection()?;
        let mut statement = connection.prepare("SELECT id,payload FROM questions ORDER BY id")?;
        let questions = statement
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .map(|row| {
                let (id, payload) = row?;
                crate::workspace::decode_record(id, &payload)
            })
            .collect::<Result<Vec<_>, CoreError>>()?;
        drop(statement);
        if questions.is_empty() {
            return Err(invalid("题库为空，没有可导出的题目"));
        }
        let mut statement = connection.prepare("SELECT payload FROM datasets ORDER BY rowid")?;
        let datasets = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .map(|row| Ok(serde_json::from_str::<Value>(&row?)?))
            .collect::<Result<Vec<_>, CoreError>>()?;
        let catalog = LegacyCatalog::bundled()?;
        let mut ordered = catalog.ordered_questions(&questions, &datasets)?;
        let mut seen: HashSet<_> = ordered.iter().map(|q| q["id"].to_string()).collect();
        // Manually created / uncatalogued questions are also part of the full library.
        for question in questions {
            if seen.insert(question["id"].to_string()) {
                ordered.push(question);
            }
        }
        let revision: i64 = connection.query_row(
            "SELECT CAST(value AS INTEGER) FROM workspace_meta WHERE key='revision'",
            [],
            |row| row.get(0),
        )?;
        let mut revision = json!(revision.max(1));
        if let Some(previous) = datasets.iter().find(|course| course["id"] == COURSE_ID) {
            let old = previous["revision"].to_string();
            let current = revision.to_string();
            if (old.len(), &old) > (current.len(), &current) {
                revision = previous["revision"].clone();
            }
        }
        let revision = crate::course_merge::increment_revision(Some(&revision))?;
        let mut manifest = json!({"format":"math-bank-course","version":3,
            "course":{"id":COURSE_ID,"title":"全部题库","revision":revision,"catalog":{
                "source":{"id":"library-export","title":"全部题库"},"paths":{},"section_sources":{}}},
            "chapters":[],"questions":[],"assets":[],"originals":[]});
        let mut groups = HashMap::<String, usize>::new();
        let mut page_ids=HashSet::new();let mut figure_ids=HashSet::new();
        let mut asset_receipts=BTreeMap::<String,String>::new();
        let mut original_lessons = HashMap::<(String, String), HashSet<String>>::new();
        let mut assets = HashSet::new();
        for question in ordered {
            checkpoint(&mut cancel)?;
            let source = question["source_key"]
                .as_str()
                .ok_or_else(|| invalid("题目缺少来源身份"))?;
            let qid = identity("q", source);
            let mut path = catalog.navigation_path(&question)?;
            let mut nodes = path.as_array().cloned().unwrap_or_default();
            // Complete only missing levels; existing logical paths remain unchanged.
            for (index, kind, fallback) in [
                (0, "course", "未分类资料"),
                (1, "chapter", "未分类章节"),
                (2, "lesson", "未分类课时"),
            ] {
                if nodes.get(index).is_none_or(|node| node["kind"] != kind) {
                    nodes.insert(
                        index,
                        json!({"id":format!("library-{kind}"),"kind":kind,"title":fallback}),
                    );
                }
            }
            if nodes.last().is_none_or(|node| node["kind"] != "section") {
                nodes.push(json!({"id":"library-section","kind":"section","title":"题目"}));
            }
            path = nodes.into();
            // Legacy catalog identifiers may contain Chinese; normalize their identities
            // without changing titles or merging distinct paths.
            for node in path.as_array_mut().unwrap() {
                let id = node["id"].as_str().ok_or_else(|| invalid("目录身份无效"))?;
                if id.len() > 160
                    || !id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c))
                {
                    node["id"] = identity("n", id).into();
                }
            }
            let mut source_node = catalog.navigation_source(&question)?;
            let source_id = source_node["id"].as_str().unwrap();
            if source_id.len() > 160
                || !source_id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c))
            {
                source_node["id"] = identity("s", source_id).into();
            }
            if source_node["title"]
                .as_str()
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                source_node["title"] = "原资料".into();
            }
            let group = serde_json::to_string(&json!([path,source_node]))?;
            let sid = identity("s", &group);
            let lid = identity("l", &group);
            let group_index = if let Some(index) = groups.get(&group) {
                *index
            } else {
                let index = manifest["chapters"].as_array().unwrap().len();
                manifest["chapters"].as_array_mut().unwrap().push(json!({"id":identity("c",&group),"title":path[1]["title"],
                    "lessons":[{"id":lid,"title":path[2]["title"],"sections":[{"id":sid,"title":path.as_array().unwrap().last().unwrap()["title"],"question_ids":[]}]}]}));
                manifest["course"]["catalog"]["paths"][&sid] = path;
                manifest["course"]["catalog"]["section_sources"][&sid] = source_node;
                groups.insert(group, index);
                index
            };
            manifest["chapters"][group_index]["lessons"][0]["sections"][0]["question_ids"]
                .as_array_mut()
                .unwrap()
                .push(qid.clone().into());
            if let (Some(course), Some(lesson)) = (
                question["course_id"].as_str(),
                question["source_lesson"].as_str(),
            ) {
                original_lessons
                    .entry((course.into(), lesson.into()))
                    .or_default()
                    .insert(lid);
            }
            let prepared=page_source(&question)?;
            let mut pages=prepared["pages"].clone();
            let print_plan=print_hints(&question,&pages)?;
            let mut ids = HashMap::new();
            for (pi, page) in pages.as_array_mut().unwrap().iter_mut().enumerate() {
                if let Some(id) = page["id"].as_str() {
                    let mut next=id.to_owned();
                    if !valid_content_id(&next)||!page_ids.insert(next.clone()) {next=format!("{qid}p{pi}");while !page_ids.insert(next.clone()){next.push('x');}}
                    page["id"]=next.into();
                }
                for (fi, figure) in page
                    .get("figures")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    if let Some(id) = figure["id"].as_str() {
                        let mut next=id.to_owned();
                        if !valid_content_id(&next)||!figure_ids.insert(next.clone()){next=format!("{qid}p{pi}f{fi}");while !figure_ids.insert(next.clone()){next.push('x');}}
                        ids.insert(id.into(),next);
                    }
                }
            }
            for page in pages.as_array_mut().unwrap(){
                if let Some(figures)=page.get_mut("figures"){remap(figures,&ids);}
                let mut body=json!({"html":page["html"]});remap(&mut body,&ids);page["html"]=body["html"].clone();
            }
            for page in pages.as_array_mut().unwrap() {
                for figure in page
                    .get_mut("figures")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    let file = figure["src"]
                        .as_str()
                        .and_then(|s| s.strip_prefix('/'))
                        .ok_or_else(|| invalid("题图引用无效"))?
                        .to_owned();
                    crate::course_validation::asset_name(&file, false)?;
                    let mut aid=figure["asset_id"].as_str().filter(|id|valid_content_id(id)).map(str::to_owned).unwrap_or_else(||identity("a",&file));
                    if asset_receipts.get(&aid).is_some_and(|old|old!=&file){aid=identity("a",&file);while asset_receipts.get(&aid).is_some_and(|old|old!=&file){aid.push('x');}}
                    asset_receipts.insert(aid.clone(),file.clone());figure["asset_id"]=aid.into();
                    assets.insert(file);
                }
            }
            let mut result=json!({"id":qid,"source_key":source,"pages":pages});
            for field in [
                "number",
                "question_type",
                "knowledge",
                "methods",
                "difficulty",
                "answer_html",
                "answer_reviewed",
                "print_layout",
                "classroom_layout",
            ] {
                if let Some(value) = question.get(field).filter(|v| !v.is_null()) {
                    result[field] = value.clone();
                }
            }
            if let Some(plan)=print_plan{result["print_layout"]=plan;}
            if let Some(layout) = result.get_mut("print_layout") {
                remap(layout, &ids);
            }
            if let Some(number)=prepared.get("number"){result["number"]=number.clone();}
            // The library can derive a type from retained teacher/classification
            // notes. Publish that effective type without publishing private notes.
            result["question_type"]=crate::export_input::question_type(&question).into();
            for page in result["pages"].as_array().unwrap(){html_assets(page["html"].as_str().unwrap(),&mut assets)?;}
            if let Some(answer) = result["answer_html"].as_str() {
                html_assets(answer, &mut assets)?;
            }
            manifest["questions"].as_array_mut().unwrap().push(result);
        }
        let parent = target.parent().ok_or(CoreError::InvalidWorkspace)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        let mut originals = BTreeMap::<String, (Value, OriginalMetadata)>::new();
        for dataset in &datasets {
            for original in dataset["originals"].as_array().into_iter().flatten() {
                let mut lessons = HashSet::new();
                for lesson in original["lesson_ids"].as_array().into_iter().flatten() {
                    if let Some(mapped) = original_lessons.get(&(
                        dataset["id"].as_str().unwrap().into(),
                        lesson.as_str().unwrap().into(),
                    )) {
                        lessons.extend(mapped.iter().cloned());
                    }
                }
                if lessons.is_empty() {
                    continue;
                }
                let metadata: OriginalMetadata = serde_json::from_value(original.clone())?;
                let file = format!("originals/{}.pdf", metadata.sha256);
                let entry=originals.entry(file.clone()).or_insert_with(||(json!({"id":format!("o{}",metadata.sha256),"title":original["title"],"file":file,"lesson_ids":[]}),metadata));
                let mut associated: HashSet<String> = entry.0["lesson_ids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().into())
                    .collect();
                associated.extend(lessons);
                let mut associated: Vec<_> = associated.into_iter().collect();
                associated.sort();
                entry.0["lesson_ids"] = json!(associated);
            }
        }
        let mut assets: Vec<_> = assets.into_iter().collect();
        assets.sort();
        let registered_assets: HashSet<_> = asset_receipts.values().cloned().collect();
        for file in &assets {if !registered_assets.contains(file){let mut aid=identity("a",file);while asset_receipts.contains_key(&aid){aid.push('x');}asset_receipts.insert(aid,file.clone());}}
        manifest["assets"] = asset_receipts.iter().map(|(id,file)|json!({"id":id,"file":file,"approved_revision":1})).collect();
        manifest["originals"] = originals.values().map(|(entry, _)| entry.clone()).collect();
        // File references are checked when collected (and original metadata by
        // write_verified_original). Validate the complete manifest once, from
        // the actual ZIP below, before publishing any output.
        {
            let mut zip = zip::ZipWriter::new(temporary.as_file_mut());
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zip.start_file("manifest.json", options).map_err(invalid)?;
            {
                let mut buffered = std::io::BufWriter::with_capacity(64 * 1024, &mut zip);
                serde_json::to_writer(&mut buffered, &manifest)?;
                // Drain the buffer without forcing an extra DEFLATE sync flush.
                buffered.into_inner().map_err(|error| error.into_error())?;
            }
            for name in &assets {
                checkpoint(&mut cancel)?;
                let file = AbsoluteFile::open(self.config().root().join(name)).map_err(invalid)?;
                zip.start_file(name, options).map_err(invalid)?;
                std::io::copy(&mut file.reader().map_err(invalid)?, &mut zip)?;
            }
            for (name, (_, metadata)) in &originals {
                checkpoint(&mut cancel)?;
                zip.start_file(name, options).map_err(invalid)?;
                crate::originals::write_verified_original(
                    self.config().root(),
                    metadata,
                    512 * 1024 * 1024,
                    &mut zip,
                )
                .map_err(invalid)?;
            }
            zip.finish().map_err(invalid)?;
        }
        drop(statement);
        drop(connection);
        checkpoint(&mut cancel)?;
        temporary.as_file().sync_all()?;
        let bytes = temporary.as_file().metadata()?.len();
        let temporary = temporary.into_temp_path();
        // Validate the actual ZIP through the normal import reader before publication.
        let mut input = AbsoluteFile::open(&temporary).map_err(invalid)?;
        let checked = ValidatedCoursePackage::open(&mut input, parent, validator, &mut cancel)?;
        drop(checked);
        drop(input);
        checkpoint(&mut cancel)?;
        temporary
            .persist(target)
            .map_err(|error| CoreError::Io(error.error))?;
        Ok(
            json!({"filename":target.file_name().and_then(|s|s.to_str()).unwrap_or(""),"bytes":bytes,
            "count":manifest["questions"].as_array().unwrap().len(),"assets":assets.len(),"originals":originals.len()}),
        )
    }
}
