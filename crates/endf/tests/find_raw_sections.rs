//! Report sections that cannot be parsed with a recipe and are kept as raw
//! text, across every sublibrary. Needs library data; see
//! `tests/common/mod.rs`.

mod common;

use std::collections::BTreeMap;
use std::sync::Mutex;

/// MF numbers without a recipe yet: MF26 (electro-atomic angle/energy
/// distributions) and MF28 (atomic relaxation).
const NO_RECIPE_MF: &[i64] = &[26, 28];

#[test]
#[ignore = "needs ENDF/B data: set ENDF_DIR"]
fn find_raw_mfmt_sections() {
    let parser = common::library_parser(true, false);
    let raw: Mutex<BTreeMap<(i64, i64), Vec<String>>> = Mutex::new(BTreeMap::new());
    let mut total = 0;
    for dir in common::sublibraries() {
        let files = common::endf_files(&dir);
        total += files.len();
        let problems = common::check_files(&files, |path, text| {
            let data = match parser.parse(text) {
                Ok(d) => d,
                Err(e) => return Some(format!("parse: {}", e)),
            };
            let mut raw = raw.lock().unwrap();
            for key in common::raw_sections(&data) {
                raw.entry(key).or_default().push(path.to_string());
            }
            None
        });
        common::assert_no_problems(&dir.display().to_string(), files.len(), &problems);
    }

    let raw = raw.into_inner().unwrap();
    println!("\nRaw (recipe-less) MF/MT sections in {} files:\n", total);
    println!("{:<6} {:<6} {:<8} Example files", "MF", "MT", "Count");
    for ((mf, mt), files) in &raw {
        let examples: Vec<&str> = files.iter().take(3).map(String::as_str).collect();
        println!("{:<6} {:<6} {:<8} {}", mf, mt, files.len(), examples.join(", "));
    }
    let unexpected: Vec<_> = raw.keys().filter(|(mf, _)| !NO_RECIPE_MF.contains(mf)).collect();
    assert!(unexpected.is_empty(), "sections that should parse but are raw: {:?}", unexpected);
}
