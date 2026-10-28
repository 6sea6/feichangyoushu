use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::{Map, Number, Value, value::RawValue};
use std::{collections::HashSet, fmt};

pub const RECURSION_BUDGET: usize = 128;

#[derive(Debug, thiserror::Error)]
pub enum StrictJsonError {
    #[error("JSON输入为{actual}字节，超过{maximum}字节限制")]
    InputTooLarge { actual: usize, maximum: usize },
    #[error("JSON输入不是有效UTF-8：{0}")]
    InvalidUtf8(#[from] std::str::Utf8Error),
    #[error("JSON格式无效：{0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("JSON对象包含重复字段：{key}")]
    DuplicateKey { key: String },
    #[error("JSON容器嵌套达到{budget}层限制")]
    DepthLimit { budget: usize },
}

pub fn parse(bytes: &[u8], maximum_bytes: usize) -> Result<Value, StrictJsonError> {
    if bytes.len() > maximum_bytes {
        return Err(StrictJsonError::InputTooLarge {
            actual: bytes.len(),
            maximum: maximum_bytes,
        });
    }
    let source = std::str::from_utf8(bytes)?;
    let raw: &RawValue = serde_json::from_str(source)?;
    parse_value(raw, RECURSION_BUDGET)
}

fn parse_value(raw: &RawValue, remaining: usize) -> Result<Value, StrictJsonError> {
    let source = raw.get();
    match source.as_bytes()[0] {
        b'{' => {
            let remaining = container_budget(remaining)?;
            let entries: ObjectEntries<'_> = serde_json::from_str(source)?;
            let mut seen = HashSet::with_capacity(entries.0.len());
            let mut values = Map::new();
            for (key, child) in entries.0 {
                if !seen.insert(key.clone()) {
                    return Err(StrictJsonError::DuplicateKey { key });
                }
                values.insert(key, parse_value(child, remaining)?);
            }
            Ok(Value::Object(values))
        }
        b'[' => {
            let remaining = container_budget(remaining)?;
            let children: Vec<&RawValue> = serde_json::from_str(source)?;
            children
                .into_iter()
                .map(|child| parse_value(child, remaining))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        }
        b'"' => Ok(Value::String(serde_json::from_str(source)?)),
        b't' | b'f' => Ok(Value::Bool(serde_json::from_str(source)?)),
        b'n' => {
            serde_json::from_str::<()>(source)?;
            Ok(Value::Null)
        }
        _ => Ok(Value::Number(serde_json::from_str::<Number>(source)?)),
    }
}

fn container_budget(remaining: usize) -> Result<usize, StrictJsonError> {
    if remaining <= 1 {
        Err(StrictJsonError::DepthLimit {
            budget: RECURSION_BUDGET,
        })
    } else {
        Ok(remaining - 1)
    }
}

struct ObjectEntries<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for ObjectEntries<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;

        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = ObjectEntries<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object whose original key entries are preserved")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(key) = access.next_key::<String>()? {
                    entries.push((key, access.next_value::<&RawValue>()?));
                }
                Ok(ObjectEntries(entries))
            }
        }

        deserializer.deserialize_map(ObjectVisitor)
    }
}
