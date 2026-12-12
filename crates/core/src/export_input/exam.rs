use super::question_type;
use crate::CoreError;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// A displayed lesson may combine records from several imported courses.
/// Its whole catalog ancestry, rather than the last ID or title, identifies it.
pub(super) fn lesson_key(q: &Value) -> String {
    let path = crate::course_catalog::display_path(q["catalog_path"].as_array().cloned().unwrap_or_default());
    if let Some(i) = path.iter().position(|node| node["kind"] == "lesson") {
        return json!(path[..=i].iter().map(|n| [&n["kind"], &n["id"]]).collect::<Vec<_>>()).to_string();
    }
    if q["source_lesson"].as_str().is_some_and(|s| !s.is_empty()) {
        return json!([q["course_id"], q["source_chapter"], q["source_lesson"]]).to_string();
    }
    if path.is_empty() && q["lesson"].as_str().is_some_and(|s| !s.is_empty()) {
        return json!([q["group"],q["chapter"],q["lesson"]]).to_string();
    }
    json!(path.iter().filter(|n| n["kind"] != "section" && n["kind"] != "topic")
        .map(|n| [&n["kind"], &n["id"]]).collect::<Vec<_>>()).to_string()
}

fn exam_lesson(rows: &[&Value]) -> bool {
    let first = rows[0];
    let title = first["catalog_path"].as_array().and_then(|path|
        path.iter().find(|n| n["kind"] == "lesson")).and_then(|n| n["title"].as_str())
        .or_else(|| first["lesson"].as_str()).unwrap_or("");
    if ["试卷","考试","月考","期中考","期末考","测试","测评卷","检测卷","模拟卷","测验","竞赛卷"]
        .iter().any(|label| title.contains(label)) { return true; }

    // A custom lesson name can still contain the numbered sections of a paper.
    // Ordinary assignments also use this convention; distinguish them by their
    // explicit assignment title unless the section or item actually carries marks.
    let mut kinds = [false; 3];
    let mut scored = false;
    for q in rows {
        scored |= q["score"].is_number();
        let path = q["catalog_path"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let labels = path.iter().filter(|n| n["kind"] == "section").filter_map(|n| n["title"].as_str())
            .chain(q["section"].as_str());
        for label in labels {
            let text: String = label.chars().filter(|c| !c.is_whitespace()).collect();
            for (i, (ordinal, kind)) in [('一',"选择题"),('二',"填空题"),('三',"解答题")].iter().enumerate() {
                if let Some(rest) = text.strip_prefix(*ordinal)
                    .and_then(|s| s.strip_prefix(['、','．','.'])).and_then(|s| s.strip_prefix(kind)) {
                    kinds[i] = true;
                    scored |= rest.contains('分');
                }
            }
        }
    }
    kinds.iter().all(|&present| present) && (scored || !["作业","练习"].iter().any(|label| title.contains(label)))
}

pub(super) fn complete_lessons(db: &Connection, selected: &[Value]) -> Result<HashSet<String>, CoreError> {
    let mut lessons = HashMap::<String, Vec<&Value>>::new();
    for q in selected {
        lessons.entry(lesson_key(q)).or_default().push(q);
    }
    let counts: HashMap<_, _> = lessons.into_iter().filter(|(_, rows)| exam_lesson(rows))
        .map(|(key, rows)| (key, rows.len())).collect();
    if counts.is_empty() { return Ok(HashSet::new()); }
    let mut all = HashMap::<String, usize>::new();
    let mut query = db.prepare("SELECT payload FROM question_catalog")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let record: Value = serde_json::from_str(&row.get::<_, String>(0)?)?;
        let key = lesson_key(&record);
        if counts.contains_key(&key) { *all.entry(key).or_default() += 1; }
    }
    Ok(counts.into_iter().filter_map(|(key, n)| (all.get(&key) == Some(&n)).then_some(key)).collect())
}

fn score_text(value: f64) -> String {
    // Subtotals of decimal marks can contain binary floating-point noise.
    format!("{value:.9}").trim_end_matches('0').trim_end_matches('.').into()
}

/// Number only sections that occur, keeping the user's relative order inside each.
pub(super) fn group_questions(questions: &mut Vec<Value>) {
    let mut sections = [Vec::new(), Vec::new(), Vec::new()];
    for q in questions.drain(..) {
        let index = match question_type(&q).as_str() {
            "选择题" => 0, "填空题" => 1, _ => 2,
        };
        sections[index].push(q);
    }
    let groups = ["选择题", "填空题", "解答题"].into_iter().zip(sections).filter(|(_, rows)| !rows.is_empty());
    for (ordinal, (kind, mut rows)) in ["一", "二", "三"].iter().zip(groups) {
        let total: Option<f64> = rows.iter().map(|q| q["score"].as_f64()).sum();
        let mut heading = format!("{ordinal}、{kind}");
        if let Some(total) = total {
            let uniform = rows[0]["score"].as_f64().filter(|first|
                kind != "解答题" && rows.iter().all(|q| q["score"].as_f64() == Some(*first)));
            if let Some(mark) = uniform {
                heading.push_str(&format!("（每题{}分，共{}分）", score_text(mark), score_text(total)));
                for row in &mut rows {
                    row["_print_score_in_heading"] = true.into();
                }
            } else {
                heading.push_str(&format!("（共{}分）", score_text(total)));
            }
        }
        rows[0]["_print_section_heading"] = heading.into();
        questions.append(&mut rows);
    }
}
