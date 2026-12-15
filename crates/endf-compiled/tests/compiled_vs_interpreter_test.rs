//! Checks the generated (compiled) parser against the recipe interpreter on
//! small synthetic ENDF files built in memory. No external data is needed.
//!
//! The synthetic sections are chosen to exercise the main recipe features:
//! HEAD/CONT/TEXT/DIR records, `for` loops (MF1/MT451), `if/elif` branches
//! (MF1/MT452), nested indexed LIST records (MF7/MT451) and TAB1 (MF3).

use endf::options::{ArrayType, ParseOpts, ReadOpts, WriteOpts};
use endf::parser::EndfParser;
use endf::records::{
    write_cont, write_dir, write_endf_numbers, write_fend, write_mend, write_send, write_tend,
    write_text, ContRecord, CtrlRecord, DirRecord, TextRecord,
};
use endf::sections::split_sections;
use endf::value::{EndfKey, EndfValue};
use std::collections::BTreeMap;

const MAT: i32 = 2631;

// ---------------------------------------------------------------------------
// Synthetic ENDF text construction
// ---------------------------------------------------------------------------

fn wo() -> WriteOpts {
    WriteOpts { include_linenum: false, ..WriteOpts::default() }
}

fn ctrl(mf: i32, mt: i32) -> CtrlRecord {
    CtrlRecord { mat: MAT, mf, mt }
}

fn cont(mf: i32, mt: i32, c1: f64, c2: f64, l1: i64, l2: i64, n1: i64, n2: i64) -> String {
    write_cont(&ContRecord { c1, c2, l1, l2, n1, n2 }, &ctrl(mf, mt), &wo())
}

fn text(mf: i32, mt: i32, s: &str) -> String {
    write_text(&TextRecord { text: s.to_string() }, &ctrl(mf, mt), &wo())
}

fn nums(mf: i32, mt: i32, vals: &[f64], as_int: bool) -> Vec<String> {
    write_endf_numbers(vals, &ctrl(mf, mt), as_int, &wo())
}

/// TAB1: CONT header + interpolation pairs + x/y pairs.
fn tab1(
    mf: i32, mt: i32, c1: f64, c2: f64, l1: i64, l2: i64,
    nbt_int: &[(i64, i64)], xy: &[(f64, f64)],
) -> Vec<String> {
    let mut out = vec![cont(mf, mt, c1, c2, l1, l2, nbt_int.len() as i64, xy.len() as i64)];
    let interp: Vec<f64> = nbt_int.iter().flat_map(|(a, b)| [*a as f64, *b as f64]).collect();
    out.extend(nums(mf, mt, &interp, true));
    let data: Vec<f64> = xy.iter().flat_map(|(a, b)| [*a, *b]).collect();
    out.extend(nums(mf, mt, &data, false));
    out
}

fn mf1_mt451() -> Vec<String> {
    let (mf, mt) = (1, 451);
    let mut l = vec![
        cont(mf, mt, 26056.0, 55.454, 1, 0, 0, 1),
        cont(mf, mt, 0.0, 0.0, 0, 0, 0, 6),
        cont(mf, mt, 1.0, 2.0e7, 0, 0, 10, 8),
        cont(mf, mt, 0.0, 0.0, 0, 0, 7, 2), // NWD = 5 + 2 descriptions, NXC = 2
    ];
    // ZSYMAM{11}, ALAB{11}, EDATE{10}, {1}, AUTH{33}
    l.push(text(mf, mt, &format!("{:<11}{:<11}{:<10} {:<33}", " 26-Fe- 56", "UNITTEST", "EVAL-DEC26", "A. Tester")));
    // {1}, REF{21}, DDATE{10}, {1}, RDATE{10}, {12}, ENDATE{8}, {3}
    l.push(text(mf, mt, &format!(" {:<21}{:<10} {:<10}{:12}{:<8}   ", "REF-1", "DIST-DEC26", "REV1-DEC26", "", "20261209")));
    l.push(text(mf, mt, "----SYNTHETIC LIBRARY"));
    l.push(text(mf, mt, "-----INCIDENT NEUTRON DATA"));
    l.push(text(mf, mt, "------ENDF-6 FORMAT"));
    l.push(text(mf, mt, "Synthetic description line one."));
    l.push(text(mf, mt, "Synthetic description line two."));
    l.push(write_dir(&DirRecord { l1: 1, l2: 451, n1: 13, n2: 0 }, &ctrl(mf, mt), &wo()));
    l.push(write_dir(&DirRecord { l1: 3, l2: 1, n1: 4, n2: 0 }, &ctrl(mf, mt), &wo()));
    l
}

fn mf1_mt452_lnu1() -> Vec<String> {
    let (mf, mt) = (1, 452);
    let mut l = vec![cont(mf, mt, 26056.0, 55.454, 0, 1, 0, 0)];
    l.push(cont(mf, mt, 0.0, 0.0, 0, 0, 3, 0));
    l.extend(nums(mf, mt, &[2.5, 0.125, -1.5e-3], false));
    l
}

fn mf1_mt452_lnu2() -> Vec<String> {
    let (mf, mt) = (1, 452);
    let mut l = vec![cont(mf, mt, 26056.0, 55.454, 0, 2, 0, 0)];
    l.extend(tab1(mf, mt, 0.0, 0.0, 0, 0, &[(3, 2)], &[(1e-5, 2.4), (1e6, 2.5), (2e7, 4.0)]));
    l
}

fn mf3(mt: i32, xy: &[(f64, f64)]) -> Vec<String> {
    let mut l = vec![cont(3, mt, 26056.0, 55.454, 0, 0, 0, 0)];
    l.extend(tab1(3, mt, -8.5e5, -8.5e5, 0, 0, &[(xy.len() as i64, 2)], xy));
    l
}

fn mf7_mt451() -> Vec<String> {
    let (mf, mt) = (7, 451);
    let mut l = vec![cont(mf, mt, 26056.0, 55.454, 2, 0, 0, 0)]; // NA = 2
    // atom 1: NI = 1; atom 2: NI = 2
    for ni in [1i64, 2] {
        l.push(cont(mf, mt, 0.0, 0.0, 1, 0, 6 * ni, ni));
        let mut vals = Vec::new();
        for j in 0..ni {
            vals.extend([26056.0 + j as f64, 0.0, 1.0 / ni as f64, 55.454, 11.2, 0.0]);
        }
        l.extend(nums(mf, mt, &vals, false));
    }
    l
}

/// Assemble a complete tape from (mf, mt, lines) sections in MF/MT order.
fn tape(sections: Vec<(i32, i32, Vec<String>)>) -> String {
    let o = wo();
    let mut out = vec![format!("{:<66}{:>4}{:>2}{:>3}", "SYNTHETIC TAPE", 1, 0, 0)];
    let mut by_mf: BTreeMap<i32, Vec<(i32, Vec<String>)>> = BTreeMap::new();
    for (mf, mt, lines) in sections {
        by_mf.entry(mf).or_default().push((mt, lines));
    }
    for (mf, mut mts) in by_mf {
        mts.sort_by_key(|(mt, _)| *mt);
        for (_, lines) in mts {
            out.extend(lines);
            out.push(write_send(MAT, mf, &o));
        }
        out.push(write_fend(MAT, &o));
    }
    out.push(write_mend(&o));
    out.push(write_tend(&o));
    out.join("\n")
}

fn full_tape() -> String {
    tape(vec![
        (1, 451, mf1_mt451()),
        (1, 452, mf1_mt452_lnu1()),
        (3, 1, mf3(1, &[(1e-5, 10.0), (1e6, 5.5), (2e7, 3.25)])),
        (3, 102, mf3(102, &[(1e-5, 0.5), (2e7, 1e-4)])),
        (7, 451, mf7_mt451()),
    ])
}

// ---------------------------------------------------------------------------
// Comparison helpers
// ---------------------------------------------------------------------------

fn num(v: &EndfValue) -> Option<f64> {
    match v {
        EndfValue::Int(i) => Some(*i as f64),
        EndfValue::Float(f) | EndfValue::PreservedFloat(f, _) => Some(*f),
        _ => None,
    }
}

/// Structural comparison. Numbers compare by value (Int vs Float is
/// tolerated, as in `verify_equivalence`), strings exactly.
fn diff(a: &EndfValue, b: &EndfValue, path: &str, out: &mut Vec<String>) {
    match (a, b) {
        (EndfValue::Str(x), EndfValue::Str(y)) => {
            if x != y {
                out.push(format!("{}: {:?} != {:?}", path, x, y));
            }
        }
        (EndfValue::Dict(da), EndfValue::Dict(db)) => {
            for (k, va) in da {
                match db.get(k) {
                    Some(vb) => diff(va, vb, &format!("{}/{}", path, k), out),
                    None => out.push(format!("{}/{}: missing on right", path, k)),
                }
            }
            for k in db.keys().filter(|k| !da.contains_key(*k)) {
                out.push(format!("{}/{}: missing on left", path, k));
            }
        }
        (EndfValue::List(la), EndfValue::List(lb)) => {
            if la.len() != lb.len() {
                out.push(format!("{}: list len {} != {}", path, la.len(), lb.len()));
            }
            for (i, (x, y)) in la.iter().zip(lb.iter()).enumerate() {
                match (x, y) {
                    (Some(x), Some(y)) => diff(x, y, &format!("{}[{}]", path, i), out),
                    (None, None) => {}
                    _ => out.push(format!("{}[{}]: gap mismatch", path, i)),
                }
            }
        }
        _ => match (num(a), num(b)) {
            (Some(x), Some(y)) if x == y => {}
            _ => out.push(format!("{}: {:?} != {:?}", path, a, b)),
        },
    }
}

fn assert_same(a: &EndfValue, b: &EndfValue, what: &str) {
    let mut d = Vec::new();
    diff(a, b, "", &mut d);
    assert!(d.is_empty(), "{} differ:\n{}", what, d.join("\n"));
}

fn sections_of(text: &str) -> BTreeMap<i32, BTreeMap<i32, Vec<String>>> {
    let lines: Vec<&str> = text.lines().collect();
    split_sections(&lines, &ReadOpts::default()).unwrap()
}

/// Parse every section with both backends and compare.
fn check_equivalent(text: &str, read_opts: &ReadOpts, parse_opts: &ParseOpts, interp: &EndfParser) {
    let interp_data = interp.parse(text).unwrap();
    let mut checked = 0;
    for (mf, mts) in sections_of(text) {
        for (mt, lines) in mts {
            if mf == 0 {
                continue;
            }
            let compiled = endf_compiled::parse_section(mf, mt, &lines, read_opts, parse_opts)
                .unwrap_or_else(|e| panic!("compiled MF{}/MT{} failed: {}", mf, mt, e));
            let interpreted = interp_data.get(mf as i64).and_then(|d| d.get(mt as i64)).unwrap();
            assert!(interpreted.is_dict(), "interpreter left MF{}/MT{} unparsed", mf, mt);
            assert_same(interpreted, &compiled, &format!("MF{}/MT{}", mf, mt));
            checked += 1;
        }
    }
    assert!(checked > 0);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn synthetic_tape_is_valid_for_interpreter() {
    let p = EndfParser::new().unwrap();
    let data = p.parse(&full_tape()).unwrap();
    for path in ["1/451", "1/452", "3/1", "3/102", "7/451"] {
        assert!(data.get_path(path).unwrap().is_dict(), "{} not parsed", path);
    }
    assert_eq!(data.get_path("1/451/NWD").unwrap().as_int(), Some(7));
    assert_eq!(data.get_path("1/451/DESCRIPTION/1").unwrap().as_str().unwrap().trim_end(),
               "Synthetic description line one.");
}

#[test]
fn compiled_matches_interpreter_dict_mode() {
    let p = EndfParser::new().unwrap();
    check_equivalent(&full_tape(), &ReadOpts::default(), &ParseOpts::default(), &p);
}

#[test]
fn compiled_matches_interpreter_list_mode_loops_and_tab1() {
    // Sections whose indexed variables come from `for` loops and TAB1 only.
    let text = tape(vec![
        (1, 451, mf1_mt451()),
        (3, 1, mf3(1, &[(1e-5, 10.0), (1e6, 5.5), (2e7, 3.25)])),
    ]);
    let p = EndfParser::builder().array_type(ArrayType::List).build().unwrap();
    let po = ParseOpts { array_type: ArrayType::List, ..ParseOpts::default() };
    check_equivalent(&text, &ReadOpts::default(), &po, &p);
}

/// Includes indexed variables filled by LIST records (`C` in MF1/MT452,
/// `ZAI` in MF7/MT451), which must be lists in both backends.
#[test]
fn compiled_matches_interpreter_list_mode() {
    let p = EndfParser::builder().array_type(ArrayType::List).build().unwrap();
    let po = ParseOpts { array_type: ArrayType::List, ..ParseOpts::default() };
    check_equivalent(&full_tape(), &ReadOpts::default(), &po, &p);
}

#[test]
fn compiled_matches_interpreter_on_elif_branch() {
    let text = tape(vec![(1, 452, mf1_mt452_lnu2())]);
    let p = EndfParser::new().unwrap();
    check_equivalent(&text, &ReadOpts::default(), &ParseOpts::default(), &p);
    let lines = &sections_of(&text)[&1][&452];
    let v = endf_compiled::parse_section(1, 452, lines, &ReadOpts::default(), &ParseOpts::default()).unwrap();
    assert!(v.get("nu").is_some(), "LNU=2 must take the TAB1 branch");
    assert!(v.get("C").is_none());
}

#[test]
fn compiled_values_are_correct() {
    let text = full_tape();
    let secs = sections_of(&text);
    let ro = ReadOpts::default();
    let po = ParseOpts::default();

    let mf3 = endf_compiled::parse_section(3, 1, &secs[&3][&1], &ro, &po).unwrap();
    assert_eq!(mf3.get("MAT").unwrap().as_int(), Some(MAT as i64));
    assert_eq!(mf3.get("QM").unwrap().as_float(), Some(-8.5e5));
    let xs: Vec<f64> = mf3.get_path("xstable/xs").unwrap().as_list().unwrap()
        .iter().map(|v| v.as_ref().unwrap().as_float().unwrap()).collect();
    assert_eq!(xs, vec![10.0, 5.5, 3.25]);

    let mf7 = endf_compiled::parse_section(7, 451, &secs[&7][&451], &ro, &po).unwrap();
    assert_eq!(mf7.get("NA").unwrap().as_int(), Some(2));
    // Nested indexed variable: ZAI[i, j] with 1-based indices.
    assert_eq!(mf7.get_path("ZAI/2/2").unwrap().as_float(), Some(26057.0));
    assert_eq!(mf7.get_path("AFI/2/1").unwrap().as_float(), Some(0.5));

    let mf1 = endf_compiled::parse_section(1, 451, &secs[&1][&451], &ro, &po).unwrap();
    assert_eq!(mf1.get("NFOR").unwrap().as_int(), Some(6));
    assert_eq!(mf1.get_path("MTx/2").unwrap().as_int(), Some(1));
    assert_eq!(mf1.get("AUTH").unwrap().as_str().unwrap().trim_end(), "A. Tester");
}

#[test]
fn compiled_write_reproduces_input_lines() {
    let text = full_tape();
    let ro = ReadOpts::default();
    let po = ParseOpts::default();
    for (mf, mts) in sections_of(&text) {
        for (mt, lines) in mts {
            if mf == 0 {
                continue;
            }
            let v = endf_compiled::parse_section(mf, mt, &lines, &ro, &po).unwrap();
            let written = endf_compiled::write_section(mf, mt, &v, &wo()).unwrap();
            assert_eq!(written, lines, "MF{}/MT{} write mismatch", mf, mt);
        }
    }
}

#[test]
fn compiled_write_matches_interpreter_write() {
    let p = EndfParser::builder().include_linenum(false).build().unwrap();
    let text = full_tape();
    // The synthetic TPID carries tape number 1, which must not leak into
    // the SEND/FEND records.
    let data = p.parse(&text).unwrap();
    let interp_text = p.write(&data).unwrap();
    let interp_secs = sections_of(&interp_text);
    for (mf, mts) in &interp_secs {
        for (mt, lines) in mts {
            if *mf == 0 {
                continue;
            }
            let sec = data.get(*mf as i64).unwrap().get(*mt as i64).unwrap();
            let compiled = endf_compiled::write_section(*mf, *mt, sec, &wo()).unwrap();
            assert_eq!(&compiled, lines, "MF{}/MT{}", mf, mt);
        }
    }
}

#[test]
fn compiled_parse_preserves_value_strings() {
    let text = full_tape();
    let secs = sections_of(&text);
    let ro = ReadOpts { preserve_value_strings: true, ..ReadOpts::default() };
    let v = endf_compiled::parse_section(3, 1, &secs[&3][&1], &ro, &ParseOpts::default()).unwrap();
    match v.get("AWR").unwrap() {
        EndfValue::PreservedFloat(f, s) => {
            assert_eq!(*f, 55.454);
            assert_eq!(s.trim(), "5.545400+1");
        }
        other => panic!("expected PreservedFloat, got {:?}", other),
    }
    let v = endf_compiled::parse_section(3, 1, &secs[&3][&1], &ReadOpts::default(), &ParseOpts::default()).unwrap();
    assert!(matches!(v.get("AWR").unwrap(), EndfValue::Float(_)));
}

#[test]
fn compiled_unknown_section_is_error() {
    let lines = vec![format!("{:66}{:>4}{:>2}{:>3}", "", MAT, 99, 1)];
    let err = endf_compiled::parse_section(99, 1, &lines, &ReadOpts::default(), &ParseOpts::default())
        .unwrap_err();
    assert!(err.to_string().contains("MF99/MT1"), "{}", err);
    let err = endf_compiled::write_section(99, 1, &EndfValue::new_dict(), &wo()).unwrap_err();
    assert!(err.to_string().contains("MF99/MT1"), "{}", err);
}

#[test]
fn compiled_truncated_section_is_error() {
    let text = full_tape();
    let secs = sections_of(&text);
    let mut lines = secs[&3][&1].clone();
    lines.pop();
    assert!(endf_compiled::parse_section(3, 1, &lines, &ReadOpts::default(), &ParseOpts::default()).is_err());
    assert!(endf_compiled::parse_section(3, 1, &[], &ReadOpts::default(), &ParseOpts::default()).is_err());
}

#[test]
fn compiled_zero_mismatch_respects_option() {
    // L1 of the MF3 HEAD record must be 0 according to the recipe.
    let mut lines = mf3(1, &[(1.0, 1.0), (2.0, 2.0)]);
    lines[0] = cont(3, 1, 26056.0, 55.454, 7, 0, 0, 0);
    let ro = ReadOpts::default();
    let strict = ParseOpts { ignore_zero_mismatch: false, ..ParseOpts::default() };
    let err = endf_compiled::parse_section(3, 1, &lines, &ro, &strict).unwrap_err();
    assert!(matches!(err, endf::error::EndfError::ZeroMismatch { .. }), "{:?}", err);
    assert!(endf_compiled::parse_section(3, 1, &lines, &ro, &ParseOpts::default()).is_ok());
}

#[test]
fn compiled_non_ascii_text_fields() {
    let mut lines = mf1_mt451();
    lines[4] = text(1, 451, &format!("{:<11}{:<11}{:<10} {:<33}", " 26-Fe- 56", "MÜNCHEN", "EVAL-DEC26", "Å. Ångström"));
    let v = endf_compiled::parse_section(1, 451, &lines, &ReadOpts::default(), &ParseOpts::default()).unwrap();
    assert_eq!(v.get("ALAB").unwrap().as_str().unwrap().trim_end(), "MÜNCHEN");
    assert_eq!(v.get("AUTH").unwrap().as_str().unwrap().trim_end(), "Å. Ångström");
    let written = endf_compiled::write_section(1, 451, &v, &wo()).unwrap();
    assert_eq!(written, lines);
}

#[test]
fn compiled_negative_count_is_error() {
    let mut lines = mf3(1, &[(1.0, 1.0), (2.0, 2.0)]);
    lines[1] = cont(3, 1, 0.0, 0.0, 0, 0, -1, 2);
    let err = endf_compiled::parse_section(3, 1, &lines, &ReadOpts::default(), &ParseOpts::default()).unwrap_err();
    assert!(matches!(err, endf::error::EndfError::NegativeCount { .. }), "{:?}", err);
}

#[test]
fn compiled_wildcard_mt_dispatch() {
    // MF3 uses a wildcard recipe, so any MT routes to the same parser.
    let lines = mf3(51, &[(1.0, 1.0), (2.0, 2.0)]);
    let v = endf_compiled::parse_section(3, 51, &lines, &ReadOpts::default(), &ParseOpts::default()).unwrap();
    assert_eq!(v.get("MT").unwrap().as_int(), Some(51));
    assert!(v.get(EndfKey::from("xstable")).is_some());
}


#[test]
fn interpreter_list_mode_write_roundtrip() {
    // List-mode data (including arrays from LIST records) must write back
    // to the same text as Dict-mode data.
    let text = full_tape();
    let list = EndfParser::builder().array_type(ArrayType::List).include_linenum(false).build().unwrap();
    let dict = EndfParser::builder().include_linenum(false).build().unwrap();
    let list_data = list.parse(&text).unwrap();
    assert!(list_data.get_path("1/452/C").unwrap().is_list());
    let zai2 = endf::endf_path::EndfPath::parse("7/451/ZAI/2").unwrap();
    assert!(zai2.get(&list_data).unwrap().is_list());
    assert_eq!(list.write(&list_data).unwrap(), dict.write(&dict.parse(&text).unwrap()).unwrap());
}
