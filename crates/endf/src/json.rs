//! Human-friendly JSON serialization for EndfValue.
//!
//! Produces clean JSON without type tags:
//!   - Int → JSON number (integer)
//!   - Float → JSON number (float)
//!   - Str → JSON string
//!   - Dict → JSON object (integer keys become string keys)
//!   - List → JSON array (None entries become null)
//!
//! For deserialization, integer-looking keys are restored as EndfKey::Int, in
//! ascending order.

use std::cmp::Ordering;

use crate::value::{EndfKey, EndfValue, FxIndexMap};
use serde_json::{Value as JsonValue, Map as JsonMap, Number as JsonNumber};

/// Convert EndfValue to a human-friendly serde_json::Value.
pub fn endf_to_json(val: &EndfValue) -> JsonValue {
    match val {
        EndfValue::Int(n) => JsonValue::Number(JsonNumber::from(*n)),
        EndfValue::Float(f) | EndfValue::PreservedFloat(f, _) => {
            match JsonNumber::from_f64(*f) {
                Some(n) => JsonValue::Number(n),
                None => JsonValue::Null, // NaN/Inf
            }
        }
        EndfValue::Str(s) => JsonValue::String(s.clone()),
        EndfValue::Dict(d) => {
            let mut map = JsonMap::new();
            for (k, v) in d {
                let key = match k {
                    EndfKey::Int(n) => n.to_string(),
                    EndfKey::Str(s) => s.clone(),
                };
                map.insert(key, endf_to_json(v));
            }
            JsonValue::Object(map)
        }
        EndfValue::List(l) => {
            let arr: Vec<JsonValue> = l.iter().map(|item| {
                match item {
                    Some(v) => endf_to_json(v),
                    None => JsonValue::Null,
                }
            }).collect();
            JsonValue::Array(arr)
        }
    }
}

/// Convert a serde_json::Value back to EndfValue.
///
/// Keys that parse as integers become EndfKey::Int, others become EndfKey::Str.
/// Integer keys come first, in ascending order.
/// JSON numbers that are exact integers become EndfValue::Int, others Float.
pub fn json_to_endf(val: &JsonValue) -> EndfValue {
    match val {
        JsonValue::Null => EndfValue::Int(0),
        JsonValue::Bool(b) => EndfValue::Int(if *b { 1 } else { 0 }),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                EndfValue::Int(i)
            } else if let Some(f) = n.as_f64() {
                EndfValue::Float(f)
            } else {
                EndfValue::Float(0.0)
            }
        }
        JsonValue::String(s) => EndfValue::Str(s.clone()),
        JsonValue::Array(arr) => {
            let items: Vec<Option<EndfValue>> = arr.iter().map(|v| {
                if v.is_null() { None } else { Some(json_to_endf(v)) }
            }).collect();
            EndfValue::List(items)
        }
        JsonValue::Object(map) => {
            let mut d = FxIndexMap::default();
            for (k, v) in map {
                let key = if let Ok(n) = k.parse::<i64>() {
                    EndfKey::Int(n)
                } else {
                    EndfKey::Str(k.clone())
                };
                d.insert(key, json_to_endf(v));
            }
            // JSON objects arrive with their keys sorted as text ("12" before
            // "2"), but the writer emits sections in dictionary order.
            d.sort_by(|a, _, b, _| match (a, b) {
                (EndfKey::Int(x), EndfKey::Int(y)) => x.cmp(y),
                (EndfKey::Int(_), EndfKey::Str(_)) => Ordering::Less,
                (EndfKey::Str(_), EndfKey::Int(_)) => Ordering::Greater,
                (EndfKey::Str(_), EndfKey::Str(_)) => Ordering::Equal,
            });
            EndfValue::Dict(d)
        }
    }
}

/// Serialize EndfValue to a human-friendly JSON string.
pub fn to_json_string(val: &EndfValue, pretty: bool) -> Result<String, serde_json::Error> {
    let jval = endf_to_json(val);
    if pretty {
        serde_json::to_string_pretty(&jval)
    } else {
        serde_json::to_string(&jval)
    }
}

/// Deserialize EndfValue from a human-friendly JSON string.
pub fn from_json_string(s: &str) -> Result<EndfValue, serde_json::Error> {
    let jval: JsonValue = serde_json::from_str(s)?;
    Ok(json_to_endf(&jval))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scalars_to_json() {
        assert_eq!(endf_to_json(&EndfValue::Int(-3)), json!(-3));
        assert_eq!(endf_to_json(&EndfValue::Float(1.5)), json!(1.5));
        assert_eq!(endf_to_json(&EndfValue::PreservedFloat(2.5, "2.5".into())), json!(2.5));
        assert_eq!(endf_to_json(&EndfValue::Str("abc".into())), json!("abc"));
    }

    #[test]
    fn non_finite_floats_become_null() {
        assert_eq!(endf_to_json(&EndfValue::Float(f64::NAN)), JsonValue::Null);
        assert_eq!(endf_to_json(&EndfValue::Float(f64::INFINITY)), JsonValue::Null);
        assert_eq!(endf_to_json(&EndfValue::Float(f64::NEG_INFINITY)), JsonValue::Null);
    }

    #[test]
    fn dict_keys_become_strings_in_order() {
        let mut d = EndfValue::new_dict();
        d.insert(451i64, EndfValue::Int(1));
        d.insert("ZA", EndfValue::Float(26056.0));
        d.insert(-2i64, EndfValue::Int(0));
        let j = endf_to_json(&d);
        let obj = j.as_object().unwrap();
        assert_eq!(obj["451"], json!(1));
        assert_eq!(obj["ZA"], json!(26056.0));
        assert_eq!(obj["-2"], json!(0));
        assert_eq!(obj.len(), 3);
    }

    #[test]
    fn list_none_becomes_null() {
        let l = EndfValue::List(vec![Some(EndfValue::Int(1)), None, Some(EndfValue::Str("x".into()))]);
        assert_eq!(endf_to_json(&l), json!([1, null, "x"]));
    }

    #[test]
    fn json_scalars_to_endf() {
        assert!(matches!(json_to_endf(&json!(7)), EndfValue::Int(7)));
        assert!(matches!(json_to_endf(&json!(-7)), EndfValue::Int(-7)));
        assert!(matches!(json_to_endf(&json!(7.25)), EndfValue::Float(v) if v == 7.25));
        assert!(matches!(json_to_endf(&json!("s")), EndfValue::Str(ref s) if s == "s"));
        assert!(matches!(json_to_endf(&json!(true)), EndfValue::Int(1)));
        assert!(matches!(json_to_endf(&json!(false)), EndfValue::Int(0)));
        // A bare top-level null becomes Int(0)...
        assert!(matches!(json_to_endf(&JsonValue::Null), EndfValue::Int(0)));
    }

    #[test]
    fn integer_keys_are_restored_in_numeric_order() {
        // serde_json sorts keys as text ("12" < "2"); the writer relies on
        // ascending MF/MT numbers.
        let mut root = EndfValue::new_dict();
        for mf in [0i64, 1, 2, 3, 12, 14, 32] {
            root.set_path(&format!("{mf}/2"), EndfValue::Int(mf));
            root.set_path(&format!("{mf}/102"), EndfValue::Int(mf));
        }
        let back = from_json_string(&to_json_string(&root, false).unwrap()).unwrap();
        let keys = |v: &EndfValue| v.as_dict().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(&back), keys(&root));
        assert_eq!(keys(back.get(12).unwrap()), vec![EndfKey::Int(2), EndfKey::Int(102)]);
    }

    #[test]
    fn mixed_keys_put_integers_first_and_keep_all_entries() {
        let v = json_to_endf(&json!({"b": 1, "10": 2, "a": 3, "-1": 4, "9": 5}));
        let keys: Vec<String> = v.as_dict().unwrap().keys().map(|k| k.to_string()).collect();
        assert_eq!(keys, ["-1", "9", "10", "a", "b"]);
    }

    #[test]
    fn json_float_with_integer_value_stays_float() {
        // serde_json keeps 3.0 as an f64, so it does not collapse to Int.
        assert!(matches!(json_to_endf(&json!(3.0)), EndfValue::Float(v) if v == 3.0));
    }

    #[test]
    fn json_u64_beyond_i64_becomes_float() {
        let v = json_to_endf(&json!(u64::MAX));
        assert!(matches!(v, EndfValue::Float(f) if f == u64::MAX as f64));
    }

    #[test]
    fn json_array_null_becomes_none() {
        // ...but null inside an array becomes a gap.
        let v = json_to_endf(&json!([null, 1, null]));
        let l = v.as_list().unwrap();
        assert_eq!(l.len(), 3);
        assert!(l[0].is_none() && l[2].is_none());
        assert!(matches!(l[1], Some(EndfValue::Int(1))));
    }

    #[test]
    fn json_object_keys_classified() {
        let v = json_to_endf(&json!({"3": {"1": {"ZA": 1.0}}, "name": "x", "-4": 0}));
        assert!(v.get(3i64).is_some());
        assert!(v.get("3").is_none());
        assert!(v.get(-4i64).is_some());
        assert!(v.get("name").is_some());
        assert_eq!(v.get_path("3/1/ZA").unwrap().as_float(), Some(1.0));
    }

    #[test]
    fn json_object_null_value_becomes_int_zero() {
        let v = json_to_endf(&json!({"a": null}));
        assert!(matches!(v.get("a"), Some(EndfValue::Int(0))));
    }

    #[test]
    fn string_roundtrip_compact_and_pretty() {
        let mut root = EndfValue::new_dict();
        root.set_path("3/1/ZA", EndfValue::Float(26056.5));
        root.set_path("3/1/NP", EndfValue::Int(2));
        root.set_path("3/1/name", EndfValue::Str("Fe".into()));
        root.insert(
            "list",
            EndfValue::List(vec![Some(EndfValue::Float(1e-5)), None, Some(EndfValue::Int(4))]),
        );

        let compact = to_json_string(&root, false).unwrap();
        assert!(!compact.contains('\n'));
        let pretty = to_json_string(&root, true).unwrap();
        assert!(pretty.contains('\n'));

        for s in [compact, pretty] {
            let back = from_json_string(&s).unwrap();
            assert_eq!(back.get_path("3/1/ZA").unwrap().as_float(), Some(26056.5));
            assert!(matches!(back.get_path("3/1/NP"), Some(EndfValue::Int(2))));
            assert_eq!(back.get_path("3/1/name").unwrap().as_str(), Some("Fe"));
            let l = back.get("list").unwrap().as_list().unwrap();
            assert!(matches!(l[0], Some(EndfValue::Float(v)) if v == 1e-5));
            assert!(l[1].is_none());
        }
    }

    #[test]
    fn preserved_float_loses_original_string_through_json() {
        let v = EndfValue::PreservedFloat(1.5, " 1.500000+0".into());
        let back = from_json_string(&to_json_string(&v, false).unwrap()).unwrap();
        assert!(matches!(back, EndfValue::Float(f) if f == 1.5));
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(from_json_string("{not json").is_err());
        assert!(from_json_string("").is_err());
    }
}
