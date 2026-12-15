//! Floating-point values that can keep their original ENDF field string.

use std::fmt;

/// A floating-point value that optionally preserves the original ENDF field string.
#[derive(Clone, Debug)]
pub struct EndfFloat {
    value: f64,
    orig_str: Option<String>,
}

impl EndfFloat {
    pub fn new(value: f64, orig_str: Option<String>) -> Self {
        Self { value, orig_str }
    }

    pub fn from_value(value: f64) -> Self {
        Self {
            value,
            orig_str: None,
        }
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn original_string(&self) -> Option<&str> {
        self.orig_str.as_deref()
    }
}

impl From<f64> for EndfFloat {
    fn from(v: f64) -> Self {
        Self::from_value(v)
    }
}

impl From<EndfFloat> for f64 {
    fn from(ef: EndfFloat) -> f64 {
        ef.value
    }
}

impl PartialEq for EndfFloat {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl PartialEq<f64> for EndfFloat {
    fn eq(&self, other: &f64) -> bool {
        self.value == *other
    }
}

impl PartialOrd for EndfFloat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        self.value.partial_cmp(&other.value)
    }
}

impl PartialOrd<f64> for EndfFloat {
    fn partial_cmp(&self, other: &f64) -> Option<std::cmp::Ordering> {
        self.value.partial_cmp(other)
    }
}

impl fmt::Display for EndfFloat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(ref s) = self.orig_str {
            write!(f, "{}", s)
        } else {
            write!(f, "{}", self.value)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn constructors_and_accessors() {
        let a = EndfFloat::new(1.5, Some(" 1.500000+0".into()));
        assert_eq!(a.value(), 1.5);
        assert_eq!(a.original_string(), Some(" 1.500000+0"));

        let b = EndfFloat::from_value(2.0);
        assert_eq!(b.value(), 2.0);
        assert_eq!(b.original_string(), None);

        let c: EndfFloat = 3.0.into();
        assert_eq!(c.value(), 3.0);
        assert!(c.original_string().is_none());

        let f: f64 = EndfFloat::new(4.5, Some("4.5".into())).into();
        assert_eq!(f, 4.5);
    }

    #[test]
    fn equality_ignores_original_string() {
        let a = EndfFloat::new(1.0, Some("1.0".into()));
        let b = EndfFloat::new(1.0, Some(" 1.000000+0".into()));
        let c = EndfFloat::from_value(1.0);
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert_ne!(a, EndfFloat::from_value(1.0000001));
        assert_eq!(a, 1.0);
        assert!(a != 2.0);
    }

    #[test]
    fn nan_is_not_equal_to_itself() {
        let n = EndfFloat::from_value(f64::NAN);
        assert_ne!(n.clone(), n);
        assert_eq!(n.partial_cmp(&n), None);
    }

    #[test]
    fn ordering() {
        let a = EndfFloat::from_value(1.0);
        let b = EndfFloat::from_value(2.0);
        assert!(a < b);
        assert!(b > a);
        assert_eq!(a.partial_cmp(&a.clone()), Some(Ordering::Equal));
        assert!(a < 1.5);
        assert!(b > 1.5);
        assert_eq!(a.partial_cmp(&f64::NAN), None);
    }

    #[test]
    fn display_prefers_original_string() {
        assert_eq!(EndfFloat::new(1.5, Some(" 1.5-0".into())).to_string(), " 1.5-0");
        assert_eq!(EndfFloat::from_value(1.5).to_string(), "1.5");
        assert_eq!(EndfFloat::from_value(-0.25).to_string(), "-0.25");
    }
}
