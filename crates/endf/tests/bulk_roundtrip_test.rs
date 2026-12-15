//! Roundtrip every file of the ENDF/B-VIII.1 library: parse, write, parse
//! again, and compare. Needs library data; see `tests/common/mod.rs`.
//!
//! Run in release mode; a full pass takes a few minutes:
//! `ENDF_DIR=... cargo test --release --test bulk_roundtrip_test -- --ignored`

mod common;

use common::Floats;
use endf::value::{EndfKey, EndfValue};

/// MF numbers without a recipe yet; their sections are kept as raw text.
const NO_RECIPE_MF: &[i64] = &[26, 28];

/// Roundtrip all files of every sublibrary. With `preserve`, the original
/// number strings are written back and values must match exactly;
/// otherwise floats may change only by the rounding to 11 characters.
fn roundtrip_library(preserve: bool) {
    let parser = common::library_parser(true, preserve);
    let floats = if preserve { Floats::Exact } else { Floats::AsWritten };
    let mut total = 0;
    let mut problems = Vec::new();
    for dir in common::sublibraries() {
        let files = common::endf_files(&dir);
        total += files.len();
        let lib = dir.file_name().unwrap().to_string_lossy().into_owned();
        let found = common::check_files(&files, |_, text| {
            let first = match parser.parse(text) {
                Ok(d) => d,
                Err(e) => return Some(format!("parse: {}", e)),
            };
            let raw: Vec<_> = common::raw_sections(&first)
                .into_iter()
                .filter(|(mf, _)| !NO_RECIPE_MF.contains(mf))
                .collect();
            if !raw.is_empty() {
                return Some(format!("sections kept raw: {:?}", raw));
            }
            let written = match parser.write(&first) {
                Ok(w) => w,
                Err(e) => return Some(format!("write: {}", e)),
            };
            let second = match parser.parse(&written) {
                Ok(d) => d,
                Err(e) => return Some(format!("re-parse: {}", e)),
            };
            let diffs = common::compare(&first, &second, floats, 5);
            if diffs.is_empty() { None } else { Some(diffs.join("; ")) }
        });
        println!("{:32} {:5} files, {} failed", lib, files.len(), found.len());
        problems.extend(found.into_iter().map(|(f, p)| (format!("{}/{}", lib, f), p)));
    }
    common::assert_no_problems("library roundtrip", total, &problems);
}

#[test]
#[ignore = "needs ENDF/B data: set ENDF_DIR"]
fn bulk_roundtrip_all_endfb81() {
    roundtrip_library(false);
}

#[test]
#[ignore = "needs ENDF/B data: set ENDF_DIR"]
fn bulk_roundtrip_all_endfb81_preserved_values() {
    roundtrip_library(true);
}

/// MF2/MT151 (resonance parameters) has the most involved recipe. Written
/// on its own by a parser without `nofail`, it must come back unchanged.
#[test]
#[ignore = "needs ENDF/B data: set ENDF_DIR"]
fn mf2_mt151_written_alone_parses_back() {
    let dir = common::neutron_dir();
    let lenient = common::library_parser(true, false);
    let strict = common::library_parser(false, false);
    for name in ["n-014_Si_028.endf", "n-092_U_235.endf", "n-026_Fe_056.endf", "n-094_Pu_239.endf"] {
        let data = lenient.parse_file(&common::library_file(&dir, name)).unwrap();
        let mt151 = data.get_path("2/151").unwrap().clone();
        assert!(mt151.is_dict(), "{}: MF2/MT151 must parse", name);

        let mut mf2 = EndfValue::new_dict();
        mf2.insert(EndfKey::Int(151), mt151);
        let mut root = EndfValue::new_dict();
        root.insert(EndfKey::Int(2), mf2);
        let written = strict.write(&root).unwrap_or_else(|e| panic!("{}: write: {}", name, e));
        let back = strict.parse(&written).unwrap_or_else(|e| panic!("{}: re-parse: {}", name, e));

        let diffs = common::compare(&root, &back, Floats::AsWritten, 10);
        assert!(diffs.is_empty(), "{}: {:?}", name, diffs);
    }
}
