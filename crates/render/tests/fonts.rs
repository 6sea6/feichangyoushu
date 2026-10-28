use math_bank_render::{ExportFonts, print_html_with_fonts, prototype_document};

#[test]
fn primary_fonts_embed_nothing_and_unverified_fonts_are_rejected() {
    let mut fonts = ExportFonts::default();
    let html = print_html_with_fonts(&prototype_document(), &fonts).unwrap();
    assert!(!html.contains("@font-face"));
    assert!(!html.contains("font-licenses"));
    assert!(html.contains("font-family:'Times New Roman','宋体'"));
    fonts.latin.family = "not approved";
    assert!(print_html_with_fonts(&prototype_document(), &fonts).is_err());
    assert!(ExportFonts::bundled(std::path::Path::new("relative")).is_err());
}

#[test]
#[ignore = "requires MATH_BANK_FONT_DIRECTORY containing the pinned font resources"]
fn bundled_fonts_are_exact_and_html_is_self_contained() {
    let directory = std::path::PathBuf::from(std::env::var_os("MATH_BANK_FONT_DIRECTORY").unwrap());
    let mut fonts = ExportFonts::bundled(&directory).unwrap();
    let html = print_html_with_fonts(&prototype_document(), &fonts).unwrap();
    assert_eq!(html.matches("@font-face").count(), 3);
    assert!(html.contains("font-src data:"));
    assert!(html.contains("font-family:'STIX Two Math'"));
    assert!(html.contains("SIL OPEN FONT LICENSE"));
    assert!(!html.contains("file:///"));
    assert!(!html.contains("url(http"));
    let license = fonts.math.license.replace("x".into());
    assert!(fonts.validate().is_err());
    fonts.math.license = license;
    fonts.math.data.as_mut().unwrap()[100] ^= 1;
    assert!(fonts.validate().is_err());
    let absent = tempfile::tempdir().unwrap();
    let no_fallbacks = ExportFonts::with_fallbacks(absent.path(), false, false, false).unwrap();
    assert!(no_fallbacks.faces().iter().all(|face| face.data.is_none()));
}
