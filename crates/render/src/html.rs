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
.figure-batch {{ break-inside:auto; }}
.print-table.table-figures {{ margin-left:auto; margin-right:0; }} .table-figures figure {{ text-align:center; }} .figure-caption {{ text-align:center; font-size:9pt; }} figure:has(+ .figure-caption) {{ break-after:avoid; }}
.student {{ margin-bottom:5mm; }} .question {{ margin-bottom:3mm; }} .heading {{ break-after:avoid; }} .flow-short p {{ break-after:auto; orphans:1; widows:1; }} math {{ font-family:"Cambria Math",math; font-size:10.5pt; }}
.display-math {{ margin:2mm 0; }} figure {{ margin:1mm 0 2mm; text-align:right; break-inside:avoid; }} img {{ max-width:175mm; height:auto; }}
.variable {{ font-style:italic; }} .unit {{ font-style:normal; }} .page-break {{ break-before:page; }} .answer-space {{ break-inside:avoid; }}
.print-table {{ border-collapse:collapse; table-layout:fixed; margin:1mm 0 2mm; }} .print-table td,.print-table th {{ vertical-align:top; padding:1mm; }} .print-table th {{ background:#f1f4f2; }} .table-data td,.table-data th {{ border:.5pt solid #000; }} .table-options td,.table-calculations td {{ padding:0 2mm; }} .table-figures td,.table-layout td {{ padding:0; }} .print-table figure {{ margin:0; }} .print-table p:last-child {{ margin-bottom:0; }} .table-options tr,.table-calculations tr,.table-figures tr {{ break-inside:avoid; }}
.print-table figure.row-figure {{ display:flex; align-items:center; justify-content:center; margin:1mm 0 2mm; }} .print-table figure.row-figure:has(+ .figure-caption) {{ margin-bottom:1mm; }} .row-figure img {{ display:block; flex:none; }}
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
    for (index, question) in document.questions.iter().enumerate() {
        if question.figure_group_start {
            html.push_str("<div class=\"figure-batch\">");
        }
        if question.starts_new_page() {
            html.push_str("<div class=\"page-break\"></div>");
        }
        html.push_str(&format!("<section class=\"question{}{}{}\">",if question.kind==QuestionKind::Solution{""}else{" flow-short"},if question.compact_spacing{" compact-print"}else{""},if document.questions.get(index+1).is_some_and(|next|next.compact_spacing){" before-compact-print"}else{""}));
        blocks(&mut html, &question.numbered_body_blocks(index+1))?;
        if document.teacher {
            if let Some(answer) = question.answer.as_ref().filter(|answer| answer.reviewed) {
                html.push_str("<p class=\"heading\">参考答案</p>");
                blocks(&mut html, &answer.blocks)?;
            }
        } else if question.kind == QuestionKind::Solution && question.answer_lines > 0 {
            html.push_str(&format!(
                "<div class=\"answer-space\" style=\"height:{}mm\"></div>",
                f64::from(question.answer_lines) * 5.5
            ));
        }
        html.push_str("</section>");
        if question.figure_group_end {
            html.push_str("</div>");
        }
    }
    html.push_str(r#"<script>window.__MATH_BANK_PRINT_READY__=false;window.__MATH_BANK_PRINT_ERROR__=null;(async()=>{try{await Promise.all(Array.from(document.fonts,face=>face.load()));await document.fonts.ready;window.__MATH_BANK_PRINT_FONTS__=Array.from(document.fonts,face=>({family:face.family,status:face.status}));await Promise.all(Array.from(document.images,image=>image.decode()));await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));window.__MATH_BANK_PRINT_READY__=true;}catch(error){window.__MATH_BANK_PRINT_ERROR__=String(error);}})();</script></body></html>"#);
    Ok(html)
}

fn blocks(html: &mut String, content: &[Block]) -> Result<()> {
    blocks_in_figure_row(html,content,None)
}

fn blocks_in_figure_row(html:&mut String,content:&[Block],row_height:Option<f64>)->Result<()> {
    for block in content {
        match block {
            Block::Paragraph { content }|Block::Caption{content} => {
                html.push_str(if matches!(block,Block::Caption{..}){"<p class=\"figure-caption\">"}else{"<p>"});
                for inline in content {
                    match inline {
                        Inline::Text { text, style } => {
                            let (open, close) = match style {
                                TextStyle::Normal => ("<span>", "</span>"), TextStyle::Variable => ("<span class=\"variable\">", "</span>"), TextStyle::Unit => ("<span class=\"unit\">", "</span>"),
                                TextStyle::Subscript => ("<sub>", "</sub>"), TextStyle::Superscript => ("<sup>", "</sup>"),
                            };
                            html.push_str(open); html.push_str(&inline_text(text)); html.push_str(close);
                        }
                        Inline::Formula { value } => html.push_str(&value.to_mathml()?),
                        Inline::StyledText{text,formatting}=>{
                            let tag=match formatting.script{crate::TextScript::Normal=>"span",crate::TextScript::Subscript=>"sub",crate::TextScript::Superscript=>"sup"};
                            html.push_str(&format!("<{tag} style=\"font-weight:{};font-style:{};text-decoration:{};font-size:{}pt\">{}</{tag}>",if formatting.bold{"bold"}else{"normal"},if formatting.italic{"italic"}else{"normal"},if formatting.underline{"underline"}else{"none"},formatting.size_pt.unwrap_or(10.5),inline_text(text)));
                        },
                        Inline::Break=>html.push_str("<br>"),
                        Inline::Blank{width_mm}=>html.push_str(&format!("<span class=\"blank\" style=\"display:inline-block;width:{width_mm}mm;height:1em;border-bottom:.5pt solid #000;vertical-align:baseline\"></span>")),
                    }
                }
                html.push_str("</p>");
            }
            Block::Formula { value } => { html.push_str("<div class=\"display-math\">"); html.push_str(&value.to_mathml()?); html.push_str("</div>"); }
            Block::Figure { value } => {
                let row=row_height.map(|height|format!(" class=\"row-figure\" style=\"height:{height}mm\"")).unwrap_or_default();
                html.push_str(&format!("<figure{row}><img alt=\"{}\" src=\"data:image/png;base64,{}\" style=\"width:{}mm;height:{}mm\"></figure>", escape(&value.alt), STANDARD.encode(&value.png), value.width_mm, value.height_mm));
            },
            Block::PageBreak => html.push_str("<div class=\"page-break\"></div>"),
            Block::Table{value}=>{
                let role=match value.role{crate::TableRole::Data=>"data",crate::TableRole::Options=>"options",crate::TableRole::Calculations=>"calculations",crate::TableRole::Figures=>"figures",crate::TableRole::Layout=>"layout"};
                html.push_str(&format!("<table class=\"print-table table-{role}\" style=\"width:{}mm\"><colgroup>",value.columns_mm.iter().sum::<f64>()));
                for width in &value.columns_mm{html.push_str(&format!("<col style=\"width:{width}mm\">"));}html.push_str("</colgroup><tbody>");
                for row in &value.rows{
                    let row_height=value.figure_row_height_mm(row.iter().map(|cell|cell.content.as_slice()));
                    html.push_str("<tr>");for cell in row{let tag=if cell.header{"th"}else{"td"};html.push_str(&format!("<{tag} colspan=\"{}\" rowspan=\"{}\">",cell.column_span,cell.row_span));blocks_in_figure_row(html,&cell.content,row_height)?;html.push_str(&format!("</{tag}>"));}html.push_str("</tr>");
                }
                html.push_str("</tbody></table>");
            },
            Block::AnswerSpace{lines}=>{if *lines>0{html.push_str(&format!("<div class=\"answer-space\" style=\"height:{}mm\"></div>",f64::from(*lines)*5.5));}},
        }
    }
    Ok(())
}

fn escape(value: &str) -> String {
    quick_xml::escape::escape(value).into_owned()
}
fn inline_text(value:&str)->String{escape(value).replace('∥',"<span class=\"parallel-symbol\">∥</span>")}
