//! Complete command/AST walker port of latex2mathml 3.81.1 walker.py (MIT).
//! See vendor/LICENSE.latex2mathml-MIT and PORTING.md.
use super::{LatexError, error};
use super::{commands as c, symbols::convert_symbol, tokenizer::tokenize_stream};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

pub const MULTIPRIMES: &str = "multiprimes";
pub const MAX_MACRO_DEPTH: usize = 100;
pub type Macros = HashMap<String, (Vec<String>, usize)>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub token: String,
    pub children: Option<Vec<Node>>,
    pub delimiter: Option<String>,
    pub alignment: Option<String>,
    pub text: Option<String>,
    pub attributes: Option<Vec<(String, String)>>,
    pub modifier: Option<String>,
}

impl Node {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            ..Self::default()
        }
    }
    pub fn with_children(token: impl Into<String>, children: Vec<Node>) -> Self {
        Self {
            token: token.into(),
            children: Some(children),
            ..Self::default()
        }
    }
}

fn attrs(values: &[(&str, String)]) -> Option<Vec<(String, String)>> {
    Some(
        values
            .iter()
            .map(|(key, value)| ((*key).into(), value.clone()))
            .collect(),
    )
}
fn index_error() -> LatexError {
    LatexError::new("IndexError", "tuple index out of range")
}
fn first(nodes: Vec<Node>) -> Result<Node, LatexError> {
    nodes.into_iter().next().ok_or_else(index_error)
}
fn unwrap_token(node: &Node) -> Result<String, LatexError> {
    if node.token == c::BRACES
        && let Some(children) = &node.children
    {
        return Ok(children.first().ok_or_else(index_error)?.token.clone());
    }
    Ok(node.token.clone())
}
fn get_style(node: &Node) -> Result<&'static str, LatexError> {
    match unwrap_token(node)?.as_str() {
        "0" => Ok(c::DISPLAYSTYLE),
        "1" => Ok(c::TEXTSTYLE),
        "2" => Ok(c::SCRIPTSTYLE),
        "3" => Ok(c::SCRIPTSCRIPTSTYLE),
        _ => Err(error("InvalidStyleForGenfracError")),
    }
}
fn unpack(nodes: Vec<Node>, count: usize) -> Result<Vec<Node>, LatexError> {
    if nodes.len() != count {
        return Err(LatexError::new(
            "ValueError",
            format!(
                "not enough values to unpack (expected {count}, got {})",
                nodes.len()
            ),
        ));
    }
    Ok(nodes)
}
fn make_subsup(node: &Node) -> Result<(String, Vec<Node>), LatexError> {
    if node.token != c::BRACES {
        return Err(error("MissingSuperScriptOrSubscriptError"));
    }
    if let Some(children) = &node.children
        && let Some(first) = children.first()
        && let Some(grandchildren) = &first.children
        && (2..=3).contains(&grandchildren.len())
        && [c::SUBSUP, c::SUBSCRIPT, c::SUPERSCRIPT].contains(&first.token.as_str())
    {
        return Ok((first.token.clone(), grandchildren[1..].to_vec()));
    }
    Ok((String::new(), Vec::new()))
}

struct Parser<'a> {
    tokens: VecDeque<String>,
    pending_error: Option<LatexError>,
    macros: &'a mut Macros,
    nesting: usize,
    steps: usize,
}

impl Parser<'_> {
    fn pop(&mut self) -> Result<Option<String>, LatexError> {
        if let Some(token) = self.tokens.pop_front() {
            Ok(Some(token))
        } else if let Some(error) = self.pending_error.take() {
            Err(error)
        } else {
            Ok(None)
        }
    }
    fn next(&mut self) -> Result<String, LatexError> {
        self.pop()?.ok_or_else(|| error("StopIteration"))
    }
    fn one(&mut self, terminator: Option<&str>) -> Result<Node, LatexError> {
        first(self.walk(terminator, 1, false, 0)?)
    }
    fn walk(
        &mut self,
        terminator: Option<&str>,
        limit: usize,
        block: bool,
        depth: usize,
    ) -> Result<Vec<Node>, LatexError> {
        self.nesting += 1;
        if self.nesting > 512 {
            return Err(LatexError::new(
                "InputLimitError",
                "formula nesting exceeds safety budget",
            ));
        }
        let result = self.walk_inner(terminator, limit, block, depth);
        self.nesting -= 1;
        result
    }
    fn walk_inner(
        &mut self,
        terminator: Option<&str>,
        limit: usize,
        block: bool,
        depth: usize,
    ) -> Result<Vec<Node>, LatexError> {
        let mut group: Vec<Node> = Vec::new();
        let mut available = false;
        while let Some(token) = self.pop()? {
            available = true;
            self.steps += 1;
            if self.steps > 200_000 {
                return Err(LatexError::new(
                    "InputLimitError",
                    "formula token budget exceeded",
                ));
            }
            let command = token.as_str();
            let mut node;
            if Some(command) == terminator {
                node = Node::new(token.clone());
                if terminator == Some(c::RIGHT) {
                    node.delimiter = Some(self.next()?);
                }
                group.push(node);
                break;
            } else if command == c::RIGHT || (command == c::MIDDLE && terminator != Some(c::RIGHT))
            {
                return Err(error("ExtraLeftOrMissingRightError"));
            } else if command == c::LEFT {
                let delimiter = self.next()?;
                let children = self.walk(Some(c::RIGHT), 0, false, 0)?;
                if children.last().is_none_or(|child| child.token != c::RIGHT) {
                    return Err(error("ExtraLeftOrMissingRightError"));
                }
                node = Node::with_children(token.clone(), children);
                node.delimiter = Some(delimiter);
            } else if command == c::OPENING_BRACE {
                let mut children = self.walk(Some(c::CLOSING_BRACE), 0, false, 0)?;
                if children
                    .last()
                    .is_some_and(|child| child.token == c::CLOSING_BRACE)
                {
                    children.pop();
                }
                node = Node::with_children(c::BRACES, children);
            } else if [c::SUBSCRIPT, c::SUPERSCRIPT].contains(&command) {
                let mut previous = group.pop().unwrap_or_default();
                if command == c::SUBSCRIPT && previous.token == c::SUBSCRIPT {
                    return Err(error("DoubleSubscriptsError"));
                }
                if command == c::SUPERSCRIPT
                    && previous.token == c::SUPERSCRIPT
                    && previous.children.as_ref().is_some_and(|children| {
                        children.len() >= 2 && children[1].token != c::PRIME
                    })
                {
                    return Err(error("DoubleSuperscriptsError"));
                }
                let mut modifier = None;
                if [c::LIMITS, c::NOLIMITS].contains(&previous.token.as_str()) {
                    modifier = Some(previous.token.clone());
                    previous = group
                        .pop()
                        .ok_or_else(|| error("LimitsMustFollowMathOperatorError"))?;
                    if !previous.token.starts_with('\\') {
                        return Err(error("LimitsMustFollowMathOperatorError"));
                    }
                } else if block && [c::SUMMATION, c::PRODUCT].contains(&previous.token.as_str()) {
                    modifier = Some(c::LIMITS.into());
                }
                let previous_children = previous.children.clone();
                if command == c::SUBSCRIPT
                    && previous.token == c::SUPERSCRIPT
                    && previous_children.is_some()
                {
                    let old = previous_children.unwrap();
                    let mut children = vec![old.first().ok_or_else(index_error)?.clone()];
                    children.extend(self.walk(terminator, 1, false, 0)?);
                    children.push(old.get(1).ok_or_else(index_error)?.clone());
                    node = Node::with_children(c::SUBSUP, children);
                    node.modifier = previous.modifier;
                } else if command == c::SUPERSCRIPT
                    && previous.token == c::SUBSCRIPT
                    && previous_children.is_some()
                {
                    let mut children = previous_children.unwrap();
                    children.extend(self.walk(terminator, 1, false, 0)?);
                    node = Node::with_children(c::SUBSUP, children);
                    node.modifier = previous.modifier;
                } else if command == c::SUPERSCRIPT
                    && previous.token == c::SUPERSCRIPT
                    && previous_children.as_ref().is_some_and(|children| {
                        children.get(1).is_some_and(|child| child.token == c::PRIME)
                    })
                {
                    let old = previous_children.unwrap();
                    let mut superscript = vec![old[1].clone()];
                    superscript.extend(self.walk(terminator, 1, false, 0)?);
                    node = Node::with_children(
                        c::SUPERSCRIPT,
                        vec![old[0].clone(), Node::with_children(c::BRACES, superscript)],
                    );
                    node.modifier = previous.modifier;
                } else {
                    let children = self.walk(terminator, 1, false, 0).map_err(|failure| {
                        if failure.kind == "NoAvailableTokensError" {
                            error("MissingSuperScriptOrSubscriptError")
                        } else {
                            failure
                        }
                    })?;
                    if [c::OVERBRACE, c::UNDERBRACE].contains(&previous.token.as_str()) {
                        modifier = Some(previous.token.clone());
                    }
                    let mut combined = vec![previous];
                    combined.extend(children);
                    node = Node::with_children(token.clone(), combined);
                    node.modifier = modifier;
                }
            } else if command == c::APOSTROPHE {
                let previous = group.pop().unwrap_or_default();
                let children = previous.children.as_deref().unwrap_or(&[]);
                let super_children = previous.token == c::SUPERSCRIPT && children.len() >= 2;
                let prime = if super_children {
                    Some(&children[1])
                } else {
                    None
                };
                let is_prime = prime.is_some_and(|prime| {
                    c::prime_upgrade().contains_key(prime.token.as_str())
                        || [c::QPRIME, MULTIPRIMES].contains(&prime.token.as_str())
                });
                if super_children && !is_prime {
                    return Err(error("DoubleSuperscriptsError"));
                }
                if is_prime {
                    let prime = prime.unwrap();
                    let new_prime = if let Some(next) = c::prime_upgrade().get(prime.token.as_str())
                    {
                        Node::new(*next)
                    } else {
                        let mut next = Node::new(MULTIPRIMES);
                        next.text = Some(if prime.token == c::QPRIME {
                            "5".into()
                        } else {
                            (prime
                                .text
                                .as_deref()
                                .unwrap_or("0")
                                .parse::<usize>()
                                .unwrap_or(0)
                                + 1)
                            .to_string()
                        });
                        next
                    };
                    node =
                        Node::with_children(c::SUPERSCRIPT, vec![children[0].clone(), new_prime]);
                } else if previous.token == c::SUBSCRIPT && previous.children.is_some() {
                    let mut combined = children.to_vec();
                    combined.push(Node::new(c::PRIME));
                    node = Node::with_children(c::SUBSUP, combined);
                    node.modifier = previous.modifier;
                } else {
                    node = Node::with_children(c::SUPERSCRIPT, vec![previous, Node::new(c::PRIME)]);
                }
            } else if c::COMMANDS_WITH_TWO_PARAMETERS.contains(&command) {
                let mut children = self.walk(terminator, 2, false, 0)?;
                if [c::OVERSET, c::STACKREL, c::UNDERSET].contains(&command) {
                    children.reverse();
                }
                node = Node::with_children(token.clone(), children);
            } else if c::COMMANDS_WITH_ONE_PARAMETER.contains(&command)
                || (command.starts_with(c::MATH) && !c::MATH_NON_FONT_COMMANDS.contains(&command))
            {
                node = Node::with_children(token.clone(), self.walk(terminator, 1, false, 0)?);
            } else if command == c::NOT {
                match self.one(terminator) {
                    Ok(next) => {
                        if next.token.starts_with('\\') {
                            let negated = format!("\\n{}", &next.token[1..]);
                            if convert_symbol(&negated).is_some() {
                                group.push(Node::new(negated));
                                continue;
                            }
                        }
                        group.push(Node::new(token.clone()));
                        group.push(next);
                        continue;
                    }
                    Err(failure) if failure.kind == "NoAvailableTokensError" => {
                        node = Node::new(token.clone())
                    }
                    Err(failure) => return Err(failure),
                }
            } else if c::extensible_arrows().contains_key(command) {
                let mut children = self.walk(terminator, 1, false, 0)?;
                if children.first().ok_or_else(index_error)?.token == c::OPENING_BRACKET {
                    let mut lower = self.walk(Some(c::CLOSING_BRACKET), 0, false, 0)?;
                    lower.pop();
                    children = vec![Node::with_children(c::BRACES, lower)];
                    children.extend(self.walk(terminator, 1, false, 0)?);
                }
                node = Node::with_children(token.clone(), children);
            } else if [c::HSKIP, c::HSPACE, c::KERN, c::MKERN, c::MSKIP, c::MSPACE]
                .contains(&command)
            {
                let child = self.one(terminator)?;
                node = Node::new(token.clone());
                node.attributes = attrs(&[("width", unwrap_token(&child)?)]);
            } else if [c::RAISE, c::LOWER, c::MOVELEFT, c::MOVERIGHT].contains(&command) {
                let dimensions = self.walk(terminator, 1, false, 0)?;
                let dim = dimensions
                    .first()
                    .map(unwrap_token)
                    .transpose()?
                    .unwrap_or_else(|| "0".into());
                node = Node::with_children(token.clone(), self.walk(terminator, 1, false, 0)?);
                node.attributes = match command {
                    c::RAISE => attrs(&[
                        ("voffset", dim.clone()),
                        ("height", format!("+{dim}")),
                        ("depth", format!("-{dim}")),
                    ]),
                    c::LOWER => attrs(&[
                        ("voffset", format!("-{dim}")),
                        ("height", format!("-{dim}")),
                        ("depth", format!("+{dim}")),
                    ]),
                    c::MOVELEFT => attrs(&[("lspace", format!("-{dim}"))]),
                    _ => attrs(&[("lspace", dim)]),
                };
            } else if command == c::RULE {
                let width = unwrap_token(&self.one(terminator)?)?;
                let height = unwrap_token(&self.one(terminator)?)?;
                node = Node::new(token.clone());
                node.attributes = attrs(&[("width", width), ("height", height)]);
            } else if command == c::SMASH {
                let mut children = self.walk(terminator, 1, false, 0)?;
                let mut attributes = attrs(&[("height", "0px".into()), ("depth", "0px".into())]);
                if children.first().ok_or_else(index_error)?.token == c::OPENING_BRACKET {
                    let mut options = self.walk(Some(c::CLOSING_BRACKET), 0, false, 0)?;
                    options.pop();
                    match options.first().map(|node| node.token.as_str()) {
                        Some("b") => attributes = attrs(&[("depth", "0px".into())]),
                        Some("t") => attributes = attrs(&[("height", "0px".into())]),
                        _ => {}
                    }
                    children = self.walk(terminator, 1, false, 0)?;
                }
                node = Node::with_children(token.clone(), children);
                node.attributes = attributes;
            } else if command == c::TEXTCOLOR {
                let color = self.next()?;
                node = Node::with_children(c::COLOR, self.walk(terminator, 1, false, 0)?);
                node.attributes = attrs(&[("mathcolor", color)]);
            } else if [c::COLORBOX, c::FCOLORBOX].contains(&command) {
                let mut arguments = Vec::new();
                for _ in 0..if command == c::FCOLORBOX { 3 } else { 2 } {
                    let arg = self.one(terminator)?;
                    arguments.push(
                        arg.children
                            .map(|children| {
                                children
                                    .iter()
                                    .map(|node| node.token.as_str())
                                    .collect::<String>()
                            })
                            .unwrap_or_default(),
                    );
                }
                node = Node::new(token.clone());
                node.text = arguments.last().cloned();
                node.attributes = if command == c::FCOLORBOX {
                    attrs(&[
                        ("mathbackground", arguments[1].clone()),
                        ("border-color", arguments[0].clone()),
                    ])
                } else {
                    attrs(&[("mathbackground", arguments[0].clone())])
                };
            } else if command == c::COLOR {
                let color = self.next()?;
                let mut children = self.walk(terminator, 0, false, 0)?;
                let sibling = if children
                    .last()
                    .is_some_and(|child| Some(child.token.as_str()) == terminator)
                {
                    children.pop()
                } else {
                    None
                };
                node = Node::with_children(token.clone(), children);
                node.attributes = attrs(&[("mathcolor", color)]);
                group.push(node);
                if let Some(sibling) = sibling {
                    group.push(sibling);
                }
                break;
            } else if [c::LEFTROOT, c::UPROOT].contains(&command) {
                self.walk(terminator, 1, false, 0)?;
                continue;
            } else if command == c::MATHCHOICE {
                let choices = self.walk(terminator, 4, false, 0)?;
                let choice = choices
                    .get(if block { 0 } else { 1 })
                    .ok_or_else(index_error)?
                    .clone();
                if choice
                    .children
                    .as_ref()
                    .is_some_and(|children| !children.is_empty())
                {
                    group.extend(choice.children.unwrap());
                } else {
                    group.push(choice);
                }
                continue;
            } else if [c::CLASS, c::STYLE].contains(&command) {
                let attribute = self.next()?;
                node = self.one(terminator)?;
                node.attributes = attrs(&[(
                    if command == c::CLASS {
                        "class"
                    } else {
                        "style"
                    },
                    attribute,
                )]);
            } else if c::big().contains_key(command)
                || c::big_open_close().contains_key(command)
                || [
                    c::CLAP,
                    c::EMPH,
                    c::FBOX,
                    c::HBOX,
                    c::LLAP,
                    c::MBOX,
                    c::MIDDLE,
                    c::RLAP,
                    c::TAG,
                    c::TAGSTAR,
                    c::TEXT,
                    c::TEXTBF,
                    c::TEXTIT,
                    c::TEXTMD,
                    c::TEXTNORMAL,
                    c::TEXTRM,
                    c::TEXTSF,
                    c::TEXTTT,
                    c::TEXTUP,
                    c::VERB,
                ]
                .contains(&command)
            {
                node = Node::new(token.clone());
                node.text = Some(self.next()?);
            } else if command == c::HREF {
                let href = self.next()?;
                node = Node::with_children(token.clone(), self.walk(terminator, 1, false, 0)?);
                node.attributes = attrs(&[("href", href)]);
            } else if [
                c::ABOVE,
                c::ATOP,
                c::ABOVEWITHDELIMS,
                c::ATOPWITHDELIMS,
                c::BRACE,
                c::BRACK,
                c::CHOOSE,
                c::OVER,
            ]
            .contains(&command)
            {
                let mut attributes = None;
                let mut delimiter = None;
                if [c::ABOVEWITHDELIMS, c::ATOPWITHDELIMS].contains(&command) {
                    delimiter = Some(format!(
                        "{}{}",
                        self.next()?.trim_start_matches('\\'),
                        self.next()?.trim_start_matches('\\')
                    ));
                    if command == c::ATOPWITHDELIMS {
                        attributes = attrs(&[("linethickness", "0".into())]);
                    }
                } else if command == c::BRACE {
                    delimiter = Some("{}".into());
                } else if command == c::BRACK {
                    delimiter = Some("[]".into());
                } else if command == c::CHOOSE {
                    delimiter = Some("()".into());
                }
                if [c::ABOVE, c::ABOVEWITHDELIMS].contains(&command) {
                    let dimension = self.one(terminator)?;
                    attributes = attrs(&[("linethickness", unwrap_token(&dimension)?)]);
                } else if [c::ATOP, c::BRACE, c::BRACK, c::CHOOSE].contains(&command) {
                    attributes = attrs(&[("linethickness", "0".into())]);
                }
                let mut denominator = self.walk(terminator, 0, false, 0)?;
                let sibling = if denominator
                    .last()
                    .is_some_and(|child| Some(child.token.as_str()) == terminator)
                {
                    denominator.pop()
                } else {
                    None
                };
                if denominator.is_empty() {
                    if [c::BRACE, c::BRACK].contains(&command) {
                        denominator.push(Node::with_children(c::BRACES, Vec::new()));
                    } else {
                        return Err(error("DenominatorNotFoundError"));
                    }
                }
                if group.is_empty() {
                    if [c::BRACE, c::BRACK].contains(&command) {
                        group.push(Node::with_children(c::BRACES, Vec::new()));
                    } else {
                        return Err(error("NumeratorNotFoundError"));
                    }
                }
                if denominator.len() > 1 {
                    denominator = vec![Node::with_children(c::BRACES, denominator)];
                }
                let mut children = if group.len() == 1 {
                    group
                } else {
                    vec![Node::with_children(c::BRACES, group)]
                };
                children.extend(denominator);
                node = Node::with_children(c::FRAC, children);
                node.attributes = attributes;
                node.delimiter = delimiter;
                group = vec![node];
                if let Some(sibling) = sibling {
                    group.push(sibling);
                }
                break;
            } else if command == c::SQRT {
                let mut roots = Vec::new();
                let mut next = self.one(None)?;
                if next.token == c::OPENING_BRACKET {
                    roots = self.walk(Some(c::CLOSING_BRACKET), 0, false, 0)?;
                    roots.pop();
                    next = self.one(None)?;
                    if roots.len() > 1 {
                        roots = vec![Node::with_children(c::BRACES, roots)];
                    }
                }
                let mut children = vec![next];
                let root_token = if roots.is_empty() { c::SQRT } else { c::ROOT };
                children.extend(roots);
                node = Node::with_children(root_token, children);
            } else if command == c::ROOT {
                let mut roots = self.walk(Some(r"\of"), 0, false, 0)?;
                roots.pop();
                let next = self.one(None)?;
                if roots.len() > 1 {
                    roots = vec![Node::with_children(c::BRACES, roots)];
                }
                if roots.is_empty() {
                    roots.push(Node::with_children(c::BRACES, Vec::new()));
                }
                let mut children = vec![next];
                children.extend(roots);
                node = Node::with_children(token.clone(), children);
            } else if c::MATRICES.contains(&command) {
                let mut children = self.walk(terminator, 0, false, 0)?;
                let sibling = if children
                    .last()
                    .is_some_and(|child| Some(child.token.as_str()) == terminator)
                {
                    children.pop()
                } else {
                    None
                };
                if children.len() == 1
                    && children[0].token == c::BRACES
                    && children[0]
                        .children
                        .as_ref()
                        .is_some_and(|children| !children.is_empty())
                {
                    children = children[0].children.take().unwrap();
                }
                node = Node::with_children(token.clone(), children);
                node.alignment = Some(String::new());
                if let Some(sibling) = sibling {
                    group.extend([node, sibling]);
                    break;
                }
            } else if command == c::GENFRAC {
                let delimiter = format!(
                    "{}{}",
                    self.next()?.trim_start_matches('\\'),
                    self.next()?.trim_start_matches('\\')
                );
                let arguments = unpack(self.walk(terminator, 2, false, 0)?, 2)?;
                let dimension = unwrap_token(&arguments[0])?;
                let style = get_style(&arguments[1])?;
                node = Node::with_children(token.clone(), self.walk(terminator, 2, false, 0)?);
                node.delimiter = Some(delimiter);
                node.attributes = attrs(&[("linethickness", dimension)]);
                group.extend([Node::new(style), node]);
                break;
            } else if command == c::SIDESET {
                let arguments = unpack(self.walk(terminator, 3, false, 0)?, 3)?;
                let (left_token, left_children) = make_subsup(&arguments[0])?;
                let (right_token, right_children) = make_subsup(&arguments[1])?;
                let operator = &arguments[2];
                let mut op = Node::new(operator.token.clone());
                op.children = operator.children.clone();
                op.attributes = attrs(&[("movablelimits", "false".into())]);
                let mut left = vec![Node::with_children(c::VPHANTOM, vec![op.clone()])];
                left.extend(left_children);
                let mut right = vec![op];
                right.extend(right_children);
                node = Node::with_children(
                    token.clone(),
                    vec![
                        Node::with_children(left_token, left),
                        Node::with_children(right_token, right),
                    ],
                );
            } else if command == c::SKEW {
                let arguments = unpack(self.walk(terminator, 2, false, 0)?, 2)?;
                let width_node = &arguments[0];
                let mut width = width_node.token.clone();
                if width == c::BRACES {
                    width = width_node
                        .children
                        .as_ref()
                        .and_then(|children| children.first())
                        .ok_or_else(|| error("InvalidWidthError"))?
                        .token
                        .clone();
                }
                if width.is_empty() || !width.chars().all(super::unicode::is_digit) {
                    return Err(error("InvalidWidthError"));
                }
                let (_, digits) = super::integer_digits(&width)?;
                let number = digits.parse::<f64>().unwrap_or(f64::INFINITY);
                if !number.is_finite() {
                    return Err(LatexError::new(
                        "OverflowError",
                        "int too large to convert to float",
                    ));
                }
                node = Node::with_children(token.clone(), vec![arguments[1].clone()]);
                node.attributes = attrs(&[("width", format!("{:.3}em", 0.0555 * number))]);
            } else if command.starts_with(c::BEGIN) {
                node = self.environment(command, block)?;
            } else if command == c::NEWCOMMAND {
                self.newcommand()?;
                continue;
            } else if command == c::DEF {
                self.definition()?;
                continue;
            } else if command == c::DECLAREMATHOPERATOR {
                let name = self.brace_arg()?.concat();
                let text = self.brace_arg()?.concat();
                self.macros
                    .insert(name, (vec![format!("\\operatorname{{{text}}}")], 0));
                continue;
            } else if command == c::NEWENVIRONMENT {
                self.newenvironment()?;
                continue;
            } else if self.macros.contains_key(command) {
                if depth >= MAX_MACRO_DEPTH {
                    return Err(LatexError::new(
                        "RecursionError",
                        format!("Maximum macro expansion depth ({MAX_MACRO_DEPTH}) exceeded"),
                    ));
                }
                let (body, nargs) = self.macros[command].clone();
                let mut arguments = Vec::new();
                for _ in 0..nargs {
                    arguments.push(self.brace_arg()?);
                }
                let expanded = substitute(&body, &arguments)?;
                if expanded.is_empty() {
                    continue;
                }
                if self.tokens.len().saturating_add(expanded.len()) > 200_000 {
                    return Err(LatexError::new(
                        "InputLimitError",
                        "formula macro token queue exceeds safety budget",
                    ));
                }
                for expanded in expanded.into_iter().rev() {
                    self.tokens.push_front(expanded);
                }
                let remaining_limit = if limit != 0 {
                    limit.saturating_sub(group.len())
                } else {
                    0
                };
                group.extend(self.walk(terminator, remaining_limit, block, depth + 1)?);
                break;
            } else {
                node = Node::new(token.clone());
            }
            group.push(node);
            if limit != 0 && group.len() >= limit {
                break;
            }
        }
        if !available {
            return Err(error("NoAvailableTokensError"));
        }
        Ok(group)
    }
    fn read_brace(&mut self) -> Result<Vec<String>, LatexError> {
        let mut depth = 1;
        let mut content = Vec::new();
        while let Some(token) = self.pop()? {
            if token == "{" {
                depth += 1;
            } else if token == "}" {
                depth -= 1;
                if depth == 0 {
                    return Ok(content);
                }
            }
            content.push(token);
        }
        Ok(content)
    }
    fn brace_arg(&mut self) -> Result<Vec<String>, LatexError> {
        let token = self.next()?;
        if token == "{" {
            self.read_brace()
        } else {
            Ok(vec![token])
        }
    }
    fn optional_int(&mut self) -> Result<(usize, String), LatexError> {
        let peek = self.next()?;
        if peek != "[" {
            return Ok((0, peek));
        }
        let mut digits = String::new();
        while let Some(token) = self.pop()? {
            if token == "]" {
                break;
            }
            digits.push_str(&token);
        }
        let (negative, digits) = super::integer_digits(&digits)?;
        let value = if negative {
            0
        } else {
            digits.parse::<usize>().unwrap_or(usize::MAX)
        };
        Ok((value, self.next()?))
    }
    fn newcommand(&mut self) -> Result<(), LatexError> {
        let name = self.brace_arg()?.concat();
        let (nargs, mut peek) = self.optional_int()?;
        if peek == "[" {
            while let Some(token) = self.pop()? {
                if token == "]" {
                    break;
                }
            }
            peek = self.next()?;
        }
        let body = if peek == "{" {
            self.read_brace()?
        } else {
            vec![peek]
        };
        self.macros.insert(name, (body, nargs));
        Ok(())
    }
    fn newenvironment(&mut self) -> Result<(), LatexError> {
        let name = self.brace_arg()?.concat();
        let (nargs, peek) = self.optional_int()?;
        let begin = if peek == "{" {
            self.read_brace()?
        } else {
            vec![peek]
        };
        let end = self.brace_arg()?;
        self.macros
            .insert(format!("\\begin{{{name}}}"), (begin, nargs));
        self.macros.insert(format!("\\end{{{name}}}"), (end, 0));
        Ok(())
    }
    fn definition(&mut self) -> Result<(), LatexError> {
        let name = self.next()?;
        let mut nargs = 0;
        while let Some(token) = self.pop()? {
            if token == "#" {
                let parameter = self.pop()?.unwrap_or_default();
                if let Some(value) = super::integer_parameter(&parameter)? {
                    nargs = nargs.max(value);
                }
            } else if token == "{" {
                break;
            }
        }
        let body = self.read_brace()?;
        self.macros.insert(name, (body, nargs));
        Ok(())
    }
    fn environment(&mut self, token: &str, block: bool) -> Result<Node, LatexError> {
        let start = token
            .find('{')
            .ok_or_else(|| LatexError::new("ValueError", "substring not found"))?
            + 1;
        let environment = &token[start..token.len() - 1];
        let begin = format!("\\begin{{{environment}}}");
        let end = format!("\\end{{{environment}}}");
        if let Some((body, nargs)) = self.macros.get(&begin).cloned() {
            let end_body = self
                .macros
                .get(&end)
                .map(|item| item.0.clone())
                .unwrap_or_default();
            let mut arguments = Vec::new();
            for _ in 0..nargs {
                arguments.push(self.brace_arg()?);
            }
            let mut raw = Vec::new();
            let mut found = false;
            while let Some(token) = self.pop()? {
                if token == end {
                    found = true;
                    break;
                }
                raw.push(token);
            }
            if !found {
                return Err(error("MissingEndError"));
            }
            let mut expanded = substitute(&body, &arguments)?;
            expanded.extend(raw);
            expanded.extend(substitute(&end_body, &arguments)?);
            if expanded.len() > 200_000 {
                return Err(LatexError::new(
                    "InputLimitError",
                    "formula environment token queue exceeds safety budget",
                ));
            }
            let mut parser = Parser {
                tokens: expanded.into(),
                pending_error: None,
                macros: self.macros,
                nesting: self.nesting,
                steps: self.steps,
            };
            let mut result = parser.walk(None, 0, block, 0)?;
            return Ok(if result.len() == 1 {
                result.remove(0)
            } else {
                Node::with_children(c::BRACES, result)
            });
        }
        let mut children = self.walk(Some(&end), 0, block, 0)?;
        if children.last().is_some_and(|node| node.token != end) {
            return Err(error("MissingEndError"));
        }
        children.pop();
        let mut alignment = String::new();
        if children
            .first()
            .is_some_and(|node| node.token == c::OPENING_BRACKET)
        {
            let mut iter = children.into_iter();
            iter.next();
            for child in iter.by_ref() {
                if child.token == c::CLOSING_BRACKET {
                    break;
                } else if !"lcr|".contains(child.token.as_str()) {
                    return Err(error("InvalidAlignmentError"));
                }
                alignment.push_str(&child.token);
            }
            children = iter.collect();
        } else if children.first().is_some_and(|node| {
            node.token == c::BRACES
                && node.children.as_ref().is_some_and(|children| {
                    children
                        .iter()
                        .all(|child| "lcr|".contains(child.token.as_str()))
                })
        }) {
            alignment = children[0]
                .children
                .as_ref()
                .unwrap()
                .iter()
                .map(|node| node.token.as_str())
                .collect();
            children.remove(0);
        }
        let mut node = Node::with_children(format!("\\{environment}"), children);
        node.alignment = Some(alignment);
        Ok(node)
    }
}

fn substitute(body: &[String], arguments: &[Vec<String>]) -> Result<Vec<String>, LatexError> {
    if arguments.is_empty() {
        return Ok(body.to_vec());
    }
    let mut expanded = Vec::new();
    let mut iter = body.iter();
    while let Some(token) = iter.next() {
        if token == "#" {
            let parameter = iter.next();
            if let Some(parameter) = parameter
                && let Some(number) = super::integer_parameter(parameter)?
                && number >= 1
                && number <= arguments.len()
            {
                expanded.extend(arguments[number - 1].iter().cloned());
            } else {
                expanded.push(token.clone());
                if let Some(parameter) = parameter {
                    expanded.push(parameter.clone());
                }
            }
        } else {
            expanded.push(token.clone());
        }
    }
    Ok(expanded)
}

pub fn walk(data: &str, display: &str, macros: &mut Macros) -> Result<Vec<Node>, LatexError> {
    if data.len() > 1024 * 1024 {
        return Err(LatexError::new(
            "InputLimitError",
            "formula input exceeds safety budget",
        ));
    }
    // The upstream 100-step macro expansion is legal. A Windows UI/test thread's
    // default stack cannot hold the unoptimized recursive compatibility parser.
    // Allocate one bounded stack at the public entry, never for recursive calls.
    super::on_worker(move || {
        let tokens = tokenize_stream(data, true);
        if tokens.tokens.len() > 200_000 {
            return Err(LatexError::new(
                "InputLimitError",
                "formula token queue exceeds safety budget",
            ));
        }
        Parser {
            tokens: tokens.tokens.into(),
            pending_error: tokens.error,
            macros,
            nesting: 0,
            steps: 0,
        }
        .walk(None, 0, display == "block", 0)
    })
}
