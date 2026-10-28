use math_bank_core::{
    compat_json::{PythonJsonStyle, digest, serialize},
    strict_json::{RECURSION_BUDGET, StrictJsonError, parse},
};
use serde_json::Value;

fn read(source: &str) -> Value {
    parse(source.as_bytes(), source.len()).unwrap()
}

#[test]
fn preserves_decoded_keys_unknown_fields_order_and_numeric_values() {
    let source = r#"{"z":null,"题":"α² √π 𝑥","array":[],"nested":{"future":true},"one":1.0,"zero":-0.0,"large":1844674407370955161618446744073709551616,"exponent":1.234567890123456789e+400}"#;
    let value = read(source);
    assert_eq!(value["题"], "α² √π 𝑥");
    assert!(value["z"].is_null());
    assert_eq!(value["array"].as_array().unwrap().len(), 0);
    assert!(value.get("missing").is_none());
    assert_eq!(value["nested"]["future"], true);
    assert_eq!(value["one"].as_number().unwrap().to_string(), "1.0");
    assert_eq!(value["zero"].as_number().unwrap().to_string(), "-0.0");
    assert_eq!(
        value["large"].as_number().unwrap().to_string(),
        "1844674407370955161618446744073709551616"
    );
    assert_eq!(
        value["exponent"].as_number().unwrap().to_string(),
        "1.234567890123456789e+400"
    );
    assert_eq!(
        value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        [
            "z", "题", "array", "nested", "one", "zero", "large", "exponent"
        ]
    );
    assert!(read("null").is_null());
    assert_eq!(read("[true,false,\"中文\"]")[2], "中文");
}

#[test]
fn rejects_duplicate_keys_after_escape_decoding_at_every_level() {
    for source in [
        r#"{"x":1,"x":2}"#,
        r#"{"x":1,"\u0078":2}"#,
        r#"{"题":null,"\u9898":[]}"#,
        r#"{"future":[{"a":1,"a":2}]}"#,
        r#"{"$serde_json::private::Number":"1","\u0024serde_json::private::Number":"2"}"#,
        r#"{"$serde_json::private::RawValue":"null","$serde_json::private::RawValue":true}"#,
    ] {
        assert!(
            matches!(
                parse(source.as_bytes(), source.len()),
                Err(StrictJsonError::DuplicateKey { .. })
            ),
            "{source}"
        );
    }
    let distinct = read(r#"{"é":1,"é":2,"x":3,"X":4}"#);
    assert_eq!(distinct.as_object().unwrap().len(), 4);
}

#[test]
fn rejects_non_json_numbers_invalid_utf8_trailing_and_malformed_text() {
    for source in [
        "NaN",
        "Infinity",
        "-Infinity",
        "[NaN]",
        "{\"x\":Infinity}",
        "0 1",
        "{} []",
        "true false",
        "null trailing",
        "01",
        "1.",
        "1e",
        "+1",
        "[1,]",
        "{\"x\":1,}",
        "",
        " ",
        "\u{feff}{}",
        r#""\ud800""#,
        r#"{"\ud800":1}"#,
        r#"{"x":"\udc00"}"#,
    ] {
        assert!(
            parse(source.as_bytes(), source.len()).is_err(),
            "{source:?}"
        );
    }
    assert!(matches!(
        parse(&[b'"', 0xff, b'"'], 3),
        Err(StrictJsonError::InvalidUtf8(_))
    ));
    assert!(matches!(
        parse(b"null\xff", 5),
        Err(StrictJsonError::InvalidUtf8(_))
    ));
    assert_eq!(read(" \n\t {\"x\":1} \r\n")["x"], 1);
}

#[test]
fn enforces_byte_limit_before_validation_and_default_serde_container_depth() {
    assert!(matches!(
        parse(b"null", 3),
        Err(StrictJsonError::InputTooLarge {
            actual: 4,
            maximum: 3
        })
    ));
    assert!(matches!(
        parse(&[0xff], 0),
        Err(StrictJsonError::InputTooLarge { .. })
    ));
    assert!(parse(b"null", 4).is_ok());
    let chinese = "\"题\"";
    assert!(parse(chinese.as_bytes(), chinese.len() - 1).is_err());
    for nesting in [RECURSION_BUDGET - 1, RECURSION_BUDGET, RECURSION_BUDGET + 1] {
        for object in [false, true] {
            let (open, close) = if object { ("{\"x\":", "}") } else { ("[", "]") };
            let source = format!("{}0{}", open.repeat(nesting), close.repeat(nesting));
            let result = parse(source.as_bytes(), source.len());
            assert_eq!(
                result.is_ok(),
                serde_json::from_str::<Value>(&source).is_ok(),
                "nesting {nesting}, object {object}"
            );
            if nesting >= RECURSION_BUDGET {
                assert!(matches!(
                    result,
                    Err(StrictJsonError::DepthLimit {
                        budget: RECURSION_BUDGET
                    })
                ));
            }
        }
    }
}

#[test]
fn real_private_sentinel_objects_never_become_numbers_or_raw_values() {
    for source in [
        r#"{"$serde_json::private::Number":"42"}"#,
        r#"{"$serde_json::private::Number":42,"unknown":null}"#,
        r#"{"$serde_json::private::Number":{"nested":[]},"other":true}"#,
        r#"{"$serde_json::private::RawValue":"[1,2]"}"#,
        r#"[{"$serde_json::private::Number":"-0.0"},1.0,-0.0,18446744073709551616]"#,
    ] {
        let value = read(source);
        let object = if value.is_array() { &value[0] } else { &value };
        assert!(object.is_object(), "{source}");
        let encoded = serde_json::to_string(&value).unwrap();
        assert_eq!(parse(encoded.as_bytes(), encoded.len()).unwrap(), value);
    }
    assert_eq!(
        read(r#"{"$serde_json::private::Number":"42"}"#)["$serde_json::private::Number"],
        "42"
    );
}

#[test]
fn strict_reading_keeps_all_captured_python_hash_vectors_identical() {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/python-json-hashes.json")).unwrap();
    for vector in fixture["vectors"].as_array().unwrap() {
        let source = vector["input_json"].as_str().unwrap();
        let value = read(source);
        let style = match vector["algorithm"].as_str().unwrap() {
            "course_canonical" => PythonJsonStyle::CourseCompact,
            "content_digest" => PythonJsonStyle::ContentSpaced,
            other => panic!("unregistered legacy algorithm {other}"),
        };
        assert_eq!(
            serialize(&value, style).unwrap().as_bytes(),
            vector["expected_utf8"].as_str().unwrap().as_bytes(),
            "{}",
            vector["id"]
        );
        assert_eq!(
            digest(&value, style).unwrap(),
            vector["sha256"].as_str().unwrap(),
            "{}",
            vector["id"]
        );
    }
    for vector in fixture["field_vectors"].as_array().unwrap() {
        let question = read(vector["question_json"].as_str().unwrap());
        for field in vector["fields"].as_array().unwrap() {
            let value = question
                .get(field["field"].as_str().unwrap())
                .unwrap_or(&Value::Null);
            assert_eq!(
                digest(value, PythonJsonStyle::CourseCompact).unwrap(),
                field["sha256"].as_str().unwrap()
            );
        }
    }
}
