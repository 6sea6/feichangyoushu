//! Align terminal choice fields after numbering and local figure bands are final.
use crate::{AnswerAlignment,Block,ExportDocument,Inline,TableRole};
use math_bank_core::print_rules::PrintMetrics;

fn placement(used: Option<f64>, field: f64, width: f64, uncertainty_mm: f64) -> AnswerAlignment {
    let preferred = AnswerAlignment::default().inset_mm;
    match used {
        Some(used) if used + field + preferred + uncertainty_mm <= width + 1e-8 => {
            AnswerAlignment {
                inset_mm: preferred,
                new_line: false,
                ..Default::default()
            }
        }
        Some(used) if used + field + uncertainty_mm <= width + 1e-8 => AnswerAlignment {
            inset_mm: 0.,
            new_line: false,
            ..Default::default()
        },
        // In overflow or mixed-math wrap-risk bands, keep the right tab so an
        // actual wrap in Word/WPS always lands right-aligned, never flush-left.
        _ => AnswerAlignment {
            inset_mm: preferred,
            new_line: true,
            ..Default::default()
        },
    }
}
fn blocks(body:&mut [Block],width:f64,metrics:&(impl PrintMetrics + ?Sized)){
    for block in body {match block{
        Block::Paragraph{content}=>{
            let Some(Inline::AnswerSlot{width_mm,fence_width_mm,right_align:Some(_),..})=content.last()else{continue};
            let measured = crate::short_flow::last_line_measure(&content[..content.len()-1], width, metrics);
            let uncertainty = measured
                .map(|m| {
                    crate::short_flow::terminal_slot_uncertainty_mm(
                        m.formulas,
                        m.styled_symbols,
                        m.scripts,
                    )
                })
                .unwrap_or(0.0);
            let position = placement(measured.map(|m| m.used_mm), width_mm + fence_width_mm, width, uncertainty);
            if let Some(Inline::AnswerSlot{right_align,..})=content.last_mut(){*right_align=Some(position);}
        }
        Block::FlowBox{content,..}=>blocks(content,width,metrics),
        Block::Table{value}=>{
            for row in &mut value.rows {
                let mut column=0;
                for cell in row {
                    let end=column+cell.column_span as usize;
                    let local=value.columns_mm[column..end].iter().sum::<f64>()-crate::box_contract::answer_slot_cell_inset_mm(value.role);
                    blocks(&mut cell.content,local,metrics);column=end;
                }
            }
            if matches!(value.role,TableRole::FlowGrid|TableRole::QuestionStack){share_column(value,metrics);}
        }
        _=>{},
    }}
}
// Only the narrow prose column of a local picture band participates. Options,
// picture captions and the full-width fragments outside that band retain their
// own placement rules. Keep the prose width; move only the answer fields.
fn column_paragraphs(body:&mut [Block],f:&mut impl FnMut(&mut Vec<Inline>)){
    for block in body{match block{
        Block::Paragraph{content}=>f(content),
        Block::FlowBox{content,..}=>column_paragraphs(content,f),
        _=>{},
    }}
}
fn share_column(table:&mut crate::Table,metrics:&(impl PrintMetrics + ?Sized)){
    let Some(&width)=table.columns_mm.first()else{return};
    if table.rows.iter().any(|row|row.first().is_some_and(|c|c.header||c.column_span!=1)){return;}
    let(mut count,mut known,mut inset)=(0,true,AnswerAlignment::default().inset_mm);
    for row in &mut table.rows{if let Some(cell)=row.first_mut(){
        column_paragraphs(&mut cell.content,&mut |content|{
            let Some(Inline::AnswerSlot{width_mm,fence_width_mm,right_align:Some(position),..})=content.last()else{return};
            count+=1;
            let field=width_mm+fence_width_mm;
            let Some(measured)=crate::short_flow::last_line_measure(&content[..content.len()-1],width,metrics)else{known=false;return};
            let used = measured.used_mm;
            let uncertainty = crate::short_flow::terminal_slot_uncertainty_mm(
                measured.formulas,
                measured.styled_symbols,
                measured.scripts,
            );
            if field>width{known=false;return;}
            // Office can ignore a right tab which falls slightly before its
            // true inline footprint. Do not turn an approximate formula width
            // into a fractional shared inset: retreat the whole column to its
            // physical edge when one same-line field needs the tight fallback.
            if used+field+uncertainty<=width+1e-8&&position.follows_text(){inset=0.;}
        });
    }}
    if count<2||!known{return;}
    for row in &mut table.rows{if let Some(cell)=row.first_mut(){
        column_paragraphs(&mut cell.content,&mut |content|{
            if let Some(Inline::AnswerSlot{right_align:Some(position),..})=content.last_mut(){
                position.inset_mm=inset;position.shared_column=true;
            }
        });
    }}
}
fn slots(body:&mut [Block],f:&mut impl FnMut(&mut Option<AnswerAlignment>)){
    for block in body{match block{
        Block::Paragraph{content}|Block::CalcStep{content,..}|Block::AnswerHeading{content,..}|Block::AnswerKey{content,..}|Block::Caption{content}=>for inline in content{if let Inline::AnswerSlot{right_align,..}=inline{f(right_align);}},
        Block::FlowBox{content,..}=>slots(content,f),
        Block::Table{value}=>for cell in value.rows.iter_mut().flatten(){slots(&mut cell.content,f);},
        _=>{},
    }}
}
pub(crate) fn plan_range(
    document: &mut ExportDocument,
    range: std::ops::Range<usize>,
    metrics: &(impl PrintMetrics + ?Sized),
) {
    let body_width = document.layout_spec.body_width_mm();
    let end = range.end.min(document.questions.len());
    for i in range.start..end {
        let question = &mut document.questions[i];
        // Number/score widths must participate without saving a second number.
        let mut numbered = question.numbered_body_blocks(i + 1);
        blocks(&mut numbered, body_width, metrics);
        let mut positions = vec![];
        slots(&mut numbered, &mut |a| positions.push(*a));
        let mut positions = positions.into_iter();
        slots(&mut question.blocks, &mut |a| *a = positions.next().unwrap());
    }
}

pub(crate) fn plan(document:&mut ExportDocument,metrics:&(impl PrintMetrics + ?Sized)){
    let body_width = document.layout_spec.body_width_mm();
    plan_range(document, 0..document.questions.len(), metrics);
    for flow in &mut document.short_flows{
        blocks(&mut flow.prefix,body_width,metrics);
        let mut table=[Block::Table{value:flow.table.clone()}];blocks(&mut table,body_width,metrics);
        if let Block::Table{value}=&table[0]{flow.table=value.clone();}
        align_prefix_choice_to_flow_band(flow, body_width, metrics);
        blocks(&mut flow.suffix,body_width,metrics);
    }
}

fn first_block_is_options(blocks: &[Block]) -> bool {
    match blocks.first() {
        Some(Block::Table { value }) => value.role == TableRole::Options,
        Some(Block::FlowBox { content, .. }) => first_block_is_options(content),
        _ => false,
    }
}

fn trailing_paragraph_mut(blocks: &mut [Block]) -> Option<&mut Vec<Inline>> {
    match blocks.last_mut()? {
        Block::Paragraph { content } => Some(content),
        Block::FlowBox { content, .. } => trailing_paragraph_mut(content),
        _ => None,
    }
}

/// When a local picture band splits a choice question across its top boundary
/// (stem paragraph in `flow.prefix`, its options table at the start of `flow.table`),
/// keep the stem's terminal answer bracket aligned with the band's narrow prose column
/// whenever the stem's final line and bracket fit cleanly inside that narrow column.
fn align_prefix_choice_to_flow_band(
    flow: &mut crate::ShortQuestionFlow,
    body_width: f64,
    metrics: &(impl PrintMetrics + ?Sized),
) {
    if flow.table.role != TableRole::FlowGrid {
        return;
    }
    let Some(&narrow_width) = flow.table.columns_mm.first() else {
        return;
    };
    if narrow_width >= body_width - 1.0 {
        return;
    }
    let starts_with_options = flow
        .table
        .rows
        .first()
        .and_then(|row| row.first())
        .is_some_and(|cell| first_block_is_options(&cell.content));
    if !starts_with_options {
        return;
    }
    let Some(prefix_content) = trailing_paragraph_mut(&mut flow.prefix) else {
        return;
    };
    let Some(Inline::AnswerSlot {
        width_mm,
        fence_width_mm,
        right_align: Some(_),
        ..
    }) = prefix_content.last()
    else {
        return;
    };
    let field = width_mm + fence_width_mm;
    if field > narrow_width {
        return;
    }
    let Some(measured) = crate::short_flow::last_line_measure(
        &prefix_content[..prefix_content.len() - 1],
        body_width,
        metrics,
    ) else {
        return;
    };
    let uncertainty = crate::short_flow::terminal_slot_uncertainty_mm(
        measured.formulas,
        measured.styled_symbols,
        measured.scripts,
    );
    if measured.used_mm + field + uncertainty > narrow_width + 1e-8 {
        return;
    }
    let preferred = AnswerAlignment::default().inset_mm;
    let prefix_pos = placement(Some(measured.used_mm), field, narrow_width, uncertainty);

    let can_share_table = !flow
        .table
        .rows
        .iter()
        .any(|row| row.first().is_some_and(|c| c.header || c.column_span != 1));
    let mut table_count = 0usize;
    let mut known = can_share_table;
    let mut shared_inset = if prefix_pos.follows_text() {
        0.0
    } else {
        preferred
    };
    if can_share_table {
        for row in &mut flow.table.rows {
            if let Some(cell) = row.first_mut() {
                column_paragraphs(&mut cell.content, &mut |content| {
                    let Some(Inline::AnswerSlot {
                        width_mm,
                        fence_width_mm,
                        right_align: Some(_),
                        ..
                    }) = content.last()
                    else {
                        return;
                    };
                    table_count += 1;
                    let slot_field = width_mm + fence_width_mm;
                    let Some(m) = crate::short_flow::last_line_measure(
                        &content[..content.len() - 1],
                        narrow_width,
                        metrics,
                    ) else {
                        known = false;
                        return;
                    };
                    let u = crate::short_flow::terminal_slot_uncertainty_mm(
                        m.formulas,
                        m.styled_symbols,
                        m.scripts,
                    );
                    if slot_field > narrow_width {
                        known = false;
                        return;
                    }
                    if m.used_mm + slot_field + u <= narrow_width + 1e-8
                        && m.used_mm + slot_field + preferred + u > narrow_width + 1e-8
                    {
                        shared_inset = 0.0;
                    }
                });
            }
        }
    }

    if table_count >= 1 && known {
        for row in &mut flow.table.rows {
            if let Some(cell) = row.first_mut() {
                column_paragraphs(&mut cell.content, &mut |content| {
                    if let Some(Inline::AnswerSlot {
                        right_align: Some(position),
                        ..
                    }) = content.last_mut()
                    {
                        position.inset_mm = shared_inset;
                        position.shared_column = true;
                    }
                });
            }
        }
        if let Some(Inline::AnswerSlot { right_align, .. }) = prefix_content.last_mut() {
            *right_align = Some(AnswerAlignment {
                inset_mm: shared_inset,
                new_line: false,
                shared_column: true,
                column_width_mm: Some(narrow_width),
            });
        }
    } else if let Some(Inline::AnswerSlot { right_align, .. }) = prefix_content.last_mut() {
        *right_align = Some(AnswerAlignment {
            column_width_mm: Some(narrow_width),
            ..prefix_pos
        });
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use math_bank_core::{export_tree::Node,print_rules::PT_MM};
    struct ColumnMetrics(bool);
    impl PrintMetrics for ColumnMetrics{
        fn text_width_pt(&self,text:&str,_:f64)->Option<f64>{self.0.then_some(text.chars().count()as f64/PT_MM)}
        fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{self.0.then_some(font)}
        fn math_size_pt(&self,_:&Node,font:f64)->Option<(f64,f64)>{self.0.then_some((font,font))}
        fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
    }
    fn field(chars:usize)->Block{
        Block::Paragraph{content:vec![Inline::Text{text:"甲".repeat(chars),style:crate::TextStyle::Normal},Inline::AnswerSlot{width_mm:8.,fence_width_mm:2.,parentheses:Some("()".into()),marker_width_mm:0.,right_align:Some(Default::default())}]}
    }
    fn grid(long:usize)->crate::Table{
        let cell=|content|crate::TableCell{content,column_span:1,row_span:1,header:false};
        crate::Table{role:TableRole::FlowGrid,caption:None,columns_mm:vec![100.,3.,72.],rows:vec![
            vec![cell(vec![Block::FlowBox{content:vec![field(long)],height_mm:10.,gap_before_mm:0.}]),cell(vec![]),cell(vec![])],
            vec![cell(vec![field(10)]),cell(vec![]),cell(vec![])],
        ]}
    }
    #[test]fn local_band_fields_share_a_safe_axis_without_changing_prose_or_ordinary_fields(){
        for role in [TableRole::FlowGrid,TableRole::QuestionStack]{for (long,expected) in [(50,AnswerAlignment::default().inset_mm),(87,0.),(90,0.),(95,AnswerAlignment::default().inset_mm)]{
            let mut d=crate::prototype_document();d.questions.truncate(1);
            d.questions[0].number_embedded=true;d.questions[0].answer_lines=0;
            let mut table=grid(long);table.role=role;
            d.questions[0].blocks=vec![field(20),Block::Table{value:table},field(20)];
            let before=d.clone();plan(&mut d,&ColumnMetrics(true));
            let mut positions=vec![];slots(&mut d.questions[0].blocks,&mut |p|positions.push(p.unwrap()));
            assert_eq!(positions.len(),4);
            assert_eq!(positions[0],AnswerAlignment::default());assert_eq!(positions[3],AnswerAlignment::default());
            for p in &positions[1..3]{assert!(p.shared_column);assert!(!p.follows_text());assert!((p.inset_mm-expected).abs()<1e-8);}
            assert_eq!(positions[1].new_line,long==95);
            let once=d.clone();plan(&mut d,&ColumnMetrics(true));assert_eq!(once,d);
            let mut renamed=before.clone();renamed.questions[0].stable_id="different".into();renamed.questions[0].original_number="207".into();plan(&mut renamed,&ColumnMetrics(true));
            let mut renamed_positions=vec![];slots(&mut renamed.questions[0].blocks,&mut |p|renamed_positions.push(p.unwrap()));assert_eq!(positions,renamed_positions);
            let mut cleaned=d.clone();let mut original=before;
            for value in [&mut cleaned,&mut original]{slots(&mut value.questions[0].blocks,&mut |p|*p=None);}
            assert_eq!(cleaned,original,"Only terminal placement metadata may change");
            let html=crate::print_html(&d).unwrap();assert_eq!(html.matches("data-shared-column=\"1\"").count(),2);
            let mut zip=zip::ZipArchive::new(std::io::Cursor::new(crate::docx_bytes(&d).unwrap())).unwrap();
            let mut xml=String::new();std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(),&mut xml).unwrap();
            let target=((100.-expected)*1440./25.4).round() as u32;
            assert_eq!(xml.matches(&format!("w:val=\"right\" w:pos=\"{target}\"")).count(),2);
            assert!(!xml.contains("<w:br/>"),"Shared alignment must not insert estimated hard breaks");
        }}
    }
    #[test]fn old_models_single_fields_unknown_geometry_and_other_tables_keep_existing_fallbacks(){
        let old:AnswerAlignment=serde_json::from_value(serde_json::json!({"inset_mm":0.,"new_line":false})).unwrap();
        assert!(!old.shared_column&&old.follows_text());
        for (role,known,single) in [(TableRole::Layout,true,false),(TableRole::FlowGrid,false,false),(TableRole::FlowGrid,true,true)]{
            let mut value=grid(90);value.role=role;if single{value.rows.pop();}
            let mut body=vec![Block::Table{value}];blocks(&mut body,175.,&ColumnMetrics(known));
            let mut positions=vec![];slots(&mut body,&mut |p|positions.push(p.unwrap()));
            assert!(positions.iter().all(|p|!p.shared_column));
            if known{assert!(positions[0].follows_text());}else{assert!(positions[0].new_line);}
        }
    }
    #[test]fn tight_same_line_follows_text_while_wrapped_fields_keep_their_inset(){
        let inset=AnswerAlignment::default().inset_mm;
        assert_eq!(placement(Some(70.),10.,100.,0.),AnswerAlignment{inset_mm:inset,new_line:false,..Default::default()});
        assert_eq!(placement(Some(87.),10.,100.,0.),AnswerAlignment{inset_mm:0.,new_line:false,..Default::default()});
        assert_eq!(placement(Some(93.),10.,100.,0.),AnswerAlignment{inset_mm:inset,new_line:true,..Default::default()});
        assert!(placement(None,10.,90.,0.).new_line);
        assert_eq!(placement(Some(0.),8.,10.,0.).inset_mm,0.);
        // In the mixed-math uncertainty band (slack < uncertainty), keep the right tab
        // so an actual Office wrap lands right-aligned rather than flush-left.
        let risky = placement(Some(89.2), 10., 100., 1.4);
        assert!(risky.new_line && !risky.follows_text() && (risky.inset_mm - inset).abs() < 1e-8);
    }
    #[test]fn closing_punctuation_retreat_is_included_before_selecting_inline_fallback(){
        use math_bank_core::{export_tree::Node,print_rules::{PrintMetrics,PT_MM}};
        struct Metrics;
        impl PrintMetrics for Metrics{
            fn text_width_pt(&self,text:&str,font:f64)->Option<f64>{Some(text.chars().count()as f64*font)}
            fn text_height_pt(&self,_:&str,font:f64)->Option<f64>{Some(font)}
            fn math_size_pt(&self,_:&Node,_:f64)->Option<(f64,f64)>{None}
            fn image_size_px(&self,_:&str)->Option<(f64,f64)>{None}
        }
        for (width,prefix,punctuation,tail,last_chars) in [(175.,47,"，",43,45.),(175.,46,"，。",42,45.),(90.,24,"，",20,22.)]{
            let content=[Inline::Text{text:format!("{}{}{}","甲".repeat(prefix),punctuation,"乙".repeat(tail)),style:crate::TextStyle::Normal}];
            let used=crate::short_flow::last_line_width(&content,width,&Metrics).unwrap();
            assert!((used-last_chars*10.5*PT_MM).abs()<1e-8);
            let position=placement(Some(used),10.,width,0.);
            assert!(position.new_line&&!position.follows_text(),"Punctuation cannot begin the previous wrap's next line");
        }
    }
    #[test]fn mixed_math_wrap_risk_preserves_right_tab_and_counts_extra_line_in_page_fit(){
        let mut d = crate::prototype_document();
        d.questions.truncate(1);
        d.questions[0].number_embedded = true;
        d.questions[0].answer_lines = 0;
        let formula = || Inline::Formula { value: crate::Math::identifier("x") };
        // ColumnMetrics gives 1 char = 1/PT_MM pt -> 1 mm, formula = 10.5 pt = 3.704 mm.
        // 4 formulas = 14.817 mm + 150 chars = 164.817 mm, slot = 10 mm -> raw slack = 0.183 mm,
        // but 4 formulas carry 1.40 mm uncertainty so it must NOT drop the right tab.
        let content = vec![
            Inline::Text { text: "甲".repeat(150), style: crate::TextStyle::Normal },
            formula(), formula(), formula(), formula(),
            Inline::AnswerSlot {
                width_mm: 8.,
                fence_width_mm: 2.,
                parentheses: Some("()".into()),
                marker_width_mm: 0.,
                right_align: Some(Default::default()),
            },
        ];
        d.questions[0].blocks = vec![Block::Paragraph { content: content.clone() }];
        plan(&mut d, &ColumnMetrics(true));
        let Block::Paragraph { content: planned } = &d.questions[0].blocks[0] else { panic!() };
        let Some(Inline::AnswerSlot { right_align: Some(pos), .. }) = planned.last() else { panic!() };
        assert!(pos.new_line && !pos.follows_text(), "Wrap-risk mixed-math slot must keep its right tab");
        let lines = crate::page_fit::reader_lines(planned, 175., 10.5, &ColumnMetrics(true), false, true).unwrap();
        assert_eq!(lines.len(), 2, "page_fit must predict the same wrap line as answer_alignment");
    }

    #[test]
    fn side_column_narrowing_and_fallback_math_symbols_replan_with_right_tab() {
        let mut d = crate::prototype_document();
        d.questions.truncate(1);
        d.questions[0].number_embedded = true;
        d.questions[0].answer_lines = 0;
        let cell = |content| crate::TableCell { content, column_span: 1, row_span: 1, header: false };
        let stem = Block::Paragraph {
            content: vec![
                Inline::Text { text: "△".into(), style: crate::TextStyle::Normal },
                Inline::Text { text: "AEC".into(), style: crate::TextStyle::Variable },
                Inline::Text { text: "≌△".into(), style: crate::TextStyle::Normal },
                Inline::Text { text: "AFB".into(), style: crate::TextStyle::Variable },
                Inline::Text { text: "甲".repeat(118), style: crate::TextStyle::Normal },
                Inline::AnswerSlot {
                    width_mm: 8.,
                    fence_width_mm: 2.,
                    parentheses: Some("()".into()),
                    marker_width_mm: 0.,
                    right_align: Some(Default::default()),
                },
            ],
        };
        // Initially left column = 138 mm -> 127 chars + 10 mm slot = 137 mm <= 138 mm.
        d.questions[0].blocks = vec![Block::Table {
            value: crate::Table {
                role: TableRole::Layout,
                caption: None,
                columns_mm: vec![138., 3., 34.],
                rows: vec![vec![cell(vec![stem]), cell(vec![]), cell(vec![])]],
            },
        }];
        plan(&mut d, &ColumnMetrics(true));
        // Simulate side-figure enlargement shrinking left column from 138 mm to 133 mm.
        if let Block::Table { value } = &mut d.questions[0].blocks[0] {
            value.columns_mm = vec![133., 3., 39.];
        }
        plan_range(&mut d, 0..1, &ColumnMetrics(true));
        let Block::Table { value } = &d.questions[0].blocks[0] else { panic!() };
        let Block::Paragraph { content } = &value.rows[0][0].content[0] else { panic!() };
        let Some(Inline::AnswerSlot { right_align: Some(pos), .. }) = content.last() else { panic!() };
        assert!(pos.new_line && !pos.follows_text(), "Narrowed side column must restore right tab: {pos:?}");
    }

    #[test]
    fn prefix_choice_stem_shares_narrow_flow_band_axis_in_docx_and_html() {
        let cell = |content| crate::TableCell { content, column_span: 1, row_span: 1, header: false };
        let opts = Block::Table {
            value: crate::Table {
                role: TableRole::Options,
                caption: None,
                columns_mm: vec![50., 50.],
                rows: vec![vec![
                    cell(vec![Block::Paragraph { content: vec![Inline::Text { text: "A.1".into(), style: crate::TextStyle::Normal }] }]),
                    cell(vec![Block::Paragraph { content: vec![Inline::Text { text: "B.2".into(), style: crate::TextStyle::Normal }] }]),
                ]],
            },
        };
        let mut d = crate::prototype_document();
        d.questions.truncate(2);
        for q in &mut d.questions {
            q.kind = crate::QuestionKind::Choice;
            q.allow_neighbour_flow = true;
            q.number_embedded = true;
            q.answer_lines = 0;
            q.blocks = vec![field(20)];
        }
        d.short_flows = vec![crate::ShortQuestionFlow {
            first: 0,
            count: 2,
            prefix: vec![Block::FlowBox { content: vec![field(30)], height_mm: 6., gap_before_mm: 0. }],
            table: crate::Table {
                role: TableRole::FlowGrid,
                caption: None,
                columns_mm: vec![125., 3., 47.],
                rows: vec![
                    vec![cell(vec![Block::FlowBox { content: vec![opts], height_mm: 6., gap_before_mm: 0. }]), cell(vec![]), cell(vec![])],
                    vec![cell(vec![Block::FlowBox { content: vec![field(25)], height_mm: 6., gap_before_mm: 0. }]), cell(vec![]), cell(vec![])],
                ],
            },
            suffix: vec![],
            owner_offset: 1,
            borrowed_above: 1,
            borrowed_below: 0,
            existing_space: false,
        }];
        plan(&mut d, &ColumnMetrics(true));
        let mut positions = vec![];
        slots(&mut d.short_flows[0].prefix, &mut |p| positions.push(p.unwrap()));
        let mut table_blocks = vec![Block::Table { value: d.short_flows[0].table.clone() }];
        slots(&mut table_blocks, &mut |p| positions.push(p.unwrap()));
        assert_eq!(positions.len(), 2);
        assert!(positions[0].shared_column && positions[1].shared_column);
        assert_eq!(positions[0].column_width_mm, Some(125.));
        assert!((positions[0].inset_mm - positions[1].inset_mm).abs() < 1e-8);
        // DOCX right tab pos matches identically on both prefix stem and band stem
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(crate::docx_bytes(&d).unwrap())).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml).unwrap();
        let target = ((125. - positions[0].inset_mm) * 1440. / 25.4).round() as u32;
        assert_eq!(xml.matches(&format!("w:val=\"right\" w:pos=\"{target}\"")).count(), 2);
        let html = crate::print_html(&d).unwrap();
        assert!(html.contains("data-column-width-mm=\"125\""));
        assert_eq!(html.matches("data-shared-column=\"1\"").count(), 2);

        // Overflow guard: a prefix stem wider than the narrow column must not be pulled left
        d.short_flows[0].prefix = vec![Block::FlowBox { content: vec![field(130)], height_mm: 6., gap_before_mm: 0. }];
        plan(&mut d, &ColumnMetrics(true));
        let mut wide_pos = vec![];
        slots(&mut d.short_flows[0].prefix, &mut |p| wide_pos.push(p.unwrap()));
        assert_eq!(wide_pos[0].column_width_mm, None);
    }

    #[test]
    fn dense_script_formulas_expand_terminal_slot_uncertainty_above_base_cap() {
        let base_cap = crate::short_flow::terminal_slot_uncertainty_mm(6, 0, 0);
        let dense_scripts = crate::short_flow::terminal_slot_uncertainty_mm(6, 0, 11);
        assert!((base_cap - 2.0).abs() < 1e-8);
        assert!(
            dense_scripts > base_cap + 1.0,
            "Dense consecutive scripts must raise wrap-risk uncertainty: {dense_scripts}"
        );
        let math = crate::parse_mathml(
            "<math><mrow><mi>△</mi><msub><mi>A</mi><mn>1</mn></msub><msub><mi>B</mi><mn>1</mn></msub><msub><mi>C</mi><mn>1</mn></msub></mrow></math>",
        )
        .unwrap();
        assert_eq!(crate::short_flow::math_script_count(&math), 3);
    }
}
