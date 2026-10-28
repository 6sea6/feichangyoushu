//! Fixed symbol lookup and aliases from latex2mathml 3.81.1 (MIT).
//! The unchanged unimathsymbols.txt data remains under LPPL 1.3 or later;
//! see vendor/LICENSE.unimathsymbols-LPPL-1.3c and PORTING.md.
use std::collections::HashMap;
use std::sync::OnceLock;

pub fn symbols() -> &'static HashMap<String, String> {
    static SYMBOLS: OnceLock<HashMap<String, String>> = OnceLock::new();
    SYMBOLS.get_or_init(|| {
        let mut symbols = HashMap::new();
        for line in include_str!("vendor/unimathsymbols.txt").lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let columns: Vec<_> = line.trim().split('^').collect();
            for command in [&columns[2], &columns[3]] {
                if !command.is_empty() {
                    symbols
                        .entry((*command).to_owned())
                        .or_insert_with(|| columns[0].to_owned());
                }
            }
            let description = columns.last().unwrap();
            let mut offset = 0;
            while let Some(found) = description[offset..].find(['=', '#']) {
                offset += found + 1;
                let remaining = description[offset..].trim_start();
                if !remaining.starts_with('\\') {
                    continue;
                }
                let end = remaining.find([',', '^', ' ']).unwrap_or(remaining.len());
                if end > 1 {
                    symbols
                        .entry(remaining[..end].to_owned())
                        .or_insert_with(|| columns[0].to_owned());
                }
            }
        }
        for (alias, original) in [
            (r"\And", r"\ampersand"),
            (r"\bigcirc", r"\lgwhtcircle"),
            (r"\Box", r"\square"),
            (r"\dotsb", r"\cdots"),
            (r"\dotsi", r"\cdots"),
            (r"\dotsm", r"\cdots"),
            (r"\gt", r"\greater"),
            (r"\ldotp", r"\period"),
            (r"\llless", r"\lll"),
            (r"\lt", r"\less"),
            (r"\lvert", r"\vert"),
            (r"\lVert", r"\Vert"),
            (r"\lvertneqq", r"\lneqq"),
            (r"\ngeqq", r"\ngeq"),
            (r"\nshortmid", r"\nmid"),
            (r"\nshortparallel", r"\nparallel"),
            (r"\nsubseteqq", r"\nsubseteq"),
            (r"\omicron", r"\upomicron"),
            (r"\rvert", r"\vert"),
            (r"\rVert", r"\Vert"),
            (r"\shortmid", r"\mid"),
            (r"\smallfrown", r"\frown"),
            (r"\smallsmile", r"\smile"),
            (r"\surd", r"\sqrt"),
            (r"\varsubsetneqq", r"\subsetneqq"),
            (r"\varsupsetneqq", r"\supsetneqq"),
        ] {
            let value = symbols
                .get(original)
                .expect("fixed symbol alias source")
                .clone();
            symbols.insert(alias.to_owned(), value);
        }
        for (alias, code) in [
            (r"\circledS", "024C8"),
            (r"\degree", "000B0"),
            (r"\diagdown", "02572"),
            (r"\diagup", "02571"),
            (r"\dots", "02026"),
            (r"\dotsc", "02026"),
            (r"\dotso", "02026"),
            (r"\emptyset", "02205"),
            (r"\gggtr", "022D9"),
            (r"\gvertneqq", "02269"),
            (r"\lvertneqq", "02268"),
            (r"\smallint", "0222B"),
            (r"\thicksim", "0223C"),
            (r"\thickapprox", "02248"),
            (r"\varsupsetneq", "0228B"),
        ] {
            symbols.insert(alias.to_owned(), code.to_owned());
        }
        symbols
    })
}

pub fn convert_symbol(command: &str) -> Option<&'static str> {
    symbols().get(command).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_table_and_aliases_match_python_3811() {
        assert_eq!(symbols().len(), 4054);
        assert_eq!(convert_symbol(r"\alpha"), Some("003B1"));
        assert_eq!(convert_symbol(r"\degree"), Some("000B0"));
        assert_eq!(convert_symbol(r"\mathtt{9}"), Some("1D7FF"));
        assert_eq!(convert_symbol(r"\And"), convert_symbol(r"\ampersand"));
        assert_eq!(convert_symbol(r"\lvertneqq"), Some("02268"));
        assert_eq!(convert_symbol(r"\unknown_command"), None);
    }
}
