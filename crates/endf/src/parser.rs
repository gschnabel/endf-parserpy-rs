//! The main entry point: [`EndfParser`], its builder, and section filters.

use std::path::Path;

use crate::error::{EndfError, EndfResult};
use crate::interpreter::engine::Engine;
use crate::options::{ArrayType, ParseOpts, ReadOpts, WriteOpts};
use crate::recipe::catalogue::RecipeCatalogue;
use crate::records;
use crate::sections;
use crate::value::{EndfKey, EndfValue};

/// Selector for a single section or a whole MF file. Used to build a
/// [`SectionFilter`] for the `*_filtered` parse/write methods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MfMtSelector {
    /// Match every MT under the given MF.
    Mf(i32),
    /// Match exactly this (MF, MT) pair.
    MfMt(i32, i32),
}

impl MfMtSelector {
    #[inline]
    fn matches(&self, mf: i32, mt: i32) -> bool {
        match self {
            MfMtSelector::Mf(m) => *m == mf,
            MfMtSelector::MfMt(m, t) => *m == mf && *t == mt,
        }
    }
}

/// Per-call filter for `parse_filtered` / `write_filtered` (and their
/// file variants). Mirrors the Python reference's `exclude` / `include`
/// parameters on `parse` / `write`.
///
/// Semantics (faithful to `EndfParserPy.should_skip_section` in
/// `endf_parserpy/interpreter/endf_parser.py:888`):
///
/// * When `exclude` is `Some`, sections matching any selector in it are
///   skipped. `include` is **ignored entirely** in this case — a
///   non-`None` `exclude` takes absolute precedence over `include`,
///   even when the exclude list is empty.
/// * When `exclude` is `None` and `include` is `Some`, sections not
///   matching any selector in `include` are skipped.
/// * When both are `None`, no filtering is applied.
///
/// On the **parse** side, a skipped section is left in the result as
/// a raw `EndfValue::Str` (the verbatim line block from the input),
/// the same representation used for sections lacking a recipe.
///
/// On the **write** side, a skipped section is omitted from the output
/// entirely. FEND records are only emitted for an MF that had at least
/// one MT actually written.
#[derive(Clone, Debug, Default)]
pub struct SectionFilter {
    pub exclude: Option<Vec<MfMtSelector>>,
    pub include: Option<Vec<MfMtSelector>>,
}

impl SectionFilter {
    /// "Exclude these sections, parse/write everything else normally."
    /// Sets `exclude = Some(...)` and leaves `include` as `None`.
    pub fn excluding<I: IntoIterator<Item = MfMtSelector>>(sels: I) -> Self {
        Self {
            exclude: Some(sels.into_iter().collect()),
            include: None,
        }
    }

    /// "Only parse/write these sections; skip all others."
    /// Sets `include = Some(...)` and leaves `exclude` as `None`.
    pub fn including<I: IntoIterator<Item = MfMtSelector>>(sels: I) -> Self {
        Self {
            exclude: None,
            include: Some(sels.into_iter().collect()),
        }
    }

    /// Return `true` iff this filter says `(mf, mt)` should be skipped.
    /// Mirrors `should_skip_section` in the Python reference.
    pub fn should_skip(&self, mf: i32, mt: i32) -> bool {
        if let Some(ex) = &self.exclude {
            // exclude is non-None → include is ignored, even if exclude is empty.
            ex.iter().any(|s| s.matches(mf, mt))
        } else if let Some(inc) = &self.include {
            !inc.iter().any(|s| s.matches(mf, mt))
        } else {
            false
        }
    }
}

/// Main ENDF parser. Reads and writes ENDF-6 files using recipe-driven
/// interpretation.
pub struct EndfParser {
    engine: Engine,
}

impl EndfParser {
    /// Create a parser with default settings for ENDF-6.
    pub fn new() -> EndfResult<Self> {
        Self::builder().build()
    }

    /// Create a builder for custom configuration.
    pub fn builder() -> EndfParserBuilder {
        EndfParserBuilder::default()
    }

    /// Parse ENDF text into structured data.
    ///
    /// Returns a nested dictionary: `MF -> MT -> section data`.
    ///
    /// Equivalent to `parse_filtered(input, &SectionFilter::default())`.
    pub fn parse(&self, input: &str) -> EndfResult<EndfValue> {
        self.parse_filtered(input, &SectionFilter::default())
    }

    /// Parse ENDF text, honouring `filter` to exclude or include specific
    /// MF/MT sections. Sections skipped by the filter are preserved in
    /// the result as raw `EndfValue::Str` blocks (verbatim line text),
    /// matching Python's `EndfParserPy.parse(..., exclude=, include=)`.
    ///
    /// See [`SectionFilter`] for exact selector semantics (notably: a
    /// non-`None` `exclude` takes precedence over `include`).
    pub fn parse_filtered(
        &self,
        input: &str,
        filter: &SectionFilter,
    ) -> EndfResult<EndfValue> {
        // Normalize CRLF line endings to LF
        let normalized;
        let input = if input.contains('\r') {
            normalized = input.replace('\r', "");
            normalized.as_str()
        } else {
            input
        };

        let lines: Vec<&str> = input.lines().collect();
        let section_map = sections::split_sections(&lines, &self.engine.read_opts)?;
        let nofail = self.engine.read_opts.nofail;

        let mut result = EndfValue::new_dict();
        for (mf, mt_map) in &section_map {
            let mut mf_dict = EndfValue::new_dict();
            for (mt, section_lines) in mt_map {
                let skipped = filter.should_skip(*mf, *mt);
                if !skipped && self.engine.catalogue.get(*mf, *mt).is_some() {
                    match self.engine.parse_section(*mf, *mt, section_lines.clone()) {
                        Ok(data) => {
                            mf_dict.insert(EndfKey::Int(*mt as i64), data);
                        }
                        Err(e) => {
                            if nofail {
                                // Store unparsed on failure
                                let raw = EndfValue::Str(section_lines.join("\n"));
                                mf_dict.insert(EndfKey::Int(*mt as i64), raw);
                            } else {
                                return Err(e);
                            }
                        }
                    }
                } else {
                    // Either the filter said skip, or there's no recipe:
                    // store as raw lines.
                    let raw = EndfValue::Str(section_lines.join("\n"));
                    mf_dict.insert(EndfKey::Int(*mt as i64), raw);
                }
            }
            result.insert(EndfKey::Int(*mf as i64), mf_dict);
        }
        Ok(result)
    }

    /// Parse an ENDF file from disk.
    pub fn parse_file(&self, path: &Path) -> EndfResult<EndfValue> {
        let content = std::fs::read_to_string(path)?;
        self.parse(&content)
    }

    /// Parse an ENDF file from disk with a section filter. See
    /// [`EndfParser::parse_filtered`] for filter semantics.
    pub fn parse_file_filtered(
        &self,
        path: &Path,
        filter: &SectionFilter,
    ) -> EndfResult<EndfValue> {
        let content = std::fs::read_to_string(path)?;
        self.parse_filtered(&content, filter)
    }

    /// Parse ENDF text with parallel section parsing.
    ///
    /// Splits the file into MF/MT sections, then parses each section
    /// in parallel using rayon's global thread pool. Configure the pool
    /// before calling:
    ///
    /// ```rust,ignore
    /// rayon::ThreadPoolBuilder::new().num_threads(4).build_global().unwrap();
    /// ```
    ///
    /// If the global pool is not configured, rayon defaults to using all
    /// available CPUs.
    #[cfg(feature = "parallel")]
    pub fn parse_parallel(&self, input: &str) -> EndfResult<EndfValue> {
        use rayon::prelude::*;

        let input = if input.contains('\r') {
            std::borrow::Cow::Owned(input.replace('\r', ""))
        } else {
            std::borrow::Cow::Borrowed(input)
        };

        let lines: Vec<&str> = input.lines().collect();
        let section_map = sections::split_sections(&lines, &self.engine.read_opts)?;

        // Flatten into (mf, mt, section_lines, has_recipe).
        let tasks: Vec<(i32, i32, Vec<String>, bool)> = section_map.iter()
            .flat_map(|(mf, mt_map)| {
                mt_map.iter().map(move |(mt, sl)| {
                    let has_recipe = self.engine.catalogue.get(*mf, *mt).is_some();
                    (*mf, *mt, sl.clone(), has_recipe)
                })
            })
            .collect();

        // Parse sections in parallel using the global rayon pool.
        let parsed: Vec<(i32, i32, EndfValue)> = tasks.par_iter()
            .map(|(mf, mt, sl, has_recipe)| {
                if *has_recipe {
                    match self.engine.parse_section(*mf, *mt, sl.clone()) {
                        Ok(data) => (*mf, *mt, data),
                        Err(_) => (*mf, *mt, EndfValue::Str(sl.join("\n"))),
                    }
                } else {
                    (*mf, *mt, EndfValue::Str(sl.join("\n")))
                }
            })
            .collect();

        // Assemble into nested dict.
        let mut result = EndfValue::new_dict();
        for (mf, mt, data) in parsed {
            if !result.contains_key(EndfKey::Int(mf as i64)) {
                result.insert(EndfKey::Int(mf as i64), EndfValue::new_dict());
            }
            let mf_dict = result.get_mut(EndfKey::Int(mf as i64)).unwrap();
            mf_dict.insert(EndfKey::Int(mt as i64), data);
        }
        Ok(result)
    }

    /// Parse an ENDF file from disk with parallel section parsing.
    ///
    /// Uses rayon's global thread pool. See [`parse_parallel`](Self::parse_parallel).
    #[cfg(feature = "parallel")]
    pub fn parse_file_parallel(&self, path: &Path) -> EndfResult<EndfValue> {
        let content = std::fs::read_to_string(path)?;
        self.parse_parallel(&content)
    }

    /// Write structured data back to ENDF format.
    ///
    /// Equivalent to `write_filtered(data, &SectionFilter::default())`.
    pub fn write(&self, data: &EndfValue) -> EndfResult<String> {
        self.write_filtered(data, &SectionFilter::default())
    }

    /// Write structured data to ENDF format, honouring `filter` to
    /// exclude or include specific MF/MT sections. Skipped sections are
    /// omitted from the output entirely (not replaced by raw text).
    ///
    /// FEND records are only emitted for an MF that had at least one MT
    /// actually written — consistent with the Python reference and
    /// necessary for filtered output to remain structurally valid.
    /// MEND and TEND are always emitted.
    ///
    /// See [`SectionFilter`] for exact selector semantics.
    pub fn write_filtered(
        &self,
        data: &EndfValue,
        filter: &SectionFilter,
    ) -> EndfResult<String> {
        let mut all_lines: Vec<String> = Vec::new();
        let mf_dict = data.as_dict().ok_or_else(|| EndfError::RecipeParse {
            message: "top-level value must be a Dict".to_string(),
        })?;

        let mut mat = 0i32;

        // First pass: determine MAT from any parsed material section. MF0
        // (the tape header) is skipped: its MAT field holds the tape
        // number, not the material number.
        for (mf_key, mt_dict_val) in mf_dict {
            if *mf_key == EndfKey::Int(0) {
                continue;
            }
            if let Some(mt_d) = mt_dict_val.as_dict() {
                for (_mt_key, section_data) in mt_d {
                    if let Some(mat_val) = section_data.get("MAT") {
                        if let Some(m) = mat_val.as_int() {
                            if m > 0 { mat = m as i32; break; }
                        }
                    }
                }
            }
            if mat > 0 { break; }
        }

        // Track whether any material section (MF > 0) was actually
        // emitted. MEND is a material-terminator and is only legal after
        // at least one material section; `split_sections` rejects an
        // MEND at tape level as "expected MAT=-1, got MAT=0". If the
        // filter excludes every material, we must suppress MEND as well
        // as the per-MF FENDs to keep the output structurally valid.
        let mut any_material_written = false;

        for (mf_key, mt_dict_val) in mf_dict {
            let mf = match mf_key {
                EndfKey::Int(n) => *n as i32,
                _ => continue,
            };

            // MF0 is the TPID (tape identification) — a single text line
            // with no SEND/FEND records. Handle it specially. The filter
            // still applies: an excluded MF=0 entry is simply not emitted.
            if mf == 0 {
                if let Some(mt_d) = mt_dict_val.as_dict() {
                    for (mt_key, section_data) in mt_d {
                        let mt = match mt_key {
                            EndfKey::Int(n) => *n as i32,
                            _ => continue,
                        };
                        if filter.should_skip(0, mt) {
                            continue;
                        }
                        if let EndfValue::Str(raw) = section_data {
                            // Unparsed MF=0 section: emit raw text.
                            all_lines.extend(raw.lines().map(String::from));
                        } else if let Some(EndfValue::Str(ref text)) = section_data.get("TPID") {
                            let ctrl = records::CtrlRecord { mat: 0, mf: 0, mt: 0 };
                            let rec = records::TextRecord { text: text.clone() };
                            let tpid_line = records::write_text(
                                &rec, &ctrl, &self.engine.write_opts,
                            );
                            all_lines.push(tpid_line);
                        } else {
                            // Try writing the section via engine (tapehead recipe)
                            let section_lines =
                                self.engine.write_section(0, 0, section_data.clone())?;
                            // TPID has no line numbers
                            all_lines.extend(section_lines);
                        }
                    }
                }
                continue;
            }

            let mt_dict = mt_dict_val.as_dict().ok_or_else(|| EndfError::RecipeParse {
                message: format!("MF {} value must be a Dict", mf),
            })?;

            // Track whether this MF contributed any output. FEND must only
            // be emitted when at least one MT under the current MF was
            // actually written (i.e., not filtered out).
            let mut some_mt_emitted = false;

            for (mt_key, section_data) in mt_dict {
                let mt = match mt_key {
                    EndfKey::Int(n) => *n as i32,
                    _ => continue,
                };

                if filter.should_skip(mf, mt) {
                    continue;
                }

                if let EndfValue::Str(raw) = section_data {
                    // Unparsed section: output raw
                    all_lines.extend(raw.lines().map(String::from));
                } else {
                    // Parsed section: use engine
                    let mut section_lines =
                        self.engine
                            .write_section(mf, mt, section_data.clone())?;
                    sections::add_linenumbers(&mut section_lines, mf, &self.engine.write_opts);
                    all_lines.extend(section_lines);
                }
                // Add SEND
                all_lines.push(records::write_send(mat, mf, &self.engine.write_opts));
                some_mt_emitted = true;
            }
            // Add FEND only if at least one MT under this MF was written.
            if some_mt_emitted {
                all_lines.push(records::write_fend(mat, &self.engine.write_opts));
                any_material_written = true;
            }
        }
        // MEND is only legal after at least one material section; skip
        // it when no material was written (e.g., filter excluded every
        // material section). TEND is always emitted.
        if any_material_written {
            all_lines.push(records::write_mend(&self.engine.write_opts));
        }
        all_lines.push(records::write_tend(&self.engine.write_opts));

        Ok(all_lines.join("\n"))
    }

    /// Write structured data to a file, failing if the target already
    /// exists. Matches the Python reference `writefile(..., overwrite=False)`
    /// default behaviour. Uses `OpenOptions::create_new` so the existence
    /// check and the create are a single atomic syscall (no TOCTOU race).
    ///
    /// To overwrite an existing file, use [`EndfParser::write_file_overwrite`].
    pub fn write_file(&self, path: &Path, data: &EndfValue) -> EndfResult<()> {
        use std::io::Write;
        let content = self.write(data)?;
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(EndfError::FileExists { path: path.to_path_buf() });
            }
            Err(e) => return Err(EndfError::Io(e)),
        };
        file.write_all(content.as_bytes())?;
        Ok(())
    }

    /// Write structured data to a file, overwriting any existing file at
    /// the target path. Use this when you explicitly want the Python
    /// `writefile(..., overwrite=True)` behaviour.
    pub fn write_file_overwrite(&self, path: &Path, data: &EndfValue) -> EndfResult<()> {
        let content = self.write(data)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Write structured data to a file with a section filter, failing
    /// if the target already exists. See [`EndfParser::write_file`] for
    /// the existence-check semantics and [`SectionFilter`] for filter
    /// semantics.
    pub fn write_file_filtered(
        &self,
        path: &Path,
        data: &EndfValue,
        filter: &SectionFilter,
    ) -> EndfResult<()> {
        use std::io::Write;
        let content = self.write_filtered(data, filter)?;
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(EndfError::FileExists { path: path.to_path_buf() });
            }
            Err(e) => return Err(EndfError::Io(e)),
        };
        file.write_all(content.as_bytes())?;
        Ok(())
    }

    /// Write structured data to a file with a section filter, overwriting
    /// any existing file at the target path.
    pub fn write_file_filtered_overwrite(
        &self,
        path: &Path,
        data: &EndfValue,
        filter: &SectionFilter,
    ) -> EndfResult<()> {
        let content = self.write_filtered(data, filter)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Borrow the underlying recipe catalogue. Useful for introspection
    /// and for tests that need to verify which recipe flavour is active.
    pub fn catalogue(&self) -> &crate::recipe::catalogue::RecipeCatalogue {
        &self.engine.catalogue
    }
}

impl Default for EndfParser {
    fn default() -> Self {
        Self::new().expect("failed to initialize default parser")
    }
}

/// Builder for `EndfParser` with configurable options.
pub struct EndfParserBuilder {
    parse_opts: ParseOpts,
    read_opts: ReadOpts,
    write_opts: WriteOpts,
    recipes_dir: Option<std::path::PathBuf>,
    endf_format: String,
}

impl Default for EndfParserBuilder {
    fn default() -> Self {
        Self {
            parse_opts: ParseOpts::default(),
            read_opts: ReadOpts::default(),
            write_opts: WriteOpts::default(),
            recipes_dir: None,
            // Match the Python endf-parserpy reference default: the
            // tolerant "endf6-ext" superset, which includes JENDL's
            // MF8/MT457 variant and an extended MF4 recipe. Real-world
            // libraries often deviate from strict ENDF-6 in these
            // exact places.
            endf_format: "endf6-ext".to_string(),
        }
    }
}

impl EndfParserBuilder {
    pub fn ignore_number_mismatch(mut self, v: bool) -> Self {
        self.parse_opts.ignore_number_mismatch = v;
        self
    }
    pub fn ignore_zero_mismatch(mut self, v: bool) -> Self {
        self.parse_opts.ignore_zero_mismatch = v;
        self
    }
    pub fn ignore_varspec_mismatch(mut self, v: bool) -> Self {
        self.parse_opts.ignore_varspec_mismatch = v;
        self
    }
    pub fn fuzzy_matching(mut self, v: bool) -> Self {
        self.parse_opts.fuzzy_matching = v;
        self
    }
    pub fn array_type(mut self, v: ArrayType) -> Self {
        self.parse_opts.array_type = v;
        self
    }
    pub fn accept_spaces(mut self, v: bool) -> Self {
        self.read_opts.accept_spaces = v;
        self
    }
    pub fn preserve_value_strings(mut self, v: bool) -> Self {
        self.read_opts.preserve_value_strings = v;
        self
    }
    pub fn ignore_blank_lines(mut self, v: bool) -> Self {
        self.read_opts.ignore_blank_lines = v;
        self
    }
    pub fn ignore_send_records(mut self, v: bool) -> Self {
        self.read_opts.ignore_send_records = v;
        self
    }
    pub fn ignore_missing_tpid(mut self, v: bool) -> Self {
        self.read_opts.ignore_missing_tpid = v;
        self
    }
    pub fn width(mut self, v: usize) -> Self {
        self.read_opts.width = v;
        self.write_opts.width = v;
        self
    }
    pub fn abuse_signpos(mut self, v: bool) -> Self {
        self.write_opts.abuse_signpos = v;
        self
    }
    pub fn skip_intzero(mut self, v: bool) -> Self {
        self.write_opts.skip_intzero = v;
        self
    }
    pub fn prefer_noexp(mut self, v: bool) -> Self {
        self.write_opts.prefer_noexp = v;
        self
    }
    pub fn keep_e(mut self, v: bool) -> Self {
        self.write_opts.keep_e = v;
        self
    }
    pub fn include_linenum(mut self, v: bool) -> Self {
        self.write_opts.include_linenum = v;
        self
    }
    pub fn strict_datatypes(mut self, v: bool) -> Self {
        self.write_opts.strict_datatypes = v;
        self
    }
    pub fn zero_as_blank(mut self, v: bool) -> Self {
        self.write_opts.zero_as_blank = v;
        self
    }
    pub fn nofail(mut self, v: bool) -> Self {
        self.read_opts.nofail = v;
        self
    }

    /// Load recipes from a directory at runtime instead of using the
    /// compiled-in defaults. This avoids recompilation when recipes change.
    pub fn recipes_dir(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        self.recipes_dir = Some(dir.into());
        self
    }

    /// Select the ENDF format / recipe flavour.
    ///
    /// Supported values: `"endf6"`, `"endf6-ext"` (default), `"jendl"`,
    /// `"pendf"`, `"errorr"`.
    ///
    /// This setting is ignored when `recipes_dir` is also set (runtime
    /// directory takes precedence).
    pub fn endf_format(mut self, format: &str) -> Self {
        self.endf_format = format.to_string();
        self
    }

    pub fn build(self) -> EndfResult<EndfParser> {
        let catalogue = if let Some(dir) = self.recipes_dir {
            RecipeCatalogue::load_from_dir(&dir)?
        } else {
            RecipeCatalogue::for_format(&self.endf_format)?
        };
        let engine = Engine::new(catalogue, self.parse_opts, self.read_opts, self.write_opts);
        Ok(EndfParser { engine })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAT: i64 = 2625;

    fn list(vals: &[f64]) -> EndfValue {
        EndfValue::List(vals.iter().map(|v| Some(EndfValue::Float(*v))).collect())
    }

    fn int_list(vals: &[i64]) -> EndfValue {
        EndfValue::List(vals.iter().map(|v| Some(EndfValue::Int(*v))).collect())
    }

    /// Minimal MF=3 section: HEAD + TAB1 with `e.len()` points, one region.
    fn mf3_section(mt: i64, e: &[f64], xs: &[f64]) -> EndfValue {
        let mut s = EndfValue::new_dict();
        s.insert("MAT", EndfValue::Int(MAT));
        s.insert("MF", EndfValue::Int(3));
        s.insert("MT", EndfValue::Int(mt));
        s.insert("ZA", EndfValue::Float(26056.0));
        s.insert("AWR", EndfValue::Float(55.454));
        s.insert("QM", EndfValue::Float(-8.5e5));
        s.insert("QI", EndfValue::Float(-8.5e5));
        s.insert("LR", EndfValue::Int(0));
        s.insert("NR", EndfValue::Int(1));
        s.insert("NP", EndfValue::Int(e.len() as i64));
        let mut t = EndfValue::new_dict();
        t.insert("NBT", int_list(&[e.len() as i64]));
        t.insert("INT", int_list(&[2]));
        t.insert("E", list(e));
        t.insert("xs", list(xs));
        s.insert("xstable", t);
        s
    }

    fn fixture() -> EndfValue {
        let mut tpid = EndfValue::new_dict();
        tpid.insert("TPID", EndfValue::Str("PARSER UNIT TEST".into()));
        let mut mf0 = EndfValue::new_dict();
        mf0.insert(0i64, tpid);

        let mut mf3 = EndfValue::new_dict();
        mf3.insert(1i64, mf3_section(1, &[1e-5, 1e6, 2e7], &[10.0, 5.5, 3.25]));
        mf3.insert(102i64, mf3_section(102, &[1e-5, 2e7], &[0.5, 1e-4]));

        let mut root = EndfValue::new_dict();
        root.insert(0i64, mf0);
        root.insert(3i64, mf3);
        root
    }

    fn float_list(v: &EndfValue) -> Vec<f64> {
        v.as_list().unwrap().iter().map(|x| x.as_ref().unwrap().as_float().unwrap()).collect()
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("endf_parser_unit_{}_{}.endf", std::process::id(), name))
    }

    // ----- MfMtSelector / SectionFilter -----

    #[test]
    fn selector_matches() {
        assert!(MfMtSelector::Mf(3).matches(3, 1));
        assert!(MfMtSelector::Mf(3).matches(3, 999));
        assert!(!MfMtSelector::Mf(3).matches(4, 1));
        assert!(MfMtSelector::MfMt(3, 1).matches(3, 1));
        assert!(!MfMtSelector::MfMt(3, 1).matches(3, 2));
        assert!(!MfMtSelector::MfMt(3, 1).matches(1, 3));
    }

    #[test]
    fn filter_constructors() {
        let ex = SectionFilter::excluding([MfMtSelector::Mf(1)]);
        assert!(ex.include.is_none());
        assert_eq!(ex.exclude.as_deref(), Some(&[MfMtSelector::Mf(1)][..]));
        let inc = SectionFilter::including(vec![MfMtSelector::MfMt(3, 1), MfMtSelector::Mf(4)]);
        assert!(inc.exclude.is_none());
        assert_eq!(inc.include.as_ref().unwrap().len(), 2);
        assert!(!inc.should_skip(3, 1));
        assert!(!inc.should_skip(4, 2));
        assert!(inc.should_skip(3, 2));
    }

    #[test]
    fn filter_empty_include_skips_everything() {
        let f = SectionFilter::including(Vec::<MfMtSelector>::new());
        assert!(f.should_skip(1, 451));
        assert!(f.should_skip(0, 0));
    }

    // ----- builder -----

    #[test]
    fn builder_accepts_all_known_formats() {
        for fmt in ["endf6", "endf6-ext", "jendl", "pendf", "errorr"] {
            assert!(EndfParser::builder().endf_format(fmt).build().is_ok(), "format {}", fmt);
        }
    }

    #[test]
    fn builder_rejects_unknown_format() {
        let err = EndfParser::builder().endf_format("endf7").build().err().expect("should fail");
        assert!(matches!(err, EndfError::RecipeParse { ref message } if message.contains("endf7")));
    }

    #[test]
    fn builder_missing_recipes_dir_is_error() {
        let dir = std::env::temp_dir().join(format!("endf_no_such_recipes_{}", std::process::id()));
        assert!(EndfParser::builder().recipes_dir(&dir).build().is_err());
    }

    #[test]
    fn default_parser_has_mf3_recipe() {
        let p = EndfParser::default();
        assert!(p.catalogue().get(3, 1).is_some());
        assert!(p.catalogue().get(3, 102).is_some());
    }

    // ----- write -----

    #[test]
    fn write_rejects_non_dict_top_level() {
        let p = EndfParser::new().unwrap();
        assert!(p.write(&EndfValue::Int(1)).is_err());
        assert!(p.write(&EndfValue::new_list()).is_err());
    }

    #[test]
    fn write_rejects_non_dict_mf_value() {
        let p = EndfParser::new().unwrap();
        let mut root = EndfValue::new_dict();
        root.insert(3i64, EndfValue::Int(5));
        assert!(p.write(&root).is_err());
    }

    #[test]
    fn write_empty_dict_emits_only_tend() {
        let p = EndfParser::new().unwrap();
        let out = p.write(&EndfValue::new_dict()).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(&lines[0][66..75], "  -1 0  0");
    }

    #[test]
    fn write_ignores_string_keys_at_mf_and_mt_level() {
        let p = EndfParser::new().unwrap();
        let mut with_junk = fixture();
        with_junk.insert("comment", EndfValue::Str("ignored".into()));
        with_junk.get_mut(3i64).unwrap().insert("note", EndfValue::Int(1));
        assert_eq!(p.write(&with_junk).unwrap(), p.write(&fixture()).unwrap());
    }

    #[test]
    fn write_structure_and_control_records() {
        let p = EndfParser::new().unwrap();
        let out = p.write(&fixture()).unwrap();
        let lines: Vec<&str> = out.lines().collect();

        // TPID first, with MAT/MF/MT = 0.
        assert!(lines[0].starts_with("PARSER UNIT TEST"));
        assert_eq!(&lines[0][66..75], "   0 0  0");

        let ctrl = |l: &str| l[66..75].to_string();
        let n = lines.len();
        assert_eq!(ctrl(lines[n - 1]), "  -1 0  0", "TEND");
        assert_eq!(ctrl(lines[n - 2]), "   0 0  0", "MEND");
        assert_eq!(ctrl(lines[n - 3]), "2625 0  0", "FEND uses MAT from sections");

        // Each MT ends with a SEND record.
        let sends: Vec<_> = lines.iter().filter(|l| ctrl(l) == "2625 3  0").collect();
        assert_eq!(sends.len(), 2);

        // Data lines carry line numbers by default and are 80 columns.
        let data_line = lines.iter().find(|l| ctrl(l) == "2625 3  1").unwrap();
        assert_eq!(data_line.len(), 80);
        assert_eq!(&data_line[75..80], "    1");
    }

    #[test]
    fn write_without_line_numbers() {
        let p = EndfParser::builder().include_linenum(false).build().unwrap();
        let out = p.write(&fixture()).unwrap();
        let data_line = out.lines().find(|l| &l[66..75] == "2625 3  1").unwrap();
        assert_eq!(data_line.len(), 75);
    }

    #[test]
    fn write_raw_string_section_verbatim() {
        let p = EndfParser::new().unwrap();
        let raw = format!("{:<66}{:>4}{:>2}{:>3}{:>5}", " 1.000000+0 2.000000+0", 2625, 99, 1, 1);
        let mut mf99 = EndfValue::new_dict();
        mf99.insert(1i64, EndfValue::Str(raw.clone()));
        let mut root = fixture();
        root.insert(99i64, mf99);
        let out = p.write(&root).unwrap();
        assert!(out.lines().any(|l| l == raw));
    }

    #[test]
    fn write_filtered_excluding_everything_drops_mend() {
        let p = EndfParser::new().unwrap();
        let f = SectionFilter::excluding([MfMtSelector::Mf(0), MfMtSelector::Mf(3)]);
        let out = p.write_filtered(&fixture(), &f).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 1, "only TEND expected, got:\n{}", out);
    }

    // ----- parse -----

    #[test]
    fn parse_empty_input_is_error() {
        let p = EndfParser::new().unwrap();
        assert!(p.parse("").is_err());
    }

    #[test]
    fn parse_garbage_is_error() {
        let p = EndfParser::new().unwrap();
        assert!(p.parse("this is not an ENDF file").is_err());
    }

    #[test]
    fn write_then_parse_roundtrip() {
        let p = EndfParser::new().unwrap();
        let text = p.write(&fixture()).unwrap();
        let parsed = p.parse(&text).unwrap();

        let s = parsed.get_path("3/1").unwrap();
        assert_eq!(s.get("MAT").unwrap().as_int(), Some(MAT));
        assert_eq!(s.get("ZA").unwrap().as_float(), Some(26056.0));
        assert_eq!(s.get("AWR").unwrap().as_float(), Some(55.454));
        assert_eq!(s.get("QM").unwrap().as_float(), Some(-8.5e5));
        // NR/NP are implied by the table lengths and are not stored.
        assert!(s.get("NP").is_none() && s.get("NR").is_none());
        assert_eq!(s.get_path("xstable/NBT").unwrap().as_list().unwrap().len(), 1);
        assert_eq!(float_list(s.get_path("xstable/E").unwrap()), vec![1e-5, 1e6, 2e7]);
        assert_eq!(float_list(s.get_path("xstable/xs").unwrap()), vec![10.0, 5.5, 3.25]);

        let s102 = parsed.get_path("3/102").unwrap();
        assert_eq!(float_list(s102.get_path("xstable/xs").unwrap()), vec![0.5, 1e-4]);

        // Writing the parsed data again yields identical text.
        assert_eq!(p.write(&parsed).unwrap(), text);
    }

    #[test]
    fn parse_keeps_section_order_sorted_by_mf_mt() {
        let p = EndfParser::new().unwrap();
        let parsed = p.parse(&p.write(&fixture()).unwrap()).unwrap();
        let mfs: Vec<_> = parsed.as_dict().unwrap().keys().cloned().collect();
        assert_eq!(mfs, vec![EndfKey::Int(0), EndfKey::Int(3)]);
        let mts: Vec<_> = parsed.get(3i64).unwrap().as_dict().unwrap().keys().cloned().collect();
        assert_eq!(mts, vec![EndfKey::Int(1), EndfKey::Int(102)]);
    }

    #[test]
    fn parse_section_without_recipe_is_raw_string() {
        let p = EndfParser::new().unwrap();
        assert!(p.catalogue().get(99, 1).is_none(), "test assumes no MF99 recipe");
        let raw = format!("{:<66}{:>4}{:>2}{:>3}{:>5}", " 1.000000+0 2.000000+0", 2625, 99, 1, 1);
        let mut mf99 = EndfValue::new_dict();
        mf99.insert(1i64, EndfValue::Str(raw.clone()));
        let mut root = fixture();
        root.insert(99i64, mf99);

        let parsed = p.parse(&p.write(&root).unwrap()).unwrap();
        assert_eq!(parsed.get_path("99/1").unwrap().as_str(), Some(raw.as_str()));
        assert!(parsed.get_path("3/1").unwrap().is_dict());
    }

    #[test]
    fn parse_filtered_skipped_section_writes_back_identically() {
        let p = EndfParser::new().unwrap();
        let text = p.write(&fixture()).unwrap();
        let f = SectionFilter::excluding([MfMtSelector::MfMt(3, 102)]);
        let parsed = p.parse_filtered(&text, &f).unwrap();
        assert!(parsed.get_path("3/102").unwrap().as_str().is_some());
        assert!(parsed.get_path("3/1").unwrap().is_dict());
        assert_eq!(p.write(&parsed).unwrap(), text);
    }

    #[test]
    fn modified_value_survives_roundtrip() {
        let p = EndfParser::new().unwrap();
        let mut parsed = p.parse(&p.write(&fixture()).unwrap()).unwrap();
        parsed.set_path("3/1/QM", EndfValue::Float(1.25e6));
        let reparsed = p.parse(&p.write(&parsed).unwrap()).unwrap();
        assert_eq!(reparsed.get_path("3/1/QM").unwrap().as_float(), Some(1.25e6));
    }

    // ----- file I/O -----

    #[test]
    fn write_file_and_parse_file() {
        let p = EndfParser::new().unwrap();
        let path = temp_path("io");
        let _ = std::fs::remove_file(&path);
        p.write_file(&path, &fixture()).unwrap();
        let parsed = p.parse_file(&path).unwrap();
        assert_eq!(parsed.get_path("3/1/xstable/E").unwrap().as_list().unwrap().len(), 3);

        let filtered = p
            .parse_file_filtered(&path, &SectionFilter::including([MfMtSelector::MfMt(3, 1)]))
            .unwrap();
        assert!(filtered.get_path("3/1").unwrap().is_dict());
        assert!(filtered.get_path("3/102").unwrap().as_str().is_some());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn write_file_filtered_refuses_existing_and_overwrite_replaces() {
        let p = EndfParser::new().unwrap();
        let path = temp_path("filtered");
        std::fs::write(&path, "old").unwrap();
        // Keep MF0 so the output still has a TPID line and can be re-parsed.
        let f = SectionFilter::including([MfMtSelector::Mf(0), MfMtSelector::MfMt(3, 1)]);

        let err = p.write_file_filtered(&path, &fixture(), &f).unwrap_err();
        assert!(matches!(err, EndfError::FileExists { .. }));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");

        p.write_file_filtered_overwrite(&path, &fixture(), &f).unwrap();
        let parsed = p.parse_file(&path).unwrap();
        assert!(parsed.get_path("3/1").is_some());
        assert!(parsed.get_path("3/102").is_none());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn parse_file_missing_is_io_error() {
        let p = EndfParser::new().unwrap();
        let err = p.parse_file(&temp_path("does_not_exist")).unwrap_err();
        assert!(matches!(err, EndfError::Io(_)));
    }

    /// The tape header's MAT field holds the tape number; SEND/FEND records
    /// must use the material number from the material sections instead.
    #[test]
    fn write_ignores_tpid_tape_number_for_mat() {
        let p = EndfParser::new().unwrap();
        let mut data = p.parse(&p.write(&fixture()).unwrap()).unwrap();
        data.set_path("0/0/MAT", EndfValue::Int(1));
        let text = p.write(&data).unwrap();
        assert!(text.lines().next().unwrap().ends_with("   1 0  0"), "TPID keeps tape number");
        assert!(text.lines().any(|l| &l[66..75] == "2625 3  0"), "SEND uses material MAT");
        let back = p.parse(&text).expect("written output must be re-parseable");
        assert_eq!(back.get_path("0/0/MAT").unwrap().as_int(), Some(1));
    }

    #[test]
    fn parse_and_write_non_ascii_description() {
        // Accented names in TEXT records must not shift columns or panic.
        let p = EndfParser::new().unwrap();
        let mut data = fixture();
        data.set_path("0/0/TPID", EndfValue::Str("Tape by J. Müller and Å. Ångström".into()));
        let text = p.write(&data).unwrap();
        let back = p.parse(&text).unwrap();
        let tpid = back.get_path("0/0/TAPEDESCR").unwrap().as_str().unwrap();
        assert_eq!(tpid.trim_end(), "Tape by J. Müller and Å. Ångström");
        assert_eq!(back.get_path("3/1/ZA").unwrap().as_float(), Some(26056.0));
    }
}
