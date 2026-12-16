use crate::{RenderError, Result};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::collections::BTreeMap;

/// Relations printed with upright Chinese textbook glyphs.
pub fn relation_glyph(character: char) -> Option<char> {
    match character {
        '∥' => Some('∥'),
        '≅' | '≌' => Some('≌'),
        _ => None,
    }
}

pub(crate) fn relation_class(glyph: char) -> &'static str {
    if glyph == '∥' { "parallel-symbol" } else { "congruent-symbol" }
}

pub(crate) fn relation_parts(text: &str) -> impl Iterator<Item = (&str, Option<char>)> {
    let mut remainder = Some(text);
    std::iter::from_fn(move || {
        let text = remainder.take()?;
        let (length, glyph) = match text.char_indices().find(|(_, c)| relation_glyph(*c).is_some()) {
            Some((0, c)) => (c.len_utf8(), relation_glyph(c)),
            Some((index, _)) => (index, None),
            None => (text.len(), None),
        };
        let (part, rest) = text.split_at(length);
        if !rest.is_empty() { remainder = Some(rest); }
        Some((part, glyph))
    })
}

pub(crate) fn upright_text_symbol(text:&str)->bool{
    !text.is_empty()&&text.chars().all(|c|relation_glyph(c).is_some()||matches!(c,'△'|'∠'|'⊥'|'⟂'|'∵'|'∴')||('①'..='⑳').contains(&c))
}

pub(crate) fn contains_number_label(text: &str) -> bool {
    static LABEL: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    LABEL.get_or_init(|| regex::Regex::new("[①-⑳]").unwrap()).is_match(text)
}

struct FontAsset {
    family: &'static str,
    file: &'static str,
    sha256: &'static str,
    license: &'static str,
    license_sha256: &'static str,
    combined_license_sha256: &'static str,
    notice: Option<(&'static str, &'static str)>,
}

const CHINESE: FontAsset = FontAsset {
    family: "Noto Serif SC",
    file: "noto-serif-sc/NotoSerifSC-Regular.otf",
    sha256: "e8f396decc1f0963a016a989c3d8852e863d1350996f573860a80767c83a1cd3",
    license: "noto-serif-sc/LICENSE",
    license_sha256: "6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2",
    combined_license_sha256: "f81f64bf7d864c67fd780d3f9407d6a682fa385f2fb475e219dcd195841a4f34",
    notice: Some((
        "noto-serif-sc/NOTICE.txt",
        "82d06941f022afff41f59540b4b3c1ef29b88d0e680a3ab664f1b32fd8c30b43",
    )),
};
const LATIN: FontAsset = FontAsset {
    family: "Liberation Serif",
    file: "liberation-serif/LiberationSerif-Regular.ttf",
    sha256: "058ea80864aef09a23f45cbec2bb5400bc3dfbdea01c3f10538a21fcb497fb74",
    license: "liberation-serif/LICENSE",
    license_sha256: "93fed46019c38bbe566b479d22148e2e8a1e85ada614accb0211c37b2c61c19b",
    combined_license_sha256: "0dc0eb3f4c66d6bf179846d852edeb7ec9edbf1e85ccf0be39cc02fa95f5dcfe",
    notice: Some((
        "liberation-serif/AUTHORS",
        "b627404917ef824675cb24c32e2facd0b57650627955f3fc3d8a8863c5d0adfc",
    )),
};
const MATH: FontAsset = FontAsset {
    family: "STIX Two Math",
    file: "stix-two-math/STIXTwoMath-Regular.otf",
    sha256: "3a5f3f26f40d5698b3c62dd085d48d6663696a3f80825aab8b553d5097518e8c",
    license: "stix-two-math/OFL.txt",
    license_sha256: "0c8825913b60d858aacdb33c4ca6660a7d64b0d6464702efbb19313f5765861a",
    combined_license_sha256: "19c3b722490d25ad571dffde6e84b7a58334c6f78cc25017109188e33bca0a88",
    notice: Some((
        "stix-two-math/TRADEMARKS.txt",
        "ca9b6efa4ba532c4bbd16a012220c511df75cedaf4f2b28bfc270ba5b0dba0a4",
    )),
};

#[derive(Clone, Debug)]
pub struct FontFace {
    pub family: &'static str,
    pub data: Option<Vec<u8>>,
    pub license: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExportFonts {
    pub chinese: FontFace,
    pub latin: FontFace,
    pub math: FontFace,
    pub glyph_fallbacks:BTreeMap<char,std::sync::Arc<FontFace>>,
}

impl Default for ExportFonts {
    fn default() -> Self {
        Self {
            chinese: FontFace::system("宋体"),
            latin: FontFace::system("Times New Roman"),
            math: FontFace::system("Cambria Math"),
            glyph_fallbacks:BTreeMap::new(),
        }
    }
}

impl FontFace {
    fn system(family: &'static str) -> Self {
        Self {
            family,
            data: None,
            license: None,
        }
    }

    fn load(directory: &Path, asset: &FontAsset) -> Result<Self> {
        use std::sync::{Mutex, OnceLock};
        type CacheKey = (std::path::PathBuf, &'static str, u64, Option<std::time::SystemTime>);
        static CACHE: OnceLock<Mutex<std::collections::HashMap<CacheKey, (std::sync::Arc<[u8]>, std::sync::Arc<str>)>>> =
            OnceLock::new();

        let font_path = directory.join(asset.file);
        let meta = std::fs::metadata(&font_path)?;
        let key: CacheKey = (
            directory.to_path_buf(),
            asset.family,
            meta.len(),
            meta.modified().ok(),
        );
        let cache = CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
        if let Some((bytes, license)) = cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned()
        {
            return Ok(Self {
                family: asset.family,
                data: Some(bytes.to_vec()),
                license: Some((*license).to_owned()),
            });
        }

        let bytes = std::fs::read(&font_path)?;
        let license = std::fs::read(directory.join(asset.license))?;
        if hex::encode(Sha256::digest(&bytes)) != asset.sha256
            || hex::encode(Sha256::digest(&license)) != asset.license_sha256
        {
            return Err(RenderError::Invalid(format!(
                "{}字体或许可SHA256不符",
                asset.family
            )));
        }
        let mut license =
            String::from_utf8(license).map_err(|error| RenderError::Invalid(error.to_string()))?;
        if let Some((notice, expected)) = asset.notice {
            let notice = std::fs::read(directory.join(notice))?;
            if hex::encode(Sha256::digest(&notice)) != expected {
                return Err(RenderError::Invalid("字体版权声明SHA256不符".into()));
            }
            license.push_str("\n\n");
            license.push_str(
                &String::from_utf8(notice)
                    .map_err(|error| RenderError::Invalid(error.to_string()))?,
            );
        }
        cache.lock().unwrap_or_else(|e| e.into_inner()).insert(
            key,
            (
                std::sync::Arc::<[u8]>::from(bytes.as_slice()),
                std::sync::Arc::<str>::from(license.as_str()),
            ),
        );
        Ok(Self {
            family: asset.family,
            data: Some(bytes),
            license: Some(license),
        })
    }
}

impl ExportFonts {
    pub fn bundled(directory: &Path) -> Result<Self> {
        Self::with_fallbacks(directory, true, true, true)
    }

    pub fn with_fallbacks(
        directory: &Path,
        chinese: bool,
        latin: bool,
        math: bool,
    ) -> Result<Self> {
        if !directory.is_absolute() {
            return Err(RenderError::Invalid("字体资源目录必须为绝对路径".into()));
        }
        let mut fonts = Self::default();
        for (needed, target, asset) in [
            (chinese, &mut fonts.chinese, &CHINESE),
            (latin, &mut fonts.latin, &LATIN),
            (math, &mut fonts.math, &MATH),
        ] {
            if needed {
                *target = FontFace::load(directory, asset)?;
            }
        }
        Ok(fonts)
    }

    pub fn faces(&self) -> Vec<&FontFace> {
        let mut faces=vec![&self.chinese,&self.latin,&self.math];
        for face in self.glyph_fallbacks.values(){if !faces.iter().any(|known|known.family==face.family){faces.push(face);}}
        faces
    }

    pub(crate) fn glyph_css(&self, number_labels: bool)->String{
        use base64::{Engine,engine::general_purpose::STANDARD};
        let mut groups:BTreeMap<&str,(&FontFace,Vec<char>)>=BTreeMap::new();
        for(character,face)in &self.glyph_fallbacks{groups.entry(face.family).or_insert_with(||(face,vec![])).1.push(*character);}
        let mut css=format!(".parallel-symbol,.congruent-symbol,#deck :is(.parallel-symbol,.congruent-symbol){{font-family:'{}',serif!important;font-style:normal!important;}}", self.chinese.family);
        if groups.is_empty() && !number_labels { return css; }
        for(_, (face,characters))in groups{if let Some(bytes)=&face.data{let mime=if bytes.starts_with(b"OTTO"){"font/otf"}else{"font/ttf"};css.push_str(&format!("@font-face{{font-family:'MathBankGlyphFallback';src:url(data:{mime};base64,{});unicode-range:{};font-display:block;}}",STANDARD.encode(bytes),characters.iter().map(|character|format!("U+{:X}",*character as u32)).collect::<Vec<_>>().join(",")));}}
        // The same circled-number family is selected for prose and MathML.
        // Use a unicode face alias so native MathML retains editable tokens.
        if number_labels {
            let source=if let Some(bytes)=&self.chinese.data{let mime=if bytes.starts_with(b"OTTO"){"font/otf"}else{"font/ttf"};format!("url(data:{mime};base64,{})",STANDARD.encode(bytes))}else{format!("local('{}')",self.chinese.family)};
            css.push_str(&format!("@font-face{{font-family:'MathBankNumberLabels';src:{source};unicode-range:U+2460-2473;font-display:block;}}"));
        }
        css.push_str(&format!("body{{font-family:'MathBankGlyphFallback','MathBankNumberLabels','{}','{}',serif;}}math{{font-family:'MathBankGlyphFallback','MathBankNumberLabels','{}','{}',math;}}",self.latin.family,self.chinese.family,self.math.family,self.chinese.family));css
    }

    pub fn validate(&self) -> Result<()> {
        for (face, primary, asset) in [
            (&self.chinese, "宋体", &CHINESE),
            (&self.latin, "Times New Roman", &LATIN),
            (&self.math, "Cambria Math", &MATH),
        ] {
            match (&face.data, &face.license) {
                (None, None) if face.family == primary => (),
                (Some(bytes), Some(license))
                    if face.family == asset.family
                        && hex::encode(Sha256::digest(bytes)) == asset.sha256
                        && hex::encode(Sha256::digest(license.as_bytes()))
                            == asset.combined_license_sha256 =>
                {
                    ()
                }
                _ => return Err(RenderError::Invalid("导出字体未通过固定资源校验".into())),
            }
        }
        let mut checked=std::collections::HashSet::new();for face in self.glyph_fallbacks.values(){if !checked.insert(std::sync::Arc::as_ptr(face)){continue;}let asset=[&CHINESE,&LATIN,&MATH].into_iter().find(|asset|asset.family==face.family).ok_or_else(||RenderError::Invalid("缺字备用字体不属于固定资源".into()))?;if face.data.as_ref().is_none_or(|bytes|hex::encode(Sha256::digest(bytes))!=asset.sha256)||face.license.as_ref().is_none_or(|license|hex::encode(Sha256::digest(license.as_bytes()))!=asset.combined_license_sha256){return Err(RenderError::Invalid("缺字备用字体未通过固定资源校验".into()));}}
        Ok(())
    }
}
