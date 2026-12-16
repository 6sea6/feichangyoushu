use crate::{Math, PrintLayoutSpec, PrintMode, RenderError, Result, layout_spec::f64_bits};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fmt,
    ops::Deref,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportDocument {
    pub title: String,
    pub generator_revision: String,
    #[serde(default)]
    pub mode: PrintMode,
    pub questions: Vec<ExportQuestion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answer_appendix: Vec<Block>,
    /// Independent spacing reduction for the tear-off appendix section (0..=max_reduction).
    #[serde(default)]
    pub answer_appendix_spacing_reduction: u8,
    /// Physical print groups only; saved question content remains independent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub short_flows: Vec<ShortQuestionFlow>,
    /// Deferred automatic choices; absent in old render models and saved packages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_figures: Vec<AutoFigure>,
    /// Export-only automatic working budget retained for final reader-aware layout.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_solutions: Vec<AutoSolution>,
    /// Export-only drawing-on-figure answer blocks with page-preserving minimums.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_figure_answers: Vec<OnFigureAnswer>,
    /// Export-only single-figure short questions eligible for own-stem right placement in `InlineFull`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inline_short_single_figures: Vec<usize>,
    #[serde(default)]
    pub figure_choices_done: bool,
    /// Single source of paper geometry and layout rules; omitted in JSON when standard A4.
    #[serde(default, skip_serializing_if = "PrintLayoutSpec::is_standard_a4")]
    pub layout_spec: PrintLayoutSpec,
}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct AutoFigure{pub question:usize,pub horizontal_units:usize}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct AutoSolution{pub question:usize,pub target_lines:u8,pub logical_columns:usize}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub struct OnFigureAnswer{pub question:usize,pub min_top_mm:f64,pub min_bottom_mm:f64,pub min_width_mm:f64}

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_number: Option<usize>,
    #[serde(default)]
    pub number_embedded: bool,
    pub kind: QuestionKind,
    pub score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_heading: Option<String>,
    pub blocks: Vec<Block>,
    pub answer_lines: u8,
    /// True only when `answer_lines` came from automatic export space calculation
    /// (not manually specified per question or via `space_mode="manual"`).
    #[serde(default)]
    pub auto_answer_lines: bool,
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
    /// Extra height for existing writing lines, including calculation cells on an underfilled sheet.
    #[serde(default)]
    pub extra_working_line_percent: u8,
    /// Additional space above an ordinary question, in whole typographic points.
    #[serde(default)]
    pub extra_leading_pt: u8,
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
    /// The measured reading body fits a fresh sheet in the selected output profile.
    /// Working lines appended after the body paginate independently.
    #[serde(default)]
    pub keep_question_body: bool,
    /// Bind the final question's automatic trailing working lines to its body
    /// when near a page boundary so slight reader drift cannot emit a blank final page.
    #[serde(default)]
    pub keep_trailing_answer_space: bool,
    /// Export-only pagination decision: allow a multi-row calculation or
    /// multi-section long question to break at safe semantic segment boundaries
    /// instead of locking the entire reading body onto one sheet.
    #[serde(default)]
    pub allow_body_split: bool,
}

pub(crate) fn contains_page_break(body: &[Block]) -> bool {
    body.iter().any(|block| match block {
        Block::PageBreak => true,
        Block::Table { value } => value.rows.iter().flatten().any(|c| contains_page_break(&c.content)),
        Block::FlowBox { content, .. } => contains_page_break(content),
        _ => false,
    })
}

/// Terminal working lines are free to cross a page boundary after the reading body.
pub(crate) fn split_working_tail(body: &[Block]) -> (&[Block], &[Block]) {
    let end = body.iter().rposition(|block| !matches!(block, Block::AnswerSpace { .. }))
        .map_or(0, |last| last + 1);
    body.split_at(end)
}

impl ExportQuestion {
    pub(crate) fn working_line_height(&self, natural_mm: f64) -> f64 {
        natural_mm * (1. + f64::from(self.extra_working_line_percent) / 100.)
    }

    pub(crate) fn working_line_count(&self, inline_teacher: bool) -> usize {
        let (_, tail) = split_working_tail(self.body_blocks());
        let explicit = tail.iter().map(|block| match block {
            Block::AnswerSpace { lines } => usize::from(*lines),
            _ => 0,
        }).sum::<usize>();
        explicit + if !inline_teacher && self.kind == QuestionKind::Solution { usize::from(self.answer_lines) } else { 0 }
    }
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
        let effective=self.display_number.unwrap_or(number);
        let prefix=Inline::StyledText{text:format!("{effective}. {}",self.score.map_or(String::new(),|score|format!("（{score}分）"))),formatting:TextFormatting{bold:true,..Default::default()}};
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
    #[serde(default)]
    pub pending: bool,
    #[serde(default)]
    pub spacing_reduction: u8,
    pub blocks: Vec<Block>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Block {
    /// Export-only fragment. Nonempty height guides planning, while readers
    /// lay out its content naturally; empty fragments reserve explicit space.
    FlowBox { content: Vec<Block>, height_mm: f64, gap_before_mm: f64 },
    Paragraph { content: Vec<Inline> },
    /// Semantic left-indented calculation step inside a solution (defaults to 2em;
    /// `indent_mm` holds optional measured anchor-equals alignment offset).
    CalcStep {
        content: Vec<Inline>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indent_mm: Option<f64>,
    },
    AnswerHeading {
        content: Vec<Inline>,
        #[serde(default = "default_true")]
        keep_next: bool,
    },
    /// Semantic answer-key paragraph (kept with the first solution block when `keep_next` is true).
    AnswerKey {
        content: Vec<Inline>,
        #[serde(default)]
        keep_next: bool,
    },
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
                &&row.iter().map(|c|usize::from(c.column_span)).sum::<usize>()==self.columns_mm.len()
                &&row.iter().all(|cell|!cell.header&&cell.column_span>=1&&cell.row_span==1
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
        self.grid_with_max_width(f64::INFINITY)
    }

    pub(crate) fn grid_with_max_width(&self, max_width_mm: f64) -> Result<Vec<Vec<GridCell<'_>>>> {
        let columns = self.columns_mm.len();
        if columns == 0
            || columns > 32
            || self.rows.is_empty()
            || self.rows.len() > 10_000
            || self
                .columns_mm
                .iter()
                .any(|width| !width.is_finite() || *width <= 0.0)
            || self.columns_mm.iter().sum::<f64>() > max_width_mm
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
    /// Optional explicit right-edge anchor width (mm from paragraph left) when a
    /// choice stem in a local-flow prefix shares the narrow band's bracket axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_width_mm: Option<f64>,
}
fn is_false(value: &bool) -> bool {
    !*value
}
impl Default for AnswerAlignment {
    fn default() -> Self {
        Self {
            inset_mm: 10.5 * 25.4 / 72. * 2.,
            new_line: false,
            shared_column: false,
            column_width_mm: None,
        }
    }
}
impl AnswerAlignment {
    /// Fits this line without the normal inset: follow prose without a tab.
    pub(crate) fn follows_text(self) -> bool {
        self.inset_mm == 0. && !self.shared_column
    }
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

/// Zero-copy reference-counted PNG payload with precomputed SHA-256 digest and
/// one-time format/dimension validation cache. Serializes transparently as `Vec<u8>`.
#[derive(Clone)]
pub struct PngBytes {
    bytes: Arc<[u8]>,
    sha256: [u8; 32],
    png_valid: Arc<OnceLock<()>>,
}

impl PngBytes {
    pub fn new(bytes: impl Into<Arc<[u8]>>) -> Self {
        let bytes: Arc<[u8]> = bytes.into();
        let sha256 = Sha256::digest(&bytes).into();
        Self {
            bytes,
            sha256,
            png_valid: Arc::new(OnceLock::new()),
        }
    }

    pub fn from_arc_with_sha256(bytes: Arc<[u8]>, sha256: [u8; 32]) -> Self {
        Self {
            bytes,
            sha256,
            png_valid: Arc::new(OnceLock::new()),
        }
    }

    /// Construct a `PngBytes` already pixel-verified by the caller (e.g., workspace export
    /// cache or freshly encoded PNG) so `ExportDocument::validate` avoids a redundant second decode.
    pub fn from_verified_arc_with_sha256(bytes: Arc<[u8]>, sha256: [u8; 32]) -> Self {
        let valid = Arc::new(OnceLock::new());
        let _ = valid.set(());
        Self {
            bytes,
            sha256,
            png_valid: valid,
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes
    }

    #[inline]
    pub fn sha256(&self) -> &[u8; 32] {
        &self.sha256
    }

    #[inline]
    pub fn sha256_hex(&self) -> String {
        hex::encode(self.sha256)
    }

    #[inline]
    pub(crate) fn arc_ptr(&self) -> *const u8 {
        self.bytes.as_ptr()
    }

    pub fn push(&mut self, byte: u8) {
        let mut owned = self.bytes.to_vec();
        owned.push(byte);
        *self = Self::new(owned);
    }

    pub(crate) fn validate_png(&self) -> Result<()> {
        if self.bytes.len() > 32 * 1024 * 1024 {
            return Err(RenderError::Invalid("原型题图超过32MiB".into()));
        }
        if self.png_valid.get().is_some() {
            return Ok(());
        }
        let reader = image::ImageReader::with_format(
            std::io::Cursor::new(self.as_slice()),
            image::ImageFormat::Png,
        );
        let (width, height) = reader.into_dimensions()?;
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 16_777_216 {
            return Err(RenderError::Invalid("原型题图像素数超限".into()));
        }
        image::load_from_memory_with_format(self.as_slice(), image::ImageFormat::Png)?;
        let _ = self.png_valid.set(());
        Ok(())
    }
}

impl Default for PngBytes {
    fn default() -> Self {
        Self::new(Arc::<[u8]>::from(&[][..]))
    }
}

impl fmt::Debug for PngBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PngBytes")
            .field("len", &self.bytes.len())
            .field("sha256", &hex::encode(&self.sha256[..8]))
            .finish()
    }
}

impl Deref for PngBytes {
    type Target = [u8];
    #[inline]
    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

impl AsRef<[u8]> for PngBytes {
    #[inline]
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

impl PartialEq for PngBytes {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.bytes, &other.bytes)
            || (self.sha256 == other.sha256
                && self.bytes.len() == other.bytes.len()
                && self.bytes == other.bytes)
    }
}

impl Eq for PngBytes {}

impl PartialEq<Vec<u8>> for PngBytes {
    #[inline]
    fn eq(&self, other: &Vec<u8>) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl PartialEq<PngBytes> for Vec<u8> {
    #[inline]
    fn eq(&self, other: &PngBytes) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl PartialEq<[u8]> for PngBytes {
    #[inline]
    fn eq(&self, other: &[u8]) -> bool {
        self.as_slice() == other
    }
}

impl PartialEq<&[u8]> for PngBytes {
    #[inline]
    fn eq(&self, other: &&[u8]) -> bool {
        self.as_slice() == *other
    }
}

impl From<Vec<u8>> for PngBytes {
    fn from(value: Vec<u8>) -> Self {
        Self::new(Arc::<[u8]>::from(value))
    }
}

impl From<&[u8]> for PngBytes {
    fn from(value: &[u8]) -> Self {
        Self::new(Arc::<[u8]>::from(value))
    }
}

impl From<Arc<[u8]>> for PngBytes {
    fn from(value: Arc<[u8]>) -> Self {
        Self::new(value)
    }
}

impl From<PngBytes> for Vec<u8> {
    fn from(value: PngBytes) -> Self {
        value.bytes.to_vec()
    }
}

impl Serialize for PngBytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.as_slice().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for PngBytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let bytes = Vec::<u8>::deserialize(deserializer)?;
        Ok(Self::from(bytes))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Figure {
    pub png: PngBytes,
    pub width_mm: f64,
    pub height_mm: f64,
    pub alt: String,
}

impl ExportDocument {
    pub fn includes_answers(&self) -> bool {
        self.mode.includes_answers()
    }

    pub fn inline_teacher(&self) -> bool {
        self.mode.inline_teacher()
    }

    pub fn has_appendix(&self) -> bool {
        self.mode.has_appendix()
    }

    pub fn student_front(&self) -> bool {
        self.mode.student_front()
    }

    pub fn validate(&self) -> Result<()> {
        self.layout_spec.validate()?;
        if self.questions.is_empty() || self.questions.len() > 10_000 {
            return Err(RenderError::Invalid("题目数量须为1至10000".into()));
        }
        validate_text(&self.title)?;
        validate_text(&self.generator_revision)?;
        let mut previous = None;
        for c in &self.auto_solutions {
            if self.inline_teacher()
                || c.question >= self.questions.len()
                || self.questions[c.question].kind != QuestionKind::Solution
                || c.target_lines > 30
                || !(1..=16).contains(&c.logical_columns)
            {
                return Err(RenderError::Invalid("自动大题预算无效".into()));
            }
        }
        for c in &self.on_figure_answers {
            if self.inline_teacher()
                || c.question >= self.questions.len()
                || !c.min_top_mm.is_finite()
                || c.min_top_mm < 0.
                || !c.min_bottom_mm.is_finite()
                || c.min_bottom_mm < 0.
                || !c.min_width_mm.is_finite()
                || c.min_width_mm <= 0.
            {
                return Err(RenderError::Invalid("图上作答底图参数无效".into()));
            }
        }
        for candidate in &self.auto_figures {
            if self.inline_teacher()
                || candidate.question >= self.questions.len()
                || candidate.horizontal_units == 0
                || previous.is_some_and(|i| i >= candidate.question)
                || !self.questions[candidate.question].allow_neighbour_flow
                || self.questions[candidate.question].kind == QuestionKind::Solution
                || self.questions[candidate.question].starts_new_page()
            {
                return Err(RenderError::Invalid("自动图组候选无效".into()));
            }
            previous = Some(candidate.question);
        }
        let mut previous_end = 0;
        for flow in &self.short_flows {
            if self.inline_teacher()
                || flow.first < previous_end
                || flow.count == 0
                || flow.owner_offset >= flow.count
                || flow
                    .first
                    .checked_add(flow.count)
                    .is_none_or(|end| end > self.questions.len())
                || !matches!(flow.table.role, TableRole::ShortFlow | TableRole::FlowGrid)
                || self.questions[flow.first..flow.first + flow.count]
                    .iter()
                    .any(|q| {
                        q.kind == QuestionKind::Solution
                            || !q.allow_neighbour_flow
                            || q.starts_new_page()
                            || q.figure_group_start
                            || q.figure_group_end
                    })
            {
                return Err(RenderError::Invalid("相邻短题共排范围无效".into()));
            }
            validate_blocks(&[Block::Table {
                value: flow.table.clone(),
            }], &self.layout_spec)?;
            validate_blocks(&flow.prefix, &self.layout_spec)?;
            validate_blocks(&flow.suffix, &self.layout_spec)?;
            previous_end = flow.first + flow.count;
        }
        let mut grouped = false;
        let max_reduction = self.layout_spec.max_spacing_reduction_pct;
        if self.answer_appendix_spacing_reduction > max_reduction {
            return Err(RenderError::Invalid(format!(
                "答案附录间距压缩不得超过{max_reduction}%"
            )));
        }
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
            if question.extra_working_line_percent > 50 || question.extra_leading_pt > 4 {
                return Err(RenderError::Invalid("页尾作答行和题间距超出舒展上限".into()));
            }
            if question.spacing_reduction > max_reduction {
                return Err(RenderError::Invalid(format!(
                    "整页间距压缩不得超过{max_reduction}%"
                )));
            }
            if question.trim_figure_tail
                && (self.inline_teacher()
                    || question.kind == QuestionKind::Solution
                    || question.answer_lines > 0
                    || question.tail_policy != TailPolicy::AutoFigures
                    || !question.figure_group_end
                    || !matches!(question.blocks.last(), Some(Block::Table { value }) if value.role == TableRole::Figures && value.caption.is_none()))
            {
                return Err(RenderError::Invalid(
                    "仅自动短题页末共用图行可省略图注尾距".into(),
                ));
            }
            if question.answer_lines > 30
                || question
                    .score
                    .is_some_and(|score| !score.is_finite() || score < 0.0)
            {
                return Err(RenderError::Invalid("分值或留白行数无效".into()));
            }
            validate_blocks(&question.blocks, &self.layout_spec)?;
            if let Some(answer) = &question.answer {
                if answer.spacing_reduction > max_reduction {
                    return Err(RenderError::Invalid(format!(
                        "题下答案间距压缩不得超过{max_reduction}%"
                    )));
                }
                validate_blocks(&answer.blocks, &self.layout_spec)?;
            }
        }
        if grouped {
            return Err(RenderError::Invalid("题图共排组未结束".into()));
        }
        validate_blocks(&self.answer_appendix, &self.layout_spec)?;
        for &q_idx in &self.inline_short_single_figures {
            if !self.inline_teacher() || q_idx >= self.questions.len() {
                return Err(RenderError::Invalid("题下详析短题单图索引无效".into()));
            }
        }
        Ok(())
    }

    pub(crate) fn write_layout_hash(&self, hash: &mut Sha256) {
        hash_str(hash, &self.title);
        hash_str(hash, &self.generator_revision);
        hash.update([
            self.mode as u8,
            u8::from(self.figure_choices_done),
            self.answer_appendix_spacing_reduction,
        ]);
        hash_blocks(hash, &self.answer_appendix);
        self.layout_spec.write_layout_hash(hash);
        hash.update((self.questions.len() as u64).to_le_bytes());
        for q in &self.questions {
            hash_str(hash, &q.stable_id);
            hash_str(hash, &q.original_number);
            hash_str(hash, q.section_heading.as_deref().unwrap_or(""));
            hash_str(hash, &q.flow_context);
            hash.update([
                u8::from(q.number_embedded),
                q.kind as u8,
                q.answer_lines,
                u8::from(q.auto_answer_lines),
                u8::from(q.figure_group_start),
                u8::from(q.figure_group_end),
                u8::from(q.keep_figure_group),
                u8::from(q.trim_figure_tail),
                u8::from(q.compact_spacing),
                q.spacing_reduction,
                q.extra_leading_pt,
                q.extra_working_line_percent,
                u8::from(q.tight_line_spacing),
                u8::from(q.allow_neighbour_flow),
                q.tail_policy as u8,
                u8::from(q.keep_short_intro),
                u8::from(q.keep_question_body),
                u8::from(q.keep_trailing_answer_space),
                u8::from(q.allow_body_split),
                u8::from(q.score.is_some()),
            ]);
            if let Some(score) = q.score {
                hash.update(f64_bits(score).to_le_bytes());
            }
            hash_blocks(hash, &q.blocks);
            hash.update([u8::from(q.answer.is_some())]);
            if let Some(answer) = &q.answer {
                hash.update([
                    u8::from(answer.reviewed),
                    u8::from(answer.pending),
                    answer.spacing_reduction,
                ]);
                hash_blocks(hash, &answer.blocks);
            }
        }
        hash.update((self.short_flows.len() as u64).to_le_bytes());
        for flow in &self.short_flows {
            for n in [
                flow.first,
                flow.count,
                flow.owner_offset,
                flow.borrowed_above,
                flow.borrowed_below,
            ] {
                hash.update((n as u64).to_le_bytes());
            }
            hash.update([u8::from(flow.existing_space)]);
            hash_table(hash, &flow.table);
            hash_blocks(hash, &flow.prefix);
            hash_blocks(hash, &flow.suffix);
        }
        hash.update((self.auto_figures.len() as u64).to_le_bytes());
        for auto in &self.auto_figures {
            hash.update((auto.question as u64).to_le_bytes());
            hash.update((auto.horizontal_units as u64).to_le_bytes());
        }
        hash.update((self.auto_solutions.len() as u64).to_le_bytes());
        for auto in &self.auto_solutions {
            hash.update((auto.question as u64).to_le_bytes());
            hash.update([auto.target_lines]);
            hash.update((auto.logical_columns as u64).to_le_bytes());
        }
        hash.update((self.on_figure_answers.len() as u64).to_le_bytes());
        for on_fig in &self.on_figure_answers {
            hash.update((on_fig.question as u64).to_le_bytes());
            hash.update(f64_bits(on_fig.min_top_mm).to_le_bytes());
            hash.update(f64_bits(on_fig.min_bottom_mm).to_le_bytes());
            hash.update(f64_bits(on_fig.min_width_mm).to_le_bytes());
        }
        hash.update((self.inline_short_single_figures.len() as u64).to_le_bytes());
        for &q_idx in &self.inline_short_single_figures {
            hash.update((q_idx as u64).to_le_bytes());
        }
    }

    pub(crate) fn estimated_bytes(&self) -> usize {
        let mut seen_pngs = HashSet::new();
        let mut total = std::mem::size_of::<Self>()
            + self.title.len()
            + self.generator_revision.len()
            + self.questions.len() * std::mem::size_of::<ExportQuestion>()
            + self.short_flows.len() * std::mem::size_of::<ShortQuestionFlow>();
        total += blocks_bytes(&self.answer_appendix, &mut seen_pngs);
        for q in &self.questions {
            total += q.stable_id.len() + q.original_number.len() + q.flow_context.len();
            total += blocks_bytes(&q.blocks, &mut seen_pngs);
            if let Some(answer) = &q.answer {
                total += blocks_bytes(&answer.blocks, &mut seen_pngs);
            }
        }
        for flow in &self.short_flows {
            total += blocks_bytes(&flow.prefix, &mut seen_pngs)
                + blocks_bytes(&flow.suffix, &mut seen_pngs);
            for cell in flow.table.rows.iter().flatten() {
                total += blocks_bytes(&cell.content, &mut seen_pngs);
            }
        }
        total
    }

    pub fn visit_figures_mut(&mut self, mut visit: impl FnMut(&mut Figure)) {
        fn walk_blocks(blocks: &mut [Block], visit: &mut impl FnMut(&mut Figure)) {
            for block in blocks {
                match block {
                    Block::Figure { value } => visit(value),
                    Block::FlowBox { content, .. } => walk_blocks(content, visit),
                    Block::Table { value } => {
                        for cell in value.rows.iter_mut().flatten() {
                            walk_blocks(&mut cell.content, visit);
                        }
                    }
                    _ => {}
                }
            }
        }
        walk_blocks(&mut self.answer_appendix, &mut visit);
        for q in &mut self.questions {
            walk_blocks(&mut q.blocks, &mut visit);
            if let Some(answer) = &mut q.answer {
                walk_blocks(&mut answer.blocks, &mut visit);
            }
        }
        for flow in &mut self.short_flows {
            walk_blocks(&mut flow.prefix, &mut visit);
            walk_blocks(&mut flow.suffix, &mut visit);
            for cell in flow.table.rows.iter_mut().flatten() {
                walk_blocks(&mut cell.content, &mut visit);
            }
        }
    }
}

fn hash_str(hash: &mut Sha256, s: &str) {
    hash.update((s.len() as u64).to_le_bytes());
    hash.update(s.as_bytes());
}

pub(crate) fn hash_blocks(hash: &mut Sha256, blocks: &[Block]) {
    hash.update((blocks.len() as u64).to_le_bytes());
    for block in blocks {
        match block {
            Block::FlowBox {
                content,
                height_mm,
                gap_before_mm,
            } => {
                hash.update([0]);
                hash.update(f64_bits(*height_mm).to_le_bytes());
                hash.update(f64_bits(*gap_before_mm).to_le_bytes());
                hash_blocks(hash, content);
            }
            Block::Paragraph { content } => {
                hash.update([1]);
                hash_inlines(hash, content);
            }
            Block::CalcStep { content, indent_mm } => {
                hash.update([9]);
                if let Some(mm) = indent_mm {
                    hash.update([1]);
                    hash.update(mm.to_bits().to_le_bytes());
                } else {
                    hash.update([0]);
                }
                hash_inlines(hash, content);
            }
            Block::AnswerHeading { content, keep_next } => {
                hash.update([8, u8::from(*keep_next)]);
                hash_inlines(hash, content);
            }
            Block::AnswerKey { content, keep_next } => {
                hash.update([10, u8::from(*keep_next)]);
                hash_inlines(hash, content);
            }
            Block::Caption { content } => {
                hash.update([2]);
                hash_inlines(hash, content);
            }
            Block::Formula { value } => {
                hash.update([3]);
                value.write_layout_hash(hash);
            }
            Block::Figure { value } => {
                hash.update([4]);
                hash.update(f64_bits(value.width_mm).to_le_bytes());
                hash.update(f64_bits(value.height_mm).to_le_bytes());
                hash_str(hash, &value.alt);
                hash.update((value.png.len() as u64).to_le_bytes());
                hash.update(value.png.sha256());
            }
            Block::Table { value } => {
                hash.update([5]);
                hash_table(hash, value);
            }
            Block::AnswerSpace { lines } => {
                hash.update([6, *lines]);
            }
            Block::PageBreak => {
                hash.update([7]);
            }
        }
    }
}

pub(crate) fn hash_table(hash: &mut Sha256, table: &Table) {
    hash.update([table.role as u8, u8::from(table.caption.is_some())]);
    if let Some(caption) = &table.caption {
        hash_inlines(hash, caption);
    }
    hash.update((table.columns_mm.len() as u64).to_le_bytes());
    for col in &table.columns_mm {
        hash.update(f64_bits(*col).to_le_bytes());
    }
    hash.update((table.rows.len() as u64).to_le_bytes());
    for row in &table.rows {
        hash.update((row.len() as u64).to_le_bytes());
        for cell in row {
            hash.update(cell.column_span.to_le_bytes());
            hash.update(cell.row_span.to_le_bytes());
            hash.update([u8::from(cell.header)]);
            hash_blocks(hash, &cell.content);
        }
    }
}

fn hash_inlines(hash: &mut Sha256, inlines: &[Inline]) {
    hash.update((inlines.len() as u64).to_le_bytes());
    for inline in inlines {
        match inline {
            Inline::Text { text, style } => {
                hash.update([0, *style as u8]);
                hash_str(hash, text);
            }
            Inline::StyledText { text, formatting } => {
                hash.update([
                    1,
                    u8::from(formatting.bold),
                    u8::from(formatting.italic),
                    u8::from(formatting.underline),
                    formatting.script as u8,
                    u8::from(formatting.size_pt.is_some()),
                ]);
                if let Some(size) = formatting.size_pt {
                    hash.update(f64_bits(size).to_le_bytes());
                }
                hash_str(hash, text);
            }
            Inline::Break => hash.update([2]),
            Inline::Blank { width_mm } => {
                hash.update([3]);
                hash.update(f64_bits(*width_mm).to_le_bytes());
            }
            Inline::AnswerSlot {
                width_mm,
                fence_width_mm,
                parentheses,
                marker_width_mm,
                right_align,
            } => {
                hash.update([4, u8::from(parentheses.is_some()), u8::from(right_align.is_some())]);
                hash.update(f64_bits(*width_mm).to_le_bytes());
                hash.update(f64_bits(*fence_width_mm).to_le_bytes());
                hash.update(f64_bits(*marker_width_mm).to_le_bytes());
                if let Some(p) = parentheses {
                    hash_str(hash, p);
                }
                if let Some(align) = right_align {
                    hash.update(f64_bits(align.inset_mm).to_le_bytes());
                    hash.update([u8::from(align.new_line), u8::from(align.shared_column)]);
                }
            }
            Inline::Formula { value } => {
                hash.update([5]);
                value.write_layout_hash(hash);
            }
        }
    }
}

fn blocks_bytes(blocks: &[Block], seen_pngs: &mut HashSet<usize>) -> usize {
    let mut bytes = std::mem::size_of_val(blocks);
    for block in blocks {
        match block {
            Block::FlowBox { content, .. } => bytes += blocks_bytes(content, seen_pngs),
            Block::Paragraph { content }
            | Block::CalcStep { content, .. }
            | Block::AnswerHeading { content, .. }
            | Block::AnswerKey { content, .. }
            | Block::Caption { content } => {
                bytes += std::mem::size_of_val(content.as_slice());
                for item in content {
                    if let Inline::Text { text, .. } | Inline::StyledText { text, .. } = item {
                        bytes += text.len();
                    }
                }
            }
            Block::Figure { value } => {
                bytes += value.alt.len();
                if seen_pngs.insert(value.png.arc_ptr() as usize) {
                    bytes += value.png.len();
                }
            }
            Block::Table { value } => {
                bytes += std::mem::size_of_val(value.columns_mm.as_slice());
                for cell in value.rows.iter().flatten() {
                    bytes += blocks_bytes(&cell.content, seen_pngs);
                }
            }
            _ => {}
        }
    }
    bytes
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

fn validate_blocks(blocks: &[Block], spec: &PrintLayoutSpec) -> Result<()> {
    validate_blocks_at(blocks, 0, spec)
}

fn validate_blocks_at(blocks: &[Block], depth: usize, spec: &PrintLayoutSpec) -> Result<()> {
    if depth > 64 {
        return Err(RenderError::Invalid("导出嵌套超过64层".into()));
    }
    if blocks.len() > 100_000 {
        return Err(RenderError::Invalid("导出块数量过多".into()));
    }
    let body_width = spec.body_width_mm();
    let usable_height = spec.usable_height_mm();
    let max_figure_height = spec.max_figure_height_mm();
    for block in blocks {
        match block {
            Block::FlowBox {
                content,
                height_mm,
                gap_before_mm,
            } => {
                if !height_mm.is_finite()
                    || *height_mm <= 0.
                    || *height_mm > usable_height
                    || !gap_before_mm.is_finite()
                    || !(0. ..=10.).contains(gap_before_mm)
                {
                    return Err(RenderError::Invalid("打印正文片段高度无效".into()));
                }
                validate_blocks_at(content, depth + 1, spec)?;
            }
            Block::Paragraph { content }
            | Block::CalcStep { content, .. }
            | Block::AnswerHeading { content, .. }
            | Block::AnswerKey { content, .. }
            | Block::Caption { content } => {
                if let Block::CalcStep { indent_mm: Some(mm), .. } = block
                    && (!mm.is_finite() || *mm < 0.0 || *mm > body_width)
                {
                    return Err(RenderError::Invalid("递等式缩进偏移无效".into()));
                }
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
                            if !width_mm.is_finite() || *width_mm <= 0. || *width_mm > body_width {
                                return Err(RenderError::Invalid("填空宽度无效".into()));
                            }
                        }
                        Inline::AnswerSlot {
                            width_mm,
                            fence_width_mm,
                            parentheses,
                            marker_width_mm,
                            right_align,
                        } => {
                            if !width_mm.is_finite()
                                || *width_mm <= 0.
                                || *width_mm > body_width
                                || !fence_width_mm.is_finite()
                                || *fence_width_mm < 0.
                                || width_mm + fence_width_mm > body_width
                                || !marker_width_mm.is_finite()
                                || *marker_width_mm < 0.
                                || marker_width_mm > width_mm
                                || parentheses
                                    .as_deref()
                                    .is_some_and(|s| !["()", "（）"].contains(&s))
                            {
                                return Err(RenderError::Invalid("答题空位尺寸或括号无效".into()));
                            }
                            if right_align.is_some_and(|a| {
                                parentheses.is_none()
                                    || !a.inset_mm.is_finite()
                                    || !(0. ..=AnswerAlignment::default().inset_mm)
                                        .contains(&a.inset_mm)
                            }) {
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
                    || value.width_mm > body_width
                    || value.height_mm <= 0.0
                    || value.height_mm > max_figure_height
                {
                    return Err(RenderError::Invalid("原型题图尺寸超出纸面范围".into()));
                }
                validate_text(&value.alt)?;
                value.png.validate_png()?;
            }
            Block::Table { value } => {
                value.grid_with_max_width(body_width + 0.000001)?;
                if let Some(content) = &value.caption {
                    validate_blocks_at(
                        &[Block::Paragraph {
                            content: content.clone(),
                        }],
                        depth + 1,
                        spec,
                    )?;
                }
                for row in &value.rows {
                    for cell in row {
                        validate_blocks_at(&cell.content, depth + 1, spec)?;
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
