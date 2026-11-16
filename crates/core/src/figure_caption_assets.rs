//! Reviewed external-caption maintenance; stable figure identities and source
//! evidence remain intact. The caller verifies caption-only pixel differences.
use crate::{
    CoreError,
    export_tree::{Node, Tree},
};
use serde::Deserialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    id: String,
    src: String,
    new_src: String,
    source_size: [u32; 2],
    image_size: [u32; 2],
    label: String,
}
fn invalid(message: &str) -> CoreError {
    CoreError::InvalidInput(format!("图注外置维护：{message}"))
}
fn caption(n: &Node) -> bool {
    n.has_class("figure-caption") || n.tag == "figcaption"
}
fn transformed(
    html: &str,
    specs: &HashMap<String, Spec>,
    seen: &mut HashSet<String>,
) -> Result<String, CoreError> {
    fn visit(
        n: &mut Node,
        specs: &HashMap<String, Spec>,
        seen: &mut HashSet<String>,
    ) -> Result<(), CoreError> {
        if n.has_class("figure-group")
            && let Some(s) = n.attr("data-figure-id").and_then(|id| specs.get(id))
        {
            if n.attr("data-print-role") == Some("composite")
                || n.has_attr("data-print-panel-rows")
                || n.has_attr("data-print-panel-columns")
            {
                return Err(invalid("组合图不参与本次维护"));
            }
            if !seen.insert(s.id.clone()) {
                return Err(invalid("同一正文中的图形身份重复"));
            }
            let mut images = 0;
            fn image(n: &mut Node, s: &Spec, count: &mut usize) -> Result<(), CoreError> {
                if n.tag == "img" {
                    if n.attr("data-print-role") == Some("composite")
                        || n.has_attr("data-print-panel-rows")
                        || n.has_attr("data-print-panel-columns")
                    {
                        return Err(invalid("组合图不参与本次维护"));
                    }
                    if n.attr("src") != Some(s.src.as_str())
                        && n.attr("src") != Some(s.new_src.as_str())
                    {
                        return Err(invalid("原素材冲突"));
                    }
                    n.set_attr("src", &s.new_src);
                    n.set_attr("width", s.image_size[0].to_string());
                    n.set_attr("height", s.image_size[1].to_string());
                    *count += 1;
                }
                for c in n.children.iter_mut().filter_map(Tree::element_mut) {
                    image(c, s, count)?;
                }
                Ok(())
            }
            image(n, s, &mut images)?;
            if images != 1 {
                return Err(invalid("独立题图必须只有一幅素材"));
            }
            let captions = n
                .children
                .iter()
                .filter_map(Tree::element)
                .filter(|c| caption(c))
                .collect::<Vec<_>>();
            if captions.len() > 1
                || captions
                    .first()
                    .is_some_and(|c| !c.text().trim().is_empty() && c.text() != s.label)
            {
                return Err(invalid("现有图注冲突"));
            }
            n.children.retain(|c| !c.element().is_some_and(caption));
            let mut label = Node::new("div");
            label.set_attr("class", "figure-caption");
            label.children.push(Tree::Text(s.label.clone()));
            n.children.push(label.into());
            n.set_attr("data-asset-id", format!("caption-{}", &s.new_src[8..40]));
            n.set_attr("data-layout-revision", "external-caption-v1");
        }
        for c in n.children.iter_mut().filter_map(Tree::element_mut) {
            visit(c, specs, seen)?;
        }
        Ok(())
    }
    let old_count = seen.len();
    let mut root = crate::export_tree::parse(html);
    visit(&mut root, specs, seen)?;
    Ok(if seen.len() == old_count {
        html.into()
    } else {
        root.serialize()
    })
}

pub(crate) fn apply(
    record: &mut Value,
    changes: &Map<String, Value>,
    assets: &Path,
) -> Result<(), CoreError> {
    if changes.len() != 1 {
        return Err(invalid("只接受figure_caption_assets参数"));
    }
    let list: Vec<Spec> = serde_json::from_value(
        changes
            .get("figure_caption_assets")
            .cloned()
            .ok_or_else(|| invalid("缺少参数"))?,
    )
    .map_err(|_| invalid("参数结构无效"))?;
    if list.is_empty() {
        return Err(invalid("清单不能为空"));
    }
    let mut specs = HashMap::new();
    for s in list {
        let name = s
            .new_src
            .strip_prefix("/assets/")
            .filter(|name| {
                name.is_ascii()
                    && name.len() == 68
                    && name.ends_with(".png")
                    && name[..64].bytes().all(|c| c.is_ascii_hexdigit())
            })
            .ok_or_else(|| invalid("新素材必须使用PNG内容地址"))?;
        if s.id.is_empty()
            || s.label.trim().is_empty()
            || s.label.len() > 512
            || s.label.contains(['<', '>', '\r', '\n'])
            || s.source_size.contains(&0)
            || s.image_size.contains(&0)
            || s.image_size[0] != s.source_size[0]
            || s.image_size[1] > s.source_size[1]
        {
            return Err(invalid("只允许保留整幅宽度的图注外置"));
        }
        let bytes = std::fs::read(assets.join(name))?;
        if hex::encode(Sha256::digest(&bytes)) != name[..64]
            || bytes.len() < 24
            || &bytes[..8] != b"\x89PNG\r\n\x1a\n"
            || [
                u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
                u32::from_be_bytes(bytes[20..24].try_into().unwrap()),
            ] != s.image_size
        {
            return Err(invalid("新素材字节或尺寸不符"));
        }
        if specs.insert(s.id.clone(), s).is_some() {
            return Err(invalid("图形身份重复"));
        }
    }
    let layouts = record["course_layout"]
        .as_array()
        .ok_or_else(|| invalid("缺少课堂图形声明"))?;
    for s in specs.values() {
        let figures = layouts
            .iter()
            .flat_map(|p| p["figures"].as_array().into_iter().flatten())
            .filter(|f| f["id"] == s.id)
            .collect::<Vec<_>>();
        if figures.len() != 1
            || figures[0]["src"] != s.src && figures[0]["src"] != s.new_src
            || figures[0]["label"]
                .as_str()
                .is_some_and(|l| !l.is_empty() && l != s.label)
        {
            return Err(invalid("原实例或图注冲突"));
        }
        if record["print_layout"]["figures"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|h| h["id"] == s.id && (h["role"] == "composite" || h.get("panel_grid").is_some()))
        {
            return Err(invalid("组合图不参与本次维护"));
        }
    }
    let before = record["pages"]
        .as_array()
        .ok_or_else(|| invalid("缺少正文页"))?
        .clone();
    let old_stem = record["stem_html"]
        .as_str()
        .ok_or_else(|| invalid("缺少题干"))?
        .to_owned();
    let (mut stem, mut at, mut seen) = (String::new(), 0, HashSet::new());
    for (i, page) in before.iter().enumerate() {
        let old = page["html"].as_str().ok_or_else(|| invalid("正文无效"))?;
        // A classroom continuation may repeat the same stable figure. Reject
        // duplicate identities inside one page, but update every continuation.
        let mut page_seen = HashSet::new();
        let new = transformed(old, &specs, &mut page_seen)?;
        seen.extend(page_seen);
        record["pages"][i]["html"] = new.clone().into();
        let pos = old_stem[at..]
            .find(old)
            .ok_or_else(|| invalid("题干与正文页不一致"))?
            + at;
        stem.push_str(&old_stem[at..pos]);
        stem.push_str(&new);
        at = pos + old.len();
    }
    if seen.len() != specs.len() {
        return Err(invalid("正文图形与声明不一致"));
    }
    stem.push_str(&old_stem[at..]);
    record["stem_html"] = stem.into();
    for layout in record["course_layout"].as_array_mut().unwrap() {
        let local = layout["figures"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                f["id"]
                    .as_str()
                    .and_then(|id| specs.get(id))
                    .map(|s| (s.id.clone(), s.clone()))
            })
            .collect::<HashMap<_, _>>();
        if local.is_empty() {
            continue;
        }
        if layout["layout"] == "authored" {
            let mut seen = HashSet::new();
            let html = transformed(
                layout["html"]
                    .as_str()
                    .ok_or_else(|| invalid("课堂正文无效"))?,
                &local,
                &mut seen,
            )?;
            if seen.len() != local.len() {
                return Err(invalid("课堂图形与声明不一致"));
            }
            layout["html"] = html.into();
        }
        for f in layout["figures"].as_array_mut().unwrap() {
            if let Some(s) = f["id"].as_str().and_then(|id| local.get(id)) {
                f["src"] = s.new_src.clone().into();
                f["label"] = s.label.clone().into();
                f["asset_id"] = format!("caption-{}", &s.new_src[8..40]).into();
                f["layout_revision"] = "external-caption-v1".into();
            }
        }
    }
    if let Some(hints) = record
        .get_mut("print_layout")
        .and_then(|p| p.get_mut("figures"))
        .and_then(Value::as_array_mut)
    {
        for h in hints {
            if let Some(s) = h["id"].as_str().and_then(|id| specs.get(id)) {
                if h["label"]
                    .as_str()
                    .is_some_and(|l| !l.is_empty() && l != s.label)
                {
                    return Err(invalid("人工打印图注冲突"));
                }
                if h.get("label").is_some() {
                    h["label"] = s.label.clone().into();
                }
            }
        }
    }
    crate::question_edit::validate_edited_question_content(record, assets)?;
    Ok(())
}
