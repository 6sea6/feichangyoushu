use crate::{
    CoreError,
    export_tree::{Node, Tree},
    print_rules::{PrintMetrics, figure_size},
};
use serde_json::{Value, json};
use std::collections::HashSet;

/// Preserve edited pages, otherwise resolve the retained printing plan against
/// its classroom figure instances. All work is on copies of source records.
pub fn selected_print_pages(
    question: &Value,
    metrics: &impl PrintMetrics,
) -> Result<Vec<Value>, CoreError> {
    super::figure_reuse::validate(question)?;
    let layouts = question
        .get("course_layout")
        .and_then(Value::as_array)
        .filter(|pages| !pages.is_empty());
    let current=question.get("pages").and_then(Value::as_array).filter(|pages|!pages.is_empty()).cloned()
        .unwrap_or_else(||vec![json!({"id":question.get("id").map(Value::to_string).unwrap_or_else(||"print".into()),"html":question.get("stem_html").and_then(Value::as_str).unwrap_or("")})]);
    let Some(layouts) = layouts else {
        return Ok(current);
    };
    // Authored pages already contain their image instances. Figure declarations
    // supply print hints; appending them again would duplicate every diagram.
    if layouts.iter().any(|page|page["layout"]=="authored") {return Ok(current);}
    if question["body_edited"] == true || !crate::course_merge::matches_compatibility_pages(&question["pages"],layouts)? {
        return Ok(current);
    }
    let empty = json!({});
    let plan = question
        .get("print_layout")
        .filter(|value| !value.is_null())
        .unwrap_or(&empty);
    crate::course_validation::validate_print_layout(plan, layouts)?;
    let kind = crate::export_input::question_type(question);
    let mut lookup = Vec::<(&str, &Value)>::new();
    let mut option_ids = HashSet::new();
    for page in layouts {
        for figure in page
            .get("figures")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = figure["id"]
                .as_str()
                .ok_or_else(|| CoreError::InvalidInput("题图身份无效".into()))?;
            if page["layout"] == "options" {
                option_ids.insert(id);
            }
            if let Some((_, previous)) = lookup.iter_mut().find(|(old, _)| *old == id) {
                *previous = figure;
            } else {
                lookup.push((id, figure));
            }
        }
    }
    let defaults = lookup
        .iter()
        .map(|(id, _)| json!({"id":id}))
        .collect::<Vec<_>>();
    let specs = plan
        .get("figures")
        .and_then(Value::as_array)
        .unwrap_or(&defaults);
    let anchor_ids=layouts.iter().map(|page|crate::figure_anchors::references(&crate::export_tree::parse(page["html"].as_str().unwrap_or("")))).collect::<Result<Vec<_>,_>>()?.into_iter().flatten().collect::<HashSet<_>>();
    let anchored_sources=lookup.iter().filter(|(id,_)|anchor_ids.contains(*id)).filter_map(|(_,f)|Some((f["src"].as_str()?,f["label"].as_str().unwrap_or("")))).collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    let (mut pictures, mut options) = (Vec::new(), Vec::new());
    for spec in specs {
        let effective=super::figure_reuse::effective_spec(question,spec);
        let spec=&effective;
        let id = spec["id"]
            .as_str()
            .ok_or_else(|| CoreError::InvalidInput("打印题图身份无效".into()))?;
        let source = lookup
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, value)| *value)
            .ok_or_else(|| CoreError::InvalidInput("打印引用不存在的题图实例".into()))?;
        let image_source=spec["reuse_of"].as_str().and_then(|base|lookup.iter().find(|(known,_)|*known==base).map(|(_,value)|*value)).unwrap_or(source);
        let src = image_source["src"]
            .as_str()
            .ok_or_else(|| CoreError::InvalidInput("题图素材引用无效".into()))?;
        let label = spec["label"].as_str().unwrap_or_else(||source["label"].as_str().unwrap_or(""));
        let anchored=anchor_ids.contains(id);
        if !anchored && anchored_sources.contains(&(src,label)) && spec["repeat"]!=true { continue; }
        let fresh = seen.insert((src.to_owned(), label.to_owned()));
        if !anchored && !fresh && spec["repeat"] != true {
            continue;
        }
        let option =
            plan["layout"] == "options" || spec["role"] == "option" || option_ids.contains(id);
        let role = if option {
            "option"
        } else {
            spec["role"].as_str().unwrap_or("diagram")
        };
        let panels = spec.get("panel_grid").map(|grid| {
            (
                grid["rows"].as_u64().unwrap_or(0) as u8,
                grid["columns"].as_u64().unwrap_or(0) as u8,
            )
        });
        let usage = spec["usage"].as_str();
        let answer_mode = spec["answer_mode"].as_str();
        let density = spec["density"].as_str();
        let (width, _) = figure_size::figure_size_for_usage_from_source(
            src,
            &kind,
            role,
            spec["complexity"].as_str(),
            spec["width_mm"].as_f64(),
            panels,
            usage,
            answer_mode,
            density,
            metrics,
        )
        .map_err(CoreError::InvalidInput)?;
        let mut group = super::node(
            "div",
            &[
                (
                    "class",
                    if option {
                        "figure-group print-figure option-figure"
                    } else {
                        "figure-group print-figure"
                    },
                ),
                ("data-print-width-mm", &figure_size::general_six(width)),
                ("data-print-role", role),
                (
                    "data-print-repeat",
                    if spec["repeat"] == true {
                        "true"
                    } else {
                        "false"
                    },
                ),
                ("data-figure-id", id),
            ],
            vec![],
        );
        if spec["width_mm"].is_null() { group.set_attr("data-print-auto-width", "true"); }
        if let Some(complexity) = spec["complexity"].as_str() {
            group.set_attr("data-print-complexity", complexity)
        }
        if let Some(usage) = usage {
            group.set_attr("data-print-usage", usage);
        }
        if let Some(mode) = spec["answer_mode"].as_str() {
            group.set_attr("data-print-answer-mode", mode);
        }
        if let Some(density) = density {
            group.set_attr("data-print-density", density);
        }
        if let Some((rows, columns)) = panels {
            group.set_attr("data-print-panel-rows", rows.to_string());
            group.set_attr("data-print-panel-columns", columns.to_string());
        }
        group.children.push(
            super::node(
                "img",
                &[("src", src), ("alt", source["alt"].as_str().unwrap_or(""))],
                vec![],
            )
            .into(),
        );
        if !label.is_empty() {
            group.children.push(
                super::node(
                    "div",
                    &[("class", "figure-caption")],
                    vec![Tree::Text(label.into())],
                )
                .into(),
            );
        }
        if option {
            options.push(group)
        } else {
            pictures.push(group)
        }
    }
    if !anchor_ids.is_empty() {
        let mut available=pictures;available.extend(options);
        let mut stages=vec![];
        for page in layouts {
            crate::figure_anchors::validate_page(page)?;
            let mut tree=crate::export_tree::parse(page["html"].as_str().unwrap_or(""));
            let mut local=vec![];let mut retained=vec![];
            for figure in available {
                if page["figures"].as_array().is_some_and(|items|items.iter().any(|f|f["id"].as_str()==figure.attr("data-figure-id"))) { local.push(figure); } else { retained.push(figure); }
            }
            available=retained;
            crate::figure_anchors::resolve(&mut tree,&mut local)?;
            tree.children.extend(local.into_iter().map(Tree::from));
            stages.push(json!({"id":page["id"],"html":tree.serialize()}));
        }
        return super::join_print_pages(&stages);
    }
    // Resolve each figure beside its source material before joining classroom
    // continuations. Deduplication above already chose the first occurrence.
    if layouts.len()>1 && plan["html"].is_null() && options.is_empty() && !["选择题","填空题"].contains(&kind.as_str()) {
        let mut stages=vec![];
        for page in layouts {
            let mut tree=crate::export_tree::parse(page["html"].as_str().unwrap_or(""));
            let mut retained=vec![];
            for picture in pictures {
                let belongs=page["figures"].as_array().is_some_and(|items|items.iter().any(|f|f["id"].as_str()==picture.attr("data-figure-id")));
                if belongs { tree.children.push(picture.into()); } else { retained.push(picture); }
            }
            pictures=retained;
            stages.push(json!({"id":page["id"],"html":tree.serialize()}));
        }
        return super::join_print_pages(&stages);
    }
    let body = if let Some(html) = plan["html"].as_str() {
        html.to_owned()
    } else {
        super::join_print_pages(
            &layouts
                .iter()
                .map(|page| json!({"id":page["id"],"html":page["html"]}))
                .collect::<Vec<_>>(),
        )?
        .iter()
        .filter_map(|page| page["html"].as_str())
        .collect()
    };
    let body = super::normalize_print_html(
        &body,
        question.get("score").filter(|value| !value.is_null()),
    )?;
    let mut body = crate::export_tree::parse(&body);
    if !options.is_empty() {
        body.children.push(
            super::node(
                "div",
                &[("class", "options graphic-options")],
                options.into_iter().map(Tree::from).collect(),
            )
            .into(),
        );
    }
    let layout = plan["layout"].as_str().unwrap_or("auto");
    let mut right = layout == "right"
        || (layout == "auto"
            && !["选择题", "填空题"].contains(&kind.as_str())
            && pictures.len() == 1
            && !body
                .children
                .iter()
                .any(|child| child.has_class("graphic-options")));
    if pictures
        .iter()
        .any(|p| p.attr("data-print-usage") == Some("on_figure"))
    {
        // Drawing-on-figure base diagrams must drop below full-width prose into the
        // answering area (`on_figure_in`), never be squeezed into a side panel.
        right = false;
    } else if pictures.len() == 1
        && pictures[0]
            .attr("data-print-width-mm")
            .and_then(|width| width.parse::<f64>().ok())
            .is_some_and(|width| {
                width > 175. - figure_size::MIN_TEXT_WIDTH_MM - figure_size::FIGURE_TEXT_GAP_MM
            })
    {
        right = false;
    }
    if right && !pictures.is_empty() {
        let mut children =
            vec![super::node("div", &[("class", "print-text")], body.children).into()];
        children.extend(pictures.into_iter().map(Tree::from));
        body = Node {
            tag: "root".into(),
            attrs: vec![],
            children: vec![super::node("div", &[("class", "print-layout-right")], children).into()],
        };
    } else {
        body.children.extend(pictures.into_iter().map(Tree::from));
    }
    Ok(vec![json!({"id":layouts[0]["id"],"html":body.serialize()})])
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    struct Metrics;
    impl PrintMetrics for Metrics {
        fn text_width_pt(&self, _text: &str, _font: f64) -> Option<f64> {
            None
        }
        fn math_size_pt(&self, _node: &crate::export_tree::Node, _font: f64) -> Option<(f64, f64)> {
            None
        }
        fn image_size_px(&self, _source: &str) -> Option<(f64, f64)> {
            Some((600., 100.))
        }
    }
    fn question() -> Value {
        let layouts = json!([{"id":"page","html":"<p>课堂原正文</p>","figures":[{"id":"figure","src":format!("/assets/{}.svg","a".repeat(64)),"asset_id":"approved","alt":"批准图"}]}]);
        let pages = crate::course_merge::compatibility_pages(layouts.as_array().unwrap()).unwrap();
        json!({"id":1,"source_key":"course:synthetic:q","number":"11","course_layout":layouts,"pages":pages,"stem_html":"原聚合正文","print_layout":{"html":"<p>既有打印正文</p>","figures":[{"id":"figure","role":"composite","width_mm":80,"panel_grid":{"rows":1,"columns":3},"complexity":"standard"}]}})
    }
    #[test]
    fn authored_pages_keep_each_image_once_and_preserve_print_hints(){
        let mut q=question();
        q["course_layout"][0]["layout"]="authored".into();
        let source=q["course_layout"][0]["figures"][0]["src"].as_str().unwrap();
        q["course_layout"][0]["html"]=format!("<div class=\"qtext\"><p>正文</p></div><div class=\"figure-group\" data-figure-id=\"figure\"><img src=\"{source}\"></div>").into();
        q["pages"]=crate::course_merge::compatibility_pages(q["course_layout"].as_array().unwrap()).unwrap();
        q["print_layout"].as_object_mut().unwrap().remove("html");
        let pages=super::selected_print_pages(&q,&Metrics).unwrap();
        assert_eq!(pages,q["pages"].as_array().unwrap().clone());
        assert_eq!(pages[0]["html"].as_str().unwrap().matches("<img ").count(),1);
        assert_eq!(q["print_layout"]["figures"][0]["role"],"composite");
    }
    #[test]
    fn original_print_plan_resolves_figure_metadata_without_changing_source() {
        let question = question();
        let before = question.clone();
        let pages = super::selected_print_pages(&question, &Metrics).unwrap();
        let html = pages[0]["html"].as_str().unwrap();
        assert!(html.contains("既有打印正文"));
        assert!(!html.contains("课堂原正文"));
        assert!(html.contains("print-layout-right"));
        assert!(html.contains("data-print-width-mm=\"80\""));
        assert!(html.contains("data-print-panel-columns=\"3\""));
        assert_eq!(question, before);
    }
    #[test]
    fn local_edits_and_divergent_pages_win_over_retained_classroom_and_print_plans() {
        for explicit in [false, true] {
            let mut question = question();
            question["pages"] =
                json!([{"id":"local","html":"<p>本地修改正文</p>","future":{"keep":true}}]);
            question["body_edited"] = explicit.into();
            let before = question.clone();
            let pages = super::selected_print_pages(&question, &Metrics).unwrap();
            assert_eq!(pages, question["pages"].as_array().unwrap().clone());
            assert_eq!(question, before);
        }
    }
    #[test]
    fn original_text_without_figures_and_stem_only_legacy_records_are_supported() {
        let mut question = question();
        question["course_layout"][0]["figures"] = json!([]);
        question["pages"] =
            crate::course_merge::compatibility_pages(question["course_layout"].as_array().unwrap())
                .unwrap();
        question["print_layout"] = json!({"layout":"text","html":"<p>打印结构正文</p>"});
        assert!(
            super::selected_print_pages(&question, &Metrics).unwrap()[0]["html"]
                .as_str()
                .unwrap()
                .contains("打印结构正文")
        );
        let legacy = json!({"id":9,"stem_html":"<p>旧题干</p>"});
        assert_eq!(
            super::selected_print_pages(&legacy, &Metrics).unwrap()[0]["html"],
            legacy["stem_html"]
        );
    }
    #[test]
    fn non_authored_on_figure_diagram_skips_side_layout_and_enters_answering_area() {
        let mut q = question();
        q["course_layout"][0]["layout"] = "right".into();
        q["print_layout"] = json!({
            "figures": [{
                "id": "figure",
                "role": "grid",
                "complexity": "complex",
                "usage": "on_figure",
                "answer_mode": "draw_and_write"
            }]
        });
        let pages = super::selected_print_pages(&q, &Metrics).unwrap();
        let html = pages[0]["html"].as_str().unwrap();
        assert!(!html.contains("print-layout-right"), "on_figure must not wrap in side column: {html}");
        assert!(html.contains("data-print-usage=\"on_figure\""), "{html}");
    }
}
