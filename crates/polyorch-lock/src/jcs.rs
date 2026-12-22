//! RFC 8785 JSON Canonicalization Scheme (JCS) for the lock JSON subset.
//!
//! Object keys are sorted by UTF-16 code units, separators are compact, strings use
//! JCS escaping (no HTML escaping, lowercase `\u00xx` for remaining controls), and
//! numbers are serialized deterministically. The lock schema only contains integers,
//! but serde_json values can carry finite floats; those are serialized with the
//! ECMAScript `Number::toString` shortest-round-trip rules (`-0` -> `0`, `1.0` -> `1`,
//! `1e21` -> `1e+21`, `1e-7` -> `1e-7`). NaN/Infinity cannot occur in JSON values.

use serde_json::{Number, Value};
use std::cmp::Ordering;
use std::fmt::Write as _;

pub fn jcs(value: &Value) -> String {
    let mut out = String::new();
    write_value(value, &mut out);
    out
}

fn write_value(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(&jcs_number(number)),
        Value::String(text) => write_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| compare_utf16(a, b));
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_string(key, out);
                out.push(':');
                write_value(&map[key], out);
            }
            out.push('}');
        }
    }
}

fn compare_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{09}' => out.push_str("\\t"),
            '\u{0a}' => out.push_str("\\n"),
            '\u{0c}' => out.push_str("\\f"),
            '\u{0d}' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn jcs_number(number: &Number) -> String {
    if let Some(integer) = number.as_i64() {
        return integer.to_string();
    }
    if let Some(integer) = number.as_u64() {
        return integer.to_string();
    }
    if let Some(float) = number.as_f64() {
        return format_float(float);
    }
    number.to_string()
}

fn format_float(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let negative = value.is_sign_negative();
    let abs = value.abs();
    // Rust's `{:e}` emits the shortest round-trip mantissa and a decimal exponent.
    let exponential = format!("{abs:e}");
    let (mantissa, exponent) = match exponential.split_once('e') {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().unwrap_or(0)),
        None => (exponential.as_str(), 0),
    };
    let digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let k = digits.len() as i32;
    let n = exponent + 1;

    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        let split = n as usize;
        out.push_str(&digits[..split]);
        out.push('.');
        out.push_str(&digits[split..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(digits);
    } else {
        if k == 1 {
            out.push_str(digits);
        } else {
            out.push_str(&digits[..1]);
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        let exp = n - 1;
        if exp >= 0 {
            out.push('+');
        }
        let _ = write!(out, "{exp}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sorts_keys_and_compacts() {
        let value = json!({"b": 1, "a": [true, null], "a_b": "x/y"});
        assert_eq!(jcs(&value), r#"{"a":[true,null],"a_b":"x/y","b":1}"#);
    }

    #[test]
    fn escapes_controls_without_html_escaping() {
        let value = json!({"s": "a\"b\\c\n\u{08}<>&/\u{1f}"});
        assert_eq!(jcs(&value), "{\"s\":\"a\\\"b\\\\c\\n\\b<>&/\\u001f\"}");
    }

    #[test]
    fn deterministic_numbers() {
        assert_eq!(jcs(&json!(1)), "1");
        assert_eq!(jcs(&json!(1.0)), "1");
        assert_eq!(jcs(&json!(-0.0)), "0");
        assert_eq!(jcs(&json!(1e21)), "1e+21");
        assert_eq!(jcs(&json!(1e-7)), "1e-7");
        assert_eq!(jcs(&json!(0.000001)), "0.000001");
        assert_eq!(jcs(&json!(123.45)), "123.45");
    }
}
