use math_bank_core::{course_validation, export_input::{ExportFormat, ExportInput, ExportRequest, ExportSource}, export_tree::Node, print_content::prepare_print_questions, print_rules::PrintMetrics, question_edit::sanitize_edit_html};
use math_bank_render::{Block, ExportDocument, Inline, Table, TableRole, docx_bytes, print_html};
use serde_json::{Value, json};
use std::io::Read;

struct Metrics;
impl PrintMetrics for Metrics {
    fn text_width_pt(&self, text: &str, _: f64) -> Option<f64> { Some(text.chars().count() as f64 * 6.) }
    fn math_size_pt(&self, _: &Node, _: f64) -> Option<(f64,f64)> { Some((10.,18.)) }
    fn image_size_px(&self, _: &str) -> Option<(f64,f64)> { None }
}
fn document(source: &str, identity: i64) -> (ExportDocument, Value) {
    let q=json!({"id":identity,"number":"63","source_key":format!("synthetic:{identity}"),"question_type":"选择题","pages":[{"id":"first","html":source}]});
    let before=q.clone();
    let prepared=prepare_print_questions(&[q.clone()],&json!({}),&Metrics,&mut |_|panic!("no body image conversion")).unwrap();
    assert_eq!(q,before);
    let input=ExportInput{request:ExportRequest{source:ExportSource::Catalog{question_ids:vec![identity]},format:ExportFormat::Docx,teacher:false,title:None,settings:None},title:"表题回归".into(),filename:"tables.docx".into(),settings:json!({}),questions:vec![q]};
    (ExportDocument::from_prepared(&input,&prepared.questions,"test",&mut |_|panic!("no image reads")).unwrap(),prepared.questions[0].clone())
}
fn xml(doc: &ExportDocument) -> String {
    let bytes=docx_bytes(doc).unwrap();let mut zip=zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();let mut out=String::new();zip.by_name("word/document.xml").unwrap().read_to_string(&mut out).unwrap();out
}
#[test]
fn native_captions_keep_header_semantics_and_white_tables_in_both_writers() {
    let source="<p>分别根据表1与表2求解.</p><table><caption>表1</caption><thead><tr><th colspan=\"2\">数据</th></tr><tr><th>x</th><th>y</th></tr></thead><tbody><tr><td>1</td><td><math><mfrac><mn>2</mn><mn>3</mn></mfrac></math></td></tr></tbody></table><table><caption>表2</caption><tr><td>第二组</td><td>4</td></tr></table>";
    course_validation::validate_body_html(source).unwrap();assert!(sanitize_edit_html(source).unwrap().contains("<caption>表1</caption>"));
    let (doc,prepared)=document(source,4);let (_,renamed)=document(source,98001);assert_eq!(prepared["stem_html"],renamed["stem_html"]);
    fn data_tables<'a>(blocks:&'a [Block],out:&mut Vec<&'a Table>){for block in blocks {if let Block::Table{value}=block {if value.role==TableRole::Data {out.push(value);}else{for cell in value.rows.iter().flatten(){data_tables(&cell.content,out);}}}}}
    let mut tables=vec![];data_tables(&doc.questions[0].blocks,&mut tables);
    assert_eq!(tables.len(),2);assert!(tables.iter().all(|table|table.caption.is_some()));assert_eq!(tables[0].rows[0][0].column_span,2);
    let html=print_html(&doc).unwrap();assert_eq!(html.matches("<caption class=\"table-caption\">").count(),2);assert!(html.contains("<thead>"));assert!(html.contains("background:#fff"));assert!(!html.contains("#f1f4f2"));
    let xml=xml(&doc);assert!(!xml.contains("<w:shd"));assert_eq!(xml.matches("<w:tblHeader").count(),2);assert!(xml.contains("<m:f>"));
    assert!(html.contains("caption-side:bottom"));
    for title in ["表1","表2"] {let at=xml.find(&format!(">{title}</w:t>")).unwrap()+1;let paragraph=&xml[xml[..at].rfind("<w:p>").unwrap()..at];assert!(!paragraph.contains("<w:keepNext"));assert!(paragraph.contains("<w:jc w:val=\"center\""));assert!(paragraph.contains("w:right="));assert!(xml[..at].contains("</w:tbl>"));}
}
#[test]
fn legacy_tables_and_positional_text_are_not_renumbered_by_exporters() {
    let source="<p>单表如下表，单图如右图；点A在点B右侧.</p><table><tr><th>x</th><th>y</th></tr><tr><td>1</td><td>2</td></tr></table>";
    let (doc,_)=document(source,7);let html=print_html(&doc).unwrap();assert!(!html.contains("<caption"));
    // The choice-stem print rule removes only the terminal period.
    assert!(html.contains("单表如下表，单图如右图；点A在点B右侧</span>"));
    let old=json!({"role":"data","columns_mm":[15.],"rows":[[{"content":[],"column_span":1,"row_span":1,"header":false}]]});
    let table:Table=serde_json::from_value(old.clone()).unwrap();assert_eq!(table.role,TableRole::Data);assert!(table.caption.is_none());assert_eq!(serde_json::to_value(table).unwrap(),old);
}
#[test]
fn malformed_captions_are_rejected_before_html_repair_or_editing() {
    for source in ["<caption>孤立表题</caption>","<table><caption>表1</caption><caption>表2</caption><tr><td>1</td></tr></table>","<table><caption><p>错误块</p></caption><tr><td>1</td></tr></table>"] {
        assert!(course_validation::validate_body_html(source).is_err(),"{source}");assert!(sanitize_edit_html(source).is_err(),"{source}");
    }
}
#[test]
fn table_caption_retains_inline_math_and_is_scoped_to_its_own_table() {
    let (doc,_)=document("<p>材料.</p><table><caption>表<math><mn>1</mn></math></caption><tr><td>甲</td><td>乙</td></tr></table><p>后续材料.</p>",9);
    let table=doc.questions[0].blocks.iter().find_map(|b|if let Block::Table{value}=b{Some(value)}else{None}).unwrap();
    assert!(table.caption.as_ref().unwrap().iter().any(|inline|matches!(inline,Inline::Formula{..})));
    let xml=xml(&doc);let after=xml.find("后续材料").unwrap();assert!(!xml[xml[..after].rfind("<w:p>").unwrap()..after].contains("<w:keepNext"));
    let begin=xml.find("<w:tbl>").unwrap();let end=xml.find("</w:tbl>").unwrap();assert_eq!(xml[begin..end].matches("<w:keepNext").count(),2,"Both cells of the last row stay with the caption");
}

#[test]
fn adjacent_compact_tables_keep_natural_widths_and_opposite_edges() {
    let table=|label:&str|format!("<table><caption>{label}</caption><tr><th>x</th><th>y</th></tr><tr><td>1</td><td>2</td></tr></table>");
    let source=format!("<p>根据两个表格求解.</p>{}\n {}{}",table("甲"),table("乙"),table("丙"));
    let (doc,prepared)=document(&source,811);let (_,renamed)=document(&source,9901);assert_eq!(prepared["stem_html"],renamed["stem_html"]);
    let row=doc.questions[0].blocks.iter().find_map(|block|if let Block::Table{value}=block { (value.role==TableRole::DataRow).then_some(value) }else{None}).unwrap();
    assert_eq!(row.columns_mm.len(),3);assert!((row.columns_mm.iter().sum::<f64>()-175.).abs()<0.001);assert!(row.columns_mm[1]>=8.);
    for (column,cell) in [(0,&row.rows[0][0]),(2,&row.rows[0][2])] {let Block::Table{value}=cell.content.first().unwrap() else{panic!("nested data table")};assert!((row.columns_mm[column]-value.columns_mm.iter().sum::<f64>()-math_bank_core::print_rules::table_layout::CONTAINER_INK_MM).abs()<0.001);}
    assert_eq!(doc.questions[0].blocks.iter().filter(|b|matches!(b,Block::Table{value} if value.role==TableRole::Data)).count(),1,"The unmatched third table stays in order");
    let html=print_html(&doc).unwrap();assert!(html.contains("table-data-row"));
    let xml=xml(&doc);let start=xml.find("<w:tr>").unwrap();let cell=xml[start..].find("<w:tc>").unwrap()+start;
    assert!(xml[start..cell].contains("<w:cantSplit"),"The complete outer table row stays on one page");
}

#[test]
fn wide_long_unknown_and_separate_material_tables_keep_vertical_flow() {
    let short="<table><tr><td>甲</td><td>乙</td></tr></table>";
    let wide=format!("<table><tr>{}</tr></table>","<td>123456</td>".repeat(7));
    let long=format!("<table>{}</table>","<tr><td>甲</td><td>乙</td></tr>".repeat(50));
    for source in [format!("{wide}{wide}"),format!("{long}{short}"),format!("{short}<p>另一阶段的条件.</p>{short}")] {
        let (_,prepared)=document(&source,82);assert!(!prepared["stem_html"].as_str().unwrap().contains("print-table-row"));
    }
    struct Unknown;
    impl PrintMetrics for Unknown {
        fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Metrics.text_width_pt(text,font)}
        fn math_size_pt(&self,_:&Node,_:f64)->Option<(f64,f64)>{None}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    let q=json!({"id":9,"pages":[{"html":format!("<table><tr><td><math><mi>x</mi></math></td></tr></table>{short}")} ]});
    let prepared=prepare_print_questions(&[q],&json!({}),&Unknown,&mut |_|panic!()).unwrap();assert!(!prepared.questions[0]["stem_html"].as_str().unwrap().contains("print-table-row"));
}

#[test]
fn word_tables_and_merged_cells_share_exact_integer_grid_boundaries(){
    fn check(node:&Node){
        let child=|name:&str|node.children.iter().filter_map(|c|c.element()).find(|n|n.tag==name);
        if node.tag=="w:tbl" {
            let columns=child("w:tblgrid").unwrap().children.iter().filter_map(|c|c.element()).map(|n|n.attr("w:w").unwrap().parse::<i64>().unwrap()).collect::<Vec<_>>();
            let total=child("w:tblpr").unwrap().children.iter().find_map(|c|c.element().filter(|n|n.tag=="w:tblw")).unwrap().attr("w:w").unwrap().parse::<i64>().unwrap();
            assert_eq!(columns.iter().sum::<i64>(),total);
            for row in node.children.iter().filter_map(|c|c.element()).filter(|n|n.tag=="w:tr") {
                let mut column=0;
                for cell in row.children.iter().filter_map(|c|c.element()).filter(|n|n.tag=="w:tc") {
                    let props=cell.children.iter().find_map(|c|c.element().filter(|n|n.tag=="w:tcpr")).unwrap();
                    let prop=|name:&str|props.children.iter().find_map(|c|c.element().filter(|n|n.tag==name));
                    let span=prop("w:gridspan").map_or(1,|n|n.attr("w:val").unwrap().parse::<usize>().unwrap());
                    let actual=prop("w:tcw").unwrap().attr("w:w").unwrap().parse::<i64>().unwrap();
                    assert_eq!(actual,columns[column..column+span].iter().sum::<i64>());column+=span;
                }
            }
        }
        for child in node.children.iter().filter_map(|c|c.element()){check(child);}
    }
    let source=format!("<p>两个合并表头的独立数据表.</p>{0}{0}","<table><tr><th colspan=\"2\">组</th><th>1</th><th>2</th><th>3</th><th>4</th><th>5</th></tr><tr><td>甲</td><td>乙</td><td>1</td><td>2</td><td>3</td><td>4</td><td>5</td></tr></table>");
    let (doc,_)=document(&source,610);check(&math_bank_core::export_tree::parse(&xml(&doc)));
}
