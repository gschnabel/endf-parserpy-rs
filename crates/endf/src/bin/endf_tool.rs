//! endf-tool: Command-line interface for the ENDF-6 parser toolkit.
//!
//! Subcommands:
//!   endf2json   Convert ENDF to JSON
//!   json2endf   Convert JSON to ENDF
//!   validate    Validate ENDF files for compliance
//!   compare     Compare two ENDF files
//!   convert     Convert between ENDF and JSON (unified)

use clap::{Args, Parser, Subcommand};
use endf::endf_path::EndfPath;
use endf::json;
use endf::parser::EndfParser;
use endf::value::{EndfKey, EndfValue};
use std::path::Path;
use std::process;

// ---------------------------------------------------------------------------
// CLI structure
// ---------------------------------------------------------------------------

#[derive(Parser)]
#[command(name = "endf-tool", about = "ENDF-6 file conversion and analysis utility")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Convert ENDF to JSON
    Endf2json {
        /// Input ENDF file (or - for stdin)
        input: String,
        /// Output JSON file (or - for stdout)
        output: String,
        /// Pretty-print JSON output
        #[arg(long)]
        pretty: bool,
        /// Use tagged JSON for lossless type roundtrip
        #[arg(long)]
        lossless: bool,
        /// Number of parallel parsing threads (0=auto, 1=sequential)
        #[arg(long, default_value = "1")]
        threads: usize,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Convert JSON to ENDF
    Json2endf {
        /// Input JSON file
        input: String,
        /// Output ENDF file (or - for stdout)
        output: String,
        /// Number of parallel parsing threads (0=auto, 1=sequential)
        #[arg(long, default_value = "1")]
        threads: usize,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Convert between ENDF and JSON (unified)
    Convert {
        /// Source file
        source: String,
        /// Destination file
        dest: String,
        /// Destination format
        #[arg(long, value_parser = ["endf", "json"])]
        to: String,
        /// JSON indent level (only for --to json)
        #[arg(long)]
        indent: Option<usize>,
        /// Use tagged JSON for lossless type roundtrip
        #[arg(long)]
        lossless: bool,
        /// Number of parallel parsing threads (0=auto, 1=sequential)
        #[arg(long, default_value = "1")]
        threads: usize,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Validate ENDF files for compliance
    Validate {
        /// ENDF files to validate (glob patterns supported)
        files: Vec<String>,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Display a section or variable from an ENDF file
    Show {
        /// Path to the element (e.g., "1/451/ZA" or "3/1/xstable")
        endfpath: String,
        /// ENDF file to inspect
        file: String,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Replace a section or variable in ENDF file(s) from a source file
    Replace {
        /// Path to the element to replace (e.g., "1/451/ZA" or "3/1")
        endfpath: String,
        /// Source file to extract the replacement from
        source: String,
        /// Destination file(s) to replace in
        dest: Vec<String>,
        /// Disable backup file creation
        #[arg(short = 'n', long)]
        no_backup: bool,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Insert description text into MF1/MT451 (reads from stdin)
    InsertText {
        /// ENDF file to modify
        file: String,
        /// Insert after this line number (0 = beginning)
        #[arg(short = 'l', long, default_value = "0")]
        line: usize,
        /// Disable backup file creation
        #[arg(short = 'n', long)]
        no_backup: bool,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Update/regenerate the MF1/MT451 directory listing
    UpdateDirectory {
        /// ENDF file to modify
        file: String,
        /// Disable backup file creation
        #[arg(short = 'n', long)]
        no_backup: bool,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Search ENDF files using query expressions
    Match {
        /// ENDF files to search (glob patterns supported)
        files: Vec<String>,
        /// Query expression (e.g., "/1/451/ZA > 92000")
        #[arg(short = 'q', long)]
        query: String,
        #[command(flatten)]
        common: CommonOpts,
    },
    /// Compare two ENDF files
    Compare {
        /// First ENDF file
        file1: String,
        /// Second ENDF file
        file2: String,
        /// Absolute tolerance for float comparison
        #[arg(long, default_value = "1e-8")]
        atol: f64,
        /// Relative tolerance for float comparison
        #[arg(long, default_value = "1e-6")]
        rtol: f64,
        #[command(flatten)]
        common: CommonOpts,
    },
}

/// Common parser/writer options shared across all subcommands.
/// These mirror the Python endf-parserpy CLI flags.
#[derive(Args, Clone)]
struct CommonOpts {
    /// ENDF format flavour (endf6, endf6-ext, jendl, pendf, errorr)
    #[arg(long, default_value = "endf6-ext")]
    endf_format: String,
    /// Load recipes from directory (overrides --endf-format)
    #[arg(long)]
    recipes_dir: Option<String>,
    /// Tolerate number mismatches in constant fields
    #[arg(long)]
    ignore_number_mismatch: bool,
    /// Tolerate non-zero values in zero-expected fields
    #[arg(long)]
    ignore_zero_mismatch: bool,
    /// Tolerate inconsistent variable assignments
    #[arg(long)]
    ignore_varspec_mismatch: bool,
    /// Use approximate comparison for field validation
    #[arg(long)]
    fuzzy_matching: bool,
    /// Strip spaces inside numeric fields
    #[arg(long)]
    accept_spaces: bool,
    /// Skip blank lines without error
    #[arg(long)]
    ignore_blank_lines: bool,
    /// Skip SEND/FEND/MEND/TEND validation
    #[arg(long)]
    ignore_send_records: bool,
    /// Allow missing TPID record
    #[arg(long)]
    ignore_missing_tpid: bool,
    /// Preserve original float field strings for byte-exact roundtrip
    #[arg(long)]
    preserve_value_strings: bool,
    /// Append line numbers to output
    #[arg(long)]
    include_linenum: bool,
    /// Use sign slot for extra precision on positive numbers
    #[arg(long)]
    abuse_signpos: bool,
    /// Drop leading zero in decimal form for extra precision
    #[arg(long)]
    skip_intzero: bool,
    /// Prefer decimal over scientific when it gives more precision
    #[arg(long)]
    prefer_noexp: bool,
    /// Keep the 'E' character in scientific notation
    #[arg(long)]
    keep_e: bool,
    /// Reject float values in integer fields even when integer-valued
    #[arg(long)]
    strict_datatypes: bool,
    /// Write zero fields as blanks in boundary records
    #[arg(long)]
    zero_as_blank: bool,
    /// Continue parsing on failure (store raw sections)
    #[arg(long)]
    nofail: bool,
    /// Shorthand: enable all ignore_*_mismatch options
    #[arg(long)]
    ignore_mismatches: bool,
}

// ---------------------------------------------------------------------------
// Parser construction from CommonOpts
// ---------------------------------------------------------------------------

fn build_parser(opts: &CommonOpts) -> EndfParser {
    let mut builder = EndfParser::builder();

    if let Some(ref dir) = opts.recipes_dir {
        builder = builder.recipes_dir(dir.as_str());
    } else {
        builder = builder.endf_format(&opts.endf_format);
    }

    let ignore_num = opts.ignore_number_mismatch || opts.ignore_mismatches;
    let ignore_zero = opts.ignore_zero_mismatch || opts.ignore_mismatches;
    let ignore_var = opts.ignore_varspec_mismatch || opts.ignore_mismatches;

    builder = builder
        .ignore_number_mismatch(ignore_num)
        .ignore_zero_mismatch(ignore_zero)
        .ignore_varspec_mismatch(ignore_var)
        .fuzzy_matching(opts.fuzzy_matching)
        .accept_spaces(opts.accept_spaces)
        .ignore_blank_lines(opts.ignore_blank_lines)
        .ignore_send_records(opts.ignore_send_records)
        .ignore_missing_tpid(opts.ignore_missing_tpid)
        .preserve_value_strings(opts.preserve_value_strings)
        .nofail(opts.nofail);

    // Write options (only applied when explicitly set; otherwise use defaults)
    if opts.include_linenum { builder = builder.include_linenum(true); }
    if opts.abuse_signpos { builder = builder.abuse_signpos(true); }
    if opts.skip_intzero { builder = builder.skip_intzero(true); }
    if opts.prefer_noexp { builder = builder.prefer_noexp(true); }
    if opts.keep_e { builder = builder.keep_e(true); }
    if opts.strict_datatypes { builder = builder.strict_datatypes(true); }
    if opts.zero_as_blank { builder = builder.zero_as_blank(true); }

    builder.build().unwrap_or_else(|e| {
        eprintln!("Error creating parser: {}", e);
        process::exit(1);
    })
}


// ---------------------------------------------------------------------------
// Parse file with optional parallel support
// ---------------------------------------------------------------------------

fn parse_file(parser: &EndfParser, path: &str, threads: usize) -> EndfValue {
    eprintln!("Parsing {}{}...", path,
        if threads != 1 { format!(" ({} threads)", threads) } else { String::new() });

    #[cfg(feature = "parallel")]
    if threads != 1 {
        let _ = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global();
    }

    #[cfg(feature = "parallel")]
    let result = if threads == 1 {
        parser.parse_file(Path::new(path))
    } else {
        parser.parse_file_parallel(Path::new(path))
    };
    #[cfg(not(feature = "parallel"))]
    let result = parser.parse_file(Path::new(path));

    result.unwrap_or_else(|e| {
        eprintln!("Parse error: {}", e);
        process::exit(1);
    })
}

// ---------------------------------------------------------------------------
// Subcommand implementations
// ---------------------------------------------------------------------------

fn cmd_endf2json(input: &str, output: &str, pretty: bool, lossless: bool,
                 threads: usize, common: &CommonOpts) {
    let parser = build_parser(common);
    let data = parse_file(&parser, input, threads);

    eprintln!("Writing {}...", output);
    let json_str = if lossless {
        if pretty {
            serde_json::to_string_pretty(&data)
        } else {
            serde_json::to_string(&data)
        }
    } else {
        json::to_json_string(&data, pretty)
    }.unwrap_or_else(|e| {
        eprintln!("JSON serialization error: {}", e);
        process::exit(1);
    });

    write_output(output, &json_str);
    eprintln!("Done.");
}

/// Read JSON in either format. Lossless JSON is recognized by its type tag: the
/// top level is an object with the single key `"Dict"`, whereas the top-level
/// keys of human-friendly JSON are MF numbers.
fn data_from_json(json_str: &str) -> serde_json::Result<EndfValue> {
    let value: serde_json::Value = serde_json::from_str(json_str)?;
    let lossless = value.as_object().is_some_and(|o| o.len() == 1 && o.contains_key("Dict"));
    if lossless {
        // Parse the text again: `value` has lost the order of the keys.
        serde_json::from_str(json_str)
    } else {
        Ok(json::json_to_endf(&value))
    }
}

fn cmd_json2endf(input: &str, output: &str, _threads: usize, common: &CommonOpts) {
    let parser = build_parser(common);

    eprintln!("Reading {}...", input);
    let json_str = std::fs::read_to_string(input).unwrap_or_else(|e| {
        eprintln!("Read error: {}", e);
        process::exit(1);
    });

    let data = data_from_json(&json_str).unwrap_or_else(|e| {
        eprintln!("JSON parse error: {}", e);
        process::exit(1);
    });

    eprintln!("Writing {}...", output);
    let endf_text = parser.write(&data).unwrap_or_else(|e| {
        eprintln!("Write error: {}", e);
        process::exit(1);
    });

    write_output(output, &endf_text);
    eprintln!("Done.");
}

fn cmd_convert(source: &str, dest: &str, to: &str, indent: Option<usize>,
               lossless: bool, threads: usize, common: &CommonOpts) {
    if Path::new(dest).exists() {
        eprintln!("Error: destination file already exists: {}", dest);
        process::exit(1);
    }
    match to {
        "json" => {
            let pretty = indent.is_some();
            cmd_endf2json(source, dest, pretty, lossless, threads, common);
        }
        "endf" => {
            cmd_json2endf(source, dest, threads, common);
        }
        _ => unreachable!("clap validates --to values"),
    }
}

fn cmd_validate(files: &[String], common: &CommonOpts) {
    let files = expand_globs(files);
    if files.is_empty() {
        eprintln!("No files specified.");
        process::exit(1);
    }

    let parser = build_parser(common);
    let mut any_failed = false;
    let mut results: Vec<(String, &str)> = Vec::new();

    for file in &files {
        match parser.parse_file(Path::new(file)) {
            Ok(_) => {
                results.push((file.clone(), "ok"));
            }
            Err(e) => {
                any_failed = true;
                results.push((file.clone(), "FAILED"));
                eprintln!("{}", "=".repeat(80));
                eprintln!("Validation of {} failed:", file);
                eprintln!("{}", e);
            }
        }
    }

    eprintln!();
    eprintln!("========== VALIDATION SUMMARY ==========");
    for (file, status) in &results {
        eprintln!("  {} - {}", status, file);
    }

    if any_failed {
        process::exit(1);
    }
}

fn cmd_compare(file1: &str, file2: &str, atol: f64, rtol: f64, common: &CommonOpts) {
    let parser = build_parser(common);
    let data1 = parse_file(&parser, file1, 1);
    let data2 = parse_file(&parser, file2, 1);

    let mut diffs: Vec<String> = Vec::new();
    compare_values(&data1, &data2, "", atol, rtol, &mut diffs);

    if diffs.is_empty() {
        eprintln!("Files are equal (within tolerance atol={}, rtol={}).", atol, rtol);
    } else {
        eprintln!("Files differ ({} differences found):", diffs.len());
        for (i, diff) in diffs.iter().enumerate() {
            if i >= 100 {
                eprintln!("  ... and {} more differences", diffs.len() - 100);
                break;
            }
            eprintln!("  {}", diff);
        }
        process::exit(1);
    }
}

// ---------------------------------------------------------------------------
// Comparison engine
// ---------------------------------------------------------------------------

fn floats_close(a: f64, b: f64, atol: f64, rtol: f64) -> bool {
    if a == b { return true; }
    (a - b).abs() <= atol + rtol * b.abs()
}

fn compare_values(
    a: &EndfValue, b: &EndfValue,
    path: &str, atol: f64, rtol: f64,
    diffs: &mut Vec<String>,
) {
    if diffs.len() > 1000 { return; }

    match (a, b) {
        (EndfValue::Int(x), EndfValue::Int(y)) => {
            if x != y {
                diffs.push(format!("{}: Int {} vs {}", path, x, y));
            }
        }
        (EndfValue::Float(x), EndfValue::Float(y))
        | (EndfValue::PreservedFloat(x, _), EndfValue::Float(y))
        | (EndfValue::Float(x), EndfValue::PreservedFloat(y, _))
        | (EndfValue::PreservedFloat(x, _), EndfValue::PreservedFloat(y, _)) => {
            if !floats_close(*x, *y, atol, rtol) {
                diffs.push(format!("{}: Float {} vs {}", path, x, y));
            }
        }
        (EndfValue::Int(x), EndfValue::Float(y))
        | (EndfValue::Float(y), EndfValue::Int(x))
        | (EndfValue::Int(x), EndfValue::PreservedFloat(y, _))
        | (EndfValue::PreservedFloat(y, _), EndfValue::Int(x)) => {
            if !floats_close(*x as f64, *y, atol, rtol) {
                diffs.push(format!("{}: {} vs {}", path, x, y));
            }
        }
        (EndfValue::Str(x), EndfValue::Str(y)) => {
            if x.trim_end() != y.trim_end() {
                diffs.push(format!("{}: Str {:?} vs {:?}", path, x.trim_end(), y.trim_end()));
            }
        }
        (EndfValue::Dict(da), EndfValue::Dict(db)) => {
            for key in da.keys() {
                if !db.contains_key(key) {
                    diffs.push(format!("{}/{}: only in first file", path, key));
                }
            }
            for key in db.keys() {
                if !da.contains_key(key) {
                    diffs.push(format!("{}/{}: only in second file", path, key));
                }
            }
            for (key, val_a) in da {
                if let Some(val_b) = db.get(key) {
                    let child = format!("{}/{}", path, key);
                    compare_values(val_a, val_b, &child, atol, rtol, diffs);
                }
            }
        }
        (EndfValue::List(la), EndfValue::List(lb)) => {
            if la.len() != lb.len() {
                diffs.push(format!("{}: List length {} vs {}", path, la.len(), lb.len()));
                return;
            }
            for (i, (ea, eb)) in la.iter().zip(lb.iter()).enumerate() {
                let child = format!("{}[{}]", path, i);
                match (ea, eb) {
                    (Some(va), Some(vb)) => compare_values(va, vb, &child, atol, rtol, diffs),
                    (None, None) => {}
                    _ => diffs.push(format!("{}: Some vs None", child)),
                }
            }
        }
        _ => {
            let tn = |v: &EndfValue| match v {
                EndfValue::Int(_) => "Int",
                EndfValue::Float(_) | EndfValue::PreservedFloat(_, _) => "Float",
                EndfValue::Str(_) => "Str",
                EndfValue::Dict(_) => "Dict",
                EndfValue::List(_) => "List",
            };
            diffs.push(format!("{}: type mismatch ({} vs {})", path, tn(a), tn(b)));
        }
    }
}

fn cmd_show(endfpath_str: &str, file: &str, common: &CommonOpts) {
    let path = EndfPath::parse(endfpath_str).unwrap_or_else(|e| {
        eprintln!("Invalid path '{}': {}", endfpath_str, e);
        process::exit(1);
    });

    let parser = build_parser(common);
    let filter = path.to_include_filter();
    let data = parser
        .parse_file_filtered(Path::new(file), &filter)
        .unwrap_or_else(|e| {
            eprintln!("Parse error: {}", e);
            process::exit(1);
        });

    match path.get(&data) {
        Some(element) => display_element(element),
        None => {
            eprintln!("Path {} not found in {}", path, file);
            process::exit(1);
        }
    }
}

/// Display an EndfValue element — scalars are printed directly,
/// containers show one level of their contents with aligned columns.
fn display_element(val: &EndfValue) {
    match val {
        EndfValue::Int(n) => println!("{}", n),
        EndfValue::Float(f) | EndfValue::PreservedFloat(f, _) => println!("{}", f),
        EndfValue::Str(s) => println!("{}", s),
        EndfValue::Dict(d) => {
            let entries: Vec<(String, &EndfValue)> = d
                .iter()
                .map(|(k, v)| (format!("{}", k), v))
                .collect();
            display_entries(&entries);
        }
        EndfValue::List(l) => {
            let entries: Vec<(String, &EndfValue)> = l
                .iter()
                .enumerate()
                .filter_map(|(i, opt)| opt.as_ref().map(|v| (format!("{}", i), v)))
                .collect();
            display_entries(&entries);
        }
    }
}

fn display_entries(entries: &[(String, &EndfValue)]) {
    if entries.is_empty() {
        println!("(empty)");
        return;
    }
    let max_key_len = entries.iter().map(|(k, _)| k.len() + 1).max().unwrap_or(1);
    for (key, val) in entries {
        let label = format!("/{}", key);
        match val {
            EndfValue::Int(n) => println!("{:<w$}  {}", label, n, w = max_key_len + 1),
            EndfValue::Float(f) | EndfValue::PreservedFloat(f, _) => {
                println!("{:<w$}  {}", label, f, w = max_key_len + 1)
            }
            EndfValue::Str(s) => println!("{:<w$}  {}", label, s.trim(), w = max_key_len + 1),
            EndfValue::Dict(_) | EndfValue::List(_) => {
                println!("{:<w$}  <subsection or array>", label, w = max_key_len + 1)
            }
        }
    }
}

fn cmd_match(files: &[String], query: &str, common: &CommonOpts) {
    let files = expand_globs(files);
    if files.is_empty() {
        eprintln!("No files specified.");
        process::exit(1);
    }

    let parser = build_parser(common);
    let mut any_failed = false;

    for file in &files {
        let data = match parser.parse_file(Path::new(file)) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("Parse failed for {}: {}", file, e);
                any_failed = true;
                continue;
            }
        };

        match endf::match_query::evaluate_query_with_matches(query, &data) {
            Ok((true, assignments)) => {
                println!("match: {}", file);
                for (path, value) in &assignments {
                    println!("  {} = {}", path, value);
                }
            }
            Ok((false, _)) => {
                // No match — silent.
            }
            Err(e) => {
                eprintln!("Query error on {}: {}", file, e);
                any_failed = true;
            }
        }
    }

    if any_failed {
        process::exit(1);
    }
}

fn cmd_replace(endfpath_str: &str, source: &str, dests_raw: &[String],
               no_backup: bool, common: &CommonOpts) {
    let dests = expand_globs(dests_raw);
    let path = EndfPath::parse(endfpath_str).unwrap_or_else(|e| {
        eprintln!("Invalid path '{}': {}", endfpath_str, e);
        process::exit(1);
    });

    // For sub-section replacement (path > 2 elements), enable
    // preserve_value_strings to keep formatting of untouched fields.
    let mut opts = common.clone();
    opts.ignore_send_records = true;
    opts.ignore_missing_tpid = true;
    if path.len() > 2 {
        opts.preserve_value_strings = true;
    }

    let parser = build_parser(&opts);
    let filter = if path.len() <= 2 {
        endf::parser::SectionFilter::default()
    } else {
        path.to_include_filter()
    };

    // Extract replacement value from source
    let source_data = parser
        .parse_file_filtered(Path::new(source), &filter)
        .unwrap_or_else(|e| {
            eprintln!("Parse error on source {}: {}", source, e);
            process::exit(1);
        });
    let replacement = path.get(&source_data).unwrap_or_else(|| {
        eprintln!("Path {} not found in source {}", path, source);
        process::exit(1);
    }).clone();

    // Apply to each destination
    for dest in &dests {
        let dest_path = Path::new(dest);
        if !dest_path.exists() {
            eprintln!("Destination file not found: {}", dest);
            process::exit(1);
        }
        let mut dest_data = parser
            .parse_file_filtered(dest_path, &filter)
            .unwrap_or_else(|e| {
                eprintln!("Parse error on {}: {}", dest, e);
                process::exit(1);
            });
        path.set(&mut dest_data, replacement.clone()).unwrap_or_else(|e| {
            eprintln!("Set error on {}: {}", dest, e);
            process::exit(1);
        });
        if !no_backup {
            create_backup(dest_path);
        }
        parser
            .write_file_overwrite(dest_path, &dest_data)
            .unwrap_or_else(|e| {
                eprintln!("Write error on {}: {}", dest, e);
                process::exit(1);
            });
        eprintln!("Replaced {} in {}", path, dest);
    }
}

fn cmd_insert_text(file: &str, line_no: usize, no_backup: bool, common: &CommonOpts) {
    let mut opts = common.clone();
    opts.ignore_send_records = true;
    opts.ignore_missing_tpid = true;
    let parser = build_parser(&opts);

    let filter = endf::parser::SectionFilter::including([
        endf::parser::MfMtSelector::MfMt(1, 451),
    ]);
    let mut data = parser
        .parse_file_filtered(Path::new(file), &filter)
        .unwrap_or_else(|e| {
            eprintln!("Parse error: {}", e);
            process::exit(1);
        });

    // Read text from stdin
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).unwrap_or_else(|e| {
        eprintln!("Stdin read error: {}", e);
        process::exit(1);
    });

    // Get existing description
    let descr_path = EndfPath::parse("1/451/DESCRIPTION").unwrap();
    let mut lines: Vec<String> = Vec::new();
    if let Some(descr) = descr_path.get(&data) {
        if let Some(d) = descr.as_dict() {
            let mut keys: Vec<i64> = d.keys().filter_map(|k| {
                if let EndfKey::Int(n) = k { Some(*n) } else { None }
            }).collect();
            keys.sort();
            for k in keys {
                if let Some(val) = d.get(&EndfKey::Int(k)) {
                    lines.push(val.as_str().unwrap_or("").to_string());
                }
            }
        }
    }

    // Insert new text at the specified position
    let new_lines: Vec<&str> = text.lines().collect();
    let mut result_lines: Vec<String> = Vec::new();
    result_lines.extend(lines[..line_no.min(lines.len())].iter().cloned());
    result_lines.extend(new_lines.iter().map(|s| s.to_string()));
    if line_no < lines.len() {
        result_lines.extend(lines[line_no..].iter().cloned());
    }

    // Rebuild DESCRIPTION dict (1-based keys, padded to 66 chars)
    let mut descr_dict = EndfValue::new_dict();
    for (i, line) in result_lines.iter().enumerate() {
        descr_dict.insert(
            EndfKey::Int((i + 1) as i64),
            EndfValue::Str(format!("{:<66}", line)),
        );
    }
    let nwd = (result_lines.len() + 5) as i64;

    // Update data
    if let Some(mt451) = data
        .get_mut(EndfKey::Int(1))
        .and_then(|mf| mf.get_mut(EndfKey::Int(451)))
    {
        mt451.insert("DESCRIPTION", descr_dict);
        mt451.insert("NWD", EndfValue::Int(nwd));
    }

    // Update directory (line counts changed)
    update_directory(&mut data, &parser);

    // Write back
    let file_path = Path::new(file);
    if !no_backup {
        create_backup(file_path);
    }
    parser
        .write_file_overwrite(file_path, &data)
        .unwrap_or_else(|e| {
            eprintln!("Write error: {}", e);
            process::exit(1);
        });
    eprintln!("Inserted {} lines of text into MF1/MT451 of {}", new_lines.len(), file);
}

fn cmd_update_directory(file: &str, no_backup: bool, common: &CommonOpts) {
    let mut opts = common.clone();
    opts.ignore_send_records = true;
    opts.ignore_missing_tpid = true;
    let parser = build_parser(&opts);

    let filter = endf::parser::SectionFilter::including([
        endf::parser::MfMtSelector::MfMt(1, 451),
    ]);
    let mut data = parser
        .parse_file_filtered(Path::new(file), &filter)
        .unwrap_or_else(|e| {
            eprintln!("Parse error: {}", e);
            process::exit(1);
        });

    update_directory(&mut data, &parser);

    let file_path = Path::new(file);
    if !no_backup {
        create_backup(file_path);
    }
    parser
        .write_file_overwrite(file_path, &data)
        .unwrap_or_else(|e| {
            eprintln!("Write error: {}", e);
            process::exit(1);
        });
    eprintln!("Updated directory in {}", file);
}

// ---------------------------------------------------------------------------
// Backup helper
// ---------------------------------------------------------------------------

/// Create a backup of `path` by renaming it to `path.bak` (or
/// `path.bak.bak`, etc., up to 10 levels). On Unix, uses hard-link +
/// unlink for atomicity. Matches Python endf-parserpy's
/// `create_backup_file` behaviour.
fn create_backup(path: &Path) {
    let original = path.to_path_buf();
    let mut backup = original.clone();
    for _ in 0..10 {
        let mut name = backup
            .file_name()
            .unwrap_or_default()
            .to_os_string();
        name.push(".bak");
        backup.set_file_name(name);
        // Try atomic rename (hard-link + unlink on Unix, rename on other)
        match atomic_rename(&original, &backup) {
            Ok(()) => return,
            Err(_) => continue,
        }
    }
    eprintln!(
        "Warning: could not create backup for {}",
        path.display()
    );
}

fn atomic_rename(src: &Path, dst: &Path) -> std::io::Result<()> {
    // If dst already exists, we can't hard-link to it.
    if dst.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "backup target exists",
        ));
    }
    #[cfg(unix)]
    {
        std::fs::hard_link(src, dst)?;
        std::fs::remove_file(src)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::rename(src, dst)
    }
}

// ---------------------------------------------------------------------------
// update_directory: recompute MF1/MT451 directory metadata
// ---------------------------------------------------------------------------

/// Recompute the MF1/MT451 directory (the index listing all MF/MT
/// sections, their line counts, and modification flags). This requires
/// serializing the full file to count lines per section.
///
/// Updates NXC, MFx, MTx, NCx, MOD in `data[1][451]`.
fn update_directory(data: &mut EndfValue, parser: &EndfParser) {
    use endf::sections;

    // Serialize to text so we can count lines per section.
    let text = parser.write(data).unwrap_or_else(|e| {
        eprintln!("Write error during directory update: {}", e);
        process::exit(1);
    });

    let lines: Vec<&str> = text.lines().collect();
    let read_opts = {
        let mut r = endf::options::ReadOpts::default();
        r.ignore_missing_tpid = true;
        r.ignore_send_records = true;
        r.ignore_blank_lines = true;
        r
    };
    let section_map = sections::split_sections(&lines, &read_opts).unwrap_or_else(|e| {
        eprintln!("Section split error during directory update: {}", e);
        process::exit(1);
    });

    // Count lines per (MF, MT), excluding MF=0 (tape head).
    let mut counts: std::collections::BTreeMap<(i32, i32), usize> = std::collections::BTreeMap::new();
    let mut numsecs = 0usize;
    for (&mf, mt_map) in &section_map {
        if mf == 0 { continue; }
        for (&mt, section_lines) in mt_map {
            numsecs += 1;
            counts.insert((mf, mt), section_lines.len());
        }
    }

    // Get NWD from the current data.
    let nwd = data
        .get(EndfKey::Int(1))
        .and_then(|mf| mf.get(EndfKey::Int(451)))
        .and_then(|mt| mt.get("NWD"))
        .and_then(|v| v.as_int())
        .unwrap_or(0) as usize;

    // MF1/MT451 length = 4 header lines + NWD description lines + numsecs directory entries
    counts.insert((1, 451), 4 + nwd + numsecs);

    // Preserve existing MOD values.
    let mut old_mod: std::collections::HashMap<(i64, i64), i64> = std::collections::HashMap::new();
    if let Some(mt451) = data.get(EndfKey::Int(1)).and_then(|mf| mf.get(EndfKey::Int(451))) {
        if let (Some(mfx), Some(mtx), Some(modv)) = (
            mt451.get("MFx").and_then(|v| v.as_dict()),
            mt451.get("MTx").and_then(|v| v.as_dict()),
            mt451.get("MOD").and_then(|v| v.as_dict()),
        ) {
            for (key, mf_val) in mfx {
                if let (Some(mf), Some(mt), Some(m)) = (
                    mf_val.as_int(),
                    mtx.get(key).and_then(|v| v.as_int()),
                    modv.get(key).and_then(|v| v.as_int()),
                ) {
                    old_mod.insert((mf, mt), m);
                }
            }
        }
    }

    // Build new directory arrays.
    let mut mfx = EndfValue::new_dict();
    let mut mtx = EndfValue::new_dict();
    let mut ncx = EndfValue::new_dict();
    let mut modv = EndfValue::new_dict();

    for (i, (&(mf, mt), &count)) in counts.iter().enumerate() {
        let idx = EndfKey::Int((i + 1) as i64);
        mfx.insert(idx.clone(), EndfValue::Int(mf as i64));
        mtx.insert(idx.clone(), EndfValue::Int(mt as i64));
        ncx.insert(idx.clone(), EndfValue::Int(count as i64));
        let m = old_mod.get(&(mf as i64, mt as i64)).copied().unwrap_or(0);
        modv.insert(idx, EndfValue::Int(m));
    }

    // Update MT451
    if let Some(mt451) = data
        .get_mut(EndfKey::Int(1))
        .and_then(|mf| mf.get_mut(EndfKey::Int(451)))
    {
        mt451.insert("NXC", EndfValue::Int(numsecs as i64));
        mt451.insert("MFx", mfx);
        mt451.insert("MTx", mtx);
        mt451.insert("NCx", ncx);
        mt451.insert("MOD", modv);
    }
}

// ---------------------------------------------------------------------------
// Output helper
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Glob expansion
// ---------------------------------------------------------------------------

/// Expand a list of file paths, treating each as a potential glob pattern.
/// Non-matching patterns are returned as-is (so the error is caught later
/// when the file doesn't exist).
fn expand_globs(patterns: &[String]) -> Vec<String> {
    let mut result = Vec::new();
    for pattern in patterns {
        match glob::glob(pattern) {
            Ok(paths) => {
                let mut found = false;
                for entry in paths.flatten() {
                    result.push(entry.to_string_lossy().to_string());
                    found = true;
                }
                if !found {
                    // No match — keep the literal pattern so a meaningful
                    // "file not found" error can be reported later.
                    result.push(pattern.clone());
                }
            }
            Err(_) => {
                result.push(pattern.clone());
            }
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Output helper
// ---------------------------------------------------------------------------

fn write_output(path: &str, content: &str) {
    if path == "-" {
        println!("{}", content);
    } else {
        std::fs::write(path, content).unwrap_or_else(|e| {
            eprintln!("Write error: {}", e);
            process::exit(1);
        });
    }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Commands::Endf2json { input, output, pretty, lossless, threads, common } => {
            cmd_endf2json(&input, &output, pretty, lossless, threads, &common);
        }
        Commands::Json2endf { input, output, threads, common } => {
            cmd_json2endf(&input, &output, threads, &common);
        }
        Commands::Convert { source, dest, to, indent, lossless, threads, common } => {
            cmd_convert(&source, &dest, &to, indent, lossless, threads, &common);
        }
        Commands::Validate { files, common } => {
            cmd_validate(&files, &common);
        }
        Commands::Show { endfpath, file, common } => {
            cmd_show(&endfpath, &file, &common);
        }
        Commands::Match { files, query, common } => {
            cmd_match(&files, &query, &common);
        }
        Commands::Replace { endfpath, source, dest, no_backup, common } => {
            cmd_replace(&endfpath, &source, &dest, no_backup, &common);
        }
        Commands::InsertText { file, line, no_backup, common } => {
            cmd_insert_text(&file, line, no_backup, &common);
        }
        Commands::UpdateDirectory { file, no_backup, common } => {
            cmd_update_directory(&file, no_backup, &common);
        }
        Commands::Compare { file1, file2, atol, rtol, common } => {
            cmd_compare(&file1, &file2, atol, rtol, &common);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use endf::options::WriteOpts;
    use endf::records::{write_cont, write_dir, write_text, ContRecord, CtrlRecord, DirRecord, TextRecord};

    fn diffs(a: &EndfValue, b: &EndfValue, atol: f64, rtol: f64) -> Vec<String> {
        let mut d = Vec::new();
        compare_values(a, b, "", atol, rtol, &mut d);
        d
    }

    // ----- data_from_json -----

    fn tape() -> EndfValue {
        let mut root = EndfValue::new_dict();
        root.set_path("0/0/TPID", EndfValue::Str("HEADER".into()));
        for mf in [2i64, 3, 12] {
            root.set_path(&format!("{mf}/2/ZA"), EndfValue::Float(26056.0));
            root.set_path(&format!("{mf}/102/MAT"), EndfValue::Int(2631));
        }
        root.set_path("3/2/QM", EndfValue::PreservedFloat(1.5, "1.5+0".into()));
        root
    }

    #[test]
    fn lossless_json_is_restored_exactly() {
        let root = tape();
        for s in [serde_json::to_string(&root).unwrap(), serde_json::to_string_pretty(&root).unwrap()] {
            let back = data_from_json(&s).unwrap();
            // Debug output shows types, original strings and key order.
            assert_eq!(format!("{:?}", back), format!("{:?}", root));
        }
    }

    #[test]
    fn human_friendly_json_is_accepted() {
        let root = tape();
        let back = data_from_json(&json::to_json_string(&root, true).unwrap()).unwrap();
        assert!(diffs(&root, &back, 0.0, 0.0).is_empty());
        let mfs: Vec<String> = back.as_dict().unwrap().keys().map(|k| k.to_string()).collect();
        assert_eq!(mfs, ["0", "2", "3", "12"]);
    }

    #[test]
    fn damaged_json_is_an_error() {
        assert!(data_from_json("{not json").is_err());
        // Lossless format with a key that lacks its type prefix
        assert!(data_from_json(r#"{"Dict": {"3": {"Int": 1}}}"#).is_err());
    }

    // ----- floats_close -----

    #[test]
    fn floats_close_exact_and_tolerances() {
        assert!(floats_close(1.0, 1.0, 0.0, 0.0));
        assert!(floats_close(f64::INFINITY, f64::INFINITY, 0.0, 0.0));
        assert!(!floats_close(1.0, 1.0 + 1e-12, 0.0, 0.0));
        assert!(floats_close(1.0, 1.1, 0.1 + 1e-12, 0.0));
        assert!(!floats_close(1.0, 1.2, 0.1, 0.0));
        // rtol is relative to the second argument.
        assert!(floats_close(99.0, 100.0, 0.0, 0.01));
        assert!(!floats_close(100.0, 99.0, 0.0, 0.01 * 0.99));
        assert!(!floats_close(f64::NAN, f64::NAN, 1.0, 1.0));
    }

    // ----- compare_values -----

    #[test]
    fn compare_equal_trees_have_no_diffs() {
        let mut a = EndfValue::new_dict();
        a.set_path("3/1/ZA", EndfValue::Float(26056.0));
        a.set_path("3/1/E", EndfValue::List(vec![None, Some(EndfValue::Int(1))]));
        assert!(diffs(&a, &a.clone(), 0.0, 0.0).is_empty());
    }

    #[test]
    fn compare_numeric_mixed_types() {
        assert!(diffs(&EndfValue::Int(2), &EndfValue::Float(2.0), 0.0, 0.0).is_empty());
        assert!(diffs(&EndfValue::Float(2.0), &EndfValue::Int(2), 0.0, 0.0).is_empty());
        assert!(diffs(&EndfValue::PreservedFloat(2.0, "2.0".into()), &EndfValue::Float(2.0), 0.0, 0.0).is_empty());
        assert_eq!(diffs(&EndfValue::Int(2), &EndfValue::Int(3), 0.0, 0.0).len(), 1);
        assert_eq!(diffs(&EndfValue::Int(2), &EndfValue::Float(2.5), 0.0, 0.0).len(), 1);
        assert!(diffs(&EndfValue::Int(2), &EndfValue::Float(2.5), 0.5, 0.0).is_empty());
    }

    #[test]
    fn compare_strings_ignore_trailing_whitespace_only() {
        let s = |x: &str| EndfValue::Str(x.into());
        assert!(diffs(&s("abc   "), &s("abc"), 0.0, 0.0).is_empty());
        assert_eq!(diffs(&s("  abc"), &s("abc"), 0.0, 0.0).len(), 1);
    }

    #[test]
    fn compare_reports_missing_keys_both_ways_with_paths() {
        let mut a = EndfValue::new_dict();
        a.set_path("3/1/ZA", EndfValue::Int(1));
        a.set_path("3/1/onlyA", EndfValue::Int(1));
        let mut b = EndfValue::new_dict();
        b.set_path("3/1/ZA", EndfValue::Int(2));
        b.set_path("3/1/onlyB", EndfValue::Int(1));
        let d = diffs(&a, &b, 0.0, 0.0);
        assert_eq!(d.len(), 3, "{:?}", d);
        assert!(d.iter().any(|x| x == "/3/1/onlyA: only in first file"));
        assert!(d.iter().any(|x| x == "/3/1/onlyB: only in second file"));
        assert!(d.iter().any(|x| x.starts_with("/3/1/ZA: Int 1 vs 2")));
    }

    #[test]
    fn compare_lists() {
        let l = |v: Vec<Option<i64>>| EndfValue::List(v.into_iter().map(|x| x.map(EndfValue::Int)).collect());
        let d = diffs(&l(vec![Some(1), Some(2)]), &l(vec![Some(1)]), 0.0, 0.0);
        assert_eq!(d, vec![": List length 2 vs 1"]);
        let d = diffs(&l(vec![Some(1), None]), &l(vec![Some(1), Some(2)]), 0.0, 0.0);
        assert_eq!(d, vec!["[1]: Some vs None"]);
        let d = diffs(&l(vec![Some(1), Some(5)]), &l(vec![Some(1), Some(6)]), 0.0, 0.0);
        assert_eq!(d, vec!["[1]: Int 5 vs 6"]);
    }

    #[test]
    fn compare_type_mismatch() {
        let d = diffs(&EndfValue::Str("1".into()), &EndfValue::Int(1), 0.0, 0.0);
        assert_eq!(d, vec![": type mismatch (Str vs Int)"]);
        let d = diffs(&EndfValue::new_dict(), &EndfValue::new_list(), 0.0, 0.0);
        assert_eq!(d, vec![": type mismatch (Dict vs List)"]);
    }

    #[test]
    fn compare_caps_number_of_diffs() {
        let n = 5000;
        let a = EndfValue::List((0..n).map(|i| Some(EndfValue::Int(i))).collect());
        let b = EndfValue::List((0..n).map(|i| Some(EndfValue::Int(i + 1))).collect());
        let d = diffs(&a, &b, 0.0, 0.0);
        assert!(d.len() <= 1001 + 1, "got {}", d.len());
        assert!(d.len() > 1000);
    }

    // ----- expand_globs -----

    #[test]
    fn expand_globs_matches_and_keeps_literals() {
        let dir = std::env::temp_dir().join(format!("endf_tool_glob_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["a.endf", "b.endf", "c.txt"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let pat = format!("{}/*.endf", dir.display());
        let missing = format!("{}/nothing-*.endf", dir.display());
        let mut out = expand_globs(&[pat, missing.clone(), "[".to_string()]);
        let tail = out.split_off(2);
        out.sort();
        assert!(out[0].ends_with("a.endf") && out[1].ends_with("b.endf"), "{:?}", out);
        assert_eq!(tail, vec![missing, "[".to_string()], "no match / bad pattern stay literal");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn expand_globs_empty() {
        assert!(expand_globs(&[]).is_empty());
    }

    // ----- update_directory -----

    /// Synthetic MF1/MT451 (NWD=5, stale directory) plus two MF3 sections.
    fn synthetic_tape(mf3_points: usize) -> String {
        let o = WriteOpts { include_linenum: false, ..WriteOpts::default() };
        let c = |mf, mt| CtrlRecord { mat: 2631, mf, mt };
        let cont = |mf, mt, c1, c2, l1, l2, n1, n2| {
            write_cont(&ContRecord { c1, c2, l1, l2, n1, n2 }, &c(mf, mt), &o)
        };
        let text = |s: &str| write_text(&TextRecord { text: s.into() }, &c(1, 451), &o);
        let mut l = vec![format!("{:<66}   0 0  0", "TAPE")];
        l.push(cont(1, 451, 26056.0, 55.454, 0, 0, 0, 0));
        l.push(cont(1, 451, 0.0, 0.0, 0, 0, 0, 6));
        l.push(cont(1, 451, 1.0, 2e7, 0, 0, 10, 8));
        l.push(cont(1, 451, 0.0, 0.0, 0, 0, 5, 1)); // NWD=5, NXC=1 (stale)
        for _ in 0..5 {
            l.push(text(""));
        }
        l.push(write_dir(&DirRecord { l1: 1, l2: 451, n1: 99, n2: 3 }, &c(1, 451), &o));
        l.push(endf::records::write_send(2631, 1, &o));
        l.push(endf::records::write_fend(2631, &o));
        for mt in [1, 2] {
            l.push(cont(3, mt, 26056.0, 55.454, 0, 0, 0, 0));
            l.push(cont(3, mt, 0.0, 0.0, 0, 0, 1, mf3_points as i64));
            l.push(format!("{:>11}{:>11}{:44}2631 3{:>3}", mf3_points, 2, "", mt));
            let vals: Vec<f64> = (0..mf3_points).flat_map(|i| [i as f64 + 1.0, 1.0]).collect();
            l.extend(endf::records::write_endf_numbers(&vals, &c(3, mt), false, &o));
            l.push(endf::records::write_send(2631, 3, &o));
        }
        l.push(endf::records::write_fend(2631, &o));
        l.push(endf::records::write_mend(&o));
        l.push(endf::records::write_tend(&o));
        l.join("\n")
    }

    fn dir_entries(data: &EndfValue) -> Vec<(i64, i64, i64, i64)> {
        let mt451 = data.get_path("1/451").unwrap();
        let n = mt451.get("NXC").unwrap().as_int().unwrap();
        (1..=n)
            .map(|i| {
                let g = |k: &str| mt451.get(k).unwrap().get(i).unwrap().as_int().unwrap();
                (g("MFx"), g("MTx"), g("NCx"), g("MOD"))
            })
            .collect()
    }

    #[test]
    fn update_directory_rebuilds_entries_and_keeps_mod() {
        let p = EndfParser::new().unwrap();
        let mut data = p.parse(&synthetic_tape(4)).unwrap();
        assert_eq!(dir_entries(&data), vec![(1, 451, 99, 3)]);

        update_directory(&mut data, &p);

        // MF3 sections: HEAD + TAB1 header + 1 interp line + 2 data lines (8 values) = 5.
        // MF1/451: 4 header lines + NWD (5) + 3 directory lines = 12.
        assert_eq!(dir_entries(&data), vec![(1, 451, 12, 3), (3, 1, 5, 0), (3, 2, 5, 0)]);

        // The updated data must write out and parse back with the new directory.
        let back = p.parse(&p.write(&data).unwrap()).unwrap();
        assert_eq!(dir_entries(&back), dir_entries(&data));
    }

    #[test]
    fn update_directory_counts_follow_section_size() {
        let p = EndfParser::new().unwrap();
        let mut data = p.parse(&synthetic_tape(7)).unwrap();
        update_directory(&mut data, &p);
        // 14 values -> 3 data lines; 3 + 3 = 6 lines.
        let e = dir_entries(&data);
        assert_eq!(e[1], (3, 1, 6, 0));
        assert_eq!(e[2], (3, 2, 6, 0));
    }
}
