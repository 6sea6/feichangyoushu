//! MathML converter ported from latex2mathml 3.81.1 converter.py (MIT).
//! See vendor/LICENSE.latex2mathml-MIT and PORTING.md for the pinned upstream.

use super::LatexError;
use super::walker::{Macros, Node};
use super::{commands as c, symbols::convert_symbol, walker};

type Font = (String, bool);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub tag: String,
    pub attributes: Vec<(String, String)>,
    pub text: Option<String>,
    pub children: Vec<Element>,
}

impl Element {
    pub fn new(tag: impl Into<String>) -> Self {
        Self {
            tag: tag.into(),
            ..Self::default()
        }
    }

    fn with_attributes(tag: &str, attributes: &[(&str, &str)]) -> Self {
        let mut element = Self::new(tag);
        for (key, value) in attributes {
            element.set(key, *value);
        }
        element
    }

    fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        if let Some((_, old)) = self.attributes.iter_mut().find(|(name, _)| name == key) {
            *old = value;
        } else {
            self.attributes.push((key.to_owned(), value));
        }
    }

    fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    pub fn serialize(&self) -> String {
        let mut output = String::new();
        self.serialize_into(&mut output);
        output
    }

    fn serialize_into(&self, output: &mut String) {
        output.push('<');
        output.push_str(&self.tag);
        for (key, value) in &self.attributes {
            output.push(' ');
            output.push_str(key);
            output.push_str("=\"");
            // Upstream applies saxutils.unescape *after* ElementTree serialization.
            // Ampersands, angle brackets and numeric entity spelling therefore survive.
            for character in value.chars() {
                match character {
                    '"' => output.push_str("&quot;"),
                    '\n' => output.push_str("&#10;"),
                    '\t' => output.push_str("&#09;"),
                    '\r' => output.push_str("&#13;"),
                    character => output.push(character),
                }
            }
            output.push('"');
        }
        if self.children.is_empty() && self.text.as_deref().unwrap_or_default().is_empty() {
            output.push_str(" />");
            return;
        }
        output.push('>');
        if let Some(text) = &self.text {
            output.push_str(text);
        }
        for child in &self.children {
            child.serialize_into(output);
        }
        output.push_str("</");
        output.push_str(&self.tag);
        output.push('>');
    }
}

pub struct Converter {
    pub xmlns: String,
    pub display: String,
    pub equation_counter: usize,
    pub macros: Macros,
}

impl Default for Converter {
    fn default() -> Self {
        Self::new("http://www.w3.org/1998/Math/MathML", "inline")
    }
}

impl Converter {
    pub fn new(xmlns: &str, display: &str) -> Self {
        Self {
            xmlns: xmlns.into(),
            display: display.into(),
            equation_counter: 0,
            macros: Macros::default(),
        }
    }

    pub fn reset(&mut self) {
        self.equation_counter = 0;
        self.macros.clear();
    }

    pub fn convert(&mut self, latex: &str) -> Result<String, LatexError> {
        super::on_worker(|| Ok(self.convert_to_element(latex)?.serialize()))
    }

    pub fn convert_in(&mut self, latex: &str, parent: &mut Element) -> Result<String, LatexError> {
        super::on_worker(|| Ok(self.convert_to_element_in(latex, parent)?.serialize()))
    }

    pub fn convert_to_element_in<'parent>(
        &mut self,
        latex: &str,
        parent: &'parent mut Element,
    ) -> Result<&'parent mut Element, LatexError> {
        let identity = parent.children.len();
        parent.children.push(Element::with_attributes(
            "math",
            &[("xmlns", &self.xmlns), ("display", &self.display)],
        ));
        parent.children[identity]
            .children
            .push(Element::new("mrow"));
        super::on_worker(|| {
            let nodes = walker::walk(latex, &self.display, &mut self.macros)?;
            self.convert_group(&nodes, &mut parent.children[identity].children[0], None)
        })?;
        Ok(&mut parent.children[identity])
    }

    pub fn convert_to_element(&mut self, latex: &str) -> Result<Element, LatexError> {
        super::on_worker(|| {
            let nodes = walker::walk(latex, &self.display, &mut self.macros)?;
            self.convert_nodes(&nodes)
        })
    }

    pub fn convert_nodes(&mut self, nodes: &[Node]) -> Result<Element, LatexError> {
        super::on_worker(|| self.convert_nodes_inner(nodes))
    }

    fn convert_nodes_inner(&mut self, nodes: &[Node]) -> Result<Element, LatexError> {
        let mut math = Element::with_attributes(
            "math",
            &[("xmlns", &self.xmlns), ("display", &self.display)],
        );
        let mut row = Element::new("mrow");
        self.convert_group(nodes, &mut row, None)?;
        math.children.push(row);
        Ok(math)
    }

    fn convert_group(
        &mut self,
        nodes: &[Node],
        parent: &mut Element,
        font: Option<&Font>,
    ) -> Result<(), LatexError> {
        let mut font = font.cloned();
        for (index, node) in nodes.iter().enumerate() {
            let token = node.token.as_str();
            if c::mstyle_sizes().contains_key(token) || c::styles().contains_key(token) {
                let remainder = Node {
                    token: token.into(),
                    children: Some(nodes[index + 1..].to_vec()),
                    ..Node::default()
                };
                self.convert_command(&remainder, parent, font.as_ref())?;
                break;
            } else if token == c::UNICODE {
                let code = node
                    .children
                    .as_ref()
                    .and_then(|children| children.first())
                    .map(|argument| {
                        if let Some(children) = &argument.children {
                            if !children.is_empty() {
                                return children
                                    .iter()
                                    .map(|child| child.token.as_str())
                                    .collect::<String>();
                            }
                        }
                        argument.token.clone()
                    })
                    .unwrap_or_default();
                parent.children.push(
                    Element::new("mi").with_text(format!("&#x{};", code.trim_start_matches('x'))),
                );
            } else if token == c::RULE {
                let width = node_attribute(node, "width")?;
                let height = node_attribute(node, "height")?;
                parent.children.push(Element::with_attributes(
                    "mspace",
                    &[
                        ("mathbackground", "black"),
                        ("width", width),
                        ("height", height),
                    ],
                ));
            } else if c::conversion_map().contains_key(token)
                || [c::MOD, c::PMOD, c::POD].contains(&token)
            {
                self.convert_command(node, parent, font.as_ref())?;
            } else if c::has_local_font(token) && node.children.is_some() {
                self.convert_group(
                    node.children.as_deref().unwrap(),
                    parent,
                    Some(&(token.into(), false)),
                )?;
            } else if token.starts_with(c::MATH) && node.children.is_some() {
                self.convert_group(node.children.as_deref().unwrap(), parent, font.as_ref())?;
            } else if c::has_global_font(token) {
                font = Some((token.into(), true));
            } else if node.children.is_none() {
                self.convert_symbol(node, parent, font.as_ref())?;
            } else {
                let mut row = Element::new("mrow");
                row.attributes = node.attributes.clone().unwrap_or_default();
                self.convert_group(node.children.as_deref().unwrap(), &mut row, font.as_ref())?;
                parent.children.push(row);
            }
        }
        Ok(())
    }

    fn convert_command(
        &mut self,
        node: &Node,
        parent: &mut Element,
        font: Option<&Font>,
    ) -> Result<(), LatexError> {
        let command = node.token.as_str();
        let mut wrapper = match command {
            c::SUBSTACK | c::SMALLMATRIX => {
                Some(Element::with_attributes("mstyle", &[("scriptlevel", "1")]))
            }
            c::CASES | c::LEFT => Some(Element::new("mrow")),
            c::DBINOM | c::DFRAC => Some(Element::with_attributes(
                "mstyle",
                &[("displaystyle", "true"), ("scriptlevel", "0")],
            )),
            c::HPHANTOM => Some(Element::with_attributes(
                "mpadded",
                &[("height", "0"), ("depth", "0")],
            )),
            c::VPHANTOM => Some(Element::with_attributes("mpadded", &[("width", "0")])),
            c::TBINOM | c::HBOX | c::MBOX | c::TFRAC => Some(Element::with_attributes(
                "mstyle",
                &[("displaystyle", "false"), ("scriptlevel", "0")],
            )),
            _ => None,
        };
        if let Some(wrapper) = wrapper.as_mut() {
            if command == c::CASES {
                wrapper.children.push(
                    Element::with_attributes(
                        "mo",
                        &[("stretchy", "true"), ("fence", "true"), ("form", "prefix")],
                    )
                    .with_text(entity(convert_symbol(c::LBRACE))),
                );
            }
            self.convert_command_body(node, wrapper, font)?;
            parent.children.push(wrapper.clone());
        } else {
            if [c::MOD, c::PMOD, c::POD].contains(&command) {
                parent
                    .children
                    .push(Element::with_attributes("mspace", &[("width", "1em")]));
            }
            self.convert_command_body(node, parent, font)?;
        }
        Ok(())
    }

    fn convert_command_body(
        &mut self,
        node: &Node,
        parent: &mut Element,
        font: Option<&Font>,
    ) -> Result<(), LatexError> {
        let command = node.token.as_str();
        let modifier = node.modifier.as_deref();
        let (tag, base_attributes) = c::conversion_map()
            .get(command)
            .ok_or_else(|| LatexError::new("KeyError", format!("'{command}'")))?;
        let mut element = Element::with_attributes(tag, base_attributes);
        if command != c::SKEW {
            for (key, value) in node.attributes.iter().flatten() {
                element.set(key, value);
            }
        }
        self.append_delimiter(node, parent, true)?;
        let (mut alignment, column_lines) = alignment_and_lines(node.alignment.as_deref());
        if let Some(lines) = column_lines.filter(|value| !value.is_empty()) {
            element.set("columnlines", lines);
        }
        if command == c::SUBSUP
            && node
                .children
                .as_ref()
                .and_then(|children| children.first())
                .is_some_and(|child| child.token == c::GCD)
        {
            element.tag = "munderover".into();
        } else if command == c::SUPERSCRIPT
            && [Some(c::LIMITS), Some(c::OVERBRACE)].contains(&modifier)
        {
            element.tag = "mover".into();
        } else if command == c::SUBSCRIPT
            && [Some(c::LIMITS), Some(c::UNDERBRACE)].contains(&modifier)
        {
            element.tag = "munder".into();
        } else if command == c::SUBSUP
            && [Some(c::LIMITS), Some(c::OVERBRACE), Some(c::UNDERBRACE)].contains(&modifier)
        {
            element.tag = "munderover".into();
        } else if c::extensible_arrows().contains_key(command)
            && node
                .children
                .as_ref()
                .is_some_and(|children| children.len() == 2)
        {
            element.tag = "munderover".into();
        }
        let element_index = parent.children.len();
        parent.children.push(element);
        {
            let element = &mut parent.children[element_index];
            if c::LIMIT.contains(&command) {
                element.text = Some(command[1..].into());
            } else if [c::MOD, c::PMOD, c::BMOD].contains(&command) {
                element.text = Some("mod".into());
            } else if command == c::POD {
                // The empty mi in \pod is part of the upstream serialized tree.
            } else if let Some(arrow) = c::extensible_arrows().get(command) {
                let mut style = Element::with_attributes("mstyle", &[("scriptlevel", "0")]);
                style.children.push(Element::new("mo").with_text(*arrow));
                element.children.push(style);
            } else if [c::BRA, c::BRAKET].contains(&command) {
                element.children.push(
                    Element::with_attributes("mo", &[("stretchy", "false")]).with_text("&#x27E8;"),
                );
            } else if command == c::KET {
                element
                    .children
                    .push(Element::new("mo").with_text("&#x2223;"));
            } else if let Some(text) = &node.text {
                if command == c::MIDDLE {
                    element.text = Some(entity(convert_symbol(text)));
                } else if command != c::HBOX {
                    let text_element = if [
                        c::FBOX,
                        c::LLAP,
                        c::RLAP,
                        c::CLAP,
                        c::COLORBOX,
                        c::FCOLORBOX,
                    ]
                    .contains(&command)
                    {
                        element.children.push(Element::new("mtext"));
                        element.children.last_mut().unwrap()
                    } else {
                        element
                    };
                    text_element.text = Some(match command {
                        c::TAG => format!("({text})"),
                        c::TAGSTAR => text.clone(),
                        _ => text.replace(' ', "&#x000A0;"),
                    });
                    set_font(text_element, "mtext", font);
                }
            } else if let Some(delimiter) = node
                .delimiter
                .as_deref()
                .filter(|_| ![c::FRAC, c::GENFRAC].contains(&command))
            {
                if delimiter != "." {
                    element.text = Some(
                        convert_symbol(delimiter)
                            .map_or_else(|| delimiter.to_owned(), |code| entity(Some(code))),
                    );
                }
            }
        }
        if [c::MOD, c::PMOD].contains(&command) {
            parent
                .children
                .push(Element::with_attributes("mspace", &[("width", "0.333em")]));
        }
        if command == c::HBOX {
            if let Some(text) = &node.text {
                self.convert_hbox(text, parent, element_index, font)?;
            }
        }
        if let Some(children) = &node.children {
            if [c::LEFT, c::MOD, c::PMOD, c::POD].contains(&command) {
                self.convert_group(children, parent, font)?;
            } else {
                let element = &mut parent.children[element_index];
                if c::MATRICES.contains(&command) {
                    if command == c::CASES {
                        alignment = Some("l".into());
                    } else if [c::SPLIT, c::ALIGN, c::ALIGNSTAR].contains(&command) {
                        alignment = Some("rl".into());
                    }
                    self.convert_matrix(children, element, command, alignment.as_deref())?;
                } else if command == c::CFRAC {
                    for child in children {
                        let mut style = Element::with_attributes(
                            "mstyle",
                            &[("displaystyle", "false"), ("scriptlevel", "0")],
                        );
                        self.convert_group(std::slice::from_ref(child), &mut style, font)?;
                        element.children.push(style);
                    }
                } else if command == c::SIDESET {
                    if children.len() != 2 {
                        return Err(unpack_error(children.len()));
                    }
                    self.convert_group(&children[..1], element, font)?;
                    let mut fill = Element::with_attributes("mstyle", &[("scriptlevel", "0")]);
                    fill.children
                        .push(Element::with_attributes("mspace", &[("width", "-0.167em")]));
                    element.children.push(fill);
                    self.convert_group(&children[1..], element, font)?;
                } else if command == c::SKEW {
                    let child = children.first().ok_or_else(index_error)?;
                    let mut grandchildren = child.children.clone().ok_or_else(|| {
                        LatexError::new(
                            "TypeError",
                            "Value after * must be an iterable, not NoneType",
                        )
                    })?;
                    grandchildren.push(Node {
                        token: c::MKERN.into(),
                        attributes: node.attributes.clone(),
                        ..Node::default()
                    });
                    let new_node = Node {
                        token: child.token.clone(),
                        children: Some(vec![Node {
                            token: c::BRACES.into(),
                            children: Some(grandchildren),
                            ..Node::default()
                        }]),
                        ..Node::default()
                    };
                    self.convert_group(&[new_node], element, font)?;
                } else if c::extensible_arrows().contains_key(command) {
                    for child in children {
                        let mut padded = Element::with_attributes(
                            "mpadded",
                            &[
                                ("width", "+0.833em"),
                                ("lspace", "0.556em"),
                                ("voffset", "-.2em"),
                                ("height", "-.2em"),
                            ],
                        );
                        self.convert_group(std::slice::from_ref(child), &mut padded, font)?;
                        padded
                            .children
                            .push(Element::with_attributes("mspace", &[("depth", ".25em")]));
                        element.children.push(padded);
                    }
                } else {
                    self.convert_group(children, element, font)?;
                }
            }
        }
        let element = &mut parent.children[element_index];
        if let Some((text, attributes)) = c::diacritics().get(command) {
            element
                .children
                .push(Element::with_attributes("mo", attributes).with_text(*text));
        }
        if command == c::BRA {
            element
                .children
                .push(Element::new("mo").with_text("&#x2223;"));
        } else if [c::KET, c::BRAKET].contains(&command) {
            element.children.push(
                Element::with_attributes("mo", &[("stretchy", "false")]).with_text("&#x27E9;"),
            );
        }
        self.append_delimiter(node, parent, false)?;
        Ok(())
    }

    fn append_delimiter(
        &self,
        node: &Node,
        parent: &mut Element,
        prefix: bool,
    ) -> Result<(), LatexError> {
        let command = node.token.as_str();
        let size = if parent.attribute("displaystyle") == Some("false") || command == c::TBINOM {
            "1.2em"
        } else {
            "2.047em"
        };
        let pair = |left, right| if prefix { left } else { right };
        let mut attributes = Vec::new();
        let delimiter = match command {
            "\\pmatrix" | c::PMOD | c::POD => Some(pair("\\lparen", "\\rparen").to_owned()),
            c::BINOM | c::DBINOM | c::TBINOM => {
                attributes = vec![("minsize", size), ("maxsize", size)];
                Some(pair("\\lparen", "\\rparen").to_owned())
            }
            "\\bmatrix" => Some(pair("\\lbrack", "\\rbrack").to_owned()),
            "\\Bmatrix" => Some(pair("\\lbrace", "\\rbrace").to_owned()),
            "\\vmatrix" => Some("\\vert".into()),
            "\\Vmatrix" => Some("\\Vert".into()),
            c::FRAC | c::GENFRAC if node.delimiter.is_some() => {
                let delimiter = node
                    .delimiter
                    .as_ref()
                    .unwrap()
                    .chars()
                    .nth(usize::from(!prefix))
                    .ok_or_else(|| LatexError::new("IndexError", "string index out of range"))?;
                if delimiter == '.' {
                    None
                } else {
                    attributes = vec![("minsize", size), ("maxsize", size)];
                    Some(delimiter.to_string())
                }
            }
            _ => None,
        };
        if let Some(delimiter) = delimiter {
            parent.children.push(
                Element::with_attributes("mo", &attributes).with_text(
                    convert_symbol(&delimiter)
                        .map_or_else(|| delimiter.clone(), |code| entity(Some(code))),
                ),
            );
        } else if !prefix && command == c::SKEW && node.attributes.is_some() {
            parent.children.push(Element::with_attributes(
                "mspace",
                &[("width", &format!("-{}", node_attribute(node, "width")?))],
            ));
        }
        Ok(())
    }

    fn convert_hbox(
        &mut self,
        text: &str,
        parent: &mut Element,
        initial: usize,
        font: Option<&Font>,
    ) -> Result<(), LatexError> {
        let mut text_index = Some(initial);
        for (text, math) in separate_by_mode(text) {
            if !math {
                let index = match text_index.take() {
                    Some(index) => index,
                    None => {
                        let initial = &parent.children[initial];
                        parent.children.push(Element {
                            tag: initial.tag.clone(),
                            attributes: initial.attributes.clone(),
                            ..Element::default()
                        });
                        parent.children.len() - 1
                    }
                };
                let element = &mut parent.children[index];
                element.text = Some(text.replace(' ', "&#x000A0;"));
                set_font(element, "mtext", font);
            } else {
                let nodes = walker::walk(&text, "inline", &mut self.macros)?;
                let mut row = Element::new("mrow");
                self.convert_group(&nodes, &mut row, None)?;
                parent.children.push(row);
            }
        }
        Ok(())
    }

    fn convert_matrix(
        &mut self,
        nodes: &[Node],
        parent: &mut Element,
        command: &str,
        alignment: Option<&str>,
    ) -> Result<(), LatexError> {
        let mut row = None;
        let mut cell = None;
        let mut column_index = 0;
        let mut column_alignment = None;
        let mut max_columns = 0;
        let mut row_index = 0;
        let mut row_lines = Vec::new();
        let mut hfil = Vec::new();
        let numbered = command == c::ALIGN;
        let mut skip_number = false;
        for node in nodes {
            let current_row = *row.get_or_insert_with(|| {
                parent.children.push(Element::new("mtr"));
                parent.children.len() - 1
            });
            let cell_index = *cell.get_or_insert_with(|| {
                column_alignment = next_alignment(alignment, column_alignment, &mut column_index);
                parent.children[current_row]
                    .children
                    .push(matrix_cell(column_alignment));
                parent.children[current_row].children.len() - 1
            });
            match node.token.as_str() {
                c::BRACES => self.convert_group(
                    std::slice::from_ref(node),
                    &mut parent.children[current_row].children[cell_index],
                    None,
                )?,
                "&" => {
                    set_cell_alignment(
                        &mut parent.children[current_row].children[cell_index],
                        &hfil,
                    );
                    hfil.clear();
                    column_alignment =
                        next_alignment(alignment, column_alignment, &mut column_index);
                    let mut next = matrix_cell(column_alignment);
                    if [c::SPLIT, c::ALIGN, c::ALIGNSTAR].contains(&command)
                        && column_index % 2 == 0
                    {
                        next.children.push(Element::new("mi"));
                    }
                    parent.children[current_row].children.push(next);
                    cell = Some(parent.children[current_row].children.len() - 1);
                }
                c::DOUBLEBACKSLASH | c::CARRIAGERETURN => {
                    set_cell_alignment(
                        &mut parent.children[current_row].children[cell_index],
                        &hfil,
                    );
                    hfil.clear();
                    if numbered && !skip_number {
                        self.number_row(&mut parent.children[current_row]);
                    }
                    skip_number = false;
                    row_index += 1;
                    max_columns = max_columns.max(column_index);
                    column_index = 0;
                    column_alignment =
                        next_alignment(alignment, column_alignment, &mut column_index);
                    let mut next_row = Element::new("mtr");
                    next_row.children.push(matrix_cell(column_alignment));
                    parent.children.push(next_row);
                    row = Some(parent.children.len() - 1);
                    cell = Some(0);
                }
                c::NONUMBER | c::NOTAG => skip_number = true,
                c::HLINE => row_lines.push("solid"),
                c::HDASHLINE => row_lines.push("dashed"),
                c::HFIL => hfil.push(true),
                _ => {
                    if row_index > row_lines.len() {
                        row_lines.push("none");
                    }
                    hfil.push(false);
                    self.convert_group(
                        std::slice::from_ref(node),
                        &mut parent.children[current_row].children[cell_index],
                        None,
                    )?;
                }
            }
        }
        max_columns = max_columns.max(column_index);
        if row_lines.iter().any(|line| *line != "none") {
            parent.set("rowlines", row_lines.join(" "));
        }
        if let (Some(row_index), Some(cell_index)) = (row, cell) {
            if parent.children[row_index].children[cell_index]
                .children
                .is_empty()
            {
                parent.children.remove(row_index);
                row = None;
            }
        }
        if numbered && !skip_number {
            if let Some(row) = row {
                self.number_row(&mut parent.children[row]);
            }
        }
        if max_columns > 0 && [c::ALIGN, c::ALIGNSTAR].contains(&command) {
            parent.set(
                "columnspacing",
                std::iter::repeat_n(["0em", "2em"], max_columns / 2)
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        Ok(())
    }

    fn number_row(&mut self, row: &mut Element) {
        self.equation_counter += 1;
        let mut cell = Element::new("mtd");
        cell.children
            .push(Element::new("mtext").with_text(format!("({})", self.equation_counter)));
        row.children.push(cell);
    }

    fn convert_symbol(
        &self,
        node: &Node,
        parent: &mut Element,
        font: Option<&Font>,
    ) -> Result<(), LatexError> {
        let token = node.token.as_str();
        let symbol = convert_symbol(token);
        let mut attributes = node.attributes.clone().unwrap_or_default();
        let mut element = Element::new("mi");
        if token == walker::MULTIPRIMES {
            let count = node
                .text
                .as_deref()
                .unwrap_or("0")
                .trim()
                .parse::<i128>()
                .map_err(|_| {
                    LatexError::new(
                        "ValueError",
                        format!(
                            "invalid literal for int() with base 10: '{}'",
                            node.text.as_deref().unwrap_or("0")
                        ),
                    )
                })?;
            let count = usize::try_from(count.max(0)).map_err(|_| {
                LatexError::new(
                    "OverflowError",
                    "cannot fit 'int' into an index-sized integer",
                )
            })?;
            parent.children.push(Element {
                tag: "mi".into(),
                attributes,
                text: Some("&#x02032;".repeat(count)),
                children: Vec::new(),
            });
            return Ok(());
        }
        if token.chars().next().is_some_and(is_decimal_digit) {
            element.tag = "mn".into();
            element.text = Some(token.into());
            element.attributes = attributes;
            set_font(&mut element, "mn", font);
        } else if OPERATORS.contains(&token) {
            element.tag = "mo".into();
            element.attributes = attributes;
            element.text = Some(symbol.map_or_else(|| token.into(), |code| entity(Some(code))));
            if token == r"\|" {
                element.set("fence", "false");
            }
            if token == r"\smallint" {
                element.set("largeop", "false");
            }
            if ["(", ")", "[", "]", "|", r"\|", r"\{", r"\}", r"\surd"].contains(&token) {
                element.set("stretchy", "false");
                set_font(&mut element, "fence", font);
            } else {
                set_font(&mut element, "mo", font);
            }
        } else if symbol.is_some_and(|code| {
            u32::from_str_radix(code, 16).is_ok_and(|value| {
                (0x2200..=0x22ff).contains(&value) || (0x2190..=0x21ff).contains(&value)
            })
        }) || symbol == Some(".")
        {
            element.tag = "mo".into();
            element.attributes = attributes;
            element.text = Some(entity(symbol));
            set_font(&mut element, "mo", font);
        } else if [r"\ ", "~", c::NOBREAKSPACE, c::SPACE].contains(&token) {
            element.tag = "mtext".into();
            element.attributes = attributes;
            element.text = Some("&#x000A0;".into());
            set_font(&mut element, "mtext", font);
        } else if token == c::NOT {
            element = Element::with_attributes("mpadded", &[("width", "0")]);
            element
                .children
                .push(Element::new("mtext").with_text("&#x029F8;"));
        } else if let Some(text) = movable_limit_text(token) {
            element = Element::with_attributes("mo", &[("movablelimits", "true")]);
            for (key, value) in attributes {
                element.set(&key, value);
            }
            element.text = Some(text.into());
            set_font(&mut element, "mo", font);
        } else if [c::MATHSTRUT, c::STRUT].contains(&token) {
            element = Element::with_attributes("mpadded", &[("width", "0px")]);
            let mut phantom = Element::new("mphantom");
            phantom.children.push(
                Element::with_attributes("mo", &[("stretchy", "false")]).with_text("&#x00028;"),
            );
            element.children.push(phantom);
        } else if token == c::IDOTSINT {
            element.tag = "mrow".into();
            element.attributes = attributes;
            for text in ["&#x0222B;", "&#x022EF;", "&#x0222B;"] {
                element.children.push(Element::new("mo").with_text(text));
            }
        } else if [c::LATEX, c::TEX].contains(&token) {
            element = tex_logo(token == c::LATEX, font);
            element.attributes = attributes;
        } else if token.starts_with(c::OPERATORNAME) {
            element.tag = "mo".into();
            for prefix in [
                c::OPERATORNAMEWITHLIMITS,
                c::OPERATORNAMESTAR,
                c::OPERATORNAME,
            ] {
                if let Some(suffix) = token.strip_prefix(prefix) {
                    if prefix != c::OPERATORNAME {
                        element.set("movablelimits", "true");
                        for (key, value) in &attributes {
                            element.set(key, value);
                        }
                    } else {
                        element.attributes = std::mem::take(&mut attributes);
                    }
                    let mut characters: Vec<_> = suffix.chars().collect();
                    if !characters.is_empty() {
                        characters.remove(0);
                    }
                    characters.pop();
                    element.text = Some(characters.into_iter().collect());
                    break;
                }
            }
        } else {
            element.attributes = attributes;
            element.text = Some(if token.starts_with(c::BACKSLASH) {
                if let Some(code) = symbol {
                    entity(Some(code))
                } else if c::FUNCTIONS.contains(&token) {
                    token[1..].into()
                } else {
                    token.into()
                }
            } else {
                token.into()
            });
            set_font(&mut element, "mi", font);
        }
        parent.children.push(element);
        Ok(())
    }
}

fn entity(code: Option<&str>) -> String {
    format!("&#x{};", code.unwrap_or("None"))
}
fn index_error() -> LatexError {
    LatexError::new("IndexError", "tuple index out of range")
}
fn unpack_error(length: usize) -> LatexError {
    LatexError::new(
        "ValueError",
        if length < 2 {
            format!("not enough values to unpack (expected 2, got {length})")
        } else {
            "too many values to unpack (expected 2)".into()
        },
    )
}
fn node_attribute<'a>(node: &'a Node, key: &str) -> Result<&'a str, LatexError> {
    node.attributes
        .iter()
        .flatten()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
        .ok_or_else(|| LatexError::new("KeyError", format!("'{key}'")))
}
fn set_font(element: &mut Element, key: &str, font: Option<&Font>) {
    if let Some((command, global)) = font {
        if let Some(Some(variant)) = c::font(command, key, *global) {
            element.set("mathvariant", variant);
        }
    }
}
fn matrix_cell(alignment: Option<&str>) -> Element {
    match alignment {
        Some(alignment) => Element::with_attributes("mtd", &[("columnalign", alignment)]),
        None => Element::new("mtd"),
    }
}
fn next_alignment<'a>(
    alignment: Option<&str>,
    previous: Option<&'a str>,
    index: &mut usize,
) -> Option<&'a str> {
    let Some(alignment) = alignment.filter(|value| !value.is_empty()) else {
        return previous;
    };
    let character = alignment.chars().nth(*index % alignment.chars().count());
    *index += 1;
    match character {
        Some('r') => Some("right"),
        Some('l') => Some("left"),
        Some('c') => Some("center"),
        _ => None,
    }
}
fn set_cell_alignment(cell: &mut Element, hfil: &[bool]) {
    if hfil.len() > 1 && hfil.iter().any(|value| *value) {
        if hfil[0] && !hfil[hfil.len() - 1] {
            cell.set("columnalign", "right");
        } else if !hfil[0] && hfil[hfil.len() - 1] {
            cell.set("columnalign", "left");
        }
    }
}
fn alignment_and_lines(alignment: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(alignment) = alignment else {
        return (None, None);
    };
    if !alignment.contains('|') {
        return (Some(alignment.into()), None);
    }
    let mut columns = String::new();
    let mut lines = Vec::new();
    for character in alignment.chars() {
        if character == '|' {
            lines.push("solid");
        } else {
            columns.push(character);
        }
        if columns.chars().count() as isize - lines.len() as isize == 2 {
            lines.push("none");
        }
    }
    (Some(columns), Some(lines.join(" ")))
}
fn separate_by_mode(text: &str) -> Vec<(String, bool)> {
    let mut output = Vec::new();
    let mut string = String::new();
    let mut math = false;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '$' => {
                output.push((std::mem::take(&mut string), math));
                math = !math;
            }
            '\\' if characters.peek() == Some(&'$') => {
                string.push_str("\\$");
                characters.next();
            }
            '\\' if characters.peek().is_none() || characters.peek() == Some(&'\\') => {}
            character => string.push(character),
        }
    }
    if !string.is_empty() {
        output.push((string, math));
    }
    output
}
fn tex_logo(latex: bool, font: Option<&Font>) -> Element {
    let mut row = Element::new("mrow");
    if latex {
        let mut l = Element::new("mi").with_text("L");
        set_font(&mut l, "mi", font);
        row.children.push(l);
        row.children
            .push(Element::with_attributes("mspace", &[("width", "-.325em")]));
        let mut padded = Element::with_attributes(
            "mpadded",
            &[
                ("height", "+.21ex"),
                ("depth", "-.21ex"),
                ("voffset", "+.21ex"),
            ],
        );
        let mut style =
            Element::with_attributes("mstyle", &[("displaystyle", "false"), ("scriptlevel", "1")]);
        let mut a_row = Element::new("mrow");
        let mut a = Element::new("mi").with_text("A");
        set_font(&mut a, "mi", font);
        a_row.children.push(a);
        style.children.push(a_row);
        padded.children.push(style);
        row.children.push(padded);
        row.children
            .push(Element::with_attributes("mspace", &[("width", "-.17em")]));
    }
    let mut t = Element::new("mi").with_text("T");
    set_font(&mut t, "mi", font);
    row.children.push(t);
    row.children
        .push(Element::with_attributes("mspace", &[("width", "-.14em")]));
    let mut padded = Element::with_attributes(
        "mpadded",
        &[
            ("height", "-.5ex"),
            ("depth", "+.5ex"),
            ("voffset", "-.5ex"),
        ],
    );
    let mut e_row = Element::new("mrow");
    let mut e = Element::new("mi").with_text("E");
    set_font(&mut e, "mi", font);
    e_row.children.push(e);
    padded.children.push(e_row);
    row.children.push(padded);
    row.children
        .push(Element::with_attributes("mspace", &[("width", "-.115em")]));
    let mut x = Element::new("mi").with_text("X");
    set_font(&mut x, "mi", font);
    row.children.push(x);
    row
}
fn movable_limit_text(token: &str) -> Option<&'static str> {
    match token {
        c::ARGMAX => Some("arg&#x02009;max"),
        c::ARGMIN => Some("arg&#x02009;min"),
        c::DETERMINANT => Some("det"),
        c::GCD => Some("gcd"),
        c::INJLIM | c::VARINJLIM => Some("inj&#x02006;lim"),
        c::INTOP => Some("&#x0222B;"),
        c::LIMINF | c::VARLIMINF => Some("lim&#x02006;inf"),
        c::LIMSUP | c::VARLIMSUP => Some("lim&#x02006;sup"),
        c::PLIM => Some("plim"),
        c::PR => Some("Pr"),
        c::PROJLIM | c::VARPROJLIM => Some("proj&#x02006;lim"),
        _ => None,
    }
}
fn is_decimal_digit(character: char) -> bool {
    let value = character as u32;
    (0x1d7ce..=0x1d7ff).contains(&value)
        || [
            0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6,
            0xd66, 0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0,
            0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0,
            0xaa50, 0xabf0, 0xff10, 0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0,
            0x11450, 0x114d0, 0x11650, 0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50,
            0x11da0, 0x11f50, 0x16a60, 0x16ac0, 0x16b50, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e950,
            0x1fbf0,
        ]
        .iter()
        .any(|start| (*start..*start + 10).contains(&value))
}
const OPERATORS: &[&str] = &[
    "+",
    "-",
    "*",
    "/",
    "(",
    ")",
    "=",
    ",",
    "?",
    "[",
    "]",
    "|",
    r"\|",
    "!",
    r"\{",
    r"\}",
    ">",
    "<",
    ".",
    r"\ast",
    r"\bigotimes",
    r"\cdot",
    r"\centerdot",
    r"\div",
    r"\dots",
    r"\dotsc",
    r"\dotso",
    r"\gt",
    r"\ldotp",
    r"\lt",
    r"\lvert",
    r"\lVert",
    r"\lvertneqq",
    r"\ngeqq",
    r"\omicron",
    r"\rvert",
    r"\rVert",
    r"\S",
    r"\smallfrown",
    r"\smallint",
    r"\smallsmile",
    r"\surd",
    r"\times",
    r"\varsubsetneqq",
    r"\varsupsetneqq",
];

pub fn convert(latex: &str, display: &str) -> Result<String, LatexError> {
    Converter::new("http://www.w3.org/1998/Math/MathML", display).convert(latex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_python_ast_converts_to_exact_python_mathml() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/latex3811.json")).unwrap();
        let mut checked = 0;
        for case in fixture["cases"].as_array().unwrap() {
            let Some(nodes) = case.get("nodes") else {
                continue;
            };
            let Some(expected) = case["mathml"].as_str() else {
                continue;
            };
            let nodes: Vec<Node> = serde_json::from_value(nodes.clone()).unwrap();
            let mut converter = Converter::new(
                "http://www.w3.org/1998/Math/MathML",
                case["display"].as_str().unwrap(),
            );
            let actual = converter.convert_nodes(&nodes).map(|tree| tree.serialize());
            assert_eq!(
                actual.as_ref().map(String::as_str),
                Ok(expected),
                "{} {}",
                case["display"],
                case["source"]
            );
            checked += 1;
        }
        assert!(
            checked >= 200,
            "The full frozen oracle must run, not a syntax subset"
        );
    }

    #[test]
    fn converter_branch_ast_and_errors_match_python() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/converter3811.json")).unwrap();
        for case in fixture["cases"]
            .as_array()
            .unwrap()
            .iter()
            .chain(fixture["ast_cases"].as_array().unwrap())
        {
            let Some(nodes) = case.get("nodes") else {
                continue;
            };
            let nodes: Vec<Node> = serde_json::from_value(nodes.clone()).unwrap();
            let mut converter = Converter::new(
                "http://www.w3.org/1998/Math/MathML",
                case["display"].as_str().unwrap_or("inline"),
            );
            let actual = converter.convert_nodes(&nodes).map(|tree| tree.serialize());
            if let Some(expected) = case["mathml"].as_str() {
                assert_eq!(
                    actual.as_ref().map(String::as_str),
                    Ok(expected),
                    "{} {}",
                    case["name"],
                    case["source"]
                );
            } else {
                let actual = actual.expect_err(&case.to_string());
                assert_eq!(actual.kind, case["convert_error"]["kind"], "{}", case);
                assert_eq!(actual.message, case["convert_error"]["message"], "{}", case);
            }
        }
    }

    #[test]
    fn persistent_counter_macros_and_reset_match_python_sessions() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/converter3811.json")).unwrap();
        for session in fixture["sessions"].as_array().unwrap() {
            let mut converter = Converter::default();
            for case in session["cases"].as_array().unwrap() {
                assert_eq!(
                    converter
                        .convert(case["source"].as_str().unwrap())
                        .as_ref()
                        .map(String::as_str),
                    Ok(case["mathml"].as_str().unwrap()),
                    "{}",
                    case["source"]
                );
            }
            assert_eq!(
                converter.equation_counter,
                session["equation_counter"].as_u64().unwrap() as usize
            );
            assert_eq!(
                serde_json::to_value(&converter.macros).unwrap(),
                session["macros"]
            );
            converter.reset();
            assert_eq!(converter.equation_counter, 0);
            assert!(converter.macros.is_empty());
        }
    }

    #[test]
    fn serializer_matches_elementtree_then_sax_unescape() {
        let element = Element {
            tag: "mrow".into(),
            attributes: vec![
                ("second".into(), "<&\"\n\t\r>".into()),
                ("first".into(), "&#xA0;".into()),
            ],
            text: Some("&#x03B1;<>&".into()),
            children: vec![Element {
                tag: "mi".into(),
                ..Default::default()
            }],
        };
        assert_eq!(
            element.serialize(),
            "<mrow second=\"<&&quot;&#10;&#09;&#13;>\" first=\"&#xA0;\">&#x03B1;<>&<mi /></mrow>"
        );
    }

    #[test]
    fn optional_parent_append_custom_namespace_and_partial_errors_match_python() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/converter3811.json")).unwrap();
        for case in fixture["parents"].as_array().unwrap() {
            let mut converter = Converter::new(
                case["xmlns"].as_str().unwrap(),
                case["display"].as_str().unwrap(),
            );
            let mut parent = Element::new("parent");
            parent.set("keep", "yes");
            parent
                .children
                .push(Element::new("existing").with_text("before"));
            let result = converter.convert_in(case["source"].as_str().unwrap(), &mut parent);
            if let Some(expected) = case["mathml"].as_str() {
                assert_eq!(result.unwrap(), expected);
            } else {
                let error = result.unwrap_err();
                assert_eq!(error.kind, case["convert_error"]["kind"]);
                assert_eq!(error.message, case["convert_error"]["message"]);
            }
            assert_eq!(parent.serialize(), case["parent"]);
        }
    }
}
