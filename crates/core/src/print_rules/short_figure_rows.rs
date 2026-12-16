use super::figure_size::{figure_horizontal_units,spread_figure_columns_mm};
use crate::{
    CoreError,
    export_tree::{Node, Tree},
};
use serde_json::{Value, json};

pub const MAX_SHARED_PICTURES: usize = 4;
/// Four picture owners may straddle an intervening plain short question.
pub const MAX_SHARED_SPAN: usize = MAX_SHARED_PICTURES + 1;
#[derive(Clone)]
struct Candidate {
    index: usize,
    tree: Node,
    figure: Node,
    width: f64,
    mode: String,
}
fn inspect(
    node: &Node,
    protected: bool,
    figures: &mut Vec<Node>,
    images: &mut Vec<Node>,
    unsafe_image: &mut bool,
) {
    let protected = protected
        || ["table", "math"].contains(&node.tag.as_str())
        || ["options", "source-panel", "anchored-figure", "anchored-figure-panel", "print-on-figure-answer"]
            .iter()
            .any(|class| node.has_class(class))
        || node.attr("data-print-usage") == Some("on_figure")
        || node.tag == "p"
            && !node.text().trim().is_empty()
            && node
                .children
                .iter()
                .filter_map(Tree::element)
                .any(|node| node.tag == "img");
    if node.has_class("figure-group") {
        figures.push(node.clone());
        if protected {
            *unsafe_image = true;
        }
    }
    if node.tag == "img" {
        images.push(node.clone());
        if protected {
            *unsafe_image = true;
        }
    }
    for child in node.children.iter().filter_map(Tree::element) {
        inspect(child, protected, figures, images, unsafe_image);
    }
}
fn div(class: &str, children: Vec<Tree>) -> Node {
    let mut node = Node::new("div");
    node.set_attr("class", class);
    node.children = children;
    node
}
fn wrap(node: &mut Node, image: &Node, figure: &Node) {
    for child in &mut node.children {
        if child.element() == Some(image) {
            *child = figure.clone().into();
        } else if let Some(node) = child.element_mut() {
            wrap(node, image, figure);
        }
    }
}
fn detach(node: &mut Node, figure: &Node, classes: &[&str]) {
    let mut children = vec![];
    for mut child in std::mem::take(&mut node.children) {
        if child.element() == Some(figure) {
            continue;
        }
        if let Some(node) = child.element_mut() {
            detach(node, figure, classes);
            if classes.iter().any(|class| node.has_class(class)) {
                children.append(&mut node.children);
                continue;
            }
        }
        children.push(child);
    }
    node.children = children;
}
fn write(question: &mut Value, tree: &Node) {
    let html = tree.serialize();
    question["pages"] = json!([{"id":"print","html":html}]);
    question["stem_html"] = html.into();
}
fn flush(pending: &mut Vec<Candidate>, questions: &mut [Value],offset:usize, width: f64) {
    if pending.is_empty() {
        return;
    }
    let n = pending.len();
    let mut best = vec![((0usize, 0usize, 0usize), n); n + 1];
    for start in (0..n).rev() {
        let mut options = vec![];
        for end in start + 1..=(start + MAX_SHARED_PICTURES).min(n) {
            let count = end - start;
            let span = pending[end - 1].index - pending[start].index + 1;
            let widths=pending[start..end].iter().map(|item|item.width).collect::<Vec<_>>();
            let units=pending[start..end].iter().map(|item|figure_horizontal_units(&item.figure)).collect::<Vec<_>>();
            if span > MAX_SHARED_SPAN || spread_figure_columns_mm(&widths,&units,width).is_none() {
                break;
            }
            let cost = best[end].0;
            options.push((
                (
                    cost.0 + 1,
                    cost.1 + usize::from(count == 1),
                    cost.2 + (span - count) * count,
                ),
                usize::MAX - count,
                end,
            ));
        }
        let Some((cost, _, end)) = options.into_iter().min() else {
            pending.clear();
            return;
        };
        best[start] = (cost, end);
    }
    let mut start = 0;
    while start < n {
        let end = best[start].1;
        if end - start >= 2 {
            let mut figures = vec![];
            for candidate in &pending[start..end] {
                let mut tree = candidate.tree.clone();
                let mut figure = candidate.figure.clone();
                detach(&mut tree, &figure, &["print-layout-right"]);
                let caption = figure
                    .children
                    .iter()
                    .position(|node| node.has_class("figure-caption"));
                let existing = caption
                    .map(|index| figure.children[index].text())
                    .unwrap_or_default();
                let prefix = format!("第{}题", candidate.index + offset + 1);
                let label = if existing.starts_with(&prefix) {
                    existing
                } else {
                    format!(
                        "{prefix}{}",
                        if existing.is_empty() {
                            String::new()
                        } else {
                            format!(" · {existing}")
                        }
                    )
                };
                if let Some(index) = caption {
                    figure.children[index].element_mut().unwrap().children =
                        vec![Tree::Text(label)];
                } else {
                    figure
                        .children
                        .push(div("figure-caption", vec![Tree::Text(label)]).into());
                }
                write(&mut questions[candidate.index], &tree);
                questions[candidate.index]["_figure_batch"] = true.into();
                figures.push(figure.into());
            }
            let first = pending[start].index;
            let last = pending[end - 1].index;
            questions[first]["_figure_batch_start"] = true.into();
            questions[last]["_figure_batch_end"] = true.into();
            let mut tree =
                crate::export_tree::parse(questions[last]["stem_html"].as_str().unwrap());
            tree.children
                .push(div("print-figures graphic-options shared-figure-row", figures).into());
            write(&mut questions[last], &tree);
        }
        start = end;
    }
    pending.clear();
}
/// Shared row planning uses at most four nearby pictures. The DP keeps
/// only a cost and next boundary, avoiding quadratic copies of complete tails.
pub fn arrange_figure_rows(questions: &mut [Value], teacher: bool) -> Result<(), CoreError> {
    arrange_figure_rows_at(questions,teacher,0,super::FigureArea::default(), &[])
}
fn arrange_figure_rows_at(questions: &mut [Value], teacher: bool,offset:usize,area:super::FigureArea, deferred: &[bool]) -> Result<(), CoreError> {
    if teacher {
        return Ok(());
    }
    for question in questions.iter_mut() {
        if let Some(record) = question.as_object_mut() {
            for flag in ["_figure_batch", "_figure_batch_start", "_figure_batch_end"] {
                record.remove(flag);
            }
        }
    }
    let mut pending = vec![];
    let mut candidates = vec![];
    for index in 0..questions.len() {
        let question = &questions[index];
        let kind = crate::export_input::question_type(question);
        let pages = question["pages"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let html = pages
            .iter()
            .filter_map(|page| page["html"].as_str())
            .collect::<String>();
        let mut tree = crate::export_tree::parse(&html);
        let (mut figures, mut images, mut unsafe_image) = (vec![], vec![], false);
        inspect(&tree, false, &mut figures, &mut images, &mut unsafe_image);
        if images.len() == 1 && figures.is_empty() && !unsafe_image {
            let image = &images[0];
            let mut figure = div("figure-group", vec![image.clone().into()]);
            figure.set_attr(
                "data-print-width-mm",
                image.attr("data-print-width-mm").unwrap_or("32"),
            );
            wrap(&mut tree, image, &figure);
            figures.push(figure);
        }
        let short = ["选择题", "填空题"].contains(&kind.as_str());
        let mode = question["print_layout"]["figure_flow"]
            .as_str()
            .unwrap_or("auto")
            .to_owned();
        let width = figures
            .first()
            .and_then(|figure| figure.attr("data-print-width-mm"))
            .and_then(|width| width.parse::<f64>().ok())
            .unwrap_or(99.);
        let eligible = short
            && pages.len() == 1
            && figures.len() == 1
            && images.len() == 1
            && !unsafe_image
            && question["answer_space"].as_f64().unwrap_or(0.) == 0.
            && width > 0.
            && width <= area.width_mm - 10.;
        let candidate = if eligible {
            Some(Candidate {
                index,
                tree,
                figure: figures[0].clone(),
                width,
                mode: mode.clone(),
            })
        } else {
            None
        };
        if let Some(candidate) = &candidate && !deferred.get(index).copied().unwrap_or(false) {
            candidates.push(candidate.clone());
        }
        if ["question-right", "options-right"].contains(&mode.as_str()) {
            flush(&mut pending, questions,offset,area.width_mm);
            continue;
        }
        if let Some(candidate) = candidate {
            pending.push(candidate);
        } else if !images.is_empty() || !short {
            flush(&mut pending, questions,offset,area.width_mm);
        }
    }
    flush(&mut pending, questions,offset,area.width_mm);
    for candidate in candidates {
        let question = &mut questions[candidate.index];
        if question["_figure_batch"] == true
            || candidate.mode == "row"
            || candidate.width > area.width_mm - area.min_side_prose_mm - area.side_gap_mm
        {
            continue;
        }
        let mut tree = candidate.tree;
        detach(
            &mut tree,
            &candidate.figure,
            &["print-figures", "print-layout-right", "print-text"],
        );
        let option = tree
            .children
            .iter()
            .position(|child| child.has_class("options"));
        let beside = option.is_some()
            && (candidate.mode == "options-right"
                || candidate.mode == "auto"
                    && (tree.text().chars().count() > 120 || candidate.width > 48.));
        let body = if beside {
            vec![tree.children[option.unwrap()].clone()]
        } else {
            std::mem::take(&mut tree.children)
        };
        let mut side = div(
            "print-layout-side",
            vec![div("print-text", body).into(), candidate.figure.into()],
        );
        if area.side_gap_mm != super::figure_size::FIGURE_TEXT_GAP_MM { side.set_attr("data-print-side-gap-mm", area.side_gap_mm.to_string()); }
        side.set_attr(
            "data-print-side",
            if beside { "options" } else { "question" },
        );
        if beside {
            tree.children[option.unwrap()] = side.into();
        } else {
            tree.children = vec![side.into()];
        }
        write(question, &tree);
    }
    Ok(())
}

/// Keep automatic pictures owned by their questions until the measured model
/// chooses a layout. Existing batch flags describe the compatibility baseline.
pub fn defer_auto_figure_rows(questions:&mut [Value],sources:&[Value],teacher:bool)->Result<(),CoreError>{
    defer_auto_figure_rows_in(questions, sources, teacher, super::FigureArea::default())
}
pub fn defer_auto_figure_rows_in(questions: &mut [Value], sources: &[Value], teacher: bool, area: super::FigureArea) -> Result<(), CoreError> {
    if questions.len()!=sources.len(){return Err(CoreError::InvalidInput("图组候选与来源题数不一致".into()));}
    let originals=questions.to_vec();
    // Never let the legacy grouping baseline cross a source/section boundary.
    let context=|q:&Value| format!("{}\u{1f}{}",crate::export_input::question_type(q),["group","chapter","lesson","section"].iter().map(|k|q[*k].as_str().unwrap_or("")).collect::<Vec<_>>().join("\u{1f}"));
    let hard=|q:&Value|q["pages"].as_array().is_some_and(|pages|pages.iter().any(|p|p["html"].as_str().is_some_and(|h|h.contains("page-break")||h.contains("<table")||h.contains("anchored-figure"))));
    if teacher { return Ok(()); }
    let mut eligible=originals.iter().zip(sources).map(|(q,source)|{
        let mut figures=vec![];let mut images=vec![];let mut unsafe_image=false;
        let tree=crate::export_tree::parse(q["stem_html"].as_str().unwrap_or(""));
        inspect(&tree,false,&mut figures,&mut images,&mut unsafe_image);
        let short=["选择题","填空题"].contains(&crate::export_input::question_type(q).as_str());
        let automatic=q["print_layout"]["layout"].as_str().unwrap_or("auto")=="auto"&&q["print_layout"]["figure_flow"].as_str().unwrap_or("auto")=="auto";
        let source_space=source.get("_print_source_answer_space").unwrap_or(&source["answer_space"]).as_f64().unwrap_or(0.);
        if !short || !automatic || hard(q) || unsafe_image || figures.len() != 1 || images.len() != 1
            || !q["pages"].as_array().is_some_and(|pages| pages.len() == 1)
            || q["answer_space"].as_f64().unwrap_or(0.) != 0. || source_space != 0. {
            return None;
        }
        // Hand the solver the owner's prose and its one movable figure in reading
        // order. A fallback row and all sideways placements use the same content.
        let figure = figures.pop()?;
        let units = figure_horizontal_units(&figure);
        let mut prose = tree;
        detach(&mut prose, &figure, &["print-layout-right", "print-layout-side", "print-text", "print-figures", "print-figure-line"]);
        prose.children.push(figure.into());
        Some((units, prose))
    }).collect::<Vec<_>>();
    let deferred = eligible.iter().map(Option::is_some).collect::<Vec<_>>();
    let mut start=0;
    while start<questions.len(){let mut end=start+1;while end<questions.len()&&context(&sources[end])==context(&sources[start])&&!hard(&originals[end])&&!hard(&originals[end-1]){end+=1;}arrange_figure_rows_at(&mut questions[start..end],teacher,start,area,&deferred[start..end])?;start=end;}
    let mut group=None;
    for i in 0..questions.len(){
        if questions[i]["_figure_batch_start"]==true{group=Some(i);}
        if questions[i]["_figure_batch_end"]==true&&let Some(first)=group.take(){
            let valid=(first..=i).filter(|j|questions[*j]["_figure_batch"]==true).all(|j|eligible[j].is_some());
            if !valid{for e in &mut eligible[first..=i]{*e=None;}}
        }
    }
    for(i,units)in eligible.into_iter().enumerate(){if let Some((units, tree))=units {
        let mut single=originals[i].clone();
        write(&mut single, &tree);
        for flag in ["_figure_batch","_figure_batch_start","_figure_batch_end"]{if let Some(v)=questions[i].get(flag){single[flag]=v.clone();}}
        single["_print_auto_figure_units"]=units.into();questions[i]=single;
    }}
    Ok(())
}
#[cfg(test)]mod tests{
    #[test]fn shared_short_rows_match_legacy_runs_boundaries_and_teacher_behavior(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();for case in data["short_figure_rows"].as_array().unwrap(){let original=case["questions"].clone();let mut questions=original.as_array().unwrap().clone();super::arrange_figure_rows(&mut questions,case["teacher"].as_bool().unwrap()).unwrap();assert_eq!(serde_json::json!(questions),case["expected"],"{case}");assert_eq!(case["questions"],original);}}
    #[test]fn short_rows_do_not_depend_on_question_identity_or_source_filename(){let data:serde_json::Value=serde_json::from_str(include_str!("fixtures/legacy_rules.json")).unwrap();let mut before=data["short_figure_rows"][0]["questions"].as_array().unwrap().clone();let mut after=before.clone();for(index,question)in after.iter_mut().enumerate(){question["id"]=(900+index).into();question["source_key"]=format!("renamed:{index}").into();question["pages"][0]["html"]=question["pages"][0]["html"].as_str().unwrap().replace("/assets/wide","/assets/other-name").into();}super::arrange_figure_rows(&mut before,false).unwrap();super::arrange_figure_rows(&mut after,false).unwrap();for(a,b)in before.iter().zip(&after){assert_eq!(a.get("_figure_batch_start"),b.get("_figure_batch_start"));assert_eq!(a.get("_figure_batch_end"),b.get("_figure_batch_end"));assert_eq!(a.get("stem_html").cloned(),b.get("stem_html").and_then(|value|value.as_str()).map(|html|serde_json::json!(html.replace("/assets/other-name","/assets/wide"))));}}
}
