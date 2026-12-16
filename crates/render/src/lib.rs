mod docx;
mod adapter;
mod answer;
mod answer_figures;
mod anatomy;
pub mod asset_normalize;
mod box_contract;
mod course_assets;
pub mod classroom;
mod fonts;
mod html;
pub mod latex;
mod layout_spec;
mod math;
mod model;
mod layout_engine;
mod page_fit;
mod rules;
mod answer_alignment;
mod calc_alignment;
mod solution_intro;
#[path="flow_regions.rs"] mod short_flow;
mod original_pdf;
mod pdf;
mod sample;
mod svg;
mod xml;

pub use docx::{stream_docx, docx_bytes, docx_bytes_with_fonts, write_docx, write_docx_with_fonts};
pub use asset_normalize::{
    DEFAULT_LINEART_COLORS, DEFAULT_PHOTO_WEBP_QUALITY, LossyWebpEncoder, NormalizationRoute,
    NormalizedAsset, SvgOptimizer, is_lossy_webp, normalize_question_asset,
    normalize_question_asset_with_encoders, normalize_question_asset_with_webp,
};
pub use course_assets::{CourseAssetExpectation, CourseAssetKind, ValidatedCourseAsset, validate_course_asset, validate_workspace_asset, validate_workspace_asset_export, validate_workspace_asset_serving, prepare_course_asset, inspect_course_asset};
pub use fonts::{ExportFonts, FontFace, relation_glyph};
pub use html::{print_html, print_html_with_fonts, print_html_with_vectors};
pub use layout_spec::PrintLayoutSpec;
pub use page_fit::measured_group_trials;
pub use page_fit::{fit_print_pages,fit_print_pages_for_output,fit_print_pages_for_output_with_progress,LayoutProgress};
pub use layout_engine::{LayoutEngine, LayoutReportLevel, LAYOUT_ENGINE_REVISION};
pub use math::{Math, MathStyle, MathTokenKind, OperatorForm, parse_mathml, validate_formula_html};
pub use math_bank_core::export_input::PrintMode;
pub use model::{
    AnswerAlignment, AutoFigure, AutoSolution, Block, ExportDocument, ExportQuestion, Figure, Inline, OnFigureAnswer, PngBytes, QuestionKind, ReviewedAnswer, ShortQuestionFlow, TailPolicy, TextStyle, Table, TableCell, TableRole,TextFormatting,TextScript,
};
pub use original_pdf::{PDFIUM_DLL_SHA256, PdfiumWorker, ValidatedOriginalPdf};
pub use pdf::{
    KNOWN_SKIA_SRGB_SHA256, PdfPostprocessReport, add_page_numbers, add_page_numbers_with_report,
};
pub use sample::{prototype_document, prototype_print_html};
pub use svg::{svg_pdf_placeholder_png, svg_to_png, svg_to_print_png, svg_to_vector};

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("导出输入无效：{0}")]
    Invalid(String),
    #[error("导出内容暂不支持：{0}")]
    Unsupported(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    Xml(#[from] quick_xml::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
    #[error(transparent)]
    Pdf(#[from] lopdf::Error),
    #[error("原PDF校验失败：{0}")]
    Pdfium(String),
}

pub type Result<T> = std::result::Result<T, RenderError>;
