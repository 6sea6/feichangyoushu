use crate::{Block, ExportDocument, ExportFonts, Inline, QuestionKind, Result, TextStyle};
use base64::{Engine, engine::general_purpose::STANDARD};

pub fn print_html(document: &ExportDocument) -> Result<String> {
    print_html_with_fonts(document, &ExportFonts::default())
}

pub fn print_html_with_fonts(document: &ExportDocument, fonts: &ExportFonts) -> Result<String> {
    document.validate()?;
    fonts.validate()?;
    let mut html = format!(
        r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="generator-revision" content="{}"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'none'"><title>{}</title><style>
@page {{ size:A4; margin:16.5mm 17.5mm 15.5mm; }}
* {{ box-sizing:border-box; }} body {{ margin:0; width:175mm; color:#000; font-family:"Times New Roman","SimSun",serif; font-size:10.5pt; line-height:1.2; }}
h1 {{ font-size:16pt; text-align:center; margin:0 0 5mm; }} p {{ margin:0 0 2mm; orphans:2; widows:2; }}
.question > .heading + p:has(+ table) {{ break-after:avoid; }}
.question p:has(+figure),.question p:has(+.table-figures),.question p:has(+.table-layout),.question p:has(+.table-data-row) {{ break-after:avoid; }}
.figure-batch {{ break-inside:auto; }}
.print-table.table-figures {{ margin-left:auto; margin-right:0; }} .table-figures figure {{ text-align:center; }} .figure-caption {{ text-align:center; font-size:9pt; }} figure:has(+ .figure-caption) {{ break-after:avoid; }}
.student {{ margin-bottom:5mm; }} .question {{ margin-bottom:3mm; }} .heading {{ break-after:avoid; }} .flow-short p {{ break-after:auto; orphans:1; widows:1; }} math {{ font-family:"Cambria Math",math; font-size:10.5pt; }}
.flow-short>p:first-child {{ orphans:2; }}
.display-math {{ margin:2mm 0; }} figure {{ margin:1mm 0 2mm; text-align:right; break-inside:avoid; }} img {{ max-width:175mm; height:auto; }}
.variable {{ font-style:italic; }} .unit {{ font-style:normal; }} .page-break {{ break-before:page; }} .answer-space,.answer-tail {{ break-inside:avoid; }} .question>p:first-child {{ break-after:avoid; }}
.print-table {{ border-collapse:collapse; table-layout:fixed; margin:1mm 0 2mm; }} .print-table td,.print-table th {{ vertical-align:top; padding:1mm; }} .table-data td,.table-data th {{ background:#fff;color:#000; }} .table-caption {{ caption-side:bottom;text-align:center;font-size:9pt;line-height:1.2;padding:1mm 0 0;break-before:avoid;color:#000;background:#fff; }} .table-data thead {{ break-after:avoid; }} .table-data tr {{ break-inside:avoid; }} .table-data td,.table-data th {{ border:.5pt solid #000; }} .table-options td,.table-calculations td {{ padding:0 2mm; }} .table-figures>tbody>tr>td,.table-layout>tbody>tr>td,.table-data-row>tbody>tr>td {{ padding:0; }} .table-data-row {{ break-inside:avoid; }} .table-data-row .table-data {{ margin:0; }} .table-data:has(>caption)>tbody>tr:last-child {{ break-after:avoid; }} .print-table figure {{ margin:0; }} .print-table p:last-child {{ margin-bottom:0; }} .table-options tr,.table-calculations tr,.table-figures tr {{ break-inside:avoid; }}
.print-table figure.row-figure {{ display:flex; align-items:center; justify-content:center; margin:1mm 0 2mm; }} .print-table figure.row-figure:has(+ .figure-caption) {{ margin-bottom:1mm; }} .row-figure img {{ display:block; flex:none; }}
.table-short-flow {{ break-inside:avoid; }} .table-short-flow>tbody>tr>td,.table-question-stack>tbody>tr>td {{ padding:0; }} .table-question-stack {{ margin:0; }} .table-question-stack>tbody>tr+tr>td {{ padding-top:8pt; }} .compact-print .table-question-stack>tbody>tr+tr>td {{ padding-top:4pt; }}
/* Sequential atomic panels share one image band; do not stack table margins
   and figure leading on top of the band's explicit inter-panel spacing. */
.table-short-flow>tbody>tr>td:has(>.table-figures+.table-figures)>.table-figures {{ margin:0; }}
.table-short-flow>tbody>tr>td:has(>.table-figures+.table-figures)>.table-figures+.table-figures {{ margin-top:1mm; }}
.table-short-flow>tbody>tr>td:has(>.table-figures+.table-figures)>.table-figures>tbody>tr>td>figure.row-figure {{ margin-top:0; }}
.table-flow-grid {{ break-inside:avoid;margin:0; }} .table-flow-grid>tbody>tr>td {{ padding:0; }} .flow-box {{ margin:0;break-inside:avoid; }} .flow-box>p {{ margin:0;line-height:1.2;orphans:1;widows:1; }} .flow-box>.table-options {{ margin:0; }} .flow-box .table-options p {{ margin:0; }}
.question.flow-tail-join {{ margin-bottom:0; }}
.table-table-figure>tbody>tr>td {{ vertical-align:middle; }}
</style></head><body><h1>{}</h1>"#,
        escape(&document.generator_revision),
        escape(&document.title),
        escape(&document.title)
    );
    let mut font_css = String::new();
    let mut font_licenses = String::new();
    for face in fonts.faces() {
        if let Some(bytes) = &face.data {
            let mime = if bytes.starts_with(b"OTTO") {
                "font/otf"
            } else {
                "font/ttf"
            };
            font_css.push_str(&format!(
                "@font-face{{font-family:'{}';src:url(data:{mime};base64,{});font-weight:normal;font-style:normal;font-display:block;}}",
                face.family, STANDARD.encode(bytes),
            ));
            font_licenses.push_str(&format!(
                "\n{}\n{}\n",
                face.family,
                face.license.as_deref().unwrap()
            ));
        }
    }
    font_css.push_str(&format!(
        "body{{font-family:'{}','{}',serif;}}math{{font-family:'{}',math;}}",
        fonts.latin.family, fonts.chinese.family, fonts.math.family,
    ));
    font_css.push_str(&fonts.glyph_css());
    font_css.push_str(&format!(".answer-right>.answer-fence{{font-family:'{}',serif;font-size:10.5pt;font-weight:normal;font-style:normal;}}",fonts.latin.family));
    font_css.push_str(&format!(".parallel-symbol{{font-family:'{}',serif!important;font-style:normal!important;}}",fonts.chinese.family));
    html.push_str(&format!("<style>{font_css}</style>"));
    let tight=crate::page_fit::Spacing::new(true);
    html.push_str(&format!("<style>.question.before-compact-print{{margin-bottom:{}pt}}.compact-print p{{margin-bottom:{}pt}}.compact-print p:has(+.table-figures),.compact-print p:has(+figure){{margin-bottom:0}}.compact-print figure,.compact-print .print-table figure.row-figure{{margin:{}mm 0 {}mm}}.compact-print figure:has(+.figure-caption),.compact-print .print-table figure.row-figure:has(+.figure-caption){{margin-bottom:{}mm}}.compact-print .table-figures{{margin-top:0;margin-bottom:{}mm}}</style>",tight.leading_pt,tight.after_pt,tight.figure_before,tight.figure_after,tight.caption_gap,tight.figure_after));
    if !font_licenses.is_empty() {
        html.push_str(&format!(
            "<template id=\"font-licenses\">{}</template>",
            escape(&font_licenses)
        ));
    }
    if !document.teacher {
        html.push_str("<p class=\"student\">姓名：____________　班级：____________　日期：____________</p>");
    }
    for (index, end, body) in crate::short_flow::groups(document) {
        let question=&document.questions[index];
        if question.figure_group_start {
            html.push_str("<div class=\"figure-batch\">");
        }
        if question.starts_new_page() {
            html.push_str("<div class=\"page-break\"></div>");
        }
        html.push_str(&format!("<section class=\"question{}{}{}{}\">",if question.kind==QuestionKind::Solution{""}else{" flow-short"},if question.compact_spacing{" compact-print"}else{""},if document.questions.get(index+1).is_some_and(|next|next.compact_spacing){" before-compact-print"}else{""},if crate::short_flow::joins_after_flow(document,end){" flow-tail-join"}else{""}));
        blocks(&mut html, &body)?;
        if document.teacher {
            if let Some(answer) = question.answer.as_ref().filter(|answer| answer.reviewed) {
                html.push_str("<p class=\"heading\">参考答案</p>");
                blocks(&mut html, &answer.blocks)?;
            }
        }
        html.push_str("</section>");
        if document.questions[end-1].figure_group_end {
            html.push_str("</div>");
        }
    }
    html.push_str(r#"<script>window.__MATH_BANK_PRINT_READY__=false;window.__MATH_BANK_PRINT_ERROR__=null;(async()=>{try{await Promise.all(Array.from(document.fonts,face=>face.load()));await document.fonts.ready;window.__MATH_BANK_PRINT_FONTS__=Array.from(document.fonts,face=>({family:face.family,status:face.status}));await Promise.all(Array.from(document.images,image=>image.decode()));await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
// Decide from the natural inline footprint, then let paged layout anchor the
// field itself. Screen pixel offsets can drift when print reflows MathML.
// Keep the natural box for wrapping, baseline and paragraph height. Its visible
// copy uses the paragraph's right edge but retains the inline static position.
for(const slot of document.querySelectorAll('.answer-right')){
const p=slot.closest('p');if(!p)continue;const field=slot.getBoundingClientRect(),line=p.getBoundingClientRect(),preferred=2*parseFloat(getComputedStyle(p).fontSize);
const room=Math.max(0,line.right-field.right),aligned=room+0.02>=preferred;
if(aligned){
const printed=slot.cloneNode(true);printed.style.position='absolute';printed.style.right=`${preferred}px`;printed.style.visibility='visible';
p.style.position='relative';slot.style.visibility='hidden';slot.prepend(printed);
}
slot.dataset.answerPlacement=aligned?'right':'inline';
}window.__MATH_BANK_PRINT_READY__=true;}catch(error){window.__MATH_BANK_PRINT_ERROR__=String(error);}})();</script></body></html>"#);
    Ok(html)
}

fn blocks(html: &mut String, content: &[Block]) -> Result<()> {
    blocks_in_figure_row(html,content,None)
}

fn blocks_in_figure_row(html:&mut String,content:&[Block],row_height:Option<f64>)->Result<()> {
    let tail=content.len().checked_sub(2).filter(|_|matches!(content.last(),Some(Block::AnswerSpace{lines}) if *lines>0));
    for (index,block) in content.iter().enumerate() {
        if tail==Some(index){html.push_str("<div class=\"answer-tail\">");}
        match block {
            Block::FlowBox{content,height_mm,gap_before_mm}=>{
                let minimum=if content.is_empty(){format!("min-height:{}mm;",height_mm+gap_before_mm)}else{String::new()};
                html.push_str(&format!("<div class=\"flow-box\" style=\"{minimum}padding-top:{gap_before_mm}mm\">"));
                blocks(html,content)?;html.push_str("</div>");
            }
            Block::Paragraph { content }|Block::Caption{content} => {
                html.push_str(if matches!(block,Block::Caption{..}){"<p class=\"figure-caption\">"}else{"<p>"});
                inlines(html, content)?;
                html.push_str("</p>");
            }
            Block::Formula { value } => { html.push_str("<div class=\"display-math\">"); html.push_str(&value.to_mathml()?); html.push_str("</div>"); }
            Block::Figure { value } => {
                let row=row_height.map(|height|format!(" class=\"row-figure\" style=\"height:{height}mm\"")).unwrap_or_default();
                html.push_str(&format!("<figure{row}><img alt=\"{}\" src=\"data:image/png;base64,{}\" style=\"width:{}mm;height:{}mm\"></figure>", escape(&value.alt), STANDARD.encode(&value.png), value.width_mm, value.height_mm));
            },
            Block::PageBreak => html.push_str("<div class=\"page-break\"></div>"),
            Block::Table{value}=>{
                let role=match value.role{crate::TableRole::Data=>"data",crate::TableRole::DataRow=>"data-row",crate::TableRole::Options=>"options",crate::TableRole::Calculations=>"calculations",crate::TableRole::Figures=>"figures",crate::TableRole::Layout=>"layout",crate::TableRole::ShortFlow=>"short-flow",crate::TableRole::QuestionStack=>"question-stack",crate::TableRole::FlowGrid=>"flow-grid"};
                let paired=if value.table_figure_pair(){" table-table-figure"}else{""};
                html.push_str(&format!("<table class=\"print-table table-{role}{paired}\" style=\"width:{}mm\">",value.columns_mm.iter().sum::<f64>()));
                if let Some(content) = &value.caption {
                    html.push_str("<caption class=\"table-caption\">");
                    inlines(html, content)?;
                    html.push_str("</caption>");
                }
                html.push_str("<colgroup>");
                let headers=if value.role==crate::TableRole::Data{value.rows.iter().take_while(|row|row.iter().all(|cell|cell.header)).count()}else{0};
                for width in &value.columns_mm{html.push_str(&format!("<col style=\"width:{width}mm\">"));}html.push_str(if headers>0{"</colgroup><thead>"}else{"</colgroup><tbody>"});
                for (row_index,row) in value.rows.iter().enumerate(){
                    if headers>0&&row_index==headers{html.push_str("</thead><tbody>");}
                    let row_height=value.figure_row_height_mm(row.iter().map(|cell|cell.content.as_slice()));
                    html.push_str("<tr>");for cell in row{let tag=if cell.header{"th"}else{"td"};html.push_str(&format!("<{tag} colspan=\"{}\" rowspan=\"{}\">",cell.column_span,cell.row_span));blocks_in_figure_row(html,&cell.content,row_height)?;html.push_str(&format!("</{tag}>"));}html.push_str("</tr>");
                }
                html.push_str(if headers==value.rows.len(){"</thead></table>"}else{"</tbody></table>"});
            },
            Block::AnswerSpace{lines}=>{if *lines>0{html.push_str(&format!("<div class=\"answer-space\" style=\"height:{}mm\"></div>",f64::from(*lines)*5.5));}},
        }
    }
    if tail.is_some(){html.push_str("</div>");}
    Ok(())
}

fn escape(value: &str) -> String {
    quick_xml::escape::escape(value).into_owned()
}
fn inline_text(value:&str)->String{
    let mut html=String::new();for c in value.chars(){
        if c=='∥'{html.push_str("<span class=\"parallel-symbol\">∥</span>");}
        else if ('①'..='⑳').contains(&c){html.push_str(&format!("<span style=\"font-style:normal\">{c}</span>"));}
        else{html.push_str(&escape(&c.to_string()));}
    }html
}
fn punctuation(value:&crate::Math)->Option<&str>{
    match value{
        crate::Math::Row{children} if children.len()==1=>punctuation(&children[0]),
        crate::Math::Token{text,..} if text.chars().count()==1&&"()[]（）,.，。;；:：".contains(text.as_str())=>Some(text),
        _=>None,
    }
}
fn fill_marker(value:&Inline)->bool{matches!(value,Inline::Text{text,..}|Inline::StyledText{text,..} if text.trim_start().starts_with('▲')&&text.chars().count()<=4)}

fn inlines(html: &mut String, content: &[Inline]) -> Result<()> {
    for (index,inline) in content.iter().enumerate() {
        if matches!(inline,Inline::Blank{..})&&content.get(index+1).is_some_and(fill_marker){html.push_str("<span class=\"fill-token\" style=\"white-space:nowrap\">");}
        match inline {
            Inline::Text { text, style } => {
                let (open, close) = match style {
                    TextStyle::Normal => ("<span>", "</span>"), TextStyle::Variable => ("<span class=\"variable\">", "</span>"), TextStyle::Unit => ("<span class=\"unit\">", "</span>"),
                    TextStyle::Subscript => ("<sub>", "</sub>"), TextStyle::Superscript => ("<sup>", "</sup>"),
                };
                html.push_str(open); html.push_str(&inline_text(text)); html.push_str(close);
            }
            Inline::Formula { value } => if let Some(text)=punctuation(value){html.push_str(&escape(text))}else{html.push_str(&value.to_mathml()?)},
            Inline::StyledText{text,formatting}=>{
                let tag=match formatting.script{crate::TextScript::Normal=>"span",crate::TextScript::Subscript=>"sub",crate::TextScript::Superscript=>"sup"};
                html.push_str(&format!("<{tag} style=\"font-weight:{};font-style:{};text-decoration:{};font-size:{}pt\">{}</{tag}>",if formatting.bold{"bold"}else{"normal"},if formatting.italic{"italic"}else{"normal"},if formatting.underline{"underline"}else{"none"},formatting.size_pt.unwrap_or(10.5),inline_text(text)));
            },
            Inline::Break=>html.push_str("<br>"),
            Inline::Blank{width_mm}=>html.push_str(&format!("<span class=\"blank\" style=\"display:inline-block;width:{width_mm}mm;height:1em;border-bottom:.5pt solid #000;vertical-align:baseline\"></span>")),
            Inline::AnswerSlot{width_mm,parentheses,marker_width_mm,right_align,..}=>{
                if let Some(position)=right_align{html.push_str(&format!("<span class=\"answer-slot answer-right\" data-follow-text=\"{}\" style=\"display:inline-block;white-space:nowrap\">",u8::from(position.follows_text())));}
                else{html.push_str("<span class=\"answer-slot\" style=\"white-space:nowrap\">");}
                let fence=|html:&mut String,character:char|{if right_align.is_some(){html.push_str("<span class=\"answer-fence\">");}html.push(character);if right_align.is_some(){html.push_str("</span>");}};
                if let Some(fences)=parentheses{fence(html,fences.chars().next().unwrap());}
                html.push_str(&format!("<span style=\"position:relative;display:inline-block;width:{width_mm}mm;height:1em;vertical-align:baseline;text-align:center;{}\">{}</span>",if parentheses.is_none(){"border-bottom:.5pt solid #000;"}else{""},if *marker_width_mm>0.{"<span style=\"position:absolute;left:0;bottom:0;width:100%;text-align:center;line-height:1\">▲</span>"}else{""}));
                if let Some(fences)=parentheses{fence(html,fences.chars().last().unwrap());}html.push_str("</span>");
            }
        }
        if fill_marker(inline)&&index>0&&matches!(content[index-1],Inline::Blank{..}){html.push_str("</span>");}
    }
    Ok(())
}
