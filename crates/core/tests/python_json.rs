use math_bank_core::compat_json::{PythonJsonStyle, digest, serialize};
use serde_json::Value;

#[test]
fn matches_captured_python_bytes_and_hashes() {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/python-json-hashes.json")).unwrap();
    let cases = fixture["serialization_cases"].as_array().unwrap();
    assert!(cases.len() >= 10);
    for case in cases {
        for (style, expected, hash) in [
            (PythonJsonStyle::CourseCompact, "compact", "compact_sha256"),
            (PythonJsonStyle::ContentSpaced, "spaced", "spaced_sha256"),
        ] {
            assert_eq!(
                serialize(&case["value"], style).unwrap(),
                case[expected].as_str().unwrap(),
                "{} {expected}",
                case["name"]
            );
            assert_eq!(
                digest(&case["value"], style).unwrap(),
                case[hash].as_str().unwrap(),
                "{} {hash}",
                case["name"]
            );
        }
    }
    for vector in fixture["vectors"].as_array().unwrap() {
        let style = match vector["algorithm"].as_str().unwrap() {
            "course_canonical" => PythonJsonStyle::CourseCompact,
            "content_digest" => PythonJsonStyle::ContentSpaced,
            algorithm => panic!("unregistered algorithm {algorithm}"),
        };
        let value: Value = serde_json::from_str(vector["input_json"].as_str().unwrap()).unwrap();
        let bytes = serialize(&value, style).unwrap();
        assert_eq!(
            hex::encode(bytes.as_bytes()),
            vector["expected_hex"].as_str().unwrap(),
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
        let question: Value =
            serde_json::from_str(vector["question_json"].as_str().unwrap()).unwrap();
        for field in vector["fields"].as_array().unwrap() {
            let name = field["field"].as_str().unwrap();
            let value = question.get(name).unwrap_or(&Value::Null);
            assert_eq!(
                digest(value, PythonJsonStyle::CourseCompact).unwrap(),
                field["sha256"].as_str().unwrap(),
                "{} {name}",
                vector["id"]
            );
        }
    }
}
