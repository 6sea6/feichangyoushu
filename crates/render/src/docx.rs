use crate::{
    Block, ExportDocument, Inline, QuestionKind, RenderError, Result, TextStyle,
    fonts::ExportFonts, xml::Xml,
};
use sha2::{Digest, Sha256};
use std::{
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
    let bytes = docx_bytes_with_fonts(document, fonts)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(&bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub fn docx_bytes(document: &ExportDocument) -> Result<Vec<u8>> {
    docx_bytes_with_fonts(document, &ExportFonts::default())
}

pub fn docx_bytes_with_fonts(document: &ExportDocument, fonts: &ExportFonts) -> Result<Vec<u8>> {
    document.validate()?;
    fonts.validate()?;
    let embedded = embedded_fonts(fonts)?;
    let mut xml = Xml::with_fonts(fonts)?;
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
    if !document.teacher {
        paragraph(
            &mut xml,
            "姓名：____________　班级：____________　日期：____________",
            None,
        )?;
    }
    let mut figures = Vec::new();
    let numbered_bodies=document.questions.iter().enumerate().map(|(index,q)|q.numbered_body_blocks(index+1)).collect::<Vec<_>>();
    for (index, question) in document.questions.iter().enumerate() {
        xml.compact_spacing=question.compact_spacing;
        if question.starts_new_page() {
            blocks(&mut xml, &[Block::PageBreak], &mut figures)?;
        }
        xml.keep_with_next = false;
        xml.end_figure_group = false;
        blocks_with_leading(&mut xml, &numbered_bodies[index], &mut figures, true,None)?;
        xml.keep_with_next = false;
        xml.end_figure_group = false;
        if document.teacher {
            if let Some(answer) = question.answer.as_ref().filter(|answer| answer.reviewed) {
                paragraph(&mut xml, "参考答案", Some("QuestionHeading"))?;
                blocks(&mut xml, &answer.blocks, &mut figures)?;
            }
        } else if question.kind == QuestionKind::Solution && question.answer_lines > 0 {
            xml.start("w:p", &[])?;
            xml.start("w:pPr", &[])?;
            xml.empty(
                "w:spacing",
                &[
                    ("w:before", "0"),
                    ("w:after", "0"),
                    ("w:line", &mm_twips(f64::from(question.answer_lines) * 5.5)),
                    ("w:lineRule", "exact"),
                ],
            )?;
            xml.end("w:pPr")?;
            text_run(&mut xml, " ", TextStyle::Normal)?;
            xml.end("w:p")?;
        }
    }
    if let Some(last)=document.questions.last(){
        let tail=if document.teacher{last.answer.as_ref().filter(|answer|answer.reviewed).map(|answer|answer.blocks.as_slice()).unwrap_or(&last.blocks)}else{&last.blocks};
        let answer_space=!document.teacher&&last.kind==QuestionKind::Solution&&last.answer_lines>0;
        if !answer_space&&matches!(tail.last(),Some(Block::Table{..})){
            // Word requires a final paragraph after a table. An implicit Normal
            // paragraph can move the last image row or create an empty page.
            empty_picture_spacer(&mut xml,false)?;
        }
    }
    xml.start("w:sectPr", &[])?;
    xml.empty(
        "w:footerReference",
        &[("w:type", "default"), ("r:id", "rIdFooter")],
    )?;
    xml.empty(
        "w:pgSz",
        &[("w:w", &mm_twips(210.0)), ("w:h", &mm_twips(297.0))],
    )?;
    xml.empty(
        "w:pgMar",
        &[
            ("w:top", &mm_twips(16.5)),
            ("w:right", &mm_twips(17.5)),
            ("w:bottom", &mm_twips(15.5)),
            ("w:left", &mm_twips(17.5)),
            ("w:header", "0"),
            ("w:footer", &mm_twips(7.0)),
            ("w:gutter", "0"),
        ],
    )?;
    xml.end("w:sectPr")?;
    xml.end("w:body")?;
    xml.end("w:document")?;
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in [
        ("[Content_Types].xml", content_types(!embedded.is_empty())?),
        ("_rels/.rels", root_relationships()?),
        ("word/document.xml", xml.finish()),
        (
            "word/_rels/document.xml.rels",
            document_relationships(figures.len())?,
        ),
        ("word/styles.xml", styles(fonts)?),
        ("word/settings.xml", settings(fonts, !embedded.is_empty())?),
        ("word/footer1.xml", footer(fonts)?),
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
            archive.start_file(format!("word/fonts/{}", font.filename), options)?;
            let mut prefix: [u8; 32] = font.data[..32].try_into().unwrap();
            obfuscate_prefix(&mut prefix, &font.guid);
            archive.write_all(&prefix)?;
            archive.write_all(&font.data[32..])?;
            archive.start_file(
                format!("word/font-licenses/font{}.txt", font.index),
                options,
            )?;
            archive.write_all(font.license.as_bytes())?;
        }
    }
    for (index, figure) in figures.into_iter().enumerate() {
        archive.start_file(format!("word/media/image{}.png", index + 1), options)?;
        archive.write_all(&figure.png)?;
    }
    Ok(archive.finish()?.into_inner())
}

fn blocks<'a>(
    xml: &mut Xml,
    content: &'a [Block],
    figures: &mut Vec<&'a crate::Figure>,
) -> Result<()> {
    blocks_with_leading(xml, content, figures, false,None)
}
fn blocks_with_leading<'a>(
    xml: &mut Xml,
    content: &'a [Block],
    figures: &mut Vec<&'a crate::Figure>,
    keep_leading: bool,
    row_height:Option<f64>,
) -> Result<()> {
    let inherited_keep = xml.keep_with_next;
    let ending = xml.end_figure_group;
    xml.end_figure_group = false;
    for (index, block) in content.iter().enumerate() {
        xml.keep_with_next = inherited_keep && !(ending && index + 1 == content.len());
        let prefix_only=matches!(block,Block::Paragraph{content} if content.len()==1);
        let keep_next = xml.keep_with_next
            || keep_leading && index == 0 && (matches!(content.get(1), Some(Block::Table { value }) if value.role==crate::TableRole::Calculations)
                || prefix_only&&matches!(content.get(1),Some(Block::Table{..}|Block::Figure{..})));
        let before_figure=matches!(content.get(index+1),Some(Block::Figure{..}))||matches!(content.get(index+1),Some(Block::Table{value}) if matches!(value.role,crate::TableRole::Figures|crate::TableRole::Layout));
        match block {
            Block::Paragraph { content } | Block::Caption { content } => {
                xml.start("w:p", &[])?;
                let leading=keep_leading&&index==0;
                if keep_next || matches!(block, Block::Caption { .. }) || leading || before_figure || xml.compact_spacing {
                    xml.start("w:pPr", &[])?;
                    if keep_next {
                        xml.empty("w:keepNext", &[])?;
                    }
                    if leading||before_figure||matches!(block,Block::Caption{..})||xml.compact_spacing {
                        let spacing=crate::page_fit::Spacing::new(xml.compact_spacing);
                        xml.empty("w:spacing",&[("w:before",&mm_twips(if leading{spacing.leading_pt*25.4/72.}else{0.})),("w:after",&mm_twips(if matches!(block,Block::Caption{..})&&row_height.is_some(){spacing.figure_after}else if before_figure||matches!(block,Block::Caption{..}){0.}else{spacing.after_pt*25.4/72.}))])?;
                    }
                    if matches!(block, Block::Caption { .. }) {
                        xml.empty("w:jc", &[("w:val", "center")])?;
                        xml.start("w:rPr",&[])?;xml.empty("w:sz",&[("w:val","18")])?;xml.end("w:rPr")?;
                    }
                    xml.end("w:pPr")?;
                }
                inlines(xml,content)?;
                xml.end("w:p")?;
            }
            Block::Formula { value } => {
                xml.start("w:p", &[])?;
                if xml.keep_with_next || xml.compact_spacing {
                    xml.start("w:pPr", &[])?;
                    if xml.keep_with_next{xml.empty("w:keepNext", &[])?;}
                    if xml.compact_spacing{xml.empty("w:spacing",&[("w:before","0"),("w:after","30")])?;}
                    xml.end("w:pPr")?;
                }
                xml.start("m:oMathPara", &[])?;
                xml.start("m:oMathParaPr", &[])?;
                xml.empty("m:jc", &[("m:val", "left")])?;
                xml.end("m:oMathParaPr")?;
                xml.start("m:oMath", &[])?;
                value.write_omml(xml)?;
                xml.end("m:oMath")?;
                xml.end("m:oMathPara")?;
                xml.end("w:p")?;
            }
            Block::Figure { value } => {
                if matches!(content.get(index + 1), Some(Block::Caption { .. })) {
                    xml.keep_with_next = true;
                }
                figures.push(value);
                figure(xml, value, figures.len(),row_height,matches!(content.get(index+1),Some(Block::Caption{..})))?;
            }
            Block::PageBreak => {
                xml.start("w:p", &[])?;
                xml.start("w:r", &[])?;
                xml.empty("w:br", &[("w:type", "page")])?;
                xml.end("w:r")?;
                xml.end("w:p")?;
            }
            Block::Table { value } => table(xml, value, figures,keep_leading&&index==0,before_figure)?,
            Block::AnswerSpace { lines } => answer_space(xml, *lines)?,
        }
    }
    xml.keep_with_next = inherited_keep;
    xml.end_figure_group = ending;
    Ok(())
}

fn answer_space(xml: &mut Xml, lines: u8) -> Result<()> {
    if lines == 0 {
        return Ok(());
    }
    xml.start("w:p", &[])?;
    xml.start("w:pPr", &[])?;
    xml.empty(
        "w:spacing",
        &[
            ("w:before", "0"),
            ("w:after", "0"),
            ("w:line", &mm_twips(f64::from(lines) * 5.5)),
            ("w:lineRule", "exact"),
        ],
    )?;
    xml.end("w:pPr")?;
    text_run(xml, " ", TextStyle::Normal)?;
    xml.end("w:p")?;
    Ok(())
}

fn table<'table>(
    xml: &mut Xml,
    value: &'table crate::Table,
    figures: &mut Vec<&'table crate::Figure>,
    leading:bool,
    before_figure:bool,
) -> Result<()> {
    use crate::model::GridCell;
    let rows = value.grid()?;
    if value.role==crate::TableRole::Options && text_options(xml,value,before_figure)? {return Ok(());}
    xml.start("w:tbl", &[])?;
    xml.start("w:tblPr", &[])?;
    xml.empty(
        "w:tblW",
        &[
            ("w:w", &mm_twips(value.columns_mm.iter().sum())),
            ("w:type", "dxa"),
        ],
    )?;
    if value.role == crate::TableRole::Figures {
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
    let padding = if matches!(
        value.role,
        crate::TableRole::Options | crate::TableRole::Calculations
    ) {
        2.0
    } else if matches!(value.role,crate::TableRole::Figures|crate::TableRole::Layout) {
        0.0
    } else {
        1.0
    };
    xml.start("w:tblCellMar", &[])?;
    for edge in ["top", "left", "bottom", "right"] {
        xml.empty(
            &format!("w:{edge}"),
            &[("w:w", &mm_twips(if matches!(value.role,crate::TableRole::Options|crate::TableRole::Calculations)&&["top","bottom"].contains(&edge){0.}else{padding})), ("w:type", "dxa")],
        )?;
    }
    xml.end("w:tblCellMar")?;
    xml.end("w:tblPr")?;
    xml.start("w:tblGrid", &[])?;
    for width in &value.columns_mm {
        xml.empty("w:gridCol", &[("w:w", &mm_twips(*width))])?;
    }
    xml.end("w:tblGrid")?;
    for row in rows {
        if value.role==crate::TableRole::Figures && paired_figure_rows(xml,&row,value,figures)? {continue;}
        let row_height=value.figure_row_height_mm(row.iter().filter_map(|slot|match slot{GridCell::Start(cell)=>Some(cell.content.as_slice()),_=>None}));
        xml.start("w:tr", &[])?;
        if !matches!(value.role,crate::TableRole::Data|crate::TableRole::Layout) {
            xml.start("w:trPr", &[])?;
            xml.empty("w:cantSplit", &[])?;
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
            column += span;
            xml.start("w:tc", &[])?;
            xml.start("w:tcPr", &[])?;
            xml.empty("w:tcW", &[("w:w", &mm_twips(width)), ("w:type", "dxa")])?;
            if span > 1 {
                xml.empty("w:gridSpan", &[("w:val", &span.to_string())])?;
            }
            xml.empty("w:vAlign", &[("w:val", "top")])?;
            match slot {
                GridCell::Start(cell) => {
                    if cell.row_span > 1 {
                        xml.empty("w:vMerge", &[("w:val", "restart")])?;
                    }
                    if cell.header {
                        xml.empty("w:shd", &[("w:fill", "F1F4F2"), ("w:val", "clear")])?;
                    }
                    xml.end("w:tcPr")?;
                    blocks_with_leading(xml, &cell.content, figures,leading&&value.role==crate::TableRole::Layout&&first_column,row_height)?;
                    if cell.content.is_empty()
                        || matches!(
                            cell.content.last(),
                            Some(Block::Table { .. }) | Some(Block::AnswerSpace { lines: 0 })
                        )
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
    }
    xml.end("w:tbl")?;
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
    let captions=row.iter().any(|slot|matches!(slot,GridCell::Start(cell) if matches!(cell.content.as_slice(),[_,Block::Caption{..}])));
    let inherited=xml.keep_with_next;
    for caption_row in [false,true].into_iter().take(if captions{2}else{1}){
        xml.start("w:tr",&[])?;xml.start("w:trPr",&[])?;xml.empty("w:cantSplit",&[])?;xml.end("w:trPr")?;
        let mut column=0;
        for slot in row{
            let GridCell::Start(cell)=slot else{unreachable!()};let span=cell.column_span as usize;
            let width=table.columns_mm[column..column+span].iter().sum::<f64>();column+=span;
            xml.start("w:tc",&[])?;xml.start("w:tcPr",&[])?;
            xml.empty("w:tcW",&[("w:w",&mm_twips(width)),("w:type","dxa")])?;
            if span>1{xml.empty("w:gridSpan",&[("w:val",&span.to_string())])?;}
            xml.empty("w:vAlign",&[("w:val",if caption_row{"top"}else{"center"})])?;xml.end("w:tcPr")?;
            xml.keep_with_next=!caption_row&&captions;
            if caption_row&&cell.content.len()==2{
                blocks_with_leading(xml,&cell.content[1..],figures,false,Some(0.))?;
            }else if !caption_row&&let Some(Block::Figure{value})=cell.content.first(){
                figures.push(value);figure(xml,value,figures.len(),Some(value.height_mm),captions)?;
            }else{
                empty_picture_spacer(xml,xml.keep_with_next)?;
            }
            xml.end("w:tc")?;
        }
        xml.end("w:tr")?;
    }
    xml.keep_with_next=inherited;
    Ok(true)
}

fn empty_picture_spacer(xml:&mut Xml,keep:bool)->Result<()>{
    xml.start("w:p",&[])?;xml.start("w:pPr",&[])?;
    if keep{xml.empty("w:keepNext",&[])?;}
    xml.empty("w:spacing",&[("w:before","0"),("w:after","0"),("w:line","20"),("w:lineRule","exact")])?;
    xml.start("w:rPr",&[])?;xml.empty("w:sz",&[("w:val","2")])?;xml.empty("w:szCs",&[("w:val","2")])?;xml.end("w:rPr")?;
    xml.end("w:pPr")?;xml.end("w:p")?;Ok(())
}

fn text_options(xml:&mut Xml,table:&crate::Table,before_figure:bool)->Result<bool>{
    if !table.rows.iter().flatten().all(|cell|cell.column_span==1&&cell.row_span==1&&cell.content.len()<=1&&cell.content.iter().all(|block|matches!(block,Block::Paragraph{..}|Block::Formula{..}))){return Ok(false);}
    for (row_index,row) in table.rows.iter().enumerate() {
        xml.start("w:p",&[])?;xml.start("w:pPr",&[])?;xml.start("w:tabs",&[])?;
        let mut width=0.;for value in table.columns_mm.iter().take(table.columns_mm.len().saturating_sub(1)){width+=value;xml.empty("w:tab",&[("w:val","left"),("w:pos",&mm_twips(width))])?;}
        xml.end("w:tabs")?;if before_figure&&row_index+1==table.rows.len(){xml.empty("w:spacing",&[("w:after","0")])?;}else if xml.compact_spacing{xml.empty("w:spacing",&[("w:before","0"),("w:after","30")])?;}xml.end("w:pPr")?;
        for (index,cell) in row.iter().enumerate(){
            if index>0{xml.start("w:r",&[])?;xml.empty("w:tab",&[])?;xml.end("w:r")?;}
            for block in &cell.content {match block{Block::Paragraph{content}=>inlines(xml,content)?,Block::Formula{value}=>{xml.start("m:oMath",&[])?;value.write_omml(xml)?;xml.end("m:oMath")?;},_=>unreachable!()}}
        }
        xml.end("w:p")?;
    }
    Ok(true)
}

fn inlines(xml:&mut Xml,content:&[Inline])->Result<()>{
for inline in content {
    match inline {
        Inline::Text { text, style } => text_run(xml, text, *style)?,
        Inline::StyledText { text, formatting } => {
            formatted_run(xml, text, *formatting)?
        }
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
            xml.empty("w:sz", &[("w:val", "21")])?;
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
        Inline::Break => {
            xml.start("w:r", &[])?;
            xml.empty("w:br", &[])?;
            xml.end("w:r")?;
        }
        Inline::Formula { value } => {
            xml.start("m:oMath", &[])?;
            value.write_omml(xml)?;
            xml.end("m:oMath")?;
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

fn formatted_run(xml: &mut Xml, text: &str, formatting: crate::TextFormatting) -> Result<()> {
    for (text, family) in xml.font_runs(text) {
        let mut formatting=formatting;if text=="∥"{formatting.italic=false;}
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
            &format!("{:.0}", formatting.size_pt.unwrap_or(10.5) * 2.0),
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
    xml.start("w:p", &[])?;
    if let Some(style) = style {
        xml.start("w:pPr", &[])?;
        xml.empty("w:pStyle", &[("w:val", style)])?;
        xml.end("w:pPr")?;
    }
    if style == Some("Title") {
        xml.start("w:r", &[])?;
        xml.start("w:rPr", &[])?;
        xml.empty("w:b", &[])?;
        xml.empty("w:sz", &[("w:val", "32")])?;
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
    let spacing=crate::page_fit::Spacing::new(xml.compact_spacing);
    let width = (figure.width_mm * 36_000.0).round().to_string();
    let height = (figure.height_mm * 36_000.0).round().to_string();
    let id = index.to_string();
    xml.start("w:p", &[])?;
    xml.start("w:pPr", &[])?;
    if xml.keep_with_next {
        xml.empty("w:keepNext", &[])?;
    }
    xml.empty(
        "w:spacing",
        &[("w:before", &mm_twips(spacing.figure_before+row_height.map_or(0.,|height|(height-figure.height_mm).max(0.)/2.))), ("w:after", &mm_twips(row_height.map_or(0.,|height|(height-figure.height_mm).max(0.)/2.)+if caption{spacing.caption_gap}else{spacing.figure_after})),("w:line","240"),("w:lineRule","auto")],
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

fn styles(fonts: &ExportFonts) -> Result<Vec<u8>> {
    let mut xml = Xml::with_fonts(fonts)?;
    xml.start("w:styles", &[("xmlns:w", WORD)])?;
    for (name, size) in [
        ("Normal", "21"),
        ("Title", "32"),
        ("QuestionHeading", "21"),
        ("Footer", "18"),
    ] {
        xml.start("w:style", &[("w:type", "paragraph"), ("w:styleId", name)])?;
        xml.empty("w:name", &[("w:val", name)])?;
        if name != "Normal" {
            xml.empty("w:basedOn", &[("w:val", "Normal")])?;
        }
        xml.start("w:pPr", &[])?;
        xml.empty(
            "w:spacing",
            &[
                (
                    "w:after",
                    if name == "Footer" {
                        "0"
                    } else if name == "Title" {
                        "283"
                    } else {
                        "60"
                    },
                ),
                ("w:line", "288"),
                ("w:lineRule", "auto"),
            ],
        )?;
        if name == "Title" {
            xml.empty("w:jc", &[("w:val", "center")])?;
        }
        if matches!(name, "Title" | "QuestionHeading") {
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
        if name == "Title" {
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

fn footer(fonts: &ExportFonts) -> Result<Vec<u8>> {
    let mut xml = Xml::with_fonts(fonts)?;
    xml.start("w:ftr", &[("xmlns:w", WORD)])?;
    xml.start("w:p", &[])?;
    xml.start("w:pPr", &[])?;
    xml.empty("w:pStyle", &[("w:val", "Footer")])?;
    xml.empty("w:jc", &[("w:val", "center")])?;
    xml.start("w:rPr", &[])?;
    xml.empty("w:sz", &[("w:val", "18")])?;
    xml.empty("w:szCs", &[("w:val", "18")])?;
    xml.end("w:rPr")?;
    xml.end("w:pPr")?;
    xml.start("w:fldSimple", &[("w:instr", "PAGE")])?;
    xml.start("w:r", &[])?;
    xml.start("w:rPr", &[])?;
    xml.empty(
        "w:rFonts",
        &[("w:ascii", xml.latin_font), ("w:hAnsi", xml.latin_font)],
    )?;
    xml.empty("w:sz", &[("w:val", "18")])?;
    xml.empty("w:szCs", &[("w:val", "18")])?;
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
        let mut digest = Sha256::new();
        digest.update(b"math-bank-font-embedding-v1\0");
        digest.update(data);
        let mut guid: [u8; 16] = digest.finalize()[..16].try_into().unwrap();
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
}
