use math_bank_core::{course_merge::compatibility_pages,export_tree::{Node,Tree},print_content::prepare_print_questions,print_rules::{PrintMetrics,figure_size::{resolve_print_size,figure_size_from_source,size_figures}}};
use serde_json::json;
struct Metrics;
impl PrintMetrics for Metrics {
    fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count()as f64*font)}
    fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{Some((font,font))}
    fn image_size_px(&self,source:&str)->Option<(f64,f64)>{(!source.ends_with("unknown")).then_some((1000.,400.))}
}
fn close(a:f64,b:f64){assert!((a-b).abs()<1e-6,"{a} != {b}");}
fn size(pixels:(f64,f64),kind:&str,level:&str)->(f64,f64){resolve_print_size(pixels,kind,"diagram",Some(level),None,None).unwrap()}
#[test]fn numeric_boundaries_orientation_and_reference_cap(){
    for(kind,base,factor,cap)in[("选择题",34.,1.3727922061357857,1.4),("填空题",34.,1.3727922061357857,1.4),("解答题",40.,1.15,1.15)]{
        assert_eq!(size((1000.,1000.),kind,"standard"),(base,base));
        let threshold=size((1250.,1000.),kind,"standard");close(threshold.0,base);close(threshold.1,base/1.25);
        let below=size((1249.999,1000.),kind,"standard");let above=size((1250.001,1000.),kind,"standard");
        assert_eq!(below.0,base);assert!(above.0>base&&above.0-base<0.0001);
        for pixels in [(2500.,1000.),(250.,100.),(25.,10.)]{
            let a=size(pixels,kind,"standard");close(a.0,base*factor);close(a.1,base*factor/2.5);
            let b=size((pixels.1,pixels.0),kind,"standard");let cap=(55./a.0).min(1.);close(b.0,a.1*cap);close(b.1,a.0*cap);
        }
        let a=size((2812.5,1000.),kind,"standard");close(a.0,base*cap);close(a.1,base*cap/2.8125);
        // Below either cap, retain 90%/60% of the added aspect compensation.
        let a=size((1800.,1000.),kind,"standard");let f=if kind=="解答题"{1.12}else{1.18};close(a.0,base*f);close(a.1,base*f/1.8);
        let cap_ratio=if kind=="解答题"{1.953125}else{2.608024691358025};
        let below=size((cap_ratio-0.000001,1.),kind,"standard");let above=size((cap_ratio+0.000001,1.),kind,"standard");
        assert!(below.0<base*cap);close(above.0,base*cap);
        close(size((10000.,1000.),kind,"standard").0,base*cap);
    }
    for(level,base)in[("simple",30.),("standard",34.),("complex",38.)]{close(size((3000.,1000.),"选择题",level).0,1.4*base);}
}
#[test]fn paper_bounds_manual_sizes_other_roles_and_unknown_geometry(){
    assert_eq!(size((100.,1000.),"解答题","complex"),(5.06,50.6));
    assert_eq!(resolve_print_size((100.,1000.),"解答题","diagram",None,Some(10.),None).unwrap(),(5.5,55.));
    assert_eq!(resolve_print_size((10000.,100.),"选择题","diagram",None,Some(500.),None).unwrap(),(175.,1.75));
    assert_eq!(resolve_print_size((1000.,400.),"选择题","diagram",None,Some(34.),None).unwrap(),(34.,13.6));
    for(role,expected)in[("option",(34.,13.6)),("grid",(42.5,17.)),("flowchart",(68.,27.2)),("composite",(85.,34.))]{assert_eq!(resolve_print_size((1000.,400.),"选择题",role,Some("standard"),None,None).unwrap(),expected);}
    assert_eq!(resolve_print_size((1000.,400.),"选择题","composite",Some("standard"),None,Some((1,2))).unwrap(),(68.,27.2));
    assert_eq!(figure_size_from_source("unknown","选择题","diagram",None,None,None,&Metrics).unwrap(),(34.,None));
    for pixels in [(0.,10.),(-1.,10.),(f64::NAN,1.),(1.,f64::INFINITY)]{assert!(resolve_print_size(pixels,"选择题","diagram",None,None,None).is_err());}
}
fn groups(node:&Node)->Vec<&Node>{if node.has_class("figure-group"){vec![node]}else{node.children.iter().filter_map(Tree::element).flat_map(groups).collect()}}
#[test]fn all_body_paths_reuse_and_repeated_measurement_apply_compensation_once(){
    for identity in ["arbitrary-source","renamed-unrelated"]{
        for mode in ["ordinary","authored","edited"]{
            let base=format!("{identity}-main");let reuse=format!("{identity}-repeat");
            let mut layouts=json!([{"id":"stage","layout":"text","html":"<p>根据图形填空.</p>","figures":[{"id":base,"src":"/assets/main"},{"id":reuse,"src":"/assets/old"}]}]);
            if mode=="authored"{layouts[0]["layout"]="authored".into();layouts[0]["html"]=format!("<p>根据图形填空.</p><div class=\"figure-group\" data-figure-id=\"{base}\"><img src=\"/assets/main\"></div><div class=\"figure-group\" data-figure-id=\"{reuse}\"><img src=\"/assets/old\"></div>").into();}
            let q=json!({"id":if identity=="arbitrary-source"{17}else{901},"number":if identity=="arbitrary-source"{"2"}else{"999"},"source_key":identity,"question_type":"填空题","body_edited":mode=="edited","course_layout":layouts,"pages":compatibility_pages(layouts.as_array().unwrap()).unwrap(),"print_layout":{"figures":[{"id":base,"role":"diagram","complexity":"standard"},{"id":reuse,"reuse_of":base,"repeat":true,"label":"备用图"}]}});
            let before=q.clone();let prepared=prepare_print_questions(&[q.clone()],&json!({"space_mode":"manual","answer_space":0}),&Metrics,&mut |_|panic!()).unwrap();assert_eq!(q,before);
            let mut tree=math_bank_core::export_tree::parse(prepared.questions[0]["stem_html"].as_str().unwrap());let found=groups(&tree);assert_eq!(found.len(),2);
            let widths=found.iter().map(|n|n.attr("data-print-width-mm").unwrap().parse::<f64>().unwrap()).collect::<Vec<_>>();
            for width in &widths{assert!((width-34.*1.3727922061357857).abs()<0.0001);}
            size_figures(std::slice::from_mut(&mut tree),"填空题",1,&Metrics).unwrap();
            assert_eq!(groups(&tree).iter().map(|n|n.attr("data-print-width-mm").unwrap().parse::<f64>().unwrap()).collect::<Vec<_>>(),widths);
        }
    }
}
