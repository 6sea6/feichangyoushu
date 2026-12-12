//! Local maker manifest -> checked v2 package. Approved inputs are immutable.
use crate::{
    CoreError,
    archive::AbsoluteFile,
    course_package::{CourseBinaryValidator, ValidatedCoursePackage},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};
pub trait CourseAssetEncoder {
    fn pack(&self, bytes: &[u8]) -> Result<(Vec<u8>, String), CoreError>;
}
pub struct BuildOptions<'a> {
    pub manifest: &'a Path,
    pub approvals: Option<&'a Path>,
    pub output: &'a Path,
    pub revision: i64,
    pub require_complexity: bool,
    pub require_panel_grid: bool,
    pub replace: bool,
    pub layout_review: Option<&'a Path>,
    pub layout_rules_revision: &'a str,
}
fn invalid(message: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidInput(message.to_string())
}
fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, CoreError> {
    value[key]
        .as_str()
        .ok_or_else(|| invalid(format!("制作清单的{key}须为文字")))
}
fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], CoreError> {
    value[key]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(format!("制作清单缺少{key}数组")))
}
fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn resolve(base: &Path, source: &str) -> Result<PathBuf, CoreError> {
    let joined = base.join(source);
    let mut result = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    return Err(invalid("制作输入路径无效"));
                }
            }
            _ => result.push(component),
        }
    }
    if !result.is_absolute() {
        return Err(invalid("制作输入须由显式绝对清单路径解析"));
    }
    Ok(result)
}
fn read(path: &Path, limit: usize) -> Result<Vec<u8>, CoreError> {
    let file = AbsoluteFile::open(path).map_err(invalid)?;
    let mut bytes = vec![];
    file.reader()
        .map_err(invalid)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("制作输入超过读取预算"));
    }
    Ok(bytes)
}
fn document(path: &Path) -> Result<Value, CoreError> {
    let bytes = read(path, 64 * 1024 * 1024)?;
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    crate::strict_json::parse(bytes, 64 * 1024 * 1024).map_err(Into::into)
}
fn body(html: &str) -> Result<String, CoreError> {
    fn strip(node: &mut crate::export_tree::Node) -> Result<(), CoreError> {
        for (key, value) in &node.attrs {
            if key == "style" {
                let value = value.as_deref().unwrap_or("").to_ascii_lowercase();
                if ["url", "expression", "@", "<", ">", "\\"]
                    .iter()
                    .any(|part| value.contains(part))
                {
                    return Err(invalid("正文样式包含外部或执行内容"));
                }
            }
        }
        node.attrs.retain(|(name, _)| name != "style");
        for child in node
            .children
            .iter_mut()
            .filter_map(crate::export_tree::Tree::element_mut)
        {
            strip(child)?;
        }
        Ok(())
    }
    if html.len() > 16 * 1024 * 1024 {
        return Err(invalid("制作正文超过输入预算"));
    }
    let mut tree = crate::export_tree::parse(html);
    strip(&mut tree)?;
    let body = tree.serialize();
    crate::course_validation::validate_body_html(&body)?;
    Ok(crate::print_rules::math_structure::normalize_math_groups(
        &body,
    ))
}
pub fn build(
    options: &BuildOptions<'_>,
    encoder: &dyn CourseAssetEncoder,
    validator: &dyn CourseBinaryValidator,
) -> Result<Value, CoreError> {
    if !options.manifest.is_absolute() || !options.output.is_absolute() || options.revision < 1 {
        return Err(invalid("制作清单、输出须为绝对路径，版本须为正整数"));
    }
    let output_parent = options.output.parent().ok_or(CoreError::InvalidWorkspace)?;
    std::fs::create_dir_all(output_parent)?;
    let _guard = crate::archive::guard_directories(output_parent).map_err(invalid)?;
    crate::archive::validate_component(
        options
            .output
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("输出名称无效"))?,
    )
    .map_err(invalid)?;
    if options.output.exists() && !options.replace {
        return Err(invalid("输出已存在；覆盖须显式指定--overwrite"));
    }
    if options.output.exists() {
        let _ = AbsoluteFile::open(options.output).map_err(invalid)?;
    }
    let source = document(options.manifest)?;
    let base = options
        .manifest
        .parent()
        .ok_or(CoreError::InvalidWorkspace)?;
    let records = options
        .approvals
        .map(document)
        .transpose()?
        .unwrap_or_else(|| json!([]));
    let mut approvals = HashMap::new();
    for receipt in records
        .as_array()
        .ok_or_else(|| invalid("批准素材记录须为数组"))?
    {
        let id = text(receipt, "id")?;
        if approvals.insert(id, receipt).is_some() {
            return Err(invalid("批准素材记录ID重复"));
        }
    }
    let asset_base = options.approvals.and_then(Path::parent).unwrap_or(base);
    let mut result = json!({"format":"math-bank-course","version":3,"course":{"id":source["id"],"title":source["title"],"revision":options.revision},"chapters":[],"questions":[],"assets":[],"originals":[]});
    for key in ["catalog", "classroom"] {
        if let Some(value) = source.get(key) {
            result["course"][key] = value.clone();
        }
    }
    let mut binaries = BTreeMap::<String, Vec<u8>>::new();
    let mut receipts = Vec::<Value>::new();
    let mut encoded = HashMap::<String, (String, String)>::new();
    let mut total = 0usize;
    for original in source
        .get("originals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let raw = read(&resolve(base, text(original, "src")?)?, 512 * 1024 * 1024)?;
        let name = format!("originals/{}.pdf", digest(&raw));
        total += raw.len();
        if total > 512 * 1024 * 1024 {
            return Err(invalid("制作素材累计超过512MiB"));
        }
        binaries.insert(name.clone(), raw);
        result["originals"].as_array_mut().unwrap().push(json!({"id":original["id"],"title":original["title"],"file":name,"lesson_ids":original["lesson_ids"]}));
    }
    for chapter in array(&source, "chapters")? {
        let mut ch = json!({"id":chapter["id"],"title":chapter["title"],"lessons":[]});
        for lesson in array(chapter, "lessons")? {
            let mut le = json!({"id":lesson["id"],"title":lesson["title"],"sections":[]});
            for section in array(lesson, "sections")? {
                let mut se = json!({"id":section["id"],"title":section["title"],"question_ids":[]});
                for question in array(section, "questions")? {
                    se["question_ids"]
                        .as_array_mut()
                        .unwrap()
                        .push(question["id"].clone());
                    let mut q = json!({"id":question["id"],"number":question.get("number").and_then(Value::as_str).unwrap_or(""),"pages":[]});
                    q["source_key"]=question.get("source_key").cloned().unwrap_or_else(||json!(format!("course:{}:{}",source["id"].as_str().unwrap(),question["id"].as_str().unwrap())));
                    for key in [
                        "knowledge",
                        "methods",
                        "difficulty",
                        "answer_reviewed",
                        "question_type",
                        "score",
                    ] {
                        if let Some(value) = question.get(key) {
                            q[key] = value.clone();
                        }
                    }
                    if let Some(answer) = question["answer_html"]
                        .as_str()
                        .filter(|html| !html.is_empty())
                    {
                        q["answer_html"] = body(answer)?.into();
                    }
                    for page in array(question, "pages")? {
                        let authored=page["layout"]=="authored";
                        let html=if authored {let html=text(page,"html")?;crate::course_validation::validate_authored_html(html)?;html.to_owned()}else{crate::prose::normalize_html(&body(text(page,"html")?)?).html};
                        let html=crate::answer_slots::normalize_html(&html).html;
                        let mut part = json!({"id":page["id"],"html":html,"layout":page.get("layout").cloned().unwrap_or(json!("text")),"compact":page.get("compact").cloned().unwrap_or(json!(false)),"compact_reason":page.get("compact_reason").cloned().unwrap_or(json!("")),"figures":[]});
                        if let Some(classes)=page.get("classes"){part["classes"]=classes.clone();}
                        for figure in page
                            .get("figures")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                        {
                            let aid = figure
                                .get("asset_id")
                                .unwrap_or(&figure["id"])
                                .as_str()
                                .ok_or_else(|| invalid("题图批准身份无效"))?;
                            let receipt = approvals
                                .get(aid)
                                .copied()
                                .ok_or_else(|| invalid(format!("当前素材版本未经批准：{aid}")))?;
                            let revision = receipt
                                .get("candidateRevision")
                                .cloned()
                                .unwrap_or(json!(1));
                            if receipt["userApproval"] != "approved"
                                || receipt
                                    .get("approvedRevision")
                                    .or_else(|| receipt.get("mergedRevision"))
                                    != Some(&revision)
                            {
                                return Err(invalid(format!("当前素材版本未经批准：{aid}")));
                            }
                            let raw = read(
                                &resolve(asset_base, text(receipt, "candidate")?)?,
                                512 * 1024 * 1024,
                            )?;
                            let selected =
                                read(&resolve(base, text(figure, "src")?)?, 512 * 1024 * 1024)?;
                            if raw != selected {
                                return Err(invalid(format!("题图不是当前已批准候选：{aid}")));
                            }
                            let hash = digest(&raw);
                            let (name, _extension) = if let Some(packed) = encoded.get(&hash) {
                                packed.clone()
                            } else {
                                let (packed, extension) = encoder.pack(&raw)?;
                                if !["svg", "png", "webp"].contains(&extension.as_str()) {
                                    return Err(invalid("编码器生成了不允许的课程素材格式"));
                                }
                                let name = format!("assets/{}.{}", digest(&packed), extension);
                                total += packed.len();
                                if total > 512 * 1024 * 1024 {
                                    return Err(invalid("制作素材累计超过512MiB"));
                                }
                                binaries.insert(name.clone(), packed);
                                let entry = (name, extension);
                                encoded.insert(hash, entry.clone());
                                entry
                            };
                            let new_receipt =
                                json!({"id":aid,"file":name,"approved_revision":revision});
                            if let Some(old) =
                                receipts.iter_mut().find(|receipt| receipt["id"] == aid)
                            {
                                *old = new_receipt;
                            } else {
                                receipts.push(new_receipt);
                            }
                            let mut item = json!({"id":figure["id"],"asset_id":aid,"src":format!("/{name}"),"alt":figure.get("alt").cloned().unwrap_or(json!("")),"label":figure.get("label").cloned().unwrap_or(json!(""))});
                            for key in ["placement", "layout_revision"] {
                                if let Some(value) = figure.get(key) {
                                    item[key] = value.clone();
                                }
                            }
                            if authored {
                                fn rewrite(node:&mut crate::export_tree::Node,source:&str,target:&str){
                                    if node.tag=="img"&&node.attr("src")==Some(source){node.set_attr("src",target);}
                                    for child in node.children.iter_mut().filter_map(crate::export_tree::Tree::element_mut){rewrite(child,source,target);}
                                }
                                let mut tree=crate::export_tree::parse(part["html"].as_str().unwrap());
                                rewrite(&mut tree,text(figure,"src")?,&format!("/{name}"));part["html"]=tree.serialize().into();
                            }
                            part["figures"].as_array_mut().unwrap().push(item);
                        }
                        q["pages"].as_array_mut().unwrap().push(part);
                    }
                    if let Some(plan) = question.get("print_layout") {
                        q["print_layout"] = plan.clone();
                        if let Some(html) = plan["html"].as_str() {
                            q["print_layout"]["html"] = body(html)?.into();
                        }
                    }
                    if q["question_type"]=="选择题" || q.get("question_type").is_none()&&section["title"]=="选择题" {
                        for page in q["pages"].as_array_mut().unwrap(){if let Some(source)=page["html"].as_str(){let(html,moved)=crate::choice_text::repair_source(source);if moved{page["html"]=html.into();}}}
                        if let Some(source)=q["print_layout"]["html"].as_str(){let(html,moved)=crate::choice_text::repair_source(source);if moved{q["print_layout"]["html"]=html.into();}}
                    }
                    let all = q["pages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .flat_map(|page| page["figures"].as_array().unwrap())
                        .filter_map(|figure| figure["id"].as_str())
                        .collect::<HashSet<_>>();
                    let specs = q["print_layout"]
                        .get("figures")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    if options.require_complexity
                        && all.iter().any(|id| {
                            !specs
                                .iter()
                                .any(|spec| spec["id"] == *id && crate::print_content::effective_figure_spec(&q,spec).get("complexity").is_some())
                        })
                    {
                        return Err(invalid("新制作题图缺少复杂程度标注"));
                    }
                    if options.require_panel_grid
                        && specs.iter().any(|spec| {
                            spec["role"] == "composite" && spec.get("panel_grid").is_none()
                        })
                    {
                        return Err(invalid("新制作复合图缺少panel_grid行列标记"));
                    }
                    result["questions"].as_array_mut().unwrap().push(q);
                }
                le["sections"].as_array_mut().unwrap().push(se);
            }
            ch["lessons"].as_array_mut().unwrap().push(le);
        }
        result["chapters"].as_array_mut().unwrap().push(ch);
    }
    result["assets"] = receipts.into();
    crate::course_validation::validate_manifest_structure(&result)?;
    let mut temporary = tempfile::NamedTempFile::new_in(output_parent)?;
    {
        let mut zip = zip::ZipWriter::new(temporary.as_file_mut());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("manifest.json", options).map_err(invalid)?;
        zip.write_all(
            crate::compat_json::serialize(
                &result,
                crate::compat_json::PythonJsonStyle::CourseCompact,
            )
            .map_err(invalid)?
            .as_bytes(),
        )?;
        for (name, bytes) in &binaries {
            zip.start_file(name, options).map_err(invalid)?;
            zip.write_all(bytes)?;
        }
        zip.finish().map_err(invalid)?;
    }
    temporary.as_file().sync_all()?;
    let temporary = temporary.into_temp_path();
    let mut input = AbsoluteFile::open(&temporary).map_err(invalid)?;
    let staging = tempfile::tempdir_in(output_parent)?;
    let checked = ValidatedCoursePackage::open(&mut input, staging.path(), validator, || false)?;
    let package_digest = checked.digest().to_owned();
    if let Some(review)=options.layout_review {
        crate::layout_review::require(review,checked.manifest(),&package_digest,options.layout_rules_revision)?;
    }
    drop(checked);
    drop(input);
    let bytes = std::fs::read(&temporary)?;
    let hash = digest(&bytes);
    if options.replace {
        temporary.persist(options.output)
    } else {
        temporary.persist_noclobber(options.output)
    }
    .map_err(|error| CoreError::Io(error.error))?;
    Ok(
        json!({"file":options.output,"course":result["course"],"questions":result["questions"].as_array().unwrap().len(),"assets":result["assets"].as_array().unwrap().len(),"originals":result["originals"].as_array().unwrap().len(),"sha256":hash,"digest":package_digest}),
    )
}
