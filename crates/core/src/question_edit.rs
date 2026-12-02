use std::collections::{BTreeMap,HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use html5ever::{QualName, local_name, namespace_url, ns};
use kuchikiki::traits::TendrilSink;
use kuchikiki::{NodeData, NodeRef};
use regex::Regex;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::CoreError;
use crate::course_validation::{search_text, validate_print_layout};

pub(crate) const SAFE_TAGS: &str = "section div p span h1 h2 h3 h4 h5 h6 br hr img ul ol li table caption thead tbody tr td th b strong i em sub sup svg g path line polyline polygon circle ellipse rect text defs marker math mi mn mo mrow mfrac msup msub msqrt mroot msubsup munderover munder mover mtable mtr mtd annotation semantics mtext mfenced menclose mspace mpadded mphantom mmultiscripts mstyle none mprescripts";
pub(crate) const SAFE_ATTRIBUTES: &str = "id class title alt width height viewbox d x y x1 y1 x2 y2 cx cy r rx ry points fill stroke stroke-width transform xmlns display mathvariant encoding colspan rowspan data-latex data-math-role data-transcription-status notation columnalign rowalign lspace rspace stretchy fence separator accent accentunder linethickness open close separators mathsize scriptlevel displaystyle columnspacing rowspacing data-figure-id data-print-role data-print-complexity data-print-panel-rows data-print-panel-columns data-blank-width-mm data-blank-width-em";
const MAXIMUM_ASSET_BYTES: u64 = 64 * 1024 * 1024;

pub trait EditedAssetValidator {
    fn validate(&self, bytes: &[u8], extension: &str) -> Result<(), CoreError>;
}

pub struct RenderedFormulas {pub html:String,pub warnings:Vec<String>,pub sources:Vec<String>}
pub trait FormulaRenderer {fn render(&self,html:&str)->Result<RenderedFormulas,CoreError>;}

pub(crate) fn prepare_inline_assets(changes:&Map<String,Value>,validator:&dyn EditedAssetValidator)->Result<(Map<String,Value>,BTreeMap<String,Vec<u8>>),CoreError> {
    fn html(source:&str,assets:&mut BTreeMap<String,Vec<u8>>,validator:&dyn EditedAssetValidator)->Result<String,CoreError> {
        use base64::{Engine,alphabet,engine::{GeneralPurpose,GeneralPurposeConfig}};
        if !source.contains("data:") {return Ok(source.into());}
        let document=parse(source)?;
        for node in document.descendants() {
            let Some(element)=node.as_element() else {continue;};
            if element.name.local.as_ref()!="img" {continue;}
            if node.inclusive_ancestors().any(|ancestor|ancestor.as_element().is_some_and(|element| {
                ["script","style","iframe","object","embed","form","button"].contains(&element.name.local.as_ref()) || element.attributes.borrow().get("class").is_some_and(|classes|classes.split_whitespace().any(|value|["fig-tools","back-link","source-note","page-links"].contains(&value)))
            })) {continue;}
            let mut attributes=element.attributes.borrow_mut();
            let Some(source)=attributes.get("src").filter(|source|source.starts_with("data:")) else {continue;};
            let (header,encoded)=source.split_once(',').filter(|(header,_)|header.contains(";base64")).ok_or_else(||invalid("内嵌图片必须为base64数据"))?;
            let _=header;
            if encoded.len() as u64>MAXIMUM_ASSET_BYTES*4/3+4 {return Err(invalid("内嵌图片超过素材输入上限"));}
            let engine=GeneralPurpose::new(&alphabet::STANDARD,GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true));
            let bytes=engine.decode(encoded).map_err(|_|invalid("内嵌图片base64无效"))?;
            let extension=if bytes.starts_with(b"\x89PNG"){"png"}else if bytes.starts_with(b"\xff\xd8"){"jpg"}else if bytes.starts_with(b"RIFF")&&bytes.get(8..12)==Some(b"WEBP"){"webp"}else if bytes.starts_with(b"GIF"){"gif"}else if bytes.iter().take(1000).copied().collect::<Vec<_>>().windows(4).any(|window|window.eq_ignore_ascii_case(b"<svg")){"svg"}else{return Err(invalid("仅允许PNG/JPEG/WEBP/GIF/SVG内嵌图片"));};
            validator.validate(&bytes,extension)?;
            let name=format!("assets/{}.{}",hex::encode(Sha256::digest(&bytes)),extension);
            attributes.insert("src",format!("/{name}"));
            assets.entry(name).or_insert(bytes);
        }
        let mut output=String::new();sanitize_node(&document,&mut output,false,0,true)?;Ok(output)
    }
    let mut changes=changes.clone();let mut assets=BTreeMap::new();
    for field in ["stem_html","answer_html"] {if let Some(value)=changes.get_mut(field){*value=html(text(value,field)?,&mut assets,validator)?.into();}}
    if let Some(pages)=changes.get_mut("pages").and_then(Value::as_array_mut) {for page in pages {if let Some(value)=page.get_mut("html"){*value=html(text(value,"题目页HTML")?,&mut assets,validator)?.into();}}}
    Ok((changes,assets))
}

#[cfg(test)]
mod inline_tests {
    use super::*;
    struct NoImages;
    impl EditedAssetValidator for NoImages {
        fn validate(&self,_bytes:&[u8],_extension:&str)->Result<(),CoreError>{panic!("suppressed image must not be decoded or staged")}
    }
    #[test]
    fn suppressed_image_itself_never_enters_staged_asset_set() {
        let changes=json!({"stem_html":"<p>应保留</p><img class=\"fig-tools\" src=\"data:unused;base64,bm90LWFuLWltYWdl\">"});
        let (changes,assets)=prepare_inline_assets(changes.as_object().unwrap(),&NoImages).unwrap();
        assert!(assets.is_empty());
        assert_eq!(changes["stem_html"],"<p>应保留</p>");
    }
}

pub fn normalize_question_edit_with_renderer(existing:&Value,changes:&Map<String,Value>,assets:&Path,renderer:&dyn FormulaRenderer)->Result<Value,CoreError> {
    normalize_edit(existing,changes,assets,Some(renderer))
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

pub(crate) fn repaginate_classroom(record: &mut Value, split: &Map<String, Value>, assets: &Path) -> Result<(), CoreError> {
    let [page_id, new_id, offset, new_figures] = ["page_id", "new_page_id", "split_offset", "new_figure_ids"]
        .map(|key| split.get(key).unwrap_or(&Value::Null));
    if split.len() != 4 || record["content_version"] != 3 || record["body_edited"] != false {
        return Err(invalid("课堂分页维护要求未编辑的语义正文和完整分页参数"));
    }
    let new_id = text(new_id, "续页ID")?;
    if new_id.is_empty() || !new_id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)) {
        return Err(invalid("续页ID无效"));
    }
    let mut pages = record["course_layout"].as_array().cloned().ok_or_else(|| invalid("缺少语义页"))?;
    if !crate::course_merge::matches_compatibility_pages(&record["pages"], &pages)?
        || pages.iter().any(|page| page["id"] == new_id)
    {
        return Err(invalid("现有正文与语义页不一致或续页ID已存在"));
    }
    let index = pages.iter().position(|page| &page["id"] == page_id).ok_or_else(|| invalid("找不到待拆分页"))?;
    let source = text(&pages[index]["html"], "正文页")?;
    let offset = offset.as_u64().and_then(|value| usize::try_from(value).ok())
        .filter(|&value| value > 0 && value < source.len() && source.is_char_boundary(value))
        .ok_or_else(|| invalid("分页位置无效"))?;
    let (first, second) = source.split_at(offset);
    let tree = crate::export_tree::parse(source);
    if !["bottom", "text"].contains(&pages[index]["layout"].as_str().unwrap_or(""))
        || !crate::figure_anchors::references(&tree)?.is_empty()
        || format!("{}{}", crate::export_tree::parse(first).serialize(), crate::export_tree::parse(second).serialize()) != tree.serialize()
        || first.trim().is_empty() || second.trim().is_empty()
    {
        return Err(invalid("只允许在完整正文段落之间拆分无固定锚点的课堂页"));
    }
    let (first, second) = (first.to_owned(), second.to_owned());
    let mut continuation = pages[index].clone();
    pages[index]["html"] = first.into();
    continuation["id"] = new_id.into();
    continuation["html"] = second.into();
    let originals = pages[index]["figures"].as_array_mut().ok_or_else(|| invalid("缺少原图清单"))?;
    let ids = new_figures.as_array().filter(|ids| ids.len() == originals.len())
        .ok_or_else(|| invalid("续页图形与原图数量不一致"))?;
    let mut figures = Vec::with_capacity(ids.len());
    let revision = format!("pagination-{new_id}");
    for (original, new_figure_id) in originals.iter_mut().zip(ids) {
        let new_figure_id = text(new_figure_id, "续页题图ID")?;
        if new_figure_id.is_empty() {
            return Err(invalid("续页题图ID不能为空"));
        }
        original["layout_revision"] = revision.clone().into();
        let mut figure = original.clone();
        figure["id"] = new_figure_id.into();
        figures.push(figure);
        if let Some(specs) = record.get_mut("print_layout").and_then(|plan| plan.get_mut("figures")).and_then(Value::as_array_mut) {
            if let Some(mut spec) = specs.iter().find(|spec| spec["id"] == original["id"]).cloned() {
                if spec["repeat"] == true || spec.get("reuse_of").is_some() {
                    return Err(invalid("明确要求重复打印的图形需要单独排版"));
                }
                spec["id"] = new_figure_id.into();
                specs.push(spec);
            }
        }
    }
    continuation["figures"] = figures.into();
    pages.insert(index + 1, continuation);
    if let Some(plan) = record.get("print_layout") {
        crate::course_validation::validate_print_layout(plan, &pages)?;
    }
    record["pages"] = crate::course_merge::compatibility_pages(&pages)?;
    record["stem_html"] = record["pages"].as_array().unwrap().iter()
        .map(|page| format!("<div class=\"source-page\">{}</div>", page["html"].as_str().unwrap()))
        .collect::<String>().into();
    record["course_layout"] = pages.into();
    validate_edited_question_content(record, assets)
}

fn text<'value>(value: &'value Value, field: &str) -> Result<&'value str, CoreError> {
    value
        .as_str()
        .ok_or_else(|| invalid(format!("{field}必须为文字")))
}

fn python_whitespace(character: char) -> bool {
    character.is_whitespace() || matches!(character, '\u{001c}'..='\u{001f}')
}

fn parse(source: &str) -> Result<NodeRef, CoreError> {
    search_text(source)?;
    Ok(
        kuchikiki::parse_fragment(QualName::new(None, ns!(html), local_name!("div")), vec![])
            .one(source)
            .document_node,
    )
}

fn escape(value: &str, attribute: bool, output: &mut String) {
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' if attribute => output.push_str("&quot;"),
            _ => output.push(character),
        }
    }
}

fn formula_pattern() -> &'static Regex {
    static FORMULA: OnceLock<Regex> = OnceLock::new();
    FORMULA.get_or_init(|| {
        Regex::new(r"(?s)\$\$(.+?)\$\$|\\\[(.+?)\\\]|\$([^$\n]+?)\$|\\\((.+?)\\\)").unwrap()
    })
}

fn sanitize_node(
    node: &NodeRef,
    output: &mut String,
    in_formula: bool,
    depth: usize,
    allow_formulas: bool,
) -> Result<(), CoreError> {
    if depth > 128 {
        return Err(invalid("正文嵌套超出限制"));
    }
    match node.data() {
        NodeData::Text(value) => {
            let value = value.borrow();
            if !allow_formulas && !in_formula && formula_pattern().is_match(&value) {
                return Err(invalid(
                    "正文含待转换的LaTeX公式，Rust公式转换尚未通过兼容验收，本次修改未保存；请保留现有MathML或稍后重试",
                ));
            }
            escape(&value, false, output);
        }
        NodeData::Element(element) => {
            let tag = element.name.local.as_ref();
            let attributes = element.attributes.borrow();
            let suppressed_class = attributes.get("class").is_some_and(|value| {
                value.split_whitespace().any(|name| {
                    ["fig-tools", "back-link", "source-note", "page-links"].contains(&name)
                })
            });
            if suppressed_class
                || [
                    "script", "style", "iframe", "object", "embed", "form", "button",
                ]
                .contains(&tag)
            {
                return Ok(());
            }
            let safe = SAFE_TAGS.split_whitespace().any(|allowed| allowed == tag);
            if safe {
                output.push('<');
                output.push_str(tag);
                for (name, attribute) in &attributes.map {
                    let key = name.local.as_ref();
                    let lower = key.to_ascii_lowercase();
                    let value = attribute.value.as_str();
                    if !name.ns.is_empty() || attribute.prefix.is_some() {
                        continue;
                    }
                    if lower == "src" && tag == "img" {
                        if value.starts_with("data:") {
                            return Err(invalid(
                                "内嵌图片须先通过素材暂存与原生格式校验，当前编辑不会写入或丢弃该图片",
                            ));
                        }
                        if !managed_asset(value) {
                            continue;
                        }
                    } else if !SAFE_ATTRIBUTES
                        .split_whitespace()
                        .any(|allowed| allowed == lower)
                    {
                        continue;
                    }
                    if ["fill", "stroke"].contains(&lower.as_str()) {
                        let lower_value = value.to_ascii_lowercase();
                        if lower_value.contains("url")
                            && !lower_value.trim_start().starts_with("url(#")
                        {
                            continue;
                        }
                    }
                    output.push(' ');
                    output.push_str(key);
                    output.push_str("=\"");
                    escape(value, true, output);
                    output.push('"');
                }
                output.push('>');
            }
            drop(attributes);
            for child in node.children() {
                sanitize_node(
                    &child,
                    output,
                    in_formula || matches!(tag, "math" | "annotation"),
                    depth + 1,
                    allow_formulas,
                )?;
            }
            if safe && !matches!(tag, "br" | "hr" | "img") {
                output.push_str("</");
                output.push_str(tag);
                output.push('>');
            }
        }
        NodeData::Document(_) | NodeData::DocumentFragment => {
            for child in node.children() {
                sanitize_node(&child, output, in_formula, depth + 1, allow_formulas)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn sanitize_edit_html(source: &str) -> Result<String, CoreError> {
    sanitize_html(source,false)
}

fn sanitize_html(source:&str,allow_formulas:bool)->Result<String,CoreError> {
    crate::course_validation::validate_table_captions(source)?;
    let mut output = String::with_capacity(source.len());
    sanitize_node(&parse(source)?, &mut output, false, 0, allow_formulas)?;
    Ok(output)
}

fn edit_html(source:&str,renderer:Option<&dyn FormulaRenderer>)->Result<RenderedFormulas,CoreError> {
    let Some(renderer)=renderer else {return Ok(RenderedFormulas{html:crate::prose::normalize_html(&sanitize_edit_html(source)?).html,warnings:vec![],sources:vec![]});};
    let sanitized=sanitize_html(source,true)?;
    let mut rendered=renderer.render(&sanitized)?;
    rendered.html=crate::prose::normalize_html(&sanitize_html(&rendered.html,true)?).html;
    Ok(rendered)
}

fn formula_metadata(record:&mut Value,rendered:&RenderedFormulas)->Result<(),CoreError> {
    if !rendered.warnings.is_empty() {
        let notes=record.get("notes").map(|value|text(value,"备注")).transpose()?.unwrap_or("");
        record["notes"]=format!("{notes}\n{}",rendered.warnings.join("\n")).into();
        record["needs_formula_review"]=true.into();
    }
    if !rendered.sources.is_empty() && record.get("latex").is_none_or(|value|value.is_null()||value.as_str()==Some("")) {
        record["latex"]=rendered.sources.join("\n").into();
    }
    Ok(())
}

fn managed_asset(source: &str) -> bool {
    let Some((digest, extension)) = source
        .strip_prefix("/assets/")
        .and_then(|name| name.rsplit_once('.'))
    else {
        return false;
    };
    digest.len() == 64
        && digest
            .bytes()
            .all(|character| character.is_ascii_digit() || (b'a'..=b'f').contains(&character))
        && ["png", "jpg", "webp", "gif", "svg"].contains(&extension)
}

fn reject_link(path: &Path) -> Result<(), CoreError> {
    let metadata = fs::symlink_metadata(path)?;
    let mut linked = metadata.file_type().is_symlink();
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        linked |= metadata.file_attributes() & 0x400 != 0;
    }
    if linked {
        return Err(invalid("素材目录或文件不能为符号链接或重解析点"));
    }
    Ok(())
}

fn validate_image_bytes(bytes: &[u8], extension: &str) -> Result<(), CoreError> {
    if extension == "svg" {
        let source = std::str::from_utf8(bytes).map_err(|_| invalid("SVG素材不是UTF-8"))?;
        let lower = source.to_ascii_lowercase();
        if lower.contains("<!doctype") || lower.contains("<!entity") {
            return Err(invalid("SVG素材不能包含DOCTYPE或ENTITY"));
        }
        let document = parse(source)?;
        let mut has_svg = false;
        for node in document.descendants() {
            let Some(element) = node.as_element() else {
                continue;
            };
            let name = element.name.local.as_ref();
            has_svg |= name == "svg";
            if matches!(
                name,
                "script" | "foreignObject" | "iframe" | "object" | "embed" | "style"
            ) {
                return Err(invalid("SVG素材包含执行内容"));
            }
            for (name, value) in &element.attributes.borrow().map {
                let key = name.local.as_ref().to_ascii_lowercase();
                let value = value.value.trim().to_ascii_lowercase();
                if key.starts_with("on")
                    || (["href", "src"].contains(&key.as_str()) && !value.starts_with('#'))
                    || value.contains("expression")
                    || value.contains("@import")
                    || (value.contains("url(") && !value.starts_with("url(#"))
                {
                    return Err(invalid("SVG素材包含执行内容或外部引用"));
                }
            }
        }
        if !has_svg {
            return Err(invalid("SVG素材缺少svg根元素"));
        }
        return Ok(());
    }
    let valid_signature = match extension {
        "png" => {
            bytes.len() >= 33
                && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                && &bytes[12..16] == b"IHDR"
        }
        "jpg" => bytes.starts_with(b"\xff\xd8\xff"),
        "webp" => bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        "gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        _ => false,
    };
    if !valid_signature {
        return Err(invalid("图片格式头与受管扩展名不一致"));
    }
    Ok(())
}

fn validate_asset(
    source: &str,
    assets: &Path,
    validator: Option<&dyn EditedAssetValidator>,
) -> Result<(), CoreError> {
    if !managed_asset(source) {
        return Err(invalid("图片必须引用当前工作区受管素材，不能使用外部路径"));
    }
    reject_link(assets)?;
    let name = source.strip_prefix("/assets/").unwrap();
    let target = assets.join(name);
    reject_link(&target)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000).share_mode(1);
    }
    let mut file: File = options.open(target)?;
    if !file.metadata()?.is_file() || file.metadata()?.len() > MAXIMUM_ASSET_BYTES {
        return Err(invalid("图片不是普通文件或超过64MiB"));
    }
    let mut digest = Sha256::new();
    let mut bytes = [0_u8; 64 * 1024];
    let mut contents = Vec::new();
    let mut consumed = 0_u64;
    loop {
        let length = file.read(&mut bytes)?;
        if length == 0 {
            break;
        }
        consumed += length as u64;
        if consumed > MAXIMUM_ASSET_BYTES {
            return Err(invalid("图片实际读取超过64MiB"));
        }
        digest.update(&bytes[..length]);
        contents.extend_from_slice(&bytes[..length]);
    }
    if hex::encode(digest.finalize()) != &name[..64] {
        return Err(invalid("受管图片SHA256与逻辑引用不一致"));
    }
    let extension = name.rsplit_once('.').unwrap().1;
    validate_image_bytes(&contents, extension)?;
    if let Some(validator) = validator {
        validator.validate(&contents, extension)?;
    }
    Ok(())
}

fn collect_body_references(
    node: &NodeRef,
    known: &HashMap<String, String>,
    inherited_figure: Option<&str>,
    sources: &mut HashSet<String>,
) -> Result<(), CoreError> {
    let mut figure = inherited_figure.map(str::to_owned);
    if let Some(element) = node.as_element() {
        let attributes = element.attributes.borrow();
        if let Some(identity) = attributes.get("data-figure-id") {
            figure = Some(identity.to_owned());
        }
        if figure
            .as_ref()
            .is_some_and(|identity| !known.contains_key(identity))
        {
            return Err(invalid("正文引用不存在的题图实例"));
        }
        if attributes.get("data-print-panel-rows").is_some()
            || attributes.get("data-print-panel-columns").is_some()
        {
            let grid = ["data-print-panel-rows", "data-print-panel-columns"].map(|key| {
                attributes
                    .get(key)
                    .and_then(|value| value.parse::<u32>().ok())
                    .filter(|number| (1..=16).contains(number))
            });
            let role = attributes.get("data-print-role");
            if grid.iter().any(Option::is_none)
                || !matches!(role, Some("composite" | "flowchart"))
                || (role == Some("flowchart") && grid != [Some(1), Some(1)])
            {
                return Err(invalid("题图panel_grid行列标记或用途无效"));
            }
        }
        if element.name.local.as_ref() == "img" {
            let source = attributes
                .get("src")
                .ok_or_else(|| invalid("正文图片缺少素材引用"))?;
            if let Some(identity) = &figure {
                if known.get(identity).is_none_or(|known| known != source) {
                    return Err(invalid("正文题图实例与素材不一致"));
                }
            }
            sources.insert(source.to_owned());
        }
    }
    for child in node.children() {
        collect_body_references(&child, known, figure.as_deref(), sources)?;
    }
    Ok(())
}

pub fn validate_question_edit_assets(
    record: &Value,
    assets: &Path,
    validator: &dyn EditedAssetValidator,
) -> Result<(), CoreError> {
    validate_content(record, assets, Some(validator))
}

pub fn validate_edited_question_content(record: &Value, assets: &Path) -> Result<(), CoreError> {
    validate_content(record, assets, None)
}

fn validate_content(
    record: &Value,
    assets: &Path,
    validator: Option<&dyn EditedAssetValidator>,
) -> Result<(), CoreError> {
    let layouts: &[Value] = match record.get("course_layout").filter(|value| !value.is_null()) {
        Some(value) => value
            .as_array()
            .ok_or_else(|| invalid("course_layout必须为数组"))?,
        None => &[],
    };
    let mut known = HashMap::new();
    let mut page_ids = HashSet::new();
    let mut sources = HashSet::new();
    for page in layouts {
        let identity = text(&page["id"], "正文页ID")?;
        if !page_ids.insert(identity) {
            return Err(invalid("正文页ID重复"));
        }
        if let Some(figures) = page.get("figures") {
            for figure in figures
                .as_array()
                .ok_or_else(|| invalid("figures必须为数组"))?
            {
                let identity = text(&figure["id"], "题图ID")?;
                let source = text(&figure["src"], "题图素材")?;
                if known
                    .insert(identity.to_owned(), source.to_owned())
                    .is_some()
                {
                    return Err(invalid("图形实例ID重复"));
                }
                sources.insert(source.to_owned());
            }
        }
    }
    if !layouts.is_empty() {
        if let Some(plan) = record.get("print_layout").filter(|value| !value.is_null()) {
            validate_print_layout(plan, layouts)?;
        }
    }
    if let Some(pages) = record.get("pages").filter(|value| !value.is_null()) {
        let pages = pages.as_array().ok_or_else(|| invalid("pages必须为数组"))?;
        if !pages.is_empty() {
            for page in pages {
                collect_body_references(
                    &parse(text(&page["html"], "题目页HTML")?)?,
                    &known,
                    None,
                    &mut sources,
                )?;
            }
        } else {
            collect_body_references(
                &parse(text(&record["stem_html"], "题干HTML")?)?,
                &known,
                None,
                &mut sources,
            )?;
        }
    } else {
        collect_body_references(
            &parse(text(&record["stem_html"], "题干HTML")?)?,
            &known,
            None,
            &mut sources,
        )?;
    }
    if let Some(answer) = record.get("answer_html") {
        collect_body_references(
            &parse(text(answer, "答案HTML")?)?,
            &known,
            None,
            &mut sources,
        )?;
    }
    for source in sources {
        validate_asset(&source, assets, validator)?;
    }
    for field in ["source_image", "source_page_image"] {
        if let Some(source) = record
            .get(field)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            validate_asset(source, assets, validator)?;
        }
    }
    Ok(())
}

pub fn normalize_question_edit(
    existing: &Value,
    changes: &Map<String, Value>,
    assets: &Path,
) -> Result<Value, CoreError> {
    normalize_edit(existing,changes,assets,None)
}

fn normalize_edit(existing:&Value,changes:&Map<String,Value>,assets:&Path,renderer:Option<&dyn FormulaRenderer>)->Result<Value,CoreError> {
    if !existing.is_object() {
        return Err(invalid("题目记录必须为对象"));
    }
    let allowed = [
        "group",
        "chapter",
        "lesson",
        "latex",
        "notes",
        "reviewed",
        "answer_reviewed",
        "source_image",
        "source_page_image",
        "ocr_text",
        "needs_image_review",
        "knowledge",
        "methods",
        "difficulty",
        "stem_html",
        "answer_html",
        "pages",
        "print_layout",
    ];
    if let Some(field) = changes
        .keys()
        .find(|field| !allowed.contains(&field.as_str()))
    {
        return Err(invalid(format!("题目编辑不接受字段：{field}")));
    }
    let mut record = existing.clone();
    crate::question_record::strip_title(&mut record);
    let original_stem = existing
        .get("stem_html")
        .and_then(Value::as_str)
        .unwrap_or("");
    let edits_multipage_stem = existing["pages"].as_array().is_some_and(|pages| pages.len() > 1)
        && changes.get("stem_html").is_some_and(|stem| stem != original_stem);
    if edits_multipage_stem && !changes.contains_key("pages") {
        return Err(invalid("多页题请逐页修改并提交 pages，以保留原有分页"));
    }
    let original_answer = existing
        .get("answer_html")
        .and_then(Value::as_str)
        .unwrap_or("");
    for (field, value) in changes {
        match field.as_str() {
            "stem_html" | "answer_html" | "pages" | "print_layout" => {}
            "reviewed" | "answer_reviewed" | "needs_image_review" => {
                if !value.is_boolean() {
                    return Err(invalid(format!("{field}必须为布尔值")));
                }
                record[field] = value.clone();
            }
            "knowledge" | "methods" => {
                let values = value
                    .as_array()
                    .ok_or_else(|| invalid(format!("{field}必须为数组")))?;
                let mut tags = Vec::new();
                let mut seen = HashSet::new();
                for value in values {
                    let value: String = text(value, field)?
                        .trim_matches(python_whitespace)
                        .chars()
                        .take(100)
                        .collect();
                    if !value.is_empty() && seen.insert(value.clone()) {
                        tags.push(value);
                        if tags.len() == 100 {
                            break;
                        }
                    }
                }
                record[field] = json!(tags);
            }
            "difficulty" => {
                if value
                    .as_i64()
                    .is_none_or(|number| !(1..=5).contains(&number))
                {
                    return Err(invalid("难度必须为1至5的整数"));
                }
                record[field] = value.clone();
            }
            "source_image" | "source_page_image" => {
                let source = text(value, field)?;
                if !source.is_empty() {
                    validate_asset(source, assets, None)?;
                }
                record[field] = value.clone();
            }
            _ => {
                text(value, field)?;
                record[field] = value.clone();
            }
        }
    }
    for field in ["stem_html", "answer_html"] {
        if let Some(value) = changes.get(field) {
            let source=if field=="stem_html" {crate::answer_slots::normalize_html(text(value,field)?).html}else{text(value,field)?.to_owned()};
            let rendered=edit_html(&source,renderer)?;
            formula_metadata(&mut record,&rendered)?;
            record[field]=rendered.html.into();
        }
    }
    if text(&record["stem_html"], "题干HTML")?.trim().is_empty() {
        return Err(invalid("题干不能为空"));
    }
    if let Some(pages) = changes.get("pages") {
        let pages = pages
            .as_array()
            .filter(|pages| !pages.is_empty())
            .ok_or_else(|| invalid("题目页不能为空"))?;
        let source = text(&record["source_key"], "来源稳定标识")?;
        let original_pages = existing["pages"].as_array().map(Vec::as_slice).unwrap_or_default();
        let originals_by_id: HashMap<_, _> = original_pages.iter()
            .filter_map(|page| Some((page["id"].as_str()?, page))).collect();
        let mut normalized = Vec::with_capacity(pages.len());
        let mut page_formulas = RenderedFormulas { html: String::new(), warnings: Vec::new(), sources: Vec::new() };
        for (index, page) in pages.iter().enumerate() {
            if !page.is_object() {
                return Err(invalid("题目页必须为对象"));
            }
            let identity = page
                .get("id")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{source}-p{}", index + 1));
            let original = originals_by_id.get(identity.as_str()).copied().or_else(||
                original_pages.get(index).filter(|old| old["id"].is_null() && page["id"].is_null()));
            let html = text(&page["html"], "题目页HTML")?;
            let mut saved = original.cloned().unwrap_or_else(|| json!({}));
            saved["id"] = identity.into();
            if saved["html"] != html {
                let source_html = crate::answer_slots::normalize_html(html).html;
                let rendered = edit_html(&source_html, renderer)?;
                saved["html"] = rendered.html.into();
                page_formulas.warnings.extend(rendered.warnings);
                page_formulas.sources.extend(rendered.sources);
            }
            normalized.push(saved);
        }
        if !changes.contains_key("stem_html") {
            formula_metadata(&mut record, &page_formulas)?;
        }
        record["stem_html"] = normalized
            .iter()
            .map(|page| {
                format!(
                    "<div class=\"source-page\">{}</div>",
                    page["html"].as_str().unwrap()
                )
            })
            .collect::<String>()
            .into();
        if edits_multipage_stem && changes["stem_html"] != record["stem_html"] {
            return Err(invalid("题干与所提交的分页内容不一致，请逐页修改并保存"));
        }
        record["pages"] = normalized.into();
    } else if changes.contains_key("stem_html") && record["stem_html"] != original_stem {
        record["pages"] = json!([{"id":record["source_key"],"html":record["stem_html"]}]);
    }
    crate::choice_text::repair_record(&mut record);
    if record["stem_html"] != original_stem || record.get("pages") != existing.get("pages") {
        record["body_edited"] = true.into();
    }
    if (record["stem_html"] != original_stem
        || record
            .get("answer_html")
            .and_then(Value::as_str)
            .unwrap_or("")
            != original_answer)
        && !changes.contains_key("answer_reviewed")
    {
        record["answer_reviewed"] = false.into();
    }
    record
        .as_object_mut()
        .unwrap()
        .entry("answer_reviewed")
        .or_insert(json!(false));
    if let Some(status) = existing
        .get("transcription_status")
        .and_then(Value::as_str)
        .filter(|status| !status.is_empty())
    {
        let reviewed = changes.get("reviewed").and_then(Value::as_bool);
        if reviewed == Some(true) || record["stem_html"] != original_stem || reviewed == Some(false)
        {
            let next = if reviewed == Some(true) {
                "reviewed"
            } else if status == "pending" {
                "pending"
            } else {
                "structured_candidate"
            };
            record["transcription_status"] = next.into();
            let mut transcription = match record.get("transcription") {
                Some(Value::Object(value)) => value.clone(),
                None | Some(Value::Null) => Map::new(),
                _ => return Err(invalid("文字化审核记录必须为对象")),
            };
            transcription.insert("status".into(), next.into());
            transcription.insert("verified".into(), (reviewed == Some(true)).into());
            record["transcription"] = transcription.into();
            if reviewed != Some(true) {
                record["reviewed"] = false.into();
            }
        }
    }
    if let Some(plan) = changes.get("print_layout") {
        record["print_layout"] = plan.clone();
    }
    validate_edited_question_content(&record, assets)?;
    let mut plain = search_text(text(&record["stem_html"], "题干HTML")?)?;
    if let Some(ocr) = record
        .get("ocr_text")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    {
        plain.push(' ');
        plain.push_str(ocr);
    }
    record["plain_text"] = plain.into();
    Ok(record)
}
