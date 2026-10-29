use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::CoreError;

pub const LEGACY_CATALOG_SHA256: &str =
    "03d8afe179231b92dd216b5b4327664bf61fa7be4ed6df73173fa0ed17b664e5";
const LEGACY_CATALOG: &str = include_str!("../resources/legacy_catalog.json");

#[derive(Clone)]
pub struct LegacyCatalog {
    aliases: HashMap<String, String>,
    paths: HashMap<String, Value>,
    source_order: Vec<String>,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}

/// Shared metadata projection: navigation never needs question bodies or answers.
pub(crate) fn navigation_record(question: &Value) -> Value {
    let mut record = serde_json::Map::new();
    for field in ["source_key", "package_source_key", "course_id", "catalog_path", "catalog_source",
        "group", "chapter", "lesson", "section", "source_group", "source_chapter", "source_lesson",
        "source_section", "number", "id"] {
        if let Some(value) = question.get(field) {
            record.insert(field.into(), value.clone());
        }
    }
    Value::Object(record)
}

fn text<'value>(value: &'value Value, key: &str) -> Result<&'value str, CoreError> {
    value[key]
        .as_str()
        .ok_or_else(|| invalid(format!("目录{key}必须为文字")))
}

fn array<'value>(value: &'value Value, key: &str) -> Result<&'value Vec<Value>, CoreError> {
    value[key]
        .as_array()
        .ok_or_else(|| invalid(format!("目录{key}必须为数组")))
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(boolean) => *boolean,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(string) => !string.is_empty(),
        Value::Array(values) => !values.is_empty(),
        Value::Object(values) => !values.is_empty(),
    }
}

fn validate_path(path: &Value) -> Result<(), CoreError> {
    let nodes = path
        .as_array()
        .ok_or_else(|| invalid("题目目录路径必须为数组"))?;
    if nodes.len() > 10 {
        return Err(invalid("题目目录路径层级超出范围"));
    }
    for node in nodes {
        for key in ["id", "title", "kind"] {
            text(node, key)?;
        }
    }
    Ok(())
}

impl LegacyCatalog {
    pub fn bundled() -> Result<&'static Self, CoreError> {
        static CATALOG: OnceLock<Result<LegacyCatalog, String>> = OnceLock::new();
        CATALOG
            .get_or_init(|| {
                if hex::encode(Sha256::digest(LEGACY_CATALOG.as_bytes())) != LEGACY_CATALOG_SHA256 {
                    return Err("内置历史目录摘要不一致".to_owned());
                }
                let document: Value =
                    serde_json::from_str(LEGACY_CATALOG).map_err(|error| error.to_string())?;
                Self::from_document(&document).map_err(|error| error.to_string())
            })
            .as_ref()
            .map_err(|message| invalid(message.clone()))
    }

    pub fn from_document(document: &Value) -> Result<Self, CoreError> {
        let mut paths = HashMap::new();
        let mut source_order = Vec::new();
        for course in array(document, "sources")? {
            for chapter in array(course, "chapters")? {
                for lesson in array(chapter, "lessons")? {
                    let path = Value::Array(
                        [(course, "course"), (chapter, "chapter"), (lesson, "lesson")]
                            .into_iter()
                            .map(|(node, kind)| {
                                Ok(json!({"id":text(node,"id")?,"title":text(node,"title")?,"kind":kind}))
                            })
                            .collect::<Result<Vec<_>, CoreError>>()?,
                    );
                    for source in array(lesson, "source_keys")? {
                        let key = source
                            .as_str()
                            .ok_or_else(|| invalid("历史题目来源身份必须为文字"))?;
                        source_order.push(key.to_owned());
                        paths.insert(key.to_owned(), path.clone());
                    }
                }
            }
        }
        let aliases = document["aliases"]
            .as_object()
            .ok_or_else(|| invalid("历史别名必须为对象"))?
            .iter()
            .map(|(incoming, original)| {
                let original = original
                    .as_str()
                    .filter(|target| !target.is_empty())
                    .ok_or_else(|| invalid("历史别名目标必须为非空文字"))?;
                if incoming.is_empty() {
                    return Err(invalid("历史别名来源不能为空"));
                }
                Ok((incoming.to_owned(), original.to_owned()))
            })
            .collect::<Result<_, CoreError>>()?;
        Ok(Self {
            aliases,
            paths,
            source_order,
        })
    }

    pub fn alias_target<'catalog>(&'catalog self, source_key: &str) -> Option<&'catalog str> {
        self.aliases.get(source_key).map(String::as_str)
    }

    pub fn lookup_existing<'record>(
        &self,
        source_key: &str,
        old: &'record HashMap<String, Value>,
    ) -> Option<&'record Value> {
        old.get(source_key).or_else(|| {
            self.alias_target(source_key)
                .and_then(|target| old.get(target))
        })
    }

    pub fn navigation_path(&self, question: &Value) -> Result<Value, CoreError> {
        if question.get("catalog_path").is_some_and(truthy) {
            validate_path(&question["catalog_path"])?;
            return Ok(question["catalog_path"].clone());
        }
        let mut path = question
            .get("source_key")
            .and_then(Value::as_str)
            .and_then(|source_key| self.paths.get(source_key))
            .cloned()
            .unwrap_or_else(|| json!([]));
        if path.as_array().unwrap().is_empty() {
            for key in ["group", "chapter", "lesson"] {
                if !question.get(key).is_some_and(truthy) {
                    continue;
                }
                let title = text(question, key)?;
                let source_key = format!("source_{key}");
                let identity = question
                    .get(&source_key)
                    .filter(|value| truthy(value))
                    .map(|value| {
                        value
                            .as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| invalid("历史目录身份必须为文字"))
                    })
                    .transpose()?
                    .unwrap_or_else(|| format!("{key}-{title}"));
                path.as_array_mut().unwrap().push(json!({
                    "id":identity,"title":title,"kind":if key=="group" {"course"} else {key}
                }));
            }
            return Ok(path);
        }
        Ok(path)
    }

    pub(crate) fn legacy_path_before_title_removal(&self, question: &Value) -> Result<Value, CoreError> {
        let mut path = self.navigation_path(question)?;
        if question.get("catalog_path").is_some_and(truthy)
            || !question.get("source_key").and_then(Value::as_str).is_some_and(|key| self.paths.contains_key(key)) {
            return Ok(path);
        }
        if let Some(title) = question.get("title").and_then(Value::as_str)
            && let Some((section_title, number)) = title.rsplit_once(" · ")
            && number.chars().next().is_some_and(python_decimal_digit)
        {
            let lesson = path.as_array().unwrap().last().unwrap();
            let digest = hex::encode(Sha256::digest(section_title.as_bytes()));
            let section_id = format!("{}-section-{}", text(lesson, "id")?, &digest[..12]);
            path.as_array_mut().unwrap().push(json!({
                "id":section_id,"title":section_title,"kind":"section"
            }));
        }
        Ok(path)
    }

    pub fn navigation_source(&self, question: &Value) -> Result<Value, CoreError> {
        if question.get("catalog_source").is_some_and(truthy) {
            text(&question["catalog_source"], "id")?;
            text(&question["catalog_source"], "title")?;
            return Ok(question["catalog_source"].clone());
        }
        let path = self.navigation_path(question)?;
        let identity = question
            .get("course_id")
            .filter(|value| truthy(value))
            .cloned()
            .or_else(|| path.as_array().unwrap().first().map(|node| node["id"].clone()))
            .unwrap_or_else(|| json!("original"));
        let known_legacy = question
            .get("source_key")
            .and_then(Value::as_str)
            .is_some_and(|source_key| self.paths.contains_key(source_key));
        let title = if known_legacy {
            json!("原有练习")
        } else {
            question.get("group").cloned().unwrap_or_else(|| json!("原资料"))
        };
        let source = json!({"id":identity,"title":title});
        text(&source, "id")?;
        text(&source, "title")?;
        Ok(source)
    }

    pub fn ordered_questions(
        &self,
        questions: &[Value],
        datasets: &[Value],
    ) -> Result<Vec<Value>, CoreError> {
        let mut by_source = HashMap::new();
        let mut by_key = HashMap::new();
        for question in questions {
            let source_key = text(question, "source_key")?;
            by_source.insert(source_key, question);
            let package_key = question.get("package_source_key").unwrap_or(&question["source_key"]);
            by_key.insert(
                package_key
                    .as_str()
                    .ok_or_else(|| invalid("课程题目来源身份必须为文字"))?,
                question,
            );
        }
        let mut ordered = Vec::new();
        let mut seen = HashSet::new();
        for key in &self.source_order {
            append_question(by_source.get(key.as_str()).copied(), &mut seen, &mut ordered)?;
        }
        for course in datasets.iter().rev() {
            let course_id = text(course, "id")?;
            for chapter in array(course, "chapters")? {
                for lesson in array(chapter, "lessons")? {
                    for section in array(lesson, "sections")? {
                        for question_id in array(section, "question_ids")? {
                            let question_id = question_id
                                .as_str()
                                .ok_or_else(|| invalid("课程目录题目身份必须为文字"))?;
                            let key = format!("course:{course_id}:{question_id}");
                            append_question(by_key.get(key.as_str()).copied(), &mut seen, &mut ordered)?;
                        }
                    }
                }
            }
        }
        Ok(ordered)
    }

    fn tree(
        &self,
        questions: &[Value],
        originals: &HashMap<i64, Vec<Value>>,
    ) -> Result<(Vec<CatalogNode>, usize), CoreError> {
        let mut roots = Vec::new();
        let mut seen = HashSet::new();
        for question in questions {
            let question_id = Identity::parse(&question["id"])?;
            if seen.contains(&question_id) {
                continue;
            }
            let path = self.navigation_path(question)?;
            if path.as_array().unwrap().is_empty() {
                continue;
            }
            seen.insert(question_id.clone());
            let source = self.navigation_source(question)?;
            let mut display_path = Vec::new();
            for node in path.as_array().unwrap() {
                display_path.push(node.clone());
                if node["kind"] == "lesson" {
                    let mut source_node = source.clone();
                    source_node["kind"] = json!("source");
                    display_path.push(source_node);
                }
            }
            let original_records = question["id"]
                .as_i64()
                .and_then(|identity| originals.get(&identity))
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let mut prefix = String::new();
            let mut children = &mut roots;
            for entry in display_path {
                let kind = text(&entry, "kind")?;
                let entry_id = text(&entry, "id")?;
                let identity = if prefix.is_empty() {
                    format!("course:{entry_id}")
                } else {
                    format!("{prefix}:{kind}:{entry_id}")
                };
                let index = children
                    .iter()
                    .position(|node: &CatalogNode| node.kind == kind && node.entry_id == entry_id)
                    .unwrap_or_else(|| {
                        children.push(CatalogNode::branch(&identity, &entry));
                        children.len() - 1
                    });
                let node = &mut children[index];
                node.question_ids.push(question_id.clone());
                let source_index = node.sources.iter().position(|bucket| bucket["id"] == source["id"])
                    .unwrap_or_else(|| {
                        let mut bucket = source.clone();
                        bucket["question_ids"] = json!([]);
                        bucket["originals"] = json!([]);
                        node.sources.push(bucket);
                        node.sources.len()-1
                    });
                let bucket = &mut node.sources[source_index];
                bucket["question_ids"].as_array_mut().unwrap().push(question_id.value());
                for original in original_records {
                    if !node.originals.contains(original) {
                        node.originals.push(original.clone());
                    }
                    let bucket_originals = bucket["originals"].as_array_mut().unwrap();
                    if !bucket_originals.contains(original) {
                        bucket_originals.push(original.clone());
                    }
                }
                prefix = identity;
                children = &mut node.children;
            }
            children.push(CatalogNode::question(question, question_id)?);
        }
        Ok((roots, questions.len()-seen.len()))
    }

    pub fn catalog_tree(
        &self,
        questions: &[Value],
        originals: &HashMap<i64, Vec<Value>>,
    ) -> Result<Value, CoreError> {
        let (nodes, uncatalogued) = self.tree(questions, originals)?;
        Ok(json!({
            "sources":nodes.iter().map(CatalogNode::value).collect::<Vec<_>>(),
            "uncatalogued_count":uncatalogued
        }))
    }
}

fn python_decimal_digit(character: char) -> bool {
    const STARTS: [u32; 63] = [
        0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6,
        0xc66, 0xce6, 0xd66, 0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0,
        0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50,
        0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10, 0x104a0,
        0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0,
        0x11650, 0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0,
        0x11f50, 0x16a60, 0x16ac0, 0x16b50, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e950,
        0x1fbf0,
    ];
    let codepoint = character as u32;
    (0x1d7ce..=0x1d7ff).contains(&codepoint)
        || STARTS.iter().any(|start| (*start..=*start + 9).contains(&codepoint))
}

fn append_question(
    question: Option<&Value>,
    seen: &mut HashSet<Identity>,
    ordered: &mut Vec<Value>,
) -> Result<(), CoreError> {
    if let Some(question) = question {
        let identity = Identity::parse(&question["id"])?;
        if seen.insert(identity) {
            ordered.push(question.clone());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Identity {
    Integer(i64),
    Text(String),
}

impl Identity {
    fn parse(value: &Value) -> Result<Self, CoreError> {
        if let Some(number) = value.as_i64() {
            return Ok(Self::Integer(number));
        }
        if let Some(string) = value.as_str() {
            return Ok(Self::Text(string.to_owned()));
        }
        Err(invalid("目录题目身份必须为整数或预览身份文字"))
    }

    fn value(&self) -> Value {
        match self {
            Self::Integer(number) => json!(number),
            Self::Text(string) => json!(string),
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Integer(number) => number.to_string(),
            Self::Text(string) => string.clone(),
        }
    }
}

struct CatalogNode {
    id: String,
    entry_id: String,
    title: Value,
    kind: String,
    question_ids: Vec<Identity>,
    children: Vec<CatalogNode>,
    sources: Vec<Value>,
    originals: Vec<Value>,
    question_id: Option<Identity>,
}

impl CatalogNode {
    fn branch(identity: &str, entry: &Value) -> Self {
        Self {
            id: identity.to_owned(),
            entry_id: entry["id"].as_str().unwrap().to_owned(),
            title: entry["title"].clone(),
            kind: entry["kind"].as_str().unwrap().to_owned(),
            question_ids: Vec::new(),
            children: Vec::new(),
            sources: Vec::new(),
            originals: Vec::new(),
            question_id: None,
        }
    }

    fn question(question: &Value, identity: Identity) -> Result<Self, CoreError> {
        Ok(Self {
            id: format!("question:{}",identity.display()),
            entry_id: identity.display(),
            title: question.get("number").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| identity.display().into()),
            kind: "question".to_owned(),
            question_ids: vec![identity.clone()],
            children: Vec::new(),
            sources: Vec::new(),
            originals: Vec::new(),
            question_id: Some(identity),
        })
    }

    fn value(&self) -> Value {
        let mut node = json!({
            "id":self.id,"title":self.title,"kind":self.kind,
            "question_ids":self.question_ids.iter().map(Identity::value).collect::<Vec<_>>(),
            "children":self.children.iter().map(Self::value).collect::<Vec<_>>(),
            "sources":self.sources,"originals":self.originals,
        });
        if let Some(identity) = &self.question_id {
            node["question_id"] = identity.value();
            node["number"] = self.title.clone();
            node.as_object_mut().unwrap().remove("title");
        }
        node
    }
}

fn flatten<'tree>(nodes: &'tree [CatalogNode], result: &mut HashMap<String, &'tree CatalogNode>) {
    for node in nodes {
        if node.kind == "question" {
            continue;
        }
        result.insert(node.id.clone(), node);
        flatten(&node.children, result);
    }
}

fn ordered_nodes(first: &[CatalogNode], second: &[CatalogNode]) -> Vec<String> {
    let mut ordered = Vec::new();
    let mut seen = HashSet::new();
    for node in first.iter().chain(second) {
        if node.kind != "question" && seen.insert(&node.id) {
            ordered.push(node.id.clone());
        }
    }
    ordered
}

fn path_titles(path: &Value) -> Vec<Value> {
    path.as_array().unwrap().iter().map(|node| node["title"].clone()).collect()
}

pub fn preview_structure(existing: &[Value], changes: &[Value]) -> Result<Value, CoreError> {
    let legacy = LegacyCatalog::bundled()?;
    let mut current: Vec<Value> = Vec::new();
    let mut positions = HashMap::new();
    for question in existing {
        let identity = Identity::parse(&question["id"])?;
        if let Some(position) = positions.get(&identity) {
            current[*position] = navigation_record(question);
        } else {
            positions.insert(identity, current.len());
            current.push(navigation_record(question));
        }
    }
    let mut projected = current.clone();
    let mut projected_positions = positions.clone();
    let mut affected_before = HashSet::new();
    let mut affected_after = HashSet::new();
    let mut moves: Vec<(Vec<Value>,Vec<Value>,usize)> = Vec::new();
    for change in changes {
        let incoming = &change["incoming"];
        if !incoming.is_object() {
            return Err(invalid("预览缺少新版题目"));
        }
        let identity = change.get("id").filter(|value| !value.is_null()).map(Identity::parse).transpose()?;
        let existing_index = identity.as_ref().and_then(|identity| positions.get(identity)).copied();
        let target_identity = if let Some(index) = existing_index {
            let old = &current[index];
            let identity = Identity::parse(&old["id"])?;
            for field in ["catalog_path","catalog_source","group","chapter","lesson"] {
                projected[index][field] = incoming[field].clone();
            }
            affected_before.insert(identity.clone());
            let before_path = legacy.navigation_path(old)?;
            let after_path = legacy.navigation_path(incoming)?;
            if before_path != after_path {
                let before_titles = path_titles(&before_path);
                let after_titles = path_titles(&after_path);
                if let Some(entry) = moves.iter_mut().find(|(before,after,_)| *before==before_titles && *after==after_titles) {
                    entry.2 += 1;
                } else {
                    moves.push((before_titles,after_titles,1));
                }
            }
            identity
        } else {
            let key = text(change,"key")?;
            let identity = Identity::Text(format!("incoming:{key}"));
            let mut question = navigation_record(incoming);
            question["id"] = identity.value();
            if let Some(index) = projected_positions.get(&identity) {
                projected[*index]=question;
            } else {
                projected_positions.insert(identity.clone(), projected.len());
                projected.push(question);
            }
            identity
        };
        affected_after.insert(target_identity);
    }
    let (before,_) = legacy.tree(&current,&HashMap::new())?;
    let (after,_) = legacy.tree(&projected,&HashMap::new())?;
    let mut before_by_id = HashMap::new();
    let mut after_by_id = HashMap::new();
    flatten(&before,&mut before_by_id);
    flatten(&after,&mut after_by_id);
    let mut touched = HashSet::new();
    for node in before_by_id.values() {
        if node.question_ids.iter().any(|identity| affected_before.contains(identity)) {
            touched.insert(node.id.clone());
        }
    }
    for node in after_by_id.values() {
        if node.question_ids.iter().any(|identity| affected_after.contains(identity)) {
            touched.insert(node.id.clone());
        }
    }
    for node in before_by_id.values().chain(after_by_id.values()) {
        if node.kind=="lesson" && touched.contains(&node.id) {
            touched.extend(node.children.iter().filter(|child| child.kind=="source").map(|child| child.id.clone()));
        }
    }
    let mut builder = PreviewBuilder {
        before:&before_by_id,after:&after_by_id,touched:&touched,
        new:0,reused:0,renamed:0,empty:0,
    };
    let mut roots = Vec::new();
    for identity in ordered_nodes(&after,&before) {
        if let Some(node) = builder.build(&identity) {
            roots.push(node);
        }
    }
    Ok(json!({
        "roots":roots,"counts":{"new":builder.new,"reused":builder.reused,"renamed":builder.renamed,"empty":builder.empty},
        "before_questions":current.len(),"after_questions":projected.len(),
        "moves":moves.into_iter().map(|(before,after,count)| json!({"before":before,"after":after,"questions":count})).collect::<Vec<_>>()
    }))
}

struct PreviewBuilder<'tree> {
    before: &'tree HashMap<String,&'tree CatalogNode>,
    after: &'tree HashMap<String,&'tree CatalogNode>,
    touched: &'tree HashSet<String>,
    new:usize,
    reused:usize,
    renamed:usize,
    empty:usize,
}

impl PreviewBuilder<'_> {
    fn build(&mut self, identity:&str) -> Option<Value> {
        if !self.touched.contains(identity) {
            return None;
        }
        let old = self.before.get(identity).copied();
        let fresh = self.after.get(identity).copied();
        let node = fresh.or(old)?;
        let status = match (old,fresh) {
            (None,Some(_)) => {self.new+=1; "new"},
            (Some(_),None) => {self.empty+=1; "empty"},
            (Some(old),Some(fresh)) if old.title!=fresh.title => {self.renamed+=1;"renamed"},
            (Some(old),Some(fresh)) => {
                self.reused+=1;
                let before_set:HashSet<_>=old.question_ids.iter().collect();
                let after_set:HashSet<_>=fresh.question_ids.iter().collect();
                if before_set!=after_set || old.sources!=fresh.sources {"updated"} else {"unchanged"}
            },
            (None,None)=>return None,
        };
        let old_sources=old.map(|node|node.sources.as_slice()).unwrap_or(&[]);
        let new_sources=fresh.map(|node|node.sources.as_slice()).unwrap_or(&[]);
        let mut sources=Vec::new();
        let mut seen=HashSet::new();
        for source in old_sources.iter().chain(new_sources) {
            let key=source["id"].as_str().unwrap();
            if !seen.insert(key) {continue;}
            let previous=old_sources.iter().find(|source|source["id"]==key);
            let next=new_sources.iter().find(|source|source["id"]==key);
            sources.push(json!({
                "title":next.or(previous).unwrap()["title"],
                "before":previous.map(|source|source["question_ids"].as_array().unwrap().len()).unwrap_or(0),
                "after":next.map(|source|source["question_ids"].as_array().unwrap().len()).unwrap_or(0)
            }));
        }
        let mut children=Vec::new();
        for child_id in ordered_nodes(fresh.map(|node|node.children.as_slice()).unwrap_or(&[]),old.map(|node|node.children.as_slice()).unwrap_or(&[])) {
            if let Some(child)=self.build(&child_id) {children.push(child);}
        }
        Some(json!({
            "id":identity,"title":node.title,"kind":node.kind,"status":status,
            "before_title":old.map(|node|&node.title),
            "before":old.map(|node|node.question_ids.len()).unwrap_or(0),
            "after":fresh.map(|node|node.question_ids.len()).unwrap_or(0),
            "sources":sources,"children":children,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        let mut fixture:Value=serde_json::from_str(include_str!("../tests/fixtures/python-course-catalog.json")).unwrap();
        for case in fixture["navigation"].as_array_mut().unwrap(){crate::question_record::retire_stored_question(&mut case["question"]).unwrap();}
        for case in fixture["trees"].as_array_mut().unwrap(){
            for question in case["questions"].as_array_mut().unwrap(){crate::question_record::retire_stored_question(question).unwrap();}
            let questions=case["questions"].as_array().unwrap().clone();
            fn retire_leaf(value:&mut Value,questions:&[Value]){
                match value{
                    Value::Object(node)=>{
                        if node.get("kind").and_then(Value::as_str)==Some("question"){
                            let id=node["question_id"].clone();
                            let number=questions.iter().find(|question|question["id"]==id).and_then(|question|question.get("number")).filter(|value|!value.is_null()).cloned().unwrap_or_else(||id.as_str().map(str::to_owned).unwrap_or_else(||id.to_string()).into());
                            node.remove("title");node.insert("number".into(),number);
                        }else{for child in node.values_mut(){retire_leaf(child,questions);}}
                    },
                    Value::Array(values)=>for child in values{retire_leaf(child,questions);},_=>{}
                }
            }
            retire_leaf(&mut case["expected"],&questions);
        }
        fixture
    }

    #[test]
    fn bundled_legacy_aliases_are_exact_and_direct_source_key_wins() {
        let catalog = LegacyCatalog::bundled().unwrap();
        assert_eq!(catalog.source_order.len(),1192);
        assert_eq!(catalog.aliases.len(),2478);
        let source_key="course:math-week7-weekend-20261015:week7-q1";
        let legacy_key="math-weekend-and-lesson-practice-20261012:weekend-homework:week7-q1";
        assert_eq!(catalog.alias_target(source_key),Some(legacy_key));
        assert_eq!(catalog.alias_target("course:math-complete-library:week7-q1"),Some(legacy_key));
        let mut old=HashMap::from([(legacy_key.to_owned(),json!({"id":73,"source_key":legacy_key,"notes":"个人记录"}))]);
        assert_eq!(catalog.lookup_existing(source_key,&old).unwrap()["id"],73);
        assert!(catalog.lookup_existing("course:math-week7-weekend-20261015:unknown",&old).is_none());
        old.insert(source_key.to_owned(),json!({"id":74,"source_key":source_key}));
        assert_eq!(catalog.lookup_existing(source_key,&old).unwrap()["id"],74);
        assert_eq!(catalog.lookup_existing(legacy_key,&old).unwrap()["notes"],"个人记录");
        let synthetic=LegacyCatalog::from_document(&json!({"sources":[],"aliases":{"first":"second","second":"third"}})).unwrap();
        let chained=HashMap::from([("third".to_owned(),json!({"id":91}))]);
        assert!(synthetic.lookup_existing("first",&chained).is_none());
        assert_eq!(synthetic.lookup_existing("second",&chained).unwrap()["id"],91);
    }

    #[test]
    fn python_navigation_paths_and_source_fallback_match() {
        let catalog=LegacyCatalog::bundled().unwrap();
        for case in fixture()["navigation"].as_array().unwrap() {
            let original=case["question"].clone();
            assert_eq!(catalog.navigation_path(&original).unwrap(),case["path"],"{}",case["name"]);
            assert_eq!(catalog.navigation_source(&original).unwrap(),case["source"],"{}",case["name"]);
            assert_eq!(original,case["question"]);
        }
        assert!(python_decimal_digit('١'));
        assert!(python_decimal_digit('１'));
        assert!(!python_decimal_digit('²'));
        assert!(!python_decimal_digit('\u{1ccf0}'));
    }

    #[test]
    fn python_multisource_tree_originals_and_uncatalogued_counts_match() {
        let catalog=LegacyCatalog::bundled().unwrap();
        for case in fixture()["trees"].as_array().unwrap() {
            let questions=case["questions"].as_array().unwrap();
            let originals=case["originals"].as_object().unwrap().iter().map(|(identity,records)|
                (identity.parse::<i64>().unwrap(),records.as_array().unwrap().clone())
            ).collect();
            let actual=catalog.catalog_tree(questions,&originals).unwrap();
            assert_eq!(actual,case["expected"],"{}",case["name"]);
        }
    }

    #[test]
    fn python_preview_structure_preserves_moves_untouched_sources_and_frozen_inputs() {
        for case in fixture()["previews"].as_array().unwrap() {
            let existing=case["existing"].as_array().unwrap();
            let changes=case["changes"].as_array().unwrap();
            let frozen=(existing.clone(),changes.clone());
            let actual=preview_structure(existing,changes).unwrap();
            assert_eq!(actual,case["expected"],"{}",case["name"]);
            assert_eq!((existing,changes),(&frozen.0,&frozen.1));
        }
    }

    #[test]
    fn python_catalog_order_is_legacy_then_reverse_datasets_without_duplicates() {
        let catalog=LegacyCatalog::bundled().unwrap();
        for case in fixture()["ordering"].as_array().unwrap() {
            let ordered=catalog.ordered_questions(case["questions"].as_array().unwrap(),case["datasets"].as_array().unwrap()).unwrap();
            assert_eq!(ordered,case["expected"].as_array().unwrap().clone());
            assert_eq!(ordered.iter().map(|question|question["id"].as_i64().unwrap()).collect::<Vec<_>>(),vec![2,3,5,1]);
        }
    }

    #[test]
    fn invalid_shapes_return_errors_without_panicking_or_inferring_aliases() {
        let catalog=LegacyCatalog::bundled().unwrap();
        assert!(LegacyCatalog::from_document(&json!({"sources":[],"aliases":{"x":2}})).is_err());
        assert!(catalog.navigation_path(&json!({"catalog_path":[{"id":"c"}]})).is_err());
        assert!(catalog.catalog_tree(&[json!({"id":null,"title":"无效"})],&HashMap::new()).is_err());
        assert!(preview_structure(&[],&[json!({"key":"new","incoming":null})]).is_err());
        assert!(catalog.alias_target("course:same-title:q1").is_none());
    }
}
