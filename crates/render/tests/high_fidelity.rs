use math_bank_render::{Block,ExportFonts,prototype_document,print_html_with_fonts,print_html_with_vectors,svg_to_png,svg_to_vector};
use sha2::{Digest,Sha256};
use std::collections::BTreeMap;

#[test]
fn vector_pdf_path_preserves_geometry_math_and_png_fallback(){
    let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"><path d="M1 19 L15 1 L29 19 Z" fill="none" stroke="black" stroke-width="0.2"/></svg>"#;
    let png=svg_to_png(svg,&[]).unwrap();
    let vector=svg_to_vector(svg,&[]).unwrap();
    assert!(String::from_utf8_lossy(&vector).contains("<path"));
    let mut doc=prototype_document();
    let image=doc.questions[0].blocks.iter_mut().find_map(|b|if let Block::Figure{value}=b{Some(value)}else{None}).unwrap();
    image.png=png.clone().into();image.width_mm=34.;image.height_mm=34.*2./3.;
    let vectors=BTreeMap::from([(hex::encode(Sha256::digest(&png)),vector)]);
    let fonts=ExportFonts::default();
    let baseline=print_html_with_fonts(&doc,&fonts).unwrap();
    let high=print_html_with_vectors(&doc,&fonts,&vectors).unwrap();
    assert!(high.contains("data:image/svg+xml;base64,"));
    assert!(high.contains("width:34mm;height:22.666666666666668mm"));
    assert_eq!(baseline.matches("<math").count(),high.matches("<math").count());
    assert_eq!(baseline.matches("<section").count(),high.matches("<section").count());
    assert_eq!(print_html_with_vectors(&doc,&fonts,&BTreeMap::new()).unwrap(),baseline);
    assert_eq!(image::load_from_memory(&png).unwrap().width(),30);
}

#[test]
fn vector_export_outlines_labels_and_rejects_external_or_executable_svg(){
    let fonts=ExportFonts::bundled(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../desktop/resources/fonts")).unwrap();
    let bytes=fonts.faces().into_iter().filter_map(|f|f.data.clone()).collect::<Vec<_>>();
    let svg=br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><text x="2" y="15" font-family="Liberation Serif">AB</text></svg>"#;
    let result=String::from_utf8(svg_to_vector(svg,&bytes).unwrap()).unwrap();
    assert!(!result.contains("<text"));assert!(result.contains("<path"));
    for forbidden in ["<script>1</script>","<image href='https://example.com/x.png'/>","<path onclick='1' d='M0 0L1 1'/>"]{
        let input=format!("<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'>{forbidden}</svg>");
        assert!(svg_to_vector(input.as_bytes(),&[]).is_err());
    }
}

#[test]
fn svg_print_fallback_has_resolution_independent_of_viewport_without_changing_source() {
    use math_bank_render::svg_to_print_png;
    for (width,height) in [(40,30),(178,106),(800,400),(2047,2047),(4096,2048)] {
        let svg=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 80 60\"><path d=\"M5 55L40 5L75 55Z\" fill=\"none\" stroke=\"black\"/></svg>").into_bytes();
        let original=svg.clone();
        let png=svg_to_print_png(&svg,&[]).unwrap();
        let image=image::load_from_memory(&png).unwrap();
        assert!((2048..=4096).contains(&image.width().max(image.height())));
        assert_eq!(image.width()*height,image.height()*width);
        assert_eq!(svg,original);
        // General-purpose previews retain their intrinsic-size contract.
        let preview=image::load_from_memory(&svg_to_png(&svg,&[]).unwrap()).unwrap();
        assert_eq!((preview.width(),preview.height()),(width,height));
    }
    for svg in ["<svg width='9000' height='10'/>","<svg xmlns='http://www.w3.org/2000/svg' width='40' height='20'><image href='https://invalid/x'/></svg>"] {
        assert!(svg_to_print_png(svg.as_bytes(),&[]).is_err());
    }
}
