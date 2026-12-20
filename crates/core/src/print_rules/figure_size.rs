pub const FIGURE_GAP_MM:f64=4.0;
pub const FIGURE_TEXT_GAP_MM:f64=3.0;
pub const FIGURE_VERTICAL_GAP_MM:f64=2.0;
pub const FIGURE_BODY_GAP_MM:f64=1.0;
pub const CAPTION_GAP_MM:f64=1.0;
pub const MIN_TEXT_WIDTH_MM:f64=90.0;
pub const SOLUTION_TEXT_WIDTH_MM:f64=120.0;
pub fn panel_grid_from_attrs(node:&crate::export_tree::Node)->Option<(u8,u8)>{let rows=node.attr("data-print-panel-rows")?.trim().parse::<i64>().ok()?;let columns=node.attr("data-print-panel-columns")?.trim().parse::<i64>().ok()?;if(1..=16).contains(&rows)&&(1..=16).contains(&columns){Some((rows as u8,columns as u8))}else{None}}
pub fn figure_height_limit(role:&str,panels:Option<(u8,u8)>)->f64{if role=="composite"&&panels.is_some(){(55.0*panels.unwrap().0 as f64).min(235.0)}else if ["grid","composite","flowchart"].contains(&role){100.0}else{55.0}}
pub fn default_width(kind:&str,role:&str,complexity:Option<&str>)->Result<f64,String>{
    let level=complexity.unwrap_or(if role=="grid"{"complex"}else{"standard"});
    let index=match level{"simple"=>0,"standard"=>1,"complex"=>2,_=>return Err("题图复杂程度无效".into())};
    let short_question=["选择题","填空题"].contains(&kind);
    let reference=if short_question{[30.,34.,38.][index]}else{[36.,40.,44.][index]};
    // Only automatic defaults grow; explicit and inherited widths bypass this reference.
    Ok(if role=="grid"{round_six(reference*if short_question{1.25}else{1.15})}else{reference})
}
fn round_six(value:f64)->f64 {format!("{value:.6}").parse().expect("finite fixed decimal")}
pub fn resolve_print_size(pixels:(f64,f64),kind:&str,role:&str,complexity:Option<&str>,width_mm:Option<f64>,panels:Option<(u8,u8)>)->Result<(f64,f64),String>{
    resolve_print_size_with_density_in(pixels, kind, role, complexity, width_mm, panels, None, super::PAGE_WIDTH_MM)
}
pub fn resolve_print_size_in(pixels:(f64,f64),kind:&str,role:&str,complexity:Option<&str>,width_mm:Option<f64>,panels:Option<(u8,u8)>,available:f64)->Result<(f64,f64),String>{
    resolve_print_size_with_density_in(pixels, kind, role, complexity, width_mm, panels, None, available)
}
pub(crate) fn resolve_print_size_with_density_in(pixels:(f64,f64),kind:&str,role:&str,complexity:Option<&str>,width_mm:Option<f64>,panels:Option<(u8,u8)>,density:Option<&str>,available:f64)->Result<(f64,f64),String>{
    let (w,h)=pixels;if ![w,h].iter().all(|v|v.is_finite()&&*v>0.){return Err("题图尺寸无效".into())}
    let reference=if role=="composite"&&density==Some("low")&&width_mm.is_none(){
        let short_question=["选择题","填空题"].contains(&kind);
        if short_question { 22.0 } else { 26.0 }
    }else{
        default_width(kind,role,complexity)?
    };
    // Enlarge the automatic reference of elongated ordinary diagrams once.
    // Ultra-wide horizontal diagrams (e.g. number lines with w/h >= 3.5) get a
    // legible short-edge floor so tick labels remain readable without crushing.
    // Explicit/inherited widths and other semantic roles keep their own rules.
    let reference = if role == "diagram" && width_mm.is_none() {
        let short_question = ["选择题", "填空题"].contains(&kind);
        let extra = (w.max(h) / w.min(h) / 1.25).max(1.).sqrt() - 1.;
        let (weight, cap) = if short_question {
            (0.90, 1.40)
        } else {
            (0.60, 1.15)
        };
        let mut enlarged = reference * (1. + weight * extra).min(cap);
        if w > h && w / h >= 3.5 {
            let min_short = if short_question { 4.5 } else { 5.6 };
            let max_wide = available.min(if short_question { 110.0 } else { 115.0 });
            enlarged = enlarged.max((min_short * (w / h)).min(max_wide));
        }
        enlarged
    } else {
        reference
    };
    let scale=if let Some(width)=width_mm{if !width.is_finite()||width<=0.{return Err("题图宽度无效".into())}width/w}else{let denominator=if role=="composite"&&panels.is_some(){let(rows,columns)=panels.unwrap();if rows==0||columns==0{return Err("题图尺寸无效".into())}(w/columns as f64).max(h/rows as f64)}else if ["composite","flowchart"].contains(&role){w.min(h)}else{w.max(h)};reference/denominator};
    // Automatic flowcharts may use at most twice an ordinary figure's long
    // edge. A confirmed manual width keeps precedence, within paper limits.
    let scale=if role=="flowchart"&&width_mm.is_none(){scale.min(2.*reference/w.max(h))}else{scale};
    let scale=scale.min(available/w).min(figure_height_limit(role,panels)/h);Ok((round_six(w*scale),round_six(h*scale)))
}
pub fn graphic_option_columns(widths:&[f64],available_mm:f64)->usize{let width=widths.iter().copied().fold(0.,f64::max);[4,2,1].into_iter().find(|count|width+4.<=available_mm/ *count as f64).unwrap_or(1)}
fn first_image(node:&crate::export_tree::Node)->Option<&crate::export_tree::Node>{
    use crate::export_tree::Tree;
    if node.tag=="img"{Some(node)}else{node.children.iter().filter_map(Tree::element).find_map(first_image)}
}
pub(crate) fn set_figure_width(node:&mut crate::export_tree::Node,width:f64){
    use crate::export_tree::Tree;
    if node.tag=="img"||node.has_class("figure-group"){node.set_attr("data-print-width-mm",general_six(width));}
    for child in node.children.iter_mut().filter_map(Tree::element_mut){set_figure_width(child,width);}
}

const OPTION_BASE_WIDTH: &str = "data-print-option-base-width-mm";

// A prepared tree can go through sizing again. Restore its unscaled width
// before reapplying physical references, paper limits or the four-choice factor.
fn restore_option_width(node: &mut crate::export_tree::Node) {
    if let Some(width) = node.attr(OPTION_BASE_WIDTH).and_then(|s| s.parse::<f64>().ok()) {
        node.attrs.retain(|(key, _)| key != OPTION_BASE_WIDTH);
        set_figure_width(node, width);
    }
}

fn finish_graphic_options(node: &mut crate::export_tree::Node, available: f64) -> Result<(), String> {
    use crate::export_tree::{Node, Tree};
    fn image_count(node: &Node) -> usize {
        usize::from(node.tag == "img") + node.children.iter().filter_map(Tree::element).map(image_count).sum::<usize>()
    }
    let graphic = node.has_class("graphic-options");
    let mut choices = node.children.iter_mut().filter_map(Tree::element_mut).collect::<Vec<_>>();
    let four_pictures = choices.len() == 4 && choices.iter().zip('A'..='D').all(|(choice, label)| {
        if image_count(choice) != 1 { return false; }
        if graphic || choice.has_class("option-figure") { return true; }
        // Legacy option containers can carry just the picture and its letter.
        let text = choice.text();
        let label_text = text.trim_matches(|c: char| c.is_whitespace() || "().．、（）".contains(c));
        label_text.is_empty() || label_text.chars().eq(std::iter::once(label))
    });
    if !graphic && !four_pictures { return Ok(()); }
    let mut widths = Vec::new();
    for choice in &mut choices {
        let source = choice.attr("data-print-width-mm").or_else(|| {
            if four_pictures { first_image(choice)?.attr("data-print-width-mm") } else { None }
        });
        let Some(source) = source else { continue; };
        let mut width = source.parse::<f64>().map_err(|_| "题图宽度无效".to_string())?;
        if four_pictures {
            choice.set_attr(OPTION_BASE_WIDTH, general_six(width));
            width *= 0.85;
            set_figure_width(choice, width);
        }
        widths.push(width);
    }
    if graphic { node.set_attr("data-print-columns", graphic_option_columns(&widths, available).to_string()); }
    Ok(())
}
/// Record automatic widths before defaults become explicit numbers. Picture
/// options share a physical long-edge reference, never an uncalibrated pixel
/// scale across assets. Complexity remains an authored property.
pub(crate) fn prepare_auto_sizes(pages:&mut[crate::export_tree::Node],kind:&str,metrics:&impl super::PrintMetrics)->Result<(),String>{
    use crate::export_tree::{Node,Tree};
    fn reused(node:&Node,ids:&mut std::collections::HashSet<String>){
        if let Some(base)=node.attr("data-print-reuse-of"){ids.insert(base.into());if let Some(id)=node.attr("data-figure-id"){ids.insert(id.into());}}
        for child in node.children.iter().filter_map(Tree::element){reused(child,ids);}
    }
    fn mark(node:&mut Node,inherited:Option<bool>,fixed:&std::collections::HashSet<String>){
        if node.has_class("source-panel"){return;}
        restore_option_width(node);
        let mut inherited=inherited;
        if node.tag=="img"||node.has_class("figure-group"){
            // A source and its explicit reuses keep one size across stages;
            // a local option/table context must not magnify only one instance.
            let automatic=inherited.unwrap_or_else(||node.attr("data-print-auto-width")==Some("true")||!node.has_attr("data-print-width-mm")&&first_image(node).is_none_or(|image|!image.has_attr("data-print-width-mm")))
                && !node.attr("data-figure-id").is_some_and(|id|fixed.contains(id));
            if automatic{node.set_attr("data-print-auto-width","true");}else{node.attrs.retain(|(key,_)|key!="data-print-auto-width");}
            inherited=Some(automatic);
        }
        for child in node.children.iter_mut().filter_map(Tree::element_mut){mark(child,inherited,fixed);}
    }
    fn visit(node:&mut Node,kind:&str,metrics:&impl super::PrintMetrics)->Result<(),String>{
        for child in node.children.iter_mut().filter_map(Tree::element_mut){visit(child,kind,metrics)?;}
        if !node.has_class("graphic-options")||node.has_class("shared-figure-row"){return Ok(());}
        let candidates=node.children.iter().enumerate().filter_map(|(i,c)|{
            let group=c.element()?;if group.attr("data-print-auto-width")!=Some("true"){return None;}
            let image=first_image(group)?;let (w,h)=metrics.image_size_px(image.attr("src")?)?;
            (w.is_finite()&&h.is_finite()&&w>0.&&h>0.).then_some((i,w,h))
        }).collect::<Vec<_>>();
        // Shared-scale same-height option families (explicitly registered with
        // one calibrated physical unit & height, tight individual widths) use
        // one common mm/unit factor across the row so wider members never shrink.
        let shared_scale_group = candidates.len() >= 2
            && candidates.len() == node.children.iter().filter_map(Tree::element).count()
            && {
                let first_group = node.children[candidates[0].0].element().and_then(|g| {
                    g.attr("data-auto-scale-group")
                        .or_else(|| first_image(g).and_then(|im| im.attr("data-auto-scale-group")))
                });
                let min_h = candidates.iter().map(|c| c.2).fold(f64::INFINITY, f64::min);
                let max_h = candidates.iter().map(|c| c.2).fold(0., f64::max);
                first_group.is_some_and(|gid| {
                    !gid.trim().is_empty()
                        && min_h > 0.
                        && max_h / min_h <= 1.02
                        && candidates.iter().all(|(i, _, _)| {
                            node.children[*i].element().and_then(|g| {
                                g.attr("data-auto-scale-group")
                                    .or_else(|| first_image(g).and_then(|im| im.attr("data-auto-scale-group")))
                            }) == Some(gid)
                        })
                })
            };
        if shared_scale_group {
            let mut min_ref = f64::INFINITY;
            for (i, _, _) in &candidates {
                let group = node.children[*i].element().unwrap();
                let image = first_image(group).unwrap();
                let level = image.attr("data-print-complexity").or_else(|| group.attr("data-print-complexity"));
                min_ref = min_ref.min(default_width(kind, "option", level)?);
            }
            let h_shared = candidates.iter().map(|c| c.2).fold(0., f64::max);
            let max_w = candidates.iter().map(|c| c.1).fold(0., f64::max);
            let factor = if candidates.len() == 4 { 0.85 } else { 1.0 };
            let col_cap_mm = (super::PAGE_WIDTH_MM / candidates.len().min(4) as f64 - FIGURE_GAP_MM) / factor;
            let scale = (min_ref / h_shared)
                .min(col_cap_mm / max_w)
                .min(figure_height_limit("option", None) / h_shared);
            for (i, w, _) in candidates {
                let group = node.children[i].element_mut().unwrap();
                set_figure_width(group, round_six(w * scale));
            }
            return Ok(());
        }
        // Unknown or independently confirmed geometry keeps its own size.
        for(i,w,h)in candidates{
            let group=node.children[i].element_mut().unwrap();let image=first_image(group).unwrap();
            let level=image.attr("data-print-complexity").or_else(||group.attr("data-print-complexity"));
            // Raster resolution and SVG viewport units are not shared physical
            // units. Normalize each asset independently, retaining its aspect
            // ratio; confirmed widths above are the source of relative scale.
            let width=resolve_print_size((w,h),kind,"option",level,None,None)?.0;
            set_figure_width(group,width);
        }
        Ok(())
    }
    let mut fixed=std::collections::HashSet::new();for page in pages.iter(){reused(page,&mut fixed);}
    for page in pages{mark(page,None,&fixed);visit(page,kind,metrics)?;}Ok(())
}
pub fn resolve_on_figure_size_in(
    pixels: (f64, f64),
    kind: &str,
    role: &str,
    complexity: Option<&str>,
    width_mm: Option<f64>,
    panels: Option<(u8, u8)>,
    answer_mode: Option<&str>,
    available: f64,
) -> Result<(f64, f64), String> {
    let (w, h) = pixels;
    if ![w, h].iter().all(|v| v.is_finite() && *v > 0.) {
        return Err("题图尺寸无效".into());
    }
    if let Some(width) = width_mm {
        if !width.is_finite() || width <= 0. {
            return Err("题图宽度无效".into());
        }
        let scale = (width / w).min(available / w).min(95.0 / h);
        return Ok((round_six(w * scale), round_six(h * scale)));
    }
    if w > h && w / h >= 3.5 {
        let aspect = w / h;
        let target_w = (6.0 * aspect).clamp(85.0, available.min(112.0));
        let scale = (target_w / w).min(available / w).min(95.0 / h);
        return Ok((round_six(w * scale), round_six(h * scale)));
    }
    let _ = (kind, panels);
    // Multi-part draw-and-write base diagrams sit right-aligned inside the blank
    // answering area below full-width prose (leaving >=106 mm on the left for
    // written subquestions, with coordinate/unit grids given extra paper scale
    // for legibility). Pure draw-only diagrams center in the answering area.
    let draw_only = answer_mode == Some("draw_only");
    let is_grid = role == "grid";
    let target_long = if draw_only {
        if is_grid {
            64.0
        } else if complexity == Some("complex") {
            60.0
        } else {
            54.0
        }
    } else if is_grid {
        62.0
    } else if complexity == Some("complex") {
        56.0
    } else {
        50.0
    };
    let max_w = if draw_only {
        available.min(if is_grid { 68.0 } else { 64.0 })
    } else {
        available.min(if is_grid { 64.0 } else { 58.0 })
    };
    let max_h = if is_grid { 68.0 } else { 64.0 };
    let scale = (target_long / w.max(h)).min(max_w / w).min(max_h / h);
    Ok((round_six(w * scale), round_six(h * scale)))
}

pub fn figure_size_from_source(source:&str,kind:&str,role:&str,complexity:Option<&str>,width_mm:Option<f64>,panels:Option<(u8,u8)>,metrics:&impl super::PrintMetrics)->Result<(f64,Option<f64>),String>{
    figure_size_for_usage_from_source_in(source,kind,role,complexity,width_mm,panels,None,None,None,metrics,super::PAGE_WIDTH_MM)
}
pub(crate) fn figure_size_for_usage_from_source(source:&str,kind:&str,role:&str,complexity:Option<&str>,width_mm:Option<f64>,panels:Option<(u8,u8)>,usage:Option<&str>,answer_mode:Option<&str>,density:Option<&str>,metrics:&impl super::PrintMetrics)->Result<(f64,Option<f64>),String>{
    figure_size_for_usage_from_source_in(source,kind,role,complexity,width_mm,panels,usage,answer_mode,density,metrics,super::PAGE_WIDTH_MM)
}
fn figure_size_for_usage_from_source_in(source:&str,kind:&str,role:&str,complexity:Option<&str>,width_mm:Option<f64>,panels:Option<(u8,u8)>,usage:Option<&str>,answer_mode:Option<&str>,density:Option<&str>,metrics:&impl super::PrintMetrics,available:f64)->Result<(f64,Option<f64>),String>{
 if let Some(pixels)=metrics.image_size_px(source){
  let(width,height)=if usage==Some("on_figure")&&role!="option"{
   resolve_on_figure_size_in(pixels,kind,role,complexity,width_mm,panels,answer_mode,available)?
  }else{
   resolve_print_size_with_density_in(pixels,kind,role,complexity,width_mm,panels,density,available)?
  };
  Ok((width,Some(height)))
 }else{
  let width=match width_mm{Some(width)=>width,None=>if usage==Some("on_figure"){if answer_mode==Some("draw_only"){if role=="grid"{64.0}else{60.0}}else if role=="grid"{62.0}else{52.0}}else{default_width(kind,role,complexity.filter(|value|!value.is_empty()))?}};
  Ok((width.min(available),None))
 }
}
pub fn figure_rows_mm(sizes:&[(f64,f64)],available_mm:f64)->Result<Vec<Vec<(f64,f64)>>,String>{let mut rows=Vec::new();let mut row=Vec::new();let mut width=0.;for &size in sizes{if size.0>available_mm{return Err("image wider than column".into())}if !row.is_empty()&&(row.len()==4||width+FIGURE_GAP_MM+size.0>available_mm+1e-9){rows.push(std::mem::take(&mut row));width=0.;}width+=if row.is_empty(){size.0}else{FIGURE_GAP_MM+size.0};row.push(size);}if !row.is_empty(){rows.push(row)}Ok(rows)}
/// A composite retains its pixels and contributes one logical unit per annotated column.
pub fn figure_horizontal_units(node:&crate::export_tree::Node)->usize{
    use crate::export_tree::{Node,Tree};
    fn image(node:&Node)->Option<&Node>{if node.tag=="img"{Some(node)}else{node.children.iter().filter_map(Tree::element).find_map(image)}}
    let image=image(node).unwrap_or(node);
    let role=image.attr("data-print-role").or_else(||node.attr("data-print-role"));
    if !node.has_class("option-figure")&&role==Some("composite"){
        panel_grid_from_attrs(image).or_else(||panel_grid_from_attrs(node)).map_or(1,|(_,columns)|columns as usize)
    }else{1}
}
/// Logical columns are preferred proportions, with actual image widths as
/// lower bounds. Spare space in a wide composite's slot can accommodate a
/// neighbour without resizing either picture or discarding a feasible row.
/// Equalise the two end slots' spare width so the actual picture group, as
/// well as each picture within its slot, is centred in the available row.
pub fn spread_figure_columns_mm(widths:&[f64],units:&[usize],available_mm:f64)->Option<Vec<f64>>{
    spread_figure_columns_with_gap_mm(widths,units,available_mm,FIGURE_GAP_MM)
}

pub fn spread_figure_columns_with_gap_mm(widths:&[f64],units:&[usize],available_mm:f64,gap_mm:f64)->Option<Vec<f64>>{
    if widths.is_empty()||widths.len()!=units.len()||!available_mm.is_finite()||available_mm<=0.||!gap_mm.is_finite()||gap_mm<0.
        ||units.iter().any(|unit|*unit==0||*unit>16)
        ||widths.iter().any(|width|!width.is_finite()||*width<=0.){return None;}
    let total=available_mm+gap_mm;
    let minimum=widths.iter().sum::<f64>()+gap_mm*widths.len() as f64;
    if minimum>total+1e-6{return None;}
    let mut columns=vec![0.;widths.len()];
    let mut active=vec![true;widths.len()];let mut remaining=total;
    loop{
        let weight=units.iter().zip(&active).filter(|(_,active)|**active).map(|(unit,_)|*unit).sum::<usize>();
        if weight==0{break;}
        let pitch=remaining/weight as f64;
        let constrained=(0..widths.len()).filter(|i|active[*i]&&pitch*units[*i] as f64-gap_mm<widths[*i]).collect::<Vec<_>>();
        if constrained.is_empty(){for i in 0..widths.len(){if active[i]{columns[i]=pitch*units[i] as f64-gap_mm;}}break;}
        for i in constrained{columns[i]=widths[i];active[i]=false;remaining-=widths[i]+gap_mm;}
    }
    if columns.len()>1{
        let last=columns.len()-1;
        let spare=((columns[0]-widths[0])+(columns[last]-widths[last]))/2.;
        columns[0]=widths[0]+spare;columns[last]=widths[last]+spare;
    }
    Some(columns)
}
pub fn spread_figure_rows_mm(sizes:&[(f64,f64)],units:&[usize],available_mm:f64)->Result<Vec<Vec<(f64,f64)>>,String>{
    if sizes.len()!=units.len(){return Err("题图行列标记无效".into());}
    let mut rows=vec![];let mut start=0;
    while start<sizes.len(){
        if spread_figure_columns_mm(&[sizes[start].0],&units[start..start+1],available_mm).is_none(){return Err("image wider than column".into());}
        let mut end=start+1;
        while end<sizes.len()&&end-start<4{
            let widths=sizes[start..=end].iter().map(|size|size.0).collect::<Vec<_>>();
            if spread_figure_columns_mm(&widths,&units[start..=end],available_mm).is_none(){break;}
            end+=1;
        }
        rows.push(sizes[start..end].to_vec());start=end;
    }
    // For exactly 4 figures that greedily split into an unbalanced 3+1, prefer a
    // balanced 2+2 when both pairs fit and total vertical height does not grow.
    if sizes.len() == 4
        && rows.len() == 2
        && rows[0].len() == 3
        && rows[1].len() == 1
        && spread_figure_columns_mm(&[sizes[0].0, sizes[1].0], &units[0..2], available_mm).is_some()
        && spread_figure_columns_mm(&[sizes[2].0, sizes[3].0], &units[2..4], available_mm).is_some()
    {
        let h_3_1 = rows[0].iter().map(|s| s.1).fold(0.0_f64, f64::max)
            + rows[1].iter().map(|s| s.1).fold(0.0_f64, f64::max);
        let h_2_2 = sizes[0].1.max(sizes[1].1) + sizes[2].1.max(sizes[3].1);
        if h_2_2 <= h_3_1 + 0.5 {
            return Ok(vec![sizes[0..2].to_vec(), sizes[2..4].to_vec()]);
        }
    }
    Ok(rows)
}
#[cfg(test)]mod spread_tests{
    use super::*;
    #[test]fn composite_columns_share_the_row_without_resizing_or_guessing_panels(){
        let node=crate::export_tree::parse("<div class=\"figure-group\"><img data-print-role=\"composite\" data-print-panel-rows=\"1\" data-print-panel-columns=\"2\"></div>");
        let group=node.children[0].element().unwrap();assert_eq!(figure_horizontal_units(group),2);
        let columns=spread_figure_columns_mm(&[34.,34.,68.],&[1,1,2],175.).unwrap();
        assert_eq!(columns,vec![46.125,40.75,80.125]);
        assert_eq!(columns.iter().sum::<f64>()+2.*FIGURE_GAP_MM,175.);
        for role in ["flowchart","option","diagram"]{
            let node=crate::export_tree::parse(&group.serialize().replace("composite",role));
            assert_eq!(figure_horizontal_units(node.children[0].element().unwrap()),1);
        }
        let node=crate::export_tree::parse("<img data-print-role=\"composite\" width=\"800\" height=\"100\">");
        assert_eq!(figure_horizontal_units(node.children[0].element().unwrap()),1);
    }
    #[test]fn bounded_slots_preserve_four_figure_limit_and_reflow_only_when_needed(){
        let sizes=[(40.,30.);5];let before=sizes;
        assert_eq!(spread_figure_rows_mm(&sizes,&[1;5],175.).unwrap().iter().map(Vec::len).collect::<Vec<_>>(),vec![4,1]);
        assert_eq!(sizes,before);
        assert_eq!(spread_figure_columns_mm(&[80.,40.,40.],&[1,1,1],175.).unwrap(),vec![81.75,43.5,41.75]);
        let sizes=[(80.,40.),(40.,30.),(40.,20.)];
        assert_eq!(spread_figure_rows_mm(&sizes,&[1,1,1],175.).unwrap(),vec![sizes.to_vec()]);
        assert_eq!(spread_figure_rows_mm(&[(80.,40.),(44.,30.),(44.,20.)],&[1,1,1],175.).unwrap().iter().map(Vec::len).collect::<Vec<_>>(),vec![2,1]);
        assert!(spread_figure_rows_mm(&[(176.,20.)],&[1],175.).is_err());
    }
    #[test]fn actual_widths_take_precedence_over_logical_slot_weights(){
        for(widths,units)in [(vec![86.,47.5],vec![3,1]),(vec![47.5,86.],vec![1,3]),(vec![10.,80.,30.,40.],vec![1,2,1,1])]{
            let before=widths.clone();let columns=spread_figure_columns_mm(&widths,&units,175.).unwrap();
            assert!(widths.iter().zip(&columns).all(|(w,c)|*c+1e-6>=*w));
            assert!((columns.iter().sum::<f64>()+FIGURE_GAP_MM*(columns.len()-1)as f64-175.).abs()<1e-6);
            assert_eq!(widths,before);
        }
        assert_eq!(spread_figure_columns_mm(&[86.,47.5],&[3,1],175.).unwrap(),vec![104.75,66.25]);
        assert!(spread_figure_columns_mm(&[90.,82.],&[3,1],175.).is_none());
        assert!(spread_figure_columns_mm(&[f64::NAN],&[1],175.).is_none());
        assert!(spread_figure_columns_mm(&[40.],&[0],175.).is_none());
    }
    #[test]fn complete_picture_rows_have_equal_outer_space_without_resizing(){
        for(widths,units)in [(vec![86.,47.5],vec![3,1]),(vec![47.5,86.],vec![1,3]),(vec![34.,34.,68.],vec![1,1,2]),(vec![10.,80.,30.,40.],vec![1,2,1,1]),(vec![40.;4],vec![1;4])]{
            for available in [175.,widths.iter().sum::<f64>()+FIGURE_GAP_MM*(widths.len()-1)as f64]{
                let before=widths.clone();let columns=spread_figure_columns_mm(&widths,&units,available).unwrap();
                let last=widths.len()-1;
                let left=(columns[0]-widths[0])/2.;let right=(columns[last]-widths[last])/2.;
                assert!((left-right).abs()<1e-8);
                assert!(columns.iter().zip(&widths).all(|(c,w)|*c+1e-8>=*w));
                assert!((columns.iter().sum::<f64>()+FIGURE_GAP_MM*last as f64-available).abs()<1e-8);
                let reversed=spread_figure_columns_mm(&widths.iter().rev().copied().collect::<Vec<_>>(),&units.iter().rev().copied().collect::<Vec<_>>(),available).unwrap();
                assert!(columns.iter().zip(reversed.iter().rev()).all(|(a,b)|(a-b).abs()<1e-8));
                assert_eq!(widths,before);
            }
        }
    }
}
#[cfg(test)]mod option_group_tests{
    use super::*;
    use crate::export_tree::{Node,Tree};
    fn images(node:&Node)->Vec<&Node>{if node.tag=="img"{vec![node]}else{node.children.iter().filter_map(Tree::element).flat_map(images).collect()}}
    #[test]fn automatic_option_groups_share_physical_reference_and_preserve_aspect(){
        let metrics=crate::print_rules::answer_space::tests::Metrics;
        let mut pages=vec![crate::export_tree::parse("<div class=\"graphic-options\"><div class=\"figure-group option-figure\" data-print-complexity=\"simple\"><img src=\"/assets/wide\"></div><div class=\"figure-group option-figure\" data-print-complexity=\"standard\"><img src=\"/assets/tall\"></div><div class=\"figure-group option-figure\" data-print-complexity=\"complex\"><img src=\"/assets/square\"></div></div>")];
        prepare_auto_sizes(&mut pages,"选择题",&metrics).unwrap();size_figures(&mut pages,"选择题",17,&metrics).unwrap();
        for(image,expected)in images(&pages[0]).into_iter().zip([30.,34./3.,38.]){
            let width=image.attr("data-print-width-mm").unwrap().parse::<f64>().unwrap();
            assert!((width-expected).abs()<1e-4,"width={width}, expected={expected}");
        }
        let before=pages.clone();prepare_auto_sizes(&mut pages,"选择题",&metrics).unwrap();size_figures(&mut pages,"选择题",17,&metrics).unwrap();assert_eq!(pages,before);
    }
    #[test]fn confirmed_widths_and_unknown_geometry_remain_independent(){
        let metrics=crate::print_rules::answer_space::tests::Metrics;
        let mut pages=vec![crate::export_tree::parse("<div class=\"graphic-options\"><div class=\"figure-group option-figure\" data-print-width-mm=\"60\"><img src=\"/assets/wide\"></div><div class=\"figure-group option-figure\"><img src=\"/assets/wide\"></div><div class=\"figure-group option-figure\"><img src=\"/assets/square\"></div><div class=\"figure-group option-figure\"><img src=\"/assets/unknown\"></div></div>")];
        prepare_auto_sizes(&mut pages,"选择题",&metrics).unwrap();size_figures(&mut pages,"选择题",999,&metrics).unwrap();
        let widths=images(&pages[0]).iter().map(|n|n.attr("data-print-width-mm").unwrap().parse::<f64>().unwrap()).collect::<Vec<_>>();
        assert_eq!(widths,vec![51.,28.9,28.9,28.9]);
        assert_eq!(pages[0].children[0].element().unwrap().attr("data-print-columns"),Some("2"));
        let before=pages.clone();prepare_auto_sizes(&mut pages,"选择题",&metrics).unwrap();size_figures(&mut pages,"选择题",12,&metrics).unwrap();assert_eq!(pages,before);
    }
    #[test]fn reuses_keep_their_source_size_across_different_option_contexts(){
        let metrics=crate::print_rules::answer_space::tests::Metrics;
        let mut pages=vec![crate::export_tree::parse("<div class=\"graphic-options\"><div class=\"figure-group option-figure\" data-figure-id=\"base\"><img src=\"/assets/wide\"></div><div class=\"figure-group option-figure\"><img src=\"/assets/tall\"></div></div><div class=\"graphic-options\"><div class=\"figure-group option-figure\" data-figure-id=\"copy\" data-print-reuse-of=\"base\"><img src=\"/assets/wide\"></div><div class=\"figure-group option-figure\"><img src=\"/assets/square\"></div></div>")];
        prepare_auto_sizes(&mut pages,"选择题",&metrics).unwrap();size_figures(&mut pages,"选择题",37,&metrics).unwrap();
        let all=images(&pages[0]);assert_eq!(all[0].attr("data-print-width-mm"),Some("34"));assert_eq!(all[0].attr("data-print-width-mm"),all[2].attr("data-print-width-mm"));
        assert!(!all[0].has_attr("data-print-auto-width")&&!all[2].has_attr("data-print-auto-width"));
    }
    #[test]
    fn legacy_four_picture_choices_scale_but_text_choices_and_shared_rows_do_not() {
        let metrics=crate::print_rules::answer_space::tests::Metrics;
        for (class, description, expected) in [("options", "", "25.5"), ("options", "explanation", "30"), ("graphic-options shared-figure-row", "", "30")] {
            let choices = ('A'..='D').map(|label| format!("<div>{label}. {description}<img data-print-width-mm=\"30\" src=\"/assets/square\"></div>")).collect::<String>();
            let mut pages = vec![crate::export_tree::parse(&format!("<div class=\"{class}\">{choices}</div>"))];
            for number in [1, 42] {
                size_figures(&mut pages,"选择题",number,&metrics).unwrap();
                assert!(images(&pages[0]).iter().all(|img| img.attr("data-print-width-mm") == Some(expected)));
            }
        }
    }
    #[test]
    fn shared_scale_same_height_options_preserve_exact_relative_widths_in_print() {
        struct SameH;
        impl super::super::PrintMetrics for SameH {
            fn image_size_px(&self, source: &str) -> Option<(f64, f64)> {
                match source {
                    "/assets/narrow" => Some((110., 112.)),
                    "/assets/wide" => Some((154., 112.)),
                    _ => None,
                }
            }
            fn text_width_pt(&self, text: &str, font_pt: f64) -> Option<f64> { Some(text.len() as f64 * font_pt * 0.5) }
            fn math_size_pt(&self, _: &crate::export_tree::Node, font_pt: f64) -> Option<(f64, f64)> { Some((font_pt, font_pt)) }
        }
        let html = r#"<div class="graphic-options"><div class="figure-group option-figure" data-auto-scale-group="g1"><img src="/assets/narrow" data-auto-scale-group="g1"></div><div class="figure-group option-figure" data-auto-scale-group="g1"><img src="/assets/narrow" data-auto-scale-group="g1"></div><div class="figure-group option-figure" data-auto-scale-group="g1"><img src="/assets/narrow" data-auto-scale-group="g1"></div><div class="figure-group option-figure" data-auto-scale-group="g1"><img src="/assets/wide" data-auto-scale-group="g1"></div></div>"#;
        let mut pages = vec![crate::export_tree::parse(html)];
        prepare_auto_sizes(&mut pages, "选择题", &SameH).unwrap();
        size_figures(&mut pages, "选择题", 1, &SameH).unwrap();
        let ws: Vec<f64> = images(&pages[0]).iter().map(|im| im.attr("data-print-width-mm").unwrap().parse().unwrap()).collect();
        // Equal physical scale => wide/narrow ratio == 154/110 = 1.4, and stays 4 columns
        assert!((ws[3] / ws[0] - 154. / 110.).abs() < 1e-3, "ws={ws:?}");
        assert_eq!(pages[0].children[0].element().unwrap().attr("data-print-columns"), Some("4"));
    }
}
pub fn figure_caption(label:&str,kind:&str,number:usize)->String{use std::sync::OnceLock;static PREFIX:OnceLock<regex::Regex>=OnceLock::new();let label=PREFIX.get_or_init(||regex::Regex::new(r"^第\s*\d+\s*题(?:\s*[·・]\s*)?").unwrap()).replace(label.trim(),"").trim().to_owned();if ["选择题","填空题"].contains(&kind){format!("第{number}题{}",if label.is_empty(){String::new()}else{format!(" · {label}")})}else{label}}
pub(crate) fn general_six(value:f64)->String{
 if value==0.{return if value.is_sign_negative(){"-0".into()}else{"0".into()}}
 let scientific=format!("{value:.5e}");let (mantissa,exponent)=scientific.split_once('e').unwrap();let exponent=exponent.parse::<i32>().unwrap();
 if !(-4..6).contains(&exponent){format!("{}e{exponent:+03}",mantissa.trim_end_matches('0').trim_end_matches('.'))}else{let decimals=(5-exponent).max(0)as usize;let value=format!("{value:.decimals$}");if decimals>0{value.trim_end_matches('0').trim_end_matches('.').into()}else{value}}
}
pub fn size_figures(pages:&mut[crate::export_tree::Node],kind:&str,number:usize,metrics:&impl super::PrintMetrics)->Result<(),String>{
    size_figures_in(pages,kind,number,metrics,super::PAGE_WIDTH_MM)
}
pub(crate) fn size_figures_in(pages:&mut[crate::export_tree::Node],kind:&str,number:usize,metrics:&impl super::PrintMetrics,available:f64)->Result<(),String>{
 use crate::export_tree::{Node,Tree};
 fn first_image(node:&Node)->Option<&Node>{if node.tag=="img"{Some(node)}else{node.children.iter().filter_map(Tree::element).find_map(first_image)}}
 fn numeric(value:Option<&str>)->Result<Option<f64>,String>{value.map(|v|v.trim().parse::<f64>().map_err(|_|"题图宽度无效".into())).transpose()}
 fn visit(node:&mut Node,mut width:Option<f64>,mut role:String,mut option:bool,mut complexity:Option<String>,mut panels:Option<(u8,u8)>,mut usage:Option<String>,mut answer_mode:Option<String>,mut density:Option<String>,kind:&str,number:usize,metrics:&impl super::PrintMetrics,available:f64)->Result<(),String>{
  restore_option_width(node);
  option=option||["options","graphic-options","option-figure"].iter().any(|class|node.has_class(class));if node.has_class("source-panel"){return Ok(())}
  if node.has_class("figure-group")||node.tag=="img"{
   let inherited=width.is_some();if option{role="option".into()}else if !inherited{role=node.attr("data-print-role").unwrap_or(&role).to_owned()};if !inherited{complexity=node.attr("data-print-complexity").map(str::to_owned).or(complexity);usage=node.attr("data-print-usage").map(str::to_owned).or(usage);answer_mode=node.attr("data-print-answer-mode").map(str::to_owned).or(answer_mode);density=node.attr("data-print-density").map(str::to_owned).or(density);}
   let image=first_image(node);
   if !inherited{if let Some(image)=image{role=if option{"option".into()}else{image.attr("data-print-role").unwrap_or(node.attr("data-print-role").unwrap_or(&role)).to_owned()};complexity=image.attr("data-print-complexity").or(node.attr("data-print-complexity")).map(str::to_owned).or(complexity);panels=panel_grid_from_attrs(image).or_else(||panel_grid_from_attrs(node));usage=image.attr("data-print-usage").or(node.attr("data-print-usage")).map(str::to_owned).or(usage);answer_mode=image.attr("data-print-answer-mode").or(node.attr("data-print-answer-mode")).map(str::to_owned).or(answer_mode);density=image.attr("data-print-density").or(node.attr("data-print-density")).map(str::to_owned).or(density);}}
   let mut requested=if inherited{width}else{numeric(node.attr("data-print-width-mm"))?};if requested.is_none(){requested=numeric(image.and_then(|image|image.attr("data-print-width-mm")))?;}
   width=Some(if let Some(image)=image{figure_size_for_usage_from_source_in(image.attr("src").unwrap_or(""),kind,&role,complexity.as_deref(),requested,panels,usage.as_deref(),answer_mode.as_deref(),density.as_deref(),metrics,available)?.0}else{match requested{Some(value)=>value,None=>default_width(kind,&role,complexity.as_deref().filter(|v|!v.is_empty()))?}});
   node.set_attr("data-print-width-mm",general_six(width.unwrap()));if let Some(complexity)=&complexity{node.set_attr("data-print-complexity",complexity)}node.set_attr("data-print-role",&role);if let Some((rows,columns))=panels{node.set_attr("data-print-panel-rows",rows.to_string());node.set_attr("data-print-panel-columns",columns.to_string());}if let Some(u)=&usage{node.set_attr("data-print-usage",u);}if let Some(m)=&answer_mode{node.set_attr("data-print-answer-mode",m);}if let Some(d)=&density{node.set_attr("data-print-density",d);}
   if number != 0 && node.has_class("figure-group")&&role!="option"{let index=node.children.iter().position(|child|child.has_class("figure-caption")).unwrap_or_else(||{let mut caption=Node::new("div");caption.set_attr("class","figure-caption");node.children.push(caption.into());node.children.len()-1});let label=figure_caption(&node.children[index].text(),kind,number);if label.is_empty(){node.children.remove(index);}else{node.children[index].element_mut().unwrap().children=vec![Tree::Text(label)];}}
  }
  for child in node.children.iter_mut().filter_map(Tree::element_mut){visit(child,width,role.clone(),option,complexity.clone(),panels,usage.clone(),answer_mode.clone(),density.clone(),kind,number,metrics,available)?}
  if (node.has_class("graphic-options")||node.has_class("options"))&&!node.has_class("shared-figure-row"){finish_graphic_options(node,available)?;}Ok(())
 }
 for page in pages{visit(page,None,"diagram".into(),false,None,None,None,None,None,kind,number,metrics,available)?}Ok(())
}
#[cfg(test)]mod writeback_tests{
 #[test]fn paper_figure_attributes_match_python(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["sized_figures"].as_array().unwrap(){let mut pages=vec![crate::export_tree::parse(case["source"].as_str().unwrap())];super::size_figures(&mut pages,case["kind"].as_str().unwrap(),7,&crate::print_rules::answer_space::tests::Metrics).unwrap();assert_eq!(pages[0].serialize(),case["expected"].as_str().unwrap(),"{case}");}}
 #[test]fn nominal_rows_respect_width_epsilon_and_four_image_limit(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["figure_rows"].as_array().unwrap(){let sizes:Vec<(f64,f64)>=serde_json::from_value(case["sizes"].clone()).unwrap();let result=super::figure_rows_mm(&sizes,case["width"].as_f64().unwrap());if case.get("expected").is_some(){let expected:Vec<Vec<(f64,f64)>>=serde_json::from_value(case["expected"].clone()).unwrap();assert_eq!(result.unwrap(),expected);}else{assert_eq!(result.unwrap_err(),case["error"].as_str().unwrap());}}}
}
#[cfg(test)]mod tests{#[test]fn fixed_figure_geometry_vectors(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["sizes"].as_array().unwrap(){
// Automatic ordinary diagrams intentionally depart from the old Python oracle;
// diagram_aspect.rs tests their new numeric contract independently.
if case["role"]=="diagram"&&case["width_mm"].is_null()&&case["expected"].is_array(){continue;}
let pixels=(case["pixels"][0].as_f64().unwrap(),case["pixels"][1].as_f64().unwrap());let panels=case["panels"].as_array().map(|p|(p[0].as_u64().unwrap()as u8,p[1].as_u64().unwrap()as u8));let actual=super::resolve_print_size(pixels,case["kind"].as_str().unwrap(),case["role"].as_str().unwrap(),case["complexity"].as_str(),case["width_mm"].as_f64(),panels);if let Some(expected)=case["expected"].as_array(){let actual=actual.unwrap();assert!((actual.0-expected[0].as_f64().unwrap()).abs()<0.000000001,"{case}");assert!((actual.1-expected[1].as_f64().unwrap()).abs()<0.000000001,"{case}");}else{assert_eq!(actual.unwrap_err(),case["error"].as_str().unwrap());}}}}
