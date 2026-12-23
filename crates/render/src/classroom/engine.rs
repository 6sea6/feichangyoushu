use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use math_bank_core::{
    classroom_catalog::{CatalogNode, plan_cards, plan_columns},
    export_tree::{Node, Tree},
};
use regex::Regex;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

const TOOLS: &str = "<div class=\"fig-tools\"><button data-act=\"copy\">复制</button><button data-act=\"reset\">复位</button><button data-act=\"delete\">删除</button></div>";
fn invalid(message: impl Into<String>) -> RenderError {
    RenderError::Invalid(message.into())
}

fn is_classroom_space_like(el: &Node) -> bool {
    el.tag == "mspace" || (matches!(el.tag.as_str(), "mtext" | "mo") && el.text().trim().is_empty())
}

fn classroom_preceded_by_prefix_trigger(elems: &[&Node], pos: usize) -> bool {
    let prev = (0..pos).rev().find(|&j| !is_classroom_space_like(elems[j]));
    let Some(p) = prev else {
        return true;
    };
    if elems[p].tag != "mo" {
        return false;
    }
    let text = elems[p].text();
    if crate::math::is_prefix_trigger_operator(&text) {
        true
    } else if matches!(text.trim(), "|" | "∥") {
        classroom_preceded_by_prefix_trigger(elems, p)
    } else {
        false
    }
}

fn annotate_classroom_unary_signs(container: &mut Node) {
    let elem_indices: Vec<usize> = container
        .children
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.element().map(|_| i))
        .collect();
    if elem_indices.is_empty() {
        return;
    }
    let mut prefix_child_indices = Vec::new();
    {
        let elems: Vec<&Node> = elem_indices
            .iter()
            .filter_map(|&i| container.children[i].element())
            .collect();
        for (pos, el) in elems.iter().enumerate() {
            if el.tag != "mo" || el.attr("form").is_some() {
                continue;
            }
            let text = el.text();
            if !crate::math::is_sign_operator(&text) {
                continue;
            }
            let has_operand = (pos + 1..elems.len())
                .find(|&j| !is_classroom_space_like(elems[j]))
                .is_some_and(|j| {
                    let next = elems[j];
                    if next.tag == "mo" {
                        crate::math::can_follow_unary_sign_operator(&next.text())
                    } else {
                        true
                    }
                });
            if has_operand && classroom_preceded_by_prefix_trigger(&elems, pos) {
                prefix_child_indices.push(elem_indices[pos]);
            }
        }
    }
    for idx in prefix_child_indices {
        if let Some(el) = container.children[idx].element_mut() {
            el.set_attr("form", "prefix");
        }
    }
}

fn style_classroom_relations(node: &mut Node, in_math: bool) {
    if node.tag == "svg" { return; }
    if node.tag=="mfenced" && node.attr("open")==Some("{") && node.attr("close")==Some("") && node.children.iter().filter_map(Tree::element).count()==1 {
        let mut open=Node::new("mo");
        open.children.push(Tree::Text("{".into()));
        node.tag="mrow".into();
        node.attrs.retain(|(k,_)|!matches!(k.as_str(),"open"|"close"|"separators"));
        node.children.insert(0,open.into());
    }
    if node.tag == "mrow" {
        let mut elements=node.children.iter_mut().filter_map(Tree::element_mut);
        if let (Some(open),Some(rows))=(elements.next(),elements.next()) {
            if open.tag=="mo" && open.text().trim()=="{" && rows.tag=="mtable" {
                open.set_attr("stretchy","true");
                open.set_attr("fence","true");
                open.set_attr("form","prefix");
            }
        }
    }
    let in_math = in_math || node.tag == "math";
    if in_math && matches!(node.tag.as_str(), "math" | "mrow" | "mstyle" | "mtd" | "msqrt" | "mpadded") {
        annotate_classroom_unary_signs(node);
    }
    if matches!(node.tag.as_str(),"mi"|"mo"|"mtext") {
        for child in &mut node.children {
            if let Tree::Text(s)=child { *s=s.replace('⟂',"⊥"); }
        }
        if crate::fonts::upright_text_symbol(&node.text()) { node.set_attr("mathvariant","normal"); }
    }
    let token = in_math && matches!(node.tag.as_str(), "mi" | "mo" | "mn" | "mtext" | "ms");
    if token {
        let text = node.text();
        if !text.chars().any(|c| crate::relation_glyph(c).is_some()) { return; }
        let mut parts: Vec<Tree> = Vec::new();
        for (part, glyph) in crate::fonts::relation_parts(&text) {
            let mut run = node.clone();
            run.children = vec![Tree::Text(match glyph {
                Some(glyph) => {
                    let class = crate::fonts::relation_class(glyph);
                    if !run.has_class(class) {
                        run.set_attr("class", format!("{} {class}", run.attr("class").unwrap_or("")).trim());
                    }
                    run.set_attr("mathvariant", "normal");
                    glyph.to_string()
                }
                None => part.to_owned(),
            })];
            parts.push(run.into());
        }
        if parts.len() == 1 {
            *node = parts.pop().unwrap().element().unwrap().clone();
        } else {
            *node = Node::new("mrow");
            node.children = parts;
        }
        return;
    }
    if node.has_class("parallel-symbol") || node.has_class("congruent-symbol") {
        if let [Tree::Text(text)] = &mut node.children[..] {
            if text.chars().count() == 1 {
                if let Some(glyph) = text.chars().next().and_then(crate::relation_glyph) {
                    *text = glyph.to_string();
                    return;
                }
            }
        }
    }
    let mut children = Vec::with_capacity(node.children.len());
    for mut child in std::mem::take(&mut node.children) {
        match &mut child {
            Tree::Element(element) => style_classroom_relations(element, in_math),
            Tree::Text(text) if !in_math && text.chars().any(|c| crate::relation_glyph(c).is_some()) => {
                for (part, glyph) in crate::fonts::relation_parts(text) {
                    children.push(if let Some(glyph) = glyph {
                        let mut span = Node::new("span");
                        span.set_attr("class", crate::fonts::relation_class(glyph));
                        span.children.push(Tree::Text(glyph.to_string()));
                        span.into()
                    } else { Tree::Text(part.to_owned()) });
                }
                continue;
            }
            _ => {}
        }
        children.push(child);
    }
    node.children = children;
}
fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}
fn serialized(value: &Value) -> Result<String> {
    serde_json::to_string(value)
        .map(|text| text.replace('<', r"\u003c"))
        .map_err(|error| invalid(error.to_string()))
}
fn back(parent: Option<&str>) -> String {
    parent
        .filter(|value| !value.is_empty())
        .map(|parent| {
            format!(
                "<button class=\"jump back-link\" data-jump=\"{}\">返回上级</button>",
                esc(parent)
            )
        })
        .unwrap_or_default()
}
fn head(node: &CatalogNode, columns: bool) -> String {
    format!(
        "<div class=\"dir-head\">{}<h1>{}</h1>{}</div>",
        if columns && !node.context.is_empty() {
            format!("<div class=\"eyebrow\">{}</div>", esc(&node.context))
        } else {
            String::new()
        },
        esc(&node.title),
        if columns {
            "<div class=\"subtitle\">点击题号进入题目</div>"
        } else {
            ""
        }
    )
}
fn links(ids: &[String], index: usize) -> String {
    if ids.len() < 2 {
        return String::new();
    }
    format!(
        "<div class=\"page-links\">{}{}</div>",
        if index > 0 {
            format!(
                "<button class=\"jump\" data-jump=\"{}\">上一页</button>",
                esc(&ids[index - 1])
            )
        } else {
            String::new()
        },
        if index + 1 < ids.len() {
            format!(
                "<button class=\"jump\" data-jump=\"{}\">下一页</button>",
                esc(&ids[index + 1])
            )
        } else {
            String::new()
        }
    )
}
fn walk<'a>(node: &'a Node, result: &mut Vec<&'a Node>) {
    result.push(node);
    for child in node.children.iter().filter_map(Tree::element) {
        walk(child, result);
    }
}
fn has_class(node: &Node, class: &str) -> bool {
    node.has_class(class)
        || node
            .children
            .iter()
            .filter_map(Tree::element)
            .any(|node| has_class(node, class))
}
fn plain_label(node: &Node) -> String {
    let mut texts = vec![];
    fn visit(node: &Node, texts: &mut Vec<String>) {
        for child in &node.children {
            match child {
                Tree::Text(text) => {
                    let text = text.trim();
                    if !text.is_empty() {
                        texts.push(text.into());
                    }
                }
                Tree::Element(node) => visit(node, texts),
            }
        }
    }
    visit(node, &mut texts);
    texts.join(" ")
}

struct Page {
    metadata: Value,
    html: String,
}
struct Builder<'a> {
    document: &'a ClassroomDocument,
    assets: &'a mut dyn FnMut(&str) -> Result<ClassroomAsset>,
    used: HashSet<String>,
    pages: Vec<(String, Page)>,
    packed: BTreeMap<String, Value>,
    encoded: BTreeMap<String, String>,
    instances: BTreeMap<String, String>,
    images: HashMap<String, ClassroomAsset>,
    key_sources: HashMap<String, String>,
    labels: HashMap<usize, String>,
    question_order: Vec<String>,
    number: usize,
    asset_bytes: usize,
    encode_assets:bool,
}
impl Builder<'_> {
    fn unique(&mut self, value: &str) -> String {
        let value = value
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || "_.-".contains(character) {
                    character
                } else {
                    '-'
                }
            })
            .collect::<String>();
        let mut result = if value.is_empty() {
            "page".into()
        } else {
            value.clone()
        };
        let mut index = 1;
        while self.used.contains(&result) {
            index += 1;
            result = format!("{value}-{index}");
        }
        self.used.insert(result.clone());
        result
    }
    fn add(&mut self, id: String, kind: &str, parent: Option<&str>, html: String, counter: String) {
        self.pages.push((id,Page{metadata:json!({"kind":kind,"parent":parent,"counter":counter,"prev":null,"next":null}),html}));
    }
    fn chain(&mut self, ids: &[String]) {
        for (index, id) in ids.iter().enumerate() {
            if let Some((_, page)) = self.pages.iter_mut().find(|(known, _)| known == id) {
                page.metadata["prev"] = index
                    .checked_sub(1)
                    .map(|index| json!(ids[index]))
                    .unwrap_or(Value::Null);
                page.metadata["next"] = ids
                    .get(index + 1)
                    .map(|id| json!(id))
                    .unwrap_or(Value::Null);
            }
        }
    }
    fn load_raw_image(&mut self, source: &str) -> Result<ClassroomAsset> {
        if let Some(asset) = self.images.get(source) {
            return Ok(asset.clone());
        }
        let asset = (self.assets)(source)?;
        self.validate_asset(&asset)?;
        self.images.insert(source.into(), asset.clone());
        Ok(asset)
    }
    fn validate_asset(&self, asset: &ClassroomAsset) -> Result<()> {
        if ![
            "image/png",
            "image/webp",
            "image/jpeg",
            "image/gif",
            "image/svg+xml",
        ]
        .contains(&asset.mime.as_str())
            || asset.bytes.is_empty()
            || asset.bytes.len() > 64 * 1024 * 1024
            || ![asset.width, asset.height]
                .iter()
                .all(|value| value.is_finite() && *value > 0.)
        {
            return Err(invalid("课堂图片格式、大小或尺寸无效"));
        }
        Ok(())
    }
    fn pack_bytes(
        &mut self,
        source: &str,
        canonical: Option<&str>,
        mime: &str,
        bytes: &[u8],
    ) -> Result<String> {
        let key = format!("a{}", &hex::encode(Sha256::digest(bytes))[..24]);
        if !self.packed.contains_key(&key) {
            self.asset_bytes = self
                .asset_bytes
                .checked_add(bytes.len())
                .ok_or_else(|| invalid("课堂素材超过预算"))?;
            if self.asset_bytes > 512 * 1024 * 1024 {
                return Err(invalid("课堂素材超过预算"));
            }
            self.packed.insert(
                key.clone(),
                json!({"mime":mime,"canonical":canonical.unwrap_or(&key)}),
            );
            if self.encode_assets {
                self.encoded.insert(key.clone(), STANDARD.encode(bytes));
            }
        }
        self.key_sources
            .entry(key.clone())
            .or_insert_with(|| source.to_owned());
        Ok(key)
    }
    fn image(&mut self, source: &str, canonical: Option<&str>) -> Result<(String, ClassroomAsset)> {
        let asset = self.load_raw_image(source)?;
        let key = self.pack_bytes(source, canonical, &asset.mime, &asset.bytes)?;
        Ok((key, asset))
    }
    fn register_raw_image(&mut self, source: &str, asset: ClassroomAsset) -> Result<ClassroomAsset> {
        self.validate_asset(&asset)?;
        self.images.insert(source.into(), asset.clone());
        Ok(asset)
    }
    fn pack_calibrated_asset(
        &mut self,
        source: &str,
        canonical: Option<&str>,
        asset: &ClassroomAsset,
        display_width_px: f64,
        display_height_px: f64,
    ) -> Result<String> {
        if self.encode_assets && asset.mime == "image/svg+xml" {
            let outcome = math_bank_core::svg_stroke::calibrate_svg_for_px(
                &asset.bytes,
                display_width_px,
                display_height_px,
                math_bank_core::svg_stroke::TARGET_CLASSROOM_STROKE_PX,
            );
            let bytes = outcome.into_bytes_or_original(&asset.bytes);
            return self.pack_bytes(source, canonical, &asset.mime, bytes);
        }
        self.pack_bytes(source, canonical, &asset.mime, &asset.bytes)
    }
    fn safe(&self, source: &Tree, allow_layout: bool, in_math: bool) -> Result<Vec<Tree>> {
        let Some(node) = source.element() else {
            return Ok(vec![Tree::Text(source.text().replace('。',"."))]);
        };
        if [
            "script", "style", "iframe", "object", "embed", "input", "button", "link", "meta",
        ]
        .contains(&node.tag.as_str())
        {
            return Ok(vec![]);
        }
        if node.tag == "svg" {
            let mut svg = crate::svg::inline_drawing(node)?;
            for key in crate::answer_figures::PRINT_ATTRS { if let Some(value)=node.attr(key){svg.set_attr(key,value);} }
            return Ok(vec![svg.into()]);
        }
        let in_math = in_math || node.tag == "math";
        let blank =
            !in_math && (node.has_class("blank") || node.attr("data-math-role") == Some("blank"));
        let blank_line = blank
            && node
                .text()
                .chars()
                .all(|character| character.is_whitespace() || "_＿".contains(character))
            && {
                fn glyphs(node: &Node) -> bool {
                    node.children.iter().all(|child| {
                        child.element().is_none_or(|node| {
                            ["span", "sub", "sup", "b", "strong", "i", "em"]
                                .contains(&node.tag.as_str())
                                && glyphs(node)
                        })
                    })
                }
                glyphs(node)
            };
        let mut output = Node::new(&node.tag);
        for (key, value) in &node.attrs {
            if let Some(value) = value.as_deref().filter(|value| !value.is_empty() || in_math && key == "close") {
                if [
                    "class",
                    "alt",
                    "title",
                    "colspan",
                    "rowspan",
                    "display",
                    "mathvariant",
                    "encoding",
                    "width",
                    "height",
                    "open",
                    "close",
                    "separators",
                    "data-math-role",
                ]
                .contains(&key.as_str())
                    || in_math && key == "form" && matches!(value, "prefix"|"infix"|"postfix")
                    || in_math && matches!(key.as_str(),"lspace"|"rspace") && parse_math_length_em(Some(value)).is_some()
                    || in_math && key == "stretchy" && ["true", "false"].contains(&value)
                    || in_math
                        && matches!(key.as_str(), "fence" | "separator")
                        && ["true", "false"].contains(&value)
                    || in_math
                        && key == "columnalign"
                        && !value.trim().is_empty()
                        && value
                            .split_whitespace()
                            .all(|align| ["left", "center", "right"].contains(&align))
                    || crate::answer_figures::PRINT_ATTRS.contains(&key.as_str())
                    || allow_layout && key == "style"
                    || allow_layout && (["data-figure-id","data-original","data-layout-revision","data-asset-id","data-text-gap"].contains(&key.as_str()) || key.starts_with("data-auto-") || key.starts_with("data-base-"))
                {
                    if key == "style"
                        && (value.to_ascii_lowercase().contains("url(")
                            || value.to_ascii_lowercase().contains("expression"))
                    {
                        return Err(invalid("原课堂布局含不允许的样式引用"));
                    }
                    output.set_attr(key, value);
                }
            }
        }
        if !blank_line {
            for child in &node.children {
                output
                    .children
                    .extend(self.safe(child, allow_layout, in_math)?);
            }
        }
        if in_math && output.tag == "mtable" {
            align_mtable_equation_labels(&mut output);
        }
        if blank {
            if !output.has_class("blank") {
                output.set_attr(
                    "class",
                    format!("{} blank", output.attr("class").unwrap_or("")).trim(),
                );
            }
            let text = node.text();
            let width = text
                .trim_matches(' ')
                .chars()
                .map(|character| match character {
                    '_' => 0.5,
                    '＿' | '\u{3000}' => 1.,
                    '\u{a0}' | ' ' => 0.25,
                    _ => 0.,
                })
                .sum::<f64>();
            let style = output.attr("style").unwrap_or("");
            if let Some(em)=node.attr("data-blank-width-em").and_then(|s|s.parse::<f64>().ok()).filter(|n|n.is_finite()&&*n>0.&&*n<=200.) {
                if !style.to_ascii_lowercase().split(';').any(|s|s.trim_start().starts_with("width:")||s.trim_start().starts_with("min-width:")) {
                    output.set_attr("style",format!("{style};min-width:{em}em"));
                }
            }
            let style = output.attr("style").unwrap_or("");
            if blank_line
                && width > 0.
                && !style
                    .to_ascii_lowercase()
                    .split(';')
                    .any(|part| part.trim_start().starts_with("width:"))
            {
                output.set_attr(
                    "style",
                    format!(
                        "{}{}width:{}em",
                        style.trim_end_matches([';', ' ']),
                        if style.trim().is_empty() { "" } else { ";" },
                        width
                    ),
                );
            }
        }
        if node.tag == "img" {
            output.set_attr("src", node.attr("src").unwrap_or(""));
            output.set_attr("draggable", "false");
            if !output.has_class("question-image") {
                output.set_attr("class", format!("{} question-image", output.attr("class").unwrap_or("")).trim());
            }
        } else if node.tag == "math" {
            output.set_attr("xmlns", "http://www.w3.org/1998/Math/MathML");
        }
        Ok(vec![output.into()])
    }
    fn safe_html(&self, source: &str, allow_layout: bool) -> Result<Node> {
        if source.len() > 16 * 1024 * 1024 {
            return Err(invalid("课堂正文超过输入预算"));
        }
        let mut root = self.safe(
            &math_bank_core::export_tree::parse(&math_bank_core::answer_slots::normalize_html(source).html).into(),
            allow_layout,
            false,
        )?
        .pop()
        .and_then(|tree| tree.element().cloned())
        .ok_or_else(|| invalid("课堂正文根节点无效"))?;
        style_classroom_relations(&mut root, false);
        Ok(root)
    }
    fn pack_tree(&mut self, node: &mut Node) -> Result<()> {
        self.pack_tree_in_box(node, None)
    }
    fn pack_tree_in_box(&mut self, node: &mut Node, fig_box: Option<(f64, Option<f64>)>) -> Result<()> {
        let next_box = if node.has_class("figure-group") && !node.has_class("source-panel") {
            let style = node.attr("style").unwrap_or("");
            let mut width_px = None;
            let mut slot_ratio = node
                .attr("data-base-slot-ratio")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.0);
            for decl in style.split(';') {
                if let Some((k, v)) = decl.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim();
                    if key == "width"
                        && let Some(num) = val.strip_suffix("px").and_then(|s| s.trim().parse::<f64>().ok())
                        && num.is_finite()
                        && num > 0.0
                    {
                        width_px = Some(num);
                    } else if key == "--option-slot-ratio"
                        && let Ok(r) = val.parse::<f64>()
                        && r.is_finite()
                        && r > 0.0
                    {
                        slot_ratio = Some(r);
                    }
                }
            }
            if node.has_class("option-figure") && slot_ratio.is_none() {
                slot_ratio = Some(option_policy().fallback_ratio);
            }
            width_px.map(|w| (w, slot_ratio)).or(fig_box)
        } else {
            fig_box
        };
        if node.tag == "img" {
            let src = node.attr("src").unwrap_or("").to_owned();
            let key = if !node.has_class("source-panel")
                && let Some((container_w, slot_ratio)) = next_box
                && container_w > option_policy().card_padding + 4.0
            {
                let asset = self.load_raw_image(&src)?;
                let inner_w = (container_w - option_policy().card_padding).max(1.0);
                let (disp_w, disp_h) = if let Some(ratio) = slot_ratio {
                    let scale = (inner_w / asset.width).min((inner_w / ratio) / asset.height);
                    (asset.width * scale, asset.height * scale)
                } else {
                    (inner_w, inner_w * asset.height / asset.width)
                };
                self.pack_calibrated_asset(&src, None, &asset, disp_w, disp_h)?
            } else {
                self.image(&src, None)?.0
            };
            node.attrs.retain(|(name, _)| name != "src");
            node.set_attr("data-pack-asset", key);
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            self.pack_tree_in_box(child, next_box)?;
        }
        Ok(())
    }
    fn option_ratio(&mut self, figures:&[FigureSpec], layout:&str) -> Result<Option<f64>> {
        if layout!="options" || figures.is_empty() || figures.iter().any(|f|f.placement.is_some()) {return Ok(None)}
        let mut ratios=Vec::new();
        for f in figures {
            let a=self.load_raw_image(&f.src)?;
            ratios.push(a.width/a.height);
        }
        Ok(math_bank_core::asset_maintenance::compute_option_slot(&ratios,option_width(figures.len())-option_policy().card_padding).map(|s|s.slot_ratio))
    }
    fn figure(
        &mut self,
        figure: &FigureSpec,
        index: usize,
        count: usize,
        layout: &str,
        classroom: Option<&Value>,
        option_ratio:Option<f64>,
        legacy_defaults:bool,
    ) -> Result<String> {
        let mut settings = vec![
            ("figure_height", json!(320)),
            ("figure_center_x", json!(1040)),
            ("figure_top", json!(350)),
            ("figure_right", json!(1514)),
            ("figure_max_width", json!(1200)),
            ("figure_text_gap", json!(18)),
        ];
        if let Some(settings_override) = classroom.and_then(Value::as_object) {
            for (name, value) in &mut settings {
                if let Some(overridden) = settings_override.get(*name) {
                    *value = overridden.clone();
                }
            }
        }
        if legacy_defaults && (settings[0].1 == 400 || settings[0].1 == 360) {
            settings[0].1 = 320.into();
        }
        let setting = |name: &str| -> Result<f64> {
            settings
                .iter()
                .find(|(key, _)| *key == name)
                .and_then(|(_, value)| value.as_f64())
                .filter(|value| value.is_finite())
                .ok_or_else(|| invalid("课堂默认位置参数无效"))
        };
        let fid = self.unique(if figure.id.is_empty() {
            "figure"
        } else {
            &figure.id
        });
        let asset_id = if figure.asset_id.is_empty() {
            &fid
        } else {
            &figure.asset_id
        };
        let asset = self.load_raw_image(&figure.src)?;
        let (w, h) = (asset.width, asset.height);
        let caption = if figure.label.is_empty() { 0. } else { 60. };
        let (mut x, mut y, mut width) = if layout == "right" {
            let width = 490_f64.min(setting("figure_height")? * w / h + 20.);
            (965. + (535. - width) / 2., 300., width)
        } else if layout == "options" {
            let width = option_width(count);
            (
                86. + index as f64 * (width + option_policy().gap_x_semantic)
                    + (1428. - (count as f64 * width + (count - 1) as f64 * option_policy().gap_x_semantic)) / 2.,
                285.,
                width,
            )
        } else if count > 1 {
            let columns = count.min(4);
            let slot = (1428. - (columns - 1) as f64 * 35.) / columns as f64;
            let width = slot.min(100_f64.max(if count <= 4 {
                setting("figure_height")? * w / h + 20.
            } else {
                (260. - caption) * w / h
            }));
            (
                86. + (index % columns) as f64 * (slot + 35.) + (slot - width) / 2.,
                if count <= 4 {
                    setting("figure_top")?
                } else {
                    420.
                } + (index / columns) as f64 * 300.,
                width,
            )
        } else {
            let width = setting("figure_max_width")?.min(setting("figure_height")? * w / h + 20.);
            (
                (setting("figure_right")? - width).min(setting("figure_center_x")? - width / 2.),
                setting("figure_top")?,
                width,
            )
        };
        let automatic =
            !["right", "options"].contains(&layout) && count <= 4 && figure.placement.is_none();
        let automatic_options = layout == "options" && figure.placement.is_none();
        if let Some(placement) = &figure.placement {
            x = placement.x;
            y = placement.y;
            width = placement.width;
        }
        let minimum_width = if layout == "answer" {20.0} else {100.0};
        if !(0.0..=1500.).contains(&x)
            || !(90.0..=760.).contains(&y)
            || !(minimum_width..=1450.).contains(&width)
        {
            return Err(invalid(format!("题图位置超出课堂画布：{fid}")));
        }
        let inner_w = (width - option_policy().card_padding).max(1.0);
        let (disp_w, disp_h) = if let Some(slot_r) = option_ratio
            .filter(|r| r.is_finite() && *r > 0.0)
            .or_else(|| {
                (layout == "options" || figure.role.as_deref() == Some("option"))
                    .then_some(option_policy().fallback_ratio)
            })
        {
            let scale = (inner_w / w).min((inner_w / slot_r) / h);
            (w * scale, h * scale)
        } else {
            (inner_w, inner_w * h / w)
        };
        let key = self.pack_calibrated_asset(&figure.src, Some(&fid), &asset, disp_w, disp_h)?;
        self.instances.insert(fid.clone(), key.clone());
        let revision = if automatic_options { "options-row-v2".into() } else if !figure.layout_revision.is_empty() {
            figure.layout_revision.clone()
        } else if automatic {
            let mut parts = vec![];
            for (name, value) in &settings {
                parts.push(format!(
                    "{}:{}",
                    serde_json::to_string(name).unwrap(),
                    math_bank_core::compat_json::serialize(
                        value,
                        math_bank_core::compat_json::PythonJsonStyle::CourseCompact
                    )
                    .map_err(invalid)?
                ));
            }
            for (name, value) in [
                ("fit_policy", json!("free-space-v4")),
                ("role", json!(figure.role)),
                ("count", json!(count)),
                ("index", json!(index)),
            ] {
                parts.push(format!(
                    "{}:{}",
                    serde_json::to_string(name).unwrap(),
                    math_bank_core::compat_json::serialize(
                        &value,
                        math_bank_core::compat_json::PythonJsonStyle::CourseCompact
                    )
                    .map_err(invalid)?
                ));
            }
            format!(
                "lower-right-{}",
                &hex::encode(Sha256::digest(
                    format!("{{{}}}", parts.join(","))
                        .replace('<', r"\u003c")
                        .as_bytes()
                ))[..12]
            )
        } else {
            String::new()
        };
        let revision = if revision.is_empty() {
            String::new()
        } else {
            format!(" data-layout-revision=\"{}\"", esc(&revision))
        };
        let slot=option_ratio.map(|r|format!(";--option-slot-ratio:{r:.6}")).unwrap_or_default();
        let base=option_ratio.map(|r|format!(" data-base-slot-ratio=\"{r:.6}\"")).unwrap_or_default();
        let auto = if automatic {
            let center = if count == 1 {
                settings[1].1.clone()
            } else {
                json!(x + width / 2.)
            };
            let columns = count.min(4);
            let slot = (1428. - (columns - 1) as f64 * 35.) / columns as f64;
            let right = if count == 1 {
                settings[3].1.clone()
            } else {
                json!(86. + (index % columns) as f64 * (slot + 35.) + slot)
            };
            let minimum_left=if count==1 {86.} else {86.+(index%columns) as f64*(slot+35.)};
            format!(
                " data-auto-position=\"lower-right\" data-auto-min-left=\"{minimum_left:.2}\" data-auto-top=\"{}\" data-text-gap=\"{}\" data-auto-width=\"{width:.2}\" data-auto-left=\"{x:.2}\" data-auto-center=\"{}\" data-auto-right=\"{}\" data-auto-min-scale=\"{}\"",
                settings[2].1,
                settings[5].1,
                center,
                right,
                if figure.role.as_deref() == Some("composite") || count > 1 {
                    "0.85"
                } else {
                    "1"
                }
            )
        } else if automatic_options {
            format!(" data-auto-position=\"options-row\" data-auto-top=\"285\" data-text-gap=\"{}\"",settings[5].1)
        } else {
            String::new()
        };
        Ok(format!(
            "<div class=\"{}\" data-figure-id=\"{fid}\" data-asset-id=\"{}\" data-original=\"1\"{revision}{auto}{base} style=\"left:{x:.2}px;top:{y:.2}px;width:{width:.2}px{slot}\"><img alt=\"{}\" width=\"{}\" height=\"{}\" data-pack-asset=\"{key}\">{}{TOOLS}</div>",
            if layout == "options" || figure.role.as_deref() == Some("option") {
                "figure-group option-figure"
            } else {
                "figure-group"
            },
            esc(asset_id),
            esc(&figure.alt),
            w.round_ties_even(),
            h.round_ties_even(),
            if figure.label.is_empty() {
                String::new()
            } else {
                format!("<div class=\"figure-caption\">{}</div>", esc(&figure.label))
            }
        ))
    }
    fn original_tools(
        &mut self,
        node: &mut Node,
        question: &ClassroomQuestion,
        pid: &str,
        ordinal: &mut usize,
        preserve_identity:bool,
    ) -> Result<()> {
        if node.has_class("figure-group") {
            *ordinal += 1;
            let mut nodes = vec![];
            walk(node, &mut nodes);
            let key = nodes
                .iter()
                .find(|node| node.tag == "img")
                .and_then(|node| node.attr("data-pack-asset"))
                .map(str::to_owned);
            let tools = nodes.iter().any(|node| node.has_class("fig-tools"));
            if let Some(key) = key {
                let preferred=if preserve_identity{node.attr("data-figure-id").map(str::to_owned)}else{None};
                let fid = self.unique(&preferred.unwrap_or_else(||format!("{}-{pid}-fig{}", question.id, ordinal)));
                node.set_attr("data-figure-id", &fid);
                node.set_attr("data-original", "1");
                self.instances.insert(fid, key);
                if !tools {
                    node.children
                        .extend(math_bank_core::export_tree::parse(TOOLS).children);
                }
            }
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            self.original_tools(child, question, pid, ordinal,preserve_identity)?;
        }
        Ok(())
    }
    /// Retain the drawing's reading-order marker until measured page breaks are known.
    fn answer_drawings(&mut self, node: &mut Node, pid: &str, serial: &mut usize, inherited: (&str, &str)) -> Result<()> {
        if node.tag == "table" {
            // A cell image is part of the table's meaning; keep the whole table atomic.
            return self.pack_tree(node);
        }
        let role = node.attr("data-print-role").unwrap_or(inherited.0).to_owned();
        let complexity = node.attr("data-print-complexity").unwrap_or(inherited.1).to_owned();
        if matches!(node.tag.as_str(), "svg" | "img") {
            *serial += 1;
            let id = format!("{pid}-fig-{serial}");
            let (src, alt, asset) = if node.tag == "svg" {
                let bytes = crate::svg::inline_drawing(node)?.serialize().into_bytes();
                let (w, h, _) = crate::course_assets::svg_dimensions(&bytes)?;
                let src = format!("inline:{}", hex::encode(Sha256::digest(&bytes)));
                let asset = self.register_raw_image(&src, ClassroomAsset {
                    bytes, mime:"image/svg+xml".into(), width:w.into(), height:h.into()
                })?;
                (src, node.attr("aria-label").unwrap_or("答案图").to_owned(), asset)
            } else {
                let src = node.attr("src").unwrap_or("").to_owned();
                let asset = self.load_raw_image(&src)?;
                (src, node.attr("alt").unwrap_or("答案图").to_owned(), asset)
            };
            let edge = match (role.as_str(), complexity.as_str()) {
                ("grid", _) | (_, "complex") => 440., (_, "simple") => 340., _ => 390.,
            };
            let spec = FigureSpec { id, src, alt, asset_id:String::new(), label:String::new(),
                placement:None, layout_revision:"answer-sidebar-v1".into(), role:Some(role) };
            let placement = json!({"figure_height":edge * asset.height / asset.width.max(asset.height),
                "figure_top":140., "figure_center_x":1230., "figure_right":1514.});
            let html = self.figure(&spec, 0, 1, "answer", Some(&placement), None, false)?;
            *node = math_bank_core::export_tree::parse(&html).children.into_iter()
                .find_map(|tree|tree.element().cloned()).ok_or_else(||invalid("答案图结构无效"))?;
            node.set_attr("data-auto-min-left","955");
            return Ok(());
        }
        if node.has_class("figure-group") {
            node.set_attr("class", "answer-illustration");
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut) {
            self.answer_drawings(child, pid, serial, (&role,&complexity))?;
        }
        Ok(())
    }
    fn render_question(&mut self, index: usize, parent: &str) -> Result<String> {
        self.number += 1;
        let number = self.number;
        let question = self.document.questions[index].clone();
        let label = self.labels[&index].clone();
        static DECIMAL: OnceLock<Regex> = OnceLock::new();
        let label = if DECIMAL
            .get_or_init(|| Regex::new(r"^\p{Nd}+$").unwrap())
            .is_match(&label)
        {
            format!("第 {label} 题")
        } else {
            label
        };
        let mut ids = vec![];
        for (pi, page) in question.pages.iter().enumerate() {
            let raw_id = if page.id.is_empty() {
                format!("{}-p{}", question.id, pi + 1)
            } else {
                page.id.clone()
            };
            let pid = self.unique(&raw_id);
            let (mut content, class) = match page.mode {
                PageMode::Semantic => {
                    let mut source = self.safe_html(&page.html, false)?;
                    self.pack_tree(&mut source)?;
                    let mut content = format!("<div class=\"qtext\">{}</div>", source.serialize());
                    let ratio=self.option_ratio(&page.figures,&page.layout)?;
                    for (fi, figure) in page.figures.iter().enumerate() {
                        content.push_str(&self.figure(
                            figure,
                            fi,
                            page.figures.len(),
                            &page.layout,
                            question.classroom_layout.as_ref(),
                            ratio, question.content_version<3,
                        )?);
                    }
                    (
                        content,
                        format!(
                            "question {}{}",
                            page.layout,
                            if page.compact { " compact" } else { "" }
                        ),
                    )
                }
                PageMode::OriginalHtml|PageMode::Authored => {
                    let mut root = self.safe_html(&page.html, true)?;
                    self.pack_tree(&mut root)?;
                    self.original_tools(&mut root, &question, &pid, &mut 0,page.mode==PageMode::Authored)?;
                    remove_shell(&mut root, false);
                    (
                        root.serialize(),
                        format!(
                            "question {}",
                            page.classes
                                .iter()
                                .filter(|class| class.as_str() != "source-layout")
                                .map(|class| class.replace("layout-", ""))
                                .collect::<Vec<_>>()
                                .join(" ")
                        ),
                    )
                }
                PageMode::EditedLegacy => {
                    let mut source = math_bank_core::export_tree::parse(&page.html);
                    let manual=has_manual_figure(&source);
                    math_bank_core::print_content::group_explicit_options(&mut source);
                    let mut root = self.safe_html(&source.serialize(), false)?;
                    remove_shell(&mut root, true);
                    let mut figures = vec![];
                    extract_figures(&mut root, &question.id, &pid, &mut figures)?;
                    self.pack_tree(&mut root)?;
                    let mut content = format!("<div class=\"qtext\">{}</div>", root.serialize());
                    let layout=if !manual && (2..=4).contains(&figures.len())
                        && (figures.iter().all(|f|f.role.as_deref()==Some("option"))
                            || figures.iter().zip(["A","B","C","D"]).all(|(f,l)|f.label.trim().trim_end_matches('.')==l))
                        {"options"}else{"text"};
                    let ratio=self.option_ratio(&figures,layout)?;
                    for (fi, figure) in figures.iter().enumerate() {
                        content.push_str(&self.figure(
                            figure,
                            fi,
                            figures.len(),
                            layout,
                            question.classroom_layout.as_ref(),
                            ratio, question.content_version<3,
                        )?);
                    }
                    (content, "question text".into())
                }
            };
            let continued = if question.pages.len() > 1 {
                format!(" · 本题 {}/{}", pi + 1, question.pages.len())
            } else {
                String::new()
            };
            let heading = format!(
                "<div class=\"slide-head\"><div class=\"slide-title\">{}</div>{}</div>",
                esc(&(label.clone() + &continued)),
                if question.lesson_title.is_empty() {
                    String::new()
                } else {
                    format!(
                        "<div class=\"lesson-label\">{}</div>",
                        esc(&question.lesson_title)
                    )
                }
            );
            let group = if question.source_group.is_empty() {
                "lesson-practice"
            } else {
                &question.source_group
            };
            content = format!(
                "<section class=\"slide {}\" id=\"{pid}\" data-question-id=\"{}\" data-source-page-id=\"{}\" data-group-id=\"{}\">{heading}{content}{}</section>",
                esc(&class),
                esc(&question.id),
                esc(&page.id),
                esc(group),
                back(Some(parent))
            );
            self.add(
                pid.clone(),
                "question",
                Some(parent),
                content,
                format!("{number} / {}{continued}", self.document.questions.len()),
            );
            ids.push(pid.clone());
            self.question_order.push(pid);
        }
        if self.document.teacher && !question.answer_html.trim().is_empty() {
            let pid = self.unique(&format!("{}-answer", question.id));
            let view = crate::answer::Answer::parse(&question.answer_html);
            let mut answer = self.safe_html(&view.root.serialize(), false)?;
            self.answer_drawings(&mut answer, &pid, &mut 0, ("diagram","standard"))?;
            let origin = ids.first().ok_or_else(||invalid("答案页缺少原题入口"))?;
            let group = if question.source_group.is_empty() { "lesson-practice" } else { &question.source_group };
            let html = format!("<section class=\"slide question answer-slide\" id=\"{pid}\" data-question-id=\"{}\" data-group-id=\"{}\" data-answer-source=\"1\"><div class=\"slide-head\"><div class=\"slide-title\">{} · {}</div><div class=\"lesson-label\">{}</div></div><div class=\"qtext\">{}</div><button class=\"jump back-link\" data-jump=\"{}\">返回原题</button></section>",
                esc(&question.id),esc(group),esc(&label),view.heading(),esc(&question.lesson_title),answer.serialize(),esc(origin));
            self.add(pid.clone(),"question",Some(parent),html,format!("{number} / {} · 参考答案",self.document.questions.len()));
            self.question_order.push(pid);
        }
        ids.into_iter()
            .next()
            .ok_or_else(|| invalid("课堂题目没有正文页面"))
    }
    fn catalog(
        &mut self,
        node: &CatalogNode,
        parent: Option<&str>,
        tabs: Option<&str>,
        first_id: Option<&str>,
        split_sources: bool,
        depth: usize,
    ) -> Result<String> {
        if depth > 128 {
            return Err(invalid("课堂目录层级超过预算"));
        }
        if node.kind == "lesson" && split_sources {
            let mut selected = vec![];
            collect_questions(node, &mut selected);
            let mut sources = vec![];
            for index in selected {
                let source = &self.document.questions[index].source;
                if !sources.iter().any(|(id, _)| id == &source.id) {
                    sources.push((source.id.clone(), source.title.clone()));
                }
            }
            let targets = sources
                .iter()
                .map(|(id, _)| self.unique(&format!("{}-source-{id}", node.id)))
                .collect::<Vec<_>>();
            for (index, (id, _)) in sources.iter().enumerate() {
                let filtered = filtered(node, id, &self.document.questions);
                let bar = format!(
                    "<div class=\"source-tabs\" aria-label=\"资料来源\">资料来源：{}</div>",
                    sources
                        .iter()
                        .zip(&targets)
                        .map(|((other, title), target)| format!(
                            "<button class=\"jump{}\" data-jump=\"{}\">{}</button>",
                            if other == id { " active-source" } else { "" },
                            esc(target),
                            esc(title)
                        ))
                        .collect::<String>()
                );
                self.catalog(
                    &filtered,
                    parent,
                    if sources.len() > 1 { Some(&bar) } else { None },
                    Some(&targets[index]),
                    false,
                    depth + 1,
                )?;
            }
            if let Some(first) = targets.first() {
                return Ok(first.clone());
            }
        }
        let terminal = ["lesson", "topic", "section"].contains(&node.kind.as_str())
            || node.children.is_empty()
            || node.children.iter().all(|child| child.kind == "section");
        if terminal {
            let plan = plan_columns(node, tabs.is_some(), &self.labels)
                .map_err(|error| invalid(error.to_string()))?;
            let mut ids = (0..plan.pages.len())
                .map(|index| self.unique(&format!("{}-catalog-{}", node.id, index + 1)))
                .collect::<Vec<_>>();
            if let Some(first) = first_id {
                ids[0] = first.into();
            }
            for (index, batch) in plan.pages.iter().enumerate() {
                let pid = &ids[index];
                let mut content = format!(
                    "<section class=\"slide directory\" id=\"{pid}\">{}{}<div class=\"column-grid\" style=\"--column-count:{};--catalog-column-height:{:.2}px\">",
                    head(node, true),
                    tabs.unwrap_or(""),
                    batch.len().max(1),
                    plan.column_height
                );
                for column in batch {
                    content.push_str(&format!(
                        "<section class=\"column\"><h2>{}</h2>",
                        esc(&column.title)
                    ));
                    for block in &column.blocks {
                        if !block.title.is_empty() {
                            content.push_str(&format!(
                                "<h3 class=\"catalog-subheading\">{}</h3>",
                                esc(&block.title)
                            ));
                        }
                        content.push_str("<div class=\"links\">");
                        for question in &block.questions {
                            let target = self.render_question(*question, pid)?;
                            content.push_str(&format!(
                                "<button class=\"jump\" data-jump=\"{target}\">{}</button>",
                                esc(&self.labels[question])
                            ));
                        }
                        content.push_str("</div>");
                    }
                    content.push_str("</section>");
                }
                content.push_str(&format!(
                    "</div>{}{}{}</section>",
                    back(parent),
                    links(&ids, index),
                    ""
                ));
                self.add(pid.clone(), "lesson", parent, content, String::new());
            }
            self.chain(&ids);
            return Ok(ids[0].clone());
        }
        let item_titles: Vec<String> = node
            .children
            .iter()
            .map(|child| child.title.clone())
            .chain(
                node.questions
                    .iter()
                    .map(|question| self.labels[question].clone()),
            )
            .collect();
        let plan = plan_cards(&node.title, None, &item_titles, tabs.is_some())
            .map_err(|error| invalid(error.to_string()))?;
        let mut ids = (0..plan.pages.len())
            .map(|index| self.unique(&format!("{}-catalog-{}", node.id, index + 1)))
            .collect::<Vec<_>>();
        if let Some(first) = first_id {
            ids[0] = first.into();
        }
        let mut item_page = vec![0usize; item_titles.len()];
        for (page_index, page) in plan.pages.iter().enumerate() {
            for item_index in page.start..page.end {
                item_page[item_index] = page_index;
            }
        }
        let mut cards = vec![];
        for (index, child) in node.children.iter().enumerate() {
            let target =
                self.catalog(child, Some(&ids[item_page[index]]), None, None, true, depth + 1)?;
            cards.push((target, child.title.clone()));
        }
        for (index, question) in node.questions.iter().enumerate() {
            let target = self.render_question(
                *question,
                &ids[item_page[index + node.children.len()]],
            )?;
            cards.push((target, self.labels[question].clone()));
        }
        for (index, (pid, page)) in ids.iter().zip(&plan.pages).enumerate() {
            let grid_style = if page.layout.is_default {
                String::new()
            } else {
                format!(
                    " style=\"--card-cols:{};--card-height:{:.0}px;--card-gap-y:{:.0}px;--card-gap-x:{:.0}px;--card-pad-y:{:.0}px;--card-pad-x:{:.0}px;--card-gap:{:.0}px;--card-font:{:.0}px;--card-no-font:{:.0}px;--card-no-width:{:.0}px\"",
                    page.layout.columns,
                    page.layout.card_height,
                    page.layout.gap_y,
                    page.layout.gap_x,
                    page.layout.pad_y,
                    page.layout.pad_x,
                    page.layout.card_gap,
                    page.layout.font_size,
                    page.layout.number_font_size,
                    page.layout.number_width,
                )
            };
            let mut content = format!(
                "<section class=\"slide directory card-directory\" id=\"{pid}\">{}{}<div class=\"card-grid\"{grid_style}>",
                head(node, false),
                tabs.unwrap_or("")
            );
            for (ordinal, (target, label)) in cards
                .iter()
                .enumerate()
                .skip(page.start)
                .take(page.end - page.start)
            {
                content.push_str(&format!("<button class=\"card\" data-jump=\"{}\"><div class=\"card-no\">{:02}</div><div class=\"card-title\">{}</div></button>",esc(target),ordinal+1,esc(label)));
            }
            content.push_str(&format!(
                "</div>{}{}{}</section>",
                back(parent),
                links(&ids, index),
                ""
            ));
            self.add(pid.clone(), "directory", parent, content, String::new());
        }
        self.chain(&ids);
        Ok(ids[0].clone())
    }
}
fn remove_shell(node: &mut Node, legacy: bool) {
    let mut children = vec![];
    for mut child in std::mem::take(&mut node.children) {
        if let Some(current) = child.element_mut() {
            if ["slide-head", "source-note", "back-link"]
                .iter()
                .any(|class| current.has_class(class))
                || legacy && current.has_class("fig-tools")
            {
                continue;
            }
            remove_shell(current, legacy);
            if legacy && current.has_class("qtext") {
                children.append(&mut current.children);
                continue;
            }
        }
        children.push(child);
    }
    node.children = children;
}
fn has_manual_figure(node: &Node) -> bool {
    if node.has_class("figure-group") && (node.has_attr("data-placement")
        || node.has_attr("data-manual") || node.attr("data-original")==Some("0")
        || node.attr("data-layout-revision").is_some_and(|r| r.contains("manual"))
        || node.attr("style").is_some_and(|s|s.split(';').any(|d|d.split_once(':').is_some_and(|(k,_)|matches!(k.trim(),"left"|"top"|"width")))) && !node.has_attr("data-auto-position")) {
        return true;
    }
    node.children.iter().filter_map(Tree::element).any(has_manual_figure)
}
fn extract_figures(
    node: &mut Node,
    question: &str,
    pid: &str,
    figures: &mut Vec<FigureSpec>,
) -> Result<()> {
    let mut children = vec![];
    for mut child in std::mem::take(&mut node.children) {
        if let Some(group) = child.element_mut() {
            if group.has_class("figure-group") {
                if has_class(group, "source-panel") {
                    children.append(&mut group.children);
                    continue;
                }
                let mut nodes = vec![];
                walk(group, &mut nodes);
                let picture_nodes = nodes
                    .iter()
                    .filter(|node| node.tag == "img" && node.has_attr("src"))
                    .copied()
                    .collect::<Vec<_>>();
                let label = nodes
                    .iter()
                    .find(|node| node.has_class("figure-caption") || node.tag == "figcaption")
                    .map(|node| plain_label(node))
                    .unwrap_or_default();
                if picture_nodes.is_empty() {
                    children.append(&mut group.children);
                } else {
                    for image in picture_nodes {
                        let src = image.attr("src").unwrap().to_owned();
                        figures.push(FigureSpec {
                            id: format!("{question}-{pid}-fig{}", figures.len() + 1),
                            src,
                            asset_id: String::new(),
                            alt: image.attr("alt").unwrap_or("题图").into(),
                            label: label.clone(),
                            placement: None,
                            layout_revision: String::new(),
                            role: image.attr("data-print-role").or_else(||group.attr("data-print-role")).or_else(||group.has_class("option-figure").then_some("option")).map(str::to_owned),
                        });
                    }
                }
                continue;
            }
            extract_figures(group, question, pid, figures)?;
        }
        children.push(child);
    }
    node.children = children;
    Ok(())
}
fn collect_questions(node: &CatalogNode, questions: &mut Vec<usize>) {
    questions.extend(&node.questions);
    for child in &node.children {
        collect_questions(child, questions);
    }
}
fn filtered(node: &CatalogNode, source: &str, questions: &[ClassroomQuestion]) -> CatalogNode {
    let mut node = node.clone();
    node.questions
        .retain(|index| questions[*index].source.id == source);
    node.children = node
        .children
        .iter()
        .map(|child| filtered(child, source, questions))
        .filter(|child| !child.questions.is_empty() || !child.children.is_empty())
        .collect();
    node
}
fn tree(document: &ClassroomDocument) -> (CatalogNode, HashMap<usize, String>) {
    // Navigation starts at the deepest shared term/course/chapter/lesson. A single
    // lesson export must not contain intermediary cards for its ancestors.
    // Topics and sections stay inside the lesson's question-number directory.
    let first = document.questions.first().map(|question|question.path.as_slice()).unwrap_or(&[]);
    let common_depth = first.iter().enumerate().take_while(|(index,node)| {
        !node.id.is_empty() && matches!(node.kind.as_str(),"term"|"course"|"chapter"|"lesson") &&
        document.questions.iter().all(|question|question.path.get(*index)
            .is_some_and(|entry|entry.id==node.id && entry.kind==node.kind))
    }).count();
    let common = common_depth.checked_sub(1).and_then(|index|first.get(index));
    let mut root = CatalogNode {
        id: "root".into(),
        title: common
            .map(|root| root.title.clone())
            .unwrap_or_else(|| document.title.clone()),
        kind: common.map(|node|node.kind.clone()).unwrap_or_default(),
        context: common_depth.checked_sub(2).and_then(|index|first.get(index)).map(|node|node.title.clone()).unwrap_or_default(),
        ..Default::default()
    };
    let mut labels = HashMap::new();
    for (index, question) in document.questions.iter().enumerate() {
        let mut node = &mut root;
        for entry in question.path.iter().skip(common_depth) {
            if entry.id.is_empty() {
                continue;
            }
            let position = node
                .children
                .iter()
                .position(|child| child.id == entry.id && child.kind == entry.kind)
                .unwrap_or_else(|| {
                    node.children.push(CatalogNode {
                        id: entry.id.clone(),
                        title: if entry.title.is_empty() {
                            entry.id.clone()
                        } else {
                            entry.title.clone()
                        },
                        kind: entry.kind.clone(),
                        context: node.title.clone(),
                        ..Default::default()
                    });
                    node.children.len() - 1
                });
            node = &mut node.children[position];
        }
        let local = node
            .questions
            .iter()
            .filter(|previous| document.questions[**previous].source.id == question.source.id)
            .count()
            + 1;
        labels.insert(
            index,
            if question.label.is_empty() {
                local.to_string()
            } else {
                question.label.clone()
            },
        );
        node.questions.push(index);
    }
    omit_redundant_category_chapter(&mut root);
    (root, labels)
}

// A category with a single identically named chapter is one navigation scope.
// Keep the category identity and its caller's return target, while exposing the
// chapter's entries directly. Distinct sibling paths are never merged.
fn omit_redundant_category_chapter(node: &mut CatalogNode) {
    if node.kind == "course" && node.questions.is_empty() && node.children.len() == 1 {
        let chapter = &node.children[0];
        if chapter.kind == "chapter" && !node.title.trim().is_empty()
            && node.title.trim() == chapter.title.trim()
        {
            let chapter = node.children.remove(0);
            node.questions = chapter.questions;
            node.children = chapter.children;
        }
    }
    for child in &mut node.children {
        omit_redundant_category_chapter(child);
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;
    fn document(paths: Vec<Vec<(&str,&str)>>)->ClassroomDocument {
        serde_json::from_value(json!({"title":"选题","filename":"选题.html","generator_revision":"scope-test","course_id":"scope-test","teacher":false,
            "questions":paths.into_iter().enumerate().map(|(index,path)|json!({"id":format!("q{index}"),"label":format!("{}",index+7),
                "path":path.into_iter().map(|(kind,id)|json!({"id":id,"kind":kind,"title":"同名目录"})).collect::<Vec<_>>(),
                "source":{"id":"source","title":"来源"},"pages":[{"id":format!("p{index}"),"html":"<p>正文</p>"}]})).collect::<Vec<_>>() })).unwrap()
    }
    #[test]
    fn shared_ancestors_are_trimmed_by_identity_while_lesson_groups_are_retained() {
        let cases=[
            (vec![vec![("term","year"),("course","weekend")],vec![("term","year"),("course","practice")]],"term",2),
            (vec![vec![("term","one"),("course","same")],vec![("term","two"),("course","same")]],"",2),
            (vec![vec![("term","same"),("course","weekend")],vec![("course","same"),("chapter","other")]],"",2),
            (vec![vec![("course","c"),("chapter","ch"),("lesson","l"),("section","a")],vec![("course","c"),("chapter","ch"),("lesson","l"),("section","b")]],"lesson",2),
            (vec![vec![("course","c"),("chapter","ch"),("lesson","one"),("section","a")],vec![("course","c"),("chapter","ch"),("lesson","two"),("section","a")]],"chapter",2),
            (vec![vec![("course","c"),("chapter","one"),("lesson","l"),("section","a")],vec![("course","c"),("chapter","two"),("lesson","l"),("section","a")]],"course",2),
            (vec![vec![("course","one"),("chapter","ch"),("lesson","l"),("section","a")],vec![("course","two"),("chapter","ch"),("lesson","l"),("section","a")]],"",2),
            (vec![vec![("course","c"),("chapter","ch"),("lesson","l"),("topic","topic"),("section","a")]],"lesson",1),
            (vec![vec![]],"",0),
        ];
        for (paths,kind,children) in cases {
            let input=document(paths);let before=serde_json::to_value(&input).unwrap();
            let (root,labels)=tree(&input);
            assert_eq!(root.kind,kind);assert_eq!(root.children.len(),children);
            assert_eq!(labels[&0],"7");assert_eq!(serde_json::to_value(&input).unwrap(),before);
            // Changing every identity and display name keeps the same rule.
            let mut renamed=input.clone();for q in &mut renamed.questions {for n in &mut q.path{n.id=format!("renamed-{}",n.id);n.title="另一个名称".into();}}
            let (other,_)=tree(&renamed);assert_eq!(other.kind,kind);assert_eq!(other.children.len(),children);
        }
    }
    #[test]
    fn redundant_category_chapter_is_displayed_once_without_merging_siblings() {
        for prefix in ["first", "renamed"] {
            let mut input=document(vec![
                vec![("course","category"),("chapter","chapter"),("lesson","one")],
                vec![("course","category"),("chapter","chapter"),("lesson","two")],
                vec![("course","other"),("chapter","other-chapter"),("lesson","three")],
            ]);
            for q in &mut input.questions {for n in &mut q.path{n.id=format!("{prefix}-{}",n.id);n.title=format!("{prefix}同名");}}
            let before=serde_json::to_value(&input).unwrap();
            let (root,_)=tree(&input);
            assert_eq!(root.children.len(),2,"Same-titled sibling courses remain distinct");
            assert_eq!(root.children[0].children.iter().map(|n|n.kind.as_str()).collect::<Vec<_>>(),["lesson","lesson"]);
            assert_eq!(root.children[1].children[0].kind,"lesson");
            assert_eq!(serde_json::to_value(&input).unwrap(),before,"Stored paths are unchanged");
            let mut distinct=input.clone();distinct.questions[0].path[1].title="不同章名".into();distinct.questions[1].path[1].title="不同章名".into();
            assert_eq!(tree(&distinct).0.children[0].children[0].kind,"chapter");
            let mut multiple=input.clone();multiple.questions[1].path[1].id="second-chapter".into();
            assert_eq!(tree(&multiple).0.children[0].children.len(),2);
            assert_eq!(tree(&multiple).0.children[0].children[0].kind,"chapter");
            let mut direct=input.clone();direct.questions[1].path.truncate(1);
            assert_eq!(tree(&direct).0.children[0].children[0].kind,"chapter","Direct questions prevent skipping the category");
            input.questions.pop();
            let scoped=tree(&input).0;
            assert_eq!(scoped.kind,"chapter");
            assert_eq!(scoped.children.len(),2);
        }
    }
}
/// Capture the existing renderer's body/layout into the canonical authored page form.
pub(super) fn canonical_pages(document:&ClassroomDocument,assets:&mut dyn FnMut(&str)->Result<ClassroomAsset>)->Result<Vec<Value>> {
    // Answers are metadata and the normal teacher export renders them separately.
    let mut body_document=document.clone();body_document.teacher=false;
    let document=&body_document;
    let (_,labels)=tree(document);
    let mut builder=Builder{document,assets,used:HashSet::new(),pages:vec![],packed:BTreeMap::new(),encoded:BTreeMap::new(),instances:BTreeMap::new(),images:HashMap::new(),key_sources:HashMap::new(),labels,question_order:vec![],number:0,asset_bytes:0,encode_assets:false};
    let mut result=vec![];
    for index in 0..document.questions.len(){
        let start=builder.pages.len();builder.render_question(index,"canonical-root")?;
        let sources = builder.key_sources.clone();
        let mut pages=vec![];
        for (id,page) in &builder.pages[start..] {
            let root=math_bank_core::export_tree::parse(&page.html);
            let mut section=root.children.iter().find_map(Tree::element).cloned().ok_or_else(||invalid("课堂页面缺少根节点"))?;
            let classes:Vec<_>=section.attr("class").unwrap_or("").split_whitespace().filter(|c|!["slide","question","active"].contains(c)).map(str::to_owned).collect();
            fn clean(node:&mut Node,sources:&HashMap<String,String>)->Result<()> {
                if node.tag=="img" {if let Some(key)=node.attr("data-pack-asset"){let source=sources.get(key).ok_or_else(||invalid("课堂图片映射缺失"))?.clone();node.attrs.retain(|(key,_)|key!="data-pack-asset");node.set_attr("src",source);}}
                let mut children=vec![];
                for mut child in std::mem::take(&mut node.children){
                    if let Some(current)=child.element_mut(){
                        if ["slide-head","source-note","back-link","page-links","fig-tools"].iter().any(|c|current.has_class(c)){continue;}
                        clean(current,sources)?;
                    }children.push(child);
                }node.children=children;Ok(())
            }
            clean(&mut section,&sources)?;
            let mut section=builder.safe_html(&section.children.iter().map(Tree::serialize).collect::<String>(),true)?;
            fn order_attributes(node:&mut Node){node.attrs.sort_by(|a,b|a.0.cmp(&b.0));for child in node.children.iter_mut().filter_map(Tree::element_mut){order_attributes(child);}}
            order_attributes(&mut section);
            let mut nodes=vec![];walk(&section,&mut nodes);let mut figures=vec![];
            for group in nodes.iter().filter(|n|n.has_class("figure-group")){
                let mut inner=vec![];walk(group,&mut inner);
                if let (Some(fid),Some(img))=(group.attr("data-figure-id"),inner.iter().find(|n|n.tag=="img")){
                    let label=inner.iter().find(|n|n.has_class("figure-caption")).map(|n|plain_label(n)).unwrap_or_default();
                    figures.push(json!({"id":fid,"src":img.attr("src").unwrap_or(""),"alt":img.attr("alt").unwrap_or("题图"),"label":label,"layout_revision":group.attr("data-layout-revision").unwrap_or("")}));
                }
            }
            let html=section.children.iter().map(Tree::serialize).collect::<String>();
            let compact=classes.iter().any(|class|class=="compact");
            pages.push(json!({"id":id,"html":html,"layout":"authored","classes":classes,"figures":figures,"compact":compact,"compact_reason":if compact{"迁移保留已确认的30px课堂布局和字号"}else{""}}));
        }
        result.push(json!({"number":builder.labels[&index],"pages":pages}));
    }
    Ok(result)
}

pub(super) fn export(
    document: &ClassroomDocument,
    fonts: &ExportFonts,
    assets: &mut dyn FnMut(&str) -> Result<ClassroomAsset>,
) -> Result<String> {
    if document.questions.is_empty() || document.questions.len() > 10000 {
        return Err(invalid("课堂导出须包含1至10000道题目"));
    }
    fonts.validate()?;
    let (root, labels) = tree(document);
    let mut builder = Builder {
        document,
        assets,
        used: HashSet::new(),
        pages: vec![],
        packed: BTreeMap::new(),
        encoded: BTreeMap::new(),
        instances: BTreeMap::new(),
        images: HashMap::new(),
        key_sources: HashMap::new(),
        labels,
        question_order: vec![],
        number: 0,
        asset_bytes: 0,
        encode_assets:true,
    };
    let root_id = builder.catalog(&root, None, None, None, true, 0)?;
    builder.chain(&builder.question_order.clone());
    let pages = builder
        .pages
        .iter()
        .map(|(id, page)| (id.clone(), page.metadata.clone()))
        .collect::<BTreeMap<_, _>>();
    let course = json!({"version":1,"id":document.course_id,"title":document.title,"root":root_id,"pages":pages,"filename":document.filename,"generator_revision":document.generator_revision,"counts":{"questions":document.questions.len(),"pages":builder.question_order.len(),"figures":builder.instances.len()}});
    let pack = json!({"version":1,"maxMountedPages":3,"instances":builder.instances,"assets":builder.packed});
    let mut records = String::new();
    for (id, page) in &builder.pages {
        records.push_str(&format!(
            "<script type=\"application/json\" id=\"packed-page-{}\">{}</script>",
            esc(id),
            serialized(&json!(page.html))?
        ));
    }
    let root_html = builder
        .pages
        .iter()
        .find(|(id, _)| id == &root_id)
        .unwrap()
        .1
        .html
        .replacen("class=\"slide ", "class=\"slide active ", 1);
    let mut font_resources = String::new();
    let number_labels = builder.pages.iter().any(|(_, page)| crate::fonts::contains_number_label(&page.html));
    font_resources.push_str(&format!("<style>{}</style>",fonts.glyph_css(number_labels)));
    for face in fonts.faces() {
        if let Some(data) = &face.data {
            let mime = if data.starts_with(b"OTTO") {
                "font/otf"
            } else {
                "font/ttf"
            };
            font_resources.push_str(&format!("<style>@font-face{{font-family:'{}';src:url(data:{mime};base64,{});font-display:block;}}body{{font-family:'{}','{}',serif;}}math{{font-family:'{}',math;}}</style><template class=\"font-license\">{}</template>",face.family,STANDARD.encode(data),fonts.latin.family,fonts.chinese.family,fonts.math.family,esc(face.license.as_deref().unwrap_or(""))));
        }
    }
    let mut output=format!(
        "<!DOCTYPE html><html data-courseware-version=\"1\" data-device=\"classroom-touch\" lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no\"><title>{}</title>{}{font_resources}<script type=\"application/json\" id=\"course-data\">{}</script><script type=\"application/json\" id=\"portable-state\">{{\"ink\":{{}},\"figures\":{{}}}}</script><script type=\"application/json\" id=\"pack-data\">{}</script></head><body><div id=\"viewport\"><main id=\"deck\">{root_html}{}</main></div>{}<div id=\"packed-pages\" hidden>{records}</div><script id=\"course-runtime\">{}</script><div id=\"packed-assets\" hidden>",
        esc(&document.title),
        include_str!("../../resources/classroom/style.html"),
        serialized(&course)?,
        serialized(&pack)?,
        include_str!("../../resources/classroom/shell.html"),
        include_str!("../../resources/classroom/arrows.html"),
        format!("globalThis.MathBankOptionPolicy={};\n{}\n{}\n{}\n{}", include_str!("../../resources/classroom/option_policy.json"),include_str!("../../resources/classroom/layout.js"),
            include_str!("../../../../frontend/src/answerTypography.js").trim_start_matches("export "),
            include_str!("../../resources/classroom/answer_pages.js"), include_str!("../../resources/classroom/runtime.js"))
    );
    use std::fmt::Write as _;
    output.reserve(builder.encoded.values().map(|v|v.len()+128).sum());
    for (key,value) in builder.encoded {
        write!(output,r#"<script type="application/octet-stream" id="packed-asset-{key}">{value}</script>"#).unwrap();
    }
    output.push_str("</div></body></html>");
    Ok(output)
}

fn trim_tree_outer_ws(slice: &[Tree]) -> &[Tree] {
    let mut start = 0;
    let mut end = slice.len();
    while start < end && matches!(&slice[start], Tree::Text(text) if text.trim().is_empty()) {
        start += 1;
    }
    while end > start && matches!(&slice[end - 1], Tree::Text(text) if text.trim().is_empty()) {
        end -= 1;
    }
    &slice[start..end]
}

fn unwrap_tree_transparent(mut node: &Tree) -> &Tree {
    while let Some(element) = node.element() {
        if matches!(element.tag.as_str(), "mrow" | "mstyle") {
            let inner = trim_tree_outer_ws(&element.children);
            if inner.len() == 1 {
                node = &inner[0];
                continue;
            }
        }
        break;
    }
    node
}

fn parse_math_length_em(value: Option<&str>) -> Option<f64> {
    let value = value?.trim();
    if value == "0" {
        return Some(0.0);
    }
    let (number, factor) = if let Some(n) = value.strip_suffix("em") {
        (n, 1.0)
    } else if let Some(n) = value.strip_suffix("ex") {
        (n, 0.5)
    } else if let Some(n) = value.strip_suffix("pt") {
        (n, 1.0 / 10.5)
    } else if let Some(n) = value.strip_suffix("px") {
        (n, 0.75 / 10.5)
    } else {
        return None;
    };
    number
        .trim()
        .parse::<f64>()
        .ok()
        .map(|n| n * factor)
        .filter(|n| n.is_finite() && *n >= 0.0)
}

fn is_tree_enclosed_label_char(text: &str) -> bool {
    let mut chars = text.trim().chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(c), None)
            if ('\u{2460}'..='\u{2473}').contains(&c) || ('\u{2474}'..='\u{2487}').contains(&c)
    )
}

fn is_tree_label_digits(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 2
        && trimmed.starts_with(|c: char| ('1'..='9').contains(&c))
        && trimmed.bytes().all(|b| b.is_ascii_digit())
}

fn is_tree_horizontal_separator(item: &Tree) -> bool {
    match unwrap_tree_transparent(item) {
        Tree::Text(text) => text.chars().all(char::is_whitespace),
        Tree::Element(element) if element.tag == "mspace" => {
            parse_math_length_em(element.attr("width")).is_some_and(|em| em > 0.0)
        }
        Tree::Element(element)
            if matches!(element.tag.as_str(), "mi" | "mn" | "mo" | "mtext" | "ms") =>
        {
            let text = element.text();
            !text.is_empty() && text.chars().all(char::is_whitespace)
        }
        _ => false,
    }
}

fn is_tree_explicit_gap(item: &Tree) -> bool {
    match unwrap_tree_transparent(item) {
        Tree::Text(text) => !text.is_empty() && text.chars().all(char::is_whitespace),
        Tree::Element(element) if element.tag == "mspace" => {
            parse_math_length_em(element.attr("width")).is_some_and(|em| em >= 0.25)
        }
        Tree::Element(element)
            if matches!(element.tag.as_str(), "mi" | "mn" | "mo" | "mtext" | "ms") =>
        {
            let text = element.text();
            !text.is_empty() && text.chars().all(char::is_whitespace)
        }
        _ => false,
    }
}

fn has_tree_semantic_math(items: &[Tree]) -> bool {
    items.iter().any(|item| match item {
        Tree::Text(text) => text.chars().any(|c| !c.is_whitespace()),
        Tree::Element(element) if element.tag == "mspace" => false,
        Tree::Element(element) if matches!(element.tag.as_str(), "mrow" | "mstyle") => {
            has_tree_semantic_math(&element.children)
        }
        Tree::Element(element) => element.text().chars().any(|c| !c.is_whitespace()) || !element.children.is_empty(),
    })
}

fn is_tree_trailing_punctuation(item: &Tree) -> Option<Tree> {
    match unwrap_tree_transparent(item) {
        Tree::Text(text) if matches!(text.trim(), "," | "，" | ";" | "；") => {
            Some(Tree::Text(text.trim().to_owned()))
        }
        Tree::Element(element)
            if matches!(element.tag.as_str(), "mo" | "mtext")
                && element.attr("form").is_none()
                && matches!(element.text().trim(), "," | "，" | ";" | "；") =>
        {
            Some(Tree::Element(element.clone()))
        }
        _ => None,
    }
}

fn normalize_label_element(node: &Node) -> Node {
    let mut cloned = node.clone();
    if matches!(cloned.tag.as_str(), "mi" | "mo" | "mn" | "mtext" | "ms") {
        cloned.set_attr("mathvariant", "normal");
        let trimmed = cloned.text().trim().to_owned();
        cloned.children = vec![Tree::Text(trimmed)];
    } else {
        for child in &mut cloned.children {
            if let Some(el) = child.element_mut() {
                *el = normalize_label_element(el);
            }
        }
    }
    cloned
}

fn parse_tree_paren_number_token(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if let Some(inner) = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        if is_tree_label_digits(inner) {
            return Some(format!("({})", inner.trim()));
        }
    }
    if let Some(inner) = trimmed.strip_prefix('（').and_then(|s| s.strip_suffix('）')) {
        if is_tree_label_digits(inner) {
            return Some(format!("（{}）", inner.trim()));
        }
    }
    None
}

fn tree_token_text(item: &Tree) -> Option<(&Node, String)> {
    match unwrap_tree_transparent(item) {
        Tree::Element(element)
            if matches!(element.tag.as_str(), "mi" | "mn" | "mo" | "mtext" | "ms") =>
        {
            Some((element, element.text()))
        }
        _ => None,
    }
}

fn match_tree_three_item_paren(open: &Tree, num: &Tree, close: &Tree) -> Option<Vec<Tree>> {
    let (open_el, open_text) = tree_token_text(open)?;
    let (num_el, num_text) = tree_token_text(num)?;
    let (close_el, close_text) = tree_token_text(close)?;
    if !matches!((open_text.trim(), close_text.trim()), ("(", ")") | ("（", "）")) {
        return None;
    }
    if open_el.attr("form").is_some_and(|v| !v.eq_ignore_ascii_case("prefix"))
        || close_el.attr("form").is_some_and(|v| !v.eq_ignore_ascii_case("postfix"))
    {
        return None;
    }
    if !is_tree_label_digits(&num_text) {
        return None;
    }
    Some(vec![
        Tree::Element(normalize_label_element(open_el)),
        Tree::Element(normalize_label_element(num_el)),
        Tree::Element(normalize_label_element(close_el)),
    ])
}

fn match_tree_single_paren_label(item: &Tree) -> Option<Vec<Tree>> {
    let inner = unwrap_tree_transparent(item);
    let Tree::Element(element) = inner else {
        if let Tree::Text(text) = inner {
            if let Some(formatted) = parse_tree_paren_number_token(text) {
                let mut mtext = Node::new("mtext");
                mtext.set_attr("mathvariant", "normal");
                mtext.children.push(Tree::Text(formatted));
                return Some(vec![Tree::Element(mtext)]);
            }
        }
        return None;
    };
    if element.tag == "mfenced" {
        let open = element.attr("open").unwrap_or("(");
        let close = element.attr("close").unwrap_or(")");
        let inner_items = trim_tree_outer_ws(&element.children);
        if matches!((open, close), ("(", ")") | ("（", "）")) && inner_items.len() == 1 {
            if let Some((_, num_text)) = tree_token_text(&inner_items[0]) {
                if is_tree_label_digits(&num_text) {
                    return Some(vec![Tree::Element(normalize_label_element(element))]);
                }
            } else if let Tree::Text(t) = unwrap_tree_transparent(&inner_items[0]) {
                if is_tree_label_digits(t) {
                    return Some(vec![Tree::Element(normalize_label_element(element))]);
                }
            }
        }
    }
    if matches!(element.tag.as_str(), "mi" | "mn" | "mo" | "mtext" | "ms")
        && element.attr("form").is_none()
    {
        if let Some(formatted) = parse_tree_paren_number_token(&element.text()) {
            let mut cloned = element.clone();
            cloned.set_attr("mathvariant", "normal");
            cloned.children = vec![Tree::Text(formatted)];
            return Some(vec![Tree::Element(cloned)]);
        }
    }
    if matches!(element.tag.as_str(), "mrow" | "mstyle") {
        let children = trim_tree_outer_ws(&element.children);
        if children.len() == 3 {
            return match_tree_three_item_paren(&children[0], &children[1], &children[2]);
        }
    }
    None
}

fn extract_tree_trailing_equation_label(mtd: &Node) -> Option<(Vec<Tree>, Vec<Tree>)> {
    let mut items = trim_tree_outer_ws(&mtd.children);
    while items.len() == 1 {
        if let Some(el) = items[0].element() {
            if matches!(el.tag.as_str(), "mrow" | "mstyle") {
                items = trim_tree_outer_ws(&el.children);
                continue;
            }
        }
        break;
    }
    let mut end = items.len();
    while end > 0 && is_tree_horizontal_separator(&items[end - 1]) {
        end -= 1;
    }
    let mut trailing_punct = None;
    if end > 0 {
        if let Some(punct) = is_tree_trailing_punctuation(&items[end - 1]) {
            trailing_punct = Some(punct);
            end -= 1;
            while end > 0 && is_tree_horizontal_separator(&items[end - 1]) {
                end -= 1;
            }
        }
    }
    if end < 2 {
        return None;
    }
    let enclosed_label = match unwrap_tree_transparent(&items[end - 1]) {
        Tree::Element(el)
            if matches!(el.tag.as_str(), "mi" | "mo" | "mn" | "mtext" | "ms")
                && el.attr("form").is_none()
                && is_tree_enclosed_label_char(&el.text()) =>
        {
            Some((end - 1, vec![Tree::Element(normalize_label_element(el))]))
        }
        Tree::Text(text) if is_tree_enclosed_label_char(text) => {
            let mut mtext = Node::new("mtext");
            mtext.set_attr("mathvariant", "normal");
            mtext.children.push(Tree::Text(text.trim().to_owned()));
            Some((end - 1, vec![Tree::Element(mtext)]))
        }
        _ => None,
    };
    let (label_start, mut label_nodes, require_explicit_gap) =
        if let Some((idx, nodes)) = enclosed_label {
            (idx, nodes, false)
        } else if let Some(nodes) = match_tree_single_paren_label(&items[end - 1]) {
            (end - 1, nodes, true)
        } else if end >= 4 {
            let nodes = match_tree_three_item_paren(&items[end - 3], &items[end - 2], &items[end - 1])?;
            (end - 3, nodes, true)
        } else {
            return None;
        };
    let mut body_end = label_start;
    let mut has_explicit_gap = false;
    while body_end > 0 && is_tree_horizontal_separator(&items[body_end - 1]) {
        has_explicit_gap |= is_tree_explicit_gap(&items[body_end - 1]);
        body_end -= 1;
    }
    if require_explicit_gap && !has_explicit_gap {
        return None;
    }
    let body_slice = &items[..body_end];
    if !has_tree_semantic_math(body_slice) {
        return None;
    }
    if let Some(punct) = trailing_punct {
        label_nodes.push(punct);
    }
    Some((body_slice.to_vec(), label_nodes))
}

fn align_mtable_equation_labels(mtable: &mut Node) {
    if !mtable.children.iter().all(|child| match child {
        Tree::Text(text) => text.trim().is_empty(),
        Tree::Element(el) => el.tag == "mtr",
    }) {
        return;
    }
    let mut row_mtds = Vec::new();
    for child in &mtable.children {
        if let Some(mtr) = child.element() {
            if !mtr.children.iter().all(|c| match c {
                Tree::Text(text) => text.trim().is_empty(),
                Tree::Element(el) => el.tag == "mtd",
            }) {
                return;
            }
            let cells: Vec<&Node> = mtr.children.iter().filter_map(Tree::element).collect();
            if cells.len() != 1 {
                return;
            }
            row_mtds.push(cells[0]);
        }
    }
    if row_mtds.len() < 2 {
        return;
    }
    let specified_first = mtable
        .attr("columnalign")
        .and_then(|value| value.split_whitespace().next());
    if specified_first.is_some_and(|v| !matches!(v, "left" | "center" | "right")) {
        return;
    }
    let mut col0_explicit = specified_first;
    let mut has_explicit = specified_first.is_some();
    for mtd in &row_mtds {
        if let Some(align) = mtd.attr("columnalign") {
            if !matches!(align, "left" | "center" | "right") {
                return;
            }
            has_explicit = true;
            if let Some(prev) = col0_explicit {
                if prev != align {
                    return;
                }
            } else {
                col0_explicit = Some(align);
            }
        }
    }
    let resolved_col0 = col0_explicit.unwrap_or("center");
    if resolved_col0 == "right" {
        return;
    }
    let col0_align = if has_explicit { resolved_col0 } else { "left" }.to_owned();
    let extracted: Vec<Option<(Vec<Tree>, Vec<Tree>)>> = row_mtds
        .iter()
        .map(|mtd| extract_tree_trailing_equation_label(mtd))
        .collect();
    if extracted.iter().filter(|entry| entry.is_some()).count() < 2 {
        return;
    }
    mtable.set_attr("columnalign", format!("{col0_align} left"));
    let mut split_iter = extracted.into_iter();
    for child in &mut mtable.children {
        let Some(mtr) = child.element_mut() else {
            continue;
        };
        let Some(split) = split_iter.next() else {
            break;
        };
        let mut original_mtd = mtr
            .children
            .iter()
            .filter_map(|c| c.element().cloned())
            .next()
            .unwrap();
        original_mtd.set_attr("columnalign", &col0_align);
        let mut label_mtd = Node::new("mtd");
        label_mtd.set_attr("columnalign", "left");
        if let Some((body_nodes, label_nodes)) = split {
            original_mtd.children = body_nodes;
            label_mtd.children = label_nodes;
        }
        mtr.children = vec![Tree::Element(original_mtd), Tree::Element(label_mtd)];
    }
}

use math_bank_core::asset_maintenance::option_policy;
fn option_width(count:usize)->f64{300_f64.min((1428. - (count - 1) as f64 * option_policy().gap_x_semantic) / count as f64)}
