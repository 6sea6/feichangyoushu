use serde_json::Value;

pub fn reconstruct_stem_html(pages: &Value) -> Option<String> {
    let pages = pages.as_array()?;
    if pages.is_empty() {
        return None;
    }
    let mut result = String::new();
    for page in pages {
        result.push_str("<div class=\"source-page\">");
        result.push_str(page.get("html")?.as_str()?);
        result.push_str("</div>");
    }
    Some(result)
}

pub fn hydrate_stem_html(record: &mut Value) {
    if record["stem_html"].is_null()
        && let Some(html) = reconstruct_stem_html(&record["pages"])
    {
        record["stem_html"] = html.into();
    }
}

pub fn compact_stem_html(record: &mut Value) -> bool {
    if let Some(stem) = record["stem_html"].as_str()
        && reconstruct_stem_html(&record["pages"]).as_deref() == Some(stem)
    {
        record.as_object_mut().unwrap().remove("stem_html");
        return true;
    }
    false
}

pub(crate) fn encode(record: &Value) -> serde_json::Result<String> {
    let mut stored = record.clone();
    compact_stem_html(&mut stored);
    serde_json::to_string(&stored)
}

pub(crate) fn hydrate_snapshot(value: &mut Value) {
    if let Some(items) = value.get_mut("questions").and_then(Value::as_array_mut) {
        items.iter_mut().for_each(hydrate_stem_html);
    }
}

#[test]
fn persisted_and_public_stems() {
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    let ws = crate::Workspace::open(crate::WorkspaceConfig::new(root.path().join("ws")).unwrap())
        .unwrap();
    for (i, pages) in [
        json!([{"html":"甲"}]),
        json!([{"html":"甲"},{"html":"乙"}]),
        json!([]),
        json!([{"html":"不同"}]),
    ]
    .into_iter()
    .enumerate()
    {
        let stem = if i < 2 {
            reconstruct_stem_html(&pages).unwrap()
        } else {
            "原文".into()
        };
        let inserted = ws
            .question_insert(
                json!({"source_key":format!("test:{i}"),"stem_html":stem,"pages":pages}),
            )
            .unwrap();
        let id = inserted["id"].as_i64().unwrap();
        assert_eq!(ws.question_get(id).unwrap(), inserted);
        let raw: String = ws
            .connection()
            .unwrap()
            .query_row("SELECT payload FROM questions WHERE id=?", [id], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&raw)
                .unwrap()
                .get("stem_html")
                .is_none(),
            i < 2
        );
    }
}

#[test]
fn exact_only() {
    use serde_json::json;
    for pages in [
        json!([{"html":"甲"}]),
        json!([{"html":"甲"},{"html":" β "}]),
    ] {
        let mut q = json!({"pages":pages,"stem_html":null});
        hydrate_stem_html(&mut q);
        let mut stored: Value = serde_json::from_str(&encode(&q).unwrap()).unwrap();
        assert!(stored.get("stem_html").is_none());
        hydrate_stem_html(&mut stored);
        assert_eq!(stored, q);
    }
    for pages in [
        json!([]),
        json!([{"html":"甲"}]),
        json!([{"html":1}]),
        json!([{}]),
    ] {
        let q = json!({"pages":pages,"stem_html":" 甲 "});
        assert_eq!(
            serde_json::from_str::<Value>(&encode(&q).unwrap()).unwrap(),
            q
        );
    }
}
