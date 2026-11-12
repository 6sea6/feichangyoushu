//! Reviewed figure maintenance with optional content-preserving classroom pagination.
use crate::{CoreError,export_tree::{Node,Tree}};
use serde::Deserialize;
use serde_json::{Map,Value,json};
use std::{collections::{HashMap,HashSet},path::Path};

#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Part { index:u32, src:String, crop:[f64;4], role:String, complexity:String, #[serde(default)] panel_grid:Option<Value> }
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Split { id:String, src:String, source_size:[f64;2], parts:Vec<Part> }
fn invalid(message:&str)->CoreError{CoreError::InvalidInput(format!("题图裁分维护：{message}"))}
fn child_id(s:&Split,p:&Part)->String{format!("{}-part{}",s.id,p.index)}
fn hint(old:&Value,s:&Split,p:&Part)->Value{
    let mut h=old.clone();h["id"]=child_id(s,p).into();h["role"]=p.role.clone().into();h["complexity"]=p.complexity.clone().into();
    h.as_object_mut().unwrap().remove("panel_grid");
    if let Some(grid)=&p.panel_grid{h["panel_grid"]=grid.clone();}
    if let Some(w)=old["width_mm"].as_f64(){h["width_mm"]=(w*(p.crop[2]-p.crop[0])/s.source_size[0]).into();}
    h
}
fn style(node:&Node,key:&str)->Option<f64>{node.attr("style")?.split(';').find_map(|s|{let(k,v)=s.split_once(':')?;(k.trim()==key).then(||v.trim().strip_suffix("px")?.trim().parse().ok()).flatten()})}
fn set_style(node:&mut Node,key:&str,value:f64){
    let mut styles=node.attr("style").unwrap_or("").split(';').filter_map(|s|{let(k,v)=s.split_once(':')?;(k.trim()!=key).then(||format!("{}:{}",k.trim(),v.trim()))}).collect::<Vec<_>>();
    styles.push(format!("{key}:{value:.3}px"));node.set_attr("style",styles.join(";"));
}
fn image(node:&Node)->Option<&Node>{if node.tag=="img"{Some(node)}else{node.children.iter().filter_map(Tree::element).find_map(image)}}
fn children_from(group:&Node,s:&Split)->Result<Vec<Node>,CoreError>{
    // A single image plus an optional empty caption is the supported crop unit.
    let images=group.children.iter().filter_map(Tree::element).filter(|n|n.tag=="img").collect::<Vec<_>>();
    if images.len()!=1||images[0].attr("src")!=Some(&s.src)
        ||group.children.iter().any(|c|match c{Tree::Text(t)=>!t.trim().is_empty(),Tree::Element(n)=>n.tag!="img"&&!(n.has_class("figure-caption")&&n.text().trim().is_empty())}){
        return Err(invalid("待拆实例必须只有原图，不能删除文字、非空图注或其他内容"));
    }
    let mut result=vec![];
    for part in &s.parts{
        let mut next=group.clone();let mut img=images[0].clone();
        img.set_attr("src",&part.src);img.set_attr("width",(part.crop[2]-part.crop[0]).to_string());img.set_attr("height",(part.crop[3]-part.crop[1]).to_string());
        img.attrs.retain(|(k,_)|!k.starts_with("data-print-"));
        next.attrs.retain(|(k,_)|!k.starts_with("data-print-")&&!k.starts_with("data-auto-")&&!k.starts_with("data-base-"));
        let mut classes=next.attr("class").unwrap_or("figure-group").split_whitespace().filter(|c|*c!="option-figure").map(str::to_owned).collect::<Vec<_>>();
        if part.role=="option"{classes.push("option-figure".into());}
        next.set_attr("class",classes.join(" "));next.set_attr("data-figure-id",child_id(s,part));next.set_attr("data-asset-id",child_id(s,part));
        next.set_attr("data-layout-revision","reviewed-figure-crop-v1");next.set_attr("data-print-role",&part.role);next.set_attr("data-print-complexity",&part.complexity);
        if let Some(grid)=&part.panel_grid{next.set_attr("data-print-panel-rows",grid["rows"].to_string());next.set_attr("data-print-panel-columns",grid["columns"].to_string());}
        if let (Some(x),Some(y),Some(w))=(style(group,"left"),style(group,"top"),style(group,"width")){
            let scale=w/s.source_size[0];let width=(part.crop[2]-part.crop[0])*scale;
            let x=if s.parts.len()==1{x+(w-width)/2.}else{x+part.crop[0]*scale};
            set_style(&mut next,"left",x);set_style(&mut next,"top",y+part.crop[1]*scale);set_style(&mut next,"width",width);
        }
        next.children=vec![img.into()];result.push(next);
    }
    Ok(result)
}
fn transform(html:&str,specs:&[Split])->Result<String,CoreError>{
    fn visit(node:&mut Node,specs:&[Split],seen:&mut HashSet<String>)->Result<(),CoreError>{
        let mut children=vec![];
        for mut c in std::mem::take(&mut node.children){
            if let Some(group)=c.element().filter(|n|n.has_class("figure-group")){
                let matches=specs.iter().filter(|s|{
                    match group.attr("data-figure-id"){Some(id)=>id==s.id,None=>image(group).and_then(|i|i.attr("src"))==Some(s.src.as_str())}
                }).collect::<Vec<_>>();
                if matches.len()>1{return Err(invalid("无实例ID的重复素材不能猜测归属"));}
                if let Some(s)=matches.first(){if !seen.insert(s.id.clone()){return Err(invalid("同页原实例重复"));}children.extend(children_from(group,s)?.into_iter().map(Tree::from));continue;}
            }
            if let Some(n)=c.element_mut(){visit(n,specs,seen)?;}children.push(c);
        }
        node.children=children;Ok(())
    }
    let mut root=crate::export_tree::parse(html);let mut seen=HashSet::new();visit(&mut root,specs,&mut seen)?;
    if seen.len()!=specs.len(){return Err(invalid("正文图形与裁分实例不一致"));}
    Ok(root.serialize())
}

// Layout wrappers/page boundaries may change. Prose, MathML, answer slots and
// figure identities may not. A continuation can repeat an exact earlier paragraph.
fn repaginate(record:&mut Value,pages:&Value,assets:&Path)->Result<(),CoreError>{
    fn canonical(node:&Node)->String{
        let mut node=node.clone();
        fn sort(node:&mut Node){node.attrs.sort_by(|a,b|a.0.cmp(&b.0));for c in &mut node.children{if let Some(n)=c.element_mut(){sort(n);}}}
        sort(&mut node);node.serialize()
    }
    fn tokens(node:&Node,out:&mut Vec<String>){
        if node.tag=="img"{return;}
        if node.tag=="math"||node.has_class("blank")||node.has_class("answer-parentheses"){
            out.push(canonical(node));return;
        }
        for c in &node.children{match c{Tree::Text(t)=>out.extend(t.chars().filter(|c|!c.is_whitespace()).map(|c|c.to_string())),Tree::Element(n)=>tokens(n,out)}}
    }
    fn paragraphs(node:&Node,out:&mut HashSet<Vec<String>>){
        if node.tag=="p"{let mut t=vec![];tokens(node,&mut t);if !t.is_empty(){out.insert(t);}}
        for n in node.children.iter().filter_map(Tree::element){paragraphs(n,out);}
    }
    fn image_count(node:&Node)->usize{usize::from(node.tag=="img")+node.children.iter().filter_map(Tree::element).map(image_count).sum::<usize>()}
    fn walk(node:&Node,allowed:&HashSet<Vec<String>>,seen:&mut HashSet<Vec<String>>,out:&mut Vec<String>,figures:&mut HashSet<(String,String,String)>)->Result<(),CoreError>{
        if node.has_class("figure-group"){
            if image_count(node)!=1{return Err(invalid("续页每个题图实例必须只有一张素材"));}
            let id=node.attr("data-figure-id").ok_or_else(||invalid("续页题图缺少实例ID"))?;
            let img=image(node).unwrap();let src=img.attr("src").ok_or_else(||invalid("续页题图缺少素材"))?;
            figures.insert((id.into(),src.into(),img.attr("alt").unwrap_or("").into()));
            tokens(node,out);return Ok(());
        }
        if node.tag=="p"{
            let mut t=vec![];tokens(node,&mut t);
            if node.has_class("continuation-context")&&seen.contains(&t){
                if !allowed.contains(&t){return Err(invalid("续页上下文不是原有完整段落"));}
                return Ok(());
            }
            seen.insert(t);
        }
        if node.tag=="math"||node.has_class("blank")||node.has_class("answer-parentheses"){tokens(node,out);return Ok(());}
        if node.tag=="img"{return Err(invalid("续页图片必须保留原题图实例容器"));}
        for c in &node.children{match c{Tree::Text(t)=>out.extend(t.chars().filter(|c|!c.is_whitespace()).map(|c|c.to_string())),Tree::Element(n)=>walk(n,allowed,seen,out,figures)?}}
        Ok(())
    }
    let proposed=pages.as_array().filter(|p|!p.is_empty()).ok_or_else(||invalid("课堂续页不能为空"))?;
    let old_ids=record["pages"].as_array().unwrap().iter().map(|p|p["id"].as_str().unwrap()).collect::<Vec<_>>();
    let mut unique=HashSet::new();let mut retained=vec![];
    for p in proposed{
        let id=p["id"].as_str().filter(|id|!id.is_empty()).ok_or_else(||invalid("续页ID无效"))?;
        if !unique.insert(id)||p.as_object().is_none_or(|p|p.keys().any(|k|k!="id"&&k!="html")){return Err(invalid("续页ID重复或包含非正文参数"));}
        if old_ids.contains(&id){retained.push(id);}
    }
    if retained!=old_ids{return Err(invalid("原课堂页身份及顺序必须保留"));}
    let original=crate::question_edit::normalize_question_edit(record,json!({"pages":record["pages"]}).as_object().unwrap(),assets)?;
    let mut next=crate::question_edit::normalize_question_edit(record,json!({"pages":pages}).as_object().unwrap(),assets)?;
    let roots=original["pages"].as_array().unwrap().iter().map(|p|crate::export_tree::parse(p["html"].as_str().unwrap())).collect::<Vec<_>>();
    let mut allowed=HashSet::new();for root in &roots{paragraphs(root,&mut allowed);}
    let signature=|roots:&[Node]|->Result<_,CoreError>{let mut seen=HashSet::new();let mut content=vec![];let mut figures=HashSet::new();for root in roots{walk(root,&allowed,&mut seen,&mut content,&mut figures)?;}Ok((content,figures))};
    let next_roots=next["pages"].as_array().unwrap().iter().map(|p|crate::export_tree::parse(p["html"].as_str().unwrap())).collect::<Vec<_>>();
    if signature(&roots)?!=signature(&next_roots)?{return Err(invalid("续页改变了正文顺序、公式、作答空位或题图身份"));}
    for key in ["reviewed","answer_reviewed","transcription_status","transcription"]{if let Some(v)=record.get(key){next[key]=v.clone();}else{next.as_object_mut().unwrap().remove(key);}}
    *record=next;Ok(())
}

/// Derive crop references and optional content-preserving classroom page breaks.
/// New immutable assets must already have passed the crop/approval preflight.
pub(crate) fn apply(record:&mut Value,changes:&Map<String,Value>,assets:&Path)->Result<(),CoreError>{
    if changes.keys().any(|k|k!="figure_splits"&&k!="classroom_pages"){return Err(invalid("只接受figure_splits和可选classroom_pages参数"));}
    let splits:Vec<Split>=serde_json::from_value(changes.get("figure_splits").cloned().ok_or_else(||invalid("缺少裁分参数"))?).map_err(|_|invalid("裁分参数结构无效"))?;
    if splits.is_empty(){return Err(invalid("裁分清单不能为空"));}
    let old=record.clone();let layouts=record["course_layout"].as_array().ok_or_else(||invalid("缺少原图声明"))?;
    let known=layouts.iter().flat_map(|p|p["figures"].as_array().into_iter().flatten()).map(|f|(f["id"].as_str().unwrap_or("").to_owned(),f)).collect::<HashMap<_,_>>();
    let mut identities=HashSet::new();let mut children=HashSet::new();
    for s in &splits{
        if !identities.insert(s.id.clone())||known.get(&s.id).is_none_or(|f|f["src"]!=s.src||f["label"].as_str().is_some_and(|l|!l.is_empty())){return Err(invalid("原实例、原素材或图注冲突"));}
        if s.parts.is_empty()||s.parts.len()>16||s.source_size.iter().any(|n|!n.is_finite()||*n<=0.){return Err(invalid("原图尺寸或子图数量无效"));}
        let mut indices=HashSet::new();
        for p in &s.parts{
            let [l,t,r,b]=p.crop;
            if p.index==0||!indices.insert(p.index)||!children.insert(child_id(s,p))||known.contains_key(&child_id(s,p))
                ||p.crop.iter().any(|n|!n.is_finite()||n.fract()!=0.)||l<0.||t<0.||r<=l||b<=t||r>s.source_size[0]||b>s.source_size[1]
                ||!["diagram","grid","option","composite"].contains(&p.role.as_str())
                ||!["simple","standard","complex"].contains(&p.complexity.as_str())
                ||(p.role=="composite")!=p.panel_grid.is_some(){return Err(invalid("子图身份、裁切范围或用途无效"));}
        }
        if record["print_layout"]["figures"].as_array().into_iter().flatten().any(|h|h["reuse_of"]==s.id||h["id"]==s.id&&(h.get("reuse_of").is_some()||h["repeat"]==true)){return Err(invalid("显式重复/复用图需另行核对"));}
    }
    let mut layouts=layouts.clone();
    for page in &mut layouts{
        let local=splits.iter().filter(|s|page["figures"].as_array().is_some_and(|fs|fs.iter().any(|f|f["id"]==s.id))).cloned().collect::<Vec<_>>();
        if local.is_empty(){continue;}
        if page["layout"]=="authored"{page["html"]=transform(page["html"].as_str().ok_or_else(||invalid("课堂正文无效"))?,&local)?.into();}
        else if !crate::figure_anchors::references(&crate::export_tree::parse(page["html"].as_str().unwrap_or("")))?.is_empty(){return Err(invalid("语义锚点图需先保留插入关系，拒绝默认移到题尾"));}
        let mut fs=vec![];
        for f in page["figures"].as_array().ok_or_else(||invalid("原图声明无效"))?{
            if let Some(s)=local.iter().find(|s|f["id"]==s.id){for p in &s.parts{let mut next=f.clone();next["id"]=child_id(s,p).into();next["src"]=p.src.clone().into();next["asset_id"]=child_id(s,p).into();
                next["layout_revision"]="reviewed-figure-crop-v1".into();
                if let Some(placement)=f.get("placement"){let scale=placement["width"].as_f64().ok_or_else(||invalid("原图位置无效"))?/s.source_size[0];let width=(p.crop[2]-p.crop[0])*scale;
                    let x=placement["x"].as_f64().ok_or_else(||invalid("原图位置无效"))?;let y=placement["y"].as_f64().ok_or_else(||invalid("原图位置无效"))?;
                    next["placement"]=json!({"x":if s.parts.len()==1{x+(s.source_size[0]*scale-width)/2.}else{x+p.crop[0]*scale},"y":y+p.crop[1]*scale,"width":width});}
                fs.push(next);}}
            else{fs.push(f.clone());}
        }
        page["figures"]=fs.into();
    }
    if let Some(hints)=record.get_mut("print_layout").and_then(|v|v.get_mut("figures")).and_then(Value::as_array_mut){
        let mut next=vec![];let mut found=HashSet::new();
        for h in hints.iter(){if let Some(s)=splits.iter().find(|s|h["id"]==s.id){found.insert(s.id.clone());next.extend(s.parts.iter().map(|p|hint(h,s,p)));}else{next.push(h.clone());}}
        for s in splits.iter().filter(|s|!found.contains(&s.id)){for p in &s.parts{next.push(hint(&json!({}),s,p));}}
        *hints=next;
    }else{return Err(invalid("裁分维护要求显式原图用途清单"));}
    let compatible=old["body_edited"]!=true&&crate::course_merge::matches_compatibility_pages(&old["pages"],old["course_layout"].as_array().unwrap())?;
    record["course_layout"]=layouts.into();
    if compatible{record["pages"]=crate::course_merge::compatibility_pages(record["course_layout"].as_array().unwrap())?;}
    else{
        for page in record["pages"].as_array_mut().ok_or_else(||invalid("缺少正文页"))?{
            let local=splits.iter().filter(|s|old["course_layout"].as_array().unwrap().iter().filter(|p|p["id"]==page["id"]).any(|p|p["figures"].as_array().is_some_and(|fs|fs.iter().any(|f|f["id"]==s.id)))).cloned().collect::<Vec<_>>();
            if !local.is_empty(){page["html"]=transform(page["html"].as_str().ok_or_else(||invalid("正文页无效"))?,&local)?.into();}
        }
    }
    let mut stem=String::new();let mut at=0;let old_stem=old["stem_html"].as_str().ok_or_else(||invalid("原题干无效"))?;
    for (before,after) in old["pages"].as_array().unwrap().iter().zip(record["pages"].as_array().unwrap()){
        let html=before["html"].as_str().ok_or_else(||invalid("原正文无效"))?;let pos=old_stem[at..].find(html).ok_or_else(||invalid("原正文与题干不一致"))?+at;
        stem.push_str(&old_stem[at..pos]);stem.push_str(after["html"].as_str().unwrap());at=pos+html.len();
    }
    stem.push_str(&old_stem[at..]);record["stem_html"]=stem.into();
    crate::question_edit::validate_edited_question_content(record,assets)?;
    if let Some(pages)=changes.get("classroom_pages"){repaginate(record,pages,assets)?;}
    Ok(())
}
