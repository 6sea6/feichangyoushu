use quick_xml::{
    Writer,
    events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event},
};
use std::io;

pub(crate) struct Xml {
    pub flow_geometry: Option<(f64,f64)>,
    pub flow_grid: bool,
    pub side_panel: bool,
    pub leading_gap_mm: Option<f64>,
    pub figure_after_mm: Option<f64>,
    pub right_figure_leading_mm: Option<f64>,
    pub first_figure_before_mm: Option<f64>,
    writer: Writer<Vec<u8>>,
    pub chinese_font: &'static str,
    pub latin_font: &'static str,
    pub math_font: &'static str,
    pub fit_identifier:u32,
    pub keep_with_next:bool,
    pub keep_body_lines:bool,
    pub end_figure_group:bool,
    pub compact_spacing:bool,
    pub spacing_reduction:u8,
    pub tight_line_spacing: bool,
    pub keep_short_intro:bool,
    pub data_cell:bool,
    pub content_width_mm:f64,
    pub body_font_pt:f64,
    pub caption_font_pt:f64,
    pub title_font_pt:f64,
    pub answer_line_height_mm:f64,
    pub max_spacing_reduction_pct:u8,
    pub table_depth:usize,
    pub atomic_cell:bool,
    glyph_fallbacks:std::collections::BTreeMap<char,&'static str>,
}

impl Xml {
    pub fn fragment() -> Self {
        Self {
            flow_geometry: None,
            flow_grid: false,
            side_panel: false,
            leading_gap_mm: None,
            figure_after_mm: None,
            right_figure_leading_mm: None,
            first_figure_before_mm: None,
            writer: Writer::new(Vec::new()),
            chinese_font: "宋体",
            latin_font: "Times New Roman",
            math_font: "Cambria Math",
            fit_identifier:0,
            keep_with_next:false,keep_body_lines:false,end_figure_group:false,compact_spacing:false,spacing_reduction:0,tight_line_spacing:false,keep_short_intro:false,data_cell:false,
            content_width_mm:175.,
            body_font_pt:10.5,
            caption_font_pt:9.0,
            title_font_pt:16.0,
            answer_line_height_mm:5.5,
            max_spacing_reduction_pct:20,
            table_depth:0,atomic_cell:false,
            glyph_fallbacks:Default::default(),
        }
    }

    pub fn new() -> io::Result<Self> {
        let mut value = Self::fragment();
        value.writer.write_event(Event::Decl(BytesDecl::new(
            "1.0",
            Some("UTF-8"),
            Some("yes"),
        )))?;
        Ok(value)
    }

    pub fn with_fonts(fonts: &crate::fonts::ExportFonts) -> io::Result<Self> {
        let mut value = Self::new()?;
        value.chinese_font = fonts.chinese.family;
        value.latin_font = fonts.latin.family;
        value.math_font = fonts.math.family;
        value.glyph_fallbacks=fonts.glyph_fallbacks.iter().map(|(character,face)|(*character,face.family)).collect();
        Ok(value)
    }

    pub fn font_runs(&self, text: &str) -> Vec<(String, Option<&'static str>)> {
        let mut runs: Vec<(String, Option<&'static str>)> = Vec::new();
        let mut previous_relation = false;
        for character in text.chars() {
            let relation = crate::relation_glyph(character);
            let family = if relation.is_some() {
                Some(self.chinese_font)
            } else {
                self.glyph_fallbacks.get(&character).copied()
                    .or_else(|| ('①'..='⑳').contains(&character).then_some(self.chinese_font))
            };
            if let Some((run, _)) = runs.last_mut().filter(|(_, previous)| !previous_relation && relation.is_none() && *previous == family) {
                run.push(character);
            } else {
                runs.push((relation.unwrap_or(character).to_string(), family));
            }
            previous_relation = relation.is_some();
        }
        runs
    }

    pub fn start(&mut self, name: &str, attributes: &[(&str, &str)]) -> io::Result<()> {
        let mut element = BytesStart::new(name);
        for attribute in attributes {
            element.push_attribute(*attribute);
        }
        self.writer.write_event(Event::Start(element))
    }

    pub fn empty(&mut self, name: &str, attributes: &[(&str, &str)]) -> io::Result<()> {
        let mut element = BytesStart::new(name);
        for attribute in attributes {
            element.push_attribute(*attribute);
        }
        self.writer.write_event(Event::Empty(element))
    }

    pub fn end(&mut self, name: &str) -> io::Result<()> {
        self.writer.write_event(Event::End(BytesEnd::new(name)))
    }

    pub fn text(&mut self, value: &str) -> io::Result<()> {
        self.writer.write_event(Event::Text(BytesText::new(value)))
    }

    pub fn finish(self) -> Vec<u8> {
        self.writer.into_inner()
    }
}
