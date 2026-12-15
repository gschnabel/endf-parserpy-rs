use pyo3::prelude::*;
use pyo3::types::PyDict;

use endf::error::{EndfError, EndfResult};
use endf::options::{ReadOpts, ParseOpts, WriteOpts};
use endf::sections::split_sections;
use endf::value::{EndfKey, EndfValue};
use endf::records;
use super::py_value::{endf_value_to_py, py_to_endf_value};

#[pyclass(name = "CompiledParser")]
pub struct CompiledParser {
    read_opts: ReadOpts,
    parse_opts: ParseOpts,
    write_opts: WriteOpts,
}

#[pymethods]
impl CompiledParser {
    #[new]
    #[pyo3(signature = (**kwargs))]
    fn new(kwargs: Option<&Bound<'_, PyDict>>) -> PyResult<Self> {
        let mut read_opts = ReadOpts::default();
        let mut parse_opts = ParseOpts::default();
        let mut write_opts = WriteOpts::default();

        if let Some(kw) = kwargs {
            if let Some(v) = kw.get_item("ignore_number_mismatch")? {
                parse_opts.ignore_number_mismatch = v.extract()?;
            }
            if let Some(v) = kw.get_item("ignore_zero_mismatch")? {
                parse_opts.ignore_zero_mismatch = v.extract()?;
            }
            if let Some(v) = kw.get_item("ignore_varspec_mismatch")? {
                parse_opts.ignore_varspec_mismatch = v.extract()?;
            }
            if let Some(v) = kw.get_item("accept_spaces")? {
                read_opts.accept_spaces = v.extract()?;
            }
            if let Some(v) = kw.get_item("ignore_blank_lines")? {
                read_opts.ignore_blank_lines = v.extract()?;
            }
            if let Some(v) = kw.get_item("ignore_send_records")? {
                read_opts.ignore_send_records = v.extract()?;
            }
            if let Some(v) = kw.get_item("ignore_missing_tpid")? {
                read_opts.ignore_missing_tpid = v.extract()?;
            }
            if let Some(v) = kw.get_item("abuse_signpos")? {
                write_opts.abuse_signpos = v.extract()?;
            }
            if let Some(v) = kw.get_item("skip_intzero")? {
                write_opts.skip_intzero = v.extract()?;
            }
            if let Some(v) = kw.get_item("prefer_noexp")? {
                write_opts.prefer_noexp = v.extract()?;
            }
            if let Some(v) = kw.get_item("keep_E")? {
                write_opts.keep_e = v.extract()?;
            }
            if let Some(v) = kw.get_item("include_linenum")? {
                write_opts.include_linenum = v.extract()?;
            }
        }

        Ok(Self { read_opts, parse_opts, write_opts })
    }

    /// Parse an ENDF file using the compiled parser.
    fn parsefile(&self, py: Python<'_>, filename: &str) -> PyResult<Py<PyAny>> {
        let content = std::fs::read_to_string(filename).map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyIOError, _>(e.to_string())
        })?;
        self.parse(py, &content)
    }

    /// Parse ENDF text using the compiled parser.
    fn parse(&self, py: Python<'_>, input: &str) -> PyResult<Py<PyAny>> {
        let result = parse_tape(input, &self.read_opts, &self.parse_opts).map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string())
        })?;
        endf_value_to_py(py, &result)
    }

    /// Write structured data back to ENDF format using the compiled writer.
    fn write(&self, endf_dict: &Bound<'_, PyAny>) -> PyResult<String> {
        let data = py_to_endf_value(endf_dict)?;
        if !data.is_dict() {
            return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(
                "top-level value must be a dict",
            ));
        }
        write_tape(&data, &self.write_opts).map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(e.to_string())
        })
    }

    /// Write structured data to a file using the compiled writer.
    fn writefile(&self, filename: &str, endf_dict: &Bound<'_, PyAny>) -> PyResult<()> {
        let content = self.write(endf_dict)?;
        std::fs::write(filename, content).map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyIOError, _>(e.to_string())
        })
    }
}

// ---------------------------------------------------------------------------
// Tape-level parse/write with the compiled section functions. Plain Rust (no
// Python types) so they can be unit tested without an interpreter.
// ---------------------------------------------------------------------------

/// Split `input` into sections and parse each with the compiled parsers.
/// Sections that fail to parse, or have no compiled parser, are kept as raw
/// text (`EndfValue::Str`).
fn parse_tape(input: &str, read_opts: &ReadOpts, parse_opts: &ParseOpts) -> EndfResult<EndfValue> {
    let content = input.replace('\r', "");
    let lines: Vec<&str> = content.lines().collect();
    let section_map = split_sections(&lines, read_opts)?;

    let mut result = EndfValue::new_dict();
    for (mf, mt_map) in &section_map {
        let mut mf_dict = EndfValue::new_dict();
        for (mt, section_lines) in mt_map {
            let value = endf_compiled::parse_section(*mf, *mt, section_lines, read_opts, parse_opts)
                .unwrap_or_else(|_| EndfValue::Str(section_lines.join("\n")));
            mf_dict.insert(EndfKey::Int(*mt as i64), value);
        }
        result.insert(EndfKey::Int(*mf as i64), mf_dict);
    }
    Ok(result)
}

/// Write a parsed tape with the compiled writers. Mirrors
/// `endf::parser::EndfParser::write`: the tape header (MF0) is written
/// without SEND/FEND, FEND only follows an MF that had sections, and MEND
/// only follows written material sections.
fn write_tape(data: &EndfValue, write_opts: &WriteOpts) -> EndfResult<String> {
    let mf_dict = data.as_dict().ok_or_else(|| EndfError::RecipeParse {
        message: "top-level value must be a dict".to_string(),
    })?;

    // MAT for SEND/FEND comes from the material sections; MF0's MAT field
    // is the tape number.
    let mat = mf_dict
        .iter()
        .filter(|(mf_key, _)| **mf_key != EndfKey::Int(0))
        .filter_map(|(_, mt_dict)| mt_dict.as_dict())
        .flat_map(|mt_dict| mt_dict.values())
        .filter_map(|section| section.get("MAT").and_then(|v| v.as_int()))
        .find(|&m| m > 0)
        .unwrap_or(0) as i32;

    let mut all_lines: Vec<String> = Vec::new();
    let mut any_material_written = false;

    for (mf_key, mt_dict_val) in mf_dict {
        let mf = match mf_key {
            EndfKey::Int(n) => *n as i32,
            _ => continue,
        };
        let Some(mt_dict) = mt_dict_val.as_dict() else { continue };

        if mf == 0 {
            // Tape header: a single TEXT line, no SEND/FEND.
            for (mt_key, section_data) in mt_dict {
                let EndfKey::Int(mt) = mt_key else { continue };
                if let EndfValue::Str(raw) = section_data {
                    all_lines.extend(raw.lines().map(String::from));
                } else if let Some(EndfValue::Str(text)) = section_data.get("TPID") {
                    let ctrl = records::CtrlRecord { mat: 0, mf: 0, mt: 0 };
                    let rec = records::TextRecord { text: text.clone() };
                    all_lines.push(records::write_text(&rec, &ctrl, write_opts));
                } else {
                    // Parsed tape header (TAPEDESCR, MAT = tape number).
                    all_lines.extend(endf_compiled::write_section(0, *mt as i32, section_data, write_opts)?);
                }
            }
            continue;
        }

        let mut some_mt_emitted = false;
        for (mt_key, section_data) in mt_dict {
            let mt = match mt_key {
                EndfKey::Int(n) => *n as i32,
                _ => continue,
            };
            if let EndfValue::Str(raw) = section_data {
                all_lines.extend(raw.lines().map(String::from));
            } else {
                let mut section_lines = endf_compiled::write_section(mf, mt, section_data, write_opts)
                    .map_err(|e| EndfError::RecipeParse {
                        message: format!("write error MF{}/MT{}: {}", mf, mt, e),
                    })?;
                endf::sections::add_linenumbers(&mut section_lines, mf, write_opts);
                all_lines.extend(section_lines);
            }
            all_lines.push(records::write_send(mat, mf, write_opts));
            some_mt_emitted = true;
        }
        if some_mt_emitted {
            all_lines.push(records::write_fend(mat, write_opts));
            any_material_written = true;
        }
    }
    if any_material_written {
        all_lines.push(records::write_mend(write_opts));
    }
    all_lines.push(records::write_tend(write_opts));

    Ok(all_lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use endf::parser::EndfParser;

    fn list(vals: &[f64]) -> EndfValue {
        EndfValue::List(vals.iter().map(|v| Some(EndfValue::Float(*v))).collect())
    }

    fn mf3_section(mt: i64) -> EndfValue {
        let mut s = EndfValue::new_dict();
        for (k, v) in [("MAT", 2631), ("MF", 3), ("MT", mt), ("LR", 0)] {
            s.insert(k, EndfValue::Int(v));
        }
        for (k, v) in [("ZA", 26056.0), ("AWR", 55.454), ("QM", 0.0), ("QI", 0.0)] {
            s.insert(k, EndfValue::Float(v));
        }
        let mut t = EndfValue::new_dict();
        t.insert("NBT", EndfValue::List(vec![Some(EndfValue::Int(2))]));
        t.insert("INT", EndfValue::List(vec![Some(EndfValue::Int(2))]));
        t.insert("E", list(&[1e-5, 2e7]));
        t.insert("xs", list(&[mt as f64, 1.5]));
        s.insert("xstable", t);
        s
    }

    /// A tape as the interpreter writes it, with tape number `tape` in the
    /// header line.
    fn interpreter_tape(tape: i64) -> String {
        let mut root = EndfValue::new_dict();
        root.set_path("0/0/TAPEDESCR", EndfValue::Str("COMPILED TAPE TEST".into()));
        root.set_path("0/0/MAT", EndfValue::Int(tape));
        root.set_path("0/0/MF", EndfValue::Int(0));
        root.set_path("0/0/MT", EndfValue::Int(0));
        let mut mf3 = EndfValue::new_dict();
        mf3.insert(1i64, mf3_section(1));
        mf3.insert(2i64, mf3_section(2));
        root.insert(3i64, mf3);
        EndfParser::new().unwrap().write(&root).unwrap()
    }

    fn opts() -> (ReadOpts, ParseOpts, WriteOpts) {
        (ReadOpts::default(), ParseOpts::default(), WriteOpts::default())
    }

    #[test]
    fn roundtrip_reproduces_tape_including_header() {
        let (ro, po, wo) = opts();
        for tape in [0, 1, 9999] {
            let text = interpreter_tape(tape);
            let data = parse_tape(&text, &ro, &po).unwrap();
            assert_eq!(data.get_path("0/0/MAT").unwrap().as_int(), Some(tape));
            assert_eq!(write_tape(&data, &wo).unwrap(), text, "tape number {}", tape);
        }
    }

    #[test]
    fn written_tape_parses_again() {
        let (ro, po, wo) = opts();
        let data = parse_tape(&interpreter_tape(1), &ro, &po).unwrap();
        let back = parse_tape(&write_tape(&data, &wo).unwrap(), &ro, &po).unwrap();
        assert_eq!(
            back.get_path("0/0/TAPEDESCR").unwrap().as_str().unwrap().trim_end(),
            "COMPILED TAPE TEST"
        );
        assert!(back.get_path("3/2").unwrap().is_dict());
    }

    #[test]
    fn tpid_key_header_is_written_with_mat_zero() {
        let (ro, po, wo) = opts();
        let mut data = parse_tape(&interpreter_tape(0), &ro, &po).unwrap();
        let mut hdr = EndfValue::new_dict();
        hdr.insert("TPID", EndfValue::Str("USER HEADER".into()));
        data.get_mut(0i64).unwrap().insert(0i64, hdr);
        let out = write_tape(&data, &wo).unwrap();
        let first = out.lines().next().unwrap();
        assert!(first.starts_with("USER HEADER"));
        assert_eq!(&first[66..75], "   0 0  0");
    }

    #[test]
    fn raw_header_and_raw_sections_are_written_verbatim() {
        let (ro, po, wo) = opts();
        let text = interpreter_tape(1);
        let mut data = parse_tape(&text, &ro, &po).unwrap();
        let header = text.lines().next().unwrap().to_string();
        data.get_mut(0i64).unwrap().insert(0i64, EndfValue::Str(header.clone()));
        let raw_mt2: String = text.lines().filter(|l| l.get(66..75) == Some("2631 3  2")).collect::<Vec<_>>().join("\n");
        data.get_mut(3i64).unwrap().insert(2i64, EndfValue::Str(raw_mt2));
        assert_eq!(write_tape(&data, &wo).unwrap(), text);
    }

    #[test]
    fn section_without_compiled_parser_stays_raw() {
        let (ro, po, wo) = opts();
        let text = interpreter_tape(1);
        let raw = format!("{:<66}{:>4}{:>2}{:>3}{:>5}", " 1.000000+0", 2631, 99, 1, 1);
        let mut lines: Vec<&str> = text.lines().collect();
        let tend = lines.pop().unwrap();
        let mend = lines.pop().unwrap();
        let send = records::write_send(2631, 99, &wo);
        let fend = records::write_fend(2631, &wo);
        let with_mf99 = [lines.join("\n"), raw.clone(), send, fend, mend.into(), tend.into()].join("\n");
        let data = parse_tape(&with_mf99, &ro, &po).unwrap();
        assert_eq!(data.get_path("99/1").unwrap().as_str(), Some(raw.as_str()));
        assert_eq!(write_tape(&data, &wo).unwrap(), with_mf99);
    }

    #[test]
    fn empty_mf_and_no_material_emit_no_fend_or_mend() {
        let wo = WriteOpts::default();
        let mut data = EndfValue::new_dict();
        data.set_path("0/0/TPID", EndfValue::Str("ONLY HEADER".into()));
        data.insert(3i64, EndfValue::new_dict());
        let out = write_tape(&data, &wo).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2, "TPID + TEND only:\n{}", out);
        assert_eq!(&lines[1][66..75], "  -1 0  0");
    }

    #[test]
    fn non_dict_top_level_is_error() {
        assert!(write_tape(&EndfValue::Int(1), &WriteOpts::default()).is_err());
    }

    #[test]
    fn parse_tape_invalid_input_is_error() {
        let (ro, po, _) = opts();
        assert!(parse_tape("", &ro, &po).is_err());
        assert!(parse_tape("not an endf file", &ro, &po).is_err());
    }

    #[test]
    fn parse_tape_normalizes_crlf() {
        let (ro, po, _) = opts();
        let text = interpreter_tape(1);
        let crlf = text.replace('\n', "\r\n");
        let a = parse_tape(&text, &ro, &po).unwrap();
        let b = parse_tape(&crlf, &ro, &po).unwrap();
        assert_eq!(endf::json::to_json_string(&a, false).unwrap(), endf::json::to_json_string(&b, false).unwrap());
    }
}
