//! Roundtrip a real ENDF/B-VIII.1 evaluation (Cu-63): parse, write, parse
//! again, and compare. Needs library data; see `tests/common/mod.rs`.

mod common;

use common::Floats;

#[test]
#[ignore = "needs ENDF/B data: set ENDF_DIR"]
fn test_roundtrip_cu63() {
    let path = common::library_file(&common::neutron_dir(), "n-029_Cu_063.endf");
    let text = std::fs::read_to_string(path).unwrap();

    // Default writing: floats are rounded to what fits in 11 characters,
    // everything else is unchanged.
    let diffs = common::roundtrip(&common::library_parser(false, false), &text, Floats::AsWritten).unwrap();
    assert!(diffs.is_empty(), "roundtrip changed data:\n{}", diffs.join("\n"));

    // With preserve_value_strings the original number strings are written
    // back, so every value is reproduced exactly.
    let diffs = common::roundtrip(&common::library_parser(false, true), &text, Floats::Exact).unwrap();
    assert!(diffs.is_empty(), "preserving roundtrip changed data:\n{}", diffs.join("\n"));
}

/// Default writing does lose digits: Cu-63 stores some values with 9
/// significant digits (e.g. ` .179309325` in MF3/MT4), the writer uses 7.
/// This guards against the comparison above silently accepting any change.
#[test]
#[ignore = "needs ENDF/B data: set ENDF_DIR"]
fn test_roundtrip_cu63_detects_rounding_without_preserve() {
    let path = common::library_file(&common::neutron_dir(), "n-029_Cu_063.endf");
    let text = std::fs::read_to_string(path).unwrap();
    let diffs = common::roundtrip(&common::library_parser(false, false), &text, Floats::Exact).unwrap();
    assert!(diffs.iter().any(|d| d.starts_with("/3/4/xstable/xs")), "{:?}", diffs);
}
