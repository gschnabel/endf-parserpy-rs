//! Shared helpers for tests that need real ENDF/B library files.
//!
//! These tests are `#[ignore]`d so that a plain `cargo test` needs no data.
//! Run them with:
//!
//! ```text
//! ENDF_DIR=/path/to/ENDF-B-VIII.1 cargo test --release -- --ignored
//! ```
//!
//! `ENDF_DIR` may point to the library root (containing sublibrary folders
//! such as `neutrons-version.VIII.1`) or directly to a folder of `.endf`
//! files. A run with `--ignored` but without `ENDF_DIR` fails rather than
//! passing silently.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// Root of the ENDF library from `ENDF_DIR`. Panics with instructions if the
/// variable is unset or does not name a directory.
pub fn endf_dir() -> PathBuf {
    let dir = std::env::var_os("ENDF_DIR").map(PathBuf::from).unwrap_or_else(|| {
        panic!("this test needs ENDF/B data: set ENDF_DIR to the library directory")
    });
    assert!(dir.is_dir(), "ENDF_DIR is not a directory: {}", dir.display());
    dir
}

/// Directory of the sublibrary whose folder name starts with `prefix`
/// (e.g. `"neutrons"` matches `neutrons-version.VIII.1`). If `ENDF_DIR`
/// itself contains `.endf` files, it is returned as is.
pub fn sublibrary(prefix: &str) -> PathBuf {
    let root = endf_dir();
    if !endf_files(&root).is_empty() {
        return root;
    }
    let mut matches: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix)))
        .collect();
    matches.sort();
    match matches.as_slice() {
        [one] => one.clone(),
        [] => panic!("no '{}*' sublibrary in {}", prefix, root.display()),
        many => panic!("several '{}*' sublibraries in {}: {:?}", prefix, root.display(), many),
    }
}

/// The neutron sublibrary.
pub fn neutron_dir() -> PathBuf {
    sublibrary("neutrons")
}

/// Path of a file in `dir`, which must exist.
pub fn library_file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    assert!(path.is_file(), "missing library file: {}", path.display());
    path
}

/// All `.endf` files in `dir`, sorted by name.
pub fn endf_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("endf"))
        .collect();
    files.sort();
    files
}

// ---------------------------------------------------------------------------
// Parsing, roundtrips and comparison
// ---------------------------------------------------------------------------

use endf::fortran::{f64_to_fortstr, fortstr_to_f64};
use endf::options::{ReadOpts, WriteOpts};
use endf::parser::EndfParser;
use endf::value::{EndfKey, EndfValue};

/// Parser that accepts the deviations from the format found in released
/// libraries (nonzero values in fields that should be zero, missing SEND
/// records, ...). `nofail` keeps sections that cannot be parsed as raw text.
pub fn library_parser(nofail: bool, preserve: bool) -> EndfParser {
    EndfParser::builder()
        .ignore_number_mismatch(true)
        .ignore_zero_mismatch(true)
        .ignore_varspec_mismatch(true)
        .ignore_send_records(true)
        .ignore_missing_tpid(true)
        .ignore_blank_lines(true)
        .nofail(nofail)
        .preserve_value_strings(preserve)
        .build()
        .expect("parser build failed")
}

/// How floats are compared.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Floats {
    /// The second value must equal the first, or the first written into an
    /// 11-character float field by the default writer and read back: the
    /// rounding the format forces, nothing more.
    AsWritten,
    /// Numerically equal, with integers matching exactly (used with
    /// `preserve_value_strings`).
    Exact,
}

fn as_written(x: f64) -> f64 {
    let s = f64_to_fortstr(x, &WriteOpts::default());
    fortstr_to_f64(&s, &ReadOpts::default()).unwrap()
}

/// Differences between two parsed trees, as readable paths. At most `limit`
/// are collected.
pub fn compare(a: &EndfValue, b: &EndfValue, floats: Floats, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    cmp(a, b, "", floats, limit, &mut out);
    out
}

fn cmp(a: &EndfValue, b: &EndfValue, path: &str, floats: Floats, limit: usize, out: &mut Vec<String>) {
    use EndfValue::*;
    if out.len() >= limit {
        return;
    }
    // Integers and floats are compared as numbers: the parser returns `Int`
    // for whole numbers read from float fields (`EndfValue::from_f64`), so
    // rounding a float to 11 characters can turn it into an `Int` and back.
    let number = |v: &EndfValue| match v {
        Int(i) => Some(*i as f64),
        Float(f) | PreservedFloat(f, _) => Some(*f),
        _ => None,
    };
    match (a, b) {
        (Int(x), Int(y)) if floats == Floats::Exact => {
            if x != y {
                out.push(format!("{}: {} != {}", path, x, y));
            }
        }
        (Str(x), Str(y)) => {
            if x.trim_end() != y.trim_end() {
                out.push(format!("{}: {:?} != {:?}", path, x, y));
            }
        }
        (Dict(x), Dict(y)) => {
            for (k, va) in x {
                match y.get(k) {
                    Some(vb) => cmp(va, vb, &format!("{}/{}", path, k), floats, limit, out),
                    None => out.push(format!("{}/{}: missing after roundtrip", path, k)),
                }
            }
            for k in y.keys().filter(|k| !x.contains_key(*k)) {
                out.push(format!("{}/{}: added by roundtrip", path, k));
            }
        }
        (List(x), List(y)) => {
            if x.len() != y.len() {
                out.push(format!("{}: length {} != {}", path, x.len(), y.len()));
            }
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                match (p, q) {
                    (Some(p), Some(q)) => cmp(p, q, &format!("{}[{}]", path, i), floats, limit, out),
                    (None, None) => {}
                    _ => out.push(format!("{}[{}]: hole differs", path, i)),
                }
            }
        }
        _ => match (number(a), number(b)) {
            // Integer fields are written exactly; float fields are rounded
            // to 11 characters. The tree does not record which kind of
            // field a value came from, so either outcome is accepted.
            (Some(x), Some(y)) => {
                let ok = y == x || (floats == Floats::AsWritten && y == as_written(x));
                if !ok {
                    out.push(format!("{}: {:?} became {:?}", path, a, b));
                }
            }
            _ => out.push(format!("{}: {:?} became {:?}", path, a, b)),
        },
    }
}

/// Parse `text`, write it, parse the result, and compare both parses.
/// Returns the differences, or an error describing the failing step.
pub fn roundtrip(parser: &EndfParser, text: &str, floats: Floats) -> Result<Vec<String>, String> {
    let first = parser.parse(text).map_err(|e| format!("parse: {}", e))?;
    let written = parser.write(&first).map_err(|e| format!("write: {}", e))?;
    let second = parser.parse(&written).map_err(|e| format!("re-parse: {}", e))?;
    Ok(compare(&first, &second, floats, 20))
}

/// `(MF, MT)` of every section kept as raw text (MF0, the tape header, is
/// not a material section and is skipped).
pub fn raw_sections(data: &EndfValue) -> Vec<(i64, i64)> {
    let mut raw = Vec::new();
    for (mf, mts) in data.as_dict().unwrap() {
        let (EndfKey::Int(mf), Some(mts)) = (mf, mts.as_dict()) else { continue };
        if *mf == 0 {
            continue;
        }
        for (mt, section) in mts {
            if let (EndfKey::Int(mt), EndfValue::Str(_)) = (mt, section) {
                raw.push((*mf, *mt));
            }
        }
    }
    raw
}

/// Call `f(file name, text)` for every file on a pool of threads and
/// collect `(file name, problem)` for each file where `f` reports one,
/// sorted by name. Files are read as text with CR removed.
pub fn check_files<F>(files: &[PathBuf], f: F) -> Vec<(String, String)>
where
    F: Fn(&str, &str) -> Option<String> + Sync,
{
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    // Some library files are ~100 MB of text; one scan at a time per test
    // binary, on a few threads, keeps memory use bounded.
    static ONE_SCAN_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_SCAN_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let next = AtomicUsize::new(0);
    let problems = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(4);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(path) = files.get(i) else { break };
                let text = std::fs::read_to_string(path).unwrap().replace('\r', "");
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if let Some(problem) = f(&name, &text) {
                    problems.lock().unwrap().push((name, problem));
                }
            });
        }
    });
    let mut problems = problems.into_inner().unwrap();
    problems.sort();
    problems
}

/// Panic with a readable list if `problems` is not empty.
pub fn assert_no_problems(what: &str, checked: usize, problems: &[(String, String)]) {
    if problems.is_empty() {
        println!("{}: all {} files ok", what, checked);
        return;
    }
    let list: Vec<String> = problems.iter().take(30).map(|(f, p)| format!("  {}: {}", f, p)).collect();
    panic!("{}: {} of {} files failed:\n{}", what, problems.len(), checked, list.join("\n"));
}

/// Every sublibrary directory under `ENDF_DIR`, sorted.
pub fn sublibraries() -> Vec<PathBuf> {
    let root = endf_dir();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir() && !endf_files(p).is_empty())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "no sublibraries with .endf files in {}", root.display());
    dirs
}
