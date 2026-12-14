use super::*;
use crate::course_merge::matches_compatibility_pages;
use crate::export_tree::{Node, Tree};
use rusqlite::OptionalExtension;

#[derive(serde::Deserialize)]
pub struct OptionPolicy {
    #[serde(rename="gapX4Col")]
    pub gap_x4_col: f64,
    #[serde(rename="gapXSemantic")]
    pub gap_x_semantic: f64,
    #[serde(rename="gapXSameHeight")]
    pub gap_x_same_height: f64,
    #[serde(rename="gapXWideGrid")]
    pub gap_x_wide_grid: f64,
    #[serde(rename="gapXNarrowGrid")]
    pub gap_x_narrow_grid: f64,
    #[serde(rename="gapY")]
    pub gap_y: f64,
    #[serde(rename="cardPadding")]
    pub card_padding: f64,
    #[serde(rename="singleRowMaxRatio")]
    pub single_row_max_ratio: f64,
    #[serde(rename="multiRowMaxRatio")]
    pub multi_row_max_ratio: f64,
    #[serde(rename="minRatio")]
    pub min_ratio: f64,
    #[serde(rename="fallbackRatio")]
    pub fallback_ratio: f64,
    #[serde(rename="spreadThreshold")]
    pub spread_threshold: f64,
    #[serde(rename="longEdgeFloor")]
    pub long_edge_floor: f64,
    #[serde(rename="maxSlotHeight")]
    pub max_slot_height: f64,
    #[serde(rename="minInkGapPx")]
    pub min_ink_gap_px: f64,
    #[serde(rename="revision")]
    pub revision: String,
}
pub fn option_policy()-> &'static OptionPolicy {
    static POLICY: OnceLock<OptionPolicy>=OnceLock::new();
    POLICY.get_or_init(||serde_json::from_str(include_str!("../../../render/resources/classroom/option_policy.json")).expect("valid classroom option policy"))
}

#[derive(Debug)]
pub struct OptionSlot {
    pub height: f64,
    pub slot_ratio: f64,
    pub floor_exceeded: bool,
}
pub fn compute_option_slot(ratios: &[f64], inner_width: f64) -> Option<OptionSlot> {
    compute_option_slot_with_max_ratio(ratios, inner_width, option_policy().single_row_max_ratio)
}
pub fn compute_option_slot_with_max_ratio(
    ratios: &[f64],
    inner_width: f64,
    max_ratio: f64,
) -> Option<OptionSlot> {
    if ratios.is_empty()
        || ratios
            .iter()
            .chain([&inner_width, &max_ratio])
            .any(|r| !r.is_finite() || *r <= 0.)
    {
        return None;
    }
    let mut t = ratios.to_vec();
    t.sort_by(f64::total_cmp);
    let n = t.len();
    let m = (t[(n - 1) / 2] + t[n / 2]) / 2.;
    let policy=option_policy();
    let upper = max_ratio.max(policy.min_ratio);
    let h0 = inner_width
        / if t[n - 1] > policy.spread_threshold * t[0] {
            policy.fallback_ratio
        } else {
            m.clamp(policy.min_ratio, upper)
        };
    let floor = policy.long_edge_floor * inner_width / t[0].max(1.);
    let height = h0.max(floor).min(policy.max_slot_height);
    Some(OptionSlot {
        height,
        slot_ratio: inner_width / height,
        floor_exceeded: floor > policy.max_slot_height,
    })
}

struct AssetDim {
    w: f64,
    h: f64,
    same_height_group: Option<String>,
}
fn dimensions(dir: &Path, src: &str) -> Result<AssetDim, CoreError> {
    let file = src
        .strip_prefix("/assets/")
        .filter(|s| asset_file_pattern().is_match(s))
        .ok_or_else(|| invalid("无效选项图路径"))?;
    let path = dir.join(file);
    if !file.ends_with(".svg") {
        let (w, h) = image::image_dimensions(path).map_err(|e| invalid(e.to_string()))?;
        if w > 0 && h > 0 {
            return Ok(AssetDim { w: w.into(), h: h.into(), same_height_group: None });
        }
    } else {
        let raw = fs::read_to_string(path)?;
        let mut reader = quick_xml::Reader::from_str(&raw);
        loop {
            use quick_xml::events::Event;
            match reader.read_event().map_err(|e| invalid(e.to_string()))? {
                Event::Start(tag) | Event::Empty(tag) => {
                    if tag.local_name().as_ref() == b"svg"
                        && let Some(v) = tag
                            .try_get_attribute("viewBox")
                            .map_err(|e| invalid(e.to_string()))?
                    {
                        let nums = std::str::from_utf8(&v.value)
                            .unwrap_or("")
                            .split(|c: char| c.is_whitespace() || c == ',')
                            .filter(|s| !s.is_empty())
                            .map(str::parse::<f64>)
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| invalid(e.to_string()))?;
                        if let [_, _, w, h] = nums.as_slice()
                            && nums.iter().all(|x| x.is_finite())
                            && *w > 0.
                            && *h > 0.
                        {
                            let group = tag
                                .try_get_attribute("data-shared-viewbox-group")
                                .map_err(|e| invalid(e.to_string()))?
                                .and_then(|a| std::str::from_utf8(&a.value).ok().map(str::to_owned))
                                .filter(|s| !s.trim().is_empty());
                            let same_h = tag
                                .try_get_attribute("data-shared-scale-mode")
                                .map_err(|e| invalid(e.to_string()))?
                                .and_then(|a| std::str::from_utf8(&a.value).ok().map(str::to_owned))
                                .as_deref()
                                == Some("same-height");
                            return Ok(AssetDim {
                                w: *w,
                                h: *h,
                                same_height_group: if same_h { group } else { None },
                            });
                        }
                    }
                    break;
                }
                Event::Eof => break,
                _ => (),
            }
        }
    }
    Err(invalid(format!("选项图尺寸无效 {src}")))
}

fn labels(figures: &[Value], marked: bool) -> bool {
    figures.iter().enumerate().all(|(i, f)| {
        let l = f["label"].as_str().unwrap_or("").trim();
        let letter = ["A", "B", "C", "D"][i];
        l == letter
            || l == format!("{letter}.")
            || marked
                && (l.starts_with(&format!("{letter}. "))
                    || l == ["①", "②", "③", "④"][i]
                    || l == format!("（{}）", i + 1))
    })
}
fn px(g: &Node, key: &str) -> Option<f64> {
    g.attr("style")?.split(';').find_map(|part| {
        let (k, v) = part.split_once(':')?;
        if key != k.trim() {
            return None;
        }
        v.trim().strip_suffix("px")?.parse().ok()
    })
}
fn automatic(g: &Node, f: &Value) -> bool {
    let revision = g
        .attr("data-layout-revision")
        .or(f["layout_revision"].as_str())
        .unwrap_or("");
    if g.attr("data-original") == Some("0")
        || g.has_attr("data-manual")
        || revision.contains("manual")
        || (!revision.is_empty()
            && !revision.contains("scheme3")
            && !revision.starts_with("options-")
            && !revision.starts_with("authoring-"))
    {
        return false;
    }
    [("left", "x"), ("top", "y"), ("width", "width")]
        .iter()
        .all(|(prop, key)| {
            let Some(p) = px(g, prop) else { return false };
            p.is_finite()
                && f["placement"][key]
                    .as_f64()
                    .is_some_and(|v| (p - v).abs() < 0.1)
                && g.attr(&format!("data-base-{prop}")).is_none_or(|b| {
                    b.trim_end_matches("px")
                        .parse::<f64>()
                        .is_ok_and(|v| (v - p).abs() < 0.1)
                })
        })
}

// Keep the original right-hand panel boundary. Reserve 20 px padding/border,
// 10 px caption gap and up to 48 px of caption line height.
fn has_text_options(node: &Node) -> bool {
    node.has_class("options")
        || node
            .children
            .iter()
            .filter_map(Tree::element)
            .any(has_text_options)
}
fn fit(
    groups: &[&Node],
    dims: &[AssetDim],
    same_height: bool,
    stem: &str,
    text_options: bool,
) -> Option<Vec<(f64, f64, f64, f64)>> {
    let policy=option_policy();
    let ratios: Vec<f64> = dims.iter().map(|d| d.w / d.h).collect();
    let top = px(groups[0], "top")?;
    let n = groups.len();
    let cols = groups
        .iter()
        .take_while(|g| (px(g, "top").unwrap() - top).abs() <= 2.)
        .count();
    if cols != n && !(cols == 2 && n == 4) {
        return None;
    }
    let right = groups
        .iter()
        .map(|g| px(g, "left").unwrap() + px(g, "width").unwrap())
        .fold(0., f64::max)
        .min(1514.);
    let left = groups
        .iter()
        .map(|g| px(g, "left").unwrap())
        .fold(right, f64::min)
        .max(86.);
    for row in groups.chunks(cols) {
        let y = px(row[0], "top")?;
        if y < top
            || row.iter().any(|g| (px(g, "top").unwrap() - y).abs() > 2.)
            || row.windows(2).any(|r| {
                px(r[0], "left").unwrap() + px(r[0], "width").unwrap()
                    > px(r[1], "left").unwrap() + 0.1 || (n==4 && {
                    let g=px(r[1],"left").unwrap()-px(r[0],"left").unwrap()-px(r[0],"width").unwrap();
                    let allowed = [20., 24., 35., 36., policy.gap_x4_col, policy.gap_x_wide_grid, policy.gap_x_same_height];
                    allowed.iter().all(|target| (g - *target).abs() > 2.)
                })
            })
        {
            return None;
        }
    }
    if cols < n
        && (px(groups[cols], "top")? <= top + 2.
            || groups.chunks(cols).any(|row| {
                let end = |g: &Node| px(g, "left").unwrap() + px(g, "width").unwrap();
                (end(row[1]) - right).abs() > 2.
                    
            }))
    {
        return None;
    }
    let aligned=right>=1500. || (left+right-1600.).abs()<=2.;
    let full = n == cols && n == 4 && aligned;
    let wide_grid = cols < n && !text_options && left < 750. && aligned;
    // A long prose stem may wrap differently in a combined deck. Reserve
    // complete lines at the standard 35 px body size and 1.65 line height.
    let top = if full || wide_grid {
        let units = stem
            .chars()
            .map(|ch| if ch.is_ascii() { 0.6 } else { 1. })
            .sum::<f64>();
        top.max(180. + 57.75 * ((units / (1428. / 35.)).ceil() - 1.))
    } else {
        top
    };
    if same_height && full {
        // Shared-scale same-height family: allocate widths proportionally to
        // natural SVG width so every figure renders at one physical scale and
        // height without padding wide whitespace into narrow members.
        let gap = policy.gap_x_same_height;
        let sum_w: f64 = dims.iter().map(|d| d.w).sum();
        let h_shared = dims.iter().map(|d| d.h).fold(0., f64::max);
        let avail_img = 1428. - n as f64 * policy.card_padding - (n - 1) as f64 * gap;
        if !(sum_w > 0. && h_shared > 0. && avail_img > 0.) {
            return None;
        }
        let mut scale = (avail_img / sum_w).min(policy.max_slot_height / h_shared);
        loop {
            let ws: Vec<f64> = dims.iter().map(|d| d.w * scale + policy.card_padding).collect();
            let total_w = ws.iter().sum::<f64>() + (n - 1) as f64 * gap;
            let start_x = 800. - total_w / 2.;
            let bottom = if start_x < 222. { 707. } else { 740. };
            let slot_h = h_shared * scale;
            if slot_h + top + 78. <= bottom + 0.01 && ws.iter().all(|w| *w >= 100.) {
                let mut x = start_x;
                let mut positions = Vec::with_capacity(n);
                for (i, w) in ws.into_iter().enumerate() {
                    positions.push((x, top, w, dims[i].w / dims[i].h));
                    x += w + gap;
                }
                return Some(positions);
            }
            let max_scale = (bottom - top - 78.) / h_shared;
            if max_scale <= 0. || max_scale >= scale - 1e-6 {
                return None;
            }
            scale = max_scale;
        }
    }
    let gap=if full {policy.gap_x4_col} else if wide_grid {policy.gap_x_wide_grid} else {policy.gap_x_narrow_grid};
    let region = if full || wide_grid { 1428. } else { right - left };
    let mut width = ((region - gap * (cols - 1) as f64) / cols as f64).min(if n == cols {
        342.
    } else {
        groups
            .iter()
            .map(|g| px(g, "width").unwrap())
            .fold(0., f64::max)
    });
    while width >= 100. {
        let x = if full || wide_grid {
            800. - (cols as f64 * (width + gap) - gap) / 2.
        } else {
            right - (cols as f64 * (width + gap) - gap)
        };
        let mut y = top;
        let mut positions = Vec::new();
        for row in ratios.chunks(cols) {
            // In multi-row grids of uniformly wide landscape figures, capping
            // the slot ratio at 1.45 pads pure vertical whitespace and forces
            // card width down. Allow tightening up to the tallest row item.
            let max_ratio = if cols < n {
                let row_min = row.iter().copied().fold(f64::INFINITY, f64::min);
                row_min.clamp(policy.single_row_max_ratio,policy.multi_row_max_ratio)
            } else {
                policy.single_row_max_ratio
            };
            let slot = compute_option_slot_with_max_ratio(row, width - policy.card_padding, max_ratio)?;
            // The back link starts at y=725 and extends to x=204. Reserve the 18 px gap.
            let bottom = if x < 222. { 707. } else { 740. };
            if slot.floor_exceeded || y + slot.height + 78. > bottom {
                break;
            }
            for i in 0..cols {
                positions.push((x + i as f64 * (width + gap), y, width, slot.slot_ratio));
            }
            y += slot.height + 77.5 + policy.gap_y;
        }
        if positions.len() == n {
            return Some(positions);
        }
        width -= 1.;
    }
    None
}

fn normalize_page(page: &mut Value, dir: &Path) -> Result<&'static str, CoreError> {
    let Some(fs) = page["figures"].as_array() else {
        return Ok("no_group");
    };
    if !(2..=4).contains(&fs.len()) {
        return Ok("count");
    }
    let semantic = page["layout"] == "options";
    if !semantic && page["layout"] != "authored" {
        return Ok("layout");
    }
    let html = page["html"].as_str().unwrap_or_default();
    let root = crate::export_tree::parse(html);
    let groups = root
        .children
        .iter()
        .filter_map(Tree::element)
        .filter(|g| g.has_class("figure-group"))
        .collect::<Vec<_>>();
    if !labels(
        fs,
        semantic || groups.iter().all(|g| g.has_class("option-figure")),
    ) {
        return Ok("labels");
    }
    if semantic {
        if fs.iter().any(|f| !f["placement"].is_null()) {
            return Ok("manual");
        }
    } else if groups.len() != fs.len()
        || groups.iter().zip(fs).any(|(g, f)| {
            !automatic(g, f)
                || g.attr("data-figure-id") != f["id"].as_str()
                || !g.children.iter().filter_map(Tree::element).any(|c| {
                    c.has_class("figure-caption")
                        && c.text().trim() == f["label"].as_str().unwrap_or("")
                })
        })
    {
        return Ok("manual_or_structure");
    }
    let dims = fs
        .iter()
        .map(|f| dimensions(dir, f["src"].as_str().unwrap_or("")))
        .collect::<Result<Vec<_>, _>>()?;
    if semantic {
        // Compatibility HTML is generated without dimensions. The engine uses asset dimensions.
        for f in page["figures"].as_array_mut().unwrap() {
            f["layout_revision"] = "options-row-v2".into();
        }
        return Ok("semantic");
    }
    let same_height_group = dims
        .first()
        .and_then(|d| d.same_height_group.as_deref())
        .filter(|g| {
            dims.iter().all(|d| d.same_height_group.as_deref() == Some(*g))
                && dims.iter().map(|d| d.h).fold(0., f64::max)
                    - dims.iter().map(|d| d.h).fold(f64::INFINITY, f64::min)
                    <= 0.05
        })
        .map(str::to_owned);
    let qtext = root.children.iter().find_map(|c| {
        let el = c.element()?;
        el.has_class("qtext").then_some(el)
    });
    let Some(positions) = fit(
        &groups,
        &dims,
        same_height_group.is_some(),
        &qtext.map(|el| Tree::Element(el.clone()).text()).unwrap_or_default(),
        qtext.is_some_and(has_text_options),
    ) else {
        return Ok("irregular_or_unsafe");
    };
    // Rewrite only the group and image start tags. Preserve all other source bytes.
    static OPEN: OnceLock<Regex> = OnceLock::new();
    let open = OPEN.get_or_init(|| {
        Regex::new(r#"(?s)<div\s+[^>]*class="[^"]*\bfigure-group\b[^"]*"[^>]*>\s*<img\s+[^>]*>"#)
            .unwrap()
    });
    let mut output = String::new();
    let mut offset = 0;
    let tags = open.find_iter(html).collect::<Vec<_>>();
    if tags.len() != groups.len() {
        return Ok("structure");
    }
    let mut next = fs.clone();
    for (i, (g, m)) in groups.iter().zip(tags).enumerate() {
        let mut group = (*g).clone();
        let Some(mut img) = group
            .children
            .iter()
            .filter_map(Tree::element)
            .find(|n| n.tag == "img")
            .cloned()
        else {
            return Ok("structure");
        };
        if img.attr("src") != fs[i]["src"].as_str() {
            return Err(invalid("图形与清单不一致"));
        }
        let (x, y, w, r) = positions[i];
        let revision = option_policy().revision.as_str();
        if !group.has_class("option-figure") {
            group.set_attr(
                "class",
                format!("{} option-figure", group.attr("class").unwrap_or("")),
            )
        }
        group.set_attr("data-layout-revision", revision);
        group.set_attr(
            "style",
            format!("left:{x:.3}px;top:{y:.3}px;width:{w:.3}px;--option-slot-ratio:{r:.6}"),
        );
        for (k, v) in [("left", x), ("top", y), ("width", w)] {
            group.set_attr(&format!("data-base-{k}"), format!("{v:.3}px"));
        }
        group.set_attr("data-base-slot-ratio", format!("{r:.6}"));
        if let Some(shg) = &same_height_group {
            group.set_attr("data-auto-scale-group", shg);
            img.set_attr("data-auto-scale-group", shg);
        } else {
            group.attrs.retain(|(k, _)| k != "data-auto-scale-group");
            img.attrs.retain(|(k, _)| k != "data-auto-scale-group");
        }
        group.children.clear();
        img.set_attr("width", dims[i].w.to_string());
        img.set_attr("height", dims[i].h.to_string());
        output.push_str(&html[offset..m.start()]);
        output.push_str(group.serialize().trim_end_matches("</div>"));
        output.push_str(&img.serialize());
        offset = m.end();
        next[i]["layout_revision"] = revision.into();
        next[i]["placement"] = json!({"x":x,"y":y,"width":w});
    }
    output.push_str(&html[offset..]);
    page["html"] = output.into();
    page["figures"] = next.into();
    Ok("authored")
}

fn spread(v:&[f64])->Option<f64>{
    let lo=v.iter().copied().fold(f64::INFINITY,f64::min);
    (v.len()>1 && lo>0.).then(||v.iter().copied().fold(0.,f64::max)/lo)
}

impl Workspace {
    pub(crate) fn audit_option_figures(&self, render:impl Fn(&[u8])->Option<Vec<u8>>)->Result<Value,CoreError>{
        let conn=self.connection()?;
        let dir=self.config.assets_path();
        let policy=option_policy();
        let mut stmt=conn.prepare("SELECT id,payload FROM questions ORDER BY id")?;
        let mut rows=stmt.query([])?;
        let mut pages=vec![];
        while let Some(row)=rows.next()? {
            let raw:String=row.get(1)?;
            if !raw.contains("figures"){continue;}
            let q:Value=serde_json::from_str(&raw)?;
            for page in q["course_layout"].as_array().into_iter().flatten(){
                let Some(figs)=page["figures"].as_array() else {continue};
                let semantic=page["layout"]=="options";
                let html=page["html"].as_str().unwrap_or("");
                let marked=html.contains("option-figure");
                if !(2..=4).contains(&figs.len()) || !(semantic || (marked||labels(figs,false)) && matches!(q["question_type"].as_str(),Some("选择题"|"单选题"|"多选题"))) {continue}
                let mut scales=vec![];
                let mut strokes=vec![];
                let mut heights=vec![];
                let mut boxes:Vec<(f64,f64,f64)>=vec![];
                let mut gap=f64::INFINITY;
                let mut warnings=vec![];
                let tree=crate::export_tree::parse(html);
                let groups=tree.children.iter().filter_map(Tree::element).filter(|n|n.has_class("figure-group")).collect::<Vec<_>>();
                let dims=figs.iter().map(|f|dimensions(&dir,f["src"].as_str().unwrap_or(""))).collect::<Result<Vec<_>,_>>()?;
                let ratios=dims.iter().map(|d|d.w/d.h).collect::<Vec<_>>();
                let native=compute_option_slot(&ratios,300.-policy.card_padding).unwrap();
                for (i,f) in figs.iter().enumerate(){
                    let (w,h)=(dims[i].w,dims[i].h);
                    let src=f["src"].as_str().unwrap();
                    let bytes=fs::read(dir.join(&src[8..]))?;
                    let pos=&f["placement"];
                    let x=pos["x"].as_f64().unwrap_or(i as f64*(300.+policy.gap_x_semantic));
                    let y=pos["y"].as_f64().unwrap_or(285.);
                    let inner=pos["width"].as_f64().unwrap_or(300.)-policy.card_padding;
                    let ratio=if semantic {native.slot_ratio} else {
                        groups.get(i).and_then(|g|g.attr("data-base-slot-ratio")).and_then(|v|v.parse().ok()).unwrap_or(policy.fallback_ratio)
                    };
                    let scale=(inner/w).min(inner/ratio/h);
                    let raster=if src.ends_with(".svg"){
                        scales.push(scale);
                        if let Ok(measured) = crate::svg_stroke::measure_primary_stroke(&bytes) {
                            strokes.push(scale * measured.primary_stroke_width);
                        }
                        render(&bytes)
                    }else{Some(bytes)};
                    let mut left=x+(inner+policy.card_padding-w*scale)/2.;
                    let mut right=left+w*scale;
                    let mut height=h*scale;
                    if let Some(im)=raster.and_then(|v|image::load_from_memory(&v).ok()){
                        let im=im.to_rgba8();
                        let (mut l,mut t,mut r,mut b)=(im.width(),im.height(),0,0);
                        for (u,v,a) in im.enumerate_pixels(){
                            if (255-a[0].min(a[1]).min(a[2])) as u32*a[3] as u32>2550{
                                l=l.min(u);r=r.max(u+1);t=t.min(v);b=b.max(v+1);
                            }
                        }
                        if r>l {
                            left+=l as f64*w*scale/im.width() as f64;
                            right-=(im.width()-r) as f64*w*scale/im.width() as f64;
                            height*=(b-t) as f64/im.height() as f64;
                        }
                    }else{warnings.push("viewport_only");}
                    heights.push(height);
                    for &(a,b,c) in &boxes{if (y-c).abs()<=2.{gap=gap.min((left-b).max(a-right));}}
                    boxes.push((left,right,y));
                }
                if gap<policy.min_ink_gap_px{warnings.push("ink_gap");}
                if spread(&heights).is_some_and(|v|v>1.35){warnings.push("ink_height");}
                if spread(&scales).is_some_and(|v|v>1.45){warnings.push("scale");}
                if spread(&strokes).is_some_and(|v|v>1.6){warnings.push("stroke");}
                if !labels(figs,true){warnings.push("labels");}
                pages.push(json!({"id":row.get::<_,i64>(0)?,"page":page["id"],"revision":figs[0]["layout_revision"],
                    "normalized":figs.iter().all(|f|f["layout_revision"]==if semantic{"options-row-v2"}else{policy.revision.as_str()}),
                    "scale_ratio":spread(&scales),"stroke_ratio":spread(&strokes),"height_ratio":spread(&heights),
                    "estimated_min_ink_gap_px":gap,"severity":if warnings.is_empty(){"ok"}else{"warning"},"warnings":warnings}));
            }
        }
        Ok(json!({"pages":pages,"count":pages.len()}))
    }

    pub fn normalize_option_layouts(&self, dry: bool) -> Result<Value, CoreError> {
        let _session = self
            .session
            .write()
            .map_err(|_| CoreError::LockUnavailable)?;
        let mut conn = self.connection()?;
        let dir = self.config.assets_path();
        let (_, anomalies) = list_disk_assets(&dir)?;
        let blockers = check_maintenance_blockers(self.config.root(), &conn, &anomalies)?;
        if !blockers.is_empty() {
            return Err(invalid(blockers.join("；")));
        }
        let tx = conn.transaction_with_behavior(if dry {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        })?;
        let mut details = vec![];
        let mut changed = vec![];
        let mut scanned = 0;
        let mut refreshed = 0;
        {
            let mut stmt = tx.prepare("SELECT id,payload FROM questions ORDER BY id")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                scanned += 1;
                let id: i64 = row.get(0)?;
                let raw: String = row.get(1)?;
                if raw.matches("figure-group").count() < 2 {
                    continue;
                }
                let mut before: Value = serde_json::from_str(&raw)?;
                if !before["pages"].as_array().is_some_and(|pages| {
                    pages.iter().any(|p| {
                        p["html"]
                            .as_str()
                            .unwrap_or("")
                            .matches("figure-group")
                            .count()
                            >= 2
                    })
                }) {
                    continue;
                }
                crate::hydrate_stem_html(&mut before);
                let mut after = before.clone();
                let layouts = before["course_layout"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let skip = if before["body_edited"] == true
                    || before["reviewed"] == true
                    || before["transcription_status"] == "reviewed"
                {
                    "protected"
                } else if !matches!(
                    before["question_type"].as_str(),
                    Some("选择题" | "单选题" | "多选题")
                ) {
                    "non_choice"
                } else if layouts.is_empty()
                    || !matches_compatibility_pages(&before["pages"], layouts)?
                {
                    "incompatible"
                } else {
                    ""
                };
                for (i, p) in before["pages"].as_array().unwrap().iter().enumerate() {
                    if p["html"]
                        .as_str()
                        .unwrap_or("")
                        .matches("figure-group")
                        .count()
                        < 2
                    {
                        continue;
                    }
                    let status = if skip.is_empty() {
                        normalize_page(&mut after["course_layout"][i], &dir)?
                    } else {
                        skip
                    };
                    if status == "authored" {
                        after["pages"][i]["html"] = after["course_layout"][i]["html"].clone();
                    }
                    details.push(json!({"id":id,"page":i+1,"status":status,"changed":after["course_layout"][i]!=before["course_layout"][i]}));
                }
                if before == after {
                    continue;
                }
                after["stem_html"] = crate::stem::reconstruct_stem_html(&after["pages"]).into();
                if !matches_compatibility_pages(
                    &after["pages"],
                    after["course_layout"].as_array().unwrap(),
                )? || retrieval::content_digest(&before, &dir)?
                    != retrieval::content_digest(&after, &dir)?
                {
                    return Err(invalid(format!("题目 {id} 的兼容页或语义发生漂移")));
                }
                let binding = retrieval::AssetRebinding::new(&before, &after, &dir)?;
                let key = before["source_key"]
                    .as_str()
                    .ok_or_else(|| invalid("缺少来源键"))?;
                if let Some(payload) = tx
                    .query_row(
                        "SELECT payload FROM retrieval_profiles WHERE id=?",
                        [key],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?
                {
                    let mut profile: Value = serde_json::from_str(&payload)?;
                    let mut candidate = profile.clone();
                    if binding.refresh_profile(&mut candidate)?
                        && profile["source_basis"] != candidate["source_basis"]
                    {
                        profile["source_basis"] = candidate["source_basis"].clone();
                        refreshed += 1;
                        if !dry {
                            tx.execute(
                                "UPDATE retrieval_profiles SET payload=? WHERE id=?",
                                rusqlite::params![profile.to_string(), key],
                            )?;
                        }
                    }
                }
                changed.push(id);
                if !dry {
                    tx.execute(
                        "UPDATE questions SET payload=? WHERE id=?",
                        rusqlite::params![crate::stem::encode(&after)?, id],
                    )?;
                }
            }
        }
        if !dry && !changed.is_empty() {
            crate::projection::rebuild(&tx)?;
            bump_workspace_revision(&tx)?;
            bump_catalog_revision(&tx)?;
            tx.commit()?;
            retrieval::clear_read_cache(&conn)?;
            if let Ok(mut g) = self.catalog_cache.lock() {
                *g = None
            }
            if let Ok(mut g) = self.ui_catalog_cache.lock() {
                *g = None
            }
            checkpoint(&conn)?;
        } else {
            tx.rollback()?;
        }
        Ok(
            json!({"dry_run":dry,"scanned":scanned,"changed_questions":changed.len(),"changed_ids":changed,"profiles_refreshed":refreshed,"pages":details}),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn option_migration_is_guarded_atomic_and_repeatable() {
        let tmp = tempfile::tempdir().unwrap();
        let ws =
            Workspace::open(crate::WorkspaceConfig::new(tmp.path().join("work")).unwrap()).unwrap();
        let dir = ws.config.assets_path();
        let svg = r#"<svg viewBox="0 0 100 80"><path d="M0 0L90 50"/></svg>"#;
        let file = format!("{}.svg", hex::encode(Sha256::digest(svg.as_bytes())));
        fs::write(dir.join(&file), svg).unwrap();
        let src = format!("/assets/{file}");
        let mut html = String::new();
        let mut figs = vec![];
        for (i, l) in ["A", "B", "C", "D"].iter().enumerate() {
            let x = 1000 + i % 2 * 220 + if i == 2 { 10 } else { 0 };
            let y = 180 + i / 2 * 290;
            let w = if i == 2 { 190 } else { 200 };
            html += &format!(
                r#"<div class="figure-group" data-figure-id="{l}" style="left:{x}px;top:{y}px;width:{w}px"><img src="{src}"><div class="figure-caption">{l}</div></div>"#
            );
            figs.push(json!({"src":src,"id":l,"label":l,"placement":{"x":x,"y":y,"width":w}}));
        }
        for (number, edited, kind) in [
            (1, false, "选择题"),
            (2, false, "选择题"),
            (3, true, "选择题"),
            (4, false, "解答题"),
        ] {
            let key = format!("fixture-{number}");
            let q=ws.question_insert(json!({"source_key":key,"question_type":kind,"number":number.to_string(),"pages":[{"id":"p","html":html}],"course_layout":[{"id":"p","layout":"authored","html":html,"figures":figs}],"body_edited":edited,"reviewed":false,"knowledge":[],"methods":[],"difficulty":3,"answer_html":"","notes":"","answer_reviewed":false})).unwrap();
            let (digest, hashes) = retrieval::content_digest(&q, &dir).unwrap();
            let profile = json!({"state":"current","canonical_digest":digest,"profile":{
                "source_key":key,"expected_revision":1,"binding_mode":"exact","profile_revision":1,
                "content_digest":digest,"asset_hashes":hashes,"answer_digest":retrieval::answer_digest(&q),
                "status":"usable","curriculum_nodes":[],"entities":[],"facts":[],"parts":[],
                "anchors":[],"reasons":[],"provenance":"test","solution_draft":null
            }});
            ws.connection()
                .unwrap()
                .execute(
                    "INSERT INTO retrieval_profiles(id,payload) VALUES (?,?)",
                    rusqlite::params![key, profile.to_string()],
                )
                .unwrap();
        }
        assert_eq!(
            ws.normalize_option_layouts(true).unwrap()["changed_questions"],
            2
        );
        fs::remove_file(dir.join(&file)).unwrap();
        assert!(ws.normalize_option_layouts(false).is_err());
        fs::write(dir.join(&file), svg).unwrap();
        let report = ws.normalize_option_layouts(false).unwrap();
        assert_eq!(report["profiles_refreshed"], 2);
        assert_eq!(
            ws.normalize_option_layouts(true).unwrap()["changed_questions"],
            0
        );
        let profile: String = ws
            .connection()
            .unwrap()
            .query_row(
                "SELECT payload FROM retrieval_profiles WHERE id='fixture-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let profile: Value = serde_json::from_str(&profile).unwrap();
        assert_eq!(profile["profile"]["status"], "usable");
        assert!(profile["source_basis"].is_string());
        let a = ws.question_get(1).unwrap();
        assert_eq!(a["pages"], ws.question_get(2).unwrap()["pages"]);
        assert_eq!(
            a["pages"][0]["html"]
                .as_str()
                .unwrap()
                .matches("option-figure")
                .count(),
            4
        );
        assert_eq!(
            a["course_layout"][0]["figures"][3]["placement"]["width"].as_f64(),
            Some(200.)
        );
        for id in [3, 4] {
            assert_eq!(ws.question_get(id).unwrap()["pages"][0]["html"], html);
        }
    }

    #[test]
    fn wide_landscape_two_by_two_grid_stays_centered_and_full_size() {
        let tmp = tempfile::tempdir().unwrap();
        let ws =
            Workspace::open(crate::WorkspaceConfig::new(tmp.path().join("work")).unwrap()).unwrap();
        let dir = ws.config.assets_path();
        let specs = [(213, 100), (281, 100), (190, 100), (281, 100)];
        let mut html = String::from(r#"<div class="qtext"><p>选择全等图形（ ）</p></div>"#);
        let mut figs = vec![];
        for (i, ((w, h), l)) in specs.iter().zip(["A", "B", "C", "D"]).enumerate() {
            let svg = format!(r#"<svg viewBox="0 0 {w} {h}"><path d="M0 0L{w} {h}"/></svg>"#);
            let file = format!("{}.svg", hex::encode(Sha256::digest(svg.as_bytes())));
            fs::write(dir.join(&file), &svg).unwrap();
            let src = format!("/assets/{file}");
            let cw = if i == 2 { 478. } else { 504. };
            let x = if i % 2 == 0 { 1010. - 20. - cw } else { 1010. };
            let y = if i < 2 { 180. } else { 488. };
            html += &format!(
                r#"<div class="figure-group" data-figure-id="{l}" style="left:{x}px;top:{y}px;width:{cw}px"><img src="{src}"><div class="figure-caption">{l}</div></div>"#
            );
            figs.push(json!({"src":src,"id":l,"label":l,"placement":{"x":x,"y":y,"width":cw}}));
        }
        ws.question_insert(json!({"source_key":"wide-grid","question_type":"选择题","number":"1","pages":[{"id":"p","html":html}],"course_layout":[{"id":"p","layout":"authored","html":html,"figures":figs}],"body_edited":false,"reviewed":false,"knowledge":[],"methods":[],"difficulty":2,"answer_html":"","notes":"","answer_reviewed":false})).unwrap();
        assert_eq!(ws.normalize_option_layouts(false).unwrap()["changed_questions"], 1);
        let q = ws.question_get(1).unwrap();
        let p0 = &q["course_layout"][0]["figures"][0]["placement"];
        let p1 = &q["course_layout"][0]["figures"][1]["placement"];
        let w = p0["width"].as_f64().unwrap();
        assert!((p1["x"].as_f64().unwrap()-p0["x"].as_f64().unwrap()-w-option_policy().gap_x_wide_grid).abs()<0.01);
        assert!(w >= 380., "wide 2x2 landscape cards should stay generous, got {w}");
        assert!((p0["x"].as_f64().unwrap() + p1["x"].as_f64().unwrap() + w - 1600.).abs() < 1., "wide 2x2 should be centered");
        assert_eq!(ws.normalize_option_layouts(true).unwrap()["changed_questions"], 0);
    }

    #[test]
    fn same_height_shared_scale_group_allocates_proportional_widths_without_shrinking() {
        let tmp = tempfile::tempdir().unwrap();
        let ws =
            Workspace::open(crate::WorkspaceConfig::new(tmp.path().join("work")).unwrap()).unwrap();
        let dir = ws.config.assets_path();
        let widths = [110., 110., 110., 154.];
        let mut html = String::from(r#"<div class="qtext"><p>选择轴对称变换（ ）</p></div>"#);
        let mut figs = vec![];
        for (i, (vw, l)) in widths.iter().zip(["A", "B", "C", "D"]).enumerate() {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="{vw}pt" height="110pt" viewBox="0 0 {vw} 110" data-shared-viewbox-group="grp-ab" data-shared-scale-mode="same-height"><path d="M0 0L{vw} 110"/></svg>"#
            );
            let file = format!("{}.svg", hex::encode(Sha256::digest(svg.as_bytes())));
            fs::write(dir.join(&file), &svg).unwrap();
            let src = format!("/assets/{file}");
            let x = 86. + i as f64 * 362.;
            html += &format!(
                r#"<div class="figure-group option-figure" data-figure-id="{l}" style="left:{x}px;top:180px;width:342px"><img src="{src}"><div class="figure-caption">{l}</div></div>"#
            );
            figs.push(json!({"src":src,"id":l,"label":l,"placement":{"x":x,"y":180.,"width":342.}}));
        }
        ws.question_insert(json!({"source_key":"same-height-grp","question_type":"选择题","number":"1","pages":[{"id":"p","html":html}],"course_layout":[{"id":"p","layout":"authored","html":html,"figures":figs}],"body_edited":false,"reviewed":false,"knowledge":[],"methods":[],"difficulty":2,"answer_html":"","notes":"","answer_reviewed":false})).unwrap();
        assert_eq!(ws.normalize_option_layouts(false).unwrap()["changed_questions"], 1);
        let q = ws.question_get(1).unwrap();
        let fs = q["course_layout"][0]["figures"].as_array().unwrap();
        let w_a = fs[0]["placement"]["width"].as_f64().unwrap() - 20.;
        let w_d = fs[3]["placement"]["width"].as_f64().unwrap() - 20.;
        // D is 1.4x wider than A, so rendered image width ratio matches 1.4x with equal height
        assert!((w_d / w_a - 154. / 110.).abs() < 1e-3, "w_a={w_a} w_d={w_d}");
        assert!(w_a > 260., "narrow members stay large instead of shrinking to padded slots: {w_a}");
        let g01 = fs[1]["placement"]["x"].as_f64().unwrap() - fs[0]["placement"]["x"].as_f64().unwrap() - (w_a + 20.);
        let g23 = fs[3]["placement"]["x"].as_f64().unwrap() - fs[2]["placement"]["x"].as_f64().unwrap() - (w_a + 20.);
        assert!((g01 - g23).abs() < 0.01 && (g01 - option_policy().gap_x_same_height).abs() < 0.01);
        assert!(q["pages"][0]["html"].as_str().unwrap().contains(r#"data-auto-scale-group="grp-ab""#));
        assert_eq!(ws.normalize_option_layouts(true).unwrap()["changed_questions"], 0);
    }
}
