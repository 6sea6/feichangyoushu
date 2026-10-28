//! Text-node adapter matching backend.formulas.render_formulas.
//! HTML tokens are inert data; no source scripts, links, or commands run.
use super::{LatexError, convert};
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{
    BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
    states::RawKind,
};
use regex::Regex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormulaRender {
    pub html: String,
    pub warnings: Vec<String>,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug)]
enum Kind {
    Root,
    Element(String, Vec<(String, String)>),
    Text(String),
    Comment(String),
    Doctype(String),
    ProcessingInstruction(String),
}
#[derive(Clone, Debug)]
struct Node {
    kind: Kind,
    children: Vec<usize>,
}
struct Tree {
    nodes: Vec<Node>,
    stack: Vec<usize>,
    error: bool,
}
impl Tree {
    fn new() -> Self {
        Self {
            nodes: vec![Node {
                kind: Kind::Root,
                children: Vec::new(),
            }],
            stack: vec![0],
            error: false,
        }
    }
    fn push(&mut self, kind: Kind) -> usize {
        if self.nodes.len() >= 200_000 {
            self.error = true;
            return 0;
        }
        let identity = self.nodes.len();
        self.nodes.push(Node {
            kind,
            children: Vec::new(),
        });
        let parent = *self.stack.last().unwrap();
        self.nodes[parent].children.push(identity);
        identity
    }
    fn text(&mut self, text: &str) {
        let parent = *self.stack.last().unwrap();
        if let Some(last) = self.nodes[parent].children.last().copied()
            && let Kind::Text(value) = &mut self.nodes[last].kind
        {
            value.push_str(text);
            return;
        }
        self.push(Kind::Text(text.into()));
    }
}
struct Sink {
    tree: RefCell<Tree>,
    preserved: HashMap<String, Kind>,
}
const VOID: &[&str] = &[
    "area", "base", "basefont", "bgsound", "br", "col", "command", "embed", "frame", "hr", "image",
    "img", "input", "isindex", "keygen", "link", "menuitem", "meta", "nextid", "param", "source",
    "spacer", "track", "wbr",
];
impl TokenSink for Sink {
    type Handle = ();
    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut tree = self.tree.borrow_mut();
        if tree.error {
            return TokenSinkResult::Continue;
        }
        match token {
            Token::TagToken(tag) => {
                let name = tag.name.to_string();
                if tag.kind == TagKind::EndTag {
                    if let Some(position)=tree.stack.iter().rposition(|identity|matches!(&tree.nodes[*identity].kind,Kind::Element(tag,_)if tag==&name)){tree.stack.truncate(position.max(1));}
                } else {
                    let attrs = tag
                        .attrs
                        .into_iter()
                        .map(|attribute| {
                            (
                                attribute.name.local.to_string(),
                                attribute.value.to_string(),
                            )
                        })
                        .collect();
                    let identity = tree.push(Kind::Element(name.clone(), attrs));
                    if !tag.self_closing && !VOID.contains(&name.as_str()) {
                        tree.stack.push(identity);
                        if tree.stack.len() > 512 {
                            tree.error = true;
                        }
                        if name == "script" {
                            return TokenSinkResult::RawData(RawKind::ScriptData);
                        }
                        if name == "style" {
                            return TokenSinkResult::RawData(RawKind::Rawtext);
                        }
                    }
                }
            }
            Token::CharacterTokens(value) => tree.text(&value),
            Token::NullCharacterToken => tree.text("\0"),
            Token::CommentToken(value) => {
                tree.push(
                    self.preserved
                        .get(value.as_ref())
                        .cloned()
                        .unwrap_or_else(|| Kind::Comment(value.to_string())),
                );
            }
            Token::DoctypeToken(value) => {
                let mut text = value.name.map(|name| name.to_string()).unwrap_or_default();
                if let Some(public) = value.public_id {
                    text.push_str(&format!(" PUBLIC \"{public}\""));
                }
                if let Some(system) = value.system_id {
                    text.push_str(&format!(" \"{system}\""));
                }
                tree.push(Kind::Doctype(text));
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}
fn data_entities(source: &str, output: &mut String) {
    static ENTITY: OnceLock<Regex> = OnceLock::new();
    let pattern = ENTITY.get_or_init(|| Regex::new(r"&([a-zA-Z][a-zA-Z0-9.\-]*);?").unwrap());
    let mut previous = 0;
    for capture in pattern.captures_iter(source) {
        let whole = capture.get(0).unwrap();
        output.push_str(&source[previous..whole.start()]);
        let name = capture.get(1).unwrap().as_str();
        if let Some((first, second)) =
            html5ever::data::NAMED_ENTITIES.get(format!("{name};").as_str())
        {
            output.push_str(&format!("&#{first};"));
            if *second != 0 {
                output.push_str(&format!("&#{second};"));
            }
        } else {
            output.push_str("&#38;");
            output.push_str(name);
        }
        previous = whole.end();
    }
    output.push_str(&source[previous..]);
}
fn normalize_source(source: &str) -> (String, HashMap<String, Kind>) {
    let mut rewritten = String::with_capacity(source.len());
    let mut preserved = HashMap::new();
    let mut position = 0;
    let mut prefix = "latex3811-preserved-".to_owned();
    while source.contains(&prefix) {
        prefix.push('-');
    }
    while position < source.len() {
        let rest = &source[position..];
        if !rest.starts_with('<') {
            let end = rest.find('<').unwrap_or(rest.len());
            data_entities(&rest[..end], &mut rewritten);
            position += end;
            continue;
        }
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map(|end| end + 3).unwrap_or(rest.len());
            rewritten.push_str(&rest[..end]);
            position += end;
            continue;
        }
        let mut quoted = None;
        let mut end = None;
        for (offset, character) in rest.char_indices().skip(1) {
            if let Some(quote) = quoted {
                if character == quote {
                    quoted = None;
                }
            } else if matches!(character, '\'' | '"') {
                quoted = Some(character);
            } else if character == '>' {
                end = Some(offset + 1);
                break;
            }
        }
        let Some(end) = end else {
            data_entities(rest, &mut rewritten);
            break;
        };
        let tag = &rest[..end];
        let lower = tag.to_ascii_lowercase();
        let special = if lower.starts_with("<?") {
            Some(Kind::ProcessingInstruction(tag[2..tag.len() - 1].into()))
        } else if lower.starts_with("<!doctype") {
            Some(Kind::Doctype(tag[9..tag.len() - 1].trim().into()))
        } else {
            None
        };
        if let Some(special) = special {
            let marker = format!("{prefix}{}", preserved.len());
            preserved.insert(marker.clone(), special);
            rewritten.push_str(&format!("<!--{marker}-->"));
        } else {
            rewritten.push_str(tag);
        }
        position += end;
        let raw_name = if lower.starts_with("<script")
            && lower[7..]
                .starts_with(|character: char| character.is_ascii_whitespace() || character == '>')
        {
            Some("script")
        } else if lower.starts_with("<style")
            && lower[6..]
                .starts_with(|character: char| character.is_ascii_whitespace() || character == '>')
        {
            Some("style")
        } else {
            None
        };
        if let Some(name) = raw_name {
            let remaining = &source[position..];
            let closing = format!("</{name}");
            let end = remaining
                .to_ascii_lowercase()
                .find(&closing)
                .unwrap_or(remaining.len());
            rewritten.push_str(&remaining[..end]);
            position += end;
        }
    }
    (rewritten, preserved)
}
fn parse(source: &str) -> Result<Tree, LatexError> {
    let (source, preserved) = normalize_source(source);
    let tokenizer = Tokenizer::new(
        Sink {
            tree: RefCell::new(Tree::new()),
            preserved,
        },
        TokenizerOpts::default(),
    );
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(source));
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    let tree = tokenizer.sink.tree.into_inner();
    if tree.error {
        return Err(LatexError::new(
            "InputLimitError",
            "formula markup exceeds node or nesting safety budget",
        ));
    }
    Ok(tree)
}
fn escape(source: &str, attribute: bool, output: &mut String) {
    for character in source.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' if attribute => output.push_str("&quot;"),
            _ => output.push(character),
        }
    }
}
fn pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\]|\$([^$\n]+?)\$|\\\(([\s\S]+?)\\\)")
            .unwrap()
    })
}
fn render_text(text: &str, output: &mut FormulaRender) -> Result<bool, LatexError> {
    let mut previous = 0;
    let mut changed = false;
    for capture in pattern().captures_iter(text) {
        changed = true;
        let full = capture.get(0).unwrap();
        escape(&text[previous..full.start()], false, &mut output.html);
        let formula = (1..=4)
            .find_map(|index| capture.get(index))
            .unwrap()
            .as_str();
        output.sources.push(formula.into());
        let display = if capture.get(1).is_some() || capture.get(2).is_some() {
            "block"
        } else {
            "inline"
        };
        match convert(formula, display) {
            Ok(mathml) => {
                let math = parse(&mathml)?;
                render_node(&math, 0, false, false, output)?;
            }
            Err(failure) if failure.kind == "InputLimitError" => return Err(failure),
            Err(_) => {
                escape(full.as_str(), false, &mut output.html);
                output.warnings.push(format!(
                    "公式未能自动转换，请人工校对：{}",
                    formula.chars().take(120).collect::<String>()
                ));
            }
        }
        previous = full.end();
    }
    if changed {
        escape(&text[previous..], false, &mut output.html);
    }
    Ok(changed)
}
fn render_node(
    tree: &Tree,
    identity: usize,
    eligible: bool,
    preserve: bool,
    output: &mut FormulaRender,
) -> Result<(), LatexError> {
    let node = &tree.nodes[identity];
    match &node.kind {
        Kind::Root => {
            for child in &node.children {
                render_node(tree, *child, eligible, preserve, output)?;
            }
        }
        Kind::Element(name, attributes) => {
            output.html.push('<');
            output.html.push_str(name);
            let mut attributes = attributes.clone();
            attributes.sort_by(|left, right| left.0.cmp(&right.0));
            for (key, value) in attributes {
                output.html.push(' ');
                output.html.push_str(&key);
                output.html.push_str("=\"");
                let value = if key == "class" {
                    value.split_whitespace().collect::<Vec<_>>().join(" ")
                } else {
                    value
                };
                escape(&value, true, &mut output.html);
                output.html.push('"');
            }
            if VOID.contains(&name.as_str()) {
                output.html.push_str("/>");
                return Ok(());
            }
            output.html.push('>');
            let eligible =
                eligible && !["math", "script", "style", "annotation"].contains(&name.as_str());
            let preserve =
                preserve || ["pre", "textarea", "script", "style"].contains(&name.as_str());
            if ["script", "style"].contains(&name.as_str()) {
                for child in &node.children {
                    if let Kind::Text(value) = &tree.nodes[*child].kind {
                        output.html.push_str(value);
                    } else {
                        render_node(tree, *child, false, true, output)?;
                    }
                }
            } else {
                for child in &node.children {
                    render_node(tree, *child, eligible, preserve, output)?;
                }
            }
            output.html.push_str("</");
            output.html.push_str(name);
            output.html.push('>');
        }
        Kind::Text(value) => {
            if !(eligible && render_text(value, output)?) {
                if !preserve
                    && !value.is_empty()
                    && value.chars().all(|character| {
                        character.is_whitespace() || matches!(character, '\u{1c}'..='\u{1f}')
                    })
                {
                    output
                        .html
                        .push(if value.contains('\n') { '\n' } else { ' ' });
                } else {
                    escape(value, false, &mut output.html);
                }
            }
        }
        Kind::Comment(value) => {
            if !(eligible && render_text(value, output)?) {
                output.html.push_str("<!--");
                output.html.push_str(value);
                output.html.push_str("-->");
            }
        }
        Kind::Doctype(value) => {
            output.html.push_str("<!DOCTYPE ");
            output.html.push_str(value);
            output.html.push_str(">\n");
        }
        Kind::ProcessingInstruction(value) => {
            output.html.push_str("<?");
            output.html.push_str(value);
            output.html.push('>');
        }
    }
    Ok(())
}

pub fn render_formulas(markup: &str) -> Result<FormulaRender, LatexError> {
    if markup.len() > 16 * 1024 * 1024 {
        return Err(LatexError::new(
            "InputLimitError",
            "formula markup exceeds safety budget",
        ));
    }
    super::on_worker(|| {
        let tree = parse(markup)?;
        let mut result = FormulaRender::default();
        render_node(&tree, 0, true, false, &mut result)?;
        Ok(result)
    })
}
