use crate::{Block, ExportDocument, ExportFonts, Inline, QuestionKind, Result, TextStyle};
use crate::layout_spec::{SECTION_AFTER_PT, SECTION_BEFORE_PT};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;

pub fn print_html(document: &ExportDocument) -> Result<String> {
    print_html_with_fonts(document, &ExportFonts::default())
}

pub fn print_html_with_fonts(document: &ExportDocument, fonts: &ExportFonts) -> Result<String> {
    print_html_with_vectors(document,fonts,&BTreeMap::new())
}

/// Vector assets are keyed by the existing PNG fallback hash, so the shared
/// layout model and editable Word output keep precisely the same geometry.
pub fn print_html_with_vectors(document:&ExportDocument,fonts:&ExportFonts,vectors:&BTreeMap<String,Vec<u8>>)->Result<String>{
    document.validate()?;
    fonts.validate()?;
    let spec = &document.layout_spec;
    let body_width_mm = spec.body_width_mm();
    let page_size_css = if (spec.page_width_mm - 210.0).abs() < 1e-6 && (spec.page_height_mm - 297.0).abs() < 1e-6 {
        "A4".to_owned()
    } else {
        format!("{}mm {}mm", spec.page_width_mm, spec.page_height_mm)
    };
    let page_margin_css = if (spec.margin_left_mm - spec.margin_right_mm).abs() < 1e-6 {
        format!("{}mm {}mm {}mm", spec.margin_top_mm, spec.margin_right_mm, spec.margin_bottom_mm)
    } else {
        format!("{}mm {}mm {}mm {}mm", spec.margin_top_mm, spec.margin_right_mm, spec.margin_bottom_mm, spec.margin_left_mm)
    };
    let mut html = format!(
        r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="generator-revision" content="{}"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; font-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'none'"><title>{}</title><style>
@page {{ size:{page_size_css}; margin:{page_margin_css}; }}
* {{ box-sizing:border-box; }} body {{ margin:0; width:{body_width_mm}mm; color:#000; font-family:"Times New Roman","SimSun",serif; font-size:{}pt; line-height:{}; }}
h1 {{ font-size:{}pt; text-align:center; margin:0 0 5mm; }} p {{ margin:0 0 2mm; orphans:2; widows:2; }}
.question > .heading + p:has(+ table) {{ break-after:avoid; }}
.question p:has(+figure),.question p:has(+.table-layout),.question p:has(+.table-data-row) {{ break-after:avoid; }}
.paper-section {{ font-size:inherit; margin:{SECTION_BEFORE_PT}pt 0 {SECTION_AFTER_PT}pt; break-after:avoid; }}
.figure-batch {{ break-inside:auto; }}
.question-body-keep,.question[data-keep-body] {{ break-inside:avoid; page-break-inside:avoid; }}
.figure-batch-same-page {{ break-inside:avoid; overflow:clip; }}
.question.trim-figure-tail>.table-figures:last-child,.question.trim-figure-tail>.table-figures:last-child .figure-caption {{ margin-bottom:0; }}
.print-table.table-figures {{ margin-left:auto; margin-right:0; }} .table-figures figure {{ text-align:center; }} .figure-caption {{ text-align:center; font-size:{}pt; }} figure:has(+ .figure-caption) {{ break-after:avoid; }}
.student {{ margin-bottom:5mm; }} .question {{ margin-bottom:3mm; }} .heading {{ break-after:avoid; }} .flow-short p {{ break-after:auto; orphans:1; widows:1; }} .question p.heading.keep-next,.question p.answer-key.keep-next,p.heading.keep-next,p.answer-key.keep-next {{ break-after:avoid; page-break-after:avoid; }} p.calc-step {{ margin-inline-start:2em; }} math {{ font-family:"Cambria Math","SimSun",math; font-size:{}pt; }}
mtable[columnalign="left"]>mtr>mtd,mtd[columnalign="left"] {{ text-align:-webkit-left; text-align:left; }} mtable[columnalign="right"]>mtr>mtd,mtd[columnalign="right"] {{ text-align:-webkit-right; text-align:right; }}
.question.flow-short>p:first-child {{ break-after:auto; orphans:2; }}
.question.picture-choice-panel {{ break-inside:avoid; }}
.question p:has(+.table-picture-options) {{ break-inside:avoid; break-after:avoid; }}
.question.flow-short>p>.fill-stop,.question.flow-short>.question-body-keep>p>.fill-stop {{ white-space:nowrap; }}
.question.flow-short>p>.fill-stop>.fill-stop-mark,.question.flow-short>.question-body-keep>p>.fill-stop>.fill-stop-mark {{ margin-inline-end:-.5mm; }}
/* Empty answer blanks sit on the baseline. A full em of empty inline-block
   height adds the font descent again when ordinary text uses single spacing. */
.question.tight-print-body p:not(.figure-caption) {{ line-height:{}; --answer-blank-height:0px; }}
.display-math {{ margin:2mm 0; text-align:center; }} figure {{ margin:1mm 0 2mm; text-align:right; break-inside:avoid; }} img {{ max-width:{body_width_mm}mm; height:auto; }}
.variable {{ font-style:italic; }} .unit {{ font-style:normal; }} .page-break {{ break-before:page; }} .answer-line {{ height:var(--working-line-height,{}mm); break-inside:avoid; }}"#,
        escape(&document.generator_revision),
        escape(&document.title),
        spec.body_font_pt,
        spec.normal_line_spacing,
        spec.title_font_pt,
        spec.caption_font_pt,
        spec.body_font_pt,
        spec.tight_line_spacing,
        spec.answer_line_height_mm,
    );
    html.push_str(&format!(
        r#"
/* Bind only a real following unit inside this question. A terminal lone
   paragraph must not propagate break-after:avoid into the next question. */
.question>p:first-child:has(+.table-options),.question>p:first-child:has(+.table-calculations),.question>p:first-child:has(+.display-math),.question.keep-short-intro>p:first-child,.question.keep-short-intro>.table-layout:first-child>tbody>tr:first-child>td:first-child>p:first-child {{ break-after:avoid; }}
.print-table {{ border-collapse:collapse; table-layout:fixed; margin:1mm 0 2mm; }} .print-table td,.print-table th {{ vertical-align:top; padding:1mm; }} .table-data>:is(thead,tbody,tfoot)>tr>:is(td,th) {{ background:#fff;color:#000;border:.5pt solid #000; }} .table-caption {{ caption-side:bottom;text-align:center;font-size:{}pt;line-height:{};padding:1mm 0 0;break-before:avoid;color:#000;background:#fff; }} .table-data>thead {{ break-after:avoid; }} .table-data>:is(thead,tbody,tfoot)>tr {{ break-inside:avoid; }} .table-options td {{ padding:0 2mm; }} .table-calculations td {{ padding:0; }} .table-figures>tbody>tr>td,.table-layout>tbody>tr>td,.table-data-row>tbody>tr>td {{ padding:0; }} .table-data-row {{ break-inside:avoid; }} .table-data-row .table-data {{ margin:0; }} .table-data:has(>caption)>tbody>tr:last-child {{ break-after:avoid; }} .print-table figure {{ margin:0; }} .print-table p:last-child {{ margin-bottom:0; }} .table-options tr,.table-calculations tr,.table-figures tr {{ break-inside:avoid; }}
.print-table figure.row-figure {{ display:flex; align-items:center; justify-content:center; margin:1mm 0 2mm; }} .print-table figure.row-figure:has(+ .figure-caption) {{ margin-bottom:1mm; }} .row-figure img {{ display:block; flex:none; }}
.table-short-flow {{ break-inside:avoid; }} .table-short-flow>tbody>tr>td,.table-question-stack>tbody>tr>td {{ padding:0; }} .table-question-stack {{ margin:0; }} .table-question-stack>tbody>tr+tr>td {{ padding-top:8pt; }} .compact-print .table-question-stack>tbody>tr+tr>td {{ padding-top:var(--tail-leading,6.4pt); }}
/* Sequential atomic panels share one image band; do not stack table margins
   and figure leading on top of the band's explicit inter-panel spacing. */
.table-short-flow>tbody>tr>td:has(>.table-figures+.table-figures)>.table-figures {{ margin:0; }}
.table-short-flow>tbody>tr>td:has(>.table-figures+.table-figures)>.table-figures+.table-figures {{ margin-top:1mm; }}
.table-short-flow>tbody>tr>td:has(>.table-figures+.table-figures)>.table-figures>tbody>tr>td>figure.row-figure {{ margin-top:0; }}
.table-flow-grid {{ break-inside:avoid;margin:0; }} .table-flow-grid>tbody>tr>td {{ padding:0; }} .flow-box {{ margin:0;break-inside:avoid; }} .flow-box>p {{ margin:0;line-height:{};orphans:1;widows:1; }} .flow-box>.table-options {{ margin:0; }} .flow-box .table-options p {{ margin:0; }}
.question.flow-tail-join {{ margin-bottom:0; }}
.table-layout>tbody>tr>td>.table-figures+.table-figures {{ margin-top:var(--tail-before,1mm); }}
.table-layout>tbody>tr>td>.table-figures:has(+.figure-caption) {{ margin-bottom:var(--tail-gap,1mm); }}
.table-table-figure>tbody>tr>td {{ vertical-align:middle; }}
.table-calculations>tbody>tr.calc-prompt-center>td {{ vertical-align:middle; }}
</style></head><body><h1>{}</h1>"#,
        spec.caption_font_pt,
        spec.normal_line_spacing,
        spec.normal_line_spacing,
        escape(&document.title)
    ));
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
        "body{{font-family:'{}','{}',serif;}}math{{font-family:'{}','{}',math;}}",
        fonts.latin.family, fonts.chinese.family, fonts.math.family, fonts.chinese.family,
    ));
    font_css.push_str(&format!(".answer-right>.answer-fence{{font-family:'{}',serif;font-size:{}pt;font-weight:normal;font-style:normal;}}",fonts.latin.family,spec.body_font_pt));
    html.push_str(&format!("<style>{font_css}</style>"));
    // Table containers do not earn another picture/paragraph gap. Their cells
    // already emit the shared model's leading and caption spacing; nested frame
    // margins otherwise accumulate while the planner only measures one panel.
    html.push_str("<style>.question{margin-bottom:8pt}.question p:has(+.table-figures),.question p:has(+figure),.question p:has(+.table-layout),.question p:has(+.table-data-row){margin-bottom:0}.print-table{margin-top:0;margin-bottom:0}.print-table figure.row-figure{margin-bottom:0}.print-table figure.row-figure:has(+.figure-caption){margin-bottom:1mm}.table-figures{margin-bottom:2mm}.table-figures>tbody>tr+tr>td{padding-top:2mm}.table-layout .table-figures,.table-flow-grid .table-figures{margin:0}.question.before-compact-print{margin-bottom:var(--tail-next-leading,6.4pt)}.compact-print p{margin-bottom:var(--tail-paragraph,1.6mm)}.compact-print p:has(+.table-figures),.compact-print p:has(+figure){margin-bottom:0}.compact-print figure{margin:var(--tail-before,.8mm) 0 var(--tail-after,1.6mm)}.compact-print .print-table figure.row-figure{margin:var(--tail-before,.8mm) 0 0}.compact-print figure:has(+.figure-caption),.compact-print .print-table figure.row-figure:has(+.figure-caption){margin-bottom:var(--tail-gap,.8mm)}.compact-print .table-figures{margin-top:0;margin-bottom:var(--tail-after,1.6mm)}.compact-print .table-figures>tbody>tr+tr>td{padding-top:var(--tail-after,1.6mm)}.compact-print .table-layout .table-figures,.compact-print .table-flow-grid .table-figures{margin:0}</style>");
    if !font_licenses.is_empty() {
        html.push_str(&format!(
            "<template id=\"font-licenses\">{}</template>",
            escape(&font_licenses)
        ));
    }
    if document.student_front() {
        html.push_str("<p class=\"student\">姓名：____________　班级：____________　日期：____________</p>");
    }
    for (index, end, body) in crate::short_flow::groups(document) {
        let question=&document.questions[index];
        if question.figure_group_start {
            html.push_str(if question.keep_figure_group{"<div class=\"figure-batch figure-batch-same-page\">"}else{"<div class=\"figure-batch\">"});
        }
        if question.starts_new_page() {
            html.push_str("<div class=\"page-break\"></div>");
        }
        if let Some(heading) = &question.section_heading {
            html.push_str(&format!("<h2 class=\"paper-section\">{}</h2>", escape(heading)));
        }
        let next = document.questions.get(end);
        html.push_str(&format!("<section class=\"question{}{}{}{}{}{}{}{}\">",if question.kind==QuestionKind::Solution{""}else{" flow-short"},if question.compact_spacing||question.spacing_reduction>0{" compact-print"}else{""},if next.is_some_and(|next|next.compact_spacing||next.spacing_reduction>0){" before-compact-print"}else{""},if crate::short_flow::joins_after_flow(document,end){" flow-tail-join"}else{""},if question.trim_figure_tail{" trim-figure-tail"}else{""},if question.keep_short_intro{" keep-short-intro"}else{""},if question.tight_line_spacing{" tight-print-body"}else{""},if crate::model::picture_choice_panel(&body){" picture-choice-panel"}else{""}));
        let max_red = spec.max_spacing_reduction_pct;
        let reduction=question.spacing_reduction.max(if question.compact_spacing{max_red}else{0});
        let next=next.map_or(0,|q|q.spacing_reduction.max(if q.compact_spacing{max_red}else{0}));
        let mut style = String::new();
        if reduction>0||next>0 {
            let k=1.-f64::from(reduction)/100.;let lead=8.*k;let next_lead=8.*(1.-f64::from(next)/100.);
            style=format!("--tail-leading:{lead}pt;--tail-next-leading:{next_lead}pt;--tail-paragraph:{}mm;--tail-before:{k}mm;--tail-gap:{k}mm;--tail-after:{}mm",2.*k,2.*k);
        }
        if question.extra_leading_pt > 0 {
            style.push_str(&format!(";padding-top:{}pt", question.extra_leading_pt));
        }
        if question.extra_working_line_percent > 0 {
            let height = question.working_line_height(spec.answer_line_height_mm);
            style.push_str(&format!(";--working-line-height:{height}mm"));
        }
        if !style.is_empty() {
            let at=html.rfind('>').unwrap(); html.insert_str(at,&format!(" style=\"{style}\""));
        }
        let (reading, working) = if question.keep_trailing_answer_space {
            (body.as_slice(), &[][..])
        } else {
            crate::model::split_working_tail(&body)
        };
        let segments = if question.allow_body_split && !question.keep_trailing_answer_space {
            crate::box_contract::semantic_body_segments(reading)
        } else {
            None
        };
        if let Some(segments) = segments {
            for seg in &segments {
                html.push_str("<div class=\"question-body-keep\">");
                blocks(&mut html, seg, vectors, spec.body_font_pt)?;
                html.push_str("</div>");
            }
        } else {
            let keep_unit = question.keep_question_body || question.keep_trailing_answer_space;
            let outside_body = !working.is_empty() || document.inline_teacher() && question.answer.as_ref().is_some_and(|a| a.reviewed);
            let wrap_body = keep_unit && outside_body;
            if keep_unit && !outside_body {
                let end = html.rfind('>').unwrap();
                html.insert_str(end, " data-keep-body");
            }
            if wrap_body {
                html.push_str("<div class=\"question-body-keep\">");
            }
            blocks(&mut html, reading,vectors,spec.body_font_pt)?;
            if wrap_body { html.push_str("</div>"); }
        }
        blocks(&mut html, working,vectors,spec.body_font_pt)?;
        if document.inline_teacher() {
            if let Some(answer) = question.answer.as_ref().filter(|answer| answer.reviewed) {
                let ans_red = answer.spacing_reduction.max(reduction);
                let (ans_cls, ans_style) = if ans_red > 0 {
                    let s = crate::page_fit::Spacing::reduced(ans_red, false);
                    let k = 1.0 - f64::from(ans_red.min(20)) / 100.0;
                    (
                        " inline-answer compact-print",
                        format!(" style=\"--tail-paragraph:{}mm;--tail-before:{}mm;--tail-gap:{}mm;--tail-after:{}mm;--ans-head-before:{}pt;--ans-head-after:{}pt\"", s.paragraph_mm, s.figure_before, s.caption_gap, s.figure_after, 8.0 * k, 2.25 * k),
                    )
                } else {
                    (" inline-answer", String::new())
                };
                html.push_str(&format!("<div class=\"{ans_cls}\"{ans_style}>"));
                if !matches!(answer.blocks.first(), Some(Block::AnswerHeading { .. })) {
                    html.push_str(&format!("<p class=\"heading keep-next\"><strong>{}</strong></p>",if answer.pending {math_bank_core::retrieval::NOTE} else {"【参考答案】"}));
                }
                blocks(&mut html, &answer.blocks,vectors,spec.body_font_pt)?;
                html.push_str("</div>");
            }
        }
        html.push_str("</section>");
        if document.questions[end-1].figure_group_end {
            html.push_str("</div>");
        }
    }
    if document.has_appendix() && !document.answer_appendix.is_empty() {
        let app_red = document.answer_appendix_spacing_reduction;
        let (app_cls, app_style) = if app_red > 0 {
            let s = crate::page_fit::Spacing::reduced(app_red, false);
            let k = 1.0 - f64::from(app_red.min(20)) / 100.0;
            (
                "page-break appendix-section compact-print",
                format!(" style=\"--tail-paragraph:{}mm;--tail-before:{}mm;--tail-gap:{}mm;--tail-after:{}mm;--ans-head-before:{}pt;--ans-head-after:{}pt\"", s.paragraph_mm, s.figure_before, s.caption_gap, s.figure_after, 8.0 * k, 2.25 * k),
            )
        } else {
            ("page-break appendix-section", String::new())
        };
        html.push_str(&format!("<section class=\"{app_cls}\"{app_style}><h2 class=\"paper-section\">参考答案</h2>"));
        blocks(&mut html,&document.answer_appendix,vectors,spec.body_font_pt)?;
        html.push_str("</section>");
    }
    let glyph_css = fonts.glyph_css(crate::fonts::contains_number_label(&html));
    html.push_str(&format!("<style>{glyph_css}</style>"));
    html.push_str(r#"<script>window.__MATH_BANK_PRINT_READY__=false;window.__MATH_BANK_PRINT_ERROR__=null;(async()=>{try{await Promise.all(Array.from(document.fonts,face=>face.load()));await document.fonts.ready;window.__MATH_BANK_PRINT_FONTS__=Array.from(document.fonts,face=>({family:face.family,status:face.status}));await Promise.all(Array.from(document.images,image=>image.decode()));await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
// Decide from the natural inline footprint, then let paged layout anchor the
// field itself. Screen pixel offsets can drift when print reflows MathML.
// Keep the natural box for wrapping, baseline and paragraph height. Its visible
// copy uses the paragraph's right edge but retains the inline static position.
const answerSlots=Array.from(document.querySelectorAll('.answer-right')),sharedColumns=new Map(),sharedInsets=new Map();
const slotAnchorRight=(slot,line)=>slot.dataset.columnWidthMm?Math.min(line.right,line.left+Number(slot.dataset.columnWidthMm)*96/25.4):line.right;
for(const slot of answerSlots){if(slot.dataset.sharedColumn!=='1')continue;let group=slot.closest('table.table-flow-grid,table.table-question-stack');if(!group&&slot.dataset.columnWidthMm){let el=slot.closest('.flow-box')??slot.closest('p');while(el&&el.nextElementSibling&&!el.nextElementSibling.matches('table.table-flow-grid')){el=el.nextElementSibling;}if(el&&el.nextElementSibling&&el.nextElementSibling.matches('table.table-flow-grid'))group=el.nextElementSibling;}if(!group)continue;if(!sharedColumns.has(group))sharedColumns.set(group,[]);sharedColumns.get(group).push(slot);}
for(const slots of sharedColumns.values()){
if(slots.length<2)continue;let inset=Infinity,valid=true;
for(const slot of slots){const p=slot.closest('p');if(!p){valid=false;break;}const anchor=slotAnchorRight(slot,p.getBoundingClientRect());const room=anchor-slot.getBoundingClientRect().right;if(room<-.02){valid=false;break;}inset=Math.min(inset,Math.max(0,room),Number(slot.dataset.sharedInsetMm)*96/25.4);}
if(valid&&Number.isFinite(inset))for(const slot of slots)sharedInsets.set(slot,inset);
}
for(const slot of answerSlots){
const p=slot.closest('p');if(!p)continue;const field=slot.getBoundingClientRect(),line=p.getBoundingClientRect(),anchor=slotAnchorRight(slot,line),extraRight=Math.max(0,line.right-anchor),preferred=2*parseFloat(getComputedStyle(p).fontSize);
const inset=sharedInsets.get(slot)??preferred,room=Math.max(0,anchor-field.right),aligned=sharedInsets.has(slot)||room+0.02>=preferred;
if(aligned){
const printed=slot.cloneNode(true);printed.style.position='absolute';printed.style.right=`${extraRight+inset}px`;printed.style.visibility='visible';
p.style.position='relative';slot.style.visibility='hidden';slot.prepend(printed);
}
slot.dataset.answerPlacement=aligned?'right':'inline';
}window.__MATH_BANK_PRINT_READY__=true;}catch(error){window.__MATH_BANK_PRINT_ERROR__=String(error);}})();</script></body></html>"#);
    Ok(html)
}

fn blocks(html: &mut String, content: &[Block],vectors:&BTreeMap<String,Vec<u8>>,body_font_pt:f64) -> Result<()> {
    blocks_in_figure_row(html,content,None,vectors,body_font_pt)
}

fn blocks_in_figure_row(html:&mut String,content:&[Block],row_height:Option<f64>,vectors:&BTreeMap<String,Vec<u8>>,body_font_pt:f64)->Result<()> {
    for block in content {
        match block {
            Block::FlowBox{content,height_mm,gap_before_mm}=>{
                let minimum=if content.is_empty(){format!("min-height:{}mm;",height_mm+gap_before_mm)}else{String::new()};
                html.push_str(&format!("<div class=\"flow-box\" style=\"{minimum}padding-top:{gap_before_mm}mm\">"));
                blocks(html,content,vectors,body_font_pt)?;html.push_str("</div>");
            }
            Block::AnswerHeading { content, keep_next } => {
                let cls = if *keep_next { "heading keep-next" } else { "heading" };
                let brk = if *keep_next { ";break-after:avoid;page-break-after:avoid" } else { "" };
                html.push_str(&format!("<p class=\"{cls}\" style=\"margin:var(--ans-head-before,8pt) 0 var(--ans-head-after,2.25pt){brk}\">"));
                inlines(html,content,body_font_pt)?;
                html.push_str("</p>");
            }
            Block::AnswerKey { content, keep_next } => {
                if *keep_next {
                    html.push_str("<p class=\"answer-key keep-next\" style=\"break-after:avoid;page-break-after:avoid\">");
                } else {
                    html.push_str("<p class=\"answer-key\">");
                }
                inlines(html, content, body_font_pt)?;
                html.push_str("</p>");
            }
            Block::CalcStep { content, indent_mm } => {
                if let Some(mm) = indent_mm {
                    html.push_str(&format!("<p class=\"calc-step\" style=\"margin-inline-start:{mm:.2}mm\">"));
                } else {
                    html.push_str("<p class=\"calc-step\">");
                }
                inlines(html, content, body_font_pt)?;
                html.push_str("</p>");
            }
            Block::Paragraph { content }|Block::Caption{content} => {
                html.push_str(if matches!(block,Block::Caption{..}){"<p class=\"figure-caption\">"}else if crate::solution_intro::section_heading(content){"<p class=\"heading\">"}else{"<p>"});
                inlines(html, content, body_font_pt)?;
                html.push_str("</p>");
            }
            Block::Formula { value } => { html.push_str("<div class=\"display-math\">"); html.push_str(&value.to_mathml()?); html.push_str("</div>"); }
            Block::Figure { value } => {
                let row=row_height.map(|height|format!(" class=\"row-figure\" style=\"height:{height}mm\"")).unwrap_or_default();
                let vector=if vectors.is_empty(){None}else{vectors.get(&value.png.sha256_hex())};
                let (mime,bytes)=vector.map_or(("image/png",value.png.as_slice()),|svg|("image/svg+xml",svg.as_slice()));
                html.push_str(&format!("<figure{row}><img alt=\"{}\" src=\"data:{mime};base64,{}\" style=\"width:{}mm;height:{}mm\"></figure>", escape(&value.alt), STANDARD.encode(bytes), value.width_mm, value.height_mm));
            },
            Block::PageBreak => html.push_str("<div class=\"page-break\"></div>"),
            Block::Table{value}=>{
                let role=match value.role{crate::TableRole::Data=>"data",crate::TableRole::DataRow=>"data-row",crate::TableRole::Options if value.is_picture_options()=>"figures table-picture-options",crate::TableRole::Options=>"options",crate::TableRole::Calculations=>"calculations",crate::TableRole::Figures=>"figures",crate::TableRole::Layout=>"layout",crate::TableRole::ShortFlow=>"short-flow",crate::TableRole::QuestionStack=>"question-stack",crate::TableRole::FlowGrid=>"flow-grid"};
                let paired=if value.table_figure_pair(){" table-table-figure"}else{""};
                html.push_str(&format!("<table class=\"print-table table-{role}{paired}\" style=\"width:{}mm\">",value.columns_mm.iter().sum::<f64>()));
                if let Some(content) = &value.caption {
                    html.push_str("<caption class=\"table-caption\">");
                    inlines(html, content, body_font_pt)?;
                    html.push_str("</caption>");
                }
                html.push_str("<colgroup>");
                let headers=if value.role==crate::TableRole::Data{value.rows.iter().take_while(|row|row.iter().all(|cell|cell.header)).count()}else{0};
                for width in &value.columns_mm{html.push_str(&format!("<col style=\"width:{width}mm\">"));}html.push_str(if headers>0{"</colgroup><thead>"}else{"</colgroup><tbody>"});
                for (row_index,row) in value.rows.iter().enumerate(){
                    if headers>0&&row_index==headers{html.push_str("</thead><tbody>");}
                    let row_height=value.figure_row_height_mm(row.iter().map(|cell|cell.content.as_slice()));
                    let tr_class = if crate::box_contract::is_centered_calculation_prompt_row(value, row) { " class=\"calc-prompt-center\"" } else { "" };
                    html.push_str(&format!("<tr{tr_class}>"));for cell in row{let tag=if cell.header{"th"}else{"td"};html.push_str(&format!("<{tag} colspan=\"{}\" rowspan=\"{}\">",cell.column_span,cell.row_span));blocks_in_figure_row(html,&cell.content,row_height,vectors,body_font_pt)?;html.push_str(&format!("</{tag}>"));}html.push_str("</tr>");
                }
                html.push_str(if headers==value.rows.len(){"</thead></table>"}else{"</tbody></table>"});
            },
            Block::AnswerSpace{lines}=>{if *lines>0{
                html.push_str("<div class=\"answer-space\">");
                for _ in 0..*lines{html.push_str("<div class=\"answer-line\"></div>");}
                html.push_str("</div>");
            }},
        }
    }
    Ok(())
}

fn escape(value: &str) -> String {
    quick_xml::escape::escape(value).into_owned()
}
fn inline_text(value:&str)->String{
    let mut html=String::new();for c in value.chars(){
        if let Some(glyph)=crate::relation_glyph(c){html.push_str(&format!("<span class=\"{}\">{glyph}</span>",crate::fonts::relation_class(glyph)));}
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

fn write_text_inline(html: &mut String, inline: &Inline, text: &str, body_font_pt: f64) {
    match inline {
        Inline::Text { style, .. } => {
            let (open, close) = match style {
                TextStyle::Normal => ("<span>", "</span>"),
                TextStyle::Variable => ("<span class=\"variable\">", "</span>"),
                TextStyle::Unit => ("<span class=\"unit\">", "</span>"),
                TextStyle::Subscript => ("<sub>", "</sub>"),
                TextStyle::Superscript => ("<sup>", "</sup>"),
            };
            let rendered = if matches!(style, TextStyle::Normal | TextStyle::Unit) {
                crate::box_contract::bind_plain_numeric_units(text)
            } else {
                std::borrow::Cow::Borrowed(text)
            };
            html.push_str(open);
            html.push_str(&inline_text(&rendered));
            html.push_str(close);
        }
        Inline::StyledText { formatting, .. } => {
            let tag = match formatting.script {
                crate::TextScript::Normal => "span",
                crate::TextScript::Subscript => "sub",
                crate::TextScript::Superscript => "sup",
            };
            let rendered = if !formatting.italic && formatting.script == crate::TextScript::Normal {
                crate::box_contract::bind_plain_numeric_units(text)
            } else {
                std::borrow::Cow::Borrowed(text)
            };
            html.push_str(&format!(
                "<{tag} style=\"font-weight:{};font-style:{};text-decoration:{};font-size:{}pt\">{}</{tag}>",
                if formatting.bold { "bold" } else { "normal" },
                if formatting.italic { "italic" } else { "normal" },
                if formatting.underline { "underline" } else { "none" },
                formatting.size_pt.unwrap_or(body_font_pt),
                inline_text(&rendered)
            ));
        }
        _ => {}
    }
}

fn inlines(html: &mut String, content: &[Inline], body_font_pt: f64) -> Result<()> {
    let fill_stop = matches!(content, [.., Inline::Blank { .. }, Inline::Text { text, .. } | Inline::StyledText { text, .. }] if text == ".");
    let mut index = 0;
    while index < content.len() {
        let inline = &content[index];
        if let Inline::Formula { value } = inline
            && punctuation(value).is_none()
            && let Some(bind_len) = crate::box_contract::numeric_unit_binding_len(content, index)
        {
            let next_inline = &content[index + 1];
            let next_text = match next_inline {
                Inline::Text { text, .. } | Inline::StyledText { text, .. } => text.as_str(),
                _ => "",
            };
            let prefix = crate::box_contract::replace_ascii_spaces_with_nbsp(
                &next_text[..bind_len],
                bind_len,
            );
            let tail = &next_text[bind_len..];
            html.push_str("<span class=\"math-unit\" style=\"white-space:nowrap\">");
            html.push_str(&value.to_mathml()?);
            write_text_inline(html, next_inline, &prefix, body_font_pt);
            html.push_str("</span>");
            if !tail.is_empty() {
                write_text_inline(html, next_inline, tail, body_font_pt);
            }
            index += 2;
            continue;
        }
        if let Inline::Formula { value } = inline
            && punctuation(value).is_none()
            && let Some(punct_len) = crate::box_contract::formula_trailing_punct_len(content, index)
        {
            let next_inline = &content[index + 1];
            let next_text = match next_inline {
                Inline::Text { text, .. } | Inline::StyledText { text, .. } => text.as_str(),
                _ => "",
            };
            let punct = &next_text[..punct_len];
            let tail = &next_text[punct_len..];
            html.push_str(&value.to_mathml_with_trailing_punct(punct)?);
            if !tail.is_empty() {
                write_text_inline(html, next_inline, tail, body_font_pt);
            }
            index += 2;
            continue;
        }
        if matches!(inline,Inline::Blank{..})&&content.get(index+1).is_some_and(fill_marker){html.push_str("<span class=\"fill-token\" style=\"white-space:nowrap\">");}
        if fill_stop && index + 2 == content.len() {
            html.push_str("<span class=\"fill-stop\">");
        }
        if fill_stop && index + 1 == content.len() {
            html.push_str("<span class=\"fill-stop-mark\">");
        }
        match inline {
            Inline::Text { text, .. } | Inline::StyledText { text, .. } => {
                write_text_inline(html, inline, text, body_font_pt);
            }
            Inline::Formula { value } => if let Some(text)=punctuation(value){html.push_str(&escape(text))}else{html.push_str(&value.to_mathml()?)},
            Inline::Break=>html.push_str("<br>"),
            Inline::Blank{width_mm}=>html.push_str(&format!("<span class=\"blank\" style=\"display:inline-block;width:{width_mm}mm;height:var(--answer-blank-height,1em);border-bottom:.5pt solid #000;vertical-align:baseline\"></span>")),
            Inline::AnswerSlot{width_mm,parentheses,marker_width_mm,right_align,..}=>{
                if let Some(position)=right_align{let col_attr=position.column_width_mm.map_or(String::new(),|w|format!(" data-column-width-mm=\"{w}\""));html.push_str(&format!("<span class=\"answer-slot answer-right\" data-follow-text=\"{}\"{}{col_attr} style=\"display:inline-block;white-space:nowrap\">",u8::from(position.follows_text()),if position.shared_column{format!(" data-shared-column=\"1\" data-shared-inset-mm=\"{}\"",position.inset_mm)}else{String::new()}));}
                else{html.push_str("<span class=\"answer-slot\" style=\"white-space:nowrap\">");}
                let fence=|html:&mut String,character:char|{if right_align.is_some(){html.push_str("<span class=\"answer-fence\">");}html.push(character);if right_align.is_some(){html.push_str("</span>");}};
                if let Some(fences)=parentheses{fence(html,fences.chars().next().unwrap());}
                html.push_str(&format!("<span style=\"position:relative;display:inline-block;width:{width_mm}mm;height:var(--answer-blank-height,1em);vertical-align:baseline;text-align:center;{}\">{}</span>",if parentheses.is_none(){"border-bottom:.5pt solid #000;"}else{""},if *marker_width_mm>0.{"<span style=\"position:absolute;left:0;bottom:0;width:100%;text-align:center;line-height:1\">▲</span>"}else{""}));
                if let Some(fences)=parentheses{fence(html,fences.chars().last().unwrap());}html.push_str("</span>");
            }
        }
        if fill_marker(inline)&&index>0&&matches!(content[index-1],Inline::Blank{..}){html.push_str("</span>");}
        if fill_stop && index + 1 == content.len() {
            html.push_str("</span></span>");
        }
        index += 1;
    }
    Ok(())
}
