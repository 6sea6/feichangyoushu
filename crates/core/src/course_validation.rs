use crate::CoreError;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use html5ever::{QualName, local_name, namespace_url, ns};
use kuchikiki::traits::TendrilSink;
use regex::Regex;
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const BODY_TAGS: &str = "div p span br hr ul ol li table caption thead tbody tr td th b strong i em sub sup math mi mn mo mrow mfrac msup msub msqrt mroot msubsup munderover munder mover mtable mtr mtd annotation semantics mtext mfenced menclose mspace mpadded mphantom mmultiscripts mstyle none mprescripts";
const BODY_ATTRIBUTES: &str = "class colspan rowspan display mathvariant encoding data-math-role data-figure-id data-blank-width-mm data-blank-width-em notation columnalign rowalign lspace rspace stretchy fence separator accent accentunder linethickness open close separators mathsize scriptlevel displaystyle columnspacing rowspacing width height depth xmlns";
const QUESTION_TYPES: [&str; 5] = ["选择题", "填空题", "解答题", "综合题", "待判断"];
pub(crate) const CURRENT_TEXT: &[&str] = &["stem_html","notes","latex","source_image","source_page_image","ocr_text","transcription_status"];
pub(crate) const CURRENT_FLAGS: &[&str] = &["body_edited","reviewed","needs_image_review","needs_formula_review"];

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}
fn object<'value>(
    value: &'value Value,
    name: &str,
) -> Result<&'value Map<String, Value>, CoreError> {
    value
        .as_object()
        .ok_or_else(|| invalid(format!("{name}须为对象")))
}
fn array<'value>(value: &'value Value, name: &str) -> Result<&'value Vec<Value>, CoreError> {
    value
        .as_array()
        .ok_or_else(|| invalid(format!("{name}须为数组")))
}
fn text<'value>(value: &'value Value, name: &str) -> Result<&'value str, CoreError> {
    value
        .as_str()
        .ok_or_else(|| invalid(format!("{name}须为文字")))
}
fn title(value: &Value, name: &str) -> Result<(), CoreError> {
    if text(value, name)?.trim().is_empty() {
        return Err(invalid(format!("{name}不能为空")));
    }
    Ok(())
}
fn keys(value: &Value, required: &[&str], allowed: &[&str], name: &str) -> Result<(), CoreError> {
    let record = object(value, name)?;
    if required.iter().any(|key| !record.contains_key(*key))
        || record.keys().any(|key| !allowed.contains(&key.as_str()))
    {
        return Err(invalid(format!("{name}字段不完整或包含非发布字段")));
    }
    Ok(())
}
fn identifier(value: &Value, catalog: bool) -> Result<&str, CoreError> {
    let identity = text(value, "ID")?;
    if identity.is_empty()
        || (catalog && identity.len() > 160)
        || !identity.bytes().all(|character| {
            character.is_ascii_alphanumeric()
                || b"_.-".contains(&character)
                || (catalog && character == b':')
        })
    {
        return Err(invalid("ID字符或长度无效"));
    }
    Ok(identity)
}
fn unique_id(value: &Value, seen: &mut HashSet<String>, name: &str) -> Result<(), CoreError> {
    if !seen.insert(identifier(value, false)?.into()) {
        return Err(invalid(format!("{name}ID重复")));
    }
    Ok(())
}
fn positive_revision(value: &Value) -> Result<(), CoreError> {
    let number = value
        .as_number()
        .map(ToString::to_string)
        .ok_or_else(|| invalid("版本须为正整数"))?;
    if !number.bytes().all(|digit| digit.is_ascii_digit())
        || !number.bytes().any(|digit| digit != b'0')
    {
        return Err(invalid("版本须为正整数"));
    }
    Ok(())
}
fn finite(value: &Value, low: f64, high: f64, name: &str) -> Result<(), CoreError> {
    if value
        .as_f64()
        .is_none_or(|number| !number.is_finite() || number < low || number > high)
    {
        return Err(invalid(format!("{name}数值超出范围")));
    }
    Ok(())
}
fn optional_text(value: &Value, fields: &[&str]) -> Result<(), CoreError> {
    for field in fields {
        if let Some(item) = value.get(field) {
            text(item, field)?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct BodySink {
    error: RefCell<Option<String>>,
    depth: RefCell<usize>,
    tokens: RefCell<usize>,
    allowlist: bool,
    content: RefCell<String>,
}
impl TokenSink for BodySink {
    type Handle = ();
    fn process_token(&self, token: Token, _line_number: u64) -> TokenSinkResult<()> {
        if self.error.borrow().is_some() {
            return TokenSinkResult::Continue;
        }
        *self.tokens.borrow_mut() += 1;
        let checked = match token {
            Token::TagToken(tag) => {
                let name = tag.name.as_ref();
                if self.allowlist && !BODY_TAGS.split_whitespace().any(|allowed| allowed == name) {
                    Err(format!("正文含不支持的元素：{name}"))
                } else {
                    if tag.kind == TagKind::StartTag
                        && !matches!(
                            name,
                            "br" | "hr" | "img" | "input" | "meta" | "link" | "source" | "wbr"
                        )
                    {
                        *self.depth.borrow_mut() += 1;
                    }
                    if tag.kind == TagKind::EndTag {
                        let depth = *self.depth.borrow();
                        *self.depth.borrow_mut() = depth.saturating_sub(1);
                    }
                    let mut result = Ok(());
                    for attribute in tag.attrs.into_iter().filter(|_| self.allowlist) {
                        let key = attribute.name.local.as_ref();
                        if key == "style" {
                            let style = attribute.value.to_ascii_lowercase();
                            if ["url", "expression", "@", "<", ">", "\\"]
                                .iter()
                                .any(|part| style.contains(part))
                            {
                                result = Err("正文样式包含外部或执行内容".into());
                                break;
                            }
                        } else if !BODY_ATTRIBUTES
                            .split_whitespace()
                            .any(|allowed| allowed == key)
                            || attribute.name.prefix.is_some()
                        {
                            result = Err(format!("正文属性不支持：{key}"));
                            break;
                        }
                    }
                    result
                }
            }
            Token::DoctypeToken(_) if self.allowlist => Err("正文不能包含DOCTYPE".into()),
            Token::CharacterTokens(content) if !self.allowlist => {
                self.content.borrow_mut().push_str(&content);
                Ok(())
            }
            Token::NullCharacterToken if !self.allowlist => {
                self.content.borrow_mut().push('\0');
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(error) = checked {
            *self.error.borrow_mut() = Some(error);
        }
        if *self.depth.borrow() > 128 || *self.tokens.borrow() > 200_000 {
            *self.error.borrow_mut() = Some("正文嵌套或节点数量超出限制".into());
        }
        TokenSinkResult::Continue
    }
}

fn validate_tokens(source: &str, allowlist: bool) -> Result<String, CoreError> {
    if source.len() > 64 * 1024 * 1024 {
        return Err(invalid("正文超过64MiB"));
    }
    let tokenizer = Tokenizer::new(
        BodySink {
            allowlist,
            ..Default::default()
        },
        TokenizerOpts::default(),
    );
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(source));
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    if let Some(error) = tokenizer.sink.error.borrow().as_ref() {
        return Err(invalid(error.clone()));
    }
    let content = tokenizer.sink.content.borrow().clone();
    Ok(content)
}

pub fn validate_body_html(source: &str) -> Result<(), CoreError> {
    validate_tokens(source, true)?;
    validate_table_captions(source)?;
    let document =
        kuchikiki::parse_fragment(QualName::new(None, ns!(html), local_name!("div")), vec![])
            .one(source);
    for node in document.document_node.descendants() {
        if let Some(element) = node.as_element() {
            if !matches!(
                element.name.ns.as_ref(),
                "http://www.w3.org/1999/xhtml" | "http://www.w3.org/1998/Math/MathML"
            ) {
                return Err(invalid("正文命名空间不支持"));
            }
        }
    }
    Ok(())
}

/// Check the source tree before an HTML parser can repair or discard a caption.
pub fn validate_table_captions(source: &str) -> Result<(), CoreError> {
    if source.len() > 64 * 1024 * 1024 { return Err(invalid("正文超过64MiB")); }
    fn visit(node: &crate::export_tree::Node, parent: &str, in_caption: bool, depth: usize) -> Result<(), CoreError> {
        if depth > 128 { return Err(invalid("正文嵌套超出限制")); }
        if node.tag == "caption" && parent != "table" {
            return Err(invalid("表题caption必须是table的直接子元素"));
        }
        if node.tag == "table" && node.children.iter().filter_map(crate::export_tree::Tree::element)
            .filter(|child| child.tag == "caption").count() > 1 {
            return Err(invalid("一个表格只能有一个caption表题"));
        }
        if in_caption && ["table", "p", "div", "ul", "ol"].contains(&node.tag.as_str()) {
            return Err(invalid("表题caption只接受行内正文与公式"));
        }
        for child in node.children.iter().filter_map(crate::export_tree::Tree::element) {
            visit(child, &node.tag, in_caption || node.tag == "caption", depth + 1)?;
        }
        Ok(())
    }
    visit(&crate::export_tree::parse(source), "", false, 0)
}

pub fn search_text(source: &str) -> Result<String, CoreError> {
    let content = validate_tokens(source, false)?;
    Ok(content
        .split(|character: char| {
            character.is_whitespace() || matches!(character, '\u{1c}'..='\u{1f}')
        })
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" "))
}

pub(crate) fn asset_name(name: &str, original: bool) -> Result<(), CoreError> {
    let (prefix, extensions): (&str, &[&str]) = if original {
        ("originals/", &["pdf"])
    } else {
        ("assets/", &["png", "jpg", "gif", "webp", "svg"])
    };
    let Some((digest, extension)) = name
        .strip_prefix(prefix)
        .and_then(|name| name.rsplit_once('.'))
    else {
        return Err(invalid("素材或原稿路径无效"));
    };
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|character| character.is_ascii_digit() || (b'a'..=b'f').contains(&character))
        || !extensions.contains(&extension)
    {
        return Err(invalid("素材或原稿路径无效"));
    }
    Ok(())
}

fn source_identity(source: &Value) -> Result<(), CoreError> {
    keys(source, &["id", "title"], &["id", "title"], "目录来源")?;
    identifier(&source["id"], true)?;
    title(&source["title"], "来源名称")
}

fn validate_catalog(catalog: &Value, sections: &HashSet<String>) -> Result<(), CoreError> {
    keys(
        catalog,
        &["source", "paths"],
        &["source", "paths", "section_sources"],
        "逻辑目录",
    )?;
    source_identity(&catalog["source"])?;
    let paths = object(&catalog["paths"], "逻辑目录路径")?;
    if paths.keys().cloned().collect::<HashSet<_>>() != *sections {
        return Err(invalid("逻辑目录必须完整对应全部栏目"));
    }
    let mut source_titles = HashMap::from([(
        text(&catalog["source"]["id"], "来源ID")?.to_owned(),
        text(&catalog["source"]["title"], "来源名称")?.to_owned(),
    )]);
    if let Some(overrides) = catalog.get("section_sources") {
        for (section, source) in object(overrides, "栏目来源")? {
            if !sections.contains(section) {
                return Err(invalid("栏目来源引用不存在的栏目"));
            }
            source_identity(source)?;
            let identity = text(&source["id"], "来源ID")?;
            let name = text(&source["title"], "来源名称")?;
            if source_titles
                .get(identity)
                .is_some_and(|previous| previous != name)
            {
                return Err(invalid("相同来源ID的标题不一致"));
            }
            source_titles.insert(identity.into(), name.into());
        }
    }
    let mut titles = HashMap::<Vec<(String, String)>, String>::new();
    for path in paths.values() {
        let nodes = array(path, "逻辑目录层级")?;
        let term_depth = usize::from(nodes.first().is_some_and(|node| node["kind"] == "term"));
        if !(4 + term_depth..=10 + term_depth).contains(&nodes.len()) {
            return Err(invalid("逻辑目录层级无效"));
        }
        let mut seen = HashSet::new();
        let mut prefix = Vec::new();
        for (index, node) in nodes.iter().enumerate() {
            keys(
                node,
                &["id", "title", "kind"],
                &["id", "title", "kind"],
                "目录节点",
            )?;
            let identity = identifier(&node["id"], true)?;
            title(&node["title"], "目录名称")?;
            let kind = text(&node["kind"], "目录层级类型")?;
            let level = index.checked_sub(term_depth);
            if level.is_some_and(|i| i < 3 && kind != ["course", "chapter", "lesson"][i])
                || (level.is_some_and(|i| i >= 3) && !["topic", "section"].contains(&kind))
                || (index + 1 == nodes.len() && kind != "section")
            {
                return Err(invalid("逻辑目录须为资料类别、章、课时及栏目"));
            }
            let pair = (kind.to_owned(), identity.to_owned());
            if !seen.insert(pair.clone()) {
                return Err(invalid("逻辑目录节点循环"));
            }
            prefix.push(pair);
            let name = text(&node["title"], "目录名称")?;
            if titles.get(&prefix).is_some_and(|previous| previous != name) {
                return Err(invalid("相同逻辑目录ID的标题不一致"));
            }
            titles.insert(prefix.clone(), name.into());
        }
    }
    Ok(())
}

fn validate_classroom(value: &Value) -> Result<(), CoreError> {
    let limits = [
        ("figure_height", 140., 600.),
        ("figure_center_x", 100., 1500.),
        ("figure_top", 90., 700.),
        ("figure_right", 300., 1514.),
        ("figure_max_width", 100., 1428.),
        ("figure_text_gap", 0., 80.),
    ];
    let names = limits.map(|(name, _, _)| name);
    keys(value, &names, &names, "课堂默认参数")?;
    for (name, low, high) in limits {
        finite(&value[name], low, high, name)?;
    }
    Ok(())
}

pub fn validate_print_layout(plan: &Value, pages: &[Value]) -> Result<(), CoreError> {
    keys(
        plan,
        &[],
        &["html", "layout", "figures", "figure_flow"],
        "打印布局",
    )?;
    if let Some(html) = plan.get("html") {
        validate_body_html(text(html, "打印正文")?)?;
    }
    let layout = plan
        .get("layout")
        .map(|value| text(value, "打印布局"))
        .transpose()?
        .unwrap_or("auto");
    if !["auto", "text", "right", "bottom", "options"].contains(&layout) {
        return Err(invalid("打印布局无效"));
    }
    let flow = plan
        .get("figure_flow")
        .map(|value| text(value, "图文排列"))
        .transpose()?
        .unwrap_or("auto");
    if !["auto", "row", "question-right", "options-right"].contains(&flow) {
        return Err(invalid("图文排列无效"));
    }
    let mut known = HashSet::new();
    for page in pages {
        if let Some(figures) = page.get("figures") {
            for figure in array(figures, "图形实例")? {
                known.insert(identifier(&figure["id"], false)?);
            }
        }
    }
    let specs = plan
        .get("figures")
        .map(|value| array(value, "打印题图"))
        .transpose()?;
    if ["question-right", "options-right"].contains(&flow)
        && specs.map_or(known.is_empty(), |specs| specs.is_empty())
    {
        return Err(invalid("左右图文排列须包含题图"));
    }
    let mut seen = HashSet::new();
    for spec in specs.into_iter().flatten() {
        keys(
            spec,
            &["id"],
            &[
                "id",
                "width_mm",
                "role",
                "repeat",
                "complexity",
                "panel_grid",
                "reuse_of",
                "label",
                "usage",
                "answer_mode",
                "density",
            ],
            "打印题图",
        )?;
        let identity = text(&spec["id"], "题图ID")?;
        if !known.contains(identity) {
            return Err(invalid("打印引用不存在的题图实例"));
        }
        let role = spec
            .get("role")
            .map(|value| text(value, "题图用途"))
            .transpose()?
            .unwrap_or("diagram");
        if !["diagram", "grid", "flowchart", "composite", "option"].contains(&role) {
            return Err(invalid("打印题图用途无效"));
        }
        let repeat = spec
            .get("repeat")
            .map(|value| value.as_bool().ok_or_else(|| invalid("重复标记须为布尔值")))
            .transpose()?
            .unwrap_or(false);
        if !seen.insert(identity) && !repeat {
            return Err(invalid("重复打印题图须明确repeat"));
        }
        if let Some(label)=spec.get("label"){text(label,"打印图注")?;}
        if spec.get("reuse_of").is_some()||spec.get("label").is_some(){
            if specs.unwrap().iter().filter(|item|item["id"]==spec["id"]).count()!=1 {
                return Err(invalid("带复用或图注覆盖的打印实例须有独立身份"));
            }
        }
        if let Some(source)=spec.get("reuse_of"){
            let source=identifier(source,false)?;
            if source==identity||!known.contains(source)||!repeat {
                return Err(invalid("打印复用须引用本题另一实例并明确repeat"));
            }
            let sources=specs.unwrap().iter().filter(|item|item["id"]==source).collect::<Vec<_>>();
            if sources.len()>1||sources.iter().any(|item|item.get("reuse_of").is_some()) {
                return Err(invalid("打印复用只允许直接引用唯一的非复用实例"));
            }
            if ["width_mm","role","complexity","panel_grid","density"].iter().any(|field|spec.get(*field).is_some()) {
                return Err(invalid("复用实例继承来源图尺寸和属性，不接受独立尺寸参数"));
            }
        }
        if let Some(width) = spec.get("width_mm") {
            if width
                .as_f64()
                .is_none_or(|number| !number.is_finite() || number <= 0.)
            {
                return Err(invalid("打印宽度须为有限正数"));
            }
        }
        if let Some(usage) = spec.get("usage") {
            let usage = text(usage, "作答用途")?;
            if !["reference", "on_figure"].contains(&usage) {
                return Err(invalid("打印题图作答用途无效"));
            }
            if usage == "on_figure" && role == "option" {
                return Err(invalid("图形选项不支持图上作答用途"));
            }
        }
        if let Some(mode) = spec.get("answer_mode") {
            let mode = text(mode, "图上作答模式")?;
            if !["draw_only", "draw_and_write"].contains(&mode) {
                return Err(invalid("图上作答模式无效"));
            }
            if spec.get("usage").and_then(Value::as_str) != Some("on_figure") {
                return Err(invalid("图上作答模式仅适用于usage为on_figure的底图"));
            }
        }
        if let Some(density) = spec.get("density") {
            let density = text(density, "组合图密度")?;
            if !["normal", "low"].contains(&density) {
                return Err(invalid("组合图密度无效"));
            }
            if density == "low" && role != "composite" {
                return Err(invalid("低密度尺度仅适用于composite组合图"));
            }
        }
        if let Some(complexity) = spec.get("complexity") {
            if !["simple", "standard", "complex"].contains(&text(complexity, "题图复杂程度")?)
            {
                return Err(invalid("题图复杂程度无效"));
            }
        }
        if let Some(grid) = spec.get("panel_grid") {
            keys(
                grid,
                &["rows", "columns"],
                &["rows", "columns"],
                "复合图行列",
            )?;
            if !["composite", "flowchart"].contains(&role)
                || ["rows", "columns"].iter().any(|key| {
                    grid[*key]
                        .as_i64()
                        .is_none_or(|number| !(1..=16).contains(&number))
                })
                || (role == "flowchart" && (grid["rows"] != 1 || grid["columns"] != 1))
            {
                return Err(invalid("复合图行列或连续流程整体标记无效"));
            }
        }
    }
    Ok(())
}

pub fn validate_manifest_structure(document: &Value) -> Result<(), CoreError> {
    let top = [
        "format",
        "version",
        "course",
        "chapters",
        "questions",
        "assets",
        "originals",
    ];
    keys(document, &top, &top, "课程包")?;
    if document["format"] != "math-bank-course" || !matches!(document["version"].as_i64(),Some(2|3)) {
        return Err(invalid("课程数据版本无效"));
    }
    let course = &document["course"];
    keys(
        course,
        &["id", "title", "revision"],
        &["id", "title", "revision", "catalog", "classroom"],
        "课程",
    )?;
    identifier(&course["id"], false)?;
    title(&course["title"], "课程名称")?;
    positive_revision(&course["revision"])?;
    let mut chapters = HashSet::new();
    let mut lessons = HashSet::new();
    let mut sections = HashSet::new();
    let mut references = HashSet::new();
    for chapter in array(&document["chapters"], "章目录")? {
        keys(
            chapter,
            &["id", "title", "lessons"],
            &["id", "title", "lessons"],
            "章目录",
        )?;
        unique_id(&chapter["id"], &mut chapters, "章")?;
        title(&chapter["title"], "章名称")?;
        for lesson in array(&chapter["lessons"], "课时目录")? {
            keys(
                lesson,
                &["id", "title", "sections"],
                &["id", "title", "sections"],
                "课时目录",
            )?;
            unique_id(&lesson["id"], &mut lessons, "课时")?;
            title(&lesson["title"], "课时名称")?;
            for section in array(&lesson["sections"], "栏目目录")? {
                keys(
                    section,
                    &["id", "title", "question_ids"],
                    &["id", "title", "question_ids"],
                    "栏目目录",
                )?;
                unique_id(&section["id"], &mut sections, "栏目")?;
                title(&section["title"], "栏目名称")?;
                for identity in array(&section["question_ids"], "目录题目")? {
                    if !references.insert(identifier(identity, false)?.to_owned()) {
                        return Err(invalid("目录题目重复"));
                    }
                }
            }
        }
    }
    if let Some(catalog) = course.get("catalog") {
        validate_catalog(catalog, &sections)?;
    }
    if let Some(classroom) = course.get("classroom") {
        validate_classroom(classroom)?;
    }
    let mut originals = HashSet::new();
    for original in array(&document["originals"], "原稿")? {
        keys(
            original,
            &["id", "title", "file", "lesson_ids"],
            &["id", "title", "file", "lesson_ids"],
            "原稿",
        )?;
        unique_id(&original["id"], &mut originals, "原稿")?;
        title(&original["title"], "原稿名称")?;
        asset_name(text(&original["file"], "原稿路径")?, true)?;
        let associated = array(&original["lesson_ids"], "原稿关联课时")?;
        let mut seen = HashSet::new();
        if associated.is_empty() {
            return Err(invalid("原稿须关联至少一个课时"));
        }
        for identity in associated {
            let identity = identifier(identity, false)?;
            if !lessons.contains(identity) || !seen.insert(identity) {
                return Err(invalid("原稿关联课时无效或重复"));
            }
        }
    }
    let mut receipts = HashMap::new();
    for asset in array(&document["assets"], "批准素材")? {
        keys(
            asset,
            &["id", "file", "approved_revision"],
            &["id", "file", "approved_revision"],
            "批准素材",
        )?;
        let identity = identifier(&asset["id"], false)?;
        let name = text(&asset["file"], "素材路径")?;
        asset_name(name, false)?;
        positive_revision(&asset["approved_revision"])?;
        if receipts.insert(identity, name).is_some() {
            return Err(invalid("批准素材ID重复"));
        }
    }
    let approved_files: HashSet<_> = receipts.values().copied().collect();
    let mut questions = HashSet::new();
    let mut page_ids = HashSet::new();
    let mut figure_ids = HashSet::new();
    let mut used = HashSet::<String>::new();
    let mut source_keys = HashSet::new();
    for question in array(&document["questions"], "题目")? {
        if document["version"]==3 && (question.get("source_key").is_none() || question.get("title").is_some() || question.get("current_content").is_some()){
            return Err(invalid("v3题目必须保存稳定source_key，并只用pages保存正文；不接受旧标题或current_content"));
        }
        if document["version"]==3 && question["print_layout"].get("html").is_some(){return Err(invalid("v3打印正文统一来自pages，不接受平行print_layout.html"));}
        keys(
            question,
            &["id", "pages"],
            &[
                "id",
                "title",
                "number",
                "pages",
                "knowledge",
                "methods",
                "difficulty",
                "answer_html",
                "answer_reviewed",
                "print_layout",
                "question_type",
                "score",
                "source_key",
                "current_content",
                "classroom_layout",
            ],
            "题目",
        )?;
        unique_id(&question["id"], &mut questions, "题目")?;
        if let Some(key)=question.get("source_key") {
            let key=text(key,"题目来源身份")?;
            if key.trim().is_empty() || key.len()>4096 || key.chars().any(char::is_control) || !source_keys.insert(key) {
                return Err(invalid("题目来源身份无效或重复"));
            }
        }
        if let Some(layout)=question.get("classroom_layout") {validate_classroom(layout)?;}
        if let Some(content)=question.get("current_content") {
            let allowed:Vec<_>=CURRENT_TEXT.iter().chain(CURRENT_FLAGS).copied().chain(["pages","source_pages","transcription_warnings"]).collect();
            keys(content,&["stem_html","pages"],&allowed,"当前题目内容")?;
            optional_text(content,CURRENT_TEXT)?;
            for field in CURRENT_FLAGS {
                if content.get(field).is_some_and(|value|!value.is_boolean()) {return Err(invalid("题目状态须为布尔值"));}
            }
            if let Some(warnings)=content.get("transcription_warnings") {for warning in array(warnings,"转录提示")? {text(warning,"转录提示")?;}}
            for field in ["source_image","source_page_image"] {
                if let Some(source)=content.get(field).and_then(Value::as_str).filter(|s|!s.is_empty()) {
                    let name=source.strip_prefix('/').ok_or_else(||invalid("原图须为受管素材"))?;
                    asset_name(name,false)?;
                    if !approved_files.contains(name) {return Err(invalid("原图缺少批准素材"));}
                    used.insert(name.into());
                }
            }
            collect_current_assets(text(&content["stem_html"],"当前正文")?,&approved_files,&mut used)?;
            for field in ["pages","source_pages"] {
                if let Some(value)=content.get(field) {
                    let pages=array(value,"当前正文页")?;
                    if field=="pages"&&pages.is_empty() {return Err(invalid("当前正文页不能为空"));}
                    let mut identities=HashSet::new();
                    for page in pages {
                        keys(page,&["id","html"],&["id","html"],"当前正文页")?;
                        unique_id(&page["id"],&mut identities,"当前正文页")?;
                        collect_current_assets(text(&page["html"],"当前正文页HTML")?,&approved_files,&mut used)?;
                    }
                }
            }
        }
        if let Some(legacy) = question.get("title") { title(legacy, "旧包题目字段")?; }
        optional_text(question, &["number"])?;
        if let Some(kind) = question.get("question_type") {
            if !QUESTION_TYPES.contains(&text(kind, "题型")?) {
                return Err(invalid("题型无效"));
            }
        }
        if question.get("score").is_some_and(|v| {
            v.as_f64().is_none_or(|score| !(0.0..=1000.0).contains(&score))
        }) {
            return Err(invalid("题目分值须为0至1000的数字，未标注可省略"));
        }
        if let Some(difficulty) = question.get("difficulty") {
            if difficulty
                .as_i64()
                .is_none_or(|number| !(1..=5).contains(&number))
            {
                return Err(invalid("难度须为1至5整数"));
            }
        }
        if question
            .get("answer_reviewed")
            .is_some_and(|value| !value.is_boolean())
        {
            return Err(invalid("答案审核须为布尔值"));
        }
        for field in ["knowledge", "methods"] {
            if let Some(tags) = question.get(field) {
                for tag in array(tags, field)? {
                    text(tag, field)?;
                }
            }
        }
        if let Some(answer) = question.get("answer_html") {
            if document["version"]==3 || question.get("current_content").is_some() {
                if document["version"]==3{validate_authored_html(text(answer,"答案")?)?;}
                collect_current_assets(text(answer,"答案")?,&approved_files,&mut used)?;
            } else {validate_body_html(text(answer, "答案")?)?;}
        }
        let pages = array(&question["pages"], "正文页")?;
        if pages.is_empty() {
            return Err(invalid("题目缺少正文页"));
        }
        for page in pages {
            keys(
                page,
                &["id", "html"],
                &[
                    "id",
                    "html",
                    "layout",
                    "compact",
                    "compact_reason",
                    "figures",
                    "classes",
                ],
                "正文页",
            )?;
            unique_id(&page["id"], &mut page_ids, "正文页")?;
            let layout = page
                .get("layout")
                .map(|value| text(value, "课堂布局"))
                .transpose()?
                .unwrap_or("text");
            if !["text", "right", "bottom", "options", "authored"].contains(&layout) {
                return Err(invalid("课堂页面布局不支持"));
            }
            if layout=="authored" {
                if document["version"]!=3{return Err(invalid("确认版课堂布局须使用v3数据包"));}
                validate_authored_html(text(&page["html"],"确认版正文")?)?;
                collect_current_assets(text(&page["html"],"确认版正文")?,&approved_files,&mut used)?;
            }else{validate_body_html(text(&page["html"], "正文HTML")?)?;}
            if let Some(classes)=page.get("classes"){for class in array(classes,"课堂样式")?{identifier(class,false)?;}}
            optional_text(page, &["compact_reason"])?;
            let compact = page
                .get("compact")
                .map(|value| value.as_bool().ok_or_else(|| invalid("紧凑标记须为布尔值")))
                .transpose()?
                .unwrap_or(false);
            if compact
                && page
                    .get("compact_reason")
                    .and_then(Value::as_str)
                    .is_none_or(|reason| reason.trim().is_empty())
            {
                return Err(invalid("紧凑页须说明原因"));
            }
            let figures = page
                .get("figures")
                .map(|value| array(value, "题图"))
                .transpose()?;
            if figures.is_some_and(|figures| {
                (matches!(layout, "right" | "bottom") && figures.len() > 1)
                    || (layout == "options" && figures.len() > 4)
            }) {
                return Err(invalid("题图布局数量不支持"));
            }
            for figure in figures.into_iter().flatten() {
                keys(
                    figure,
                    &["id", "asset_id", "src"],
                    &[
                        "id",
                        "asset_id",
                        "src",
                        "alt",
                        "label",
                        "placement",
                        "layout_revision",
                    ],
                    "图形实例",
                )?;
                unique_id(&figure["id"], &mut figure_ids, "图形实例")?;
                let asset = identifier(&figure["asset_id"], false)?;
                let source = text(&figure["src"], "题图引用")?;
                let name = source
                    .strip_prefix('/')
                    .filter(|name| !name.starts_with('/'))
                    .ok_or_else(|| invalid("题图须为工作区/assets逻辑引用"))?;
                asset_name(name, false)?;
                if receipts.get(asset).copied() != Some(name) {
                    return Err(invalid("题图缺少对应批准素材"));
                }
                used.insert(name.to_owned());
                optional_text(figure, &["alt", "label", "layout_revision"])?;
                if let Some(placement) = figure.get("placement") {
                    keys(
                        placement,
                        &["x", "y", "width"],
                        &["x", "y", "width"],
                        "题图定位",
                    )?;
                    for (name, low, high) in
                        [("x", 0., 1500.), ("y", 90., 760.), ("width", 100., 1450.)]
                    {
                        finite(&placement[name], low, high, name)?;
                    }
                }
            }
        }
        for page in pages { crate::figure_anchors::validate_page(page)?; }
        if let Some(plan) = question.get("print_layout") {
            validate_print_layout(plan, pages)?;
        }
    }
    if questions.is_empty() || questions != references {
        return Err(invalid("目录题目不完整"));
    }
    if approved_files.len() != used.len() || used.iter().any(|name| !approved_files.contains(name.as_str())) {
        return Err(invalid("批准素材含未引用文件"));
    }
    reject_maker_paths(document)?;
    Ok(())
}

pub fn validate_authored_html(html:&str)->Result<(),CoreError>{
    validate_tokens(html,false)?;
    fn visit(node:&crate::export_tree::Node)->Result<(),CoreError>{
        if node.tag!="root" && node.tag!="img" && node.tag!="figure" && node.tag!="figcaption" && !BODY_TAGS.split_whitespace().any(|tag|tag==node.tag){return Err(invalid("确认版正文含不允许的标签"));}
        for (key,value) in &node.attrs {
            let allowed=BODY_ATTRIBUTES.split_whitespace().any(|name|name==key) || ["style","src","alt","title","draggable","data-figure-id","data-original","data-layout-revision","data-asset-id","data-text-gap","data-print-role","data-print-complexity","data-print-panel-rows","data-print-panel-columns","data-print-usage","data-print-answer-mode","data-print-density"].contains(&key.as_str()) || key.starts_with("data-auto-") || key.starts_with("data-base-");
            if !allowed{return Err(invalid(format!("确认版正文属性不允许：{key}")));}
            if key=="style"{let css=value.as_deref().unwrap_or("").to_ascii_lowercase();let compact:String=css.chars().filter(|c|!c.is_whitespace()).collect();if ["url(","expression","@import","javascript:","\\","/*","*/"].iter().any(|token|compact.contains(token)){return Err(invalid("确认版正文样式不安全"));}}
        }
        for child in node.children.iter().filter_map(crate::export_tree::Tree::element){visit(child)?;}
        Ok(())
    }
    visit(&crate::export_tree::parse(html))
}

fn collect_current_assets(html:&str,approved_files:&HashSet<&str>,used:&mut HashSet<String>)->Result<(),CoreError> {
    let safe=crate::question_edit::sanitize_edit_html(html)?;
    let document=kuchikiki::parse_html().one(safe).document_node;
    for node in document.select("img").map_err(|_|invalid("正文图片无效"))? {
        let attributes=node.attributes.borrow();
        let name=attributes.get("src").and_then(|src|src.strip_prefix('/')).ok_or_else(||invalid("正文图片须为受管素材"))?;
        asset_name(name,false)?;
        if !approved_files.contains(name) {return Err(invalid("正文图片缺少批准素材"));}
        used.insert(name.to_owned());
    }
    Ok(())
}

fn reject_maker_paths(value: &Value) -> Result<(), CoreError> {
    static PATH: OnceLock<Regex> = OnceLock::new();
    let pattern = PATH.get_or_init(|| {
        Regex::new(r"(?:^|[^A-Za-z0-9+.-])[A-Za-z]:[\\/]|\\\\[^\\/\s]+[\\/][^\\/\s]+").unwrap()
    });
    match value {
        Value::String(value) if pattern.is_match(value) => {
            Err(invalid("数据包不得携带本机绝对路径"))
        }
        Value::Array(values) => {
            for value in values {
                reject_maker_paths(value)?;
            }
            Ok(())
        }
        Value::Object(values) => {
            for value in values.values() {
                reject_maker_paths(value)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn document() -> Value {
        json!({"format":"math-bank-course","version":2,"course":{"id":"demo","title":"合成课程","revision":1},"chapters":[{"id":"chapter","title":"章","lessons":[{"id":"lesson","title":"课时","sections":[{"id":"section","title":"选择题","question_ids":["q1"]}]}]}],"questions":[{"id":"q1","title":"原题11","number":"11","pages":[{"id":"p1","html":"<p>中文<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mfrac><mi>x</mi><mn>2</mn></mfrac></math></p>"}]}],"assets":[],"originals":[]})
    }
    #[test]
    fn safe_math_and_entities_are_read_only_and_search_text_matches_legacy_join() {
        let original = document();
        let copy = original.clone();
        validate_manifest_structure(&original).unwrap();
        assert_eq!(original, copy);
        assert_eq!(
            search_text("<p>甲&amp;乙</p><p>丙&nbsp;丁\u{1c}戊</p>").unwrap(),
            "甲&乙丙 丁 戊"
        );
        assert_eq!(
            search_text("<table><tr><td>甲</td></tr>乙</table>丙").unwrap(),
            "甲乙丙"
        );
        validate_body_html(
            "<table><tr><td><math><msqrt><mi>x</mi></msqrt></math></td></tr></table>",
        )
        .unwrap();
    }
    #[test]
    fn executable_or_ignored_html_tokens_cannot_bypass_the_allowlist() {
        for source in [
            "<script>bad()</script>",
            "<img src='/assets/x.png'>",
            "<p onclick='bad()'>题</p>",
            "<body onload='bad()'>题</body>",
            "<div style='background:u&#114;l(x)'>题</div>",
            "<math><annotation-xml encoding='text/html'><script>bad()</script></annotation-xml></math>",
            "<!doctype html><p>题</p>",
            "<svg onload='bad()'></svg>",
        ] {
            assert!(validate_body_html(source).is_err(), "{source}");
        }
        assert!(
            validate_body_html(&format!(
                "{}{}",
                "<mrow>".repeat(129),
                "</mrow>".repeat(129)
            ))
            .is_err()
        );
        assert!(search_text(&"<div/>".repeat(129)).is_err());
    }
    #[test]
    fn duplicate_identity_and_directory_mismatch_are_rejected() {
        let mut value = document();
        let duplicate = value["questions"][0].clone();
        value["questions"].as_array_mut().unwrap().push(duplicate);
        assert!(validate_manifest_structure(&value).is_err());
        let mut value = document();
        value["chapters"][0]["lessons"][0]["sections"][0]["question_ids"] = json!(["missing"]);
        assert!(validate_manifest_structure(&value).is_err());
        let mut value = document();
        value["questions"][0]["pages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"p1","html":"<p>重复页</p>"}));
        assert!(validate_manifest_structure(&value).is_err());
    }
    #[test]
    fn precise_types_and_publisher_path_boundaries_are_explicit() {
        for (field, bad) in [("version", json!(2.0)), ("version", json!(true))] {
            let mut value = document();
            value[field] = bad;
            assert!(validate_manifest_structure(&value).is_err());
        }
        let mut value = document();
        value["questions"][0]["difficulty"] = json!(true);
        assert!(validate_manifest_structure(&value).is_err());
        let mut value = document();
        value["questions"][0]["title"] = json!("E:\\制作\\题目");
        assert!(validate_manifest_structure(&value).is_err());
        let mut value = document();
        value["course"]["revision"] = json!(1.0);
        assert!(validate_manifest_structure(&value).is_err());
        let mut value = document();
        value["course"]["revision"] =
            crate::strict_json::parse(b"184467440737095516160", 64).unwrap();
        validate_manifest_structure(&value).unwrap();
    }
    #[test]
    fn approved_figure_and_print_panel_references_are_consistent() {
        let mut value = document();
        let name = format!("assets/{}.svg", "a".repeat(64));
        value["assets"] = json!([{"id":"approved","file":name,"approved_revision":1}]);
        value["questions"][0]["pages"][0]["figures"] =
            json!([{"id":"figure1","asset_id":"approved","src":format!("/{name}")}]);
        value["questions"][0]["print_layout"] = json!({"figure_flow":"question-right","figures":[{"id":"figure1","role":"composite","panel_grid":{"rows":2,"columns":2},"width_mm":68.5}]});
        validate_manifest_structure(&value).unwrap();
        let mut bad = value.clone();
        bad["questions"][0]["print_layout"]["figures"][0]["role"] = json!("flowchart");
        assert!(validate_manifest_structure(&bad).is_err());
        let mut bad = value.clone();
        bad["questions"][0]["print_layout"]["figures"][0]["panel_grid"]["rows"] = json!(true);
        assert!(validate_manifest_structure(&bad).is_err());
        let mut bad = value.clone();
        bad["questions"][0]["pages"][0]["figures"][0]["src"] = json!(format!("//{name}"));
        assert!(validate_manifest_structure(&bad).is_err());
        let mut bad = value;
        bad["questions"][0]["print_layout"]["figures"][0]["id"] = json!("missing");
        assert!(validate_manifest_structure(&bad).is_err());
    }
    #[test]
    fn source_figure_insertion_points_require_unique_local_empty_references() {
        let mut value=document();let name=format!("assets/{}.svg","a".repeat(64));
        value["assets"]=json!([{"id":"approved","file":name,"approved_revision":1}]);
        let page=&mut value["questions"][0]["pages"][0];
        page["figures"]=json!([{"id":"figure1","asset_id":"approved","src":format!("/{name}")}]);
        page["html"]="<p>第一段材料</p><div class=\"figure-anchor\" data-figure-id=\"figure1\"></div><p>第二段材料</p>".into();
        validate_manifest_structure(&value).unwrap();
        for html in [
            "<div class=\"figure-anchor\" data-figure-id=\"missing\"></div>",
            "<div class=\"figure-anchor\"></div>",
            "<div class=\"figure-anchor\" data-figure-id=\"figure1\">正文不能藏在标记内</div>",
            "<span class=\"figure-anchor\" data-figure-id=\"figure1\"></span>",
            "<p>行内<div class=\"figure-anchor\" data-figure-id=\"figure1\"></div></p>",
            "<div class=\"figure-anchor\" data-figure-id=\"figure1\"></div><div class=\"figure-anchor\" data-figure-id=\"figure1\"></div>",
        ] {let mut bad=value.clone();bad["questions"][0]["pages"][0]["html"]=html.into();assert!(validate_manifest_structure(&bad).is_err(),"{html}");}
        let mut bad=value;bad["questions"][0]["pages"][0]["layout"]="authored".into();bad["version"]=3.into();assert!(validate_manifest_structure(&bad).is_err());
    }
    #[test]
    fn source_hierarchy_and_original_links_are_checked_together() {
        let mut value = document();
        let path = json!([{"id":"cat:one","title":"类别","kind":"course"},{"id":"ch","title":"章","kind":"chapter"},{"id":"le","title":"课时","kind":"lesson"},{"id":"se","title":"栏目","kind":"section"}]);
        value["course"]["catalog"] = json!({"source":{"id":"source:one","title":"原有练习"},"paths":{"section":path},"section_sources":{"section":{"id":"source:two","title":"补充练习"}}});
        value["originals"] = json!([{"id":"pdf","title":"原稿","file":format!("originals/{}.pdf","b".repeat(64)),"lesson_ids":["lesson"]}]);
        validate_manifest_structure(&value).unwrap();
        let mut bad = value.clone();
        bad["originals"][0]["lesson_ids"] = json!(["missing"]);
        assert!(validate_manifest_structure(&bad).is_err());
        let mut bad = value;
        bad["course"]["catalog"]["section_sources"]["section"]["id"] = json!("source:one");
        assert!(validate_manifest_structure(&bad).is_err());
    }
}
