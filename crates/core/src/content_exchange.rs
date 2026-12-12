use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use regex::Regex;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde_json::{Map, Value, json};

use crate::compat_json::{self, PythonJsonStyle};
use crate::course_merge::python_equal;
use crate::question_edit::{SAFE_ATTRIBUTES, SAFE_TAGS, normalize_question_edit};
use crate::workspace::{bump_workspace_revision, decode_question};
use crate::{CoreError, Workspace, archive, projection, strict_json};

pub const FORMAT: &str = "math-bank-content";
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
pub const FIELDS: [&str; 6] = [
    "knowledge",
    "methods",
    "difficulty",
    "answer_html",
    "latex",
    "notes",
];
const READ_ONLY: [&str; 5] = [
    "id",
    "expected_revision",
    "source_key",
    "stem_html",
    "pages",
];
const PREVIEW_LIFETIME: Duration = Duration::from_secs(1800);

#[derive(Clone)]
struct Proposed {
    id: i64,
    revision: Value,
    baseline: String,
    patch: Map<String, Value>,
}

struct Preview {
    expires: Instant,
    workspace: PathBuf,
    proposed: Vec<Proposed>,
    requires_renderer:bool,
}

#[derive(Default)]
pub struct ContentExchange {
    previews: Mutex<HashMap<String, Arc<Preview>>>,
}

fn validation(message: impl Into<String>, errors: Vec<Value>) -> CoreError {
    CoreError::ContentValidation {
        message: message.into(),
        errors,
    }
}

fn invalid(message: impl Into<String>) -> CoreError {
    validation(message, Vec::new())
}

fn conflict(message: impl Into<String>, errors: Vec<Value>) -> CoreError {
    CoreError::ContentConflict {
        message: message.into(),
        errors,
    }
}

pub fn digest(question: &Value) -> Result<String, CoreError> {
    compat_json::digest(question, PythonJsonStyle::ContentSpaced).map_err(invalid)
}

fn positive_integer(value: &Value) -> bool {
    value.as_number().is_some_and(|number| {
        let text = number.to_string();
        text.bytes().all(|digit| digit.is_ascii_digit()) && text.bytes().any(|digit| digit != b'0')
    })
}

fn next_revision(current: &Value) -> Result<Value, CoreError> {
    if !positive_integer(current) {
        return Err(invalid("已有题目版本无效"));
    }
    let mut digits = current.to_string().into_bytes();
    let mut carry = true;
    for digit in digits.iter_mut().rev() {
        if *digit == b'9' {
            *digit = b'0';
        } else {
            *digit += 1;
            carry = false;
            break;
        }
    }
    if carry {
        digits.insert(0, b'1');
    }
    Ok(serde_json::from_slice(&digits)?)
}

fn default_field(field: &str, template: bool) -> Value {
    match field {
        "knowledge" | "methods" => json!([]),
        "difficulty" if template => json!(3),
        _ => json!(""),
    }
}

fn field_values(question: &Value, template: bool) -> Map<String, Value> {
    FIELDS
        .into_iter()
        .map(|field| {
            (
                field.to_owned(),
                question
                    .get(field)
                    .cloned()
                    .unwrap_or_else(|| default_field(field, template)),
            )
        })
        .collect()
}

pub fn template_records(questions: &[Value]) -> Result<Value, CoreError> {
    let mut entries = Vec::with_capacity(questions.len());
    let mut seen = HashSet::new();
    for question in questions {
        let identity = question["id"]
            .as_i64()
            .filter(|identity| *identity > 0)
            .ok_or_else(|| invalid("题号必须为正整数"))?;
        if !seen.insert(identity) || !positive_integer(&question["revision"]) {
            return Err(invalid("题号重复或现有版本无效"));
        }
        let mut entry = Map::new();
        for field in ["source_key", "stem_html"] {
            if !question[field].is_string() {
                return Err(invalid(format!("已有题目{field}无效")));
            }
        }
        entry.insert("id".into(), identity.into());
        entry.insert("expected_revision".into(), question["revision"].clone());
        entry.insert("source_key".into(), question["source_key"].clone());
        entry.insert("stem_html".into(), question["stem_html"].clone());
        entry.insert(
            "pages".into(),
            question.get("pages").cloned().unwrap_or_else(|| json!([])),
        );
        entry.extend(field_values(question, true));
        entries.push(Value::Object(entry));
    }
    Ok(json!({"format":FORMAT,"version":1,"questions":entries}))
}

pub fn template(workspace: &Workspace, ids: &[i64]) -> Result<Value, CoreError> {
    let mut seen = HashSet::new();
    if ids
        .iter()
        .any(|identity| *identity <= 0 || !seen.insert(*identity))
    {
        return Err(invalid("题号应为不重复的正整数"));
    }
    let mut connection = workspace.connection()?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
    let mut records = Vec::new();
    if ids.is_empty() {
        let mut query = transaction.prepare("SELECT id,payload FROM questions ORDER BY id")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            records.push(decode_question(row.get(0)?, &row.get::<_, String>(1)?)?);
        }
    } else {
        for identity in ids {
            let payload: Option<String> = transaction
                .query_row(
                    "SELECT payload FROM questions WHERE id=?",
                    [identity],
                    |row| row.get(0),
                )
                .optional()?;
            let payload = payload.ok_or_else(|| invalid(format!("题号不存在：{identity}")))?;
            records.push(decode_question(*identity, &payload)?);
        }
    }
    transaction.commit()?;
    template_records(&records)
}

fn managed_asset(source: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| Regex::new(r"^/assets/[0-9a-f]{64}\.(png|jpg|webp|gif|svg)$").unwrap())
        .is_match(source)
}

fn dangerous_attribute(key: &str, value: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    static LOCAL_PAINT: OnceLock<Regex> = OnceLock::new();
    let paint = matches!(key, "fill" | "stroke");
    if paint && (value.contains('\\') || value.contains("/*")) {
        return true;
    }
    let local_paint = paint && LOCAL_PAINT.get_or_init(|| {
        Regex::new(r"(?i)^url\(#[a-z_][a-z0-9_.:-]*\)$").unwrap()
    }).is_match(value.trim());
    !local_paint && PATTERN
        .get_or_init(|| Regex::new(r"(?i)javascript:|vbscript:|url\s*\(").unwrap())
        .is_match(value)
}

struct StrictAnswerSink<'assets> {
    assets: Option<&'assets Path>,
    classroom: bool,
    error: RefCell<Option<String>>,
}

impl TokenSink for StrictAnswerSink<'_> {
    type Handle = ();

    fn process_token(&self, token: Token, _line_number: u64) -> TokenSinkResult<()> {
        if self.error.borrow().is_some() {
            return TokenSinkResult::Continue;
        }
        let result: Result<(), String> = (|| {
            match token {
                Token::TagToken(tag) => {
                    let name = tag.name.as_ref();
                    if !SAFE_TAGS.split_whitespace().any(|allowed| allowed == name)
                        && !(self.classroom && matches!(name, "figure" | "figcaption")) {
                        return Err(format!("答案包含不允许的HTML标签：{name}"));
                    }
                    for attribute in tag.attrs {
                        let key = attribute.name.local.as_ref();
                        let value = attribute.value.as_ref();
                        if attribute.name.prefix.is_some() || !attribute.name.ns.is_empty() {
                            return Err(format!("答案包含不允许的HTML属性：{key}"));
                        }
                        if key == "src" && name == "img" {
                            if !managed_asset(value) {
                                return Err("答案图片只能引用已导入的本地/assets素材".to_owned());
                            }
                            if let Some(assets)=self.assets {
                                archive::AbsoluteFile::open(assets.join(value.trim_start_matches("/assets/")))
                                    .map_err(|_| format!("本地题图不存在或无法安全读取：{value}"))?;
                            }
                        } else if key == "data-print-width-mm" {
                            if !value.trim().parse::<f64>().is_ok_and(|n| n.is_finite() && n > 0.) {
                                return Err("图片打印宽度须为正的有限毫米数".into());
                            }
                        } else if self.classroom && key == "style" {
                            if !safe_classroom_style(value) { return Err("课堂页包含不支持的样式".into()); }
                        } else if self.classroom && (matches!(key, "draggable" | "depth" | "data-asset-id" | "data-layout-revision" | "data-text-gap" | "data-original" | "data-print-repeat") || key.starts_with("data-base-") || key.starts_with("data-auto-")) {
                            // Passive layout metadata is retained byte for byte by backup.
                        } else if !SAFE_ATTRIBUTES
                            .split_whitespace()
                            .any(|allowed| allowed == key)
                        {
                            return Err(format!("答案包含不允许的HTML属性：{key}"));
                        }
                        if dangerous_attribute(key, value) || matches!(key, "href" | "xlink:href") {
                            return Err("答案包含危险或外部引用".to_owned());
                        }
                    }
                }
                Token::DoctypeToken(_) => return Err("答案不允许DOCTYPE或实体声明".to_owned()),
                _ => {}
            }
            Ok(())
        })();
        if let Err(error) = result {
            *self.error.borrow_mut() = Some(error);
        }
        TokenSinkResult::Continue
    }
}

pub fn validate_answer_html(source: &str, assets: &Path) -> Result<(), CoreError> {
    validate_answer_formulas(source)?;
    validate_stored_html(source, assets, false)
}

fn safe_classroom_style(style: &str) -> bool {
    // Only literal CSS and layout/math functions. Reject escapes, comments,
    // external resource functions and at-rules before accepting stored markup.
    static FUNCTIONS: OnceLock<Regex> = OnceLock::new();
    if !style.bytes().all(|b| b.is_ascii_alphanumeric() || b.is_ascii_whitespace() || b"#.,:;()-+%_!".contains(&b)) { return false; }
    FUNCTIONS.get_or_init(|| Regex::new(r"(?i)([a-z0-9_-]+)\s*\(").unwrap())
        .captures_iter(style).all(|capture| matches!(capture[1].to_ascii_lowercase().as_str(),
            "repeat" | "minmax" | "min" | "max" | "calc" | "clamp" | "rgb" | "rgba" | "translate" | "rotate" | "scale"))
}

pub(crate) fn validate_stored_html(source: &str, assets: &Path, classroom: bool) -> Result<(), CoreError> {
    validate_markup(source,Some(assets),classroom)
}

/// Standalone sidecar validation checks the same markup contract; asset bytes
/// are verified again against the receiving workspace during preview/apply.
pub(crate) fn validate_answer_markup(source:&str)->Result<(),CoreError>{
    validate_answer_formulas(source)?;
    validate_markup(source,None,false)
}

/// The editable subset accepted by the native Word equation writer. Run on
/// new answer content only, so reading historical workspaces stays lossless.
pub(crate) fn validate_answer_formulas(source: &str) -> Result<(), CoreError> {
    use crate::export_tree::{Node, Tree};
    fn length(s: &str) -> Option<f64> {
        if s == "0" { return Some(0.); }
        for (unit,factor) in [("em",1.),("ex",0.5),("pt",1./10.5),("px",0.75/10.5)] {
            if let Some(v)=s.strip_suffix(unit) {return v.parse::<f64>().ok().map(|n|n*factor).filter(|n|n.is_finite() && n.abs()<=32.);}
        }
        None
    }
    fn visit(n: &Node, math: bool, depth:usize, parent: &str) -> Result<(), CoreError> {
        let math = math || n.tag == "math";
        if math {
            if n.tag == "annotation" { return Ok(()); }
            let count = n.children.iter().filter_map(Tree::element).count();
            if depth>64 || count>4096 {return Err(invalid("答案 MathML 超过公式嵌套或子项上限")); }
            let elements=||n.children.iter().filter_map(Tree::element);
            let has_text=n.children.iter().any(|t|matches!(t,Tree::Text(s) if !s.trim().is_empty()));
            if has_text && !matches!(n.tag.as_str(),"mi"|"mo"|"mn"|"ms"|"mtext") { return Err(invalid("答案 MathML 容器含裸文本")); }
            let valid = match n.tag.as_str() {
                "math"|"mrow"|"mstyle"|"semantics"|"mpadded"|"mfenced"|"msqrt" => true,
                "mtd" => parent == "mtr",
                "mtr" => parent == "mtable" && (1..=32).contains(&count) && elements().all(|e|e.tag=="mtd"),
                "mtable" => {
                    let width=elements().next().map_or(0,|r|r.children.iter().filter_map(Tree::element).count());
                    if !(1..=32).contains(&count) || !(1..=32).contains(&width)
                        || !elements().all(|r| r.tag == "mtr" && r.children.iter().filter_map(Tree::element).count() == width) {
                        return Err(invalid("答案矩阵须为不超过 32×32 的完整矩形"));
                    }
                    let align: Vec<_> = n.attr("columnalign").unwrap_or("").split_whitespace().collect();
                    (0..width).all(|column| {
                        let default = align.get(column).or(align.last()).copied().unwrap_or("center");
                        let mut values = elements().filter_map(|row| row.children.iter().filter_map(Tree::element).nth(column))
                            .map(|cell| cell.attr("columnalign").unwrap_or(default));
                        let first = values.next();
                        values.all(|next| Some(next) == first)
                    })
                },
                "mi"|"mo"|"mn"|"mtext"|"ms"|"mspace" => count == 0,
                "mfrac"|"msub"|"msup"|"mroot"|"munder"|"mover" => count == 2,
                "msubsup"|"munderover" => count == 3,
                _ => false,
            };
            if !valid { return Err(invalid(format!("答案 MathML <{}> 不支持或子节点数量无效",n.tag))); }
            for (key,val) in &n.attrs {
                let value = val.as_deref().unwrap_or("");
                let ok = match key.as_str() {
                    "xmlns"|"display"|"class"|"encoding"|"data-math-role"|"open"|"close"|"separators"|
                    "rowalign" => true,
                    "width" if n.tag=="mspace" => length(value).is_some_and(|v|v>=0.),
                    "width" => length(value).is_some(),
                    "columnalign" if n.tag=="mtd" => matches!(value,"left"|"center"|"right"),
                    "columnalign" => value.split_whitespace().all(|a|matches!(a,"left"|"center"|"right")),
                    "columnspacing"|"rowspacing"|"lspace"|"rspace"|"height"|"depth"|"voffset" => value.split_whitespace().all(|s|length(s).is_some()),
                    "scriptlevel" => value.parse::<i8>().is_ok_and(|s|(-8..=8).contains(&s)),
                    "form" => n.tag == "mo" && matches!(value, "prefix"|"infix"|"postfix"),
                    "fence"|"separator"|"accent"|"accentunder"|"displaystyle"|"stretchy" => matches!(value,"true"|"false"),
                    "mathvariant" => matches!(value, "normal"|"italic"),
                    _ => false,
                };
                if !ok { return Err(invalid(format!("答案 MathML 不支持属性 {key}={value}"))); }
            }
        }
        for c in n.children.iter().filter_map(Tree::element) { visit(c, math, if math {depth+1} else {0}, &n.tag)?; }
        Ok(())
    }
    visit(&crate::export_tree::parse(source), false, 0, "")
}

fn validate_markup(source:&str,assets:Option<&Path>,classroom:bool)->Result<(),CoreError>{
    let lowered = source.to_ascii_lowercase();
    if lowered.contains("<?") || lowered.contains("<!entity") {
        return Err(invalid("答案不允许处理指令或实体声明"));
    }
    let tokenizer = Tokenizer::new(
        StrictAnswerSink {
            assets,
            classroom,
            error: RefCell::new(None),
        },
        TokenizerOpts::default(),
    );
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(source));
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    if let Some(message) = tokenizer.sink.error.borrow().as_ref() {
        return Err(invalid(message.clone()));
    }
    Ok(())
}

fn validation_issue(
    index: usize,
    identity: &Value,
    field: &str,
    message: impl Into<String>,
) -> Value {
    json!({"index":index,"id":identity,"field":field,"message":message.into()})
}

fn validate_patch(
    patch: &Map<String, Value>,
    assets: &Path,
    index: usize,
    identity: &Value,
    errors: &mut Vec<Value>,
) {
    for (field, value) in patch {
        let issue = match field.as_str() {
            "knowledge" | "methods" => {
                if let Some(tags) = value.as_array() {
                    if tags.len() > 100
                        || tags.iter().any(|tag| {
                            tag.as_str().is_none_or(|tag| {
                                tag.trim_matches(python_whitespace).is_empty()
                                    || tag.chars().count() > 100
                            })
                        })
                    {
                        Some("标签必须是最多100个非空短文本的数组".to_owned())
                    } else {
                        let unique: HashSet<_> =
                            tags.iter().map(|tag| tag.as_str().unwrap()).collect();
                        (unique.len() != tags.len()).then(|| "标签不能重复".to_owned())
                    }
                } else {
                    Some("标签必须是最多100个非空短文本的数组".to_owned())
                }
            }
            "difficulty" => value
                .as_i64()
                .is_none_or(|number| !(1..=5).contains(&number))
                .then(|| "难度必须是1至5的整数".to_owned()),
            _ => {
                let limit = match field.as_str() {
                    "answer_html" => 100_000,
                    _ => 20_000,
                };
                if value.as_str().is_none_or(|text| {
                    text.chars().count() > limit
                }) {
                    Some(format!("必须是文本，最多{limit}字符"))
                } else if field == "answer_html" {
                    validate_answer_html(value.as_str().unwrap(), assets)
                        .err()
                        .map(|error| error.to_string())
                } else {
                    None
                }
            }
        };
        if let Some(message) = issue {
            errors.push(validation_issue(index, identity, field, message));
        }
    }
}

fn python_whitespace(character: char) -> bool {
    character.is_whitespace() || matches!(character, '\u{001c}'..='\u{001f}')
}

fn normalize_content(existing:&Value,patch:&Map<String,Value>,assets:&Path,renderer:Option<&dyn crate::question_edit::FormulaRenderer>)->Result<Value,CoreError>{match renderer{Some(renderer)=>crate::question_edit::normalize_question_edit_with_renderer(existing,patch,assets,renderer),None=>normalize_question_edit(existing,patch,assets)}}

fn parse_document(raw: &[u8]) -> Result<Value, CoreError> {
    if raw.len() > MAX_BYTES {
        return Err(invalid("JSON文件最大16MB"));
    }
    let raw = raw.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(raw);
    let document = strict_json::parse(raw, MAX_BYTES)
        .map_err(|error| invalid(format!("无法安全读取JSON：{error}")))?;
    let Some(top) = document.as_object() else {
        return Err(invalid("顶层仅允许format、version、questions字段"));
    };
    if top.len() != 3
        || ["format", "version", "questions"]
            .iter()
            .any(|field| !top.contains_key(*field))
    {
        return Err(invalid("顶层仅允许format、version、questions字段"));
    }
    if document["format"] != FORMAT || document["version"].as_i64() != Some(1) {
        return Err(invalid("填写文件格式或版本不支持"));
    }
    if document["questions"]
        .as_array()
        .is_none_or(|questions| !(1..=2000).contains(&questions.len()))
    {
        return Err(invalid("questions必须是包含1至2000题的数组"));
    }
    Ok(document)
}

impl ContentExchange {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&self) -> Result<(), CoreError> {
        self.previews
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?
            .clear();
        Ok(())
    }

    pub fn cancel(&self, token: &str) -> Result<(), CoreError> {
        self.previews
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?
            .remove(token);
        Ok(())
    }

    pub fn template(&self, workspace: &Workspace, ids: &[i64]) -> Result<Value, CoreError> {
        template(workspace, ids)
    }

    pub fn preview(&self, workspace: &Workspace, raw: &[u8]) -> Result<Value, CoreError> {
        self.preview_impl(workspace,raw,None)
    }
    pub fn preview_with_renderer(&self,workspace:&Workspace,raw:&[u8],renderer:&dyn crate::question_edit::FormulaRenderer)->Result<Value,CoreError>{self.preview_impl(workspace,raw,Some(renderer))}
    fn preview_impl(&self,workspace:&Workspace,raw:&[u8],renderer:Option<&dyn crate::question_edit::FormulaRenderer>)->Result<Value,CoreError>{
        let document = parse_document(raw)?;
        let mut errors = Vec::new();
        let mut proposed = Vec::new();
        let mut visible = Vec::new();
        let mut seen = HashSet::new();
        let mut connection = workspace.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
        for (index, entry) in document["questions"].as_array().unwrap().iter().enumerate() {
            let identity = entry.get("id").cloned().unwrap_or(Value::Null);
            let Some(entry_object) = entry.as_object() else {
                errors.push(validation_issue(index, &identity, "", "每题必须是对象"));
                continue;
            };
            let mut unknown: Vec<_> = entry_object
                .keys()
                .filter(|field| {
                    !FIELDS.contains(&field.as_str()) && !READ_ONLY.contains(&field.as_str())
                })
                .collect();
            unknown.sort();
            for field in unknown {
                errors.push(validation_issue(
                    index,
                    &identity,
                    field,
                    "非法字段；文件不能设置审核状态或执行命令",
                ));
            }
            let Some(identity_number) = identity.as_i64().filter(|identity| *identity > 0) else {
                errors.push(validation_issue(
                    index,
                    &identity,
                    "id",
                    "必须提供现有题目的正整数ID",
                ));
                continue;
            };
            if !seen.insert(identity_number) {
                errors.push(validation_issue(
                    index,
                    &identity,
                    "id",
                    "同一文件不能包含重复题号",
                ));
                continue;
            }
            let payload: Option<String> = transaction
                .query_row(
                    "SELECT payload FROM questions WHERE id=?",
                    [identity_number],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(payload) = payload else {
                errors.push(validation_issue(
                    index,
                    &identity,
                    "id",
                    "题号不存在；本轮不支持新增题",
                ));
                continue;
            };
            let question = decode_question(identity_number, &payload)?;
            if !positive_integer(&entry["expected_revision"]) {
                errors.push(validation_issue(
                    index,
                    &identity,
                    "expected_revision",
                    "必须提供整数版本号",
                ));
            } else if !python_equal(&entry["expected_revision"], &question["revision"]) {
                errors.push(validation_issue(
                    index,
                    &identity,
                    "expected_revision",
                    "版本已变化，请重新导出",
                ));
            }
            if !python_equal(&entry["source_key"], &question["source_key"]) {
                errors.push(validation_issue(
                    index,
                    &identity,
                    "source_key",
                    "原题来源标识不可改变且必须提供",
                ));
            }
            for field in ["stem_html", "pages"] {
                let original = question.get(field).cloned().unwrap_or_else(|| {
                    if field == "pages" {
                        json!([])
                    } else {
                        json!("")
                    }
                });
                if let Some(value) = entry.get(field)
                    && !python_equal(value, &original)
                {
                    errors.push(validation_issue(
                        index,
                        &identity,
                        field,
                        "原题题干、图片和页序为只读，禁止改写",
                    ));
                }
            }
            let patch: Map<_, _> = FIELDS
                .iter()
                .filter_map(|field| {
                    entry
                        .get(*field)
                        .map(|value| ((*field).to_owned(), value.clone()))
                })
                .collect();
            if patch.is_empty() {
                errors.push(validation_issue(
                    index,
                    &identity,
                    "",
                    "请至少提供一个可填写字段",
                ));
            }
            validate_patch(
                &patch,
                &workspace.config().assets_path(),
                index,
                &identity,
                &mut errors,
            );
            if errors.iter().any(|issue| issue["index"] == index) {
                continue;
            }
            let after =
                match normalize_content(&question, &patch, &workspace.config().assets_path(),renderer)
                {
                    Ok(after) => after,
                    Err(error) => {
                        errors.push(validation_issue(index, &identity, "", error.to_string()));
                        continue;
                    }
                };
            let changed: Vec<_> = FIELDS
                .into_iter()
                .filter(|field| !python_equal(&after[*field], &question[*field]))
                .collect();
            proposed.push(Proposed {
                id: identity_number,
                revision: question["revision"].clone(),
                baseline: digest(&question)?,
                patch,
            });
            visible.push(json!({
                "id":identity_number,"expected_revision":question["revision"],
                "stem_html":question["stem_html"],"changed_fields":changed,
                "before":field_values(&question,false),"after":field_values(&after,false),
                "answer_changed":changed.contains(&"answer_html")
            }));
        }
        transaction.commit()?;
        drop(connection);
        if !errors.is_empty() {
            return Err(validation("填写文件未通过校验，未修改任何题目", errors));
        }
        let mut previews = self
            .previews
            .lock()
            .map_err(|_| CoreError::LockUnavailable)?;
        previews.retain(|_, preview| preview.expires > Instant::now());
        if previews.len() >= 20 {
            return Err(invalid("待确认预览过多，请完成当前预览后再上传"));
        }
        let token = uuid::Uuid::new_v4().simple().to_string();
        previews.insert(
            token.clone(),
            Arc::new(Preview {
                expires: Instant::now() + PREVIEW_LIFETIME,
                workspace: workspace.config().root().to_owned(),
                proposed,
                requires_renderer:renderer.is_some(),
            }),
        );
        Ok(json!({"preview_id":token,"expires_in":1800,"count":visible.len(),"questions":visible}))
    }

    pub fn apply(&self, workspace: &Workspace, confirmation: &Value) -> Result<Value, CoreError> {
        self.apply_impl(workspace,confirmation,None)
    }
    pub fn apply_with_renderer(&self,workspace:&Workspace,confirmation:&Value,renderer:&dyn crate::question_edit::FormulaRenderer)->Result<Value,CoreError>{self.apply_impl(workspace,confirmation,Some(renderer))}
    fn apply_impl(&self,workspace:&Workspace,confirmation:&Value,renderer:Option<&dyn crate::question_edit::FormulaRenderer>)->Result<Value,CoreError>{
        let Some(body) = confirmation.as_object() else {
            return Err(invalid(
                "确认仅允许preview_id、reviewed_ids、answer_reviewed_ids字段",
            ));
        };
        if body.len() != 3
            || ["preview_id", "reviewed_ids", "answer_reviewed_ids"]
                .iter()
                .any(|field| !body.contains_key(*field))
        {
            return Err(invalid(
                "确认仅允许preview_id、reviewed_ids、answer_reviewed_ids字段",
            ));
        }
        let token = confirmation["preview_id"]
            .as_str()
            .ok_or_else(|| invalid("preview_id必须为文本"))?;
        let saved = {
            let mut previews = self
                .previews
                .lock()
                .map_err(|_| CoreError::LockUnavailable)?;
            previews.retain(|_, preview| preview.expires > Instant::now());
            previews
                .get(token)
                .filter(|preview| preview.workspace == workspace.config().root())
                .cloned()
                .ok_or_else(|| conflict("预览已过期或程序已重启，请重新上传", Vec::new()))?
        };
        let ids: HashSet<_> = saved.proposed.iter().map(|proposed| proposed.id).collect();
        let reviewed = checked_confirmation_ids(confirmation, "reviewed_ids", &ids)?;
        let answers = checked_confirmation_ids(confirmation, "answer_reviewed_ids", &ids)?;
        if reviewed != ids {
            return Err(invalid("请逐题勾选确认所有改动后再保存"));
        }
        let mut connection = workspace.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut updates = Vec::new();
        for proposed in &saved.proposed {
            let payload: Option<String> = transaction
                .query_row(
                    "SELECT payload FROM questions WHERE id=?",
                    [proposed.id],
                    |row| row.get(0),
                )
                .optional()?;
            let current = payload
                .as_deref()
                .map(|payload| decode_question(proposed.id, payload))
                .transpose()?;
            let Some(current) =
                current.filter(|current| python_equal(&current["revision"], &proposed.revision))
            else {
                return Err(stale_error(proposed.id));
            };
            if digest(&current)? != proposed.baseline {
                return Err(stale_error(proposed.id));
            }
            if saved.requires_renderer&&renderer.is_none(){return Err(invalid("填写预览使用了公式转换，确认须使用同一转换路径"));}
            let mut updated = normalize_content(
                &current,
                &proposed.patch,
                &workspace.config().assets_path(),
                renderer,
            )?;
            updated["reviewed"] = json!(true);
            if answers.contains(&proposed.id) {
                if updated["answer_html"]
                    .as_str()
                    .unwrap_or("")
                    .trim_matches(python_whitespace)
                    .is_empty()
                {
                    return Err(invalid("空答案不能标记为已核验"));
                }
                updated["answer_reviewed"] = json!(true);
            }
            updated["revision"] = next_revision(&current["revision"])?;
            updated["updated_at"] = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .map_err(|error| invalid(error.to_string()))?
                .into();
            updates.push((proposed.id, updated));
        }
        let mut catalog_changed = false;
        for (identity, updated) in &mut updates {
            updated.as_object_mut().unwrap().remove("id");
            transaction.execute(
                "UPDATE questions SET payload=? WHERE id=?",
                params![crate::stem::encode(updated)?, *identity],
            )?;
            if projection::project_question_tracking_catalog(&transaction, *identity, updated)? {
                catalog_changed = true;
            }
        }
        if !updates.is_empty() {
            bump_workspace_revision(&transaction)?;
            if catalog_changed {
                crate::workspace::bump_catalog_revision(&transaction)?;
            }
        }
        transaction.commit()?;
        drop(connection);
        self.cancel(token)?;
        Ok(
            json!({"ok":true,"updated":updates.len(),"question_ids":updates.iter().map(|(identity,_)|*identity).collect::<Vec<_>>()}),
        )
    }
}

fn checked_confirmation_ids(
    body: &Value,
    field: &str,
    allowed: &HashSet<i64>,
) -> Result<HashSet<i64>, CoreError> {
    let values = body[field]
        .as_array()
        .ok_or_else(|| invalid(format!("{field}必须是不重复的当前预览题号数组")))?;
    let mut result = HashSet::new();
    for value in values {
        let identity = value
            .as_i64()
            .filter(|identity| allowed.contains(identity))
            .ok_or_else(|| invalid(format!("{field}必须是不重复的当前预览题号数组")))?;
        if !result.insert(identity) {
            return Err(invalid(format!("{field}必须是不重复的当前预览题号数组")));
        }
    }
    Ok(result)
}

fn stale_error(identity: i64) -> CoreError {
    conflict(
        "题目已变化，整个批次未保存，请重新导出并校对",
        vec![json!({"id":identity,"field":"expected_revision","message":"版本冲突"})],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceConfig;

    #[test]
    fn expired_previews_are_rejected_and_pool_capacity_is_reclaimed() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = Workspace::open(
            WorkspaceConfig::new(directory.path().join("content-expiration")).unwrap(),
        )
        .unwrap();
        let question = workspace.question_insert(json!({"source_key":"expiry:question","title":"原题","stem_html":"<p>题目</p>","revision":1})).unwrap();
        let exchange = ContentExchange::new();
        let raw = serde_json::to_vec(&json!({"format":FORMAT,"version":1,"questions":[{"id":question["id"],"expected_revision":1,"source_key":"expiry:question","notes":"补充笔记"}]})).unwrap();
        let mut tokens = Vec::new();
        for _ in 0..20 {
            tokens.push(
                exchange.preview(&workspace, &raw).unwrap()["preview_id"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            );
        }
        assert!(matches!(
            exchange.preview(&workspace, &raw),
            Err(CoreError::ContentValidation { .. })
        ));
        {
            let mut previews = exchange.previews.lock().unwrap();
            Arc::get_mut(previews.get_mut(&tokens[0]).unwrap())
                .unwrap()
                .expires = Instant::now() - Duration::from_secs(1);
        }
        assert!(matches!(exchange.apply(&workspace,&json!({"preview_id":tokens[0],"reviewed_ids":[question["id"]],"answer_reviewed_ids":[]})),Err(CoreError::ContentConflict{..})));
        assert!(exchange.preview(&workspace, &raw).is_ok());
        exchange.cancel(&tokens[1]).unwrap();
        assert!(exchange.preview(&workspace, &raw).is_ok());
        assert_eq!(
            workspace
                .question_get(question["id"].as_i64().unwrap())
                .unwrap(),
            question
        );
    }
}

#[cfg(test)]
mod answer_math_contract {
    #[test]
    fn formal_and_draft_ingress_share_equation_checks() {
        let dir=tempfile::tempdir().unwrap();
        for (body,ok) in [("<mfrac><mn>1</mn><mi>x</mi></mfrac>",true),("<menclose><mi>x</mi></menclose>",false),("<mphantom><mi>x</mi></mphantom>",false),("<mmultiscripts><mi>x</mi></mmultiscripts>",false),("<mi mathvariant='bold'>x</mi>",false),("<mtr><mtd><mi>x</mi></mtd></mtr>",false),("<mtable><mtr><mtd columnalign='left'><mn>1</mn></mtd></mtr><mtr><mtd columnalign='right'><mn>2</mn></mtd></mtr></mtable>",false),("<mfrac><mn>1</mn></mfrac>",false)] {
            let html=format!("<p><math>{body}</math></p>");
            assert_eq!(super::validate_answer_html(&html,dir.path()).is_ok(),ok,"{html}");
            assert_eq!(super::validate_answer_markup(&html).is_ok(),ok,"{html}");
        }
    }
}
