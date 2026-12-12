//! Renumber annotated vector body panels in export copies, never managed assets.
use crate::{CoreError,export_tree::{Node,Tree}};
use quick_xml::{Reader,events::Event};
use base64::{Engine,engine::general_purpose::STANDARD};

struct Glyph {start:usize,end:usize,text:String,matrix:[f64;6]}
fn attributes(element:&quick_xml::events::BytesStart<'_>,reader:&Reader<&[u8]>)->Option<Vec<(String,String)>>{
    element.attributes().map(|a|{let a=a.ok()?;Some((String::from_utf8(a.key.as_ref().to_vec()).ok()?,a.decode_and_unescape_value(reader.decoder()).ok()?.into_owned()))}).collect()
}
fn attr<'a>(attrs:&'a [(String,String)],key:&str)->Option<&'a str>{attrs.iter().find(|(k,_)|k==key).map(|(_,v)|v.as_str())}
fn numbers(value:&str)->Option<Vec<f64>>{value.split(|c:char|c==','||c.is_whitespace()).filter(|s|!s.is_empty()).map(|s|s.parse::<f64>().ok().filter(|v|v.is_finite())).collect()}

// A source panel may encode an item mark as annotated glyphs immediately after
// its number. Only remove complete glyphs on that same baseline.
fn leading_score_glyphs(glyphs: &[Glyph], after: &Glyph) -> Vec<(usize, usize)> {
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut previous = after;
    for g in glyphs.iter().skip_while(|g| g.start <= after.start) {
        if (g.matrix[5] - after.matrix[5]).abs() > 0.1 { break; }
        if g.matrix == after.matrix && g.text == after.text { continue; }
        if g.matrix != previous.matrix || g.text != previous.text {
            text.push_str(&g.text);
        }
        spans.push((text.len(), (g.start, g.end)));
        previous = g;
    }
    let end = super::leading_score_bytes(&text);
    if end == 0 || !spans.iter().any(|(offset, _)| *offset == end) { return Vec::new(); }
    spans.into_iter().take_while(|(offset, _)| *offset <= end).map(|(_, span)| span).collect()
}

/// Return a derived SVG and whether its number is already part of its first line.
fn renumber(source:&[u8],original:&str,number:usize,score:Option<f64>,width_pt:Option<f64>,score_in_heading:bool)->Option<(String,bool)>{
    if source.len()>16*1024*1024 || original.is_empty() || !original.chars().all(|c|c.is_ascii_digit()){return None;}
    let source=std::str::from_utf8(source).ok()?;
    let mut reader=Reader::from_str(source);let mut glyphs=vec![];let(mut defs,mut width,mut height,mut body_font)=(0usize,0.,0.,0.);let mut primitives=false;let mut nested_transform=false;
    loop{let start=reader.buffer_position()as usize;match reader.read_event().ok()?{
        Event::Start(e)|Event::Empty(e)=>{
            let attrs=attributes(&e,&reader)?;let name=e.local_name();
            if name.as_ref()==b"svg"{let v=numbers(attr(&attrs,"viewBox")?)?;if v.len()!=4||v[0]!=0.||v[1]!=0.||v[2]<=0.||v[3]<=0.{return None;}width=v[2];height=v[3];body_font=attr(&attrs,"data-body-font-size")?.parse::<f64>().ok()?;}
            if name.as_ref()==b"defs"{defs+=1;}
            if defs==0{
                if name.as_ref()==b"g"&&attr(&attrs,"transform").is_some(){nested_transform=true;}
                if [b"path".as_slice(),b"line",b"rect",b"polyline",b"polygon",b"text"].contains(&name.as_ref()){primitives=true;}
                if name.as_ref()==b"use"{
                    let text=attr(&attrs,"data-text")?.to_owned();let matrix=attr(&attrs,"transform")?.strip_prefix("matrix(")?.strip_suffix(')')?;let matrix:[f64;6]=numbers(matrix)?.try_into().ok()?;
                    if matrix[0]<=0.||matrix[1]!=0.||matrix[2]!=0.||matrix[3]>=0.{return None;}
                    glyphs.push(Glyph{start,end:reader.buffer_position()as usize,text,matrix});
                }
            }
        },
        Event::End(e)if e.local_name().as_ref()==b"defs"=>defs=defs.checked_sub(1)?,
        Event::DocType(_)|Event::PI(_)=>return None,
        Event::Eof=>break,_=>{}
    }}
    if nested_transform||!body_font.is_finite()||body_font<=0. {return None;}
    let first=glyphs.first()?;let baseline=first.matrix[5];let x=first.matrix[4];let mut prefix=String::new();let mut remove=vec![];let mut previous:Option<&Glyph>=None;
    for glyph in &glyphs{
        if (glyph.matrix[5]-baseline).abs()>0.1 || (glyph.matrix[0]-first.matrix[0]).abs()>0.1{break;}
        if previous.is_some_and(|p|p.text==glyph.text&&p.matrix==glyph.matrix){remove.push((glyph.start,glyph.end));continue;}
        if glyph.text.chars().all(|c|c.is_ascii_digit()) && prefix.len()<original.len(){prefix.push_str(&glyph.text);remove.push((glyph.start,glyph.end));previous=Some(glyph);continue;}
        if prefix==original && [".","．","、"].contains(&glyph.text.as_str()){remove.push((glyph.start,glyph.end));previous=Some(glyph);break;}
        return None;
    }
    if prefix!=original||!previous.is_some_and(|p|[".","．","、"].contains(&p.text.as_str())){return None;}
    // Include overprinted copies of the final punctuation, too.
    let last=previous?;for glyph in &glyphs{if glyph.start>last.start&&glyph.text==last.text&&glyph.matrix==last.matrix{remove.push((glyph.start,glyph.end));}}
    let score_glyphs = if score.is_some() || score_in_heading { leading_score_glyphs(&glyphs, last) } else { Vec::new() };
    let removed_score = !score_glyphs.is_empty();
    remove.extend(score_glyphs);
    let removed: std::collections::HashSet<_> = remove.iter().map(|(start, _)| *start).collect();
    let next=glyphs.iter().find(|g|g.start>last.start&&!removed.contains(&g.start))?;
    if (next.matrix[5]-baseline).abs()>body_font*0.3 || next.matrix[4]<=x{return None;}
    if next.text.chars().next().is_some_and(|c|c.is_ascii_digit()) && next.matrix[4]-last.matrix[4]<body_font*0.4{return None;}
    let scale=(175./width).min(220./height);let font=10.5*25.4/72./scale;
    let label=format!("{number}. {}",score.map_or(String::new(),|s|format!("（{s}分）")));
    let needed=width_pt.map(|w|w*25.4/72./scale).unwrap_or_else(||label.chars().map(|c|if c=='.'||c.is_whitespace(){0.25}else if c.is_ascii(){0.5}else{1.}).sum::<f64>()*font);
    let advance = needed + font * 0.2 - (next.matrix[4] - x);
    let line=glyphs.iter().filter(|g|g.matrix[5]<=baseline+body_font*0.3&&!removed.contains(&g.start)).collect::<Vec<_>>();
    let shift = if removed_score && !primitives {
        let left = line.iter().map(|glyph| glyph.matrix[4]).fold(next.matrix[4], f64::min);
        advance.max(-left.max(0.))
    } else {
        advance.max(0.)
    };
    let embedded=shift==0.||(!primitives&&line.iter().all(|g|g.matrix[4]+g.matrix[0]+shift<=width));
    let mut edits=remove.into_iter().map(|(s,e)|(s,e,String::new())).collect::<Vec<_>>();
    if embedded&&shift!=0.{for glyph in line{let old=&source[glyph.start..glyph.end];let mut matrix=glyph.matrix;matrix[4]+=shift;let new=format!("matrix({})",matrix.iter().map(ToString::to_string).collect::<Vec<_>>().join(","));let start=old.find("transform=")?;let quote=old.as_bytes()[start+10]as char;let end=old[start+11..].find(quote)?+start+11;let mut changed=old.to_owned();changed.replace_range(start+11..end,&new);edits.push((glyph.start,glyph.end,changed));}}
    edits.sort_by_key(|(s,_,_)|*s);let mut output=String::new();let mut position=0;
    for(start,end,value)in edits{if start<position{return None;}output.push_str(&source[position..start]);output.push_str(&value);position=end;}
    output.push_str(&source[position..]);
    if embedded{let position=output.rfind("</svg>")?;let label=label.replace('&',"&amp;").replace('<',"&lt;");output.insert_str(position,&format!("<text x=\"{x}\" y=\"{baseline}\" font-family=\"Times New Roman,Liberation Serif,Noto Serif SC\" font-size=\"{font}\" font-weight=\"bold\">{label}</text>"));}
    Some((output,embedded))
}

pub(super) fn prepare(root:&mut Node,original:&str,number:usize,score:Option<f64>,score_in_heading:bool,metrics:&impl crate::print_rules::PrintMetrics,assets:&mut dyn FnMut(&str)->Result<Vec<u8>,CoreError>)->Result<Option<bool>,CoreError>{
    if original.is_empty()||!original.chars().all(|c|c.is_ascii_digit()){return Ok(None);}
    fn first(root:&mut Node)->Option<&mut Node>{
        for child in &mut root.children{match child{Tree::Text(t)if t.trim().is_empty()=>{},Tree::Element(n)=>{if n.tag=="img"&&n.has_class("source-panel"){return Some(n);}if ["div","section","root"].contains(&n.tag.as_str()){return first(n);}return None;},_=>return None}}
        None
    }
    let Some(image)=first(root)else{return Ok(None)};let Some(source)=image.attr("src").filter(|s|s.ends_with(".svg"))else{return Ok(None)};
    let label=format!("{number}. {}",score.map_or(String::new(),|s|format!("（{s}分）")));let measured=metrics.text_width_pt(&label,crate::print_rules::FONT_PT);
    let bytes=assets(source)?;let Some((svg,embedded))=renumber(&bytes,original,number,score,measured,score_in_heading)else{return Ok(None)};
    image.set_attr("src",format!("data:image/svg+xml;base64,{}",STANDARD.encode(svg.as_bytes())));Ok(Some(embedded))
}

#[cfg(test)]mod tests{
    use super::*;
    fn svg()->String{r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 500 140" width="500" height="140" data-body-font-size="35"><defs><path id="a" d="M0 0L1 1"/></defs><use data-text="1" href="#a" transform="matrix(35,0,0,-35,0,35)"/><use data-text="0" href="#a" transform="matrix(35,0,0,-35,18,35)"/><use data-text="." href="#a" transform="matrix(35,0,0,-35,36,35)"/><use data-text="教" href="#a" transform="matrix(35,0,0,-35,54,35)"/><use data-text="(1)" href="#a" transform="matrix(35,0,0,-35,0,100)"/></svg>"##.into()}
    #[test]fn annotated_vector_labels_are_replaced_without_changing_body_paths_or_subquestion_numbers(){let source=svg();let(out,embedded)=renumber(source.as_bytes(),"10",2,None,None,false).unwrap();assert!(embedded);assert!(out.contains(">2. </text>"));assert!(!out.contains("data-text=\"0\""));assert!(out.contains("data-text=\"(1)\""));assert!(out.contains("<path id=\"a\" d=\"M0 0L1 1\"/>"));assert_eq!(source,svg());assert!(renumber(source.as_bytes(),"11",2,None,None,false).is_none());}
    #[test]fn panel_scores_expand_the_first_line_only_and_never_delete_body_digits(){let(out,embedded)=renumber(svg().as_bytes(),"10",100,Some(8.),None,false).unwrap();assert!(embedded);assert!(out.contains("100. （8分）"));assert!(out.contains("matrix(35,0,0,-35,0,100)"));}
    #[test]
    fn inline_source_marks_are_removed_when_the_section_states_the_score() {
        let source = svg().replace(r#"<use data-text="教""#, r##"<use data-text="（" href="#a" transform="matrix(35,0,0,-35,49,35)"/><use data-text="3" href="#a" transform="matrix(35,0,0,-35,60,35)"/><use data-text="分）" href="#a" transform="matrix(35,0,0,-35,78,35)"/><use data-text="教""##).replace("-35,54,35", "-35,115,35");
        let (out, embedded) = renumber(source.as_bytes(), "10", 2, None, None, true).unwrap();
        assert!(embedded && out.contains(">2. </text>"));
        assert!(out.contains(r#"data-text="教""#) && out.contains(r#"data-text="(1)""#));
        assert!(!out.contains('分') && !out.contains(r#"data-text="3""#));
    }
    #[test]fn decimal_prefixes_and_transformed_groups_are_not_rewritten(){let decimal=svg().replace("data-text=\"教\"","data-text=\"5\"").replace("-35,54,35","-35,44,35");assert!(renumber(decimal.as_bytes(),"10",2,None,None,false).is_none());let grouped=svg().replace("<use data-text=\"1\"","<g transform=\"translate(5 0)\"><use data-text=\"1\"").replace("</svg>","</g></svg>");assert!(renumber(grouped.as_bytes(),"10",2,None,None,false).is_none());}
    #[test]fn a_short_number_stays_inline_even_with_fraction_rules_elsewhere(){let source=svg().replace("500","1428").replace("</svg>","<path d=\"M100 100L130 100\"/></svg>");let(out,embedded)=renumber(source.as_bytes(),"10",3,None,Some(10.5),false).unwrap();assert!(embedded);assert!(out.contains(">3. </text>"));assert!(out.contains("<path d=\"M100 100L130 100\"/>"));assert!(out.contains("matrix(35,0,0,-35,54,35)"));}
}
