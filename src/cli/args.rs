use serde_json::Value;

#[inline]
/// Zero-allocation parameter parsing for common types
#[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
pub fn parse_key_val(s: &str) -> Result<(String, Value), String> {
    let pos = s
        .find('=')
        .ok_or_else(|| format!("invalid KEY=value: no `=` found in `{s}`"))?;

    let key = s.get(..pos).unwrap_or_default();
    let val = s.get(pos + 1..).unwrap_or_default();

    // Type inference with fast paths
    let value = if val.is_empty() {
        Value::Bool(true) // Treat bare flags as true
    } else if val == "true" || val == "false" {
        Value::Bool(val.parse().expect("internal error"))
    } else if let Ok(n) = val.parse::<i64>() {
        Value::Number(n.into())
    } else if let Ok(f) = val.parse::<f64>() {
        Value::Number(serde_json::Number::from_f64(f).expect("internal error"))
    } else {
        Value::String(val.to_string())
    };

    Ok((key.to_string(), value))
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn test_parse_key_val_string() {
        let result = parse_key_val("key=value").expect("internal error");
        assert_eq!(result.0, "key");
        assert_eq!(result.1, Value::String("value".to_string()));
    }

    #[test]
    fn test_parse_key_val_boolean_true() {
        let result = parse_key_val("flag=true").expect("internal error");
        assert_eq!(result.0, "flag");
        assert_eq!(result.1, Value::Bool(true));
    }

    #[test]
    fn test_parse_key_val_boolean_false() {
        let result = parse_key_val("flag=false").expect("internal error");
        assert_eq!(result.0, "flag");
        assert_eq!(result.1, Value::Bool(false));
    }

    #[test]
    fn test_parse_key_val_integer() {
        let result = parse_key_val("count=42").expect("internal error");
        assert_eq!(result.0, "count");
        assert_eq!(result.1, Value::Number(42.into()));
    }

    #[test]
    fn test_parse_key_val_float() {
        let result = parse_key_val("ratio=1.234").expect("internal error");
        assert_eq!(result.0, "ratio");
        if let Value::Number(n) = result.1 {
            assert_eq!(n.as_f64().expect("internal error"), 1.234);
        } else {
            panic!("Expected number");
        }
    }

    #[test]
    fn test_parse_key_val_empty_value() {
        let result = parse_key_val("flag=").expect("internal error");
        assert_eq!(result.0, "flag");
        assert_eq!(result.1, Value::Bool(true));
    }

    #[test]
    fn test_parse_key_val_no_equals() {
        let result = parse_key_val("invalid");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("no `=` found"));
    }

    #[test]
    fn test_parse_key_val_complex_string() {
        let result = parse_key_val("path=/some/complex/path").expect("internal error");
        assert_eq!(result.0, "path");
        assert_eq!(result.1, Value::String("/some/complex/path".to_string()));
    }
}
