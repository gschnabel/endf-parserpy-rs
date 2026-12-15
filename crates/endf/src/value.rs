//! The tree of parsed data: [`EndfValue`] and its dictionary key [`EndfKey`].

use indexmap::IndexMap;
use rustc_hash::FxHasher;
use serde::{Serialize, Deserialize, Serializer, Deserializer, de};
use std::fmt;
use std::hash::BuildHasherDefault;

use crate::error::{EndfError, EndfResult};

/// Fast IndexMap using FxHash instead of SipHash.
/// Safe for trusted data (ENDF keys are not adversarial).
pub type FxBuildHasher = BuildHasherDefault<FxHasher>;
pub type FxIndexMap<K, V> = IndexMap<K, V, FxBuildHasher>;

/// Key type for ENDF dictionaries. Can be integer (array indices, MF/MT numbers) or string (variable names).
///
/// Serializes to JSON as a string: integers become `"i:42"`, strings become `"s:name"`.
/// This encoding ensures lossless roundtrip through JSON (which only supports string keys).
#[derive(Clone, Debug, Hash, Eq, PartialEq)]
pub enum EndfKey {
    Int(i64),
    Str(String),
}

impl Serialize for EndfKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            EndfKey::Int(v) => serializer.serialize_str(&format!("i:{}", v)),
            EndfKey::Str(v) => serializer.serialize_str(&format!("s:{}", v)),
        }
    }
}

impl<'de> Deserialize<'de> for EndfKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        if let Some(rest) = s.strip_prefix("i:") {
            rest.parse::<i64>()
                .map(EndfKey::Int)
                .map_err(de::Error::custom)
        } else if let Some(rest) = s.strip_prefix("s:") {
            Ok(EndfKey::Str(rest.to_string()))
        } else {
            Err(de::Error::custom(format!("invalid EndfKey encoding: '{}'", s)))
        }
    }
}

impl From<i64> for EndfKey {
    fn from(v: i64) -> Self { EndfKey::Int(v) }
}

impl From<i32> for EndfKey {
    fn from(v: i32) -> Self { EndfKey::Int(v as i64) }
}

impl From<&str> for EndfKey {
    fn from(v: &str) -> Self { EndfKey::Str(v.to_string()) }
}

impl From<String> for EndfKey {
    fn from(v: String) -> Self { EndfKey::Str(v) }
}

impl fmt::Display for EndfKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EndfKey::Int(v) => write!(f, "{}", v),
            EndfKey::Str(v) => write!(f, "{}", v),
        }
    }
}

/// Convert an array index to a position in an `EndfValue::List`.
///
/// In `ArrayType::List` mode an index is used directly as the list position,
/// so a negative index (possible only with corrupted input) is rejected
/// instead of wrapping around to an enormous position.
#[inline]
pub fn list_position(idx: i64) -> EndfResult<usize> {
    usize::try_from(idx).map_err(|_| EndfError::NegativeIndex { index: idx })
}

/// Parse one `/`-separated path segment: integers become `Int` keys.
fn path_key(segment: &str) -> EndfKey {
    match segment.parse::<i64>() {
        Ok(i) => EndfKey::Int(i),
        Err(_) => EndfKey::Str(segment.to_string()),
    }
}

/// The core dynamic value type for ENDF data.
///
/// ENDF data is inherently dynamically typed: the same structure can contain
/// integers, floats, strings, nested dictionaries (sections) and lists
/// (arrays). TAB1/TAB2 interpolation tables are not represented by a
/// dedicated variant; they are decomposed into their NBT/INT/X/Y arrays at
/// parse time and stored directly under the recipe's variable names, which
/// matches the Python reference layout.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum EndfValue {
    /// Integer value (control fields, counters, flags)
    Int(i64),
    /// Floating-point value
    Float(f64),
    /// Floating-point value that preserves the original ENDF field string.
    /// Produced only when `ReadOpts::preserve_value_strings` is enabled.
    /// The write path emits the original string verbatim (right-justified
    /// to width) instead of reformatting the numeric value, achieving
    /// byte-exact float roundtrip. Semantically equivalent to `Float` for
    /// all arithmetic / comparison / extraction purposes.
    PreservedFloat(f64, String),
    /// String value (TEXT records, variable names)
    Str(String),
    /// Ordered dictionary (sections, MF/MT containers, variable collections)
    Dict(FxIndexMap<EndfKey, EndfValue>),
    /// List-mode array (dense, with None for gaps)
    List(Vec<Option<EndfValue>>),
}

impl EndfValue {
    /// Create an empty dictionary.
    pub fn new_dict() -> Self {
        EndfValue::Dict(FxIndexMap::default())
    }

    /// Create an empty list.
    pub fn new_list() -> Self {
        EndfValue::List(Vec::new())
    }

    /// Convert an f64 to an `EndfValue`, preserving integer type for finite
    /// values that are exactly representable as `i64`.
    #[inline]
    pub fn from_f64(v: f64) -> Self {
        if v.is_finite() && v == (v as i64) as f64 {
            EndfValue::Int(v as i64)
        } else {
            EndfValue::Float(v)
        }
    }

    /// Try to get this value as an i64.
    pub fn as_int(&self) -> Option<i64> {
        match self {
            EndfValue::Int(v) => Some(*v),
            EndfValue::Float(v) | EndfValue::PreservedFloat(v, _)
                if *v == (*v as i64) as f64 => Some(*v as i64),
            _ => None,
        }
    }

    /// Try to get this value as an f64.
    pub fn as_float(&self) -> Option<f64> {
        match self {
            EndfValue::Float(v) | EndfValue::PreservedFloat(v, _) => Some(*v),
            EndfValue::Int(v) => Some(*v as f64),
            _ => None,
        }
    }

    /// Try to get this value as a string slice.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            EndfValue::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Try to get this value as a dictionary.
    pub fn as_dict(&self) -> Option<&FxIndexMap<EndfKey, EndfValue>> {
        match self {
            EndfValue::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// Try to get this value as a mutable dictionary.
    pub fn as_dict_mut(&mut self) -> Option<&mut FxIndexMap<EndfKey, EndfValue>> {
        match self {
            EndfValue::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// Try to get this value as a list.
    pub fn as_list(&self) -> Option<&Vec<Option<EndfValue>>> {
        match self {
            EndfValue::List(l) => Some(l),
            _ => None,
        }
    }

    /// Try to get this value as a mutable list.
    pub fn as_list_mut(&mut self) -> Option<&mut Vec<Option<EndfValue>>> {
        match self {
            EndfValue::List(l) => Some(l),
            _ => None,
        }
    }

    /// Check if this is a dictionary.
    pub fn is_dict(&self) -> bool {
        matches!(self, EndfValue::Dict(_))
    }

    /// Check if this is a list.
    pub fn is_list(&self) -> bool {
        matches!(self, EndfValue::List(_))
    }

    /// Get a value from a dictionary by key.
    pub fn get<K: Into<EndfKey>>(&self, key: K) -> Option<&EndfValue> {
        self.as_dict()?.get(&key.into())
    }

    /// Get a mutable value from a dictionary by key.
    pub fn get_mut<K: Into<EndfKey>>(&mut self, key: K) -> Option<&mut EndfValue> {
        self.as_dict_mut()?.get_mut(&key.into())
    }

    /// Insert a value into a dictionary.
    pub fn insert<K: Into<EndfKey>>(&mut self, key: K, value: EndfValue) {
        if let EndfValue::Dict(d) = self {
            d.insert(key.into(), value);
        }
    }

    /// Check if a dictionary contains a key.
    pub fn contains_key<K: Into<EndfKey>>(&self, key: K) -> bool {
        self.as_dict().map_or(false, |d| d.contains_key(&key.into()))
    }

    /// Get a value by path (e.g., "3/1/QM" for mf=3, mt=1, variable QM).
    /// Path segments that parse as i64 are treated as integer keys.
    pub fn get_path(&self, path: &str) -> Option<&EndfValue> {
        let mut current = self;
        for segment in path.split('/') {
            current = current.get(path_key(segment))?;
        }
        Some(current)
    }

    /// Set a value by path, creating intermediate dictionaries as needed.
    ///
    /// Returns `true` if the value was stored. Returns `false`, leaving
    /// `self` unchanged, if `self` or an existing value along the path is
    /// not a dictionary.
    pub fn set_path(&mut self, path: &str, value: EndfValue) -> bool {
        let mut segments = path.split('/');
        let last = segments.next_back().unwrap_or("");
        let mut current = self;
        // Intermediates are only created below dicts, so failing on an
        // existing non-dict happens before anything has been modified.
        for segment in segments {
            let EndfValue::Dict(d) = current else { return false };
            current = d.entry(path_key(segment)).or_insert_with(EndfValue::new_dict);
        }
        match current {
            EndfValue::Dict(d) => {
                d.insert(path_key(last), value);
                true
            }
            _ => false,
        }
    }
}

impl fmt::Display for EndfValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EndfValue::Int(v) => write!(f, "{}", v),
            EndfValue::Float(v) => write!(f, "{}", v),
            EndfValue::PreservedFloat(_, ref orig) => write!(f, "{}", orig),
            EndfValue::Str(s) => write!(f, "\"{}\"", s),
            EndfValue::Dict(d) => write!(f, "{{dict with {} entries}}", d.len()),
            EndfValue::List(l) => write!(f, "[list with {} entries]", l.len()),
        }
    }
}

impl From<i64> for EndfValue {
    fn from(v: i64) -> Self { EndfValue::Int(v) }
}

impl From<i32> for EndfValue {
    fn from(v: i32) -> Self { EndfValue::Int(v as i64) }
}

impl From<f64> for EndfValue {
    fn from(v: f64) -> Self { EndfValue::Float(v) }
}

impl From<String> for EndfValue {
    fn from(v: String) -> Self { EndfValue::Str(v) }
}

impl From<&str> for EndfValue {
    fn from(v: &str) -> Self { EndfValue::Str(v.to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ----- EndfKey -----

    #[test]
    fn key_from_conversions() {
        assert_eq!(EndfKey::from(5i64), EndfKey::Int(5));
        assert_eq!(EndfKey::from(-7i32), EndfKey::Int(-7));
        assert_eq!(EndfKey::from("ZA"), EndfKey::Str("ZA".into()));
        assert_eq!(EndfKey::from(String::from("AWR")), EndfKey::Str("AWR".into()));
    }

    #[test]
    fn key_int_and_str_are_distinct() {
        assert_ne!(EndfKey::Int(1), EndfKey::Str("1".into()));
    }

    #[test]
    fn key_display() {
        assert_eq!(EndfKey::Int(451).to_string(), "451");
        assert_eq!(EndfKey::Int(-3).to_string(), "-3");
        assert_eq!(EndfKey::Str("xstable".into()).to_string(), "xstable");
    }

    #[test]
    fn key_serializes_with_type_prefix() {
        assert_eq!(serde_json::to_string(&EndfKey::Int(42)).unwrap(), "\"i:42\"");
        assert_eq!(serde_json::to_string(&EndfKey::Int(-1)).unwrap(), "\"i:-1\"");
        assert_eq!(serde_json::to_string(&EndfKey::Str("ZA".into())).unwrap(), "\"s:ZA\"");
    }

    #[test]
    fn key_deserializes_from_prefixed_string() {
        let k: EndfKey = serde_json::from_str("\"i:42\"").unwrap();
        assert_eq!(k, EndfKey::Int(42));
        let k: EndfKey = serde_json::from_str("\"i:-9\"").unwrap();
        assert_eq!(k, EndfKey::Int(-9));
        let k: EndfKey = serde_json::from_str("\"s:ZA\"").unwrap();
        assert_eq!(k, EndfKey::Str("ZA".into()));
    }

    #[test]
    fn key_deserialize_empty_and_nested_prefix_strings() {
        let k: EndfKey = serde_json::from_str("\"s:\"").unwrap();
        assert_eq!(k, EndfKey::Str(String::new()));
        // Only the first prefix is stripped.
        let k: EndfKey = serde_json::from_str("\"s:i:5\"").unwrap();
        assert_eq!(k, EndfKey::Str("i:5".into()));
    }

    #[test]
    fn key_deserialize_rejects_bad_encodings() {
        assert!(serde_json::from_str::<EndfKey>("\"i:abc\"").is_err());
        assert!(serde_json::from_str::<EndfKey>("\"i:\"").is_err());
        assert!(serde_json::from_str::<EndfKey>("\"x:1\"").is_err());
        assert!(serde_json::from_str::<EndfKey>("\"ZA\"").is_err());
        assert!(serde_json::from_str::<EndfKey>("42").is_err());
    }

    #[test]
    fn key_serde_roundtrip_extremes() {
        for k in [EndfKey::Int(i64::MIN), EndfKey::Int(i64::MAX), EndfKey::Str("a b/c".into())] {
            let s = serde_json::to_string(&k).unwrap();
            assert_eq!(serde_json::from_str::<EndfKey>(&s).unwrap(), k);
        }
    }

    // ----- EndfValue constructors and conversions -----

    #[test]
    fn new_dict_and_new_list_are_empty() {
        let d = EndfValue::new_dict();
        assert!(d.is_dict() && !d.is_list());
        assert!(d.as_dict().unwrap().is_empty());
        let l = EndfValue::new_list();
        assert!(l.is_list() && !l.is_dict());
        assert!(l.as_list().unwrap().is_empty());
    }

    #[test]
    fn from_f64_keeps_integers_as_int() {
        assert!(matches!(EndfValue::from_f64(3.0), EndfValue::Int(3)));
        assert!(matches!(EndfValue::from_f64(-0.0), EndfValue::Int(0)));
        assert!(matches!(EndfValue::from_f64(-12.0), EndfValue::Int(-12)));
    }

    #[test]
    fn from_f64_keeps_non_integers_and_non_finite_as_float() {
        assert!(matches!(EndfValue::from_f64(2.5), EndfValue::Float(v) if v == 2.5));
        assert!(matches!(EndfValue::from_f64(f64::INFINITY), EndfValue::Float(v) if v.is_infinite()));
        assert!(matches!(EndfValue::from_f64(f64::NAN), EndfValue::Float(v) if v.is_nan()));
        assert!(matches!(EndfValue::from_f64(1e300), EndfValue::Float(_)));
    }

    #[test]
    fn from_impls() {
        assert!(matches!(EndfValue::from(7i64), EndfValue::Int(7)));
        assert!(matches!(EndfValue::from(7i32), EndfValue::Int(7)));
        // From<f64> does not coerce to Int, unlike from_f64.
        assert!(matches!(EndfValue::from(7.0f64), EndfValue::Float(v) if v == 7.0));
        assert!(matches!(EndfValue::from("abc"), EndfValue::Str(ref s) if s == "abc"));
        assert!(matches!(EndfValue::from(String::from("x")), EndfValue::Str(ref s) if s == "x"));
    }

    #[test]
    fn as_int_variants() {
        assert_eq!(EndfValue::Int(5).as_int(), Some(5));
        assert_eq!(EndfValue::Float(5.0).as_int(), Some(5));
        assert_eq!(EndfValue::Float(5.5).as_int(), None);
        assert_eq!(EndfValue::Float(f64::NAN).as_int(), None);
        assert_eq!(EndfValue::Float(1e300).as_int(), None);
        assert_eq!(EndfValue::PreservedFloat(4.0, "4.0".into()).as_int(), Some(4));
        assert_eq!(EndfValue::PreservedFloat(4.25, "4.25".into()).as_int(), None);
        assert_eq!(EndfValue::Str("5".into()).as_int(), None);
        assert_eq!(EndfValue::new_dict().as_int(), None);
        assert_eq!(EndfValue::new_list().as_int(), None);
    }

    #[test]
    fn as_float_variants() {
        assert_eq!(EndfValue::Float(1.5).as_float(), Some(1.5));
        assert_eq!(EndfValue::Int(-2).as_float(), Some(-2.0));
        assert_eq!(EndfValue::PreservedFloat(1.25, "1.25+0".into()).as_float(), Some(1.25));
        assert_eq!(EndfValue::Str("1.5".into()).as_float(), None);
        assert_eq!(EndfValue::new_dict().as_float(), None);
    }

    #[test]
    fn as_str_variants() {
        assert_eq!(EndfValue::Str("hi".into()).as_str(), Some("hi"));
        assert_eq!(EndfValue::Int(1).as_str(), None);
        // A preserved float's original string is not exposed via as_str.
        assert_eq!(EndfValue::PreservedFloat(1.0, "1.0".into()).as_str(), None);
    }

    #[test]
    fn container_accessors_on_wrong_type_return_none() {
        let mut v = EndfValue::Int(1);
        assert!(v.as_dict().is_none());
        assert!(v.as_dict_mut().is_none());
        assert!(v.as_list().is_none());
        assert!(v.as_list_mut().is_none());
        assert!(v.get("a").is_none());
        assert!(v.get_mut("a").is_none());
        assert!(!v.contains_key("a"));
    }

    #[test]
    fn insert_on_non_dict_is_noop() {
        let mut v = EndfValue::Int(1);
        v.insert("a", EndfValue::Int(2));
        assert!(matches!(v, EndfValue::Int(1)));
        let mut l = EndfValue::new_list();
        l.insert("a", EndfValue::Int(2));
        assert!(l.as_list().unwrap().is_empty());
    }

    #[test]
    fn dict_insert_get_overwrite_preserves_order() {
        let mut d = EndfValue::new_dict();
        d.insert("b", EndfValue::Int(1));
        d.insert(3i64, EndfValue::Int(2));
        d.insert("a", EndfValue::Int(3));
        d.insert("b", EndfValue::Int(10)); // overwrite keeps position
        let keys: Vec<_> = d.as_dict().unwrap().keys().cloned().collect();
        assert_eq!(keys, vec![EndfKey::from("b"), EndfKey::Int(3), EndfKey::from("a")]);
        assert_eq!(d.get("b").unwrap().as_int(), Some(10));
        assert_eq!(d.get(3i64).unwrap().as_int(), Some(2));
        assert_eq!(d.get(3i32).unwrap().as_int(), Some(2));
        assert!(d.get("3").is_none(), "string key must not match int key");
        assert!(d.contains_key("a"));
        assert!(!d.contains_key("z"));
    }

    #[test]
    fn get_mut_modifies_in_place() {
        let mut d = EndfValue::new_dict();
        d.insert("x", EndfValue::Int(1));
        *d.get_mut("x").unwrap() = EndfValue::Float(2.5);
        assert_eq!(d.get("x").unwrap().as_float(), Some(2.5));
    }

    #[test]
    fn list_mut_access() {
        let mut l = EndfValue::new_list();
        l.as_list_mut().unwrap().push(Some(EndfValue::Int(1)));
        l.as_list_mut().unwrap().push(None);
        let items = l.as_list().unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[1].is_none());
    }

    // ----- paths -----

    #[test]
    fn get_path_mixed_keys() {
        let mut root = EndfValue::new_dict();
        root.set_path("3/1/QM", EndfValue::Float(-1.5));
        assert_eq!(root.get_path("3/1/QM").unwrap().as_float(), Some(-1.5));
        // Integer-looking segments become Int keys.
        assert!(root.get(3i64).is_some());
        assert!(root.get("3").is_none());
        assert!(root.get_path("3/2/QM").is_none());
        assert!(root.get_path("3/1/QM/deeper").is_none());
    }

    #[test]
    fn get_path_negative_segment_is_int_key() {
        let mut root = EndfValue::new_dict();
        root.insert(-1i64, EndfValue::Int(9));
        assert_eq!(root.get_path("-1").unwrap().as_int(), Some(9));
    }

    #[test]
    fn set_path_single_segment() {
        let mut root = EndfValue::new_dict();
        root.set_path("ZA", EndfValue::Float(26056.0));
        assert_eq!(root.get("ZA").unwrap().as_float(), Some(26056.0));
    }

    #[test]
    fn set_path_overwrites_and_keeps_siblings() {
        let mut root = EndfValue::new_dict();
        root.set_path("a/b", EndfValue::Int(1));
        root.set_path("a/c", EndfValue::Int(2));
        root.set_path("a/b", EndfValue::Int(3));
        assert_eq!(root.get_path("a/b").unwrap().as_int(), Some(3));
        assert_eq!(root.get_path("a/c").unwrap().as_int(), Some(2));
        assert_eq!(root.get("a").unwrap().as_dict().unwrap().len(), 2);
    }

    // ----- Display -----

    #[test]
    fn display_formats() {
        assert_eq!(EndfValue::Int(-4).to_string(), "-4");
        assert_eq!(EndfValue::Float(1.5).to_string(), "1.5");
        assert_eq!(EndfValue::PreservedFloat(1.5, " 1.500000+0".into()).to_string(), " 1.500000+0");
        assert_eq!(EndfValue::Str("abc".into()).to_string(), "\"abc\"");
        let mut d = EndfValue::new_dict();
        d.insert("a", EndfValue::Int(1));
        d.insert("b", EndfValue::Int(2));
        assert_eq!(d.to_string(), "{dict with 2 entries}");
        let l = EndfValue::List(vec![None, Some(EndfValue::Int(1)), None]);
        assert_eq!(l.to_string(), "[list with 3 entries]");
    }

    // ----- serde (tagged) roundtrip -----

    #[test]
    fn serde_roundtrip_preserves_variants() {
        let mut inner = EndfValue::new_dict();
        inner.insert(1i64, EndfValue::PreservedFloat(2.0, " 2.000000+0".into()));
        inner.insert("s", EndfValue::Str("text".into()));
        let mut root = EndfValue::new_dict();
        root.insert("inner", inner);
        root.insert(
            "list",
            EndfValue::List(vec![Some(EndfValue::Int(1)), None, Some(EndfValue::Float(0.5))]),
        );

        let json = serde_json::to_string(&root).unwrap();
        let back: EndfValue = serde_json::from_str(&json).unwrap();

        match back.get_path("inner/1").unwrap() {
            EndfValue::PreservedFloat(v, s) => {
                assert_eq!(*v, 2.0);
                assert_eq!(s, " 2.000000+0");
            }
            other => panic!("expected PreservedFloat, got {:?}", other),
        }
        assert_eq!(back.get_path("inner/s").unwrap().as_str(), Some("text"));
        let list = back.get("list").unwrap().as_list().unwrap();
        assert!(matches!(list[0], Some(EndfValue::Int(1))));
        assert!(list[1].is_none());
        assert!(matches!(list[2], Some(EndfValue::Float(v)) if v == 0.5));
        // Int keys survive as Int keys.
        assert!(back.get("inner").unwrap().get(1i64).is_some());
    }

    #[test]
    fn set_path_through_scalar_returns_false_and_changes_nothing() {
        let mut v = EndfValue::new_dict();
        v.insert("a", EndfValue::Int(1));
        assert!(!v.set_path("a/b/c", EndfValue::Int(2)));
        assert!(!v.set_path("a/b", EndfValue::Int(2)));
        assert!(matches!(v.get("a"), Some(EndfValue::Int(1))));
        assert_eq!(v.as_dict().unwrap().len(), 1);
    }

    #[test]
    fn set_path_on_non_dict_root_returns_false() {
        let mut v = EndfValue::Int(1);
        assert!(!v.set_path("a", EndfValue::Int(2)));
        let mut l = EndfValue::new_list();
        assert!(!l.set_path("0/a", EndfValue::Int(2)));
        assert!(l.as_list().unwrap().is_empty());
    }

    #[test]
    fn set_path_reports_success() {
        let mut v = EndfValue::new_dict();
        assert!(v.set_path("3/1/QM", EndfValue::Int(1)));
        assert!(v.set_path("3/1/QM", EndfValue::Int(2)), "overwrite succeeds");
        assert!(v.set_path("", EndfValue::Int(3)), "empty path sets the \"\" key");
        assert!(v.get("").is_some());
    }

    #[test]
    fn list_position_rejects_negative() {
        assert_eq!(list_position(0).unwrap(), 0);
        assert_eq!(list_position(7).unwrap(), 7);
        let err = list_position(-1).unwrap_err();
        assert!(matches!(err, EndfError::NegativeIndex { index: -1 }));
        assert_eq!(err.to_string(), "negative array index -1 cannot be stored in a list");
    }
}
