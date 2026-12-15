// The README is the front page on both crates.io and docs.rs.
#![doc = include_str!("../README.md")]

use wasm_bindgen::prelude::*;

use endf::parser::{EndfParser, EndfParserBuilder};
use endf::value::{EndfKey, EndfValue};

/// Convert an EndfValue tree to a JsValue.
fn endf_value_to_js(val: &EndfValue) -> JsValue {
    match val {
        EndfValue::Int(n) => JsValue::from_f64(*n as f64),
        EndfValue::Float(f) | EndfValue::PreservedFloat(f, _) => JsValue::from_f64(*f),
        EndfValue::Str(s) => JsValue::from_str(s),
        EndfValue::Dict(map) => {
            let obj = js_sys::Object::new();
            for (key, value) in map {
                let js_key = match key {
                    EndfKey::Int(n) => JsValue::from_str(&n.to_string()),
                    EndfKey::Str(s) => JsValue::from_str(s),
                };
                js_sys::Reflect::set(&obj, &js_key, &endf_value_to_js(value)).unwrap();
            }
            obj.into()
        }
        EndfValue::List(items) => {
            let arr = js_sys::Array::new();
            for item in items {
                match item {
                    Some(v) => arr.push(&endf_value_to_js(v)),
                    None => arr.push(&JsValue::NULL),
                };
            }
            arr.into()
        }
    }
}

/// A WASM-accessible ENDF parser.
#[wasm_bindgen]
pub struct WasmEndfParser {
    inner: EndfParser,
    /// The ENDF format (recipe flavour) chosen at construction; also used by
    /// `write` when it builds a writer with custom formatting options.
    endf_format: String,
    /// The most recently parsed tree, retained with original field strings
    /// (parsing always enables `preserve_value_strings`). Used on write to
    /// restore verbatim formatting for values the user did not change.
    preserved: Option<EndfValue>,
}

#[wasm_bindgen]
impl WasmEndfParser {
    /// Create a new parser with the given ENDF format.
    ///
    /// Supported formats: "endf6", "endf6-ext", "jendl", "pendf", "errorr"
    #[wasm_bindgen(constructor)]
    pub fn new(endf_format: Option<String>) -> Result<WasmEndfParser, JsError> {
        let fmt = endf_format.unwrap_or_else(|| "endf6".to_string());
        let inner = tolerant_builder(&fmt)
            .preserve_value_strings(true)
            .build()
            .map_err(|e| JsError::new(&e.to_string()))?;
        Ok(WasmEndfParser { inner, endf_format: fmt, preserved: None })
    }

    /// Parse ENDF text and return a JavaScript object.
    ///
    /// The returned object has the structure: { mf: { mt: { field: value, ... } } }
    pub fn parse(&mut self, input: &str) -> Result<JsValue, JsError> {
        let data = self.inner.parse(input)
            .map_err(|e| JsError::new(&e.to_string()))?;
        let js = endf_value_to_js(&data);
        // Retain the parsed tree (with verbatim field strings) for write-time
        // preservation of unchanged values.
        self.preserved = Some(data);
        Ok(js)
    }

    /// Write a JavaScript object back to ENDF text.
    ///
    /// `opts` is an optional JS object with boolean fields:
    /// `keep_E`, `abuse_signpos`, `skip_intzero`, `prefer_noexp`,
    /// `preserve_value_strings`
    pub fn write(&self, data: JsValue, opts: JsValue) -> Result<String, JsError> {
        let mut endf_data = js_to_endf_value(data)
            .map_err(|e| JsError::new(&e.to_string()))?;

        let has_opts = opts.is_object() && !opts.is_null() && !opts.is_undefined();

        // If requested, restore the original verbatim field string for every
        // numeric value the user left unchanged, so untouched parts of the
        // file are written byte-for-byte as they were read.
        let preserve = has_opts
            && js_sys::Reflect::get(&opts, &"preserve_value_strings".into())
                .ok().and_then(|v| v.as_bool()).unwrap_or(false);
        // When requested, restore the original verbatim field string for every
        // value the user did not change. PreservedFloat values are then written
        // verbatim regardless of the formatting options below, so those options
        // only affect non-preserved fields (recipe constants and edited values).
        if preserve {
            if let Some(ref orig) = self.preserved {
                endf_data = merge_preserved(&endf_data, orig);
            }
        }

        if has_opts {
            let flag = |name: &str| {
                js_sys::Reflect::get(&opts, &name.into()).ok().and_then(|v| v.as_bool())
            };
            let flags = WriteFlags {
                keep_e: flag("keep_E"),
                abuse_signpos: flag("abuse_signpos"),
                skip_intzero: flag("skip_intzero"),
                prefer_noexp: flag("prefer_noexp"),
            };
            let writer = build_writer(&self.endf_format, &flags)
                .map_err(|e| JsError::new(&e.to_string()))?;
            writer.write(&endf_data).map_err(|e| JsError::new(&e.to_string()))
        } else {
            self.inner.write(&endf_data).map_err(|e| JsError::new(&e.to_string()))
        }
    }

    /// Return the list of available ENDF format names.
    pub fn available_formats() -> JsValue {
        let arr = js_sys::Array::new();
        arr.push(&JsValue::from_str("endf6"));
        arr.push(&JsValue::from_str("endf6-ext"));
        arr.push(&JsValue::from_str("jendl"));
        arr.push(&JsValue::from_str("pendf"));
        arr.push(&JsValue::from_str("errorr"));
        arr.into()
    }
}

/// Parser settings shared by parsing and writing: the given recipe flavour,
/// tolerant of the deviations commonly found in real files.
fn tolerant_builder(endf_format: &str) -> EndfParserBuilder {
    EndfParser::builder()
        .endf_format(endf_format)
        .ignore_number_mismatch(true)
        .ignore_zero_mismatch(true)
        .ignore_varspec_mismatch(true)
        .ignore_send_records(true)
        .ignore_missing_tpid(true)
        .ignore_blank_lines(true)
}

/// Number-formatting flags from the `opts` object passed to `write`.
/// `None` keeps the library default.
#[derive(Default)]
struct WriteFlags {
    keep_e: Option<bool>,
    abuse_signpos: Option<bool>,
    skip_intzero: Option<bool>,
    prefer_noexp: Option<bool>,
}

/// Build a writer for `endf_format` with the given formatting flags.
fn build_writer(endf_format: &str, flags: &WriteFlags) -> endf::error::EndfResult<EndfParser> {
    let mut builder = tolerant_builder(endf_format);
    if let Some(v) = flags.keep_e {
        builder = builder.keep_e(v);
    }
    if let Some(v) = flags.abuse_signpos {
        builder = builder.abuse_signpos(v);
    }
    if let Some(v) = flags.skip_intzero {
        builder = builder.skip_intzero(v);
    }
    if let Some(v) = flags.prefer_noexp {
        builder = builder.prefer_noexp(v);
    }
    builder.build()
}

/// Convert a JsValue back to an EndfValue (for write support).
fn js_to_endf_value(val: JsValue) -> Result<EndfValue, String> {
    if val.is_null() || val.is_undefined() {
        return Ok(EndfValue::Int(0));
    }
    if let Some(n) = val.as_f64() {
        if n.fract() == 0.0 && n.abs() < i64::MAX as f64 {
            return Ok(EndfValue::Int(n as i64));
        }
        return Ok(EndfValue::Float(n));
    }
    if let Some(s) = val.as_string() {
        return Ok(EndfValue::Str(s));
    }
    if js_sys::Array::is_array(&val) {
        let arr = js_sys::Array::from(&val);
        let mut items = Vec::new();
        for i in 0..arr.length() {
            let v = arr.get(i);
            if v.is_null() || v.is_undefined() {
                items.push(None);
            } else {
                items.push(Some(js_to_endf_value(v)?));
            }
        }
        return Ok(EndfValue::List(items));
    }
    if val.is_object() {
        let obj = js_sys::Object::from(val);
        let mut dict = EndfValue::new_dict();
        let entries = js_sys::Object::entries(&obj);
        for i in 0..entries.length() {
            let pair = js_sys::Array::from(&entries.get(i));
            let key_str = pair.get(0).as_string()
                .ok_or_else(|| "non-string key".to_string())?;
            let value = js_to_endf_value(pair.get(1))?;
            let key = if let Ok(n) = key_str.parse::<i64>() {
                EndfKey::Int(n)
            } else {
                EndfKey::Str(key_str)
            };
            dict.insert(key, value);
        }
        return Ok(dict);
    }
    Err("unsupported JS type".to_string())
}

/// Merge an edited value tree with the originally-parsed tree. For any numeric
/// leaf the user left unchanged, the original `PreservedFloat` (with its
/// verbatim ENDF field string) is restored so it is written exactly as read.
/// Changed values keep the edited value and are reformatted on write.
fn merge_preserved(edited: &EndfValue, orig: &EndfValue) -> EndfValue {
    match (edited, orig) {
        (EndfValue::Dict(de), EndfValue::Dict(d_orig)) => {
            let mut out = EndfValue::new_dict();
            for (k, ve) in de {
                match d_orig.get(k) {
                    Some(vo) => out.insert(k.clone(), merge_preserved(ve, vo)),
                    None => out.insert(k.clone(), ve.clone()),
                }
            }
            out
        }
        (EndfValue::List(le), EndfValue::List(lo)) => {
            let items = le
                .iter()
                .enumerate()
                .map(|(i, ie)| match (ie, lo.get(i)) {
                    (Some(ve), Some(Some(vo))) => Some(merge_preserved(ve, vo)),
                    (Some(ve), _) => Some(ve.clone()),
                    (None, _) => None,
                })
                .collect();
            EndfValue::List(items)
        }
        // Numeric leaf: if the value is unchanged, keep the ORIGINAL's exact
        // representation (verbatim `PreservedFloat` string, or `Float` vs `Int`
        // type). This is needed because the JS round-trip collapses every
        // integer-valued float (e.g. `0.000000+0`) to a JS integer; without
        // this the writer would reformat it as `0`. Changed values fall
        // through to the edited value and are reformatted on write.
        _ => {
            match (numeric_value(edited), numeric_value(orig)) {
                (Some(e), Some(o)) if e == o => orig.clone(),
                _ => edited.clone(),
            }
        }
    }
}

/// The numeric value of an `Int`/`Float`/`PreservedFloat`, else `None`.
fn numeric_value(v: &EndfValue) -> Option<f64> {
    match v {
        EndfValue::Int(n) => Some(*n as f64),
        EndfValue::Float(f) | EndfValue::PreservedFloat(f, _) => Some(*f),
        _ => None,
    }
}

// Only the pure-Rust helpers are tested here: anything touching `JsValue`
// needs a wasm runtime.
#[cfg(test)]
mod tests {
    use super::*;

    fn pf(v: f64, s: &str) -> EndfValue {
        EndfValue::PreservedFloat(v, s.to_string())
    }

    #[test]
    fn build_writer_uses_requested_format() {
        let default = WriteFlags::default();
        // pendf has an MF2/MT152 recipe that endf6 lacks.
        assert!(build_writer("pendf", &default).unwrap().catalogue().get(2, 152).is_some());
        assert!(build_writer("endf6", &default).unwrap().catalogue().get(2, 152).is_none());
        for fmt in ["endf6", "endf6-ext", "jendl", "pendf", "errorr"] {
            assert!(build_writer(fmt, &default).is_ok(), "{}", fmt);
        }
        assert!(build_writer("bogus", &default).is_err());
    }

    #[test]
    fn build_writer_applies_flags() {
        let mut data = EndfValue::new_dict();
        data.set_path("0/0/TPID", EndfValue::Str("T".into()));
        for (k, v) in [("MAT", 2631), ("MF", 3), ("MT", 1), ("LR", 0)] {
            data.set_path(&format!("3/1/{}", k), EndfValue::Int(v));
        }
        for (k, v) in [("ZA", 26056.0), ("AWR", 55.454), ("QM", 0.0), ("QI", 0.0)] {
            data.set_path(&format!("3/1/{}", k), EndfValue::Float(v));
        }
        let ints = |v: i64| EndfValue::List(vec![Some(EndfValue::Int(v))]);
        data.set_path("3/1/xstable/NBT", ints(2));
        data.set_path("3/1/xstable/INT", ints(2));
        data.set_path("3/1/xstable/E", EndfValue::List(vec![Some(EndfValue::Float(1e-5)), Some(EndfValue::Float(2e7))]));
        data.set_path("3/1/xstable/xs", EndfValue::List(vec![Some(EndfValue::Float(1.0)), Some(EndfValue::Float(2.0))]));

        let plain = build_writer("endf6", &WriteFlags::default()).unwrap().write(&data).unwrap();
        let keep_e = build_writer("endf6", &WriteFlags { keep_e: Some(true), ..Default::default() })
            .unwrap().write(&data).unwrap();
        assert!(!plain.contains('E'));
        assert!(keep_e.contains("E+4"), "{}", keep_e);
        // Same data either way.
        let p = build_writer("endf6", &WriteFlags::default()).unwrap();
        let a = p.parse(&plain).unwrap();
        let b = p.parse(&keep_e).unwrap();
        assert_eq!(a.get_path("3/1/AWR").unwrap().as_float(), b.get_path("3/1/AWR").unwrap().as_float());
    }

    #[test]
    fn numeric_value_variants() {
        assert_eq!(numeric_value(&EndfValue::Int(3)), Some(3.0));
        assert_eq!(numeric_value(&EndfValue::Float(1.5)), Some(1.5));
        assert_eq!(numeric_value(&pf(2.5, "2.5")), Some(2.5));
        assert_eq!(numeric_value(&EndfValue::Str("1".into())), None);
        assert_eq!(numeric_value(&EndfValue::new_dict()), None);
        assert_eq!(numeric_value(&EndfValue::new_list()), None);
    }

    #[test]
    fn unchanged_leaf_restores_original_representation() {
        // JS turns 0.000000+0 into integer 0; merging must restore it.
        let merged = merge_preserved(&EndfValue::Int(0), &pf(0.0, " 0.000000+0"));
        assert!(matches!(merged, EndfValue::PreservedFloat(v, ref s) if v == 0.0 && s == " 0.000000+0"));
        // Int vs Float with the same value keeps the original type.
        assert!(matches!(merge_preserved(&EndfValue::Int(2), &EndfValue::Float(2.0)), EndfValue::Float(_)));
        assert!(matches!(merge_preserved(&EndfValue::Float(2.0), &EndfValue::Int(2)), EndfValue::Int(2)));
    }

    #[test]
    fn changed_leaf_keeps_edited_value() {
        let merged = merge_preserved(&EndfValue::Float(1.25), &pf(1.0, "1.0"));
        assert!(matches!(merged, EndfValue::Float(v) if v == 1.25));
    }

    #[test]
    fn non_numeric_leaves_keep_edited_value() {
        let merged = merge_preserved(&EndfValue::Str("new".into()), &EndfValue::Str("old".into()));
        assert_eq!(merged.as_str(), Some("new"));
        // Type change from number to string keeps the edit.
        let merged = merge_preserved(&EndfValue::Str("x".into()), &EndfValue::Int(1));
        assert_eq!(merged.as_str(), Some("x"));
    }

    #[test]
    fn container_shape_mismatch_keeps_edited_value() {
        let mut d = EndfValue::new_dict();
        d.insert("a", EndfValue::Int(1));
        let merged = merge_preserved(&d, &EndfValue::new_list());
        assert!(merged.is_dict());
        let merged = merge_preserved(&EndfValue::Int(1), &d);
        assert!(matches!(merged, EndfValue::Int(1)));
    }

    #[test]
    fn dict_merge_recurses_and_keeps_edited_keys_and_order() {
        let mut orig = EndfValue::new_dict();
        orig.insert("ZA", pf(26056.0, " 2.605600+4"));
        orig.insert("AWR", pf(55.454, " 5.545400+1"));
        orig.insert("gone", EndfValue::Int(9));
        orig.set_path("sub/x", pf(1.0, "1.0"));

        let mut edited = EndfValue::new_dict();
        edited.insert("AWR", EndfValue::Float(60.0)); // changed
        edited.insert("ZA", EndfValue::Int(26056)); // unchanged (JS int)
        edited.insert("new", EndfValue::Int(5)); // added
        edited.set_path("sub/x", EndfValue::Int(1)); // unchanged, nested

        let m = merge_preserved(&edited, &orig);
        let keys: Vec<String> = m.as_dict().unwrap().keys().map(|k| k.to_string()).collect();
        assert_eq!(keys, vec!["AWR", "ZA", "new", "sub"], "edited order wins; removed keys stay removed");
        assert!(matches!(m.get("AWR"), Some(EndfValue::Float(v)) if *v == 60.0));
        assert!(matches!(m.get("ZA"), Some(EndfValue::PreservedFloat(_, s)) if s == " 2.605600+4"));
        assert!(matches!(m.get("new"), Some(EndfValue::Int(5))));
        assert!(matches!(m.get_path("sub/x"), Some(EndfValue::PreservedFloat(_, s)) if s == "1.0"));
        assert!(m.get("gone").is_none());
    }

    #[test]
    fn list_merge_handles_gaps_and_length_changes() {
        let orig = EndfValue::List(vec![None, Some(pf(1.0, "1.0")), Some(pf(2.0, "2.0"))]);
        let edited = EndfValue::List(vec![
            Some(EndfValue::Int(7)),   // orig had a gap here
            Some(EndfValue::Int(1)),   // unchanged
            None,                      // removed
            Some(EndfValue::Int(4)),   // beyond orig length
        ]);
        let m = merge_preserved(&edited, &orig);
        let l = m.as_list().unwrap();
        assert_eq!(l.len(), 4);
        assert!(matches!(l[0], Some(EndfValue::Int(7))));
        assert!(matches!(l[1], Some(EndfValue::PreservedFloat(_, ref s)) if s == "1.0"));
        assert!(l[2].is_none());
        assert!(matches!(l[3], Some(EndfValue::Int(4))));
    }

    #[test]
    fn merge_with_itself_is_identity() {
        let mut v = EndfValue::new_dict();
        v.set_path("3/1/QM", pf(-8.5e5, "-8.500000+5"));
        v.set_path("3/1/E", EndfValue::List(vec![None, Some(pf(1e-5, "1.000000-5"))]));
        let m = merge_preserved(&v, &v);
        assert!(matches!(m.get_path("3/1/QM"), Some(EndfValue::PreservedFloat(_, s)) if s == "-8.500000+5"));
        let e = m.get_path("3/1/E").unwrap().as_list().unwrap();
        assert!(e[0].is_none());
        assert!(matches!(e[1], Some(EndfValue::PreservedFloat(_, ref s)) if s == "1.000000-5"));
    }
}
