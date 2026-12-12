//! Single source of truth for print paper geometry, typography, and layout policies.
//! Default [`PrintLayoutSpec::standard_a4`] preserves 100% bit-for-bit compatibility
//! with existing A4 exam papers while allowing future paper sizes, margins, and
//! typography profiles without scattered magic constants.

use crate::{RenderError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(crate) const SECTION_BEFORE_PT: u16 = 8;
pub(crate) const SECTION_AFTER_PT: u16 = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrintLayoutSpec {
    pub page_width_mm: f64,
    pub page_height_mm: f64,
    pub margin_top_mm: f64,
    pub margin_bottom_mm: f64,
    pub margin_left_mm: f64,
    pub margin_right_mm: f64,
    pub footer_margin_mm: f64,
    pub body_font_pt: f64,
    pub caption_font_pt: f64,
    pub title_font_pt: f64,
    pub normal_line_spacing: f64,
    pub tight_line_spacing: f64,
    pub side_gap_mm: f64,
    pub figure_row_gap_mm: f64,
    pub answer_line_height_mm: f64,
    pub min_side_prose_mm: f64,
    pub min_solution_prose_mm: f64,
    pub max_spacing_reduction_pct: u8,
    pub auto_picture_scale_range: (u8, u8),
    pub page_tail_target_mm: f64,
    pub allow_neighbour_borrowing: bool,
    pub allow_tight_line_spacing: bool,
}

impl Default for PrintLayoutSpec {
    fn default() -> Self {
        Self::standard_a4()
    }
}

impl PrintLayoutSpec {
    pub const fn standard_a4() -> Self {
        Self {
            page_width_mm: 210.0,
            page_height_mm: 297.0,
            margin_top_mm: 16.5,
            margin_bottom_mm: 15.5,
            margin_left_mm: 17.5,
            margin_right_mm: 17.5,
            footer_margin_mm: 7.0,
            body_font_pt: 10.5,
            caption_font_pt: 9.0,
            title_font_pt: 16.0,
            normal_line_spacing: 1.2,
            tight_line_spacing: 1.0,
            side_gap_mm: 3.0,
            figure_row_gap_mm: 4.0,
            answer_line_height_mm: 5.5,
            min_side_prose_mm: 90.0,
            min_solution_prose_mm: 120.0,
            max_spacing_reduction_pct: 20,
            auto_picture_scale_range: (90, 115),
            page_tail_target_mm: 5.0,
            allow_neighbour_borrowing: true,
            allow_tight_line_spacing: true,
        }
    }

    pub fn figure_area(&self) -> math_bank_core::print_rules::FigureArea {
        math_bank_core::print_rules::FigureArea {
            line_height_mm: self.answer_line_height_mm,
            width_mm: self.body_width_mm(),
            side_gap_mm: self.side_gap_mm,
            min_side_prose_mm: self.min_side_prose_mm,
            min_solution_prose_mm: self.min_solution_prose_mm,
        }
    }

    /// A narrower or wider centered text area on the standard export sheet.
    pub fn from_export_settings(settings: &serde_json::Value) -> Result<Self> {
        let mut spec = Self::standard_a4();
        if let Some(value) = settings.get("print_body_width_mm") {
            let width = value.as_f64().filter(|w| (40.0..=spec.page_width_mm).contains(w))
                .ok_or_else(|| RenderError::Invalid("A4 打印版心宽度须为 40 至 210 毫米".into()))?;
            spec.margin_left_mm = (spec.page_width_mm - width) / 2.0;
            spec.margin_right_mm = spec.margin_left_mm;
        }
        Ok(spec)
    }

    pub fn is_standard_a4(&self) -> bool {
        self == &Self::standard_a4()
    }

    #[inline]
    pub fn body_width_mm(&self) -> f64 {
        self.page_width_mm - self.margin_left_mm - self.margin_right_mm
    }

    #[inline]
    pub fn usable_height_mm(&self) -> f64 {
        self.page_height_mm - self.margin_top_mm - self.margin_bottom_mm
    }

    #[inline]
    pub fn equal_columns_width_mm(&self, cols: usize, gap_mm: f64) -> f64 {
        if cols == 0 {
            return self.body_width_mm();
        }
        (self.body_width_mm() - gap_mm * (cols.saturating_sub(1) as f64)) / (cols as f64)
    }

    #[inline]
    pub fn max_figure_height_mm(&self) -> f64 {
        (self.usable_height_mm() - 30.0).max(40.0)
    }

    pub fn validate(&self) -> Result<()> {
        let numbers = [
            self.page_width_mm,
            self.page_height_mm,
            self.margin_top_mm,
            self.margin_bottom_mm,
            self.margin_left_mm,
            self.margin_right_mm,
            self.footer_margin_mm,
            self.body_font_pt,
            self.caption_font_pt,
            self.title_font_pt,
            self.normal_line_spacing,
            self.tight_line_spacing,
            self.side_gap_mm,
            self.figure_row_gap_mm,
            self.answer_line_height_mm,
            self.min_side_prose_mm,
            self.min_solution_prose_mm,
            self.page_tail_target_mm,
        ];
        if numbers.iter().any(|value| !value.is_finite() || *value < 0.0) {
            return Err(RenderError::Invalid("版面规格参数须为非负有限数值".into()));
        }
        if self.body_width_mm() < 40.0 || self.usable_height_mm() < 60.0 {
            return Err(RenderError::Invalid("版面净宽高过小，无法正常排版".into()));
        }
        if !(6.0..=36.0).contains(&self.body_font_pt)
            || !(6.0..=36.0).contains(&self.caption_font_pt)
            || !(8.0..=48.0).contains(&self.title_font_pt)
            || !(0.8..=3.0).contains(&self.normal_line_spacing)
            || !(0.8..=3.0).contains(&self.tight_line_spacing)
            || self.tight_line_spacing > self.normal_line_spacing
        {
            return Err(RenderError::Invalid("版面字号或行距参数超出合理范围".into()));
        }
        let (min_scale, max_scale) = self.auto_picture_scale_range;
        if min_scale < 50 || min_scale > 100 || max_scale < 100 || max_scale > 200 {
            return Err(RenderError::Invalid("自动题图弹性缩放范围无效".into()));
        }
        if self.max_spacing_reduction_pct > 50 {
            return Err(RenderError::Invalid("整页间距压缩上限不得超过50%".into()));
        }
        Ok(())
    }

    pub(crate) fn write_layout_hash(&self, hash: &mut Sha256) {
        for value in [
            self.page_width_mm,
            self.page_height_mm,
            self.margin_top_mm,
            self.margin_bottom_mm,
            self.margin_left_mm,
            self.margin_right_mm,
            self.footer_margin_mm,
            self.body_font_pt,
            self.caption_font_pt,
            self.title_font_pt,
            self.normal_line_spacing,
            self.tight_line_spacing,
            self.side_gap_mm,
            self.figure_row_gap_mm,
            self.answer_line_height_mm,
            self.min_side_prose_mm,
            self.min_solution_prose_mm,
            self.page_tail_target_mm,
        ] {
            hash.update(f64_bits(value).to_le_bytes());
        }
        hash.update([
            self.max_spacing_reduction_pct,
            self.auto_picture_scale_range.0,
            self.auto_picture_scale_range.1,
            u8::from(self.allow_neighbour_borrowing),
            u8::from(self.allow_tight_line_spacing),
        ]);
    }
}

#[inline]
pub(crate) fn f64_bits(value: f64) -> u64 {
    if value == 0.0 {
        0.0f64.to_bits()
    } else {
        value.to_bits()
    }
}

#[cfg(test)]
mod tests {
    use super::PrintLayoutSpec;

    #[test]
    fn standard_a4_matches_legacy_geometry_constants_bit_for_bit() {
        let spec = PrintLayoutSpec::standard_a4();
        assert!(spec.is_standard_a4());
        assert_eq!(spec.body_width_mm(), 175.0);
        assert_eq!(spec.usable_height_mm(), 297.0 - 16.5 - 15.5);
        assert_eq!(spec.equal_columns_width_mm(2, 4.0), 85.5);
        assert_eq!(spec.max_figure_height_mm(), 235.0);
        spec.validate().unwrap();
    }

    #[test]
    fn custom_exam_spec_derives_widths_and_validates_bounds() {
        let mut custom = PrintLayoutSpec {
            page_width_mm: 260.0,
            page_height_mm: 368.0,
            margin_left_mm: 20.0,
            margin_right_mm: 20.0,
            ..PrintLayoutSpec::standard_a4()
        };
        assert!(!custom.is_standard_a4());
        assert_eq!(custom.body_width_mm(), 220.0);
        assert_eq!(custom.equal_columns_width_mm(2, 4.0), 108.0);
        custom.validate().unwrap();

        custom.margin_left_mm = 210.0;
        assert!(custom.validate().is_err());
    }
}
