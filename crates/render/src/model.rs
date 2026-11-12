use crate::{Math, RenderError, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportDocument {
    pub title: String,
    pub generator_revision: String,
    pub teacher: bool,
    pub questions: Vec<ExportQuestion>,
    /// Physical print groups only; saved question content remains independent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub short_flows: Vec<ShortQuestionFlow>,
    /// Deferred automatic choices; absent in old render models and saved packages.
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub auto_figures: Vec<AutoFigure>,
    #[serde(default)]
    pub figure_choices_done: bool,
}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct AutoFigure{pub question:usize,pub horizontal_units:usize}

/// Export-only eligibility, independent from borrowing neighbouring prose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="snake_case")]
pub enum TailPolicy { #[default] Protected, SpacingOnly, AutoFigures }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShortQuestionFlow {
    pub first: usize,
    pub count: usize,
    pub table: Table,
    #[serde(default)]
    pub prefix: Vec<Block>,
    #[serde(default)]
    pub suffix: Vec<Block>,
    #[serde(default)]
    pub owner_offset: usize,
    #[serde(default)]
    pub borrowed_above: usize,
    #[serde(default)]
    pub borrowed_below: usize,
    #[serde(default)]
    pub existing_space: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportQuestion {
    pub stable_id: String,
    pub original_number: String,
    #[serde(default)]
    pub number_embedded: bool,
    pub kind: QuestionKind,
    pub score: Option<f64>,
    pub blocks: Vec<Block>,
    pub answer_lines: u8,
    pub answer: Option<ReviewedAnswer>,
    #[serde(default)]
    pub figure_group_start: bool,
    #[serde(default)]
    pub figure_group_end: bool,
    /// Output-only same-page contract for a measured short shared figure row.
    #[serde(default)]
    pub keep_figure_group: bool,
    /// Export-only: omit decorative caption-after spacing at a proven page end.
    #[serde(default)]
    pub trim_figure_tail: bool,
    /// Export-only decision; never serialized into course or saved content.
    #[serde(skip)]
    pub compact_spacing: bool,
    #[serde(default)]
    pub spacing_reduction: u8,
    /// Short-question line spacing selected by an export page-fit trial.
    #[serde(default)]
    pub tight_line_spacing: bool,
    #[serde(default)]
    pub allow_neighbour_flow: bool,
    #[serde(default)]
    pub tail_policy: TailPolicy,
    #[serde(default)]
    pub flow_context: String,
    /// Measured export-only heading/first-subquestion relationship.
    #[serde(default)]
    pub keep_short_intro: bool,
}

impl ExportQuestion {
    pub(crate) fn starts_new_page(&self) -> bool {
        matches!(self.blocks.first(), Some(Block::PageBreak))
    }

    pub(crate) fn body_blocks(&self) -> &[Block] {
        &self.blocks[usize::from(self.starts_new_page())..]
    }
    /// A print number is part of the first prompt, including a side text cell.
    /// Work on copies so classroom pages and saved question content stay intact.
    pub(crate) fn numbered_body_blocks(&self,number:usize)->Vec<Block>{
        if self.number_embedded{return self.body_blocks().to_vec();}
        let prefix=Inline::StyledText{text:format!("{number}. {}",self.score.map_or(String::new(),|score|format!("（{score}分）"))),formatting:TextFormatting{bold:true,..Default::default()}};
        fn prepend(blocks:&mut Vec<Block>,prefix:&Inline)->bool{
            match blocks.first_mut(){
                Some(Block::Paragraph{content})=>{content.insert(0,prefix.clone());true},
                Some(Block::Formula{value})=>{let value=value.clone();blocks[0]=Block::Paragraph{content:vec![prefix.clone(),Inline::Formula{value}]};true},
                Some(Block::Table{value}) if value.role==TableRole::Layout=>value.rows.first_mut().and_then(|row|row.first_mut()).is_some_and(|cell|prepend(&mut cell.content,prefix)),
                _=>false,
            }
        }
        let mut body=self.body_blocks().to_vec();if !prepend(&mut body,&prefix){body.insert(0,Block::Paragraph{content:vec![prefix]});}body
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    Choice,
    Fill,
    Solution,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewedAnswer {
    pub reviewed: bool,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Block {
    /// Export-only fragment. Nonempty height guides planning, while readers
    /// lay out its content naturally; empty fragments reserve explicit space.
    FlowBox { content: Vec<Block>, height_mm: f64, gap_before_mm: f64 },
    Paragraph { content: Vec<Inline> },
    Caption { content: Vec<Inline> },
    Formula { value: Math },
    Figure { value: Figure },
    Table { value: Table },
    AnswerSpace { lines: u8 },
    PageBreak,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableRole {
    Data,
    DataRow,
    Options,
    Calculations,
    Figures,
    Layout,
    ShortFlow,
    QuestionStack,
    FlowGrid,
}

pub(crate) fn picture_choice_panel(blocks: &[Block]) -> bool {
    matches!(blocks.split_last(), Some((Block::Table { value }, stem))
        if value.is_picture_options() && value.rows.len() == 1 && !stem.is_empty()
            && stem.iter().all(|block| matches!(block, Block::Paragraph { .. })))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub role: TableRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<Vec<Inline>>,
    pub columns_mm: Vec<f64>,
    pub rows: Vec<Vec<TableCell>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableCell {
    pub content: Vec<Block>,
    pub column_span: u16,
    pub row_span: u16,
    pub header: bool,
}

pub(crate) enum GridCell<'table> {
    Start(&'table TableCell),
    Continuation { column_span: usize },
}
impl Table {
    /// A plain calculation uses complete prompt rows and separate working bands.
    pub(crate) fn is_plain_calculation(&self)->bool{
        self.role==TableRole::Calculations&&self.caption.is_none()&&!self.rows.is_empty()
            &&self.rows.first().is_some_and(|row|row.iter().any(|cell|cell.content.iter().any(|b|matches!(b,Block::Paragraph{..}|Block::Formula{..}))))
            &&self.rows.iter().all(|row|row.iter().any(|cell|!cell.content.is_empty())
                &&row.iter().all(|cell|!cell.header&&cell.column_span==1&&cell.row_span==1
                    &&cell.content.iter().all(|b|matches!(b,Block::Paragraph{..}|Block::Formula{..}|Block::AnswerSpace{..}))))
    }
    pub(crate) fn is_text_options(&self) -> bool {
        self.role == TableRole::Options && self.rows.iter().flatten().all(|cell| {
            cell.column_span == 1 && cell.row_span == 1 && cell.content.len() <= 1
                && cell.content.iter().all(|block| matches!(block, Block::Paragraph { .. } | Block::Formula { .. }))
        })
    }

    pub(crate) fn is_picture_options(&self) -> bool {
        self.role == TableRole::Options && self.caption.is_none()
            && self.rows.iter().flatten().any(|cell| matches!(cell.content.first(), Some(Block::Figure { .. })))
            && self.rows.iter().flatten().all(|cell| matches!(cell.content.as_slice(),
                [] | [Block::Figure { .. }] | [Block::Figure { .. }, Block::Caption { .. }]))
    }

    pub(crate) fn uses_figure_rows(&self) -> bool {
        self.role == TableRole::Figures || self.is_picture_options()
    }

    pub(crate) fn table_figure_pair(&self)->bool{
        self.role==TableRole::Layout && self.rows.len()==1 && self.rows[0].len()==3
            && matches!(self.rows[0][0].content.as_slice(),[Block::Table{value}] if value.role==TableRole::Data)
            && self.rows[0][1].content.is_empty()
            && matches!(self.rows[0][2].content.as_slice(),[Block::Table{value}] if value.role==TableRole::Figures)
    }
    pub(crate) fn figure_row_height_mm<'a>(&self,cells:impl Iterator<Item=&'a [Block]>)->Option<f64>{
        if !self.uses_figure_rows(){return None;}
        cells.flat_map(|content|content.iter()).filter_map(|block|if let Block::Figure{value}=block{Some(value.height_mm)}else{None}).reduce(f64::max).filter(|height|*height>0.)
    }
    pub(crate) fn grid(&self) -> Result<Vec<Vec<GridCell<'_>>>> {
        let columns = self.columns_mm.len();
        if columns == 0
            || columns > 32
            || self.rows.is_empty()
            || self.rows.len() > 10_000
            || self
                .columns_mm
                .iter()
                .any(|width| !width.is_finite() || *width <= 0.0)
            || self.columns_mm.iter().sum::<f64>() > 175.000001
        {
            return Err(RenderError::Invalid("表格列宽或行列数量无效".into()));
        }
        let mut active = vec![None::<(usize, usize)>; columns];
        let mut result = vec![];
        for row in &self.rows {
            let mut expanded = vec![];
            let mut column = 0;
            for cell in row {
                while column < columns {
                    let Some((remaining, span)) = active[column] else {
                        break;
                    };
                    expanded.push(GridCell::Continuation { column_span: span });
                    active[column] = if remaining > 1 {
                        Some((remaining - 1, span))
                    } else {
                        None
                    };
                    column += span;
                }
                let span = cell.column_span as usize;
                if span == 0
                    || cell.row_span == 0
                    || column + span > columns
                    || active[column..column + span].iter().any(Option::is_some)
                {
                    return Err(RenderError::Invalid("表格合并单元格重叠或越界".into()));
                }
                expanded.push(GridCell::Start(cell));
                if cell.row_span > 1 {
                    active[column] = Some((cell.row_span as usize - 1, span));
                }
                column += span;
            }
            while column < columns {
                let Some((remaining, span)) = active[column] else {
                    return Err(RenderError::Invalid("表格每行须覆盖全部列".into()));
                };
                expanded.push(GridCell::Continuation { column_span: span });
                active[column] = if remaining > 1 {
                    Some((remaining - 1, span))
                } else {
                    None
                };
                column += span;
            }
            result.push(expanded);
        }
        if active.iter().any(Option::is_some) {
            return Err(RenderError::Invalid("表格纵向合并超出末行".into()));
        }
        Ok(result)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Inline {
    Text {
        text: String,
        style: TextStyle,
    },
    StyledText {
        text: String,
        formatting: TextFormatting,
    },
    Break,
    Blank {
        width_mm: f64,
    },
    AnswerSlot {
        width_mm: f64,
        fence_width_mm: f64,
        parentheses: Option<String>,
        marker_width_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        right_align: Option<AnswerAlignment>,
    },
    Formula {
        value: Math,
    },
}

/// Export-only terminal choice field. Width and fence glyphs stay independent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnswerAlignment {
    pub inset_mm: f64,
    /// Measurement estimate, not an explicit break in either output engine.
    pub new_line: bool,
    /// A shared local text column can anchor at its edge even with zero inset.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shared_column: bool,
}
fn is_false(value:&bool)->bool{!*value}
impl Default for AnswerAlignment {
    fn default()->Self{Self{inset_mm:10.5*25.4/72.*2.,new_line:false,shared_column:false}}
}
impl AnswerAlignment {
    /// Fits this line without the normal inset: follow prose without a tab.
    pub(crate) fn follows_text(self)->bool{self.inset_mm==0.&&!self.shared_column}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextFormatting {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub script: TextScript,
    pub size_pt: Option<f64>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextScript {
    #[default]
    Normal,
    Subscript,
    Superscript,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextStyle {
    #[default]
    Normal,
    Variable,
    Unit,
    Subscript,
    Superscript,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    pub png: Vec<u8>,
    pub width_mm: f64,
    pub height_mm: f64,
    pub alt: String,
}

impl ExportDocument {
    pub fn validate(&self) -> Result<()> {
        if self.questions.is_empty() || self.questions.len() > 10_000 {
            return Err(RenderError::Invalid("题目数量须为1至10000".into()));
        }
        validate_text(&self.title)?;
        validate_text(&self.generator_revision)?;
        let mut previous=None;
        for candidate in &self.auto_figures{
            if self.teacher||candidate.question>=self.questions.len()||candidate.horizontal_units==0||previous.is_some_and(|i|i>=candidate.question)
                ||!self.questions[candidate.question].allow_neighbour_flow||self.questions[candidate.question].kind==QuestionKind::Solution||self.questions[candidate.question].starts_new_page(){return Err(RenderError::Invalid("自动图组候选无效".into()));}
            previous=Some(candidate.question);
        }
        let mut previous_end=0;
        for flow in &self.short_flows {
            if self.teacher || flow.first<previous_end || flow.count==0 || flow.owner_offset>=flow.count
                || flow.first.checked_add(flow.count).is_none_or(|end|end>self.questions.len())
                || !matches!(flow.table.role,TableRole::ShortFlow|TableRole::FlowGrid)
                || self.questions[flow.first..flow.first+flow.count].iter().any(|q|q.kind==QuestionKind::Solution||!q.allow_neighbour_flow||q.starts_new_page()||q.figure_group_start||q.figure_group_end) {
                return Err(RenderError::Invalid("相邻短题共排范围无效".into()));
            }
            validate_blocks(&[Block::Table{value:flow.table.clone()}])?;
            validate_blocks(&flow.prefix)?;validate_blocks(&flow.suffix)?;
            previous_end=flow.first+flow.count;
        }
        let mut grouped = false;
        for question in &self.questions {
            if question.figure_group_start {
                if grouped {
                    return Err(RenderError::Invalid("题图共排组不能嵌套".into()));
                }
                grouped = true;
            }
            if question.figure_group_end {
                if !grouped {
                    return Err(RenderError::Invalid("题图共排组缺少起点".into()));
                }
                grouped = false;
            }
            if question.spacing_reduction>20{return Err(RenderError::Invalid("整页间距压缩不得超过20%".into()));}
            if question.trim_figure_tail&&(self.teacher||question.kind==QuestionKind::Solution||question.answer_lines>0||question.tail_policy!=TailPolicy::AutoFigures||!question.figure_group_end||!matches!(question.blocks.last(),Some(Block::Table{value})if value.role==TableRole::Figures&&value.caption.is_none())){return Err(RenderError::Invalid("仅自动短题页末共用图行可省略图注尾距".into()));}
            if question.answer_lines > 30
                || question
                    .score
                    .is_some_and(|score| !score.is_finite() || score < 0.0)
            {
                return Err(RenderError::Invalid("分值或留白行数无效".into()));
            }
            validate_blocks(&question.blocks)?;
            if let Some(answer) = &question.answer {
                validate_blocks(&answer.blocks)?;
            }
        }
        if grouped {
            return Err(RenderError::Invalid("题图共排组未结束".into()));
        }
        Ok(())
    }
}

pub(crate) fn validate_text(value: &str) -> Result<()> {
    if value.len() > 4 * 1024 * 1024
        || value.chars().any(|character| {
            !matches!(character, '\t' | '\n' | '\r')
                && ((character as u32) < 0x20 || matches!(character, '\u{fffe}' | '\u{ffff}'))
        })
    {
        return Err(RenderError::Invalid("文字过长或包含XML非法控制字符".into()));
    }
    Ok(())
}

fn validate_blocks(blocks: &[Block]) -> Result<()> {
    validate_blocks_at(blocks, 0)
}

fn validate_blocks_at(blocks: &[Block], depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(RenderError::Invalid("导出嵌套超过64层".into()));
    }
    if blocks.len() > 100_000 {
        return Err(RenderError::Invalid("导出块数量过多".into()));
    }
    for block in blocks {
        match block {
            Block::FlowBox{content,height_mm,gap_before_mm}=>{
                if !height_mm.is_finite()||*height_mm<=0.||*height_mm>265.||!gap_before_mm.is_finite()||!(0. ..=10.).contains(gap_before_mm) {
                    return Err(RenderError::Invalid("打印正文片段高度无效".into()));
                }
                validate_blocks_at(content,depth+1)?;
            }
            Block::Paragraph { content } | Block::Caption { content } => {
                for inline in content {
                    match inline {
                        Inline::Text { text, .. } => validate_text(text)?,
                        Inline::StyledText { text, formatting } => {
                            validate_text(text)?;
                            if formatting.size_pt.is_some_and(|size| {
                                !size.is_finite() || !(4.0..=72.0).contains(&size)
                            }) {
                                return Err(RenderError::Invalid("正文文字尺寸无效".into()));
                            }
                        }
                        Inline::Break => {}
                        Inline::Blank { width_mm } => {
                            if !width_mm.is_finite() || *width_mm <= 0. || *width_mm > 175. {
                                return Err(RenderError::Invalid("填空宽度无效".into()));
                            }
                        }
                        Inline::AnswerSlot{width_mm,fence_width_mm,parentheses,marker_width_mm,right_align}=>{
                            if !width_mm.is_finite()||*width_mm<=0.||*width_mm>175.
                                ||!fence_width_mm.is_finite()||*fence_width_mm<0.||width_mm+fence_width_mm>175.
                                ||!marker_width_mm.is_finite()||*marker_width_mm<0.||marker_width_mm>width_mm
                                ||parentheses.as_deref().is_some_and(|s|!["()","（）"].contains(&s)) {
                                return Err(RenderError::Invalid("答题空位尺寸或括号无效".into()));
                            }
                            if right_align.is_some_and(|a|parentheses.is_none()||!a.inset_mm.is_finite()||!(0. ..=AnswerAlignment::default().inset_mm).contains(&a.inset_mm)){
                                return Err(RenderError::Invalid("答题括号右对齐参数无效".into()));
                            }
                        }
                        Inline::Formula { value } => value.validate(0)?,
                    }
                }
            }
            Block::Formula { value } => value.validate(0)?,
            Block::Figure { value } => {
                if !value.width_mm.is_finite()
                    || !value.height_mm.is_finite()
                    || value.width_mm <= 0.0
                    || value.width_mm > 175.0
                    || value.height_mm <= 0.0
                    || value.height_mm > 235.0
                {
                    return Err(RenderError::Invalid("原型题图尺寸超出纸面范围".into()));
                }
                validate_text(&value.alt)?;
                if value.png.len() > 32 * 1024 * 1024 {
                    return Err(RenderError::Invalid("原型题图超过32MiB".into()));
                }
                let reader = image::ImageReader::with_format(
                    std::io::Cursor::new(&value.png),
                    image::ImageFormat::Png,
                );
                let (width, height) = reader.into_dimensions()?;
                if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 16_777_216 {
                    return Err(RenderError::Invalid("原型题图像素数超限".into()));
                }
                image::load_from_memory_with_format(&value.png, image::ImageFormat::Png)?;
            }
            Block::Table { value } => {
                value.grid()?;
                if let Some(content) = &value.caption {
                    validate_blocks_at(&[Block::Paragraph { content: content.clone() }], depth + 1)?;
                }
                for row in &value.rows {
                    for cell in row {
                        validate_blocks_at(&cell.content, depth + 1)?;
                    }
                }
            }
            Block::AnswerSpace { lines } => {
                if *lines > 30 {
                    return Err(RenderError::Invalid("答题空行数超出范围".into()));
                }
            }
            Block::PageBreak => {}
        }
    }
    Ok(())
}
