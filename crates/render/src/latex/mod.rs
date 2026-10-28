//! Compatibility port of latex2mathml 3.81.1; see PORTING.md for provenance.
pub mod commands;
pub mod converter;
pub mod markup;
pub mod symbols;
pub mod tokenizer;
mod unicode;
pub mod walker;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LatexError {
    pub kind: String,
    pub message: String,
}

impl LatexError {
    pub fn new(kind: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for LatexError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for LatexError {}

pub fn error(kind: &str) -> LatexError {
    LatexError::new(kind, "")
}

thread_local! {static ON_FORMULA_WORKER:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}

pub(crate) fn on_worker<T: Send>(
    work: impl FnOnce() -> Result<T, LatexError> + Send,
) -> Result<T, LatexError> {
    if ON_FORMULA_WORKER.get() {
        return work();
    }
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("latex3811".into())
            .stack_size(32 * 1024 * 1024)
            .spawn_scoped(scope, move || {
                ON_FORMULA_WORKER.set(true);
                work()
            })
            .map_err(|failure| {
                LatexError::new(
                    "InputLimitError",
                    format!("formula worker unavailable: {failure}"),
                )
            })?
            .join()
            .map_err(|_| LatexError::new("RuntimeError", "formula worker failed"))?
    })
}

pub(crate) fn python_repr(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut output = String::new();
    output.push(quote);
    for character in value.chars() {
        match character {
            '\\' => output.push_str(r"\\"),
            '\n' => output.push_str(r"\n"),
            '\r' => output.push_str(r"\r"),
            '\t' => output.push_str(r"\t"),
            character if character == quote => {
                output.push('\\');
                output.push(character);
            }
            character if character.is_control() => {
                output.push_str(&format!("\\x{:02x}", character as u32))
            }
            _ => output.push(character),
        }
    }
    output.push(quote);
    output
}

pub(crate) fn integer_digits(value: &str) -> Result<(bool, String), LatexError> {
    let source = value.trim_matches(|character: char| {
        character.is_whitespace() || matches!(character, '\u{1c}'..='\u{1f}')
    });
    let negative = source.starts_with('-');
    let source = source.strip_prefix(['+', '-']).unwrap_or(source);
    let mut digits = String::new();
    let mut previous_digit = false;
    for character in source.chars() {
        if let Some(digit) = unicode::decimal(character) {
            digits.push(char::from_digit(digit, 10).unwrap());
            previous_digit = true;
        } else if character == '_' && previous_digit {
            previous_digit = false;
        } else {
            return Err(LatexError::new(
                "ValueError",
                format!(
                    "invalid literal for int() with base 10: {}",
                    python_repr(value)
                ),
            ));
        }
    }
    if !previous_digit {
        return Err(LatexError::new(
            "ValueError",
            format!(
                "invalid literal for int() with base 10: {}",
                python_repr(value)
            ),
        ));
    }
    Ok((negative, digits))
}

pub(crate) fn integer_parameter(value: &str) -> Result<Option<usize>, LatexError> {
    if value.is_empty() || !value.chars().all(unicode::is_digit) {
        return Ok(None);
    }
    let (_, digits) = integer_digits(value)?;
    Ok(Some(digits.parse::<usize>().unwrap_or(usize::MAX)))
}

pub use converter::{Converter, convert};
pub use markup::{FormulaRender, render_formulas};

#[cfg(test)]
mod tests {
    #[test]
    fn tokenizer_matches_fixed_3811_vectors() {
        let vectors: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/latex3811.json")).unwrap();
        for case in vectors["cases"].as_array().unwrap() {
            let actual = super::tokenizer::tokenize_stream(case["source"].as_str().unwrap(), true);
            assert_eq!(
                serde_json::to_value(actual.tokens).unwrap(),
                case["tokens"],
                "{}",
                case["source"]
            );
            if let Some(error) = actual.error {
                assert_eq!(
                    error.kind, case["token_error"]["kind"],
                    "{}",
                    case["source"]
                );
                assert_eq!(
                    error.message, case["token_error"]["message"],
                    "{}",
                    case["source"]
                );
            } else {
                assert!(case.get("token_error").is_none(), "{}", case["source"]);
            }
        }
        for case in vectors["lexical"].as_array().unwrap() {
            assert_eq!(
                serde_json::to_value(
                    super::tokenizer::tokenize(
                        case["source"].as_str().unwrap(),
                        case["skip_comments"].as_bool().unwrap()
                    )
                    .unwrap()
                )
                .unwrap(),
                case["tokens"],
                "{}",
                case["source"]
            );
        }
    }

    #[test]
    fn walker_matches_fixed_3811_vectors() {
        let vectors: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/latex3811.json")).unwrap();
        for case in vectors["cases"].as_array().unwrap() {
            let actual = super::walker::walk(
                case["source"].as_str().unwrap(),
                case["display"].as_str().unwrap(),
                &mut Default::default(),
            );
            match actual {
                Ok(nodes) => assert_eq!(
                    serde_json::to_value(nodes).unwrap(),
                    case["nodes"],
                    "{} / {}",
                    case["source"],
                    case["display"]
                ),
                Err(error) => {
                    assert_eq!(error.kind, case["walk_error"]["kind"], "{}", case["source"]);
                    assert_eq!(
                        error.message, case["walk_error"]["message"],
                        "{}",
                        case["source"]
                    );
                }
            }
        }
    }

    #[test]
    fn symbol_table_matches_every_fixed_upstream_alias() {
        let vectors: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/latex3811.json")).unwrap();
        assert_eq!(
            super::symbols::symbols().len(),
            vectors["symbols"].as_object().unwrap().len()
        );
        for (command, value) in vectors["symbols"].as_object().unwrap() {
            assert_eq!(
                super::symbols::convert_symbol(command),
                value.as_str(),
                "{command}"
            );
        }
    }

    #[test]
    fn complete_source_pipeline_matches_fixed_upstream_output_and_errors() {
        for fixture in [
            include_str!("fixtures/latex3811.json"),
            include_str!("fixtures/converter3811.json"),
        ] {
            let vectors: serde_json::Value = serde_json::from_str(fixture).unwrap();
            for case in vectors["cases"].as_array().unwrap() {
                let source = case["source"].as_str().unwrap();
                let display = case["display"].as_str().unwrap_or("inline");
                match super::convert(source, display) {
                    Ok(value) => assert_eq!(
                        Some(value.as_str()),
                        case["mathml"].as_str(),
                        "{source} / {display}"
                    ),
                    Err(error) => {
                        assert_eq!(
                            error.kind, case["convert_error"]["kind"],
                            "{source} / {display}"
                        );
                        assert_eq!(
                            error.message, case["convert_error"]["message"],
                            "{source} / {display}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn markup_delimiters_skip_existing_math_and_keep_original_warning_text() {
        let vectors: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/latex3811.json")).unwrap();
        for case in vectors["markup"].as_array().unwrap() {
            let actual = super::render_formulas(case["source"].as_str().unwrap()).unwrap();
            assert_eq!(actual.html, case["html"], "{}", case["source"]);
            assert_eq!(
                serde_json::to_value(actual.warnings).unwrap(),
                case["warnings"],
                "{}",
                case["source"]
            );
            assert_eq!(
                serde_json::to_value(actual.sources).unwrap(),
                case["sources"],
                "{}",
                case["source"]
            );
        }
    }

    #[test]
    fn malicious_input_budgets_are_explicit_and_nested_entries_share_one_worker() {
        let vectors: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/latex3811.json")).unwrap();
        for case in vectors["deep"].as_array().unwrap() {
            assert_eq!(
                super::convert(case["source"].as_str().unwrap(), "inline").unwrap(),
                case["mathml"]
            );
        }
        let outer = super::on_worker(|| {
            let current = std::thread::current().id();
            super::on_worker(|| Ok((current, std::thread::current().id())))
        })
        .unwrap();
        assert_eq!(outer.0, outer.1);
        for source in [
            "x".repeat(1024 * 1024 + 1),
            format!("{}x{}", "{".repeat(600), "}".repeat(600)),
        ] {
            assert_eq!(
                super::convert(&source, "inline").unwrap_err().kind,
                "InputLimitError"
            );
        }
        let expanding = format!(
            r"\newcommand{{\grow}}{{\grow {}}}\grow",
            "x ".repeat(10_000)
        );
        assert_eq!(
            super::convert(&expanding, "inline").unwrap_err().kind,
            "InputLimitError"
        );
        let nested = format!("{}x{}", "<span>".repeat(600), "</span>".repeat(600));
        assert_eq!(
            super::render_formulas(&nested).unwrap_err().kind,
            "InputLimitError"
        );
    }
}
