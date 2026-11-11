//! DirectWrite measurements and character fallback using only six named families.
use math_bank_core::{
    CoreError,
    export_tree::{Node, Tree},
};
use math_bank_render::{ExportFonts, FontFace, Math};
use std::{path::Path, sync::Arc};
use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,DWRITE_FONT_STYLE_ITALIC,DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_METRICS, DWRITE_FONT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory, IDWriteFont,
        IDWriteFontCollection,
    },
    core::{BOOL, PCWSTR},
};
fn invalid(error: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidInput(format!("导出字体：{error}"))
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn chinese(character: char) -> bool {
    matches!(character as u32,0x2e80..=0x9fff|0xf900..=0xfaff|0xff00..=0xffef|0x20000..=0x323af)
}
fn circled_number(character:char)->bool { ('①'..='⑳').contains(&character) }
#[derive(Clone)]
struct Face {
    family: &'static str,
    collection: IDWriteFontCollection,
    font: IDWriteFont,
}
fn family(
    collection: &IDWriteFontCollection,
    name: &'static str,
) -> Result<Option<Face>, CoreError> {
    let mut index = 0;
    let mut exists = BOOL::default();
    unsafe {
        collection
            .FindFamilyName(PCWSTR(wide(name).as_ptr()), &mut index, &mut exists)
            .map_err(invalid)?;
        if !exists.as_bool() {
            return Ok(None);
        }
        let font = collection
            .GetFontFamily(index)
            .map_err(invalid)?
            .GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
            .map_err(invalid)?;
        Ok(Some(Face {
            family: name,
            collection: collection.clone(),
            font,
        }))
    }
}
fn covers(face: &Face, character: char) -> bool {
    unsafe {
        face.font
            .HasCharacter(character as u32)
            .is_ok_and(|value| value.as_bool())
    }
}
pub(crate) struct PrintFonts {
    factory: IDWriteFactory,
    primary: Vec<Face>,
    fallback: Vec<(Face, Arc<FontFace>)>,
    pub fonts: ExportFonts,
}
impl PrintFonts {
    /// The OpenType head table includes the full-font checksum adjustment and
    /// revision. Use real selected faces (including styles), not family names,
    /// to invalidate layout results after a font installation/update.
    pub fn layout_signature(&self)->Option<String>{
        use sha2::{Digest,Sha256};
        let mut hash=Sha256::new();
        for base in self.primary.iter().chain(self.fallback.iter().map(|(face,_)|face)){
            hash.update(base.family.as_bytes());
            for weight in [DWRITE_FONT_WEIGHT_NORMAL,DWRITE_FONT_WEIGHT_BOLD]{for style in [DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STYLE_ITALIC]{
                let font=unsafe{base.font.GetFontFamily().ok()?.GetFirstMatchingFont(weight,DWRITE_FONT_STRETCH_NORMAL,style).ok()?};
                let face=unsafe{font.CreateFontFace().ok()?};
                let mut data=std::ptr::null_mut();let mut size=0;let mut context=std::ptr::null_mut();let mut exists=BOOL::default();
                unsafe{face.TryGetFontTable(u32::from_le_bytes(*b"head"),&mut data,&mut size,&mut context,&mut exists).ok()?;}
                let valid=exists.as_bool()&&!data.is_null()&&(54..=65536).contains(&size);
                if valid{hash.update(unsafe{std::slice::from_raw_parts(data.cast::<u8>(),size as usize)});}
                if !context.is_null(){unsafe{face.ReleaseFontTable(context);}}
                if !valid{return None;}
            }}
        }
        for (character,face) in &self.fonts.glyph_fallbacks{hash.update((*character as u32).to_le_bytes());hash.update(face.family.as_bytes());}
        Some(hex::encode(hash.finalize()))
    }
    pub fn svg_fonts(&self)->Vec<Vec<u8>>{
        let mut fonts:Vec<Vec<u8>>=self.fallback.iter().filter_map(|(_,face)|face.data.clone()).collect();
        // Source-panel replacement numbers must use the same real regular/bold
        // Times faces as editable print numbers. Fonts remain local; only the
        // derived picture's outlines enter Word/PDF.
        if self.primary[1].family=="Times New Roman"{if let Some(windows)=std::env::var_os("WINDIR"){for name in ["times.ttf","timesbd.ttf"]{if let Ok(bytes)=std::fs::read(std::path::PathBuf::from(&windows).join("Fonts").join(name)){fonts.push(bytes);}}}}
        fonts
    }
    pub fn new(directory: &Path) -> Result<Self, CoreError> {
        let (factory, private, _) = crate::font_probe::private_fonts(directory).map_err(invalid)?;
        let mut system = None;
        unsafe {
            factory
                .GetSystemFontCollection(&mut system, false)
                .map_err(invalid)?;
        }
        let system = system.ok_or_else(|| invalid("系统字体集合不可用"))?;
        let bundled = ExportFonts::bundled(directory).map_err(invalid)?;
        let mut fallback = vec![];
        for face in [bundled.chinese, bundled.latin, bundled.math] {
            let measured =
                family(&private, face.family)?.ok_or_else(|| invalid("固定备用字体未加载"))?;
            fallback.push((measured, Arc::new(face)));
        }
        let mut primary = vec![];
        let mut missing = vec![];
        for (index, name) in ["宋体", "Times New Roman", "Cambria Math"]
            .into_iter()
            .enumerate()
        {
            let selected = family(&system, name)?;
            missing.push(selected.is_none());
            primary.push(selected.unwrap_or_else(|| fallback[index].0.clone()));
        }
        let fonts = ExportFonts::with_fallbacks(directory, missing[0], missing[1], missing[2])
            .map_err(invalid)?;
        Ok(Self {
            factory,
            primary,
            fallback,
            fonts,
        })
    }
    pub fn check_text(&mut self, text: &str, math: bool) -> Result<(), CoreError> {
        for character in text.chars().filter(|character| !character.is_whitespace()) {
            if self.fonts.glyph_fallbacks.contains_key(&character){continue;}
            let circled=circled_number(character);
            if circled {
                // The dedicated math face has the complete 1-20 family and
                // compact typographic leading. The CJK fallback's large line
                // box otherwise expands every numbered prose paragraph.
                let (face,data)=&self.fallback[2];
                if !('①'..='⑳').all(|c|covers(face,c)){return Err(invalid("圈号字体未覆盖完整编号族"));}
                self.fonts.glyph_fallbacks.insert(character,data.clone());
                continue;
            }
            let index = if character=='∥'{0}else if math {
                2
            } else if chinese(character) {
                0
            } else {
                1
            };
            if covers(&self.primary[index], character) {
                continue;
            }
            let order = if character=='∥'{[0,1,2]}else if math {
                [2, 1, 0]
            } else if chinese(character) {
                [0, 1, 2]
            } else {
                [1, 2, 0]
            };
            let found = order
                .into_iter()
                .find_map(|index| {
                    let (face, data) = &self.fallback[index];
                    if covers(face, character) {
                        Some(data.clone())
                    } else {
                        None
                    }
                })
                .ok_or_else(|| {
                    invalid(format!(
                        "没有可用字形：U+{:04X}（{character}）",
                        character as u32
                    ))
                })?;
            self.fonts.glyph_fallbacks.insert(character, found);
        }
        Ok(())
    }
    pub fn check_html(&mut self, html: &str) -> Result<(), CoreError> {
        fn visit(fonts: &mut PrintFonts, tree: &Tree, math: bool) -> Result<(), CoreError> {
            match tree {
                Tree::Text(text) => fonts.check_text(text, math),
                Tree::Element(node) => {
                    if math_bank_core::export_tree::SKIP_TAGS.contains(&node.tag.as_str()) {
                        return Ok(());
                    }
                    let math = math || node.tag == "math";
                    for child in &node.children {
                        visit(fonts, child, math)?;
                    }
                    Ok(())
                }
            }
        }
        visit(
            self,
            &math_bank_core::export_tree::parse(html).into(),
            false,
        )
    }
    fn selected(&self, character: char, math: bool) -> &Face {
        if circled_number(character){return &self.fallback[2].0;}
        if let Some(fallback) = self.fonts.glyph_fallbacks.get(&character) {
            if let Some((face, _)) = self
                .fallback
                .iter()
                .find(|(face, _)| face.family == fallback.family)
            {
                return face;
            }
        }
        &self.primary[if character=='∥'||circled_number(character){0}else if math {
            2
        } else if chinese(character) {
            0
        } else {
            1
        }]
    }
    fn text_box(&self, text: &str, font: f64, math: bool,baseline:bool) -> Option<(f64,f64)> {
        self.styled_text_box(text,font,math,baseline,false,false)
    }
    fn styled_text_box(&self,text:&str,font:f64,math:bool,baseline:bool,bold:bool,italic:bool)->Option<(f64,f64)>{
        if text.is_empty() {
            return Some((0.,0.));
        }
        if !font.is_finite() || font <= 0. {
            return None;
        }
        let mut runs = Vec::<(&Face, String)>::new();
        for character in text.chars() {
            let face = self.selected(character, math);
            if let Some((_, text)) = runs
                .last_mut()
                .filter(|(previous, _)| previous.family == face.family)
            {
                text.push(character);
            } else {
                runs.push((face, character.to_string()));
            }
        }
        let mut width = 0.;let mut height=0f64;
        for (face, text) in runs {
            let format = unsafe {
                self.factory
                    .CreateTextFormat(
                        PCWSTR(wide(face.family).as_ptr()),
                        &face.collection,
                        if bold{DWRITE_FONT_WEIGHT_BOLD}else{DWRITE_FONT_WEIGHT_NORMAL},
                        if italic{DWRITE_FONT_STYLE_ITALIC}else{DWRITE_FONT_STYLE_NORMAL},
                        DWRITE_FONT_STRETCH_NORMAL,
                        (font * 96. / 72.) as f32,
                        PCWSTR(wide("zh-CN").as_ptr()),
                    )
                    .ok()?
            };
            unsafe {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            }
            let layout = unsafe {
                self.factory
                    .CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &format, 1e7, 1e7)
                    .ok()?
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            unsafe {
                layout.GetMetrics(&mut metrics).ok()?;
            }
            if metrics.lineCount > 1 {
                return None;
            }
            width += f64::from(metrics.widthIncludingTrailingWhitespace) * 72. / 96.;
            // Office readers may reserve a baseline descent outside the natural
            // text box. Budget it from this face's real metrics on every line,
            // rather than hiding accumulated leading in a page-wide constant.
            let descent=if baseline{
                let mut vertical=DWRITE_FONT_METRICS::default();
                unsafe{face.font.GetMetrics(&mut vertical);}
                if vertical.designUnitsPerEm==0{return None;}
                f64::from(vertical.descent)/f64::from(vertical.designUnitsPerEm)*font
            }else{0.};
            height=height.max(f64::from(metrics.height)*72./96.+descent);
        }
        if width.is_finite()&&height.is_finite() { Some((width,height)) } else { None }
    }
    fn width(&self,text:&str,font:f64,math:bool)->Option<f64>{
        self.text_box(text,font,math,false).map(|value|value.0)
    }
    pub fn text_width(&self, text: &str, font: f64) -> Option<f64> {
        self.width(text, font, false)
    }
    pub fn styled_text_width(&self,text:&str,font:f64,bold:bool,italic:bool)->Option<f64>{self.styled_text_box(text,font,false,false,bold,italic).map(|s|s.0)}
    pub fn text_height(&self,text:&str,font:f64)->Option<f64>{
        self.text_box(text,font,false,false).map(|value|value.1)
    }
    pub fn text_height_with_baseline(&self,text:&str,font:f64)->Option<f64>{self.text_box(text,font,false,true).map(|value|value.1)}
    /// Conservative physical estimate of the same editable formula tree. Font
    /// advances are DirectWrite; unsupported structures earn no space credit.
    pub fn math_size(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        self.measure_math(&math_bank_render::parse_mathml(&node.serialize()).ok()?, font, false)
    }
    pub fn office_math_size(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        self.measure_math(&math_bank_render::parse_mathml(&node.serialize()).ok()?, font, true)
    }
    pub fn office_inline_math_size(&self, node: &Node, font: f64) -> Option<(f64, f64)> {
        let math = math_bank_render::parse_mathml(&node.serialize()).ok()?;
        let mut root = &math;
        while let Math::Row { children } = root {
            if children.len() != 1 { break; }
            root = &children[0];
        }
        if let Math::Token { text, role: math_bank_render::MathTokenKind::Operator, .. } = root {
            // An isolated run has no internal operands. Surrounding text runs
            // already carry its explicit spacing in the saved DOCX.
            return Some((self.width(text, font, true)?, font * 1.2));
        }
        self.measure_math(&math, font, true)
    }
    fn measure_math(&self, math: &Math, font: f64, office: bool) -> Option<(f64, f64)> {
        let row = |children: &[Math]| -> Option<(f64, f64)> {
            let mut result = (0.0_f64, font);
            for child in children {
                let (width, height) = self.measure_math(child, font, office)?;
                result.0 += width;
                result.1 = result.1.max(height);
            }
            Some(result)
        };
        Some(match math {
            Math::Token { text, role, .. } => {
                // MathML/OMML operators include mathematical side spacing in
                // addition to their glyph advance. Omitting it makes a long
                // option look narrow enough for a column which cannot hold it.
                let spacing = if *role == math_bank_render::MathTokenKind::Operator {
                    match text.as_str() {
                        "=" | "<" | ">" | "≤" | "≥" | "≠" | "≌" | "∥" | "⊥" => 10. / 18.,
                        "+" | "−" | "-" | "×" | "÷" | "·" | "±" => 8. / 18.,
                        _ => 0.,
                    }
                } else { 0. };
                (self.width(text, font, true)? + spacing * font, font * 1.2)
            },
            Math::Row { children } => row(children)?,
            Math::Space { em } => (font * em, font),
            Math::Fraction {
                numerator,
                denominator,
            } => {
                let a = self.measure_math(numerator, font * 0.9, office)?;
                let b = self.measure_math(denominator, font * 0.9, office)?;
                // Inline Office fractions use script-size numerator and denominator.
                // Keep the conservative width, and retain the full budget for tall children.
                let simple = a.1.max(b.1) <= font * 0.9 * 1.2;
                let height = if office && simple { font * (2. * 0.7 * 1.2 + 0.15) } else { a.1 + b.1 + font * 0.35 };
                (a.0.max(b.0) + font * 0.4, height)
            }
            Math::Radical { value, degree } => {
                let size = self.measure_math(value, font, office)?;
                let degree = degree
                    .as_ref()
                    .map(|degree| self.measure_math(degree, font * 0.6, office))
                    .transpose_option()?;
                (
                    size.0 + font * 0.7 + degree.map(|size| size.0 * 0.5).unwrap_or(0.),
                    size.1 + font * 0.2,
                )
            }
            Math::Script {
                base,
                subscript,
                superscript,
            } => {
                let base = self.measure_math(base, font, office)?;
                let mut extra = (0.0_f64, 0.0_f64);
                for value in [subscript, superscript].into_iter().flatten() {
                    let size = self.measure_math(value, font * 0.7, office)?;
                    extra.0 = extra.0.max(size.0);
                    extra.1 += size.1 * 0.6;
                }
                (base.0 + extra.0, base.1 + extra.1)
            }
            Math::Fenced {
                children,
                open,
                close,
                separator,
            } => {
                let size = row(children)?;
                (
                    size.0
                        + self.width(open, font, true)?
                        + self.width(close, font, true)?
                        + self.width(separator, font, true)?
                            * children.len().saturating_sub(1) as f64,
                    size.1,
                )
            }
            Math::Matrix { rows, .. } => {
                let mut widths = vec![0.0_f64; rows.first()?.len()];
                let mut height = 0.;
                for row in rows {
                    let mut largest = font;
                    for (index, cell) in row.iter().enumerate() {
                        let size = self.measure_math(cell, font, office)?;
                        widths[index] = widths[index].max(size.0);
                        largest = largest.max(size.1);
                    }
                    // An OMML matrix with the default single row spacing uses
                    // one em for a plain row. Complex rows retain their box height.
                    height += if office { if largest <= font * 1.2 { font } else { largest } } else { largest + font * 0.4 };
                }
                (
                    widths.iter().sum::<f64>() + font * 0.8 * widths.len().saturating_sub(1) as f64,
                    height,
                )
            }
            Math::Bar { value, .. } | Math::Accent { value, .. } => {
                let size = self.measure_math(value, font, office)?;
                (size.0, size.1 + font * 0.2)
            }
            Math::Limit {value,label,..} => {
                let base=self.measure_math(value,font,office)?;
                let annotation=self.measure_math(label,font*0.75,office)?;
                (base.0.max(annotation.0),base.1+annotation.1+font*0.2)
            }
        })
    }
}
trait TransposeOption<T> {
    fn transpose_option(self) -> Option<Option<T>>;
}
impl<T> TransposeOption<T> for Option<Option<T>> {
    fn transpose_option(self) -> Option<Option<T>> {
        match self {
            Some(Some(value)) => Some(Some(value)),
            Some(None) => None,
            None => Some(None),
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn styled_widths_use_the_requested_font_face_without_changing_regular_metrics(){
        let root=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts=super::PrintFonts::new(&root).unwrap();
        let regular=fonts.text_width("ABCD",10.5).unwrap();
        let italic=fonts.styled_text_width("ABCD",10.5,false,true).unwrap();
        let bold=fonts.styled_text_width("ABCD",10.5,true,false).unwrap();
        assert_eq!(fonts.styled_text_width("ABCD",10.5,false,false),Some(regular));
        assert!(italic<regular,"The Times italic capitals in variables have a narrower advance");
        assert!(bold>regular,"The bold face must not reuse the regular measurement");
        assert!((fonts.styled_text_width("ABCD",21.,false,true).unwrap()/italic-2.).abs()<1e-6);
        assert_eq!(fonts.styled_text_width("ABCD",f64::NAN,false,true),None);
    }
    #[test]
    fn circled_number_family_uses_one_face_for_prose_and_math_in_any_order(){
        let root=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        for partial in [false,true]{
            let mut fonts=super::PrintFonts::new(&root).unwrap();
            if partial{fonts.primary[0]=fonts.fallback[2].0.clone();}
            let labels=('①'..='⑳').rev().collect::<String>();
            fonts.check_text(&labels,true).unwrap();fonts.check_text(&labels,false).unwrap();
            let expected=fonts.selected('①',true).family;assert_eq!(expected,"STIX Two Math");
            assert!(fonts.text_height("①",10.5).unwrap()<=10.5*1.3);
            for c in '①'..='⑳'{for math in [false,true]{assert_eq!(fonts.selected(c,math).family,expected);}}
            fonts.fonts.validate().unwrap();
        }
    }
    #[test]
    fn page_fit_uses_real_vertical_font_metrics() {
        let root=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts=super::PrintFonts::new(&root).unwrap();
        let height=fonts.text_height("国Ag",10.5).unwrap();
        assert!(fonts.text_height_with_baseline("国Ag",10.5).unwrap()>height);
        assert!(height>=10.5&&height<31.5);
        assert!((fonts.text_height("国Ag",21.).unwrap()/height-2.).abs()<1e-6);
        assert_eq!(fonts.text_height("Ag",f64::NAN),None);
        println!("Measured CJK/Latin line box: {height:.4}pt before 1.2 line spacing");
    }
    #[test]
    fn formula_measurements_include_operator_spacing() {
        use math_bank_render::{Math,MathStyle,MathTokenKind};
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        for (symbol,em) in [("=",10./18.),("+",8./18.),("−",8./18.),("(",0.)] {
            let token=|role|Math::Token{text:symbol.into(),style:MathStyle::Upright,role,form:None};
            let plain=fonts.measure_math(&token(MathTokenKind::Text),10.5,false).unwrap().0;
            let measured=fonts.measure_math(&token(MathTokenKind::Operator),10.5,false).unwrap().0;
            assert!((measured-plain-em*10.5).abs()<1e-8);
        }
    }
    #[test]
    fn emitted_office_operator_runs_do_not_repeat_surrounding_text_spacing() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        let node = |body: &str| math_bank_core::export_tree::parse(&format!("<math>{body}</math>"))
            .children[0].element().unwrap().clone();
        for body in ["<mo>=</mo>", "<mrow><mrow><mo>=</mo></mrow></mrow>"] {
            let value = node(body);
            let emitted = fonts.office_inline_math_size(&value, 10.5).unwrap();
            assert_eq!(emitted.0, fonts.width("=", 10.5, true).unwrap());
            assert!(emitted.0 < fonts.office_math_size(&value, 10.5).unwrap().0);
        }
        for body in ["<mi>x</mi><mo>=</mo><mn>3</mn>",
            "<mfrac><mi>x</mi><mn>2</mn></mfrac>", "<msup><mi>x</mi><mn>2</mn></msup>"] {
            let value = node(body);
            assert_eq!(fonts.office_inline_math_size(&value, 10.5), fonts.office_math_size(&value, 10.5));
        }
    }
    #[test]
    fn inline_office_math_uses_its_fraction_and_matrix_heights() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let fonts = super::PrintFonts::new(&root).unwrap();
        let font = 10.5;
        let fraction = "<mfrac><mi>x</mi><mn>2</mn></mfrac>";
        let matrix = |first: &str| format!("<mtable><mtr><mtd>{first}</mtd></mtr><mtr><mtd><mi>y</mi></mtd></mtr></mtable>");
        let measured = |body: &str| {
            let tree = math_bank_core::export_tree::parse(&format!("<math>{body}</math>"));
            let math = tree.children[0].element().unwrap();
            let office = fonts.office_math_size(math, font).unwrap();
            let pdf = fonts.math_size(math, font).unwrap();
            assert_eq!(office.0, pdf.0);
            assert!(office.1 < pdf.1);
            office.1
        };
        assert!(measured(fraction) > font);
        assert_eq!(measured(&matrix("<mi>x</mi>")), 2. * font);
        assert!(measured(&matrix(fraction)) > 2. * font);
    }
    #[test]
    fn fixed_private_fonts_cover_missing_characters_without_installing_fonts() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        let mut fonts = super::PrintFonts::new(&root).unwrap();
        fonts.check_text("数学xᵢ", false).unwrap();
        fonts.check_text("ᵢ", true).unwrap();
        assert!(fonts.text_width("数学xᵢ", 10.5).unwrap() > 0.);
        assert!(
            fonts
                .math_size(
                    &math_bank_core::export_tree::parse(
                        "<math><mfrac><mi>x</mi><mn>2</mn></mfrac></math>"
                    )
                    .children[0]
                        .element()
                        .unwrap(),
                    10.5
                )
                .unwrap()
                .1
                > 10.5
        );
        fonts.fonts.validate().unwrap();
        assert!(fonts.check_text("\u{10ffff}", false).is_err());
    }
}
