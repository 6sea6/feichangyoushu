use math_bank_core::content_exchange::{
    ContentExchange, MAX_BYTES, digest, template_records, validate_answer_html,
};
use math_bank_core::{CoreError, QuestionFilter, Workspace, WorkspaceConfig, strict_json};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

fn fixture() -> Value {
    let bytes = include_bytes!("fixtures/python-content-exchange.json");
    {
        let mut vectors:Value=strict_json::parse(bytes, bytes.len()).unwrap();
        // Historical Python vectors retain raw hash inputs. Only the explicitly
        // retired field is removed from current templates and result records.
        vectors["record"].as_object_mut().unwrap().remove("title");
        for entry in vectors["template"]["questions"].as_array_mut().unwrap(){entry.as_object_mut().unwrap().remove("title");}
        for case in vectors["cases"].as_array_mut().unwrap(){
            for entry in case["document"]["questions"].as_array_mut().unwrap(){entry.as_object_mut().unwrap().remove("title");}
            if let Some(after)=case["after"].as_object_mut(){after.remove("title");}
            if let Some(entries)=case["preview"]["questions"].as_array_mut(){for entry in entries{
                entry.as_object_mut().unwrap().remove("title");
                for field in ["before","after"]{entry[field].as_object_mut().unwrap().remove("title");}
                entry["changed_fields"].as_array_mut().unwrap().retain(|field|field!="title");
            }}
        }
        vectors
    }
}

fn workspace() -> (tempfile::TempDir, Workspace) {
    let directory = tempfile::tempdir().unwrap();
    let workspace =
        Workspace::open(WorkspaceConfig::new(directory.path().join("独立填写验收")).unwrap())
            .unwrap();
    (directory, workspace)
}

fn seed(workspace: &Workspace, mut record: Value) {
    let identity = record
        .as_object_mut()
        .unwrap()
        .remove("id")
        .unwrap()
        .as_i64()
        .unwrap();
    let connection = Connection::open(workspace.config().database_path()).unwrap();
    connection
        .execute(
            "INSERT INTO questions(id,source_key,payload) VALUES (?,?,?)",
            params![
                identity,
                record["source_key"].as_str().unwrap(),
                serde_json::to_string(&record).unwrap()
            ],
        )
        .unwrap();
    workspace.rebuild_projections().unwrap();
}

fn preview(
    exchange: &ContentExchange,
    workspace: &Workspace,
    document: &Value,
) -> Result<Value, CoreError> {
    exchange.preview(workspace, &serde_json::to_vec(document).unwrap())
}

fn document(records: &[Value], patch: Value) -> Value {
    json!({"format":"math-bank-content","version":1,"questions":records.iter().map(|record| {
        let mut entry = patch.as_object().unwrap().clone();
        for (target, source) in [("id","id"),("expected_revision","revision"),("source_key","source_key")] {
            entry.insert(target.into(), record[source].clone());
        }
        Value::Object(entry)
    }).collect::<Vec<_>>()})
}

fn confirmation(visible: &Value, ids: &[i64], answers: &[i64]) -> Value {
    json!({"preview_id":visible["preview_id"],"reviewed_ids":ids,"answer_reviewed_ids":answers})
}

#[test]
fn legacy_question_without_revision_can_be_edited_and_filled_from_its_template() {
    let (_directory, workspace) = workspace();
    let exchange = ContentExchange::new();
    for id in [1, 2] {
        seed(&workspace, json!({"id":id,"source_key":format!("legacy:{id}"),"stem_html":"<p>题干</p>"}));
    }
    let detail = workspace.question_get(1).unwrap();
    let revision = detail["revision"].as_i64().unwrap();
    assert_eq!(revision, 1);
    let edited = workspace.question_update(1, revision, json!({"notes":"编辑笔记"}).as_object().unwrap().clone()).unwrap();
    assert_eq!(edited["revision"], 2);
    assert!(matches!(workspace.question_update(1, revision, Default::default()), Err(CoreError::RevisionConflict { .. })));

    let mut template = exchange.template(&workspace, &[2]).unwrap();
    assert_eq!(template["questions"][0]["expected_revision"], 1);
    template["questions"][0]["notes"] = "填写笔记".into();
    let visible = preview(&exchange, &workspace, &template).unwrap();
    exchange.apply(&workspace, &confirmation(&visible, &[2], &[])).unwrap();
    let filled = workspace.question_get(2).unwrap();
    assert_eq!(filled["revision"], 2);
    assert_eq!(filled["notes"], "填写笔记");
}

#[test]
fn fixed_python_digest_and_template_vectors_preserve_numbers_and_defaults() {
    let vectors = fixture();
    for vector in vectors["digests"].as_array().unwrap() {
        assert_eq!(digest(&vector["value"]).unwrap(), vector["digest"]);
    }
    assert_eq!(
        template_records(&[vectors["record"].clone()]).unwrap(),
        vectors["template"]
    );
    let (_directory, workspace) = workspace();
    seed(&workspace, vectors["record"].clone());
    let exchange = ContentExchange::new();
    assert_eq!(
        exchange.template(&workspace, &[7]).unwrap(),
        vectors["template"]
    );
    assert_eq!(
        exchange.template(&workspace, &[]).unwrap(),
        vectors["template"]
    );
    for ids in [vec![7, 7], vec![0], vec![8]] {
        assert!(matches!(
            exchange.template(&workspace, &ids),
            Err(CoreError::ContentValidation { .. })
        ));
    }
}

#[test]
fn fixed_python_preview_and_apply_vectors_keep_readonly_and_unknown_data() {
    let vectors = fixture();
    for case in vectors["cases"].as_array().unwrap() {
        let (_directory, workspace) = workspace();
        let original = vectors["record"].clone();
        seed(&workspace, original.clone());
        let before_revision = workspace.workspace_revision().unwrap();
        let exchange = ContentExchange::new();
        let visible = preview(&exchange, &workspace, &case["document"]).unwrap();
        let mut comparable = visible.clone();
        comparable.as_object_mut().unwrap().remove("preview_id");
        assert_eq!(comparable, case["preview"], "preview {}", case["name"]);
        assert_eq!(
            workspace.question_get(7).unwrap(),
            original,
            "preview must not write"
        );
        assert_eq!(workspace.workspace_revision().unwrap(), before_revision);
        let answers = if case["name"] == "changed_answer_confirmed" {
            vec![7]
        } else {
            vec![]
        };
        let confirmation = confirmation(&visible, &[7], &answers);
        assert_eq!(
            exchange.apply(&workspace, &confirmation).unwrap(),
            case["result"]
        );
        let mut actual = workspace.question_get(7).unwrap();
        let mut expected = case["after"].clone();
        assert!(
            actual["updated_at"]
                .as_str()
                .is_some_and(|value| value.contains('T'))
        );
        actual.as_object_mut().unwrap().remove("updated_at");
        expected.as_object_mut().unwrap().remove("updated_at");
        assert_eq!(actual, expected, "apply {}", case["name"]);
        for field in ["id", "source_key", "stem_html", "pages", "future"] {
            assert_eq!(actual[field], original[field]);
        }
        assert_eq!(workspace.workspace_revision().unwrap(), before_revision + 1);
        assert!(matches!(
            exchange.apply(&workspace, &confirmation),
            Err(CoreError::ContentConflict { .. })
        ));
    }
}

#[test]
fn fixed_python_validation_rejects_readonly_review_fields_and_unsafe_html_without_writes() {
    let vectors = fixture();
    let (_directory, workspace) = workspace();
    seed(&workspace, vectors["record"].clone());
    let exchange = ContentExchange::new();
    let revision = workspace.workspace_revision().unwrap();
    for case in vectors["invalid"].as_array().unwrap() {
        let Err(CoreError::ContentValidation { errors, .. }) =
            preview(&exchange, &workspace, &case["document"])
        else {
            panic!("expected validation error for {}", case["name"])
        };
        if case["name"]=="empty_title" {
            assert!(errors.iter().any(|error|error["field"]=="title"));
            continue; // Retired fields now fail as unknown, regardless of their value.
        }
        let fields: Vec<_> = errors
            .iter()
            .map(|error| (&error["index"], &error["id"], &error["field"]))
            .collect();
        let expected: Vec<_> = case["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| (&error["index"], &error["id"], &error["field"]))
            .collect();
        assert_eq!(fields, expected, "{}", case["name"]);
    }
    assert_eq!(workspace.question_get(7).unwrap(), vectors["record"]);
    assert_eq!(workspace.workspace_revision().unwrap(), revision);
}

#[test]
fn strict_upload_boundaries_and_per_question_types_never_create_records() {
    let (_directory, workspace) = workspace();
    let record = fixture()["record"].clone();
    seed(&workspace, record.clone());
    let exchange = ContentExchange::new();
    for raw in [
        b"{\"format\":1,\"format\":2}".as_slice(),
        b"\xff",
        b"NaN",
        b"{\"format\":\"math-bank-content\",\"version\":true,\"questions\":[]}",
        b"{\"format\":\"math-bank-content\",\"version\":1.0,\"questions\":[]}",
    ] {
        assert!(matches!(
            exchange.preview(&workspace, raw),
            Err(CoreError::ContentValidation { .. })
        ));
    }
    assert!(matches!(
        exchange.preview(&workspace, &vec![b' '; MAX_BYTES + 1]),
        Err(CoreError::ContentValidation { .. })
    ));
    let valid = document(&[record.clone()], json!({"notes":"补充"}));
    let mut invalid_documents = Vec::new();
    for bad in [
        Value::Bool(true),
        json!(7.0),
        json!(0),
        json!(8),
        Value::Null,
    ] {
        let mut value = valid.clone();
        value["questions"][0]["id"] = bad;
        invalid_documents.push(value);
    }
    for bad in [Value::Bool(true), json!(9.0), json!(0), json!(10)] {
        let mut value = valid.clone();
        value["questions"][0]["expected_revision"] = bad;
        invalid_documents.push(value);
    }
    let mut duplicate = valid.clone();
    let duplicate_entry = duplicate["questions"][0].clone();
    duplicate["questions"]
        .as_array_mut()
        .unwrap()
        .push(duplicate_entry);
    invalid_documents.push(duplicate);
    let mut no_patch = valid.clone();
    no_patch["questions"][0]
        .as_object_mut()
        .unwrap()
        .remove("notes");
    invalid_documents.push(no_patch);
    let mut wrong_source = valid.clone();
    wrong_source["questions"][0]["source_key"] = "other".into();
    invalid_documents.push(wrong_source);
    let mut no_questions = valid.clone();
    no_questions["questions"] = json!([]);
    invalid_documents.push(no_questions);
    for value in invalid_documents {
        assert!(
            matches!(
                preview(&exchange, &workspace, &value),
                Err(CoreError::ContentValidation { .. })
            ),
            "{value}"
        );
    }
    let mut bom = vec![0xef, 0xbb, 0xbf];
    bom.extend(serde_json::to_vec(&valid).unwrap());
    assert!(exchange.preview(&workspace, &bom).is_ok());
    assert_eq!(workspace.question_get(7).unwrap(), record);
}

#[test]
fn confirmation_requires_every_question_and_never_implicitly_verifies_answers() {
    let (_directory, workspace) = workspace();
    let mut record = fixture()["record"].clone();
    record["answer_html"] = "".into();
    record["answer_reviewed"] = false.into();
    seed(&workspace, record.clone());
    let exchange = ContentExchange::new();
    let visible = preview(
        &exchange,
        &workspace,
        &document(&[record.clone()], json!({"notes":"待核对"})),
    )
    .unwrap();
    for body in [
        confirmation(&visible, &[], &[]),
        confirmation(&visible, &[7, 7], &[]),
        confirmation(&visible, &[7], &[8]),
        confirmation(&visible, &[7], &[7]),
        json!({"preview_id":visible["preview_id"],"reviewed_ids":[true],"answer_reviewed_ids":[]}),
    ] {
        assert!(matches!(
            exchange.apply(&workspace, &body),
            Err(CoreError::ContentValidation { .. })
        ));
        assert_eq!(workspace.question_get(7).unwrap(), record);
    }
    exchange
        .apply(&workspace, &confirmation(&visible, &[7], &[]))
        .unwrap();
    let saved = workspace.question_get(7).unwrap();
    assert_eq!(saved["reviewed"], true);
    assert_eq!(saved["answer_reviewed"], false);
    assert_eq!(saved["notes"], "待核对");
}

#[test]
fn baseline_detects_same_revision_unknown_field_changes_and_rolls_back_whole_batch() {
    let (_directory, workspace) = workspace();
    let first = fixture()["record"].clone();
    let mut second = first.clone();
    second["id"] = 12.into();
    second["source_key"] = "legacy:第二题".into();
    seed(&workspace, first.clone());
    seed(&workspace, second.clone());
    let exchange = ContentExchange::new();
    let visible = preview(
        &exchange,
        &workspace,
        &document(
            &[first.clone(), second.clone()],
            json!({"notes":"冲突时不保存","knowledge":["新知识"]}),
        ),
    )
    .unwrap();
    let connection = Connection::open(workspace.config().database_path()).unwrap();
    let mut changed = second;
    changed["future"]["new"] = true.into();
    changed.as_object_mut().unwrap().remove("id");
    connection
        .execute(
            "UPDATE questions SET payload=? WHERE id=12",
            [serde_json::to_string(&changed).unwrap()],
        )
        .unwrap();
    let revision = workspace.workspace_revision().unwrap();
    assert!(matches!(
        exchange.apply(&workspace, &confirmation(&visible, &[7, 12], &[])),
        Err(CoreError::ContentConflict { .. })
    ));
    assert_eq!(workspace.question_get(7).unwrap(), first);
    assert_eq!(workspace.question_get(12).unwrap()["future"]["new"], true);
    assert_eq!(workspace.workspace_revision().unwrap(), revision);
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter {
                knowledge: "新知识".into(),
                ..Default::default()
            })
            .unwrap()
            .total,
        0
    );
}

#[test]
fn projection_failure_rolls_back_all_payloads_and_success_updates_filters_atomically() {
    let (_directory, workspace) = workspace();
    let first = fixture()["record"].clone();
    let mut second = first.clone();
    second["id"] = 12.into();
    second["source_key"] = "legacy:第二题".into();
    seed(&workspace, first.clone());
    seed(&workspace, second.clone());
    let exchange = ContentExchange::new();
    let visible = preview(
        &exchange,
        &workspace,
        &document(
            &[first.clone(), second.clone()],
            json!({"notes":"同步索引","knowledge":["新知识"],"difficulty":5}),
        ),
    )
    .unwrap();
    let connection = Connection::open(workspace.config().database_path()).unwrap();
    connection.execute_batch("CREATE TRIGGER reject_second BEFORE INSERT ON question_knowledge WHEN NEW.question_id=12 AND NEW.value='新知识' BEGIN SELECT RAISE(ABORT,'injected projection failure'); END;").unwrap();
    let revision = workspace.workspace_revision().unwrap();
    let body = confirmation(&visible, &[7, 12], &[]);
    assert!(matches!(
        exchange.apply(&workspace, &body),
        Err(CoreError::Sqlite(_))
    ));
    assert_eq!(workspace.question_get(7).unwrap(), first);
    assert_eq!(workspace.question_get(12).unwrap(), second);
    assert_eq!(workspace.workspace_revision().unwrap(), revision);
    assert_eq!(
        workspace
            .questions_list(&QuestionFilter {
                knowledge: "新知识".into(),
                ..Default::default()
            })
            .unwrap()
            .total,
        0
    );
    connection
        .execute_batch("DROP TRIGGER reject_second")
        .unwrap();
    exchange.apply(&workspace, &body).unwrap();
    let filtered = workspace
        .questions_list(&QuestionFilter {
            knowledge: "新知识".into(),
            difficulty: Some(5),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(filtered.total, 2);
    assert!(
        filtered
            .items
            .iter()
            .all(|record| record["notes"] == "同步索引" && record["revision"] == 10)
    );
    assert_eq!(workspace.workspace_revision().unwrap(), revision + 1);
}

#[test]
fn arbitrary_revision_integer_increments_without_rounding() {
    let (_directory, workspace) = workspace();
    let mut record = fixture()["record"].clone();
    record["revision"] = strict_json::parse(
        b"999999999999999999999999999999999999999999999999999999999999999999999999",
        100,
    )
    .unwrap();
    seed(&workspace, record.clone());
    let exchange = ContentExchange::new();
    let visible = preview(
        &exchange,
        &workspace,
        &document(&[record], json!({"notes":"大版本号"})),
    )
    .unwrap();
    exchange
        .apply(&workspace, &confirmation(&visible, &[7], &[]))
        .unwrap();
    assert_eq!(
        workspace.question_get(7).unwrap()["revision"].to_string(),
        format!("1{}", "0".repeat(72))
    );
}

#[test]
fn preview_is_workspace_bound_cancellable_and_cleared_on_restore() {
    let (_directory, workspace) = workspace();
    let (_other_directory, other_workspace) = self::workspace();
    let record = fixture()["record"].clone();
    seed(&workspace, record.clone());
    seed(&other_workspace, record.clone());
    let exchange = ContentExchange::new();
    let raw = document(&[record], json!({"notes":"只在原工作区确认"}));
    let visible = preview(&exchange, &workspace, &raw).unwrap();
    let body = confirmation(&visible, &[7], &[]);
    assert!(matches!(
        exchange.apply(&other_workspace, &body),
        Err(CoreError::ContentConflict { .. })
    ));
    exchange
        .cancel(visible["preview_id"].as_str().unwrap())
        .unwrap();
    assert!(matches!(
        exchange.apply(&workspace, &body),
        Err(CoreError::ContentConflict { .. })
    ));
    let visible = preview(&exchange, &workspace, &raw).unwrap();
    exchange.clear().unwrap();
    assert!(matches!(
        exchange.apply(&workspace, &confirmation(&visible, &[7], &[])),
        Err(CoreError::ContentConflict { .. })
    ));
}

#[test]
fn safe_mathml_is_supported_and_unimplemented_formula_conversion_fails_without_writes() {
    let (_directory, workspace) = workspace();
    let record = fixture()["record"].clone();
    seed(&workspace, record.clone());
    let exchange = ContentExchange::new();
    let math = "<p><math><mfrac><mi>x</mi><mn>2</mn></mfrac></math></p>";
    assert!(
        preview(
            &exchange,
            &workspace,
            &document(&[record.clone()], json!({"answer_html":math}))
        )
        .is_ok()
    );
    for answer in ["<p>$x^2$</p>", "<img src=\"data:image/png;base64,AAAA\">"] {
        assert!(matches!(
            preview(
                &exchange,
                &workspace,
                &document(&[record.clone()], json!({"answer_html":answer}))
            ),
            Err(CoreError::ContentValidation { .. })
        ));
    }
    for answer in [
        "<!DOCTYPE html><p>答案</p>",
        "<?xml version=\"1.0\"?><p>答案</p>",
        "<p style=\"color:red\">答案</p>",
        "<svg><use href=\"https://example.invalid\"></use></svg>",
    ] {
        assert!(validate_answer_html(answer, &workspace.config().assets_path()).is_err());
    }
    assert_eq!(workspace.question_get(7).unwrap(), record);
}

#[test]
fn python_readonly_number_equality_accepts_without_rewriting_original_pages() {
    let (_directory, workspace) = workspace();
    let record = fixture()["record"].clone();
    seed(&workspace, record.clone());
    let exchange = ContentExchange::new();
    let mut raw = document(&[record.clone()], json!({"notes":"只补充笔记"}));
    raw["questions"][0]["pages"] = record["pages"].clone();
    raw["questions"][0]["pages"][0]["width"] = 1.into();
    let visible = preview(&exchange, &workspace, &raw).unwrap();
    exchange
        .apply(&workspace, &confirmation(&visible, &[7], &[]))
        .unwrap();
    assert_eq!(workspace.question_get(7).unwrap()["pages"], record["pages"]);
    assert_eq!(
        workspace.question_get(7).unwrap()["pages"][0]["width"].to_string(),
        "1.0"
    );
}

#[test]
fn imported_answer_images_require_existing_unchanged_managed_bytes() {
    use sha2::{Digest, Sha256};
    let (_directory, workspace) = workspace();
    let record = fixture()["record"].clone();
    seed(&workspace, record.clone());
    let bytes = hex::decode("89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c4890000000b49444154789c636000020000050001a5f645400000000049454e44ae426082").unwrap();
    let name = format!("{}.png", hex::encode(Sha256::digest(&bytes)));
    let path = workspace.config().assets_path().join(&name);
    std::fs::write(&path, &bytes).unwrap();
    let exchange = ContentExchange::new();
    let raw = document(
        &[record.clone()],
        json!({"answer_html":format!("<p>答案图</p><img src=\"/assets/{name}\">")}),
    );
    let visible = preview(&exchange, &workspace, &raw).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::write(&path, b"changed").unwrap();
    assert!(
        exchange
            .apply(&workspace, &confirmation(&visible, &[7], &[]))
            .is_err()
    );
    assert_eq!(workspace.question_get(7).unwrap(), record);
    assert_eq!(std::fs::read(&path).unwrap(), b"changed");
    std::fs::write(&path, &bytes).unwrap();
    exchange
        .apply(&workspace, &confirmation(&visible, &[7], &[]))
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(workspace.question_get(7).unwrap()["answer_reviewed"], false);
}

#[test]
fn strict_readonly_svg_validation_accepts_local_paint_and_rejects_external_or_escaped_urls() {
    let directory=tempfile::tempdir().unwrap();
    let local=r##"<svg><defs><marker id="arrow"><path fill="red" d="M0 0"></path></marker></defs><path fill="url(#arrow)" stroke="URL(#arrow)" d="M0 0"></path></svg>"##;
    assert!(validate_answer_html(local,directory.path()).is_ok());
    for paint in ["url(https://example.invalid/x)","url(//example.invalid/x)",r"u\72l(https://example.invalid/x)",r"url(\23arrow)","url(#arrow) red","url(#arrow);url(https://example.invalid/x)","url(/*a*/#arrow)"] {
        let markup=format!(r#"<svg><path fill="{paint}" d="M0 0"></path></svg>"#);
        assert!(validate_answer_html(&markup,directory.path()).is_err(),"{paint}");
    }
    assert!(validate_answer_html(r#"<p title="url(#arrow)">text</p>"#,directory.path()).is_err());
    assert!(validate_answer_html(r#"<svg><path fill="rgb(20,30,40)" stroke="burlywood" d="M0 0"></path></svg>"#,directory.path()).is_ok());
}
