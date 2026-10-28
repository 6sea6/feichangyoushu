//! Ordered token alternatives from the pinned Python tokenizer.py (MIT).
//! See vendor/LICENSE.latex2mathml-MIT and PORTING.md.
use super::{LatexError, commands, symbols::convert_symbol};
use regex::Regex;
use std::sync::OnceLock;

pub(crate) struct Tokenized {
    pub tokens: Vec<String>,
    pub error: Option<LatexError>,
}

const UNITS: &[&str] = &[
    "in", "mm", "cm", "pt", "em", "ex", "pc", "bp", "dd", "cc", "sp", "mu",
];

fn patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(||[
        r"^(%[^\n]+)",
        r"^([a-zA-Z])",
        r"^([_^])(\d)",
        r"^(-?\d+(?:\.\d+)?[\s\x1c-\x1f]*(?:in|mm|cm|pt|em|ex|pc|bp|dd|cc|sp|mu))",
        r"^(\d+(?:\.\d+)?)",
        r"^(\.\d*)",
        r"^(\\[\\\[\]{}\s\x1c-\x1f!,:>;|_%#$&])",
        r"^(\\(?:begin|end)[\s\x1c-\x1f]*\{[a-zA-Z]+\*?\})",
        r"^(\\operatorname(?:withlimits|\*)?[\s\x1c-\x1f]*\{[a-zA-Z\s\x1c-\x1f*]+\*?[\s\x1c-\x1f]*\})",
        r"^(\\(?:cla(?:p|ss)|color|emph|fbox|hbox|href|llap|mbox|rlap|style|tag\*?|text(?:bf|color|it|md|normal|rm|sf|tt|up)?|underbar))[\s\x1c-\x1f]*\{([^}]*)\}",
        r"^(\\[cdt]?frac)[\s\x1c-\x1f]*([.\d])[\s\x1c-\x1f]*([.\d])?",
        r"^(\\math[a-z]+)(\{)([a-zA-Z])(\})",
        r"^(\\[a-zA-Z]+)",
        r"^([^\s\x1c-\x1f])",
    ].into_iter().map(|pattern|Regex::new(&pattern.replace(r"\d",super::unicode::DECIMAL_CLASS)).expect("fixed tokenizer pattern")).collect())
}

fn emit(captured: Vec<String>, output: &mut Vec<String>, skip_comments: bool) {
    for mut token in captured {
        if skip_comments && token.starts_with('%') {
            break;
        }
        if UNITS.iter().any(|unit| token.ends_with(unit))
            && token.chars().next().is_some_and(super::unicode::is_digit)
        {
            token = token.replace(' ', "");
        } else if token.starts_with(commands::BEGIN)
            || token.starts_with(commands::END)
            || token.starts_with(commands::OPERATORNAME)
        {
            token = token.replace(' ', "");
        }
        output.push(token);
    }
}

pub(crate) fn tokenize_stream(source: &str, skip_comments: bool) -> Tokenized {
    let patterns = patterns();
    let mut output = Vec::new();
    let mut position = 0;
    while position < source.len() {
        let remaining = &source[position..];
        let mut matched = false;
        for (index, pattern) in patterns.iter().enumerate() {
            // Python's verb delimiter backreference is handled before generic command.
            if index == 12 && remaining.starts_with(commands::VERB) {
                let after = &remaining[commands::VERB.len()..];
                if let Some(delimiter) = after.chars().next().filter(|character| *character != '\n')
                {
                    let content_start = delimiter.len_utf8();
                    let rest = &after[content_start..];
                    if let Some(end) = rest
                        .find(delimiter)
                        .filter(|end| !rest[..*end].contains('\n'))
                    {
                        output.push(commands::VERB.into());
                        output.push(rest[..end].into());
                        position +=
                            commands::VERB.len() + content_start + end + delimiter.len_utf8();
                        matched = true;
                        break;
                    }
                }
            }
            let Some(captures) = pattern.captures(remaining) else {
                continue;
            };
            let captured: Vec<String> = captures
                .iter()
                .skip(1)
                .flatten()
                .map(|capture| capture.as_str().to_owned())
                .collect();
            if captured[0].starts_with(commands::VERB) {
                output.push(commands::VERB.into());
                return Tokenized {
                    tokens: output,
                    error: Some(LatexError::new("IndexError", "tuple index out of range")),
                };
            }
            if index == 11 {
                let tail = captured[0].trim_start_matches(commands::MATH);
                if [
                    "ring", "bin", "close", "inner", "op", "open", "ord", "punct", "rel", "strut",
                ]
                .iter()
                .any(|excluded| tail.starts_with(excluded))
                {
                    continue;
                }
                if let Some(symbol) = convert_symbol(captures.get(0).unwrap().as_str()) {
                    output.push(format!("&#x{symbol};"));
                    position += captures.get(0).unwrap().end();
                    matched = true;
                    break;
                }
            }
            position += captures.get(0).unwrap().end();
            emit(captured, &mut output, skip_comments);
            matched = true;
            break;
        }
        if !matched {
            position += remaining.chars().next().unwrap().len_utf8();
        }
    }
    Tokenized {
        tokens: output,
        error: None,
    }
}

pub fn tokenize(source: &str, skip_comments: bool) -> Result<Vec<String>, LatexError> {
    let result = tokenize_stream(source, skip_comments);
    match result.error {
        Some(error) => Err(error),
        None => Ok(result.tokens),
    }
}
