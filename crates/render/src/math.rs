use crate::{RenderError, Result, model::validate_text, xml::Xml};
use quick_xml::{Reader, events::Event};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MathStyle {
    Italic,
    Upright,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MathTokenKind {
    Identifier,
    Number,
    Operator,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperatorForm {
    Prefix,
    Infix,
    Postfix,
}

impl OperatorForm {
    fn parse(value: &str) -> Result<Self> {
        match value.to_ascii_lowercase().as_str() {
            "prefix" => Ok(Self::Prefix),
            "infix" => Ok(Self::Infix),
            "postfix" => Ok(Self::Postfix),
            _ => Err(RenderError::Invalid(format!("MathML 运算符 form 无效：{value}"))),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Prefix => "prefix",
            Self::Infix => "infix",
            Self::Postfix => "postfix",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Math {
    Row {
        children: Vec<Math>,
    },
    Token {
        text: String,
        style: MathStyle,
        role: MathTokenKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        form: Option<OperatorForm>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stretchy: Option<bool>,
    },
    Fraction {
        numerator: Box<Math>,
        denominator: Box<Math>,
    },
    Radical {
        value: Box<Math>,
        degree: Option<Box<Math>>,
    },
    Script {
        base: Box<Math>,
        subscript: Option<Box<Math>>,
        superscript: Option<Box<Math>>,
    },
    Fenced {
        open: String,
        close: String,
        separator: String,
        children: Vec<Math>,
    },
    Matrix {
        rows: Vec<Vec<Math>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        columns: Vec<String>,
    },
    Bar {
        value: Box<Math>,
        over: bool,
    },
    Accent {
        value: Box<Math>,
        character: String,
    },
    Limit {
        value: Box<Math>,
        label: Box<Math>,
        over: bool,
    },
    Space {
        em: f64,
    },
}

impl Math {
    pub fn identifier(text: impl Into<String>) -> Self {
        Self::Token {
            text: text.into(),
            style: MathStyle::Italic,
            role: MathTokenKind::Identifier,
            form: None,
            stretchy: None,
        }
    }
    pub fn upright(text: impl Into<String>) -> Self {
        Self::Token {
            text: text.into(),
            style: MathStyle::Upright,
            role: MathTokenKind::Text,
            form: None,
            stretchy: None,
        }
    }

    pub fn contains_char(&self, predicate: impl Fn(char) -> bool + Copy) -> bool {
        match self {
            Self::Token { text, .. } => text.chars().any(predicate),
            Self::Row { children } => children.iter().any(|child| child.contains_char(predicate)),
            Self::Fraction {
                numerator,
                denominator,
            } => numerator.contains_char(predicate) || denominator.contains_char(predicate),
            Self::Radical { value, degree } => {
                value.contains_char(predicate)
                    || degree.as_ref().is_some_and(|d| d.contains_char(predicate))
            }
            Self::Script {
                base,
                subscript,
                superscript,
            } => {
                base.contains_char(predicate)
                    || subscript
                        .as_ref()
                        .is_some_and(|s| s.contains_char(predicate))
                    || superscript
                        .as_ref()
                        .is_some_and(|s| s.contains_char(predicate))
            }
            Self::Fenced {
                open,
                close,
                separator,
                children,
            } => {
                open.chars().any(predicate)
                    || close.chars().any(predicate)
                    || (children.len() > 1 && separator.chars().any(predicate))
                    || children.iter().any(|child| child.contains_char(predicate))
            }
            Self::Matrix { rows, .. } => {
                rows.iter().flatten().any(|cell| cell.contains_char(predicate))
            }
            Self::Bar { value, .. } => predicate('¯') || value.contains_char(predicate),
            Self::Accent { value, character } => {
                character.chars().any(predicate) || value.contains_char(predicate)
            }
            Self::Limit { value, label, .. } => {
                value.contains_char(predicate) || label.contains_char(predicate)
            }
            Self::Space { .. } => false,
        }
    }

    pub fn write_std_hash<H: std::hash::Hasher>(&self, state: &mut H) {
        use std::hash::Hash;
        match self {
            Self::Row { children } => {
                0u8.hash(state);
                children.len().hash(state);
                for child in children {
                    child.write_std_hash(state);
                }
            }
            Self::Token {
                text,
                style,
                role,
                form,
                stretchy,
            } => {
                1u8.hash(state);
                text.hash(state);
                (*style as u8).hash(state);
                (*role as u8).hash(state);
                form.map(|f| f as u8).hash(state);
                stretchy.hash(state);
            }
            Self::Fraction {
                numerator,
                denominator,
            } => {
                2u8.hash(state);
                numerator.write_std_hash(state);
                denominator.write_std_hash(state);
            }
            Self::Radical { value, degree } => {
                3u8.hash(state);
                value.write_std_hash(state);
                degree.is_some().hash(state);
                if let Some(degree) = degree {
                    degree.write_std_hash(state);
                }
            }
            Self::Script {
                base,
                subscript,
                superscript,
            } => {
                4u8.hash(state);
                base.write_std_hash(state);
                subscript.is_some().hash(state);
                if let Some(sub) = subscript {
                    sub.write_std_hash(state);
                }
                superscript.is_some().hash(state);
                if let Some(sup) = superscript {
                    sup.write_std_hash(state);
                }
            }
            Self::Fenced {
                open,
                close,
                separator,
                children,
            } => {
                5u8.hash(state);
                open.hash(state);
                close.hash(state);
                separator.hash(state);
                children.len().hash(state);
                for child in children {
                    child.write_std_hash(state);
                }
            }
            Self::Matrix { rows, columns } => {
                6u8.hash(state);
                rows.len().hash(state);
                for row in rows {
                    row.len().hash(state);
                    for cell in row {
                        cell.write_std_hash(state);
                    }
                }
                columns.hash(state);
            }
            Self::Bar { value, over } => {
                7u8.hash(state);
                over.hash(state);
                value.write_std_hash(state);
            }
            Self::Accent { value, character } => {
                8u8.hash(state);
                character.hash(state);
                value.write_std_hash(state);
            }
            Self::Limit { value, label, over } => {
                9u8.hash(state);
                over.hash(state);
                value.write_std_hash(state);
                label.write_std_hash(state);
            }
            Self::Space { em } => {
                10u8.hash(state);
                crate::layout_spec::f64_bits(*em).hash(state);
            }
        }
    }

    pub fn ast_hash64(&self) -> u64 {
        use std::hash::Hasher;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.write_std_hash(&mut hasher);
        hasher.finish()
    }

    pub(crate) fn write_layout_hash(&self, hash: &mut sha2::Sha256) {
        use sha2::Digest;
        struct ShaHasher<'a>(&'a mut sha2::Sha256);
        impl std::hash::Hasher for ShaHasher<'_> {
            fn finish(&self) -> u64 {
                0
            }
            fn write(&mut self, bytes: &[u8]) {
                self.0.update(bytes);
            }
        }
        self.write_std_hash(&mut ShaHasher(hash));
    }

    pub(crate) fn validate(&self, depth: usize) -> Result<()> {
        if depth > 64 {
            return Err(RenderError::Invalid("公式嵌套超过64层".into()));
        }
        match self {
            Self::Token {
                text,
                role,
                form,
                stretchy,
                ..
            } => {
                validate_text(text)?;
                if form.is_some() && *role != MathTokenKind::Operator {
                    return Err(RenderError::Invalid("MathML form 仅适用于运算符".into()));
                }
                if stretchy.is_some() && *role != MathTokenKind::Operator {
                    return Err(RenderError::Invalid("MathML stretchy 仅适用于运算符".into()));
                }
            }
            Self::Row { children } | Self::Fenced { children, .. } => {
                if children.len() > 4096 {
                    return Err(RenderError::Invalid("公式子项过多".into()));
                }
                for child in children {
                    child.validate(depth + 1)?;
                }
                if let Self::Fenced {
                    open,
                    close,
                    separator,
                    ..
                } = self
                {
                    for value in [open, close, separator] {
                        validate_text(value)?;
                    }
                }
            }
            Self::Fraction {
                numerator,
                denominator,
            } => {
                numerator.validate(depth + 1)?;
                denominator.validate(depth + 1)?;
            }
            Self::Radical { value, degree } => {
                value.validate(depth + 1)?;
                if let Some(degree) = degree {
                    degree.validate(depth + 1)?;
                }
            }
            Self::Script {
                base,
                subscript,
                superscript,
            } => {
                if subscript.is_none() && superscript.is_none() {
                    return Err(RenderError::Invalid("上下标不能为空".into()));
                }
                base.validate(depth + 1)?;
                for child in [subscript, superscript].into_iter().flatten() {
                    child.validate(depth + 1)?;
                }
            }
            Self::Matrix { rows, columns } => {
                let width = rows.first().map_or(0, Vec::len);
                if !columns.is_empty() && (columns.len()!=width || columns.iter().any(|v| !matches!(v.as_str(),"left"|"center"|"right"))) {
                    return Err(RenderError::Invalid("矩阵列对齐无效".into()));
                }
                if width == 0
                    || rows.len() > 32
                    || width > 32
                    || rows.iter().any(|row| row.len() != width)
                {
                    return Err(RenderError::Invalid("矩阵须为不超过32×32的完整矩形".into()));
                }
                for cell in rows.iter().flatten() {
                    cell.validate(depth + 1)?;
                }
            }
            Self::Bar { value, .. } => value.validate(depth + 1)?,
            Self::Accent { value, character } => {
                validate_text(character)?;
                if character.chars().count()!=1 {return Err(RenderError::Invalid("重音符号须为单个字符".into()));}
                value.validate(depth+1)?;
            }
            Self::Limit { value,label,.. } => {value.validate(depth+1)?;label.validate(depth+1)?;}
            Self::Space { em } if !em.is_finite() || *em < 0.0 || *em > 32.0 => {
                return Err(RenderError::Invalid("公式空白宽度无效".into()));
            }
            Self::Space { .. } => {}
        }
        Ok(())
    }

    pub fn to_mathml(&self) -> Result<String> {
        self.validate(0)?;
        let mut xml = Xml::fragment();
        xml.start("math", &[("xmlns", "http://www.w3.org/1998/Math/MathML")])?;
        self.write_mathml(&mut xml)?;
        xml.end("math")?;
        Ok(String::from_utf8(xml.finish()).expect("XML writer produces UTF-8"))
    }

    pub(crate) fn to_mathml_with_trailing_punct(&self, punct: &str) -> Result<String> {
        self.validate(0)?;
        let mut xml = Xml::fragment();
        xml.start("math", &[("xmlns", "http://www.w3.org/1998/Math/MathML")])?;
        self.write_mathml_with_trailing_punct(&mut xml, punct)?;
        xml.end("math")?;
        Ok(String::from_utf8(xml.finish()).expect("XML writer produces UTF-8"))
    }

    fn write_mathml_with_trailing_punct(&self, xml: &mut Xml, punct: &str) -> Result<()> {
        if let Self::Row { children } = self
            && !children.is_empty()
        {
            let last_idx = children.len() - 1;
            xml.start("mrow", &[])?;
            for (idx, child) in children[..last_idx].iter().enumerate() {
                let inferred = is_unary_sign_at(children, idx).then_some(OperatorForm::Prefix);
                child.write_mathml_node(xml, inferred)?;
            }
            let last = &children[last_idx];
            if matches!(last, Self::Row { children } if !children.is_empty()) {
                last.write_mathml_with_trailing_punct(xml, punct)?;
            } else {
                xml.start("mrow", &[])?;
                last.write_mathml(xml)?;
                xml.start("mtext", &[("mathvariant", "normal")])?;
                xml.text(punct)?;
                xml.end("mtext")?;
                xml.end("mrow")?;
            }
            xml.end("mrow")?;
            return Ok(());
        }
        xml.start("mrow", &[])?;
        self.write_mathml(xml)?;
        xml.start("mtext", &[("mathvariant", "normal")])?;
        xml.text(punct)?;
        xml.end("mtext")?;
        xml.end("mrow")?;
        Ok(())
    }

    fn write_mathml(&self, xml: &mut Xml) -> Result<()> {
        self.write_mathml_node(xml, None)
    }

    fn write_mathml_node(&self, xml: &mut Xml, inferred_form: Option<OperatorForm>) -> Result<()> {
        match self {
            Self::Token { text, style, role, form, stretchy } => {
                let name = match role {
                    MathTokenKind::Identifier => "mi",
                    MathTokenKind::Number => "mn",
                    MathTokenKind::Operator => "mo",
                    MathTokenKind::Text => "mtext",
                };
                let effective_form = form.or(if *role == MathTokenKind::Operator {
                    inferred_form
                } else {
                    None
                });
                let mixed = crate::fonts::relation_parts(text).nth(1).is_some();
                if mixed { xml.start("mrow", &[])?; }
                for (part, relation) in crate::fonts::relation_parts(text) {
                    let variant = if *style == MathStyle::Italic && !crate::fonts::upright_text_symbol(part) {
                        "italic"
                    } else { "normal" };
                    let mut attributes = vec![("mathvariant", variant)];
                    if let Some(glyph) = relation { attributes.push(("class", crate::fonts::relation_class(glyph))); }
                    if let Some(form) = effective_form { attributes.push(("form", form.as_str())); }
                    if let Some(stretchy) = stretchy {
                        attributes.push(("stretchy", if *stretchy { "true" } else { "false" }));
                    }
                    xml.start(name, &attributes)?;
                    let mut encoded = [0; 4];
                    xml.text(relation.map_or(part, |glyph| glyph.encode_utf8(&mut encoded)))?;
                    xml.end(name)?;
                }
                if mixed { xml.end("mrow")?; }
            }
            Self::Row { children } => {
                xml.start("mrow", &[])?;
                for (idx, child) in children.iter().enumerate() {
                    let inferred = is_unary_sign_at(children, idx).then_some(OperatorForm::Prefix);
                    child.write_mathml_node(xml, inferred)?;
                }
                xml.end("mrow")?;
            }
            Self::Fraction {
                numerator,
                denominator,
            } => {
                xml.start("mfrac", &[])?;
                numerator.write_mathml(xml)?;
                denominator.write_mathml(xml)?;
                xml.end("mfrac")?;
            }
            Self::Radical { value, degree } => {
                let name = if degree.is_some() { "mroot" } else { "msqrt" };
                xml.start(name, &[])?;
                value.write_mathml(xml)?;
                if let Some(degree) = degree {
                    degree.write_mathml(xml)?;
                }
                xml.end(name)?;
            }
            Self::Script {
                base,
                subscript,
                superscript,
            } => {
                let name = match (subscript, superscript) {
                    (Some(_), Some(_)) => "msubsup",
                    (Some(_), None) => "msub",
                    _ => "msup",
                };
                xml.start(name, &[])?;
                base.write_mathml(xml)?;
                for child in [subscript, superscript].into_iter().flatten() {
                    child.write_mathml(xml)?;
                }
                xml.end(name)?;
            }
            Self::Fenced {
                open,
                close,
                separator,
                children,
            } => {
                xml.start("mrow", &[])?;
                mathml_operator(xml, open)?;
                for (index, child) in children.iter().enumerate() {
                    if index > 0 {
                        mathml_operator(xml, separator)?;
                    }
                    child.write_mathml(xml)?;
                }
                mathml_operator(xml, close)?;
                xml.end("mrow")?;
            }
            Self::Matrix { rows, columns } => {
                let alignment=columns.join(" ");
                let attributes=if alignment.is_empty(){vec![]}else{vec![("columnalign",alignment.as_str())]};
                xml.start("mtable", &attributes)?;
                for row in rows {
                    xml.start("mtr", &[])?;
                    for (index, cell) in row.iter().enumerate() {
                        if let Some(column_alignment) = columns.get(index) {
                            xml.start("mtd", &[("columnalign", column_alignment.as_str())])?;
                        } else {
                            xml.start("mtd", &[])?;
                        }
                        cell.write_mathml(xml)?;
                        xml.end("mtd")?;
                    }
                    xml.end("mtr")?;
                }
                xml.end("mtable")?;
            }
            Self::Bar { value, over } => {
                let name = if *over { "mover" } else { "munder" };
                xml.start(name, &[("accent", "true")])?;
                value.write_mathml(xml)?;
                xml.start("mo", &[])?;
                xml.text("¯")?;
                xml.end("mo")?;
                xml.end(name)?;
            }
            Self::Accent {value,character} => {
                xml.start("mover",&[("accent","true")])?;
                value.write_mathml(xml)?;xml.start("mo",&[])?;xml.text(character)?;xml.end("mo")?;xml.end("mover")?;
            }
            Self::Limit {value,label,over} => {
                let name=if *over{"mover"}else{"munder"};
                xml.start(name,&[(if *over{"accent"}else{"accentunder"},"false")])?;
                value.write_mathml(xml)?;label.write_mathml(xml)?;xml.end(name)?;
            }
            Self::Space { em } => xml.empty("mspace", &[("width", &format!("{em}em"))])?,
        }
        Ok(())
    }

    pub(crate) fn write_omml_with_trailing_punct(&self, xml: &mut Xml, punct: &str) -> Result<()> {
        if let Self::Row { children } = self
            && !children.is_empty()
        {
            let last_idx = children.len() - 1;
            for (idx, child) in children[..last_idx].iter().enumerate() {
                child.write_omml_node(xml, is_unary_sign_at(children, idx))?;
            }
            let last = &children[last_idx];
            if matches!(last, Self::Row { children } if !children.is_empty()) {
                return last.write_omml_with_trailing_punct(xml, punct);
            }
            xml.start("m:box", &[])?;
            xml.start("m:boxPr", &[])?;
            xml.empty("m:noBreak", &[("m:val", "1")])?;
            xml.end("m:boxPr")?;
            xml.start("m:e", &[])?;
            last.write_omml(xml)?;
            write_omml_trailing_punct_run(xml, punct)?;
            xml.end("m:e")?;
            xml.end("m:box")?;
            return Ok(());
        }
        xml.start("m:box", &[])?;
        xml.start("m:boxPr", &[])?;
        xml.empty("m:noBreak", &[("m:val", "1")])?;
        xml.end("m:boxPr")?;
        xml.start("m:e", &[])?;
        self.write_omml(xml)?;
        write_omml_trailing_punct_run(xml, punct)?;
        xml.end("m:e")?;
        xml.end("m:box")?;
        Ok(())
    }

    pub(crate) fn write_omml(&self, xml: &mut Xml) -> Result<()> {
        self.write_omml_node(xml, false)
    }

    fn write_omml_node(&self, xml: &mut Xml, unary_sign: bool) -> Result<()> {
        match self {
            Self::Row { children } => {
                for (idx, child) in children.iter().enumerate() {
                    child.write_omml_node(xml, is_unary_sign_at(children, idx))?;
                }
            }
            Self::Token { text, style, role, form, .. } => {
                let tight_unary = *role == MathTokenKind::Operator
                    && is_sign_operator(text)
                    && (unary_sign || *form == Some(OperatorForm::Prefix));
                for (run_text, family) in xml.font_runs(text) {
                    for (sub_text, is_han) in split_han_runs(&run_text) {
                        xml.start("m:r", &[])?;
                        xml.start("m:rPr", &[])?;
                        if is_han
                            || tight_unary
                            || sub_text.chars().all(|c| crate::relation_glyph(c).is_some())
                        {
                            xml.empty("m:nor", &[])?;
                        }
                        xml.empty(
                            "m:sty",
                            &[(
                                "m:val",
                                if !is_han
                                    && *style == MathStyle::Italic
                                    && !crate::fonts::upright_text_symbol(&sub_text)
                                {
                                    "i"
                                } else {
                                    "p"
                                },
                            )],
                        )?;
                        xml.end("m:rPr")?;
                        xml.start("w:rPr", &[])?;
                        let slot_font = if is_han {
                            family.unwrap_or(xml.chinese_font)
                        } else {
                            family.unwrap_or(xml.math_font)
                        };
                        xml.empty(
                            "w:rFonts",
                            &[
                                ("w:ascii", slot_font),
                                ("w:hAnsi", slot_font),
                                ("w:eastAsia", family.unwrap_or(xml.chinese_font)),
                            ],
                        )?;
                        xml.empty("w:sz", &[("w:val", "21")])?;
                        xml.end("w:rPr")?;
                        xml.start("m:t", &[("xml:space", "preserve")])?;
                        xml.text(&sub_text)?;
                        xml.end("m:t")?;
                        xml.end("m:r")?;
                    }
                }
            }
            Self::Fraction {
                numerator,
                denominator,
            } => {
                xml.start("m:f", &[])?;
                omml_slot(xml, "m:num", numerator)?;
                omml_slot(xml, "m:den", denominator)?;
                xml.end("m:f")?;
            }
            Self::Radical { value, degree } => {
                xml.start("m:rad", &[])?;
                xml.start("m:radPr", &[])?;
                xml.empty(
                    "m:degHide",
                    &[("m:val", if degree.is_some() { "0" } else { "1" })],
                )?;
                xml.end("m:radPr")?;
                xml.start("m:deg", &[])?;
                if let Some(degree) = degree {
                    degree.write_omml(xml)?;
                }
                xml.end("m:deg")?;
                omml_slot(xml, "m:e", value)?;
                xml.end("m:rad")?;
            }
            Self::Script {
                base,
                subscript,
                superscript,
            } => {
                let atomic_base = is_compact_atomic_script_base(base);
                let name = match (subscript, superscript) {
                    (Some(_), Some(_)) => "m:sSubSup",
                    (Some(_), None) => "m:sSub",
                    _ => "m:sSup",
                };
                if atomic_base {
                    xml.start("m:box", &[])?;
                    xml.start("m:boxPr", &[])?;
                    xml.empty("m:noBreak", &[("m:val", "1")])?;
                    xml.end("m:boxPr")?;
                    xml.start("m:e", &[])?;
                }
                xml.start(name, &[])?;
                omml_slot(xml, "m:e", base)?;
                if let Some(value) = subscript {
                    omml_slot(xml, "m:sub", value)?;
                }
                if let Some(value) = superscript {
                    omml_slot(xml, "m:sup", value)?;
                }
                xml.end(name)?;
                if atomic_base {
                    xml.end("m:e")?;
                    xml.end("m:box")?;
                }
            }
            Self::Fenced {
                open,
                close,
                separator,
                children,
            } => {
                xml.start("m:d", &[])?;
                xml.start("m:dPr", &[])?;
                for (name, value) in [
                    ("m:begChr", open),
                    ("m:endChr", close),
                    ("m:sepChr", separator),
                ] {
                    xml.empty(name, &[("m:val", value)])?;
                }
                xml.end("m:dPr")?;
                for child in children {
                    omml_slot(xml, "m:e", child)?;
                }
                xml.end("m:d")?;
            }
            Self::Matrix { rows, columns } => {
                xml.start("m:m", &[])?;
                if !columns.is_empty(){
                    xml.start("m:mPr",&[])?;xml.start("m:mcs",&[])?;
                    for column in columns {
                        xml.start("m:mc",&[])?;xml.start("m:mcPr",&[])?;
                        xml.empty("m:count",&[("m:val","1")])?;xml.empty("m:mcJc",&[("m:val",column)])?;
                        xml.end("m:mcPr")?;xml.end("m:mc")?;
                    }
                    xml.end("m:mcs")?;xml.end("m:mPr")?;
                }
                for row in rows {
                    xml.start("m:mr", &[])?;
                    for cell in row {
                        omml_slot(xml, "m:e", cell)?;
                    }
                    xml.end("m:mr")?;
                }
                xml.end("m:m")?;
            }
            Self::Bar { value, over } => {
                xml.start("m:bar", &[])?;
                xml.start("m:barPr", &[])?;
                xml.empty("m:pos", &[("m:val", if *over { "top" } else { "bot" })])?;
                xml.end("m:barPr")?;
                omml_slot(xml, "m:e", value)?;
                xml.end("m:bar")?;
            }
            Self::Accent {value,character} => {
                xml.start("m:acc",&[])?;xml.start("m:accPr",&[])?;
                xml.empty("m:chr",&[("m:val",character)])?;xml.end("m:accPr")?;
                omml_slot(xml,"m:e",value)?;xml.end("m:acc")?;
            }
            Self::Limit {value,label,over} => {
                let name=if *over{"m:limUpp"}else{"m:limLow"};
                xml.start(name,&[])?;omml_slot(xml,"m:e",value)?;omml_slot(xml,"m:lim",label)?;xml.end(name)?;
            }
            Self::Space { em } => {
                xml.start("m:r", &[])?;
                xml.start("m:rPr", &[])?;
                xml.empty("m:nor", &[])?;
                xml.end("m:rPr")?;
                xml.start("w:rPr", &[])?;
                xml.empty(
                    "w:spacing",
                    &[("w:val", &((em * 10.5 - 2.625) * 20.0).round().to_string())],
                )?;
                xml.end("w:rPr")?;
                xml.start("m:t", &[("xml:space", "preserve")])?;
                xml.text("\u{a0}")?;
                xml.end("m:t")?;
                xml.end("m:r")?;
            }
        }
        Ok(())
    }
}

fn write_omml_trailing_punct_run(xml: &mut Xml, punct: &str) -> Result<()> {
    let body_sz = format!("{:.0}", xml.body_font_pt * 2.0);
    let slot_font = if punct.is_ascii() {
        xml.latin_font
    } else {
        xml.chinese_font
    };
    xml.start("m:r", &[])?;
    xml.start("m:rPr", &[])?;
    xml.empty("m:nor", &[])?;
    xml.empty("m:sty", &[("m:val", "p")])?;
    xml.end("m:rPr")?;
    xml.start("w:rPr", &[])?;
    xml.empty(
        "w:rFonts",
        &[
            ("w:ascii", slot_font),
            ("w:hAnsi", slot_font),
            ("w:eastAsia", xml.chinese_font),
        ],
    )?;
    xml.empty("w:sz", &[("w:val", &body_sz)])?;
    xml.end("w:rPr")?;
    xml.start("m:t", &[("xml:space", "preserve")])?;
    xml.text(punct)?;
    xml.end("m:t")?;
    xml.end("m:r")?;
    Ok(())
}

fn is_compact_atomic_script_base(base: &Math) -> bool {
    fn flat_leaf_count(node: &Math) -> Option<usize> {
        match node {
            Math::Token { text, .. } => Some(text.chars().count().max(1)),
            Math::Space { .. } => Some(1),
            Math::Row { children } => {
                let mut sum = 0usize;
                for c in children {
                    sum = sum.checked_add(flat_leaf_count(c)?)?;
                    if sum > 8 {
                        return None;
                    }
                }
                Some(sum)
            }
            Math::Fraction { numerator, denominator } => {
                let n = flat_leaf_count(numerator)?;
                let d = flat_leaf_count(denominator)?;
                (n + d <= 6).then_some(n.max(d) + 1)
            }
            Math::Radical { value, degree } => {
                let v = flat_leaf_count(value)?;
                let d = degree.as_deref().map_or(Some(0), flat_leaf_count)?;
                (v + d <= 6).then_some(v + d + 1)
            }
            Math::Script { base, subscript, superscript } => {
                let b = flat_leaf_count(base)?;
                let sub = subscript.as_deref().map_or(Some(0), flat_leaf_count)?;
                let sup = superscript.as_deref().map_or(Some(0), flat_leaf_count)?;
                (b + sub + sup <= 6).then_some(b + sub + sup)
            }
            Math::Fenced { children, .. } => {
                let mut sum = 2usize;
                for c in children {
                    sum = sum.checked_add(flat_leaf_count(c)?)?;
                    if sum > 8 {
                        return None;
                    }
                }
                Some(sum)
            }
            _ => None,
        }
    }
    match base {
        Math::Fenced { open, close, .. }
            if matches!((open.as_str(), close.as_str()), ("(", ")") | ("[", "]")) =>
        {
            flat_leaf_count(base).is_some_and(|n| n <= 8)
        }
        Math::Row { children } if (3..=5).contains(&children.len()) => {
            let open = matches!(children.first(), Some(Math::Token { text, .. }) if matches!(text.as_str(), "(" | "["));
            let close = matches!(children.last(), Some(Math::Token { text, .. }) if matches!(text.as_str(), ")" | "]"));
            open && close && flat_leaf_count(base).is_some_and(|n| n <= 8)
        }
        _ => false,
    }
}

fn is_han_char(character: char) -> bool {
    matches!(
        character as u32,
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x323af
    )
}

fn split_han_runs(text: &str) -> Vec<(String, bool)> {
    let mut runs: Vec<(String, bool)> = Vec::new();
    for character in text.chars() {
        let han = is_han_char(character);
        if let Some((last, last_han)) = runs.last_mut()
            && *last_han == han
        {
            last.push(character);
        } else {
            runs.push((character.to_string(), han));
        }
    }
    runs
}

fn mathml_operator(xml: &mut Xml, text: &str) -> Result<()> {
    xml.start("mo", &[("stretchy", "true")])?;
    xml.text(text)?;
    xml.end("mo")?;
    Ok(())
}

fn omml_slot(xml: &mut Xml, name: &str, value: &Math) -> Result<()> {
    xml.start(name, &[])?;
    value.write_omml(xml)?;
    xml.end(name)?;
    Ok(())
}

fn math_length(value:&str)->Result<f64>{
    let (number,factor)=if let Some(n)=value.strip_suffix("em"){(n,1.)}else if let Some(n)=value.strip_suffix("ex"){(n,0.5)}else if let Some(n)=value.strip_suffix("pt"){(n,1./10.5)}else if let Some(n)=value.strip_suffix("px"){(n,0.75/10.5)}else if value=="0"{("0",1.)}else{return Err(RenderError::Unsupported(format!("公式长度单位 {value}")));};
    let n=number.parse::<f64>().ok().map(|n|n*factor).filter(|n|n.is_finite()&&n.abs()<=32.).ok_or_else(||RenderError::Invalid(format!("公式长度无效 {value}")))?;
    Ok(n)
}

/// Validate with exactly the parser and native OfficeMath writer used by export.
/// Does not rewrite source content or touch a workspace.
pub fn validate_formula_html(source:&str)->Result<usize>{
    fn walk(node:&math_bank_core::export_tree::Node,count:&mut usize)->Result<()>{
        if node.tag=="math" {
            let value=parse_mathml(&node.serialize())?;
            value.write_omml(&mut Xml::fragment())?;
            *count+=1;
        }else{for child in node.children.iter().filter_map(math_bank_core::export_tree::Tree::element){walk(child,count)?;}}
        Ok(())
    }
    let mut count=0;walk(&math_bank_core::export_tree::parse(source),&mut count)?;Ok(count)
}

#[derive(Default)]
struct ParsedNode {
    tag: String,
    attributes: BTreeMap<String, String>,
    text: String,
    children: Vec<ParsedNode>,
}

pub fn parse_mathml(source: &str) -> Result<Math> {
    if source.len() > 1024 * 1024 {
        return Err(RenderError::Invalid("公式源超过1MiB".into()));
    }
    let mut reader = Reader::from_str(source);
    let mut stack = vec![ParsedNode::default()];
    loop {
        let event = reader.read_event()?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                if stack.len() > 64 {
                    return Err(RenderError::Invalid("公式嵌套超过64层".into()));
                }
                let tag = String::from_utf8_lossy(element.local_name().as_ref()).into_owned();
                let mut attributes = BTreeMap::new();
                for attribute in element.attributes() {
                    let attribute =
                        attribute.map_err(|error| RenderError::Invalid(error.to_string()))?;
                    let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
                    let value = attribute
                        .decode_and_unescape_value(reader.decoder())?
                        .into_owned();
                    if key == "form" {
                        if tag != "mo" {
                            return Err(RenderError::Invalid("MathML form 仅适用于 mo 运算符".into()));
                        }
                        OperatorForm::parse(&value)?;
                        attributes.insert(key, value);
                        continue;
                    }
                    if key == "stretchy" {
                        if tag == "mo" && matches!(value.as_str(), "true" | "false") {
                            attributes.insert(key, value);
                        }
                        continue;
                    }
                    if key.starts_with("xmlns")
                        || matches!(
                            key.as_str(),
                            "display" | "data-math-role" | "encoding" | "class"
                        )
                    {
                        continue;
                    }
                    if !matches!(
                        key.as_str(),
                        "mathvariant" | "open" | "close" | "separators" | "width"
                        | "accent" | "accentunder" | "fence" | "separator" | "columnalign"
                        | "rowalign" | "columnspacing" | "rowspacing" | "displaystyle"
                        | "scriptlevel" | "lspace" | "rspace" | "height" | "depth" | "voffset"
                    ) {
                        return Err(RenderError::Unsupported(format!("MathML属性 {key}")));
                    }
                    attributes.insert(key, value);
                }
                for key in ["fence","separator","accent","accentunder","displaystyle"] {
                    if attributes.get(key).is_some_and(|v|!matches!(v.as_str(),"true"|"false")){return Err(RenderError::Invalid(format!("MathML {key} 须为 true/false")));}
                }
                for key in ["lspace","rspace","height","depth","voffset","columnspacing","rowspacing"] {
                    if let Some(value)=attributes.get(key) {for length in value.split_whitespace(){math_length(length)?;}}
                }
                if let Some(level)=attributes.get("scriptlevel") {
                    if level.parse::<i8>().ok().is_none_or(|n| !(-8..=8).contains(&n)){return Err(RenderError::Invalid("公式 scriptlevel 无效".into()));}
                }
                let node = ParsedNode {
                    tag,
                    attributes,
                    ..Default::default()
                };
                if empty {
                    stack.last_mut().unwrap().children.push(node);
                } else {
                    stack.push(node);
                }
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err(RenderError::Invalid("公式结束标记无效".into()));
                }
                let node = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(node);
            }
            Event::Text(value) => stack.last_mut().unwrap().text.push_str(
                &value
                    .xml_content()
                    .map_err(|error| RenderError::Invalid(error.to_string()))?,
            ),
            Event::GeneralRef(value) => {
                let reference = format!(
                    "&{};",
                    value
                        .decode()
                        .map_err(|error| RenderError::Invalid(error.to_string()))?
                );
                let unescaped = quick_xml::escape::unescape(&reference)
                    .map_err(|error| RenderError::Invalid(error.to_string()))?;
                stack.last_mut().unwrap().text.push_str(&unescaped);
            }
            Event::Eof => break,
            Event::Decl(_) | Event::Comment(_) => {}
            _ => return Err(RenderError::Unsupported("公式声明、CDATA或处理指令".into())),
        }
    }
    if stack.len() != 1
        || stack[0].children.len() != 1
        || !stack[0].text.trim().is_empty()
        || stack[0].children[0].tag != "math"
    {
        return Err(RenderError::Invalid(
            "需要一个完整的MathML math根节点".into(),
        ));
    }
    let result = convert(&stack[0].children[0], None)?;
    result.validate(0)?;
    Ok(result)
}

fn convert(node: &ParsedNode, inherited: Option<MathStyle>) -> Result<Math> {
    let style = match node.attributes.get("mathvariant").map(String::as_str) {
        Some("normal") => Some(MathStyle::Upright),
        Some("italic") => Some(MathStyle::Italic),
        None => inherited,
        Some(value) => return Err(RenderError::Unsupported(format!("mathvariant={value}"))),
    };
    let children = || {
        node.children
            .iter()
            .filter(|child| !matches!(child.tag.as_str(), "annotation" | "annotation-xml"))
            .map(|child| convert(child, style))
            .collect::<Result<Vec<_>>>()
    };
    let arity = |count| {
        if node.children.len() == count {
            Ok(())
        } else {
            Err(RenderError::Invalid(format!(
                "{}需要{count}个子项",
                node.tag
            )))
        }
    };
    let child = |index: usize| convert(&node.children[index], style).map(Box::new);
    match node.tag.as_str() {
        "mi" | "mn" | "mo" | "mtext" | "ms" => {
            if !node.children.is_empty() {
                return Err(RenderError::Invalid("公式符号含有子结构".into()));
            }
            let role = match node.tag.as_str() {
                "mi" => MathTokenKind::Identifier,
                "mn" => MathTokenKind::Number,
                "mo" => MathTokenKind::Operator,
                _ => MathTokenKind::Text,
            };
            Ok(Math::Token {
                text: node.text.replace('⟂', "⊥"),
                style: style.unwrap_or(if node.tag == "mi" && node.text.chars().count() == 1 && !crate::fonts::upright_text_symbol(&node.text) {
                    MathStyle::Italic
                } else {
                    MathStyle::Upright
                }),
                role,
                form: node.attributes.get("form").map(|value| OperatorForm::parse(value)).transpose()?,
                stretchy: if role == MathTokenKind::Operator {
                    node.attributes.get("stretchy").and_then(|v| match v.as_str() {
                        "true" => Some(true),
                        "false" => Some(false),
                        _ => None,
                    })
                } else {
                    None
                },
            })
        }
        "math" | "mrow" | "mstyle" | "mtd" | "semantics" | "mpadded" => {
            if !node.text.trim().is_empty() {
                return Err(RenderError::Unsupported("公式容器中的裸文本".into()));
            }
            if node.tag=="mpadded" {if let Some(width)=node.attributes.get("width"){math_length(width)?;}}
            // TeX padding wrappers are presentation hints; native Word limits
            // center and size labels themselves. Keep all editable children.
            if node.tag == "mrow" && node.children.first().is_some_and(|n| n.tag == "mo" && n.text.trim() == "{")
                && node.children.get(1).is_some_and(|n| n.tag == "mtable")
                && (node.children.len() == 2 || node.children.len() == 3 && node.children[2].tag == "mo"
                    && matches!(node.children[2].text.trim(), ","|"，"|"."|"．"|"。"|";"|"；")) {
                let cases = Math::Fenced { open: "{".into(), close: String::new(), separator: String::new(), children: vec![convert(&node.children[1],style)?] };
                return if let Some(mark) = node.children.get(2) { Ok(Math::Row { children: vec![cases,convert(mark,style)?] }) } else { Ok(cases) };
            }
            if node.tag=="mrow" && node.children.first().is_some_and(|n|n.tag=="mo"&&n.attributes.get("fence").is_some_and(|v|v=="true")) {
                let first=&node.children[0];let last=node.children.last().unwrap();
                let explicit_fixed = first.attributes.get("stretchy").map(String::as_str) == Some("false")
                    || last.attributes.get("stretchy").map(String::as_str) == Some("false");
                let pair=!explicit_fixed && matches!((first.text.as_str(),last.text.as_str()),("(",")")|("[","]")|("{","}")|("|","|")|("∥","∥"));
                let case=node.children.len()==2&&first.text=="{"&&last.tag=="mtable";
                if pair||case {
                    let end=node.children.len()-usize::from(pair);
                    let values=node.children[1..end].iter().map(|n|convert(n,style)).collect::<Result<Vec<_>>>()?;
                    return Ok(Math::Fenced{open:first.text.clone(),close:if pair{last.text.clone()}else{String::new()},separator:String::new(),children:vec![Math::Row{children:values}]});
                }
            }
            Ok(Math::Row { children: children()? })
        }
        "mfrac" => {
            arity(2)?;
            Ok(Math::Fraction {
                numerator: child(0)?,
                denominator: child(1)?,
            })
        }
        "msqrt" => Ok(Math::Radical {
            value: Box::new(Math::Row {
                children: children()?,
            }),
            degree: None,
        }),
        "mroot" => {
            arity(2)?;
            Ok(Math::Radical {
                value: child(0)?,
                degree: Some(child(1)?),
            })
        }
        "msup" | "msub" => {
            arity(2)?;
            Ok(Math::Script {
                base: child(0)?,
                subscript: if node.tag == "msub" {
                    Some(child(1)?)
                } else {
                    None
                },
                superscript: if node.tag == "msup" {
                    Some(child(1)?)
                } else {
                    None
                },
            })
        }
        "msubsup" => {
            arity(3)?;
            Ok(Math::Script {
                base: child(0)?,
                subscript: Some(child(1)?),
                superscript: Some(child(2)?),
            })
        }
        "mfenced" => Ok(Math::Fenced {
            open: node.attributes.get("open").cloned().unwrap_or("(".into()),
            close: node.attributes.get("close").cloned().unwrap_or(")".into()),
            separator: node
                .attributes
                .get("separators")
                .cloned()
                .unwrap_or(",".into()),
            children: children()?,
        }),
        "mtable" => {
            let mut rows = Vec::new();
            for row in &node.children {
                if row.tag != "mtr" || row.children.iter().any(|cell| cell.tag != "mtd") {
                    return Err(RenderError::Invalid("矩阵行列标记无效".into()));
                }
                rows.push(
                    row.children
                        .iter()
                        .map(|cell| convert(cell, style))
                        .collect::<Result<Vec<_>>>()?,
                );
            }
            let width=rows.first().map_or(0,Vec::len);
            let specified=node.attributes.get("columnalign").map(|v|v.split_whitespace().collect::<Vec<_>>()).unwrap_or_default();
            let has_explicit_align = !specified.is_empty()
                || node.children.iter().any(|row| {
                    row.children.first().and_then(|cell| cell.attributes.get("columnalign")).is_some()
                });
            let mut columns=vec![];
            for index in 0..width {
                let fallback=specified.get(index).or_else(||specified.last()).copied().unwrap_or("center");
                let mut alignment=None;
                for row in &node.children {
                    let value=row.children.get(index).and_then(|cell|cell.attributes.get("columnalign")).map(String::as_str).unwrap_or(fallback);
                    if !matches!(value,"left"|"center"|"right") {return Err(RenderError::Unsupported(format!("矩阵列对齐 {value}")));}
                    if alignment.is_some_and(|v|v!=value){return Err(RenderError::Unsupported("同列单元格使用不同对齐".into()));}
                    alignment=Some(value);
                }
                columns.push(alignment.unwrap_or(fallback).to_owned());
            }
            if width == 1
                && rows.len() >= 2
                && rows.iter().all(|row| row.len() == 1)
                && columns.first().map(String::as_str) != Some("right")
            {
                let extracted: Vec<Option<(Math, Math)>> = rows
                    .iter()
                    .map(|row| extract_trailing_equation_label(&row[0]))
                    .collect();
                let labeled_count = extracted.iter().filter(|item| item.is_some()).count();
                if labeled_count >= 2 {
                    let first_col_align = if has_explicit_align {
                        columns[0].clone()
                    } else {
                        "left".to_owned()
                    };
                    let split_rows = rows
                        .into_iter()
                        .zip(extracted)
                        .map(|(mut row, split)| match split {
                            Some((body, label)) => vec![body, label],
                            None => vec![row.remove(0), Math::Row { children: Vec::new() }],
                        })
                        .collect();
                    return Ok(Math::Matrix {
                        rows: split_rows,
                        columns: vec![first_col_align, "left".to_owned()],
                    });
                }
            }
            Ok(Math::Matrix { rows, columns })
        }
        "mover" | "munder" => {
            arity(2)?;
            let mark=&node.children[1];let over=node.tag=="mover";
            if mark.tag=="mo"&&matches!(mark.text.as_str(),"¯"|"‾"|"―"|"̅") {
                return Ok(Math::Bar{value:child(0)?,over});
            }
            let accent=node.attributes.get(if over{"accent"}else{"accentunder"}).map(String::as_str);
            let known=matches!(mark.text.as_str(),"˙"|"̇"|"."|"⋅"|"¨"|"̈"|"^"|"ˆ"|"̂"|"~"|"˜"|"̃"|"→"|"←"|"↔"|"⃗"|"ˇ"|"˘"|"´"|"`"|"⏞");
            if over && mark.tag=="mo" && (accent==Some("true") || accent.is_none()&&known) && mark.text.chars().count()==1 {
                return Ok(Math::Accent{value:child(0)?,character:mark.text.clone()});
            }
            Ok(Math::Limit{value:child(0)?,label:child(1)?,over})
        }
        "munderover" => {
            arity(3)?;
            Ok(Math::Limit{value:Box::new(Math::Limit{value:child(0)?,label:child(1)?,over:false}),label:child(2)?,over:true})
        }
        "mspace" => {
            let width = node.attributes.get("width").map_or("0em", String::as_str);
            let em = math_length(width)?;
            Ok(Math::Space { em })
        }
        _ => Err(RenderError::Unsupported(format!("MathML元素 {}", node.tag))),
    }
}

pub(crate) fn is_sign_operator(text: &str) -> bool {
    matches!(text.trim(), "−" | "-" | "+" | "±" | "∓")
}

pub(crate) fn is_prefix_trigger_operator(text: &str) -> bool {
    matches!(
        text.trim(),
        "=" | "≠" | "<" | ">" | "≤" | "≥" | "≈" | "≡" | "≌" | "∽" | "∝"
            | "+" | "−" | "-" | "×" | "÷" | "·" | "⋅" | "*" | "/" | "±" | "∓"
            | "," | "，" | ";" | "；" | ":" | "："
            | "→" | "⇒" | "⇔" | "↔"
            | "(" | "[" | "{" | "（" | "【" | "⟨"
            | "∵" | "∴"
    )
}

pub(crate) fn can_follow_unary_sign_operator(text: &str) -> bool {
    matches!(
        text.trim(),
        "(" | "[" | "{" | "（" | "【" | "⟨" | "|" | "∥"
            | "−" | "-" | "+" | "±" | "∓"
            | "∠" | "△"
    )
}

fn is_space_like_math(node: &Math) -> bool {
    match unwrap_single_row(node) {
        Math::Space { .. } => true,
        Math::Token { text, .. } => text.trim().is_empty(),
        _ => false,
    }
}

fn can_be_unary_operand(node: &Math) -> bool {
    match unwrap_single_row(node) {
        Math::Space { .. } => false,
        Math::Token {
            role: MathTokenKind::Operator,
            text,
            ..
        } => can_follow_unary_sign_operator(text),
        Math::Token { text, .. } => !text.trim().is_empty(),
        Math::Row { children } => !children.is_empty(),
        _ => true,
    }
}

fn is_preceded_by_prefix_trigger(children: &[Math], idx: usize) -> bool {
    let prev_idx = (0..idx).rev().find(|&j| !is_space_like_math(&children[j]));
    let Some(p) = prev_idx else {
        return true;
    };
    match unwrap_single_row(&children[p]) {
        Math::Token {
            role: MathTokenKind::Operator,
            text,
            ..
        } => {
            if is_prefix_trigger_operator(text) {
                true
            } else if matches!(text.trim(), "|" | "∥") {
                is_preceded_by_prefix_trigger(children, p)
            } else {
                false
            }
        }
        _ => false,
    }
}

fn is_unary_sign_at(children: &[Math], idx: usize) -> bool {
    let Math::Token {
        text,
        role: MathTokenKind::Operator,
        form,
        ..
    } = &children[idx]
    else {
        return false;
    };
    if !is_sign_operator(text) {
        return false;
    }
    if let Some(explicit) = form {
        return *explicit == OperatorForm::Prefix;
    }
    let has_operand = (idx + 1..children.len())
        .find(|&j| !is_space_like_math(&children[j]))
        .is_some_and(|j| can_be_unary_operand(&children[j]));
    has_operand && is_preceded_by_prefix_trigger(children, idx)
}

fn unwrap_transparent_row(mut value: &Math) -> &[Math] {
    loop {
        match value {
            Math::Row { children } if children.len() == 1 => value = &children[0],
            Math::Row { children } => return children,
            _ => return std::slice::from_ref(value),
        }
    }
}

fn unwrap_single_row(mut value: &Math) -> &Math {
    while let Math::Row { children } = value {
        if children.len() == 1 {
            value = &children[0];
        } else {
            break;
        }
    }
    value
}

fn is_enclosed_equation_label(text: &str) -> bool {
    let mut chars = text.trim().chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(c), None)
            if ('\u{2460}'..='\u{2473}').contains(&c) || ('\u{2474}'..='\u{2487}').contains(&c)
    )
}

fn is_label_digits(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 2
        && trimmed.starts_with(|c: char| ('1'..='9').contains(&c))
        && trimmed.bytes().all(|b| b.is_ascii_digit())
}

fn is_horizontal_separator(item: &Math) -> bool {
    match unwrap_single_row(item) {
        Math::Space { em } => *em > 0.0,
        Math::Token { text, .. } => !text.is_empty() && text.chars().all(char::is_whitespace),
        _ => false,
    }
}

fn is_explicit_label_gap(item: &Math) -> bool {
    match unwrap_single_row(item) {
        Math::Space { em } => *em >= 0.25,
        Math::Token { text, .. } => !text.is_empty() && text.chars().all(char::is_whitespace),
        _ => false,
    }
}

fn has_semantic_math(items: &[Math]) -> bool {
    items.iter().any(|item| match item {
        Math::Space { .. } => false,
        Math::Token { text, .. } => text.chars().any(|c| !c.is_whitespace()),
        Math::Row { children } => has_semantic_math(children),
        _ => true,
    })
}

fn is_trailing_punctuation(item: &Math) -> bool {
    matches!(
        unwrap_single_row(item),
        Math::Token { text, form: None, .. }
            if matches!(text.trim(), "," | "，" | ";" | "；")
    )
}

fn parse_paren_number_token(text: &str) -> Option<(bool, String)> {
    let trimmed = text.trim();
    if let Some(inner) = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        if is_label_digits(inner) {
            return Some((false, inner.trim().to_owned()));
        }
    }
    if let Some(inner) = trimmed.strip_prefix('（').and_then(|s| s.strip_suffix('）')) {
        if is_label_digits(inner) {
            return Some((true, inner.trim().to_owned()));
        }
    }
    None
}

fn match_three_item_paren_label(open: &Math, num: &Math, close: &Math) -> Option<Vec<Math>> {
    let Math::Token {
        text: open_text,
        role: open_role,
        form: open_form,
        stretchy: open_stretchy,
        ..
    } = unwrap_single_row(open)
    else {
        return None;
    };
    let Math::Token { text: num_text, .. } = unwrap_single_row(num) else {
        return None;
    };
    let Math::Token {
        text: close_text,
        role: close_role,
        form: close_form,
        stretchy: close_stretchy,
        ..
    } = unwrap_single_row(close)
    else {
        return None;
    };
    if !matches!((open_text.trim(), close_text.trim()), ("(", ")") | ("（", "）")) {
        return None;
    }
    if !matches!(open_form, None | Some(OperatorForm::Prefix))
        || !matches!(close_form, None | Some(OperatorForm::Postfix))
    {
        return None;
    }
    if !is_label_digits(num_text) {
        return None;
    }
    Some(vec![
        Math::Token {
            text: open_text.trim().to_owned(),
            style: MathStyle::Upright,
            role: *open_role,
            form: *open_form,
            stretchy: *open_stretchy,
        },
        Math::Token {
            text: num_text.trim().to_owned(),
            style: MathStyle::Upright,
            role: MathTokenKind::Number,
            form: None,
            stretchy: None,
        },
        Math::Token {
            text: close_text.trim().to_owned(),
            style: MathStyle::Upright,
            role: *close_role,
            form: *close_form,
            stretchy: *close_stretchy,
        },
    ])
}

fn match_single_paren_label(item: &Math) -> Option<Math> {
    match unwrap_single_row(item) {
        Math::Fenced {
            open,
            close,
            children,
            ..
        } if children.len() == 1
            && matches!((open.as_str(), close.as_str()), ("(", ")") | ("（", "）")) =>
        {
            let Math::Token { text, .. } = unwrap_single_row(&children[0]) else {
                return None;
            };
            if !is_label_digits(text) {
                return None;
            }
            Some(Math::Fenced {
                open: open.clone(),
                close: close.clone(),
                separator: String::new(),
                children: vec![Math::Token {
                    text: text.trim().to_owned(),
                    style: MathStyle::Upright,
                    role: MathTokenKind::Number,
                    form: None,
                    stretchy: None,
                }],
            })
        }
        Math::Token {
            text,
            role,
            form: None,
            stretchy,
            ..
        } => {
            let (fullwidth, digits) = parse_paren_number_token(text)?;
            let wrapped = if fullwidth {
                format!("（{digits}）")
            } else {
                format!("({digits})")
            };
            Some(Math::Token {
                text: wrapped,
                style: MathStyle::Upright,
                role: *role,
                form: None,
                stretchy: *stretchy,
            })
        }
        Math::Row { children } if children.len() == 3 => {
            match_three_item_paren_label(&children[0], &children[1], &children[2])
                .map(|nodes| Math::Row { children: nodes })
        }
        _ => None,
    }
}

/// Split trailing equation labels (`①`..`⑳`, `⑴`..`⒇`, or spaced `(1)`..`(99)`)
/// into a dedicated aligned second matrix column inside multi-row systems.
fn extract_trailing_equation_label(cell: &Math) -> Option<(Math, Math)> {
    let items = unwrap_transparent_row(cell);
    let mut end = items.len();
    while end > 0 && is_horizontal_separator(&items[end - 1]) {
        end -= 1;
    }
    let mut trailing_punct: Option<Math> = None;
    if end > 0 && is_trailing_punctuation(&items[end - 1]) {
        trailing_punct = Some(unwrap_single_row(&items[end - 1]).clone());
        end -= 1;
        while end > 0 && is_horizontal_separator(&items[end - 1]) {
            end -= 1;
        }
    }
    if end < 2 {
        return None;
    }
    let enclosed_label = match unwrap_single_row(&items[end - 1]) {
        Math::Token {
            text,
            role,
            form: None,
            stretchy,
            ..
        } if is_enclosed_equation_label(text) => Some((
            end - 1,
            vec![Math::Token {
                text: text.trim().to_owned(),
                style: MathStyle::Upright,
                role: *role,
                form: None,
                stretchy: *stretchy,
            }],
        )),
        _ => None,
    };
    let (label_start, mut label_children, require_explicit_gap) = if let Some((idx, nodes)) = enclosed_label {
        (idx, nodes, false)
    } else if let Some(node) = match_single_paren_label(&items[end - 1]) {
        (end - 1, vec![node], true)
    } else if end >= 4 {
        let nodes = match_three_item_paren_label(&items[end - 3], &items[end - 2], &items[end - 1])?;
        (end - 3, nodes, true)
    } else {
        return None;
    };
    let mut body_end = label_start;
    let mut has_explicit_gap = false;
    while body_end > 0 && is_horizontal_separator(&items[body_end - 1]) {
        has_explicit_gap |= is_explicit_label_gap(&items[body_end - 1]);
        body_end -= 1;
    }
    if require_explicit_gap && !has_explicit_gap {
        return None;
    }
    let body_slice = &items[..body_end];
    if !has_semantic_math(body_slice) {
        return None;
    }
    if let Some(punct) = trailing_punct {
        label_children.push(punct);
    }
    Some((
        Math::Row {
            children: body_slice.to_vec(),
        },
        Math::Row {
            children: label_children,
        },
    ))
}
