use crate::{
    CoreError,
    export_tree::{Node, Tree},
    print_rules::{PrintMetrics, answer_space, calculation_layout, figure_flow, figure_size},
};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

/// Export copies and compatibility diagnostics, consumed by the sole document adapter.
pub struct PreparedPrint {
    pub questions: Vec<Value>,
    pub report: Value,
}
type OriginalAsset<'a> = dyn FnMut(&str) -> Result<Vec<u8>, CoreError> + 'a;
fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidInput(message.into())
}
fn catalogue() -> &'static Value {
    static CATALOG: OnceLock<Value> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../resources/print-bodies.json"))
            .expect("checked historical print compatibility resource")
    })
}
fn source_panel(node: &Node) -> bool {
    node.tag == "img" && node.has_class("source-panel")
        || node
            .children
            .iter()
            .filter_map(Tree::element)
            .any(source_panel)
}
fn compatibility(
    mut tree: Tree,
    assets: &mut OriginalAsset<'_>,
    replaced: &mut bool,
) -> Result<Vec<Tree>, CoreError> {
    let Some(node) = tree.element_mut() else {
        return Ok(vec![tree]);
    };
    if node.tag == "img" && node.has_class("source-panel") {
        let source = node.attr("src").unwrap_or("");
        let hash = source
            .strip_prefix("/assets/")
            .and_then(|name| name.strip_suffix(".svg"))
            .filter(|hash| {
                hash.len() == 64
                    && hash
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            });
        if let Some(hash) = hash {
            if let Some(html) = catalogue()["panels"][hash]["html"].as_str() {
                let bytes = assets(source)?;
                if hex::encode(Sha256::digest(&bytes)) != hash {
                    return Err(invalid("打印正文对应的原素材校验失败"));
                }
                *replaced = true;
                return Ok(crate::export_tree::parse(html).children);
            }
        }
    }
    let mut children = vec![];
    for child in std::mem::take(&mut node.children) {
        if child.has_class("unresolved-source-graphic") {
            while matches!(children.last(),Some(Tree::Text(text))if text.trim_matches(super::whitespace).is_empty())
            {
                children.pop();
            }
            if children
                .last()
                .is_some_and(|child: &Tree| child.has_class("editable-transcription"))
            {
                children.pop();
            }
        }
        children.extend(compatibility(child, assets, replaced)?);
    }
    node.children = children;
    Ok(vec![tree])
}
fn strip_number(root: &mut Node, question: &Value) {
    let number = question
        .get("number")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string())
        })
        .or_else(|| {
            static LABEL: OnceLock<Regex> = OnceLock::new();
            LABEL
                .get_or_init(|| Regex::new(r"(?:^q|-q)(\d+)$").unwrap())
                .captures(question["source_question_id"].as_str().unwrap_or(""))
                .map(|found| found[1].to_owned())
        });
    let Some(number) = number.filter(|number| {
        !number.is_empty() && number.chars().all(|character| character.is_numeric())
    }) else {
        return;
    };
    let Some(paragraph) = root
        .children
        .iter_mut()
        .filter_map(Tree::element_mut)
        .find(|node| node.tag == "p")
    else {
        return;
    };
    // Original labels may span ordinary/bold runs; do not mistake a decimal
    // or a quantity for a source question number.
    let text=paragraph.text();
    let prefix=Regex::new(&format!(r"^\s*{}\s*[.．、]",regex::escape(&number))).unwrap();
    let source_number = prefix.find(&text);
    // Edited prose can legitimately start with a number. Only an explicit
    // source number immediately followed by an item mark identifies a label.
    if question["body_edited"] == true && (!question["score"].is_number()
        || !source_number.is_some_and(|m| super::leading_score_bytes(&text[m.end()..]) > 0)) {
        return;
    }
    if let Some(found)=source_number{
        if !text[found.end()..].chars().next().is_some_and(|c|c.is_ascii_digit()){
            let count=text[..found.end()].chars().count()+text[found.end()..].chars().take_while(|c|super::whitespace(*c)).count();
            fn cut(node:&mut Node,remaining:&mut usize){let mut kept=vec![];for mut child in std::mem::take(&mut node.children){if *remaining==0{kept.push(child);continue;}let count=child.text().chars().count();if count<=*remaining{*remaining-=count;continue;}match &mut child{Tree::Text(text)=>{*text=text.chars().skip(*remaining).collect();*remaining=0;},Tree::Element(node)=>cut(node,remaining)}kept.push(child);}node.children=kept;}
            let mut remaining=count;cut(paragraph,&mut remaining);return;
        }
    }
    let first=paragraph.children.iter().position(|child|!matches!(child,Tree::Text(text)if text.trim_matches(super::whitespace).is_empty())).unwrap_or(paragraph.children.len());
    let Some(label) = paragraph
        .children
        .get(first)
        .and_then(Tree::element)
        .filter(|node| node.tag == "math" && node.text().trim_matches(super::whitespace) == number)
    else {
        return;
    };
    let _ = label;
    let Some(Tree::Text(following)) = paragraph.children.get(first + 1) else {
        return;
    };
    static DOTTED: OnceLock<Regex> = OnceLock::new();
    static INTRO: OnceLock<Regex> = OnceLock::new();
    let dotted = DOTTED
        .get_or_init(|| Regex::new(r"^\s*[.．、]\s*").unwrap())
        .find(following);
    if dotted.is_none()&&!INTRO.get_or_init(||Regex::new(r"^\s*(?:\[|【|下列|若|求|已知|如图|把|计算|先|用|阅读|新情境|某|欢欢|分解|对于|世界|设|解方程|通过|将|一个|观察|我们|多项式|在|整式|分式|通分|当|教材|定义|如果|不改变)").unwrap()).is_match(following){return;}
    let following = dotted.map(|found| following[found.end()..].to_owned());
    paragraph.children.drain(..=first);
    if let Some(following) = following {
        paragraph.children[0] = Tree::Text(following);
    }
}
fn release_right(root: &mut Node) {
    let mut children = vec![];
    for mut child in std::mem::take(&mut root.children) {
        if let Some(node) = child.element_mut() {
            release_right(node);
            if node.has_class("print-layout-right") {
                children.append(&mut node.children);
                continue;
            }
        }
        children.push(child);
    }
    root.children = children;
}
fn options(root: &mut Node, metrics: &impl PrintMetrics, width: f64) {
    if root.has_class("options") && !root.has_class("graphic-options") {
        let choices = root
            .children
            .iter()
            .filter_map(Tree::element)
            .cloned()
            .collect::<Vec<_>>();
        let classes = root
            .attr("class")
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>();
        let columns = answer_space::option_columns(
            &choices,
            width / crate::print_rules::PT_MM,
            metrics,
            crate::print_rules::FONT_PT,
            8.,
            &classes,
        )
        .unwrap_or(1);
        root.set_attr("data-print-columns", columns.to_string());
    }
    for child in root.children.iter_mut().filter_map(Tree::element_mut) {
        options(child, metrics, width);
    }
}
fn lines(value: Option<&Value>, default: u32) -> Result<u32, CoreError> {
    match value {
        None => Ok(default),
        Some(value) => value
            .as_f64()
            .filter(|number| {
                number.is_finite() && *number >= 0. && *number <= 30. && number.fract() == 0.
            })
            .map(|number| number as u32)
            .ok_or_else(|| invalid("答题空行数须为0至30")),
    }
}

pub fn prepare_print_questions(
    questions: &[Value],
    settings: &Value,
    metrics: &impl PrintMetrics,
    assets: &mut OriginalAsset<'_>,
) -> Result<PreparedPrint, CoreError> {
    prepare_print_questions_cancellable(questions,settings,metrics,assets,||false)
}
pub fn prepare_print_questions_cancellable(questions:&[Value],settings:&Value,metrics:&impl PrintMetrics,assets:&mut OriginalAsset<'_>,is_cancelled:impl FnMut()->bool)->Result<PreparedPrint,CoreError>{
    prepare_print_questions_with_progress(questions,settings,metrics,assets,is_cancelled,&mut |_,_|{})
}
pub fn prepare_print_questions_with_progress(questions:&[Value],settings:&Value,metrics:&impl PrintMetrics,assets:&mut OriginalAsset<'_>,is_cancelled:impl FnMut()->bool,progress:&mut dyn FnMut(usize,usize))->Result<PreparedPrint,CoreError>{
    prepare_print_questions_in(questions, settings, metrics, assets, crate::print_rules::FigureArea::default(), is_cancelled, progress)
}
pub fn prepare_print_questions_in(
    questions: &[Value], settings: &Value, metrics: &impl PrintMetrics, assets: &mut OriginalAsset<'_>,
    area: crate::print_rules::FigureArea, is_cancelled: impl FnMut() -> bool, progress: &mut dyn FnMut(usize, usize),
) -> Result<PreparedPrint, CoreError> {
    prepare_print_questions_for_edition(questions, settings, metrics, assets, area, false, is_cancelled, progress)
}

pub fn prepare_print_questions_for_edition(
    questions: &[Value], settings: &Value, metrics: &impl PrintMetrics, assets: &mut OriginalAsset<'_>,
    area: crate::print_rules::FigureArea, inline_teacher: bool, mut is_cancelled: impl FnMut() -> bool, progress: &mut dyn FnMut(usize, usize),
) -> Result<PreparedPrint, CoreError> {
    if !settings.is_object() {
        return Err(invalid("打印设置须为对象"));
    }
    let placeholder=crate::answer_slots::enabled(settings)?;
    let mut prepared = Vec::with_capacity(questions.len());
    let (mut converted, mut remaining) = (vec![], vec![]);
    let mut total = 0usize;
    let mut question_number = 0usize;
    for (index, source) in questions.iter().enumerate() {
        progress(index,questions.len());
        if is_cancelled(){return Err(CoreError::Cancelled);}
        let mut question = source.clone();
        if !question.is_object() {
            return Err(invalid("打印题目须为对象"));
        }
        let selected = super::selected_print_pages(&question, metrics)?;
        let mut pages = vec![];
        let mut replaced = false;
        for page in &selected {
            let html = page
                .get("html")
                .and_then(Value::as_str)
                .or_else(|| page.as_str())
                .unwrap_or("");
            total = total
                .checked_add(html.len())
                .ok_or_else(|| invalid("打印正文超过输入预算"))?;
            if total > 64 * 1024 * 1024 {
                return Err(invalid("打印正文超过输入预算"));
            }
            let mut root=crate::export_tree::parse(html);
            crate::answer_slots::visit(&mut root);
            let transformed = compatibility(root.into(), assets, &mut replaced)?
                .pop()
                .and_then(|tree| tree.element().cloned())
                .expect("root retained");
            // Keep continuation markers and bare numbered subitems until join
            // merges multi-page semantics into one continuous document.
            let html = super::normalize_print_html_page(&transformed.serialize(), None)?;
            let mut output = if page.is_object() {
                page.clone()
            } else {
                json!({})
            };
            output["html"] = html.into();
            pages.push(output);
        }
        let mut trees = pages
            .iter()
            .map(|page| crate::export_tree::parse(page["html"].as_str().unwrap()))
            .collect::<Vec<_>>();
        super::instance_hints::apply(&mut trees, &pages, &question)?;
        super::figure_reuse::apply(&mut trees,&question)?;
        for (page, tree) in pages.iter_mut().zip(&trees) {
            page["html"] = tree.serialize().into();
        }
        let mut pages = super::join_print_pages(&pages)?;
        let mut trees = pages
            .iter()
            .map(|page| crate::export_tree::parse(page["html"].as_str().unwrap()))
            .collect::<Vec<_>>();
        if let Some(first)=trees.first_mut(){
            if question["body_edited"] != true || question["score"].is_number() {
                strip_number(first, &question);
            }
            if !question["score"].is_null() { super::remove_leading_score(first); }
        }
        // Group numbered calculation exercises after multi-page joining so
        // continuations like (1)(2) + (3)(4) form one unified calculation table.
        for tree in &mut trees {
            calculation_layout::normalize_numbered_exercises(tree);
        }
        let kind = crate::export_input::question_type(&question);
        let knowledge_card = kind == "待判断";
        if !knowledge_card {
            question_number += 1;
        }
        if let Some(first)=trees.first_mut(){
            if !knowledge_card {
                let original=question["number"].as_str().map(str::to_owned).unwrap_or_else(||question["number"].as_u64().map(|n|n.to_string()).unwrap_or_default());
                let score = crate::export_input::question_number_score(&question).and_then(Value::as_f64);
                if let Some(embedded)=super::source_number::prepare(first,&original,question_number,score,question["_print_score_in_heading"] == true,metrics,assets)?{question["_print_number_embedded"]=embedded.into();}
            }
        }
        if kind=="选择题" {for tree in &mut trees {crate::choice_text::normalize_print(tree);}}
        // Measure the final print glyphs, including canonical choice fences.
        for tree in &mut trees {crate::answer_slots::prepare_tree(tree,placeholder,metrics);}
        let short = ["选择题", "填空题"].contains(&kind.as_str());
        if short {
            for tree in &mut trees {
                release_right(tree);
            }
        }
        figure_size::prepare_auto_sizes(&mut trees, &kind, metrics).map_err(invalid)?;
        figure_size::size_figures_in(&mut trees, &kind, index + 1, metrics, area.width_mm).map_err(invalid)?;
        figure_flow::anchored_in(&mut trees,metrics, area.width_mm).map_err(invalid)?;
        figure_flow::on_figure_in(&mut trees, metrics, area).map_err(invalid)?;
        for tree in &mut trees { crate::print_rules::table_layout::prepare_in(tree, metrics, area.width_mm); }
        figure_flow::question_in(&mut trees, &question, index + 1, metrics, area)
            .map_err(invalid)?;
        figure_flow::solution_in(&mut trees, &question, index + 1, metrics, area)
            .map_err(invalid)?;
        figure_flow::normalize_side_panels_in(&mut trees, area);
        for tree in &mut trees { crate::print_rules::table_layout::arrange_in(tree, metrics, area.width_mm); }
        for tree in &mut trees {
            options(tree, metrics, area.width_mm);
        }
        question.as_object_mut().unwrap().remove("_print_auto_solution_budget");
        let answer_lines = if short || inline_teacher {
            0
        } else if settings["space_mode"] == "auto" || question.get("answer_space").is_none() {
            if knowledge_card {
                0
            } else {
                let target = lines(settings.get("answer_space"), 3)?;
                if settings["space_mode"] == "auto" || settings.get("answer_space").is_none() {
                    question["_print_auto_solution_budget"]=target.into();
                    answer_space::answer_space_in(&trees, f64::from(target), metrics, area).lines
                } else {
                    target
                }
            }
        } else {
            lines(question.get("answer_space"), 0)?
        };
        question["answer_space"] =
            if calculation_layout::configure_calculations_in(&mut trees, answer_lines, metrics, area.width_mm) {
                0
            } else if !short
                && !inline_teacher
                && figure_flow::center_trailing_wide_strip_in_blank(&mut trees, answer_lines, metrics, area)
            {
                0
            } else {
                answer_lines
            }
            .into();
        for (page, tree) in pages.iter_mut().zip(&trees) {
            page["html"] = tree.serialize().into();
        }
        question["stem_html"] = trees.iter().map(Node::serialize).collect::<String>().into();
        question["pages"] = pages.into();
        let id = question
            .get("id")
            .cloned()
            .unwrap_or_else(|| json!(index + 1));
        if replaced {
            converted.push(id.clone());
        }
        if trees.iter().any(source_panel) {
            remaining.push(id);
        }
        prepared.push(question);
        progress(index+1,questions.len());
    }
    Ok(PreparedPrint {
        questions: prepared,
        report: json!({"editable_body_question_ids":converted,"image_body_question_ids":remaining,"space_mode":settings.get("space_mode").and_then(Value::as_str).unwrap_or("auto")}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preparation_progress_counts_finished_questions_and_preserves_cancellation(){
        let questions=json!([{"id":1,"question_type":"选择题","stem_html":"<p>甲题</p>"},{"id":2,"question_type":"填空题","stem_html":"<p>乙题</p>"}]);
        let settings=json!({"space_mode":"auto","answer_space":3});let mut events=vec![];
        let expected=prepare(questions.as_array().unwrap(),settings.clone());
        let observed=prepare_print_questions_with_progress(questions.as_array().unwrap(),&settings,&crate::print_rules::answer_space::tests::Metrics,&mut |_|panic!("no assets"),||false,&mut |done,total|events.push((done,total))).unwrap();
        assert_eq!(observed.questions,expected.questions);assert_eq!(observed.report,expected.report);assert_eq!(events,vec![(0,2),(1,2),(1,2),(2,2)]);
        let mut checks=0;let mut done=vec![];
        let result=prepare_print_questions_with_progress(questions.as_array().unwrap(),&settings,&crate::print_rules::answer_space::tests::Metrics,&mut |_|panic!("no assets"),||{checks+=1;checks>1},&mut |n,_|done.push(n));
        assert!(matches!(result,Err(CoreError::Cancelled)));assert!(!done.contains(&2));
    }
    fn prepare(questions: &[Value], settings: Value) -> PreparedPrint {
        prepare_print_questions(
            questions,
            &settings,
            &crate::print_rules::answer_space::tests::Metrics,
            &mut |_| panic!("no historic asset needed"),
        )
        .unwrap()
    }
    #[test]
    fn common_prepare_preserves_sources_and_respects_manual_short_and_calculation_space() {
        let questions = json!([{"id":1,"question_type":"选择题","answer_space":2,"stem_html":"<p>选择 A.甲 B.乙 C.丙 D.丁</p>"},{"id":2,"question_type":"解答题","answer_space":0,"stem_html":"<p>手动零行</p>"},{"id":3,"question_type":"解答题","answer_space":2,"stem_html":"<p>计算：(1)x+y；(2)x-y</p>"}]);
        let before = questions.clone();
        let output = prepare(
            questions.as_array().unwrap(),
            json!({"space_mode":"manual","answer_space":3}),
        );
        assert_eq!(output.questions[0]["answer_space"], 0);
        assert_eq!(output.questions[1]["answer_space"], 0);
        assert_eq!(output.questions[2]["answer_space"], 0);
        assert!(
            output.questions[2]["stem_html"]
                .as_str()
                .unwrap()
                .contains("data-answer-lines=\"2\"")
        );
        assert_eq!(questions, before);
    }
    #[test]
    fn inline_teacher_removes_calculation_bands_without_changing_prompt_or_student_budget() {
        let questions=vec![json!({"id":1,"question_type":"解答题","answer_space":2,"stem_html":"<p>计算：(1)x+y；(2)x-y</p>"})];
        for teacher in [true,false] {
            let prepared=prepare_print_questions_for_edition(&questions,&json!({"space_mode":"manual"}),&crate::print_rules::answer_space::tests::Metrics,&mut |_|panic!("no assets"),
                Default::default(),teacher,||false,&mut |_,_|{}).unwrap();
            let html=prepared.questions[0]["stem_html"].as_str().unwrap();
            assert!(html.contains("calculation-items"));
            assert_eq!(html.contains("calculation-space"),!teacher);
            assert!(html.contains("x+y"));
        }
    }
    #[test]
    fn common_prepare_uses_effective_diagram_credit_and_content_geometry_independent_of_identity() {
        let question = json!({"id":7,"source_key":"course:before","question_type":"解答题","stem_html":"<p>短正文</p><div class=\"figure-group\"><img src=\"/assets/wide\"></div>"});
        let output = prepare(
            &[question.clone()],
            json!({"space_mode":"auto","answer_space":12}),
        );
        assert!(output.questions[0]["answer_space"].as_u64().unwrap() < 12);
        let mut renamed = question;
        renamed["id"] = 99.into();
        renamed["source_key"] = "course:after".into();
        assert_eq!(
            output.questions[0]["stem_html"],
            prepare(&[renamed], json!({"space_mode":"auto","answer_space":12})).questions[0]["stem_html"]
        );
    }
    #[test]
    fn source_labels_are_removed_only_for_separate_question_numbers() {
        for (tail, removed) in [
            (". 已知条件", true),
            ("若x=1", true),
            ("x+1", false),
            ("个三角形", false),
        ] {
            let q = json!({"id":1,"number":"3","question_type":"解答题","stem_html":format!("<p><math><mn>3</mn></math>{tail}</p>")});
            let output = prepare(&[q], json!({}));
            assert_eq!(
                output.questions[0]["stem_html"]
                    .as_str()
                    .unwrap()
                    .contains("<mn>3</mn>"),
                !removed
            );
        }
    }
    #[test]
    fn source_number_cleanup_handles_styled_runs_but_preserves_decimals_and_subquestions(){
        for (html,expected) in [("<p><b>10</b><span>. </span>教材 P117</p>","教材 P117"),("<p>10.5 米</p>","10.5 米"),("<p>（10）计算</p>","(10)计算")]{
            let q=json!({"id":1,"number":"10","source_key":"first","stem_html":html});let first=prepare(&[q.clone()],json!({}));let mut renamed=q;renamed["id"]=900.into();renamed["source_key"]="renamed".into();let second=prepare(&[renamed],json!({}));assert_eq!(first.questions[0]["stem_html"],second.questions[0]["stem_html"]);assert_eq!(crate::export_tree::parse(first.questions[0]["stem_html"].as_str().unwrap()).text(),expected);
        }
    }
    #[test]
    fn unchecked_source_panel_stays_an_image_and_duplicate_transcription_is_removed() {
        let question = json!({"id":1,"stem_html":"<div class=\"editable-transcription\"><p>不确定转录</p></div> <div class=\"unresolved-source-graphic\"><img class=\"source-panel\" src=\"/assets/unknown.svg\"></div>"});
        let output = prepare(&[question], json!({}));
        assert!(
            !output.questions[0]["stem_html"]
                .as_str()
                .unwrap()
                .contains("不确定转录")
        );
        assert_eq!(output.report["image_body_question_ids"], json!([1]));
    }

    #[test]
    fn knowledge_card_defaults_to_zero_auto_lines_and_low_density_composite_scales_moderately() {
        let card = json!({
            "id": 1,
            "question_type": "待判断",
            "stem_html": "<p>【概念梳理】勾股定理逆定理的定义与判定方法。</p>"
        });
        let out = prepare(&[card], json!({"space_mode": "auto", "answer_space": 3}));
        assert_eq!(out.questions[0]["answer_space"], json!(0));

        // Low-density 1x3 composite vs standard 1x3 composite for solution
        let (std_w, _) = crate::print_rules::figure_size::resolve_print_size_with_density_in(
            (300.0, 100.0), "解答题", "composite", Some("standard"), None, Some((1, 3)), None, 175.0
        ).unwrap();
        let (low_w, _) = crate::print_rules::figure_size::resolve_print_size_with_density_in(
            (300.0, 100.0), "解答题", "composite", Some("standard"), None, Some((1, 3)), Some("low"), 175.0
        ).unwrap();
        assert!((std_w - 120.0).abs() < 0.01, "Standard 1x3 composite = 40*3=120mm, got {std_w}");
        assert!((low_w - 78.0).abs() < 0.01, "Low-density 1x3 composite = 26*3=78mm, got {low_w}");

        // Low-density 2x2 composite for solution: 26*2 = 52mm height
        let (_, low_h) = crate::print_rules::figure_size::resolve_print_size_with_density_in(
            (160.0, 200.0), "解答题", "composite", Some("standard"), None, Some((2, 2)), Some("low"), 175.0
        ).unwrap();
        assert!((low_h - 52.0).abs() < 0.01, "Low-density 2x2 composite height = 26*2=52mm, got {low_h}");
    }
}
