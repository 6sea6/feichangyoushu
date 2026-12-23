use crate::CoreError;
use crate::export_tree::{self, Node, Tree};
use regex::Regex;
use rusqlite::{Connection, params};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::LazyLock;

// Matching Han first is insufficient for mixed runs like "ABC函数".
static WORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\p{Han}+|[[\p{L}\p{N}]&&[^\p{Han}]]+").unwrap());
static HAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Han}").unwrap());
static SYMBOLS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\p{Han}+|[[\p{L}]&&[^\p{Han}]]+|\p{N}+|[^\s]").unwrap());

pub(crate) fn idf(n: f64, df: usize) -> f64 {
    ((n + 1.) / (df as f64 + 0.5)).ln()
}

pub(crate) fn bm25(idf:f64, tf:f64, length:f64, average:f64)->f64 {
    idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * length / average.max(1.)))
}

pub(crate) fn frequencies(text: &str) -> BTreeMap<String, usize> {
    let mut terms = BTreeMap::new();
    for word in WORDS.find_iter(text).map(|m| m.as_str()) {
        if HAN.is_match(word) {
            let mut chars = word.chars();
            let mut prev = chars.next().unwrap();
            if chars.as_str().is_empty() {
                *terms.entry(word.to_owned()).or_default() += 1;
            }
            for ch in chars {
                *terms.entry(format!("{prev}{ch}")).or_default() += 1;
                prev = ch;
            }
        } else {
            *terms.entry(super::casefold(word)).or_default() += 1;
        }
    }
    terms
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

// Length framing keeps literal question text distinct from structural events.
fn event(buf: &mut String, kind: &str, value: &str) {
    use std::fmt::Write;
    write!(buf, "{kind}{}:{value}", value.len()).unwrap();
}

#[derive(Default)]
struct Document {
    text: String,
    exact: String,
    expression: String,
    shape: String,
    has_operator: bool,
    formula_text: String,
    formulas: Vec<(String, String, String)>,
}

impl Document {
    fn end_expression(&mut self) {
        if self.has_operator && !self.expression.is_empty() {
            self.formulas.push((
                std::mem::take(&mut self.shape),
                hash(self.expression.as_bytes()),
                std::mem::take(&mut self.formula_text),
            ));
        }
        self.formula_text.clear();
        self.shape.clear();
        self.expression.clear();
        self.has_operator = false;
    }

    fn symbols(&mut self, text: &str, math: bool) {
        for token in SYMBOLS.find_iter(text).map(|m| m.as_str()) {
            let first = token.chars().next().unwrap();
            event(&mut self.exact, "t", token);
            let operator = "+-−－=×÷*/·^_√<>≤≥≠±∠∥⊥∼≈∈∩∪".contains(first);
            let number = first.is_numeric();
            let variable = first.is_alphabetic() && !HAN.is_match(token);
            if !math && !operator && !number && !variable && !"()[]{}.".contains(first) {
                self.end_expression();
                continue;
            }
            self.has_operator |= operator;
            self.formula_text.push_str(token);
            event(&mut self.expression, "t", token);
            event(
                &mut self.shape,
                "t",
                if number {
                    "#"
                } else if variable {
                    "var"
                } else {
                    token
                },
            );
        }
    }

    fn marker(&mut self, side: &str, tag: &str) {
        if side == "<" && tag == "sup" { self.formula_text.push('^'); }
        for buf in [&mut self.expression, &mut self.shape, &mut self.exact] {
            event(buf, side, tag);
        }
    }

    fn visit(&mut self, node: &Node, in_math: bool) {
        let tag = node.tag.as_str();
        if export_tree::SKIP_TAGS.contains(&tag) {
            return;
        }
        let math = in_math || tag == "math";
        if math {
            self.has_operator = true;
        }
        let block = export_tree::BLOCK_TAGS.contains(&tag) || tag == "br";
        if block {
            self.end_expression();
            self.text.push(' ');
        }
        if matches!(tag, "img" | "svg") {
            self.end_expression();
            let asset = if tag == "svg" {
                hash(node.serialize().as_bytes())
            } else {
                node.attr("src").unwrap_or("").to_owned()
            };
            event(&mut self.exact, "img", &asset);
            self.text.push(' ');
            // alt is accessibility/source metadata, never matching evidence.
            // Preserve the original node and the image duplicate fingerprint above.
            self.text.push(' ');
            return;
        }
        // MathML scripts and HTML postfix scripts encode the same ordered operands.
        if matches!(tag, "msup" | "msub" | "msubsup") {
            let operands: Vec<_> = node.children.iter().filter_map(Tree::element).collect();
            let scripts: &[&str] = match tag {
                "msup" => &["sup"],
                "msub" => &["sub"],
                _ => &["sub", "sup"],
            };
            if operands.len() == scripts.len() + 1 {
                self.visit(operands[0], true);
                for (script, operand) in scripts.iter().zip(&operands[1..]) {
                    self.marker("<", script);
                    self.visit(operand, true);
                    self.marker(">", script);
                }
                return;
            }
        }
        // Keep ordered operands (including mrow boundaries), operators, fences and
        // HTML scripts. Ignore containers that only carry presentation metadata.
        let structural = matches!(tag, "sub" | "sup")
            || (math
                && (node.attr("mathvariant").is_some()
                    || !matches!(
                        tag,
                        "math" | "semantics" | "mstyle" | "mspace" | "span" | "mi" | "mn" | "mo"
                    )));
        if structural {
            if tag == "mfrac" { self.formula_text.push('/'); }
            if matches!(tag,"msqrt"|"mroot") { self.formula_text.push('√'); }
            self.has_operator = true;
            for buf in [&mut self.expression, &mut self.shape, &mut self.exact] {
                event(buf, "<", tag);
                for key in [
                    "open",
                    "close",
                    "separators",
                    "notation",
                    "linethickness",
                    "mathvariant",
                ] {
                    if let Some(value) = node.attr(key) {
                        event(buf, key, value);
                    }
                }
            }
        }
        for child in &node.children {
            match child {
                Tree::Text(value) => {
                    self.text.push_str(value);
                    self.symbols(value, math);
                }
                Tree::Element(child) => self.visit(child, math),
            }
        }
        if structural {
            for buf in [&mut self.expression, &mut self.shape, &mut self.exact] {
                event(buf, ">", tag);
            }
        }
        if structural || matches!(tag, "mi" | "mo" | "mn") {
            self.text.push(' ');
        }
        if block {
            self.end_expression();
            self.text.push(' ');
        }
    }
}

pub(super) fn project(db: &Connection, id: i64, record: &Value) -> Result<(), CoreError> {
    let mut doc = Document::default();
    let pages = record["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["html"].as_str())
        .filter(|h| !h.trim().is_empty())
        .collect::<Vec<_>>();
    // Pages are the editable source. stem_html/plain_text are often copies.
    if pages.is_empty() {
        doc.visit(
            &export_tree::parse(record["stem_html"].as_str().unwrap_or("")),
            false,
        );
    } else {
        for html in &pages {
            doc.visit(&export_tree::parse(html), false);
            doc.end_expression();
            doc.text.push(' ');
        }
    }
    doc.end_expression();
    if doc.text.trim().is_empty() && pages.is_empty() && record["stem_html"].as_str().unwrap_or("").trim().is_empty() {
        let plain = record["plain_text"].as_str().unwrap_or("");
        doc.text.push_str(plain);
        doc.symbols(plain, false);
        doc.end_expression();
    }
    let reprint = (!doc.exact.is_empty()).then(|| hash(doc.exact.as_bytes()));
    // Classify only explicit expository material. Mixed examples with an exercise
    // prompt remain eligible. Use the body, never a chapter title or a question ID.
    static EXPLAINS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"知识梳理|知识讲解|概念讲解|知识点拨|步骤如下|结构特点[：:]|变形技巧[：:]|公式的特征[：:]|特征[：:]|解决实际问题的检验|在数轴上表示无理数[：:]|公因式可以是|也就是说").unwrap());
    static RESPONSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?？＿_]|请|填空|填写|选择|下列|计算|判断|写出|作出|画出|证明|试说明").unwrap());
    db.execute("DELETE FROM practice_materials WHERE question_id=?", [id])?;
    let without_passive_qiu = doc.text.replace("所求", "");
    if EXPLAINS.is_match(&doc.text) && !RESPONSE.is_match(&doc.text) && !without_passive_qiu.contains('求') {
        db.execute("INSERT INTO practice_materials VALUES (?)", [id])?;
    }
    let profile=crate::geometry_evidence::analyze(&doc.text,record);
    db.execute("INSERT INTO question_geometry VALUES (?,?) ON CONFLICT(question_id) DO UPDATE SET payload=excluded.payload",params![id,serde_json::to_string(&profile)?])?;
    let qfeatures=crate::retrieval::features::extract_question_features(record);
    db.execute("INSERT INTO question_features VALUES (?,?) ON CONFLICT(question_id) DO UPDATE SET payload=excluded.payload",params![id,serde_json::to_string(&qfeatures)?])?;
    let terms = frequencies(&crate::geometry_evidence::search_text(&doc.text,profile.geometry));
    let length: usize = terms.values().sum();
    db.execute(
        "INSERT INTO question_documents VALUES (?,?,?) ON CONFLICT(question_id) DO UPDATE SET
                token_count=excluded.token_count,reprint=excluded.reprint",
        params![id, length, reprint],
    )?;
    db.execute("DELETE FROM question_postings WHERE question_id=?", [id])?;
    let mut insert =
        db.prepare_cached("INSERT INTO question_postings(question_id,term,tf) VALUES (?,?,?)")?;
    for (term, tf) in terms {
        insert.execute(params![id, term, tf])?;
    }
    db.execute("DELETE FROM question_formulas WHERE question_id=?", [id])?;
    let mut insert = db.prepare_cached("INSERT INTO question_formulas VALUES (?,?,?,?)")?;
    db.execute("DELETE FROM question_formula_roles WHERE question_id=?",[id])?;
    for (position, (shape, literal,raw)) in doc.formulas.into_iter().enumerate() {
        insert.execute(params![id, position, shape, literal])?;
        db.execute("INSERT INTO question_formula_roles VALUES (?,?,?)",params![id,position,crate::geometry_evidence::formula_role(&raw,profile.geometry)])?;
    }
    Ok(())
}
