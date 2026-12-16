use crate::{
    Block, ExportDocument, Inline, RenderError, Result, TextStyle,
    fonts::ExportFonts, xml::Xml,
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Cursor, Write},
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MATH: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

pub fn write_docx(document: &ExportDocument, path: &Path) -> Result<()> {
    write_docx_with_fonts(document, path, &ExportFonts::default())
}

pub fn write_docx_with_fonts(
    document: &ExportDocument,
    path: &Path,
    fonts: &ExportFonts,
) -> Result<()> {

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    stream_docx(document,fonts,temporary.as_file_mut())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub fn docx_bytes(document: &ExportDocument) -> Result<Vec<u8>> {
    docx_bytes_with_fonts(document, &ExportFonts::default())
}

pub fn docx_bytes_with_fonts(document: &ExportDocument, fonts: &ExportFonts) -> Result<Vec<u8>> {
    Ok(stream_docx(document,fonts,Cursor::new(Vec::new()))?.into_inner())
}
pub fn stream_docx<W:Write+std::io::Seek>(document:&ExportDocument,fonts:&ExportFonts,writer:W)->Result<W>{
    document.validate()?;
    fonts.validate()?;
    let spec = &document.layout_spec;
    let embedded = embedded_fonts(fonts)?;
    let mut xml = Xml::with_fonts(fonts)?;
    xml.content_width_mm = spec.body_width_mm();
    xml.body_font_pt = spec.body_font_pt;
    xml.caption_font_pt = spec.caption_font_pt;
    xml.title_font_pt = spec.title_font_pt;
    xml.answer_line_height_mm = spec.answer_line_height_mm;
    xml.max_spacing_reduction_pct = spec.max_spacing_reduction_pct;
    xml.start(
        "w:document",
        &[
            ("xmlns:w", WORD),
            ("xmlns:r", REL),
            ("xmlns:m", MATH),
            (
                "xmlns:wp",
                "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
            ),
            (
                "xmlns:a",
                "http://schemas.openxmlformats.org/drawingml/2006/main",
            ),
            (
                "xmlns:pic",
                "http://schemas.openxmlformats.org/drawingml/2006/picture",
            ),
        ],
    )?;
    xml.start("w:body", &[])?;
    paragraph(&mut xml, &document.title, Some("Title"))?;
    if document.student_front() {
        paragraph(
            &mut xml,
            "姓名：____________　班级：____________　日期：____________",
            None,
        )?;
    }
    let mut figures = Vec::new();
    let numbered_bodies=crate::short_flow::groups(document);
    let segmented_bodies: Vec<Option<Vec<Vec<Block>>>> = numbered_bodies
        .iter()
        .map(|(index, _, body)| {
            let q = &document.questions[*index];
            if q.allow_body_split && !q.keep_trailing_answer_space {
                crate::box_contract::semantic_body_segments(crate::model::split_working_tail(body).0)
            } else {
                None
            }
        })
        .collect();
    let mut previous_table=false;
    let mut keep_group=false;
    let mut wrapped_group=false;
    for ((index, end, body), segments) in numbered_bodies.iter().zip(&segmented_bodies) {
        let question=&document.questions[*index];
        if question.figure_group_start{keep_group=question.keep_figure_group;}
        xml.leading_gap_mm=crate::short_flow::joins_after_flow(document,*index).then_some(0.);
        xml.compact_spacing=question.compact_spacing||question.spacing_reduction>0;
        xml.spacing_reduction=question.spacing_reduction.max(if question.compact_spacing{spec.max_spacing_reduction_pct}else{0});
        if question.extra_leading_pt > 0 {
            xml.leading_gap_mm = Some((crate::page_fit::Spacing::reduced(xml.spacing_reduction, true).leading_pt
                + f64::from(question.extra_leading_pt)) * 25.4 / 72.);
        }
        xml.answer_line_height_mm = question.working_line_height(spec.answer_line_height_mm);
        xml.tight_line_spacing=question.tight_line_spacing;
        xml.keep_short_intro=question.keep_short_intro;
        if question.starts_new_page() {
            blocks(&mut xml, &[Block::PageBreak], &mut figures)?;
            previous_table=false;
        }
        if let Some(heading) = &question.section_heading {
            // The heading's after-spacing supplies the entire gap to the first item.
            if previous_table { table_separator(&mut xml)?; }
            xml.leading_gap_mm = Some(0.);
            paragraph(&mut xml, heading, Some("PaperSection"))?;
            previous_table = false;
        }
        let (reading, working) = if question.keep_trailing_answer_space {
            (body.as_slice(), &[][..])
        } else {
            crate::model::split_working_tail(body)
        };
        if let Some(segments) = segments.as_ref().filter(|_| !keep_group && !wrapped_group) {
            if previous_table {
                table_separator(&mut xml)?;
            }
            start_question_table(&mut xml)?;
            let saved_figure_after = xml.figure_after_mm;
            if question.trim_figure_tail {
                xml.figure_after_mm = Some(0.);
            }
            for (seg_idx, seg) in segments.iter().enumerate() {
                start_cant_split_row(&mut xml)?;
                xml.atomic_cell = true;
                xml.keep_with_next = false;
                xml.keep_body_lines = false;
                xml.end_figure_group = false;
                blocks_with_leading(&mut xml, seg, &mut figures, seg_idx == 0, None, false)?;
                if crate::box_contract::ends_in_docx_table(seg) {
                    table_separator(&mut xml)?;
                }
                xml.end("w:tc")?;
                xml.end("w:tr")?;
            }
            xml.end("w:tbl")?;
            xml.figure_after_mm = saved_figure_after;
            xml.atomic_cell = false;
            xml.keep_with_next = false;
            xml.keep_body_lines = false;
            xml.end_figure_group = false;
            previous_table = true;
        } else {
        let keep_unit = question.keep_question_body || question.keep_trailing_answer_space;
        let group_start = question.figure_group_start && keep_group && keep_unit;
        let plain = !crate::box_contract::needs_question_row(reading);
        let local_row = keep_unit && !keep_group && !plain;
        let start_row = group_start || local_row;
        // Separate independent tables from any following question (not only another
        // table): in Word/WPS, a keepNext on the first paragraph of a table's last
        // row can otherwise glue the entire table to the next question's paragraph.
        if previous_table && (!wrapped_group || start_row || reading.first().is_some_and(crate::box_contract::emits_docx_table)){table_separator(&mut xml)?;}
        if start_row {
            start_question_row(&mut xml)?;
            wrapped_group |= group_start;
        }
        let end_group = document.questions[end-1].figure_group_end;
        let keep_plain = keep_unit && plain && !keep_group;
        xml.atomic_cell = local_row || wrapped_group;
        xml.keep_with_next = keep_plain || keep_group && !wrapped_group;
        xml.keep_body_lines = keep_plain;
        xml.end_figure_group = keep_plain || end_group;
        let saved_figure_after=xml.figure_after_mm;
        if question.trim_figure_tail{xml.figure_after_mm=Some(0.);}
        let saved_right_fig_leading = xml.right_figure_leading_mm;
        xml.right_figure_leading_mm = crate::box_contract::layout_right_figure_needs_question_leading_at(document, *index)
            .then(|| {
                xml.leading_gap_mm.unwrap_or_else(|| {
                    crate::page_fit::Spacing::reduced(xml.spacing_reduction, true).leading_pt
                        * 25.4
                        / 72.
                })
            });
        blocks_with_leading(&mut xml, reading, &mut figures, true,None,false)?;
        xml.right_figure_leading_mm = saved_right_fig_leading;
        xml.figure_after_mm=saved_figure_after;
        xml.atomic_cell = false;
        xml.keep_with_next = false;
        xml.keep_body_lines = false;
        xml.end_figure_group = false;
        previous_table=crate::box_contract::ends_in_docx_table(reading);
        if local_row || wrapped_group && end_group {
            if previous_table { table_separator(&mut xml)?; }
            xml.end("w:tc")?;
            xml.end("w:tr")?;
            xml.end("w:tbl")?;
            previous_table = true;
            wrapped_group = false;
        }
        }
        if !working.is_empty() {
            if previous_table { table_separator(&mut xml)?; }
            blocks(&mut xml, working, &mut figures)?;
            previous_table = false;
        }
        if document.questions[end-1].figure_group_end{keep_group=false;}
        if document.inline_teacher() {
            if let Some(answer) = question.answer.as_ref().filter(|answer| answer.reviewed) {
                if previous_table { table_separator(&mut xml)?; }
                let saved_red = xml.spacing_reduction;
                let saved_compact = xml.compact_spacing;
                let saved_tight = xml.tight_line_spacing;
                let saved_lead = xml.leading_gap_mm;
                let ans_red = answer.spacing_reduction.max(xml.spacing_reduction);
                xml.spacing_reduction = ans_red;
                xml.compact_spacing = ans_red > 0;
                xml.tight_line_spacing = false;
                xml.leading_gap_mm = None;
                if !matches!(answer.blocks.first(), Some(Block::AnswerHeading { .. })) {
                    paragraph(&mut xml, if answer.pending {math_bank_core::retrieval::NOTE} else {"【参考答案】"}, Some("QuestionHeading"))?;
                }
                blocks(&mut xml, &answer.blocks, &mut figures)?;
                xml.spacing_reduction = saved_red;
                xml.compact_spacing = saved_compact;
                xml.tight_line_spacing = saved_tight;
                xml.leading_gap_mm = saved_lead;
                previous_table=crate::box_contract::ends_in_docx_table(&answer.blocks);
            }
        }
    }
    if document.has_appendix() && !document.answer_appendix.is_empty() {
        xml.spacing_reduction = document.answer_appendix_spacing_reduction;
        xml.compact_spacing = document.answer_appendix_spacing_reduction > 0;
        xml.tight_line_spacing = false;
        xml.leading_gap_mm = None;
        xml.keep_short_intro = false;
        xml.figure_after_mm = None;
        paragraph_with_page_break(&mut xml, "参考答案", Some("PaperSection"), true)?;
        blocks(&mut xml,&document.answer_appendix,&mut figures)?;
        previous_table=crate::box_contract::ends_in_docx_table(&document.answer_appendix);
    }
    if previous_table {
            // Word requires a final paragraph after a table. An implicit Normal
            // paragraph can move the last image row or create an empty page.
            empty_picture_spacer(&mut xml,false)?;
    }
    xml.start("w:sectPr", &[])?;
    xml.empty(
        "w:footerReference",
        &[("w:type", "default"), ("r:id", "rIdFooter")],
    )?;
    xml.empty(
        "w:pgSz",
        &[("w:w", &mm_twips(spec.page_width_mm)), ("w:h", &mm_twips(spec.page_height_mm))],
    )?;
    xml.empty(
        "w:pgMar",
        &[
            ("w:top", &mm_twips(spec.margin_top_mm)),
            ("w:right", &mm_twips(spec.margin_right_mm)),
            ("w:bottom", &mm_twips(spec.margin_bottom_mm)),
            ("w:left", &mm_twips(spec.margin_left_mm)),
            ("w:header", "0"),
            ("w:footer", &mm_twips(spec.footer_margin_mm)),
            ("w:gutter", "0"),
        ],
    )?;
    xml.end("w:sectPr")?;
    xml.end("w:body")?;
    xml.end("w:document")?;
    let mut archive = ZipWriter::new(writer);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in [
        ("[Content_Types].xml", content_types(!embedded.is_empty())?),
        ("_rels/.rels", root_relationships()?),
        ("word/document.xml", xml.finish()),
        (
            "word/_rels/document.xml.rels",
            document_relationships(figures.len())?,
        ),
        ("word/styles.xml", styles(fonts, spec)?),
        ("word/settings.xml", settings(fonts, !embedded.is_empty())?),
        ("word/footer1.xml", footer(fonts, spec)?),
        ("word/fontTable.xml", font_table(fonts, &embedded)?),
        ("docProps/core.xml", core_properties(document)?),
    ] {
        archive.start_file(name, options)?;
        archive.write_all(&bytes)?;
    }
    if !embedded.is_empty() {
        archive.start_file("word/_rels/fontTable.xml.rels", options)?;
        archive.write_all(&font_relationships(&embedded)?)?;
        for font in &embedded {
            write_precompressed_odttf(&mut archive, font, options)?;
            archive.start_file(
                format!("word/font-licenses/font{}.txt", font.index),
                options,
            )?;
            archive.write_all(font.license.as_bytes())?;
        }
    }
    let mut flattened_cache: HashMap<[u8; 32], Vec<u8>> = HashMap::new();
    for (index, figure) in figures.into_iter().enumerate() {
        archive.start_file(format!("word/media/image{}.png", index + 1), stored)?;
        let raw = figure.png.as_slice();
        let hash = *figure.png.sha256();
        if let Some(cached) = flattened_cache.get(&hash) {
            archive.write_all(cached)?;
        } else if let Some(flattened) = flatten_docx_png_on_white(raw)? {
            archive.write_all(&flattened)?;
            flattened_cache.insert(hash, flattened);
        } else {
            archive.write_all(raw)?;
        }
    }
    Ok(archive.finish()?)
}

/// Composite any transparent PNG (RGBA, GrayscaleAlpha, or tRNS) onto opaque white RGB
/// before embedding into DOCX media, preventing WPS PDF export from splitting transparent
/// black pixels into dark-halo JPEG + SMask pairs. Already-opaque PNGs pass through unchanged.
fn flatten_docx_png_on_white(raw: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut probe = png::Decoder::new(std::io::Cursor::new(raw));
    probe.set_limits(png::Limits { bytes: 128 * 1024 * 1024 });
    let Ok(reader) = probe.read_info() else {
        return Ok(None);
    };
    let info = reader.info();
    let has_alpha = matches!(
        info.color_type,
        png::ColorType::Rgba | png::ColorType::GrayscaleAlpha
    ) || info.trns.is_some();
    if !has_alpha {
        return Ok(None);
    }
    let width = info.width;
    let height = info.height;
    let pixel_dims = info.pixel_dims;
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || u64::from(width) * u64::from(height) > 32_000_000
    {
        return Ok(None);
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(raw));
    decoder.set_limits(png::Limits { bytes: 128 * 1024 * 1024 });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|error| RenderError::Invalid(error.to_string()))?;
    let buf_len = reader
        .output_buffer_size()
        .ok_or_else(|| RenderError::Invalid("PNG 缓冲区大小溢出".into()))?;
    let mut buf = vec![0u8; buf_len];
    let out_info = reader
        .next_frame(&mut buf)
        .map_err(|error| RenderError::Invalid(error.to_string()))?;
    let bytes = &buf[..out_info.buffer_size()];
    let blend = |c: u8, a: u8| -> u8 {
        ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a)) + 127) / 255) as u8
    };
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    match out_info.color_type {
        png::ColorType::Rgba => {
            for px in bytes.chunks_exact(4) {
                rgb.push(blend(px[0], px[3]));
                rgb.push(blend(px[1], px[3]));
                rgb.push(blend(px[2], px[3]));
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in bytes.chunks_exact(2) {
                let v = blend(px[0], px[1]);
                rgb.push(v);
                rgb.push(v);
                rgb.push(v);
            }
        }
        png::ColorType::Rgb => rgb.extend_from_slice(bytes),
        png::ColorType::Grayscale => {
            for &g in bytes {
                rgb.push(g);
                rgb.push(g);
                rgb.push(g);
            }
        }
        png::ColorType::Indexed => return Ok(None),
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        if let Some(dims) = pixel_dims {
            encoder.set_pixel_dims(Some(dims));
        }
        let mut writer = encoder
            .write_header()
            .map_err(|error| RenderError::Invalid(error.to_string()))?;
        writer
            .write_image_data(&rgb)
            .map_err(|error| RenderError::Invalid(error.to_string()))?;
    }
    Ok(Some(out))
}

fn blocks<'a>(
    xml: &mut Xml,
    content: &'a [Block],
    figures: &mut Vec<&'a crate::Figure>,
) -> Result<()> {
    blocks_with_leading(xml, content, figures, false,None,false)
}

fn start_question_table(xml: &mut Xml) -> Result<()> {
    let width = mm_twips(xml.content_width_mm);
    xml.start("w:tbl", &[])?;
    xml.start("w:tblPr", &[])?;
    xml.empty("w:tblW", &[("w:w", &width), ("w:type", "dxa")])?;
    xml.empty("w:tblLayout", &[("w:type", "fixed")])?;
    xml.start("w:tblCellMar", &[])?;
    for edge in ["w:top", "w:left", "w:bottom", "w:right"] {
        xml.empty(edge, &[("w:w", "0"), ("w:type", "dxa")])?;
    }
    xml.end("w:tblCellMar")?;
    xml.end("w:tblPr")?;
    xml.start("w:tblGrid", &[])?;
    xml.empty("w:gridCol", &[("w:w", &width)])?;
    xml.end("w:tblGrid")?;
    Ok(())
}

fn start_cant_split_row(xml: &mut Xml) -> Result<()> {
    let width = mm_twips(xml.content_width_mm);
    xml.start("w:tr", &[])?;
    xml.start("w:trPr", &[])?;
    xml.empty("w:cantSplit", &[])?;
    xml.end("w:trPr")?;
    xml.start("w:tc", &[])?;
    xml.start("w:tcPr", &[])?;
    xml.empty("w:tcW", &[("w:w", &width), ("w:type", "dxa")])?;
    xml.end("w:tcPr")?;
    Ok(())
}

/// A single full-width, zero-inset Word row binds heterogeneous blocks (including
/// nested tables). Paragraph-only questions retain their natural document flow.
fn start_question_row(xml: &mut Xml) -> Result<()> {
    start_question_table(xml)?;
    start_cant_split_row(xml)
}
fn blocks_with_leading<'a>(
    xml: &mut Xml,
    content: &'a [Block],
    figures: &mut Vec<&'a crate::Figure>,
    keep_leading: bool,
    row_height:Option<f64>,
    keep_tail:bool,
) -> Result<()> {
    let inherited_keep = xml.keep_with_next;
    let inherited_flow=xml.flow_geometry;
    let ending = xml.end_figure_group;
    xml.end_figure_group = false;
    let picture_choice_panel = crate::model::picture_choice_panel(content);
    for (index, block) in content.iter().enumerate() {
        if index>0&&let Some((height,_))=inherited_flow{xml.flow_geometry=Some((height,0.));}
        if crate::box_contract::needs_docx_table_separator(&content[..index], block) {
            // A full-size working line must not double as Word's required
            // paragraph after a table: WPS can keep that line with the row.
            table_separator(xml)?;
        }
        xml.keep_with_next = inherited_keep && !(ending && index + 1 == content.len());
        let tail=keep_tail && index+1==content.len();
        // Ordinary text options are emitted as flowing paragraphs, not a
        // nested Word table. Inside a side-layout cell, chaining a multi-line
        // stem to all those options can push an otherwise fitting row away.
        // Real option/calculation tables retain their structural protection.
        let opening_keep = keep_leading
            && index == 0
            && crate::box_contract::opening_prompt_keeps_with_next(
                content.get(index + 1),
                xml.keep_short_intro,
                xml.table_depth,
            );
        let section_keep=matches!(block,Block::Paragraph{content} if crate::solution_intro::section_heading(content))
            && matches!(content.get(index+1),Some(Block::Paragraph{..}|Block::Formula{..}|Block::Table{..}));
        let picture_choice_intro = matches!(block, Block::Paragraph { .. })
            && (picture_choice_panel || matches!(content.get(index+1), Some(Block::Table { value }) if value.is_picture_options()));
        let answer_heading = matches!(block, Block::AnswerHeading { .. });
        let calc_step = matches!(block, Block::CalcStep { .. });
        let block_keep_next = match block {
            Block::AnswerHeading { keep_next, .. } | Block::AnswerKey { keep_next, .. } => *keep_next,
            _ => false,
        };
        let keep_next = block_keep_next || xml.keep_with_next || tail || section_keep
            || opening_keep || picture_choice_intro
            // A free picture row is atomic on its own. Linking the preceding
            // subtask to the whole row pushes otherwise fitting text away.
            || crate::box_contract::precedes_atomic_band(content.get(index+1));
        let before_figure = crate::box_contract::precedes_figure_band(content.get(index+1));
        match block {
            Block::FlowBox{content,height_mm,gap_before_mm}=>{
                if content.is_empty(){
                    xml.start("w:p",&[])?;xml.start("w:pPr",&[])?;
                    if (xml.keep_with_next||tail)&&!xml.atomic_cell{xml.empty("w:keepNext",&[])?;}
                    xml.empty("w:spacing",&[("w:before","0"),("w:after","0"),("w:line",&mm_twips(height_mm+gap_before_mm)),("w:lineRule","exact")])?;
                    xml.start("w:rPr",&[])?;xml.empty("w:sz",&[("w:val","2")])?;xml.end("w:rPr")?;
                    xml.end("w:pPr")?;xml.end("w:p")?;continue;
                }
                let previous=xml.flow_geometry;
                xml.flow_geometry=Some((*height_mm,*gap_before_mm));
                blocks_with_leading(xml,content,figures,false,None,tail)?;
                xml.flow_geometry=previous;
            }
            Block::Paragraph { content }
            | Block::CalcStep { content, .. }
            | Block::AnswerHeading { content, .. }
            | Block::AnswerKey { content, .. }
            | Block::Caption { content } => {
                xml.start("w:p", &[])?;
                let leading=keep_leading&&index==0;
                let tight=xml.tight_line_spacing&&matches!(block,Block::Paragraph{..})&&xml.flow_geometry.is_none()&&!xml.data_cell;
                let right_answer=content.last().and_then(|i|if let Inline::AnswerSlot{right_align,..}=i{right_align.filter(|p|!p.follows_text())}else{None});
                let emit_keep_next = keep_next && !xml.atomic_cell;
                let emit_keep_lines = (xml.keep_body_lines || picture_choice_intro) && !xml.atomic_cell;
                if emit_keep_lines || tight || calc_step || answer_heading || right_answer.is_some() || xml.flow_geometry.is_some() || emit_keep_next || matches!(block, Block::Caption { .. }) || leading || before_figure || xml.compact_spacing || xml.data_cell {
                    xml.start("w:pPr", &[])?;
                    if tight { xml.empty("w:pStyle", &[("w:val", "TightPrintBody")])?; }
                    if let Block::CalcStep { indent_mm, .. } = block {
                        let indent_twips = match indent_mm {
                            Some(mm) => mm_twips(*mm),
                            None => format!("{:.0}", (40.0 * xml.body_font_pt).round()),
                        };
                        xml.empty("w:ind", &[("w:left", &indent_twips)])?;
                    }
                    if let Some(position)=right_answer{
                        let anchor_width = position.column_width_mm.unwrap_or(xml.content_width_mm);
                        xml.start("w:tabs",&[])?;
                        xml.empty("w:tab",&[("w:val","right"),("w:pos",&mm_twips((anchor_width-position.inset_mm).max(0.)))])?;
                        xml.end("w:tabs")?;
                    }
                    if emit_keep_next {
                        xml.empty("w:keepNext", &[])?;
                    }
                    if emit_keep_lines { xml.empty("w:keepLines", &[])?; }
                    if leading{xml.empty("w:widowControl",&[])?;}
                    if answer_heading {
                        let k = 1.0 - f64::from(xml.spacing_reduction.min(20)) / 100.0;
                        let before = format!("{:.0}", (160.0 * k).round());
                        let after = format!("{:.0}", (45.0 * k).round());
                        xml.empty("w:spacing",&[("w:before",&before),("w:after",&after)])?;
                    } else if let Some((_,gap))=xml.flow_geometry {
                        // The box stores total measured height, not per-line leading.
                        xml.empty("w:spacing",&[("w:before",&mm_twips(gap)),("w:after","0"),("w:line","288"),("w:lineRule","auto")])?;
                    } else if xml.data_cell {
                        xml.empty("w:spacing",&[("w:before","0"),("w:after","0"),("w:line","240"),("w:lineRule","auto")])?;
                    } else if leading||before_figure||matches!(block,Block::Caption{..})||xml.compact_spacing {
                        let spacing=crate::page_fit::Spacing::reduced(xml.spacing_reduction,false);
                        xml.empty("w:spacing",&[("w:before",&mm_twips(if leading{xml.leading_gap_mm.unwrap_or(spacing.leading_pt*25.4/72.)}else{0.})),("w:after",&mm_twips(if matches!(block,Block::Caption{..})&&row_height.is_some(){if xml.flow_grid{0.}else{xml.figure_after_mm.unwrap_or(if xml.side_panel&&index+1==content.len(){0.}else{spacing.figure_after})}}else if before_figure||matches!(block,Block::Caption{..}){0.}else{spacing.after_pt*25.4/72.}))])?;
                    }
                    if matches!(block, Block::Caption { .. }) {
                        xml.empty("w:jc", &[("w:val", "center")])?;
                        let cap_sz = format!("{:.0}", xml.caption_font_pt * 2.0);
                        xml.start("w:rPr",&[])?;xml.empty("w:sz",&[("w:val",&cap_sz)])?;xml.end("w:rPr")?;
                    }
                    xml.end("w:pPr")?;
                }
                if matches!(block, Block::Paragraph { .. } | Block::CalcStep { .. })
                    && let Some((formula, trailing_punct)) = sole_inline_formula(content)
                {
                    // Word/WPS implicitly centers any <w:p> containing only an
                    // <m:oMath>. Emit an explicit left-aligned oMathPara so
                    // standalone inline math lines (e.g., derivation chains)
                    // stay flush-left and match HTML/PDF across every step.
                    xml.start("m:oMathPara", &[])?;
                    xml.start("m:oMathParaPr", &[])?;
                    xml.empty("m:jc", &[("m:val", "left")])?;
                    xml.end("m:oMathParaPr")?;
                    xml.start("m:oMath", &[])?;
                    if let Some(punct) = trailing_punct {
                        formula.write_omml_with_trailing_punct(xml, punct)?;
                    } else {
                        formula.write_omml(xml)?;
                    }
                    xml.end("m:oMath")?;
                    xml.end("m:oMathPara")?;
                } else {
                    inlines(xml, content)?;
                }
                xml.end("w:p")?;
            }
            Block::Formula { value } => {
                xml.start("w:p", &[])?;
                if xml.keep_body_lines || keep_next || xml.compact_spacing {
                    xml.start("w:pPr", &[])?;
                    if keep_next && !xml.atomic_cell{xml.empty("w:keepNext", &[])?;}
                    if xml.keep_body_lines { xml.empty("w:keepLines", &[])?; }
                    if xml.compact_spacing{xml.empty("w:spacing",&[("w:before","0"),("w:after",&mm_twips(crate::page_fit::Spacing::reduced(xml.spacing_reduction,false).after_pt*25.4/72.))])?;}
                    xml.end("w:pPr")?;
                }
                xml.start("m:oMathPara", &[])?;
                xml.start("m:oMathParaPr", &[])?;
                xml.empty("m:jc", &[("m:val", "center")])?;
                xml.end("m:oMathParaPr")?;
                xml.start("m:oMath", &[])?;
                value.write_omml(xml)?;
                xml.end("m:oMath")?;
                xml.end("m:oMathPara")?;
                xml.end("w:p")?;
            }
            Block::Figure { value } => {
                if tail || matches!(content.get(index + 1), Some(Block::Caption { .. })) {
                    xml.keep_with_next = true;
                }
                figures.push(value);
                let saved=xml.figure_after_mm;
                if xml.side_panel&&index+1==content.len(){xml.figure_after_mm=Some(0.);}
                figure(xml, value, figures.len(),row_height,matches!(content.get(index+1),Some(Block::Caption{..})))?;
                xml.figure_after_mm=saved;
            }
            Block::PageBreak => {
                xml.start("w:p", &[])?;
                xml.start("w:r", &[])?;
                xml.empty("w:br", &[("w:type", "page")])?;
                xml.end("w:r")?;
                xml.end("w:p")?;
            }
            Block::Table { value } => {
                let saved=xml.figure_after_mm;
                if value.uses_figure_rows()&&xml.table_depth>0{
                    xml.figure_after_mm=crate::page_fit::figure_sequence_after(content.get(index+1),crate::page_fit::Spacing::reduced(xml.spacing_reduction,false))
                        .or_else(||(xml.side_panel&&index+1==content.len()).then_some(0.));
                }
                table(xml, value, figures,keep_leading&&index==0,before_figure,tail)?;
                xml.figure_after_mm=saved;
            },
            Block::AnswerSpace { lines } => answer_space(xml, *lines)?,
        }
    }
    xml.keep_with_next = inherited_keep;
    xml.flow_geometry=inherited_flow;
    xml.end_figure_group = ending;
    Ok(())
}

fn answer_space(xml: &mut Xml, lines: u8) -> Result<()> {
    if lines == 0 {
        return Ok(());
    }
    // Blank working lines may paginate independently of the prompt and of
    // each other. A keepNext chain here turns the entire budget into a block.
    let line_twips = mm_twips(xml.answer_line_height_mm);
    for _ in 0..lines {
    xml.start("w:p", &[])?;
    xml.start("w:pPr", &[])?;
    xml.empty(
        "w:spacing",
        &[
            ("w:before", "0"),
            ("w:after", "0"),
            ("w:line", &line_twips),
            ("w:lineRule", "exact"),
        ],
    )?;
    xml.end("w:pPr")?;
    text_run(xml, " ", TextStyle::Normal)?;
    xml.end("w:p")?;
    }
    Ok(())
}

fn table<'table>(
    xml: &mut Xml,
    value: &'table crate::Table,
    figures: &mut Vec<&'table crate::Figure>,
    leading:bool,
    before_figure:bool,
    keep_tail:bool,
) -> Result<()> {
    use crate::model::GridCell;
    let rows = value.grid()?;
    if value.is_text_options() { return text_options(xml, value, before_figure); }
    let nested=xml.table_depth>0;
    let inherited_flow_grid=xml.flow_grid;
    let inherited_side_panel=xml.side_panel;
    xml.flow_grid|=value.role==crate::TableRole::FlowGrid;
    xml.side_panel|=crate::box_contract::is_side_panel_container(value.role);
    xml.table_depth+=1;
    // Round cumulative boundaries once: table, grid, and merged cells must use
    // identical integer widths, rather than independently rounded millimeters.
    let grid=table_grid_twips(&value.columns_mm);
    xml.start("w:tbl", &[])?;
    xml.start("w:tblPr", &[])?;
    xml.empty(
        "w:tblW",
        &[
            ("w:w", &grid.iter().sum::<i64>().to_string()),
            ("w:type", "dxa"),
        ],
    )?;
    if value.uses_figure_rows() {
        xml.empty("w:jc", &[("w:val", "right")])?;
    }
    xml.start("w:tblBorders", &[])?;
    for edge in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        xml.empty(
            &format!("w:{edge}"),
            &[
                (
                    "w:val",
                    if value.role == crate::TableRole::Data {
                        "single"
                    } else {
                        "nil"
                    },
                ),
                ("w:sz", "4"),
                ("w:color", "000000"),
            ],
        )?;
    }
    xml.end("w:tblBorders")?;
    xml.empty("w:tblLayout", &[("w:type", "fixed")])?;
    // Computation grids use the full measured column width. Extra side
    // margins can strand a short item label above its atomic formula.
    let padding = crate::box_contract::docx_cell_padding_x_mm(value);
    let padding_y = crate::box_contract::docx_cell_padding_y_mm(value);
    xml.start("w:tblCellMar", &[])?;
    for edge in ["top", "left", "bottom", "right"] {
        xml.empty(
            &format!("w:{edge}"),
            &[("w:w", &mm_twips(if ["top","bottom"].contains(&edge){padding_y}else{padding})), ("w:type", "dxa")],
        )?;
    }
    xml.end("w:tblCellMar")?;
    xml.end("w:tblPr")?;
    xml.start("w:tblGrid", &[])?;
    for width in &grid {
        xml.empty("w:gridCol", &[("w:w", &width.to_string())])?;
    }
    xml.end("w:tblGrid")?;
    let row_count=rows.len();
    let header_count=if value.role==crate::TableRole::Data{value.rows.iter().take_while(|row|row.iter().all(|cell|cell.header)).count()}else{0};
    for (row_index,row) in rows.into_iter().enumerate() {
        let inherited=xml.keep_with_next;
        let row_tail=(keep_tail||value.caption.is_some())&&row_index+1==row_count;
        xml.keep_with_next=row_tail&&value.role!=crate::TableRole::Layout
            || row_index<header_count && row_index+1<row_count
            || value.role==crate::TableRole::FlowGrid&&row_index+1<row_count;
        if value.uses_figure_rows() && paired_figure_rows(xml,&row,value,figures)? {xml.keep_with_next=inherited;continue;}
        let row_height=value.figure_row_height_mm(row.iter().filter_map(|slot|match slot{GridCell::Start(cell)=>Some(cell.content.as_slice()),_=>None}));
        let center_calc_prompt = crate::box_contract::is_centered_calculation_prompt_grid_row(value, &row);
        xml.start("w:tr", &[])?;
        if crate::box_contract::row_cant_split(value.role) {
            xml.start("w:trPr", &[])?;
            xml.empty("w:cantSplit", &[])?;
            // Flow estimates select the picture band; natural text/OMML sets
            // each row's actual height. Empty FlowBoxes still reserve spacers.
            if row_index<header_count{xml.empty("w:tblHeader",&[])?;}
            xml.end("w:trPr")?;
        }
        let mut column = 0;
        for slot in row {
            let first_column=column==0;
            let span = match slot {
                GridCell::Start(cell) => cell.column_span as usize,
                GridCell::Continuation { column_span } => column_span,
            };
            let width = value.columns_mm[column..column + span].iter().sum::<f64>();
            let cell_twips=grid[column..column + span].iter().sum::<i64>();
            column += span;
            xml.start("w:tc", &[])?;
            xml.start("w:tcPr", &[])?;
            xml.empty("w:tcW", &[("w:w", &cell_twips.to_string()), ("w:type", "dxa")])?;
            if span > 1 {
                xml.empty("w:gridSpan", &[("w:val", &span.to_string())])?;
            }
            xml.empty("w:vAlign", &[("w:val", if value.table_figure_pair() || center_calc_prompt {"center"}else{"top"})])?;
            match slot {
                GridCell::Start(cell) => {
                    if cell.row_span > 1 {
                        xml.empty("w:vMerge", &[("w:val", "restart")])?;
                    }
                    xml.end("w:tcPr")?;
                    let inherited_data_cell=xml.data_cell;
                    let inherited_width=xml.content_width_mm;
                    let inherited_atomic=xml.atomic_cell;
                    // These rows already keep the calculations/options and
                    // their working space intact with cantSplit.
                    xml.atomic_cell|=crate::box_contract::atomic_cell_role(value.role);
                    xml.data_cell=value.role==crate::TableRole::Data;
                    xml.content_width_mm=(width-2.*padding).max(1.);
                    let cell_leading=first_column&&(leading&&matches!(value.role,crate::TableRole::Layout|crate::TableRole::ShortFlow) || value.role==crate::TableRole::QuestionStack&&(leading||row_index>0));
                    // Later rows in this stack start separate questions with their normal spacing.
                    let outer_leading = xml.leading_gap_mm;
                    let set_first_fig = !first_column
                        && !cell.content.is_empty()
                        && leading
                        && row_index == 0
                        && value.role == crate::TableRole::Layout;
                    let outer_first_fig = set_first_fig.then(|| xml.first_figure_before_mm);
                    if value.role == crate::TableRole::QuestionStack && row_index > 0 {
                        xml.leading_gap_mm = None;
                    }
                    if set_first_fig {
                        xml.first_figure_before_mm = xml.right_figure_leading_mm.take();
                    }
                    blocks_with_leading(xml, &cell.content, figures,cell_leading,row_height,row_tail&&value.role==crate::TableRole::Layout)?;
                    if let Some(prev) = outer_first_fig {
                        xml.first_figure_before_mm = prev;
                    }
                    xml.leading_gap_mm = outer_leading;
                    xml.atomic_cell=inherited_atomic;
                    xml.data_cell=inherited_data_cell;
                    xml.content_width_mm=inherited_width;
                    if cell.content.is_empty()
                        || crate::box_contract::ends_in_docx_table(&cell.content)
                        || matches!(cell.content.last(),Some(Block::AnswerSpace { lines: 0 }))
                    {
                        empty_picture_spacer(xml,false)?;
                    }
                }
                GridCell::Continuation { .. } => {
                    xml.empty("w:vMerge", &[])?;
                    xml.end("w:tcPr")?;
                    xml.empty("w:p", &[])?;
                }
            }
            xml.end("w:tc")?;
        }
        xml.end("w:tr")?;
        xml.keep_with_next=inherited;
    }
    xml.end("w:tbl")?;
    xml.table_depth-=1;
    xml.flow_grid=inherited_flow_grid;
    xml.side_panel=inherited_side_panel;
    if let Some(content) = &value.caption {
        xml.start("w:p", &[])?;
        xml.start("w:pPr", &[])?;
        if keep_tail && !xml.atomic_cell { xml.empty("w:keepNext", &[])?; }
        xml.empty("w:keepLines", &[])?;
        xml.empty("w:jc", &[("w:val", "center")])?;
        // Standalone and nested tables have different text-inset origins in WPS.
        let inset=if nested{0.}else{padding};
        xml.empty("w:ind", &[("w:left",&mm_twips(-inset)),("w:right", &mm_twips((xml.content_width_mm-value.columns_mm.iter().sum::<f64>()).max(0.)+inset))])?;
        xml.empty("w:spacing", &[("w:before","57"),("w:after","57"),("w:line","240"),("w:lineRule","auto")])?;
        xml.end("w:pPr")?;
        inlines(xml, content)?;
        xml.end("w:p")?;
    }
    Ok(())
}

/// A picture row and its caption row form one pagination unit. Cell alignment,
/// rather than large paragraph margins on short pictures, determines centering.
fn paired_figure_rows<'a>(xml:&mut Xml,row:&[crate::model::GridCell<'a>],table:&crate::Table,figures:&mut Vec<&'a crate::Figure>)->Result<bool>{
    use crate::model::GridCell;
    let simple=row.iter().all(|slot|match slot{
        GridCell::Start(cell) if cell.row_span==1&&!cell.header=>matches!(cell.content.as_slice(),[]|[Block::Figure{..}]|[Block::Figure{..},Block::Caption{..}]),
        _=>false,
    });
    if !simple{return Ok(false);}
    let grid=table_grid_twips(&table.columns_mm);
    let captions=row.iter().any(|slot|matches!(slot,GridCell::Start(cell) if matches!(cell.content.as_slice(),[_,Block::Caption{..}])));
    let inherited=xml.keep_with_next;
    let atomic= captions && xml.table_depth>1;
    if atomic {
        // WPS may split nested picture/caption rows despite keepNext. A single
        // enclosing cantSplit row protects the pair, retaining shared centering.
        xml.start("w:tr",&[])?;xml.start("w:trPr",&[])?;xml.empty("w:cantSplit",&[])?;xml.end("w:trPr")?;
        xml.start("w:tc",&[])?;xml.start("w:tcPr",&[])?;
        let total=grid.iter().sum::<i64>().to_string();
        xml.empty("w:tcW",&[("w:w",&total),("w:type","dxa")])?;
        if grid.len()>1{xml.empty("w:gridSpan",&[("w:val",&grid.len().to_string())])?;}
        xml.end("w:tcPr")?;
        xml.start("w:tbl",&[])?;xml.start("w:tblPr",&[])?;
        xml.empty("w:tblW",&[("w:w",&total),("w:type","dxa")])?;
        xml.empty("w:tblLayout",&[("w:type","fixed")])?;
        xml.start("w:tblCellMar",&[])?;
        for edge in ["top","left","bottom","right"]{xml.empty(&format!("w:{edge}"),&[("w:w","0"),("w:type","dxa")])?;}
        xml.end("w:tblCellMar")?;xml.end("w:tblPr")?;xml.start("w:tblGrid",&[])?;
        for width in &grid{xml.empty("w:gridCol",&[("w:w",&width.to_string())])?;}
        xml.end("w:tblGrid")?;
    }
    for caption_row in [false,true].into_iter().take(if captions{2}else{1}){
        xml.start("w:tr",&[])?;xml.start("w:trPr",&[])?;xml.empty("w:cantSplit",&[])?;xml.end("w:trPr")?;
        let mut column=0;
        for slot in row{
            let GridCell::Start(cell)=slot else{unreachable!()};let span=cell.column_span as usize;
            let cell_twips=grid[column..column+span].iter().sum::<i64>();column+=span;
            xml.start("w:tc",&[])?;xml.start("w:tcPr",&[])?;
            xml.empty("w:tcW",&[("w:w",&cell_twips.to_string()),("w:type","dxa")])?;
            if span>1{xml.empty("w:gridSpan",&[("w:val",&span.to_string())])?;}
            xml.empty("w:vAlign",&[("w:val",if caption_row{"top"}else{"center"})])?;xml.end("w:tcPr")?;
            xml.keep_with_next=(!caption_row&&captions)||inherited;
            if caption_row&&cell.content.len()==2{
                blocks_with_leading(xml,&cell.content[1..],figures,false,Some(0.),false)?;
            }else if !caption_row&&let Some(Block::Figure{value})=cell.content.first(){
                figures.push(value);figure(xml,value,figures.len(),Some(value.height_mm),captions)?;
            }else{
                empty_picture_spacer(xml,xml.keep_with_next)?;
            }
            xml.end("w:tc")?;
        }
        xml.end("w:tr")?;
    }
    if atomic {xml.end("w:tbl")?;empty_picture_spacer(xml,false)?;xml.end("w:tc")?;xml.end("w:tr")?;}
    xml.keep_with_next=inherited;
    Ok(true)
}

fn empty_picture_spacer(xml:&mut Xml,keep:bool)->Result<()>{
    xml.start("w:p",&[])?;xml.start("w:pPr",&[])?;
    if keep && !xml.atomic_cell{xml.empty("w:keepNext",&[])?;}
    xml.empty("w:spacing",&[("w:before","0"),("w:after","0"),("w:line",if xml.flow_grid||xml.side_panel{"1"}else{"20"}),("w:lineRule","exact")])?;
    xml.start("w:rPr",&[])?;xml.empty("w:sz",&[("w:val","2")])?;xml.empty("w:szCs",&[("w:val","2")])?;xml.end("w:rPr")?;
    xml.end("w:pPr")?;xml.end("w:p")?;Ok(())
}

// ISO/IEC 29500: consecutive same-style tbl elements with no intervening p
// form ONE table. Keep independent model tables independent in Word/WPS.
// One twip is only 0.018mm; do not add a normal-height blank paragraph.
fn table_separator(xml:&mut Xml)->Result<()>{
    xml.start("w:p",&[])?;xml.start("w:pPr",&[])?;
    xml.empty("w:keepNext",&[("w:val","0")])?;
    xml.empty("w:spacing",&[("w:before","0"),("w:after","0"),("w:line","1"),("w:lineRule","exact")])?;
    xml.start("w:rPr",&[])?;xml.empty("w:sz",&[("w:val","2")])?;xml.empty("w:szCs",&[("w:val","2")])?;xml.end("w:rPr")?;
    xml.end("w:pPr")?;xml.end("w:p")?;Ok(())
}

fn text_options(xml:&mut Xml,table:&crate::Table,before_figure:bool)->Result<()>{
    for (row_index,row) in table.rows.iter().enumerate() {
        xml.start("w:p",&[])?;xml.start("w:pPr",&[])?;
        if xml.tight_line_spacing && xml.flow_geometry.is_none() {
            xml.empty("w:pStyle", &[("w:val", "TightPrintBody")])?;
        }
        xml.start("w:tabs",&[])?;
        let mut width=0.;for value in table.columns_mm.iter().take(table.columns_mm.len().saturating_sub(1)){width+=value;xml.empty("w:tab",&[("w:val","left"),("w:pos",&mm_twips(width))])?;}
        xml.end("w:tabs")?;if let Some((_,gap))=xml.flow_geometry{xml.empty("w:spacing",&[("w:before",&mm_twips(if row_index==0{gap}else{0.})),("w:after","0")])?;}else if before_figure&&row_index+1==table.rows.len(){xml.empty("w:spacing",&[("w:after","0")])?;}else if xml.compact_spacing{xml.empty("w:spacing",&[("w:before","0"),("w:after",&mm_twips(crate::page_fit::Spacing::reduced(xml.spacing_reduction,false).after_pt*25.4/72.))])?;}xml.end("w:pPr")?;
        for (index,cell) in row.iter().enumerate(){
            if index>0{xml.start("w:r",&[])?;xml.empty("w:tab",&[])?;xml.end("w:r")?;}
            for block in &cell.content {match block{Block::Paragraph{content}=>inlines(xml,content)?,Block::Formula{value}=>{xml.start("m:oMath",&[])?;value.write_omml(xml)?;xml.end("m:oMath")?;},_=>unreachable!()}}
        }
        xml.end("w:p")?;
    }
    Ok(())
}

fn inline_text_formatting(inline: &Inline) -> Option<(&str, crate::TextFormatting)> {
    match inline {
        Inline::Text { text, style } => Some((
            text.as_str(),
            crate::TextFormatting {
                italic: *style == TextStyle::Variable,
                script: match style {
                    TextStyle::Subscript => crate::TextScript::Subscript,
                    TextStyle::Superscript => crate::TextScript::Superscript,
                    _ => crate::TextScript::Normal,
                },
                ..Default::default()
            },
        )),
        Inline::StyledText { text, formatting } => Some((text.as_str(), *formatting)),
        _ => None,
    }
}

fn can_coalesce_text(a: &str, b: &str, formatting: crate::TextFormatting) -> bool {
    if !formatting.italic {
        return true;
    }
    let is_upright = |c: char| crate::relation_glyph(c).is_some() || ('①'..='⑳').contains(&c);
    (a.chars().all(is_upright) && b.chars().all(is_upright))
        || (!a.chars().any(is_upright) && !b.chars().any(is_upright))
}

fn sole_inline_formula(content: &[Inline]) -> Option<(&crate::Math, Option<&str>)> {
    let mut found: Option<&crate::Math> = None;
    let mut trailing_punct: Option<&str> = None;
    let mut index = 0;
    while index < content.len() {
        match &content[index] {
            Inline::Formula { value } => {
                if found.is_some() {
                    return None;
                }
                found = Some(value);
                if let Some(punct_len) =
                    crate::box_contract::formula_trailing_punct_len(content, index)
                    && let Some((next_text, _)) =
                        content.get(index + 1).and_then(inline_text_formatting)
                    && next_text[punct_len..].chars().all(char::is_whitespace)
                {
                    trailing_punct = Some(&next_text[..punct_len]);
                    index += 2;
                    continue;
                }
            }
            Inline::Text { text, .. } | Inline::StyledText { text, .. }
                if text.chars().all(char::is_whitespace) => {}
            _ => return None,
        }
        index += 1;
    }
    found.map(|f| (f, trailing_punct))
}

fn inlines(xml:&mut Xml,content:&[Inline])->Result<()>{
    let body_sz = format!("{:.0}", xml.body_font_pt * 2.0);
    let mut index = 0;
    while index < content.len() {
        if let Some((first_text, formatting)) = inline_text_formatting(&content[index]) {
            let mut end = index + 1;
            while let Some((next_text, next_fmt)) = content.get(end).and_then(inline_text_formatting) {
                if next_fmt == formatting && can_coalesce_text(first_text, next_text, formatting) {
                    end += 1;
                } else {
                    break;
                }
            }
            let unit_bind = index
                .checked_sub(1)
                .and_then(|prev| crate::box_contract::numeric_unit_binding_len(content, prev));
            let upright = !formatting.italic && formatting.script == crate::TextScript::Normal;
            if end == index + 1 {
                if let Some(bind_len) = unit_bind {
                    let bound = crate::box_contract::replace_ascii_spaces_with_nbsp(first_text, bind_len);
                    let bound = if upright {
                        crate::box_contract::bind_plain_numeric_units(&bound)
                    } else {
                        std::borrow::Cow::Borrowed(bound.as_str())
                    };
                    formatted_run(xml, &bound, formatting)?;
                } else if upright {
                    let bound = crate::box_contract::bind_plain_numeric_units(first_text);
                    formatted_run(xml, &bound, formatting)?;
                } else {
                    formatted_run(xml, first_text, formatting)?;
                }
            } else {
                let mut merged = String::with_capacity(
                    content[index..end]
                        .iter()
                        .filter_map(|i| inline_text_formatting(i).map(|(t, _)| t.len()))
                        .sum(),
                );
                for (offset, item) in content[index..end].iter().enumerate() {
                    if let Some((t, _)) = inline_text_formatting(item) {
                        if offset == 0
                            && let Some(bind_len) = unit_bind
                        {
                            merged.push_str(&crate::box_contract::replace_ascii_spaces_with_nbsp(t, bind_len));
                        } else {
                            merged.push_str(t);
                        }
                    }
                }
                if upright {
                    let bound = crate::box_contract::bind_plain_numeric_units(&merged);
                    formatted_run(xml, &bound, formatting)?;
                } else {
                    formatted_run(xml, &merged, formatting)?;
                }
            }
            index = end;
            continue;
        }
        let inline = &content[index];
        index += 1;
        match inline {
        Inline::Text { .. } | Inline::StyledText { .. } => unreachable!(),
        Inline::Blank { width_mm } => {
            xml.fit_identifier += 1;
            let id = xml.fit_identifier.to_string();
            // w:fitText measures editable run width in twentieths of a point.
            // https://learn.microsoft.com/dotnet/api/documentformat.openxml.wordprocessing.fittext
            xml.start("w:r", &[])?;
            xml.start("w:rPr", &[])?;
            xml.empty(
                "w:rFonts",
                &[
                    ("w:ascii", xml.latin_font),
                    ("w:hAnsi", xml.latin_font),
                    ("w:eastAsia", xml.chinese_font),
                ],
            )?;
            xml.empty("w:sz", &[("w:val", &body_sz)])?;
            xml.empty("w:u", &[("w:val", "single")])?;
            xml.empty(
                "w:fitText",
                &[("w:id", &id), ("w:val", &mm_twips(*width_mm))],
            )?;
            xml.end("w:rPr")?;
            xml.start("w:t", &[("xml:space", "preserve")])?;
            xml.text("\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}")?;
            xml.end("w:t")?;
            xml.end("w:r")?;
        }
        Inline::AnswerSlot{width_mm,parentheses,marker_width_mm,right_align,..}=>{
            if right_align.is_some_and(|p|!p.follows_text()){
                xml.start("w:r",&[])?;
                // Independent tight fields follow prose; shared local columns
                // retain their common tab even when its inset reaches zero.
                // Never turn a wrap estimate into a hard break.
                xml.empty("w:tab",&[])?;xml.end("w:r")?;
            }
            // Parenthesis line-breaking rules and the existing NBSP run keep
            // this unit together. WPS can assign advance to U+2060, so do not
            // insert invisible joiners around fixed-width spaces.
            let fence=|xml:&mut Xml,character:char|{
                if right_align.is_some(){let family=xml.latin_font;formatted_font_run(xml,&character.to_string(),Default::default(),Some(family))}
                else{text_run(xml,&character.to_string(),TextStyle::Normal)}
            };
            if let Some(fences)=parentheses{fence(xml,fences.chars().next().unwrap())?;}
            let underline=parentheses.is_none();
            if *marker_width_mm>0. {
                let side=(width_mm-marker_width_mm)/2.;
                slot_space(xml,side,underline)?;
                formatted_run(xml,"▲",crate::TextFormatting{underline,..Default::default()})?;
                slot_space(xml,side,underline)?;
            }else{slot_space(xml,*width_mm,underline)?;}
            if let Some(fences)=parentheses{fence(xml,fences.chars().last().unwrap())?;}
        }
        Inline::Break => {
            xml.start("w:r", &[])?;
            xml.empty("w:br", &[])?;
            xml.end("w:r")?;
        }
        Inline::Formula { value } => {
            if let Some(punct_len) =
                crate::box_contract::formula_trailing_punct_len(content, index - 1)
                && let Some((next_text, formatting)) =
                    content.get(index).and_then(inline_text_formatting)
            {
                let punct = &next_text[..punct_len];
                let tail = &next_text[punct_len..];
                xml.start("m:oMath", &[])?;
                value.write_omml_with_trailing_punct(xml, punct)?;
                xml.end("m:oMath")?;
                if !tail.is_empty() {
                    let upright =
                        !formatting.italic && formatting.script == crate::TextScript::Normal;
                    if upright {
                        let bound = crate::box_contract::bind_plain_numeric_units(tail);
                        formatted_run(xml, &bound, formatting)?;
                    } else {
                        formatted_run(xml, tail, formatting)?;
                    }
                }
                index += 1;
            } else {
                xml.start("m:oMath", &[])?;
                value.write_omml(xml)?;
                xml.end("m:oMath")?;
            }
        }
    }
}
    Ok(())
}

fn text_run(xml: &mut Xml, text: &str, style: TextStyle) -> Result<()> {
    formatted_run(
        xml,
        text,
        crate::TextFormatting {
            italic: style == TextStyle::Variable,
            script: match style {
                TextStyle::Subscript => crate::TextScript::Subscript,
                TextStyle::Superscript => crate::TextScript::Superscript,
                _ => crate::TextScript::Normal,
            },
            ..Default::default()
        },
    )
}

fn slot_space(xml:&mut Xml,width:f64,underline:bool)->Result<()> {
    if width<=0.{return Ok(());}
    xml.fit_identifier+=1;let id=xml.fit_identifier.to_string();
    let body_sz = format!("{:.0}", xml.body_font_pt * 2.0);
    xml.start("w:r",&[])?;xml.start("w:rPr",&[])?;
    xml.empty("w:sz",&[("w:val",&body_sz)])?;
    if underline{xml.empty("w:u",&[("w:val","single")])?;}
    xml.empty("w:fitText",&[("w:id",&id),("w:val",&mm_twips(width))])?;
    xml.end("w:rPr")?;xml.start("w:t",&[("xml:space","preserve")])?;
    xml.text("\u{a0}\u{a0}\u{a0}\u{a0}")?;xml.end("w:t")?;xml.end("w:r")?;Ok(())
}

fn formatted_run(xml: &mut Xml, text: &str, formatting: crate::TextFormatting) -> Result<()> {
    for (text, family) in xml.font_runs(text) {
        let mut formatting=formatting;if crate::fonts::upright_text_symbol(&text){formatting.italic=false;}
        formatted_font_run(xml, &text, formatting, family)?;
    }
    Ok(())
}
fn formatted_font_run(
    xml: &mut Xml,
    text: &str,
    formatting: crate::TextFormatting,
    family: Option<&'static str>,
) -> Result<()> {
    xml.start("w:r", &[])?;
    xml.start("w:rPr", &[])?;
    xml.empty(
        "w:rFonts",
        &[
            ("w:ascii", family.unwrap_or(xml.latin_font)),
            ("w:hAnsi", family.unwrap_or(xml.latin_font)),
            ("w:eastAsia", family.unwrap_or(xml.chinese_font)),
        ],
    )?;
    xml.empty(
        "w:sz",
        &[(
            "w:val",
            &format!("{:.0}", formatting.size_pt.unwrap_or(xml.body_font_pt) * 2.0),
        )],
    )?;
    if formatting.bold {
        xml.empty("w:b", &[])?;
    }
    if formatting.underline {
        xml.empty("w:u", &[("w:val", "single")])?;
    }
    xml.empty(
        "w:i",
        &[("w:val", if formatting.italic { "1" } else { "0" })],
    )?;
    if formatting.script != crate::TextScript::Normal {
        xml.empty(
            "w:vertAlign",
            &[(
                "w:val",
                if formatting.script == crate::TextScript::Subscript {
                    "subscript"
                } else {
                    "superscript"
                },
            )],
        )?;
    }
    xml.end("w:rPr")?;
    xml.start("w:t", &[("xml:space", "preserve")])?;
    xml.text(text)?;
    xml.end("w:t")?;
    xml.end("w:r")?;
    Ok(())
}

fn paragraph(xml: &mut Xml, text: &str, style: Option<&str>) -> Result<()> {
    paragraph_with_page_break(xml, text, style, false)
}

fn paragraph_with_page_break(
    xml: &mut Xml,
    text: &str,
    style: Option<&str>,
    page_break_before: bool,
) -> Result<()> {
    xml.start("w:p", &[])?;
    if style.is_some() || page_break_before {
        xml.start("w:pPr", &[])?;
        if let Some(style) = style {
            xml.empty("w:pStyle", &[("w:val", style)])?;
        }
        if page_break_before {
            xml.empty("w:pageBreakBefore", &[])?;
        }
        xml.end("w:pPr")?;
    }
    if style == Some("Title") {
        let title_sz = format!("{:.0}", xml.title_font_pt * 2.0);
        xml.start("w:r", &[])?;
        xml.start("w:rPr", &[])?;
        xml.empty("w:b", &[])?;
        xml.empty("w:sz", &[("w:val", &title_sz)])?;
        xml.end("w:rPr")?;
        xml.start("w:t", &[("xml:space", "preserve")])?;
        xml.text(text)?;
        xml.end("w:t")?;
        xml.end("w:r")?;
    } else {
        text_run(xml, text, TextStyle::Normal)?;
    }
    xml.end("w:p")?;
    Ok(())
}

fn figure(xml: &mut Xml, figure: &crate::Figure, index: usize,row_height:Option<f64>,caption:bool) -> Result<()> {
    let spacing=crate::page_fit::Spacing::reduced(xml.spacing_reduction,false);
    let width = (figure.width_mm * 36_000.0).round().to_string();
    let height = (figure.height_mm * 36_000.0).round().to_string();
    let id = index.to_string();
    xml.start("w:p", &[])?;
    xml.start("w:pPr", &[])?;
    if xml.keep_with_next && !xml.atomic_cell {
        xml.empty("w:keepNext", &[])?;
    }
    let fig_before = xml
        .first_figure_before_mm
        .take()
        .map_or(spacing.figure_before, |min_before| spacing.figure_before.max(min_before));
    xml.empty(
        "w:spacing",
        &[("w:before", &mm_twips(fig_before+row_height.map_or(0.,|height|(height-figure.height_mm).max(0.)/2.))), ("w:after", &mm_twips(row_height.map_or(0.,|height|(height-figure.height_mm).max(0.)/2.)+if caption{spacing.caption_gap}else{xml.figure_after_mm.unwrap_or(spacing.figure_after)})),("w:line","240"),("w:lineRule","auto")],
    )?;
    xml.empty("w:jc", &[("w:val", if row_height.is_some(){"center"}else{"right"})])?;
    xml.end("w:pPr")?;
    xml.start("w:r", &[])?;
    xml.start("w:drawing", &[])?;
    xml.start(
        "wp:inline",
        &[
            ("distT", "0"),
            ("distB", "0"),
            ("distL", "0"),
            ("distR", "0"),
        ],
    )?;
    xml.empty("wp:extent", &[("cx", &width), ("cy", &height)])?;
    xml.empty(
        "wp:docPr",
        &[
            ("id", &id),
            ("name", &format!("Figure {index}")),
            ("descr", &figure.alt),
        ],
    )?;
    xml.start("wp:cNvGraphicFramePr", &[])?;
    xml.empty("a:graphicFrameLocks", &[("noChangeAspect", "1")])?;
    xml.end("wp:cNvGraphicFramePr")?;
    xml.start("a:graphic", &[])?;
    xml.start(
        "a:graphicData",
        &[(
            "uri",
            "http://schemas.openxmlformats.org/drawingml/2006/picture",
        )],
    )?;
    xml.start("pic:pic", &[])?;
    xml.start("pic:nvPicPr", &[])?;
    xml.empty(
        "pic:cNvPr",
        &[("id", "0"), ("name", &format!("image{index}.png"))],
    )?;
    xml.empty("pic:cNvPicPr", &[])?;
    xml.end("pic:nvPicPr")?;
    xml.start("pic:blipFill", &[])?;
    xml.empty("a:blip", &[("r:embed", &format!("rIdImage{index}"))])?;
    xml.start("a:stretch", &[])?;
    xml.empty("a:fillRect", &[])?;
    xml.end("a:stretch")?;
    xml.end("pic:blipFill")?;
    xml.start("pic:spPr", &[])?;
    xml.start("a:xfrm", &[])?;
    xml.empty("a:off", &[("x", "0"), ("y", "0")])?;
    xml.empty("a:ext", &[("cx", &width), ("cy", &height)])?;
    xml.end("a:xfrm")?;
    xml.start("a:prstGeom", &[("prst", "rect")])?;
    xml.empty("a:avLst", &[])?;
    xml.end("a:prstGeom")?;
    for name in [
        "pic:spPr",
        "pic:pic",
        "a:graphicData",
        "a:graphic",
        "wp:inline",
        "w:drawing",
        "w:r",
        "w:p",
    ] {
        xml.end(name)?;
    }
    Ok(())
}

fn table_grid_twips(widths:&[f64])->Vec<i64>{
    let mut total_mm=0.;let mut previous=0i64;
    widths.iter().map(|width|{
        total_mm+=width;let next=(total_mm*1440./25.4).round() as i64;
        let column=next-previous;previous=next;column
    }).collect()
}
fn mm_twips(value: f64) -> String {
    (value / 25.4 * 1440.0).round().to_string()
}

fn content_types(has_embedded_fonts: bool) -> Result<Vec<u8>> {
    let mut xml = Xml::new()?;
    xml.start(
        "Types",
        &[(
            "xmlns",
            "http://schemas.openxmlformats.org/package/2006/content-types",
        )],
    )?;
    for (extension, content_type) in [
        (
            "rels",
            "application/vnd.openxmlformats-package.relationships+xml",
        ),
        ("xml", "application/xml"),
        ("png", "image/png"),
    ] {
        xml.empty(
            "Default",
            &[("Extension", extension), ("ContentType", content_type)],
        )?;
    }
    if has_embedded_fonts {
        for (extension, content_type) in [
            (
                "odttf",
                "application/vnd.openxmlformats-officedocument.obfuscatedFont",
            ),
            ("txt", "text/plain"),
        ] {
            xml.empty(
                "Default",
                &[("Extension", extension), ("ContentType", content_type)],
            )?;
        }
    }
    for (part, content_type) in [
        (
            "/word/document.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        ),
        (
            "/word/styles.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
        ),
        (
            "/word/settings.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml",
        ),
        (
            "/word/fontTable.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml",
        ),
        (
            "/word/footer1.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml",
        ),
        (
            "/docProps/core.xml",
            "application/vnd.openxmlformats-package.core-properties+xml",
        ),
    ] {
        xml.empty(
            "Override",
            &[("PartName", part), ("ContentType", content_type)],
        )?;
    }
    xml.end("Types")?;
    Ok(xml.finish())
}

fn root_relationships() -> Result<Vec<u8>> {
    let mut xml = relationship_start()?;
    relationship(
        &mut xml,
        "rIdDocument",
        "officeDocument",
        "word/document.xml",
    )?;
    xml.empty("Relationship", &[("Id", "rIdCore"), ("Type", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties"), ("Target", "docProps/core.xml")])?;
    xml.end("Relationships")?;
    Ok(xml.finish())
}

fn relationship_start() -> Result<Xml> {
    let mut xml = Xml::new()?;
    xml.start(
        "Relationships",
        &[(
            "xmlns",
            "http://schemas.openxmlformats.org/package/2006/relationships",
        )],
    )?;
    Ok(xml)
}

fn relationship(xml: &mut Xml, id: &str, kind: &str, target: &str) -> Result<()> {
    xml.empty(
        "Relationship",
        &[
            ("Id", id),
            ("Type", &format!("{REL}/{kind}")),
            ("Target", target),
        ],
    )?;
    Ok(())
}

fn document_relationships(figures: usize) -> Result<Vec<u8>> {
    let mut xml = relationship_start()?;
    for (id, kind, target) in [
        ("rIdStyles", "styles", "styles.xml"),
        ("rIdSettings", "settings", "settings.xml"),
        ("rIdFooter", "footer", "footer1.xml"),
        ("rIdFontTable", "fontTable", "fontTable.xml"),
    ] {
        relationship(&mut xml, id, kind, target)?;
    }
    for index in 1..=figures {
        relationship(
            &mut xml,
            &format!("rIdImage{index}"),
            "image",
            &format!("media/image{index}.png"),
        )?;
    }
    xml.end("Relationships")?;
    Ok(xml.finish())
}

fn styles(fonts: &ExportFonts, spec: &crate::PrintLayoutSpec) -> Result<Vec<u8>> {
    let mut xml = Xml::with_fonts(fonts)?;
    let body_sz = format!("{:.0}", spec.body_font_pt * 2.0);
    let title_sz = format!("{:.0}", spec.title_font_pt * 2.0);
    let footer_sz = format!("{:.0}", spec.caption_font_pt * 2.0);
    let normal_line = format!("{:.0}", spec.normal_line_spacing * 240.0);
    let tight_line = format!("{:.0}", spec.tight_line_spacing * 240.0);
    xml.start("w:styles", &[("xmlns:w", WORD)])?;
    for (name, size) in [
        ("Normal", body_sz.as_str()),
        ("TightPrintBody", body_sz.as_str()),
        ("Title", title_sz.as_str()),
        ("QuestionHeading", body_sz.as_str()),
        ("PaperSection", body_sz.as_str()),
        ("Footer", footer_sz.as_str()),
    ] {
        xml.start("w:style", &[("w:type", "paragraph"), ("w:styleId", name)])?;
        xml.empty("w:name", &[("w:val", name)])?;
        if name != "Normal" {
            xml.empty("w:basedOn", &[("w:val", "Normal")])?;
        }
        xml.start("w:pPr", &[])?;
        if name == "Normal" {
            // The layout budget uses the advances of the saved text runs.
            // Office can otherwise add spacing between CJK and Latin letters
            // or digits, changing line breaks and the page that follows.
            xml.empty("w:autoSpaceDE", &[("w:val", "0")])?;
            xml.empty("w:autoSpaceDN", &[("w:val", "0")])?;
        }
        let section_before = (crate::layout_spec::SECTION_BEFORE_PT * 20).to_string();
        let section_after = (crate::layout_spec::SECTION_AFTER_PT * 20).to_string();
        let mut spacing = vec![
            ("w:after", match name { "Footer" => "0", "Title" => "283", "PaperSection" => &section_after, _ => "60" }),
            ("w:line", if name == "TightPrintBody" { &tight_line } else { &normal_line }),
            ("w:lineRule", "auto"),
        ];
        if name == "PaperSection" {
            spacing.push(("w:before", &section_before));
        }
        xml.empty("w:spacing", &spacing)?;
        if name == "Title" {
            xml.empty("w:jc", &[("w:val", "center")])?;
        }
        if matches!(name, "Title" | "QuestionHeading" | "PaperSection") {
            xml.empty("w:keepNext", &[])?;
        }
        xml.end("w:pPr")?;
        xml.start("w:rPr", &[])?;
        xml.empty(
            "w:rFonts",
            &[
                ("w:ascii", xml.latin_font),
                ("w:hAnsi", xml.latin_font),
                ("w:eastAsia", xml.chinese_font),
            ],
        )?;
        xml.empty("w:color", &[("w:val", "000000")])?;
        xml.empty("w:sz", &[("w:val", size)])?;
        xml.empty("w:szCs", &[("w:val", size)])?;
        if matches!(name, "Title" | "PaperSection" | "QuestionHeading") {
            xml.empty("w:b", &[])?;
        }
        xml.end("w:rPr")?;
        xml.end("w:style")?;
    }
    xml.end("w:styles")?;
    Ok(xml.finish())
}

fn settings(fonts: &ExportFonts, has_embedded_fonts: bool) -> Result<Vec<u8>> {
    let mut xml = Xml::with_fonts(fonts)?;
    xml.start("w:settings", &[("xmlns:w", WORD), ("xmlns:m", MATH)])?;
    if has_embedded_fonts {
        xml.empty("w:embedTrueTypeFonts", &[("w:val", "true")])?;
        xml.empty("w:saveSubsetFonts", &[("w:val", "false")])?;
    }
    xml.empty("w:updateFields", &[("w:val", "true")])?;
    xml.start("m:mathPr", &[])?;
    xml.empty("m:mathFont", &[("m:val", xml.math_font)])?;
    xml.end("m:mathPr")?;
    xml.end("w:settings")?;
    Ok(xml.finish())
}

fn footer(fonts: &ExportFonts, spec: &crate::PrintLayoutSpec) -> Result<Vec<u8>> {
    let mut xml = Xml::with_fonts(fonts)?;
    let footer_sz = format!("{:.0}", spec.caption_font_pt * 2.0);
    xml.start("w:ftr", &[("xmlns:w", WORD)])?;
    xml.start("w:p", &[])?;
    xml.start("w:pPr", &[])?;
    xml.empty("w:pStyle", &[("w:val", "Footer")])?;
    xml.empty("w:jc", &[("w:val", "center")])?;
    xml.start("w:rPr", &[])?;
    xml.empty("w:sz", &[("w:val", &footer_sz)])?;
    xml.empty("w:szCs", &[("w:val", &footer_sz)])?;
    xml.end("w:rPr")?;
    xml.end("w:pPr")?;
    xml.start("w:fldSimple", &[("w:instr", "PAGE")])?;
    xml.start("w:r", &[])?;
    xml.start("w:rPr", &[])?;
    xml.empty(
        "w:rFonts",
        &[("w:ascii", xml.latin_font), ("w:hAnsi", xml.latin_font)],
    )?;
    xml.empty("w:sz", &[("w:val", &footer_sz)])?;
    xml.empty("w:szCs", &[("w:val", &footer_sz)])?;
    xml.end("w:rPr")?;
    xml.start("w:t", &[])?;
    xml.text("1")?;
    xml.end("w:t")?;
    for name in ["w:r", "w:fldSimple", "w:p", "w:ftr"] {
        xml.end(name)?;
    }
    Ok(xml.finish())
}

fn core_properties(document: &ExportDocument) -> Result<Vec<u8>> {
    let mut xml = Xml::new()?;
    xml.start(
        "cp:coreProperties",
        &[
            (
                "xmlns:cp",
                "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
            ),
            ("xmlns:dc", "http://purl.org/dc/elements/1.1/"),
        ],
    )?;
    xml.start("dc:title", &[])?;
    xml.text(&document.title)?;
    xml.end("dc:title")?;
    xml.start("dc:description", &[])?;
    xml.text(&format!(
        "generator_revision={}; prototype=true",
        document.generator_revision
    ))?;
    xml.end("dc:description")?;
    xml.end("cp:coreProperties")?;
    Ok(xml.finish())
}

struct EmbeddedFont<'a> {
    family: &'static str,
    data: &'a [u8],
    license: &'a str,
    index: usize,
    filename: String,
    key: String,
    guid: [u8; 16],
    digest: [u8; 32],
}

type CachedOdttfKey = (&'static str, usize, [u8; 32]);

fn write_precompressed_odttf(
    archive: &mut ZipWriter<impl Write+std::io::Seek>,
    font: &EmbeddedFont<'_>,
    options: SimpleFileOptions,
) -> Result<()> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<CachedOdttfKey, std::sync::Arc<[u8]>>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let key = (font.family, font.data.len(), font.digest);
    let template = if let Some(found) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned() {
        found
    } else {
        let mut cursor = Cursor::new(Vec::with_capacity(font.data.len() / 2));
        let mut inner = ZipWriter::new(&mut cursor);
        inner.start_file("font.odttf", options)?;
        let mut prefix = [0u8; 32];
        prefix.copy_from_slice(&font.data[..32]);
        obfuscate_prefix(&mut prefix, &font.guid);
        inner.write_all(&prefix)?;
        inner.write_all(&font.data[32..])?;
        inner.finish()?;
        let built: std::sync::Arc<[u8]> = cursor.into_inner().into();
        cache.lock().unwrap_or_else(|e| e.into_inner()).insert(key, built.clone());
        built
    };
    let mut source = zip::ZipArchive::new(Cursor::new(template.as_ref()))?;
    let entry = source.by_index_raw(0)?;
    archive.raw_copy_file_rename(entry, format!("word/fonts/{}", font.filename))?;
    Ok(())
}

fn embedded_fonts(fonts: &ExportFonts) -> Result<Vec<EmbeddedFont<'_>>> {
    let mut embedded: Vec<EmbeddedFont<'_>> = Vec::new();
    for face in fonts.faces() {
        let Some(data) = face.data.as_deref() else {
            continue;
        };
        if embedded.iter().any(|font| font.family == face.family) {
            continue;
        }
        if data.len() < 32 {
            return Err(RenderError::Invalid("嵌入字体少于32字节".into()));
        }
        let license = face
            .license
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| RenderError::Invalid("嵌入字体缺少许可证声明".into()))?;
        let mut hasher = Sha256::new();
        hasher.update(b"math-bank-font-embedding-v1\0");
        hasher.update(data);
        let full_digest: [u8; 32] = hasher.finalize().into();
        let mut guid: [u8; 16] = full_digest[..16].try_into().unwrap();
        guid[6] = (guid[6] & 0x0f) | 0x80;
        guid[8] = (guid[8] & 0x3f) | 0x80;
        let encoded = hex::encode_upper(guid);
        let key = format!(
            "{{{}-{}-{}-{}-{}}}",
            &encoded[..8],
            &encoded[8..12],
            &encoded[12..16],
            &encoded[16..20],
            &encoded[20..]
        );
        let index = embedded.len() + 1;
        embedded.push(EmbeddedFont {
            family: face.family,
            data,
            license,
            index,
            filename: format!("font{index}.odttf"),
            key,
            guid,
            digest: full_digest,
        });
    }
    Ok(embedded)
}

fn obfuscate_prefix(prefix: &mut [u8; 32], guid: &[u8; 16]) {
    for (index, byte) in prefix.iter_mut().enumerate() {
        *byte ^= guid[15 - index % 16];
    }
}

fn font_table(fonts: &ExportFonts, embedded: &[EmbeddedFont<'_>]) -> Result<Vec<u8>> {
    let mut xml = Xml::with_fonts(fonts)?;
    xml.start("w:fonts", &[("xmlns:w", WORD), ("xmlns:r", REL)])?;
    let mut written = Vec::new();
    for face in fonts.faces() {
        if written.contains(&face.family) {
            continue;
        }
        written.push(face.family);
        xml.start("w:font", &[("w:name", face.family)])?;
        if let Some(font) = embedded.iter().find(|font| font.family == face.family) {
            xml.empty(
                "w:embedRegular",
                &[
                    ("r:id", &format!("rIdFont{}", font.index)),
                    ("w:fontKey", &font.key),
                    ("w:subsetted", "false"),
                ],
            )?;
        }
        xml.end("w:font")?;
    }
    xml.end("w:fonts")?;
    Ok(xml.finish())
}

fn font_relationships(embedded: &[EmbeddedFont<'_>]) -> Result<Vec<u8>> {
    let mut xml = relationship_start()?;
    for font in embedded {
        relationship(
            &mut xml,
            &format!("rIdFont{}", font.index),
            "font",
            &format!("fonts/{}", font.filename),
        )?;
        xml.empty(
            "Relationship",
            &[
                ("Id", &format!("rIdFontLicense{}", font.index)),
                ("Type", "urn:math-bank:relationships:font-license"),
                ("Target", &format!("font-licenses/font{}.txt", font.index)),
            ],
        )?;
    }
    xml.end("Relationships")?;
    Ok(xml.finish())
}

#[cfg(test)]
mod tests {
    use super::obfuscate_prefix;

    #[test]
    fn stream_matches_memory_members(){
        let doc=crate::prototype_document();
        let bytes=super::docx_bytes(&doc).unwrap();
        let mut memory=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let file=tempfile::tempfile().unwrap();
        let mut disk=zip::ZipArchive::new(super::stream_docx(&doc,&crate::ExportFonts::default(),file).unwrap()).unwrap();
        assert_eq!(memory.len(),disk.len());
        for i in 0..memory.len(){
            use std::io::Read;
            let mut member=memory.by_index(i).unwrap();
            let mut other=disk.by_name(member.name()).unwrap();
            let (mut a,mut b)=(Vec::new(),Vec::new());
            member.read_to_end(&mut a).unwrap();
            other.read_to_end(&mut b).unwrap();
            assert_eq!(a,b,"{}",member.name());
        }
    }

    #[test]
    fn font_obfuscation_reverses_the_guid_bytes_in_the_ecma_example() {
        let guid = hex::decode("001B70DCAA604AD590EC18A0948E1EAE").unwrap();
        let mut actual: [u8; 32] =
            hex::decode("00010000001201000004002044534947A30EBFF30001368C000014DC4C545348")
                .unwrap()
                .try_into()
                .unwrap();
        obfuscate_prefix(&mut actual, &guid.try_into().unwrap());
        assert_eq!(
            hex::encode_upper(actual),
            "AE1F8E94A00AED90D54E608A982352470D103167A019DA1CD54A747690244848"
        );
    }

    #[test]
    fn flatten_docx_png_composites_rgba_and_indexed_trns_onto_white_and_keeps_opaque() {
        // 1. RGBA with transparent black (0,0,0,0), 50% black (0,0,0,128), and opaque white (255,255,255,255)
        let mut rgba_png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut rgba_png, 3, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[0, 0, 0, 0, 0, 0, 0, 128, 255, 255, 255, 255]).unwrap();
        }
        let flat = super::flatten_docx_png_on_white(&rgba_png).unwrap().expect("RGBA should flatten");
        let dec = png::Decoder::new(std::io::Cursor::new(&flat));
        let mut reader = dec.read_info().unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Rgb);
        assert!(reader.info().trns.is_none());
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        let px = &buf[..info.buffer_size()];
        // Transparent black -> pure white (255,255,255)
        assert_eq!(&px[0..3], &[255, 255, 255]);
        // 50% black on white -> (0*128 + 255*127 + 127)/255 = 127
        assert_eq!(&px[3..6], &[127, 127, 127]);
        // Opaque white -> (255,255,255)
        assert_eq!(&px[6..9], &[255, 255, 255]);

        // 2. Indexed PNG with tRNS transparency
        let mut idx_png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut idx_png, 2, 1);
            enc.set_color(png::ColorType::Indexed);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_palette(vec![0, 0, 0, 20, 40, 60]);
            enc.set_trns(vec![0, 255]);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[0, 1]).unwrap();
        }
        let flat_idx = super::flatten_docx_png_on_white(&idx_png).unwrap().expect("tRNS should flatten");
        let mut r2 = png::Decoder::new(std::io::Cursor::new(&flat_idx)).read_info().unwrap();
        assert_eq!(r2.info().color_type, png::ColorType::Rgb);
        assert!(r2.info().trns.is_none());
        let mut buf2 = vec![0u8; r2.output_buffer_size().unwrap()];
        let info2 = r2.next_frame(&mut buf2).unwrap();
        assert_eq!(&buf2[..info2.buffer_size()], &[255, 255, 255, 20, 40, 60]);

        // 3. Already-opaque RGB PNG passes through without re-encoding
        assert!(super::flatten_docx_png_on_white(&flat).unwrap().is_none());
    }
}
