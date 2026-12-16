//! Typed printing adapter. Inputs are export copies prepared by the shared core rules.
use crate::{
    Block, ExportDocument, ExportQuestion, Figure, Inline, QuestionKind, RenderError, Result,
    ReviewedAnswer, Table, TableCell, TableRole, TextFormatting, TextScript,
};
use math_bank_core::{
    export_input::ExportInput,
    export_tree::{Node, SKIP_TAGS, Tree},
    print_rules::figure_size,
};
use serde_json::Value;

fn invalid(message: &str) -> RenderError {
    RenderError::Invalid(message.into())
}
fn mark_answer_key_keep_next(blocks: &mut [Block]) {
    let len = blocks.len();
    for i in 0..len {
        let followed_by_solution = matches!(
            blocks.get(i + 1),
            Some(next) if !matches!(next, Block::AnswerHeading { .. })
        );
        if let Block::AnswerKey { keep_next, .. } = &mut blocks[i] {
            if *keep_next {
                *keep_next = i + 1 < len;
            } else {
                *keep_next = followed_by_solution;
            }
        }
    }
}

fn protected_figure_slot(node:&Node)->bool {
    ["anchored-figure","source-panel","option-figure"].iter().any(|c|node.has_class(c))
        || node.attr("data-print-role")==Some("option")
        || node.children.iter().filter_map(Tree::element).any(protected_figure_slot)
}
type Assets<'a> = dyn FnMut(&str) -> Result<Vec<u8>> + 'a;
type PngAssets<'a> = dyn FnMut(&str) -> Result<crate::PngBytes> + 'a;

fn eligible_inline_short_single_figure(source: &Value, prepared: &Value) -> bool {
    let kind = math_bank_core::export_input::question_type(prepared);
    if !matches!(kind.as_str(), "选择题" | "填空题") {
        return false;
    }
    if tail_policy(source, false, 0) != crate::TailPolicy::AutoFigures {
        return false;
    }
    if source
        .get("pages")
        .and_then(Value::as_array)
        .is_some_and(|pages| pages.len() > 1)
    {
        return false;
    }
    if prepared["answer_space"].as_f64().unwrap_or(0.) > 0.
        || source
            .get("_print_source_answer_space")
            .unwrap_or(&source["answer_space"])
            .as_f64()
            .unwrap_or(0.)
            > 0.
    {
        return false;
    }
    if let Some(figs) = source["print_layout"]["figures"].as_array() {
        for fig in figs {
            if fig.get("width_mm").is_some_and(|v| !v.is_null())
                || fig.get("panel_grid").is_some_and(|v| !v.is_null())
                || fig.get("usage").and_then(Value::as_str) == Some("on_figure")
                || fig.get("role").and_then(Value::as_str) == Some("option")
            {
                return false;
            }
        }
    }
    let Some(stem) = prepared["stem_html"].as_str() else {
        return false;
    };
    if [
        "print-layout-right",
        "print-layout-side",
        "print-on-figure-answer",
        "anchored-figure",
        "source-panel",
        "graphic-options",
        "option-figure",
        "page-break",
        "data-print-panel-rows",
        "data-print-panel-columns",
        "data-print-usage=\"on_figure\"",
    ]
    .iter()
    .any(|kw| stem.contains(kw))
    {
        return false;
    }
    let tree = math_bank_core::export_tree::parse(stem);
    let mut free_groups = 0usize;
    let mut all_auto = true;
    fn inspect(n: &Node, free_groups: &mut usize, all_auto: &mut bool) -> bool {
        if matches!(n.tag.as_str(), "table") {
            return false;
        }
        if n.has_class("figure-group") {
            *free_groups += 1;
            if n.attr("data-print-auto-width") != Some("true")
                || n.attr("data-print-panel-rows").is_some()
                || n.attr("data-print-panel-columns").is_some()
                || n.attr("data-print-role") == Some("option")
            {
                *all_auto = false;
            }
            return true;
        }
        n.children
            .iter()
            .filter_map(Tree::element)
            .all(|c| inspect(c, free_groups, all_auto))
    }
    inspect(&tree, &mut free_groups, &mut all_auto) && free_groups == 1 && all_auto
}

fn tail_policy(source:&Value,inline_teacher:bool,answer_lines:u8)->crate::TailPolicy {
    use crate::TailPolicy::*;
    let layout=&source["print_layout"];
    if inline_teacher || ["layout","figure_flow"].iter().any(|k|layout[*k].as_str().is_some_and(|v|v!="auto")) {return Protected;}
    let html = source["pages"].as_array().map(|pages| pages.iter()
        .filter_map(|p| p["html"].as_str().or_else(|| p.as_str())).collect::<String>())
        .filter(|html| !html.is_empty()).unwrap_or_else(|| source["stem_html"].as_str().unwrap_or("").to_owned());
    let tree=math_bank_core::export_tree::parse(&html);
    fn fixed_width(n: &Node) -> bool {
        if n.tag == "img" || n.has_class("figure-group") {
            if n.attr("data-print-auto-width") == Some("true") { return false; }
            if n.has_attr("data-print-width-mm") { return true; }
        }
        n.children.iter().filter_map(Tree::element).any(fixed_width)
    }
    fn protected(n:&Node)->bool {
        ["table"].contains(&n.tag.as_str()) || ["anchored-figure","figure-anchor","source-panel","explicit-gap","page-break"].iter().any(|c|n.has_class(c))
            || n.children.iter().filter_map(Tree::element).any(protected)
    }
    if protected(&tree){return Protected;}
    // Working lines are a fixed budget, not a ban on recovering surrounding
    // paragraph gaps. Keep picture dimensions unchanged when that budget exists.
    if answer_lines>0 || fixed_width(&tree) || layout["figures"].as_array().is_some_and(|fs|fs.iter().any(|f|f.get("width_mm").is_some() || f["role"].as_str().is_some_and(|r|["option","material"].contains(&r)))) {SpacingOnly}else{AutoFigures}
}
#[cfg(test)]mod tail_policy_tests{
    use super::*;use serde_json::json;
    #[test]
    fn an_explicit_width_in_editable_html_keeps_its_size_permission() {
        for (attr, expected) in [
            (r#"data-print-width-mm="49""#, crate::TailPolicy::SpacingOnly),
            (r#"data-print-width-mm="49" data-print-auto-width="true""#, crate::TailPolicy::AutoFigures),
        ] {
            for html in [format!("<div class='figure-group' {attr}><img></div>"), format!("<img {attr}>")] {
                for source in [json!({"pages":[{"html":html}]}), json!({"pages":[html]}), json!({"stem_html":html})] {
                    assert_eq!(tail_policy(&source, false, 0), expected);
                }
            }
        }
    }
    #[test]fn solution_eligibility_is_independent_and_explicit_boundaries_protect(){
        let mut q=json!({"question_type":"解答题","pages":[{"html":"<p>条件.</p><div class=\"figure-group\"><img src=\"/assets/x.png\"></div>"}]});
        assert_eq!(tail_policy(&q,false,0),crate::TailPolicy::AutoFigures);
        assert_eq!(tail_policy(&q,true,0),crate::TailPolicy::Protected);
        for lines in [1,2,30]{assert_eq!(tail_policy(&q,false,lines),crate::TailPolicy::SpacingOnly);}
        q["print_layout"]=json!({"figures":[{"width_mm":40}]});assert_eq!(tail_policy(&q,false,0),crate::TailPolicy::SpacingOnly);
        q["pages"][0]["html"]="<div class=\"anchored-figure\"><img src=\"/assets/x.png\"></div>".into();assert_eq!(tail_policy(&q,false,0),crate::TailPolicy::Protected);
        for html in ["<div class=\"explicit-gap\"></div>","<div class=\"page-break\"></div>","<table><tr><td>Material</td></tr></table>"]{
            q["pages"][0]["html"]=html.into();assert_eq!(tail_policy(&q,false,30),crate::TailPolicy::Protected);
        }
        q["pages"][0]["html"]="<p>Ordinary condition.</p>".into();q["print_layout"]["layout"]="right".into();assert_eq!(tail_policy(&q,false,30),crate::TailPolicy::Protected);
    }
}

impl ExportDocument {
    pub fn from_prepared(
        input: &ExportInput,
        questions: &[Value],
        revision: &str,
        assets: &mut Assets<'_>,
    ) -> Result<Self> {
        Self::from_prepared_with_progress(input,questions,revision,assets,&mut |_,_|{})
    }
    pub fn from_prepared_with_progress(
        input:&ExportInput,
        questions:&[Value],
        revision:&str,
        assets:&mut Assets<'_>,
        progress:&mut dyn FnMut(usize,usize),
    )->Result<Self>{
        Self::from_prepared_with_spec_and_progress(input,questions,revision,crate::PrintLayoutSpec::standard_a4(),assets,progress)
    }
    pub fn from_prepared_with_spec_and_progress(
        input:&ExportInput,
        questions:&[Value],
        revision:&str,
        layout_spec:crate::PrintLayoutSpec,
        assets:&mut Assets<'_>,
        progress:&mut dyn FnMut(usize,usize),
    )->Result<Self>{
        let mut png_pool = std::collections::HashMap::<String, crate::PngBytes>::new();
        let mut shared_assets = |source: &str| -> Result<crate::PngBytes> {
            let raw = assets(source)?;
            if let Some(existing) = png_pool.get(source) {
                if existing.as_slice() == raw.as_slice() {
                    return Ok(existing.clone());
                }
            }
            let shared = crate::PngBytes::from(raw);
            png_pool.insert(source.to_owned(), shared.clone());
            Ok(shared)
        };
        Self::from_prepared_shared_with_spec_and_progress(
            input,
            questions,
            revision,
            layout_spec,
            &mut shared_assets,
            progress,
        )
    }
    pub fn from_prepared_shared_with_spec_and_progress(
        input:&ExportInput,
        questions:&[Value],
        revision:&str,
        layout_spec:crate::PrintLayoutSpec,
        assets:&mut PngAssets<'_>,
        progress:&mut dyn FnMut(usize,usize),
    )->Result<Self>{
        Self::from_prepared_with_measurements(input, questions, revision, layout_spec, assets, None, progress)
    }

    pub fn from_prepared_with_measurements(
        input:&ExportInput,
        questions:&[Value],
        revision:&str,
        layout_spec:crate::PrintLayoutSpec,
        assets:&mut PngAssets<'_>,
        metrics: Option<&dyn math_bank_core::print_rules::PrintMetrics>,
        progress:&mut dyn FnMut(usize,usize),
    )->Result<Self>{
        Self::from_prepared_cancellable(input,questions,revision,layout_spec,assets,metrics,progress,&||false)
    }
    pub fn from_prepared_cancellable(
        input:&ExportInput,
        questions:&[Value],
        revision:&str,
        layout_spec:crate::PrintLayoutSpec,
        assets:&mut PngAssets<'_>,
        metrics: Option<&dyn math_bank_core::print_rules::PrintMetrics>,
        progress:&mut dyn FnMut(usize,usize),
        cancelled:&dyn Fn()->bool,
    )->Result<Self>{
        if questions.is_empty() || questions.len() != input.questions.len() {
            return Err(invalid("打印整理不能增删所选题目"));
        }
        let body_width = layout_spec.body_width_mm();
        let mut png_pool = std::collections::HashMap::<String, crate::PngBytes>::new();
        let mut pooled_assets = |source: &str| -> Result<crate::PngBytes> {
            let shared = assets(source)?;
            if let Some(existing) = png_pool.get(source) {
                if existing == &shared {
                    return Ok(existing.clone());
                }
            }
            png_pool.insert(source.to_owned(), shared.clone());
            Ok(shared)
        };
        let mut result = vec![];
        let mode = input.print_mode();
        let mut appendix = crate::answer::Appendix::new(mode.is_compact_appendix());
        let mut question_number = 0usize;
        for (index, (question, source)) in questions.iter().zip(&input.questions).enumerate() {
            if cancelled(){return Err(invalid("已取消"));}
            progress(index,questions.len());
            if question.get("id") != source.get("id")
                || question.get("source_key") != source.get("source_key")
            {
                return Err(invalid("打印整理改变了题目身份或选择顺序"));
            }
            let kind = math_bank_core::export_input::question_type(question);
            let is_knowledge_card = kind == "待判断";
            if !is_knowledge_card {
                question_number += 1;
            }
            let context=|error:RenderError| RenderError::Invalid(format!("导出第{}题（原题号 {}，身份 {}）转换失败：{error}",index+1,source["number"].as_str().unwrap_or("未标注"),source["source_key"].as_str().unwrap_or("未知")));
            let mut body = vec![];
            if let Some(pages) = question.get("pages").and_then(Value::as_array) {
                for page in pages {
                    if let Some(html) = page
                        .get("html")
                        .and_then(Value::as_str)
                        .or_else(|| page.as_str())
                        .filter(|html| !html.trim().is_empty())
                    {
                        body.extend(markup(
                            html,
                            &kind,
                            body_width,
                            TextFormatting::default(),
                            &mut pooled_assets,
                        ).map_err(context)?);
                    }
                }
            }
            if body.is_empty() {
                if let Some(html) = question
                    .get("stem_html")
                    .and_then(Value::as_str)
                    .filter(|html| !html.is_empty())
                {
                    body = markup(html, &kind, body_width, TextFormatting::default(), &mut pooled_assets).map_err(context)?;
                } else {
                    body.push(Block::Paragraph {
                        content: vec![Inline::StyledText {
                            text: question
                                .get("plain_text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .replace('。', "."),
                            formatting: Default::default(),
                        }],
                    });
                }
            }
            // Export input resolves formal answers or explicitly marked pending drafts.
            // A student render never materializes answer blocks or their assets.
            let answer = if mode.includes_answers() && !is_knowledge_card {
                match question
                    .get("answer_html")
                    .and_then(Value::as_str)
                    .filter(|html| !html.trim().is_empty())
                {
                    Some(html) => {
                        let mut view = crate::answer::Answer::parse(html);
                        if mode.is_compact_appendix() {
                            if let Some(key) = view.classify_key(&kind, body_width, metrics) {
                                match key {
                                    crate::answer::CompactKey::Choice(letter) => {
                                        appendix.push_choice(question_number, letter, view.pending);
                                    }
                                    crate::answer::CompactKey::Fill { html: key_html, width_mm } => {
                                        appendix.push_fill(question_number, key_html, width_mm, view.pending);
                                    }
                                }
                                None
                            } else {
                                let heading_prefix = format!("第 {} 题*　答案：", question_number);
                                let merged_key = view.take_short_inline_key(&kind, 24, &heading_prefix, body_width, metrics);
                                crate::answer_figures::prepare(&mut view.root, &kind, layout_spec.figure_area(), metrics, &mut pooled_assets).map_err(context)?;
                                appendix.push_full(question_number, view, merged_key);
                                None
                            }
                        } else if mode.has_appendix() {
                            let heading_prefix = if view.pending {
                                format!("第 {} 题{}　答案：", question_number, math_bank_core::retrieval::NOTE)
                            } else {
                                format!("第 {} 题　答案：", question_number)
                            };
                            let merged_key = view.take_short_inline_key(&kind, 24, &heading_prefix, body_width, metrics);
                            crate::answer_figures::prepare(&mut view.root, &kind, layout_spec.figure_area(), metrics, &mut pooled_assets).map_err(context)?;
                            appendix.push_full(question_number, view, merged_key);
                            None
                        } else {
                            let heading_prefix = if view.pending {
                                format!("{}　答案：", view.heading())
                            } else {
                                view.heading().to_owned()
                            };
                            let merged_key = view.take_short_inline_key(&kind, 24, &heading_prefix, body_width, metrics);
                            crate::answer_figures::prepare(&mut view.root, &kind, layout_spec.figure_area(), metrics, &mut pooled_assets).map_err(context)?;
                            let mut blocks = markup(&view.root.serialize(), &kind, body_width, Default::default(), &mut pooled_assets).map_err(context)?;
                            mark_answer_key_keep_next(&mut blocks);
                            let has_body = !blocks.is_empty();
                            let heading_html = match &merged_key {
                                Some(key_node) => {
                                    let inner = crate::answer::inline_key_html(key_node);
                                    if view.pending {
                                        format!("<p class=\"appendix-heading{}\"><strong>{}</strong>　<strong>答案：</strong>{inner}</p>", if has_body { "" } else { " appendix-heading-leaf" }, view.heading())
                                    } else {
                                        format!("<p class=\"appendix-heading{}\"><strong>{}</strong>{inner}</p>", if has_body { "" } else { " appendix-heading-leaf" }, view.heading())
                                    }
                                }
                                None => format!("<p class=\"appendix-heading{}\"><strong>{}</strong></p>", if has_body { "" } else { " appendix-heading-leaf" }, view.heading()),
                            };
                            let mut heading_blocks = markup(&heading_html, &kind, body_width, Default::default(), &mut pooled_assets).map_err(context)?;
                            heading_blocks.append(&mut blocks);
                            Some(ReviewedAnswer {
                                reviewed: true,
                                pending: view.pending,
                                spacing_reduction: 0,
                                blocks: heading_blocks,
                            })
                        }
                    }
                    None => {
                        if is_knowledge_card {
                            None
                        } else if mode.has_appendix() {
                            appendix.push_missing(question_number);
                            None
                        } else {
                            Some(ReviewedAnswer {
                                reviewed: true,
                                pending: false,
                                spacing_reduction: 0,
                                blocks: vec![Block::AnswerHeading {
                                    content: vec![Inline::StyledText {
                                        text: crate::answer::MISSING_INLINE_NOTICE.into(),
                                        formatting: TextFormatting { bold: true, ..Default::default() },
                                    }],
                                    keep_next: false,
                                }],
                            })
                        }
                    }
                }
            } else {
                None
            };
            let score = match math_bank_core::export_input::question_number_score(question) {
                Some(value) => Some(
                    value
                        .as_f64()
                        .filter(|score| score.is_finite())
                        .ok_or_else(|| invalid("题目分值不是有限数字"))?,
                ),
                None => None,
            };
            let lines = if ["选择题", "填空题"].contains(&kind.as_str()) {
                0
            } else {
                question
                    .get("answer_space")
                    .map(|value| {
                        value
                            .as_u64()
                            .filter(|lines| *lines <= 30)
                            .ok_or_else(|| invalid("答题空行数须为0至30"))
                    })
                    .transpose()?
                    .unwrap_or(0) as u8
            };
            let explicit_source_space = source
                .get("_print_source_answer_space")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                > 0.0;
            let auto_answer_lines = mode.student_front()
                && lines > 0
                && input.settings["space_mode"].as_str().unwrap_or("auto") == "auto"
                && !explicit_source_space
                && crate::model::split_working_tail(&body).1.is_empty();
            result.push(ExportQuestion {
                stable_id: question["source_key"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| question["id"].to_string()),
                original_number: math_bank_core::classroom_catalog::label(
                    question,
                    &if is_knowledge_card { String::new() } else { question_number.to_string() },
                ),
                display_number: (!is_knowledge_card).then_some(question_number),
                kind: match kind.as_str() {
                    "选择题" => QuestionKind::Choice,
                    "填空题" => QuestionKind::Fill,
                    _ => QuestionKind::Solution,
                },
                score,
                section_heading: source["_print_section_heading"].as_str().map(str::to_owned),
                number_embedded: question["_print_number_embedded"] == true || is_knowledge_card,
                blocks: body,
                answer_lines: lines,
                auto_answer_lines,
                answer,
                figure_group_start: question["_figure_batch_start"] == true,
                figure_group_end: question["_figure_batch_end"] == true,
                keep_figure_group: false,
                trim_figure_tail: false,
                compact_spacing: false,
                spacing_reduction: 0,
                extra_leading_pt: 0,
                extra_working_line_percent: 0,
                tight_line_spacing: false,
                keep_short_intro: false,
                keep_question_body: false,
                keep_trailing_answer_space: false,
                allow_body_split: false,
                tail_policy: tail_policy(source,mode.inline_teacher(),lines),
                allow_neighbour_flow: mode.student_front() && ["选择题","填空题"].contains(&kind.as_str())
                    && question["pages"].as_array().is_some_and(|pages|pages.len()==1)
                    && question["print_layout"]["figure_flow"].as_str().unwrap_or("auto")=="auto"
                    && question["print_layout"]["layout"].as_str().unwrap_or("auto")=="auto"
                    && question["answer_space"].as_f64().unwrap_or(0.)==0.
                    && source.get("_print_source_answer_space").unwrap_or(&source["answer_space"]).as_f64().unwrap_or(0.)==0.,
                flow_context: ["group","chapter","lesson","section"].iter().map(|key|source[*key].as_str().unwrap_or("")).collect::<Vec<_>>().join("\u{1f}"),
            });
            progress(index+1,questions.len());
        }
        let mut answer_appendix = markup(&appendix.html(body_width),"解答题",body_width,Default::default(),&mut pooled_assets)?;
        mark_answer_key_keep_next(&mut answer_appendix);
        let document = Self {
            title: input.title.clone(),
            generator_revision: revision.into(),
            mode,
            questions: result,
            answer_appendix,
            answer_appendix_spacing_reduction: 0,
            short_flows: vec![],
            auto_figures: questions.iter().enumerate().filter_map(|(i,q)|q["_print_auto_figure_units"].as_u64().map(|units|crate::AutoFigure{question:i,horizontal_units:units as usize})).collect(),
            auto_solutions: questions.iter().zip(&input.questions).enumerate().filter_map(|(i,(q,source))|{
                if math_bank_core::export_input::question_type(q)!="解答题"||tail_policy(source,mode.inline_teacher(),0)!=crate::TailPolicy::AutoFigures{return None;}
                if q["stem_html"].as_str().is_some_and(|s| s.contains("print-on-figure-answer")) { return None; }
                let target=q["_print_auto_solution_budget"].as_u64().filter(|n|*n<=30)?;
                let tree=math_bank_core::export_tree::parse(q["stem_html"].as_str()?);
                fn find(n:&Node,out:&mut Vec<usize>)->Option<()>{
                    if n.has_class("figure-group"){
                        if n.attr("data-print-auto-width")!=Some("true"){return None;}
                        out.push(figure_size::figure_horizontal_units(n));return Some(());
                    }
                    for c in n.children.iter().filter_map(Tree::element){find(c,out)?;}Some(())
                }
                let mut cols=vec![];find(&tree,&mut cols)?;
                (cols.len()==1).then(||crate::AutoSolution{question:i,target_lines:target as u8,logical_columns:cols[0]})
            }).collect(),
            on_figure_answers: questions.iter().enumerate().filter_map(|(i, q)| {
                if mode.inline_teacher() {
                    return None;
                }
                let html = q["stem_html"].as_str()?;
                if !html.contains("print-on-figure-answer") {
                    return None;
                }
                let tree = math_bank_core::export_tree::parse(html);
                fn find_on_fig(n: &Node) -> Option<crate::OnFigureAnswer> {
                    if n.has_class("print-on-figure-answer") {
                        let min_top = n.attr("data-print-min-top-clearance-mm").and_then(|v| v.parse::<f64>().ok()).unwrap_or(4.0);
                        let min_bottom = n.attr("data-print-min-bottom-clearance-mm").and_then(|v| v.parse::<f64>().ok()).unwrap_or(4.0);
                        let min_width = n.attr("data-print-min-width-mm").and_then(|v| v.parse::<f64>().ok()).unwrap_or(58.0);
                        return Some(crate::OnFigureAnswer {
                            question: 0,
                            min_top_mm: min_top,
                            min_bottom_mm: min_bottom,
                            min_width_mm: min_width,
                        });
                    }
                    n.children.iter().filter_map(Tree::element).find_map(find_on_fig)
                }
                find_on_fig(&tree).map(|mut meta| {
                    meta.question = i;
                    meta
                })
            }).collect(),
            inline_short_single_figures: if mode.inline_teacher() {
                questions
                    .iter()
                    .zip(&input.questions)
                    .enumerate()
                    .filter_map(|(i, (q, source))| {
                        eligible_inline_short_single_figure(source, q).then_some(i)
                    })
                    .collect()
            } else {
                vec![]
            },
            figure_choices_done:false,
            layout_spec,
        };
        document.validate()?;
        Ok(document)
    }
}

fn number(node: &Node, key: &str) -> Result<Option<f64>> {
    node.attr(key)
        .map(|value| {
            value
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite() && *value > 0.)
                .ok_or_else(|| invalid("打印几何参数无效"))
        })
        .transpose()
}
fn flush(inline: &mut Vec<Inline>, blocks: &mut Vec<Block>) {
    if inline.iter().any(|part|!matches!(part,Inline::Text{text,..}|Inline::StyledText{text,..} if text.trim().is_empty())){blocks.push(Block::Paragraph{content:std::mem::take(inline)});}else{inline.clear();}
}
fn markup(
    source: &str,
    kind: &str,
    width: f64,
    formatting: TextFormatting,
    assets: &mut PngAssets<'_>,
) -> Result<Vec<Block>> {
    math_bank_core::course_validation::validate_table_captions(source).map_err(|error| invalid(&error.to_string()))?;
    let mut root = math_bank_core::export_tree::parse(source);
    math_bank_core::export_tree::normalize_sentence_periods(&mut root);
    children(&root.children, kind, width, formatting, assets)
}
fn children(
    source: &[Tree],
    kind: &str,
    width: f64,
    formatting: TextFormatting,
    assets: &mut PngAssets<'_>,
) -> Result<Vec<Block>> {
    let mut output = vec![];
    let mut inline = vec![];
    let mut skip_until = 0usize;
    for (index, child) in source.iter().enumerate() {
        if index < skip_until {
            continue;
        }
        if let Some(n) = child.element().filter(|n| n.tag == "math" && n.attr("display") == Some("block")) {
            let starts_block = |n: &Node| math_bank_core::export_tree::BLOCK_TAGS.contains(&n.tag.as_str())
                || matches!(n.tag.as_str(),"table"|"ol"|"ul"|"svg") || n.tag=="math" && n.attr("display")==Some("block");
            let next_pos = source[index + 1..]
                .iter()
                .position(|t| !matches!(t, Tree::Text(s) if s.trim().is_empty()))
                .map(|off| index + 1 + off);
            let leading_empty = inline.iter().all(|i| matches!(i, Inline::StyledText { text, .. } if text.trim().is_empty()));
            if leading_empty {
                if next_pos.is_none_or(|p| source[p].element().is_some_and(starts_block)) {
                    inline.clear();
                    output.push(Block::Formula { value: crate::parse_mathml(&n.serialize())? });
                    continue;
                }
                if let Some(p) = next_pos
                    && let Tree::Text(punct) = &source[p]
                    && let trimmed = punct.trim()
                    && matches!(trimmed, "." | "。" | "．" | "," | "，" | ";" | "；")
                {
                    let after_punct = source[p + 1..]
                        .iter()
                        .find(|t| !matches!(t, Tree::Text(s) if s.trim().is_empty()));
                    if after_punct.is_none_or(|t| t.element().is_some_and(starts_block)) {
                        inline.clear();
                        let formula = crate::parse_mathml(&n.serialize())?;
                        output.push(Block::Formula {
                            value: crate::Math::Row {
                                children: vec![formula, crate::Math::upright(trimmed)],
                            },
                        });
                        skip_until = p + 1;
                        continue;
                    }
                }
            }
        }
        visit(
            child,
            kind,
            width,
            formatting,
            assets,
            &mut inline,
            &mut output,
        )?;
    }
    flush(&mut inline, &mut output);
    Ok(output)
}
fn visit(
    source: &Tree,
    kind: &str,
    width: f64,
    mut formatting: TextFormatting,
    assets: &mut PngAssets<'_>,
    inline: &mut Vec<Inline>,
    output: &mut Vec<Block>,
) -> Result<()> {
    let Tree::Element(node) = source else {
        inline.push(Inline::StyledText {
            text: source.text(),
            formatting,
        });
        return Ok(());
    };
    if SKIP_TAGS.contains(&node.tag.as_str())
        || ["button", "input", "link", "meta"].contains(&node.tag.as_str())
        || [
            "slide-head",
            "lesson-label",
            "slide-title",
            "fig-tools",
            "back-link",
            "source-note",
            "page-links",
        ]
        .iter()
        .any(|class| node.has_class(class))
    {
        return Ok(());
    }
    match node.tag.as_str() {
        "b" | "strong" | "th" => formatting.bold = true,
        "i" | "em" => formatting.italic = true,
        "u" => formatting.underline = true,
        "sub" => formatting.script = TextScript::Subscript,
        "sup" => formatting.script = TextScript::Superscript,
        _ => {}
    }
    if matches!(node.attr("data-math-role"), Some("unit" | "abbreviation"))
        || node.attr("mathvariant") == Some("normal")
    {
        formatting.italic = false;
    }
    if node.has_class("answer-table-gap") {
        flush(inline,output);
        output.push(Block::FlowBox{content:vec![],height_mm:3.,gap_before_mm:0.});
        return Ok(());
    }
    if node.has_class("appendix-heading") {
        flush(inline,output);
        let keep_next = !node.has_class("appendix-heading-leaf");
        for item in children(&node.children,kind,width,formatting,assets)? {
            match item {
                Block::Paragraph{content} => output.push(Block::AnswerHeading{content, keep_next}),
                other => output.push(other),
            }
        }
        return Ok(());
    }
    if node.has_class("appendix-notice") {
        flush(inline, output);
        for item in children(&node.children, kind, width, formatting, assets)? {
            match item {
                Block::Paragraph { content } => output.push(Block::AnswerKey { content, keep_next: true }),
                other => output.push(other),
            }
        }
        return Ok(());
    }
    if node.has_class("appendix-missing-after-table") {
        flush(inline, output);
        let content = children(&node.children, kind, width, formatting, assets)?;
        if !content.is_empty() {
            output.push(Block::FlowBox {
                content,
                height_mm: 1.0,
                gap_before_mm: 2.0,
            });
        }
        return Ok(());
    }
    if node.has_class("answer-key") {
        flush(inline, output);
        let mut prefixed = false;
        let label_fmt = TextFormatting {
            bold: true,
            ..formatting
        };
        for item in children(&node.children, kind, width, formatting, assets)? {
            match item {
                Block::Paragraph { mut content } => {
                    if !prefixed {
                        if !starts_with_answer_label(&content) {
                            content.insert(
                                0,
                                Inline::StyledText {
                                    text: "答案：".into(),
                                    formatting: label_fmt,
                                },
                            );
                        }
                        prefixed = true;
                    }
                    output.push(Block::AnswerKey { content, keep_next: false });
                }
                other => output.push(other),
            }
        }
        return Ok(());
    }
    if node.has_class("score-point") { formatting.size_pt = Some(9.); }
    if node.has_class("figure-caption") {
        formatting.size_pt = Some(9.);
        flush(inline, output);
        output.extend(
            children(&node.children, kind, width, formatting, assets)?
                .into_iter()
                .map(|block| match block {
                    Block::Paragraph { content } => Block::Caption { content },
                    other => other,
                }),
        );
        return Ok(());
    }
    if node.tag == "br" {
        inline.push(Inline::Break);
        return Ok(());
    }
    if node.has_class("answer-parentheses") {
        let text=node.text();let parentheses=format!("{}{}",text.chars().next().unwrap_or('('),text.chars().last().unwrap_or(')'));
        inline.push(Inline::AnswerSlot{width_mm:math_bank_core::answer_slots::width_mm(node).unwrap_or(math_bank_core::answer_slots::PAREN_WIDTH_MM),
            fence_width_mm:number(node,"data-fence-width-mm")?.unwrap_or(2.5),parentheses:Some(parentheses),marker_width_mm:number(node,"data-marker-width-mm")?.unwrap_or(0.),right_align:node.has_class("choice-answer-right").then(Default::default)});
        return Ok(());
    }
    if node.has_class("blank") || node.attr("data-math-role") == Some("blank") {
        let maximum = width.max(0.1);
        let width_mm=math_bank_core::answer_slots::width_mm(node).unwrap_or(16.).clamp(0.1,maximum);
        let marker_width_mm=number(node,"data-marker-width-mm")?.unwrap_or(0.);
        inline.push(if marker_width_mm>0.{Inline::AnswerSlot{width_mm,fence_width_mm:0.,parentheses:None,marker_width_mm,right_align:None}}else{Inline::Blank{width_mm}});
        return Ok(());
    }
    if node.has_class("fraction") {
        let math=math_bank_core::print_rules::answer_space::fraction_math(node,true).ok_or_else(||invalid("分式缺少唯一的分子或分母"))?;
        inline.push(Inline::Formula{value:crate::parse_mathml(&math.serialize())?});
        return Ok(());
    }
    if node.tag == "math" {
        inline.push(Inline::Formula {
            value: crate::parse_mathml(&node.serialize())?,
        });
        return Ok(());
    }
    if node.has_class("calculation-space") {
        flush(inline, output);
        let lines = node
            .attr("data-answer-lines")
            .unwrap_or("0")
            .parse::<u8>()
            .ok()
            .filter(|value| *value <= 30)
            .ok_or_else(|| invalid("计算留白无效"))?;
        output.push(Block::AnswerSpace { lines });
        return Ok(());
    }
    if node.has_class("figure-anchor") {
        return Err(invalid("题图插入标记尚未解析，请核对所属页的图形实例"));
    }
    if node.tag == "svg" {
        let image = crate::answer_figures::as_image(node)?;
        return visit(&image.into(), kind, width, formatting, assets, inline, output);
    }
    if matches!(node.tag.as_str(),"ol"|"ul") {
        flush(inline,output);
        for (i,item) in node.children.iter().filter_map(Tree::element).filter(|n|n.tag=="li").enumerate() {
            let mut body = children(&item.children,kind,width,formatting,assets)?;
            let marker = Inline::StyledText {text: if node.tag=="ol" {format!("{}. ",i+1)} else {"• ".into()},formatting};
            if let Some(Block::Paragraph{content}) = body.first_mut() { content.insert(0,marker); }
            else { body.insert(0,Block::Paragraph{content:vec![marker]}); }
            output.extend(body);
        }
        return Ok(());
    }
    if node.has_class("calc-step") {
        flush(inline,output);
        let body=children(&node.children,kind,width,formatting,assets)?;
        for item in body {
            match item {
                Block::Paragraph { content } => output.push(Block::CalcStep { content, indent_mm: None }),
                Block::Formula { value } => output.push(Block::CalcStep { content: vec![Inline::Formula { value }], indent_mm: None }),
                other => output.push(other),
            }
        }
        return Ok(());
    }
    if node.tag == "img" {
        flush(inline, output);
        let source = node
            .attr("src")
            .ok_or_else(|| invalid("题图缺少受管引用"))?;
        let png = assets(source)?;
        let (w, h) =
            image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png)
                .into_dimensions()?;
        let role = node.attr("data-print-role").unwrap_or("diagram");
        let (mut width_mm, mut height_mm) = if node.has_class("source-panel") {
            let scale = (width / f64::from(w)).min(220. / f64::from(h));
            (f64::from(w) * scale, f64::from(h) * scale)
        } else {
            figure_size::resolve_print_size_in(
                (f64::from(w), f64::from(h)),
                kind,
                role,
                node.attr("data-print-complexity"),
                number(node, "data-print-width-mm")?,
                figure_size::panel_grid_from_attrs(node),
                width,
            )
            .map_err(|message| invalid(&message))?
        };
        if width_mm > width {
            let scale = width / width_mm;
            width_mm = width;
            height_mm *= scale;
        }
        output.push(Block::Figure {
            value: Figure {
                png,
                width_mm,
                height_mm,
                alt: node.attr("alt").unwrap_or("").into(),
            },
        });
        return Ok(());
    }
    if node.has_class("print-table-row") {
        flush(inline, output);
        let columns = node.attr("data-print-table-widths-mm").ok_or_else(|| invalid("并排表格缺少列宽"))?
            .split(',').map(|part| part.parse::<f64>().map_err(|_| invalid("并排表格列宽无效")))
            .collect::<Result<Vec<_>>>()?;
        let tables = node.children.iter().filter_map(Tree::element).collect::<Vec<_>>();
        if columns.len()!=3 || tables.len()!=2 || tables.iter().any(|n| n.tag!="table")
            || columns.iter().any(|v| !v.is_finite() || *v<=0.) {
            return Err(invalid("并排表格结构无效"));
        }
        if columns.iter().sum::<f64>() > width+0.00001 {
            // A later containing layout may reduce the available width. Stack
            // naturally rather than shrink tables to retain the original choice.
            output.extend(children(&node.children,kind,width,formatting,assets)?);
        } else {
            output.push(Block::Table{value:Table{
                role:TableRole::DataRow,caption:None,columns_mm:columns.clone(),
                rows:vec![vec![cell(vec![Block::Table{value:data_table(tables[0],kind,columns[0],formatting,assets)?}]),cell(vec![]),cell(vec![Block::Table{value:data_table(tables[1],kind,columns[2],formatting,assets)?}])]],
            }});
        }
        return Ok(());
    }
    if node.tag == "table" {
        flush(inline, output);
        output.push(Block::Table {
            value: data_table(node, kind, width, formatting, assets)?,
        });
        return Ok(());
    }
    if node.has_class("print-on-figure-answer") {
        flush(inline, output);
        let right = node.attr("data-print-align") == Some("right");
        let top_mm = node
            .attr("data-print-top-clearance-mm")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.)
            .unwrap_or(0.);
        let bottom_mm = node
            .attr("data-print-bottom-clearance-mm")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.)
            .unwrap_or(0.);
        let mut inner = vec![];
        let mut right_width = 0.0_f64;
        for child in node.children.iter().filter_map(Tree::element) {
            if child.has_class("figure-group") {
                let physical = number(child, "data-print-width-mm")?
                    .unwrap_or(width)
                    .min(width);
                right_width = right_width.max(physical);
                inner.extend(children(&child.children, kind, physical, formatting, assets)?);
            } else {
                inner.extend(children(std::slice::from_ref(&Tree::Element(child.clone())), kind, width, formatting, assets)?);
            }
        }
        if !inner.is_empty() {
            let mut content = Vec::with_capacity(inner.len() + 2);
            if top_mm > 0. {
                content.push(Block::FlowBox {
                    content: vec![],
                    height_mm: top_mm,
                    gap_before_mm: 0.,
                });
            }
            content.extend(inner);
            if bottom_mm > 0. {
                content.push(Block::FlowBox {
                    content: vec![],
                    height_mm: bottom_mm,
                    gap_before_mm: 0.,
                });
            }
            let column_width = if right && right_width > 0. {
                right_width.min(width)
            } else {
                width
            };
            output.push(Block::Table {
                value: Table {
                    role: TableRole::Figures,
                    caption: None,
                    columns_mm: vec![column_width],
                    rows: vec![vec![cell(content)]],
                },
            });
        }
        return Ok(());
    }
    if node.has_class("figure-group") {
        flush(inline, output);
        let physical = number(node, "data-print-width-mm")?
            .unwrap_or(width)
            .min(width);
        let content = children(&node.children, kind, physical, formatting, assets)?;
        // Media width and the available alignment slot are different. A lone
        // short-question bitmap (including a composite) needs a full-width
        // slot; side panels still pass only their own column width here.
        let independent=matches!(content.as_slice(),[Block::Figure{..}]|[Block::Figure{..},Block::Caption{..}]);
        let slot = if node.attr("data-print-align") == Some("center")
            || (["选择题", "填空题"].contains(&kind)
                && node.attr("data-print-align").is_none()
                && independent
                && !protected_figure_slot(node))
        {
            width
        } else {
            physical
        };
        if !content.is_empty() {
            output.push(Block::Table {
                value: Table {
                    role: TableRole::Figures,
                    caption: None, columns_mm: vec![slot],
                    rows: vec![vec![cell(content)]],
                },
            });
        }
        return Ok(());
    }
    if node.has_class("print-layout-right") || node.has_class("print-layout-side") {
        flush(inline, output);
        if let Some(table) = side_table(node, kind, width, formatting, assets)? {
            output.push(Block::Table { value: table });
        }
        return Ok(());
    }
    if node.has_class("print-figure-line") || node.has_class("shared-figure-row") {
        flush(inline, output);
        for table in figure_rows(node, kind, width, formatting, assets)? {
            if node.attr("data-print-align")==Some("left") {
                // A narrow layout cell retains flow insertion and left alignment
                // without changing the existing image/caption pagination unit.
                let physical=(table.columns_mm.iter().sum::<f64>()+1.).min(width);
                output.push(Block::Table{value:Table{role:TableRole::Layout,caption: None, columns_mm:vec![physical],rows:vec![vec![cell(vec![Block::Table{value:table}])]]}});
            } else { output.push(Block::Table { value: table }); }
        }
        return Ok(());
    }
    let role = if node.has_class("calculation-items") {
        Some(TableRole::Calculations)
    } else if node.has_class("graphic-options") || node.has_class("options") {
        Some(TableRole::Options)
    } else if [
        "shared-figure-row",
        "figure-row",
        "print-layout-right",
        "print-layout-side",
        "solution-layout",
        "question-figure-pane",
    ]
    .iter()
    .any(|class| node.has_class(class))
    {
        Some(TableRole::Figures)
    } else {
        None
    };
    if let Some(role) = role {
        flush(inline, output);
        if let Some(table) = group_table(node, role, kind, width, formatting, assets)? {
            output.push(Block::Table { value: table });
        }
        return Ok(());
    }
    let block = math_bank_core::export_tree::BLOCK_TAGS.contains(&node.tag.as_str())
        || ["ul", "ol", "thead", "tbody", "tfoot"].contains(&node.tag.as_str());
    if block {
        flush(inline, output);
        output.extend(children(&node.children, kind, width, formatting, assets)?);
    } else {
        for child in &node.children {
            visit(child, kind, width, formatting, assets, inline, output)?;
        }
    }
    Ok(())
}
fn starts_with_answer_label(content: &[Inline]) -> bool {
    let mut text = String::new();
    for item in content {
        match item {
            Inline::Text { text: t, .. } | Inline::StyledText { text: t, .. } => {
                text.push_str(t);
                if text.trim_start().chars().count() >= 3 {
                    break;
                }
            }
            _ => break,
        }
    }
    let s = text.trim_start();
    s.starts_with("答案：") || s.starts_with("答案:")
}
fn table_rows<'a>(node: &'a Node, rows: &mut Vec<&'a Node>) {
    for child in node.children.iter().filter_map(Tree::element) {
        if child.tag == "tr" {
            rows.push(child);
        } else if ["thead", "tbody", "tfoot"].contains(&child.tag.as_str()) {
            table_rows(child, rows);
        }
    }
}
fn span(node: &Node, key: &str) -> Result<u16> {
    node.attr(key)
        .unwrap_or("1")
        .parse::<u16>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| invalid("表格合并参数无效"))
}
fn data_table(
    node: &Node,
    kind: &str,
    width: f64,
    formatting: TextFormatting,
    assets: &mut PngAssets<'_>,
) -> Result<Table> {
    let mut source_rows = vec![];
    table_rows(node, &mut source_rows);
    let columns = source_rows
        .first()
        .ok_or_else(|| invalid("表格没有数据行"))?
        .children
        .iter()
        .filter_map(Tree::element)
        .filter(|node| ["td", "th"].contains(&node.tag.as_str()))
        .try_fold(0usize, |count, node| {
            span(node, "colspan").map(|span| count + span as usize)
        })?;
    if columns == 0 || columns > 32 {
        return Err(invalid("表格列数无效"));
    }
    let compact_choice_widths = if node.has_class("choice-answer-table") && (2..=9).contains(&columns) {
        let max_chars = source_rows
            .iter()
            .flat_map(|row| {
                row.children
                    .iter()
                    .filter_map(Tree::element)
                    .filter(|c| matches!(c.tag.as_str(), "td" | "th"))
                    .skip(1)
            })
            .map(|cell| cell.text().trim().chars().count())
            .max()
            .unwrap_or(1);
        let label_w = 16.0f64.min(width * 0.25);
        let col_w = (max_chars as f64 * 2.4 + 9.0).clamp(15.5, 22.0);
        let total = label_w + col_w * (columns - 1) as f64;
        if total < width - 1.0 {
            let mut v = Vec::with_capacity(columns);
            v.push(label_w);
            v.resize(columns, col_w);
            Some(v)
        } else {
            None
        }
    } else {
        None
    };
    let widths = compact_choice_widths
        .or_else(|| {
            math_bank_core::print_rules::table_layout::widths(node, width)
                .filter(|values| values.len() == columns)
        })
        .unwrap_or_else(|| vec![width / columns as f64; columns]);
    let caption = node.children.iter().filter_map(Tree::element).find(|child| child.tag == "caption")
        .map(|node| {
            let mut style = formatting;
            style.size_pt = Some(9.);
            let content = children(&node.children, kind, widths.iter().sum(), style, assets)?;
            content.into_iter().map(|block| match block {
                Block::Paragraph { content } => Ok(content),
                _ => Err(invalid("表题caption只接受行内正文与公式")),
            }).collect::<Result<Vec<_>>>().map(|parts| parts.into_iter().flatten().collect())
        }).transpose()?;
    let mut rows = vec![];
    let mut active=vec![0usize;columns];
    for row in source_rows {
        let mut cells = vec![];
        let mut column=0usize;
        for cell in row
            .children
            .iter()
            .filter_map(Tree::element)
            .filter(|node| ["td", "th"].contains(&node.tag.as_str()))
        {
            while column<columns&&active[column]>0{column+=1;}
            let column_span = span(cell, "colspan")?;
            let row_span=span(cell,"rowspan")?;
            let mut style = formatting;
            if cell.tag == "th" {
                style.bold = true;
            }
            cells.push(TableCell {
                content: children(
                    &cell.children,
                    kind,
                    widths.get(column..column+column_span as usize).map(|v|v.iter().sum::<f64>()).unwrap_or(width / columns as f64 * column_span as f64) - 2.,
                    style,
                    assets,
                )?,
                column_span,
                row_span,
                header: cell.tag == "th",
            });
            if column+column_span as usize<=columns{for value in &mut active[column..column+column_span as usize]{*value=row_span as usize;}}
            column+=column_span as usize;
        }
        for value in &mut active{*value=value.saturating_sub(1);}
        rows.push(cells);
    }
    Ok(Table {
        role: TableRole::Data,
        caption,
        columns_mm: widths,
        rows,
    })
}
fn group_table(
    node: &Node,
    role: TableRole,
    kind: &str,
    width: f64,
    formatting: TextFormatting,
    assets: &mut PngAssets<'_>,
) -> Result<Option<Table>> {
    let items = node
        .children
        .iter()
        .filter(|child| child.element().is_some() || !child.text().trim().is_empty())
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Ok(None);
    }
    let class_columns = (1..=4)
        .find(|count| node.has_class(&format!("cols{count}")))
        .unwrap_or(1);
    let default = if role == TableRole::Figures {
        items.len().min(4)
    } else {
        class_columns
    };
    let columns = node
        .attr("data-print-columns")
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| invalid("打印分列参数无效"))?
        .unwrap_or(default)
        .min(items.len());
    if columns == 0 || columns > 32 {
        return Err(invalid("打印列数无效"));
    }
    let widths = vec![width / columns as f64; columns];
    let has_spanned_calc = role == TableRole::Calculations
        && columns == 2
        && items.iter().any(|item| {
            item.element()
                .and_then(|el| el.attr("data-print-span"))
                .and_then(|v| v.parse::<u16>().ok())
                .is_some_and(|span| span >= 2)
        });
    let mut rows = vec![];
    if has_spanned_calc {
        let mut current: Vec<TableCell> = vec![];
        for item in items {
            let span = item
                .element()
                .and_then(|el| el.attr("data-print-span"))
                .and_then(|v| v.parse::<u16>().ok())
                .filter(|&s| s >= 2)
                .map(|_| 2u16)
                .unwrap_or(1u16);
            if span == 2 && !current.is_empty() {
                while current.len() < columns {
                    current.push(TableCell {
                        content: vec![],
                        column_span: 1,
                        row_span: 1,
                        header: false,
                    });
                }
                rows.push(std::mem::take(&mut current));
            }
            let cell_width = if span == 2 { width } else { width / columns as f64 };
            let mut inline = vec![];
            let mut content = vec![];
            visit(item, kind, cell_width, formatting, assets, &mut inline, &mut content)?;
            flush(&mut inline, &mut content);
            let cell = TableCell {
                content,
                column_span: span,
                row_span: 1,
                header: false,
            };
            if span == 2 {
                rows.push(vec![cell]);
            } else {
                current.push(cell);
                if current.len() == columns {
                    rows.push(std::mem::take(&mut current));
                }
            }
        }
        if !current.is_empty() {
            while current.len() < columns {
                current.push(TableCell {
                    content: vec![],
                    column_span: 1,
                    row_span: 1,
                    header: false,
                });
            }
            rows.push(current);
        }
    } else {
        for group in items.chunks(columns) {
            let mut row = vec![];
            for item in group {
                let padding = if matches!(role, TableRole::Figures | TableRole::Calculations) { 0. } else { 4. };
                let mut inline = vec![];
                let mut content = vec![];
                visit(
                    item,
                    kind,
                    width / columns as f64 - padding,
                    formatting,
                    assets,
                    &mut inline,
                    &mut content,
                )?;
                flush(&mut inline, &mut content);
                row.push(TableCell {
                    content,
                    column_span: 1,
                    row_span: 1,
                    header: false,
                });
            }
            while row.len() < columns {
                row.push(TableCell {
                    content: vec![],
                    column_span: 1,
                    row_span: 1,
                    header: false,
                });
            }
            rows.push(row);
        }
    }
    let graphic_rows=role==TableRole::Options&&node.has_class("graphic-options")&&rows.iter().flatten().all(|cell|{
        let content=match cell.content.as_slice(){
            [Block::Table{value}] if value.role==TableRole::Figures&&value.rows.len()==1&&value.rows[0].len()==1=>value.rows[0][0].content.as_slice(),
            content=>content,
        };
        matches!(content,[]|[Block::Figure{..}]|[Block::Figure{..},Block::Caption{..}])
    });
    if graphic_rows{
        // Canonicalize pure picture choices into the same paired image/caption
        // rows as other diagrams. Mixed descriptions remain ordinary options.
        for cell in rows.iter_mut().flatten(){
            if let [Block::Table{value}]=cell.content.as_mut_slice(){
                cell.content=std::mem::take(&mut value.rows[0][0].content);
            }
        }
    }
    if role==TableRole::Calculations{
        let budget=|row:&Vec<TableCell>|{
            row.iter().all(|c|matches!(c.content.as_slice(),[]|[Block::Paragraph{..}]|[Block::Paragraph{..},Block::AnswerSpace{..}] ))
                .then(||row.iter().filter_map(|c|match c.content.last(){Some(Block::AnswerSpace{lines})=>Some(*lines),_=>None}).max().unwrap_or(0))
        };
        // The typed table limit remains unchanged. Very large existing lists
        // keep their original atomic rows rather than failing after expansion.
        let expanded=rows.iter().map(|row|1+usize::from(budget(row).unwrap_or(0))).sum::<usize>();
        if expanded<=10_000{
        let mut bands=Vec::new();
        for row in rows{
            let ordinary=row.iter().all(|c|matches!(c.content.as_slice(),[]|[Block::Paragraph{..}]|[Block::Paragraph{..},Block::AnswerSpace{..}]));
            let budgets=row.iter().map(|c|match c.content.last(){Some(Block::AnswerSpace{lines})=>*lines,_=>0}).collect::<Vec<_>>();
            let maximum=budgets.iter().copied().max().unwrap_or(0);
            if !ordinary||maximum==0{bands.push(row);continue;}
            // A formula row stays complete; its original working lines are
            // separate physical bands shared by Word, PDF and page measuring.
            let mut prompts=row.clone();for c in &mut prompts{if matches!(c.content.last(),Some(Block::AnswerSpace{..})){c.content.pop();}}
            bands.push(prompts);
            for line in 0..maximum{
                bands.push(row.iter().zip(&budgets).map(|(c,budget)|TableCell{content:if line<*budget{vec![Block::AnswerSpace{lines:1}]}else{vec![]},..c.clone()}).collect());
            }
        }
        rows=bands;
        }
    }
    Ok(Some(Table {
        role,
        caption: None, columns_mm: widths,
        rows,
    }))
}

fn cell(content: Vec<Block>) -> TableCell {
    TableCell {
        content,
        column_span: 1,
        row_span: 1,
        header: false,
    }
}
fn side_table(
    node: &Node,
    kind: &str,
    width: f64,
    formatting: TextFormatting,
    assets: &mut PngAssets<'_>,
) -> Result<Option<Table>> {
    let text = node
        .children
        .iter()
        .find(|child| child.has_class("print-text"));
    let panels = node
        .children
        .iter()
        .filter(|child| child.element().is_some() && !child.has_class("print-text"))
        .collect::<Vec<_>>();
    let Some(text) = text.filter(|_| !panels.is_empty()) else {
        return Ok(Some(Table {
            role: TableRole::Figures,
            caption: None, columns_mm: vec![width],
            rows: vec![vec![cell(children(
                &node.children,
                kind,
                width,
                formatting,
                assets,
            )?)]],
        }));
    };
    let mut panel_width = 0.;
    for panel in &panels {
        let element = panel.element().unwrap();
        panel_width += number(element, "data-print-width-mm")?.unwrap_or(40.);
    }
    panel_width += figure_size::FIGURE_GAP_MM * panels.len().saturating_sub(1) as f64;
    let gap = number(node, "data-print-side-gap-mm")?.unwrap_or(figure_size::FIGURE_TEXT_GAP_MM);
    let prose_width = number(node,"data-print-text-width-mm")?.unwrap_or(width - panel_width - gap).min(width-panel_width-gap);
    if prose_width <= 0. {
        return Err(invalid("侧栏图组宽度超过可用纸面"));
    }
    let text_content = children(
        &text.element().unwrap().children,
        kind,
        prose_width,
        formatting,
        assets,
    )?;
    let nodes = panels
        .iter()
        .map(|panel| (*panel).clone())
        .collect::<Vec<_>>();
    let figure_content = children(&nodes, kind, panel_width, formatting, assets)?;
    Ok(Some(Table {
        role: TableRole::Layout,
        caption: None, columns_mm: vec![prose_width, gap, panel_width],
        rows: vec![vec![cell(text_content), cell(vec![]), cell(figure_content)]],
    }))
}
fn figure_rows(
    node: &Node,
    kind: &str,
    width: f64,
    formatting: TextFormatting,
    assets: &mut PngAssets<'_>,
) -> Result<Vec<Table>> {
    let figures = node
        .children
        .iter()
        .filter_map(Tree::element)
        .collect::<Vec<_>>();
    if figures.is_empty() {
        return Ok(vec![]);
    }
    // A material anchor can be inside a cell whose width is known only now.
    // Reflow siblings in place, keeping captions with their original images.
    let sizes = figures.iter()
        .map(|n| number(n,"data-print-width-mm").map(|w| (w.unwrap_or(40.).min(width), 0.0)))
        .collect::<Result<Vec<_>>>()?;
    let bands = figure_size::figure_rows_mm(&sizes, width).map_err(|e| invalid(&e))?;
    let mut rows = Vec::with_capacity(bands.len());
    let mut offset = 0;
    for band in bands {
        let end = offset + band.len();
        let widths = band.iter().map(|size| size.0).collect::<Vec<_>>();
        rows.push(figure_row(node, &figures[offset..end], widths, kind, width, formatting, assets)?);
        offset = end;
    }
    Ok(rows)
}

fn figure_row(node: &Node, figures: &[&Node], sizes: Vec<f64>, kind: &str, width: f64,
    formatting: TextFormatting, assets: &mut PngAssets<'_>) -> Result<Table> {
    let gap = figure_size::FIGURE_GAP_MM;
    let total = sizes.iter().sum::<f64>() + gap * figures.len().saturating_sub(1) as f64;
    let units=figures.iter().map(|figure|figure_size::figure_horizontal_units(figure)).collect::<Vec<_>>();
    let available=if matches!(node.attr("data-print-align"),Some("right"|"left")){total}else{width};
    let columns=if figures.len()>1{figure_size::spread_figure_columns_mm(&sizes,&units,available)}
        else if node.attr("data-print-align")==Some("center")
            ||(["选择题","填空题"].contains(&kind)&&node.attr("data-print-align").is_none()&&!protected_figure_slot(node)){Some(vec![width])}
        else{None};
    let (mut widths, mut row) = (vec![], vec![]);
    for (index, (figure, figure_width)) in figures.into_iter().zip(sizes).enumerate() {
        if index > 0 {
            widths.push(gap);
            row.push(cell(vec![]));
        }
        let column_width=columns.as_ref().map_or(figure_width,|columns|columns[index]);
        widths.push(column_width);
        row.push(cell(children(
            &figure.children,
            kind,
            column_width,
            formatting,
            assets,
        )?));
    }
    Ok(Table {
        role: TableRole::Figures,
        caption: None, columns_mm: widths,
        rows: vec![row],
    })
}
