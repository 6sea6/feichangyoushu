use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug)]
pub enum PythonJsonStyle {
    CourseCompact,
    ContentSpaced,
}

pub fn serialize(value: &Value, style: PythonJsonStyle) -> Result<String, String> {
    let mut output = String::new();
    write_value(value, style, &mut output)?;
    Ok(output)
}

pub fn digest(value: &Value, style: PythonJsonStyle) -> Result<String, String> {
    Ok(hex::encode(Sha256::digest(
        serialize(value, style)?.as_bytes(),
    )))
}

fn write_value(value: &Value, style: PythonJsonStyle, output: &mut String) -> Result<(), String> {
    let (comma, colon) = match style {
        PythonJsonStyle::CourseCompact => (",", ":"),
        PythonJsonStyle::ContentSpaced => (", ", ": "),
    };
    match value {
        Value::Null => output.push_str("null"),
        Value::Bool(boolean) => output.push_str(if *boolean { "true" } else { "false" }),
        Value::String(string) => {
            output.push_str(&serde_json::to_string(string).map_err(|error| error.to_string())?)
        }
        Value::Number(number) => {
            let raw = number.to_string();
            if !raw.contains(['.', 'e', 'E']) {
                output.push_str(if raw == "-0" { "0" } else { &raw });
            } else {
                output.push_str(&python_float(number.as_f64().ok_or("invalid float")?)?);
            }
        }
        Value::Array(values) => {
            output.push('[');
            for (index, child) in values.iter().enumerate() {
                if index > 0 {
                    output.push_str(comma);
                }
                write_value(child, style, output)?;
            }
            output.push(']');
        }
        Value::Object(values) => {
            output.push('{');
            let mut keys: Vec<_> = values.keys().collect();
            keys.sort();
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    output.push_str(comma);
                }
                output.push_str(&serde_json::to_string(key).map_err(|error| error.to_string())?);
                output.push_str(colon);
                write_value(&values[*key], style, output)?;
            }
            output.push('}');
        }
    }
    Ok(())
}

fn python_float(number: f64) -> Result<String, String> {
    if !number.is_finite() {
        return Err("non-finite numbers cannot enter compatibility hashes".into());
    }
    if number == 0.0 {
        return Ok(if number.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .into());
    }
    let mut buffer = ryu::Buffer::new();
    let shortest = buffer.format_finite(number.abs());
    let (mantissa, exponent) = if let Some((mantissa, exponent)) = shortest.split_once('e') {
        (
            mantissa,
            exponent.parse::<i32>().map_err(|error| error.to_string())?,
        )
    } else {
        (shortest, 0)
    };
    let decimal = mantissa.find('.').unwrap_or(mantissa.len()) as i32;
    let raw_digits = mantissa.replace('.', "");
    let leading = raw_digits.len() - raw_digits.trim_start_matches('0').len();
    let digits = raw_digits.trim_start_matches('0').trim_end_matches('0');
    let scientific_exponent = decimal + exponent - leading as i32 - 1;
    let sign = if number.is_sign_negative() { "-" } else { "" };
    if !(-4..16).contains(&scientific_exponent) {
        let fraction = if digits.len() > 1 {
            format!(".{}", &digits[1..])
        } else {
            String::new()
        };
        return Ok(format!(
            "{sign}{}{fraction}e{scientific_exponent:+03}",
            &digits[..1]
        ));
    }
    let position = scientific_exponent + 1;
    let body = if position <= 0 {
        format!("0.{}{digits}", "0".repeat((-position) as usize))
    } else if position as usize >= digits.len() {
        format!("{digits}{}.0", "0".repeat(position as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..position as usize],
            &digits[position as usize..]
        )
    };
    Ok(format!("{sign}{body}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_float_thresholds_and_negative_zero() {
        for (number, expected) in [
            (-0.0, "-0.0"),
            (0.0, "0.0"),
            (1.0, "1.0"),
            (34.25, "34.25"),
            (1e-4, "0.0001"),
            (1e-5, "1e-05"),
            (1e-7, "1e-07"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (1.234e20, "1.234e+20"),
        ] {
            assert_eq!(python_float(number).unwrap(), expected);
        }
    }

    #[test]
    fn styles_sort_keys_without_ascii_escaping_or_missing_field_invention() {
        let value = serde_json::json!({"题": ["√π", null, [], -0.0], "a": 1});
        assert_eq!(
            serialize(&value, PythonJsonStyle::CourseCompact).unwrap(),
            "{\"a\":1,\"题\":[\"√π\",null,[],-0.0]}"
        );
        assert_eq!(
            serialize(&value, PythonJsonStyle::ContentSpaced).unwrap(),
            "{\"a\": 1, \"题\": [\"√π\", null, [], -0.0]}"
        );
    }
}
