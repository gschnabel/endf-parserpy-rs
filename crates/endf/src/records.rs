//! Reading and writing of single ENDF records (TEXT, CONT, LIST, TAB1, ...).

use crate::error::{EndfError, EndfResult};
use crate::fortran::{f64_to_fortstr, fortstr_to_f64, read_fort_floats, read_fort_int};
use crate::options::{ReadOpts, WriteOpts};

// ---------------------------------------------------------------------------
// Data structures
// ---------------------------------------------------------------------------

/// Control record (MAT, MF, MT) extracted from every ENDF line.
#[derive(Clone, Debug, Default)]
pub struct CtrlRecord {
    pub mat: i32,
    pub mf: i32,
    pub mt: i32,
}

/// CONT/HEAD record: 2 floats + 4 integers.
#[derive(Clone, Debug, Default)]
pub struct ContRecord {
    pub c1: f64,
    pub c2: f64,
    pub l1: i64,
    pub l2: i64,
    pub n1: i64,
    pub n2: i64,
}

/// TEXT record: 66-character text field.
#[derive(Clone, Debug, Default)]
pub struct TextRecord {
    pub text: String,
}

/// DIR record: 4 integers (fields 3-6; fields 1-2 are blank).
#[derive(Clone, Debug, Default)]
pub struct DirRecord {
    pub l1: i64,
    pub l2: i64,
    pub n1: i64,
    pub n2: i64,
}

/// INTG record: 2 integers + variable-length integer array.
#[derive(Clone, Debug, Default)]
pub struct IntgRecord {
    pub ii: i64,
    pub jj: i64,
    pub kij: Vec<i64>,
}

/// TAB1 table body: interpolation info + x/y data.
#[derive(Clone, Debug, Default)]
pub struct Tab1Body {
    pub nbt: Vec<i64>,
    pub int: Vec<i64>,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

/// TAB2 table body: interpolation info only.
#[derive(Clone, Debug, Default)]
pub struct Tab2Body {
    pub nbt: Vec<i64>,
    pub int: Vec<i64>,
}

// ---------------------------------------------------------------------------
// Column helpers
// ---------------------------------------------------------------------------

/// The part of `line` in character columns `start..end` (0-based, end
/// exclusive). Columns beyond the end of the line are simply missing, so the
/// result may be shorter than `end - start` or empty; callers treat missing
/// columns as blank.
///
/// ENDF columns count characters, not bytes, so a multi-byte character in a
/// TEXT record neither shifts the following fields nor causes a panic.
#[inline]
pub fn columns(line: &str, start: usize, end: usize) -> &str {
    let end = end.max(start);
    if line.is_ascii() {
        let len = line.len();
        return &line[start.min(len)..end.min(len)];
    }
    let byte_at = |col: usize| {
        line.char_indices().nth(col).map_or(line.len(), |(i, _)| i)
    };
    &line[byte_at(start)..byte_at(end)]
}

/// `text` padded with spaces or truncated to exactly `width` characters.
#[inline]
pub fn fit_width(text: &str, width: usize) -> String {
    format!("{:<width$.width$}", text, width = width)
}

/// Convert a count read from a record field (e.g. NR, NP, NPL) to `usize`,
/// rejecting negative values from corrupted input instead of letting them
/// wrap around to huge sizes.
#[inline]
pub fn read_count(value: i64, field: &str) -> EndfResult<usize> {
    usize::try_from(value).map_err(|_| EndfError::NegativeCount {
        field: field.to_string(),
        value,
    })
}

// ---------------------------------------------------------------------------
// Control record helpers
// ---------------------------------------------------------------------------

/// Read the control record (MAT, MF, MT) from an ENDF line.
///
/// MAT occupies positions `[6*width .. 6*width+4]`, MF `[6*width+4 .. 6*width+6]`,
/// MT `[6*width+6 .. 6*width+9]`.
pub fn read_ctrl(line: &str, opts: &ReadOpts) -> EndfResult<CtrlRecord> {
    let ofs = opts.width * 6;
    let mat_str = columns(line, ofs, ofs + 4);
    let mf_str = columns(line, ofs + 4, ofs + 6);
    let mt_str = columns(line, ofs + 6, ofs + 9);
    Ok(CtrlRecord {
        mat: if mat_str.trim().is_empty() {
            0
        } else {
            read_fort_int(mat_str)? as i32
        },
        mf: if mf_str.trim().is_empty() {
            0
        } else {
            read_fort_int(mf_str)? as i32
        },
        mt: if mt_str.trim().is_empty() {
            0
        } else {
            read_fort_int(mt_str)? as i32
        },
    })
}

/// Format a control record as a 9-character string (4+2+3).
pub fn write_ctrl(ctrl: &CtrlRecord) -> String {
    format!("{:>4}{:>2}{:>3}", ctrl.mat, ctrl.mf, ctrl.mt)
}

// ---------------------------------------------------------------------------
// CONT / HEAD record
// ---------------------------------------------------------------------------

/// Read a CONT (or HEAD) record: 2 floats + 4 integers + control fields.
pub fn read_cont(line: &str, opts: &ReadOpts) -> EndfResult<(ContRecord, CtrlRecord)> {
    let w = opts.width;
    let c1 = fortstr_to_f64(columns(line, 0, w), opts)?;
    let c2 = fortstr_to_f64(columns(line, w, 2 * w), opts)?;
    let l1 = read_fort_int(columns(line, 2 * w, 3 * w))?;
    let l2 = read_fort_int(columns(line, 3 * w, 4 * w))?;
    let n1 = read_fort_int(columns(line, 4 * w, 5 * w))?;
    let n2 = read_fort_int(columns(line, 5 * w, 6 * w))?;
    let ctrl = read_ctrl(line, opts)?;
    Ok((ContRecord { c1, c2, l1, l2, n1, n2 }, ctrl))
}

/// Extract the original field strings for C1 and C2 from a CONT/HEAD line.
///
/// Only useful when `opts.preserve_value_strings` is true.
pub fn extract_cont_originals(line: &str, opts: &ReadOpts) -> [Option<String>; 2] {
    if !opts.preserve_value_strings {
        return [None, None];
    }
    let w = opts.width;
    let c1_orig = Some(columns(line, 0, w).trim().to_string());
    let c2_orig = Some(columns(line, w, 2 * w).trim().to_string());
    [c1_orig, c2_orig]
}

/// Write a CONT (or HEAD) record as a single line.
pub fn write_cont(rec: &ContRecord, ctrl: &CtrlRecord, opts: &WriteOpts) -> String {
    let c1 = f64_to_fortstr(rec.c1, opts);
    let c2 = f64_to_fortstr(rec.c2, opts);
    let w = opts.width;
    format!(
        "{}{}{:>w$}{:>w$}{:>w$}{:>w$}{}",
        c1,
        c2,
        rec.l1,
        rec.l2,
        rec.n1,
        rec.n2,
        write_ctrl(ctrl),
        w = w
    )
}

/// Write a CONT (or HEAD) record, using preserved original strings for
/// the float fields (C1, C2) when the corresponding `EndfValue` is
/// `PreservedFloat`. Integer fields (L1-N2) are always reformatted.
///
/// `c1_val` and `c2_val` are the raw `EndfValue`s from the data dictionary
/// for the two float fields. If either is `PreservedFloat`, its original
/// string is emitted verbatim (right-justified to width).
pub fn write_cont_preserved(
    c1_val: &crate::value::EndfValue,
    c2_val: &crate::value::EndfValue,
    l1: i64,
    l2: i64,
    n1: i64,
    n2: i64,
    ctrl: &CtrlRecord,
    opts: &WriteOpts,
) -> String {
    let c1 = format_endf_value_float(c1_val, opts);
    let c2 = format_endf_value_float(c2_val, opts);
    let w = opts.width;
    format!(
        "{}{}{:>w$}{:>w$}{:>w$}{:>w$}{}",
        c1,
        c2,
        l1,
        l2,
        n1,
        n2,
        write_ctrl(ctrl),
        w = w
    )
}

/// Write an `EndfValue` list packed 6-per-line, using preserved original
/// strings for `PreservedFloat` elements. For `Float` and `Int` elements,
/// falls back to standard formatting.
///
/// `to_int`: when true, format all elements as right-justified integers
/// (used for NBT/INT interpolation tables).
pub fn write_endf_values(
    vals: &[&crate::value::EndfValue],
    ctrl: &CtrlRecord,
    to_int: bool,
    opts: &WriteOpts,
) -> Vec<String> {
    let mut result_lines = Vec::new();
    let w = opts.width;
    for chunk in vals.chunks(6) {
        let mut line = String::new();
        for val in chunk {
            if to_int {
                let iv = val.as_int().unwrap_or(val.as_float().map(|f| f as i64).unwrap_or(0));
                line.push_str(&format!("{:>w$}", iv, w = w));
            } else {
                line.push_str(&format_endf_value_float(val, opts));
            }
        }
        // Pad the last chunk to full data width.
        let data_width = w * 6;
        while line.len() < data_width {
            line.push_str(&" ".repeat(w));
        }
        line.push_str(&write_ctrl(ctrl));
        result_lines.push(line);
    }
    result_lines
}

/// Write a TAB1 body using preserved original strings for the x/y float
/// values. Interpolation data (NBT/INT) is always formatted as integers.
pub fn write_tab1_body_preserved(
    nbt: &[i64],
    int: &[i64],
    x_vals: &[&crate::value::EndfValue],
    y_vals: &[&crate::value::EndfValue],
    ctrl: &CtrlRecord,
    opts: &WriteOpts,
) -> Vec<String> {
    // NBT/INT: interleave as integers and write normally.
    let interleaved_int = interleave_pairs(nbt, int, |v| v as f64);
    let mut lines = write_endf_numbers(&interleaved_int, ctrl, true, opts);
    // X/Y: interleave and write with preservation.
    let mut interleaved_xy: Vec<&crate::value::EndfValue> = Vec::with_capacity(x_vals.len() * 2);
    for (xv, yv) in x_vals.iter().zip(y_vals.iter()) {
        interleaved_xy.push(xv);
        interleaved_xy.push(yv);
    }
    lines.extend(write_endf_values(&interleaved_xy, ctrl, false, opts));
    lines
}

/// Format a single float-typed `EndfValue` to a fixed-width string.
/// If the value is `PreservedFloat`, emit the original string verbatim
/// (right-justified to `opts.width`); otherwise format via `f64_to_fortstr`.
fn format_endf_value_float(val: &crate::value::EndfValue, opts: &WriteOpts) -> String {
    use crate::value::EndfValue;
    match val {
        EndfValue::PreservedFloat(v, ref orig) => {
            let ef = crate::endf_float::EndfFloat::new(*v, Some(orig.clone()));
            crate::fortran::endf_float_to_fortstr(&ef, opts)
        }
        _ => f64_to_fortstr(val.as_float().unwrap_or(0.0), opts),
    }
}

/// Read a HEAD record (identical layout to CONT).
pub fn read_head(line: &str, opts: &ReadOpts) -> EndfResult<(ContRecord, CtrlRecord)> {
    read_cont(line, opts)
}

/// Write a HEAD record (identical layout to CONT).
pub fn write_head(rec: &ContRecord, ctrl: &CtrlRecord, opts: &WriteOpts) -> String {
    write_cont(rec, ctrl, opts)
}

// ---------------------------------------------------------------------------
// TEXT record
// ---------------------------------------------------------------------------

/// Read a TEXT record: the first `6*width` characters form the text field.
pub fn read_text(line: &str, opts: &ReadOpts) -> EndfResult<(TextRecord, CtrlRecord)> {
    let text_width = opts.width * 6;
    let text = fit_width(columns(line, 0, text_width), text_width);
    let ctrl = read_ctrl(line, opts)?;
    Ok((TextRecord { text }, ctrl))
}

/// Write a TEXT record as a single line.
pub fn write_text(rec: &TextRecord, ctrl: &CtrlRecord, opts: &WriteOpts) -> String {
    let text_width = opts.width * 6;
    format!("{}{}", fit_width(&rec.text, text_width), write_ctrl(ctrl))
}

// ---------------------------------------------------------------------------
// DIR record
// ---------------------------------------------------------------------------

/// Read a DIR record: fields 1-2 are blank, fields 3-6 are integers.
pub fn read_dir(line: &str, opts: &ReadOpts) -> EndfResult<(DirRecord, CtrlRecord)> {
    let w = opts.width;
    let l1 = read_fort_int(columns(line, 2 * w, 3 * w))?;
    let l2 = read_fort_int(columns(line, 3 * w, 4 * w))?;
    let n1 = read_fort_int(columns(line, 4 * w, 5 * w))?;
    let n2 = read_fort_int(columns(line, 5 * w, 6 * w))?;
    let ctrl = read_ctrl(line, opts)?;
    Ok((DirRecord { l1, l2, n1, n2 }, ctrl))
}

/// Write a DIR record as a single line.
pub fn write_dir(rec: &DirRecord, ctrl: &CtrlRecord, opts: &WriteOpts) -> String {
    let w = opts.width;
    let blank = " ".repeat(w);
    format!(
        "{}{}{:>w$}{:>w$}{:>w$}{:>w$}{}",
        blank,
        blank,
        rec.l1,
        rec.l2,
        rec.n1,
        rec.n2,
        write_ctrl(ctrl),
        w = w
    )
}

// ---------------------------------------------------------------------------
// INTG record
// ---------------------------------------------------------------------------

/// Read an INTG record.
///
/// `ndigit` controls the digit width (2..=6). Fields II and JJ occupy
/// columns 0-4 and 5-9 respectively; KIJ values follow in fixed-width
/// fields of `ndigit` characters separated by 1-char spacers.
pub fn read_intg(line: &str, ndigit: usize, opts: &ReadOpts) -> EndfResult<(IntgRecord, CtrlRecord)> {
    let ii = read_fort_int(columns(line, 0, 5))?;
    let jj = read_fort_int(columns(line, 5, 10))?;
    let step = ndigit + 1;
    let start = if ndigit <= 5 { 11 } else { 10 };
    let field_width = ndigit + 1;
    let mut kij = Vec::new();
    let mut pos = start;
    while pos + field_width <= 66 {
        let s = columns(line, pos, pos + field_width);
        if s.trim().is_empty() {
            kij.push(0);
        } else {
            kij.push(read_fort_int(s)?);
        }
        pos += step;
    }
    let ctrl = read_ctrl(line, opts)?;
    Ok((IntgRecord { ii, jj, kij }, ctrl))
}

/// Write an INTG record as a single line.
pub fn write_intg(
    rec: &IntgRecord,
    ctrl: &CtrlRecord,
    ndigit: usize,
    _opts: &WriteOpts,
) -> String {
    let field_width = ndigit + 1;
    let mut s = format!("{:>5}{:>5}", rec.ii, rec.jj);
    let spacer = if ndigit <= 5 { " " } else { "" };
    s.push_str(spacer);
    for val in &rec.kij {
        s.push_str(&format!("{:>w$}", val, w = field_width));
    }
    // Pad data portion to 66 characters.
    while s.len() < 66 {
        s.push(' ');
    }
    format!("{}{}", &s[..66], write_ctrl(ctrl))
}

// ---------------------------------------------------------------------------
// Multi-line number reading/writing
// ---------------------------------------------------------------------------

/// Read `count` float values packed 6-per-line starting at line `ofs`.
///
/// Returns the values (with optional original strings when
/// `opts.preserve_value_strings` is true) and the new line offset.
/// Callers that need integers (TAB1/TAB2 interpolation tables) cast
/// the results with `as i64`.
pub fn read_endf_numbers(
    lines: &[&str],
    count: usize,
    ofs: usize,
    opts: &ReadOpts,
) -> EndfResult<(Vec<(f64, Option<String>)>, usize)> {
    // Fail before allocating if the input cannot hold `count` values, so a
    // corrupted count cannot trigger a huge allocation.
    let available = lines.len().saturating_sub(ofs);
    if count.div_ceil(6) > available {
        return Err(EndfError::UnexpectedEndOfInput { line: lines.len() });
    }
    let mut vals = Vec::with_capacity(count);
    let mut current_ofs = ofs;
    let mut remaining = count;
    while remaining > 0 {
        if current_ofs >= lines.len() {
            return Err(EndfError::UnexpectedEndOfInput { line: current_ofs });
        }
        let n = remaining.min(6);
        let mut line_vals = read_fort_floats(lines[current_ofs], n, opts)?;
        vals.append(&mut line_vals);
        remaining -= n;
        current_ofs += 1;
    }
    Ok((vals, current_ofs))
}

/// Write float values packed 6-per-line, each line terminated by a control record.
///
/// When `to_int` is true the values are formatted as right-justified integers
/// instead of Fortran floats.
pub fn write_endf_numbers(
    vals: &[f64],
    ctrl: &CtrlRecord,
    to_int: bool,
    opts: &WriteOpts,
) -> Vec<String> {
    let mut result_lines = Vec::new();
    let w = opts.width;

    for chunk in vals.chunks(6) {
        let mut line = String::new();
        for val in chunk {
            if to_int {
                line.push_str(&format!("{:>w$}", *val as i64, w = w));
            } else {
                line.push_str(&f64_to_fortstr(*val, opts));
            }
        }
        // Pad the last (or only) chunk to full data width.
        let data_width = w * 6;
        while line.len() < data_width {
            line.push_str(&" ".repeat(w));
        }
        line.push_str(&write_ctrl(ctrl));
        result_lines.push(line);
    }
    result_lines
}

/// Interleave two equal-length slices `a` and `b` into a single `Vec<f64>`
/// in the order `a[0], b[0], a[1], b[1], ...`, applying `to_f64` to each
/// element. Used to build the flat interpolation / x-y buffers for TAB1 /
/// TAB2 records. A closure is used instead of `Into<f64>` because `i64`
/// does not implement `Into<f64>` (would be lossy for large values, but
/// ENDF interpolation counts fit comfortably in f64).
#[inline]
fn interleave_pairs<T: Copy>(a: &[T], b: &[T], to_f64: impl Fn(T) -> f64) -> Vec<f64> {
    debug_assert_eq!(a.len(), b.len());
    let mut out = Vec::with_capacity(a.len() * 2);
    for (av, bv) in a.iter().zip(b.iter()) {
        out.push(to_f64(*av));
        out.push(to_f64(*bv));
    }
    out
}

// ---------------------------------------------------------------------------
// TAB1 record
// ---------------------------------------------------------------------------

/// Read the body of a TAB1 record (interpolation table + x/y data).
///
/// Returns the body, the new line offset, and the original strings for
/// the x and y arrays (when `opts.preserve_value_strings` is true).
pub fn read_tab1_body(
    lines: &[&str],
    ofs: usize,
    nr: usize,
    np: usize,
    opts: &ReadOpts,
) -> EndfResult<(Tab1Body, usize, Vec<Option<String>>, Vec<Option<String>>)> {
    // Read 2*NR interleaved integers (NBT, INT pairs).
    let (interp_vals, ofs2) = read_endf_numbers(lines, 2 * nr, ofs, opts)?;
    let mut nbt = Vec::with_capacity(nr);
    let mut int = Vec::with_capacity(nr);
    for i in 0..nr {
        nbt.push(interp_vals[2 * i].0 as i64);
        int.push(interp_vals[2 * i + 1].0 as i64);
    }
    // Read 2*NP interleaved floats (X, Y pairs).
    let (xy_vals, ofs3) = read_endf_numbers(lines, 2 * np, ofs2, opts)?;
    let mut x = Vec::with_capacity(np);
    let mut y = Vec::with_capacity(np);
    let mut x_origs = Vec::with_capacity(np);
    let mut y_origs = Vec::with_capacity(np);
    for i in 0..np {
        x.push(xy_vals[2 * i].0);
        y.push(xy_vals[2 * i + 1].0);
        x_origs.push(xy_vals[2 * i].1.clone());
        y_origs.push(xy_vals[2 * i + 1].1.clone());
    }
    Ok((Tab1Body { nbt, int, x, y }, ofs3, x_origs, y_origs))
}

/// Write the body of a TAB1 record as multiple lines.
pub fn write_tab1_body(body: &Tab1Body, ctrl: &CtrlRecord, opts: &WriteOpts) -> Vec<String> {
    let interleaved_int = interleave_pairs(&body.nbt, &body.int, |v| v as f64);
    let mut lines = write_endf_numbers(&interleaved_int, ctrl, true, opts);
    let interleaved_xy = interleave_pairs(&body.x, &body.y, |v| v);
    lines.extend(write_endf_numbers(&interleaved_xy, ctrl, false, opts));
    lines
}

/// Read a full TAB1 record (header CONT line + body).
pub fn read_tab1(
    lines: &[&str],
    ofs: usize,
    opts: &ReadOpts,
) -> EndfResult<(ContRecord, Tab1Body, CtrlRecord, usize)> {
    let line = lines.get(ofs).ok_or(EndfError::UnexpectedEndOfInput { line: ofs })?;
    let (cont, ctrl) = read_cont(line, opts)?;
    let nr = read_count(cont.n1, "N1")?;
    let np = read_count(cont.n2, "N2")?;
    let (body, new_ofs, _x_origs, _y_origs) = read_tab1_body(lines, ofs + 1, nr, np, opts)?;
    Ok((cont, body, ctrl, new_ofs))
}

// ---------------------------------------------------------------------------
// TAB2 record
// ---------------------------------------------------------------------------

/// Read the body of a TAB2 record (interpolation table only).
pub fn read_tab2_body(
    lines: &[&str],
    ofs: usize,
    nr: usize,
    opts: &ReadOpts,
) -> EndfResult<(Tab2Body, usize)> {
    let (interp_vals, ofs2) = read_endf_numbers(lines, 2 * nr, ofs, opts)?;
    let mut nbt = Vec::with_capacity(nr);
    let mut int = Vec::with_capacity(nr);
    for i in 0..nr {
        nbt.push(interp_vals[2 * i].0 as i64);
        int.push(interp_vals[2 * i + 1].0 as i64);
    }
    Ok((Tab2Body { nbt, int }, ofs2))
}

/// Write the body of a TAB2 record as multiple lines.
pub fn write_tab2_body(body: &Tab2Body, ctrl: &CtrlRecord, opts: &WriteOpts) -> Vec<String> {
    let interleaved = interleave_pairs(&body.nbt, &body.int, |v| v as f64);
    write_endf_numbers(&interleaved, ctrl, true, opts)
}

/// Read a full TAB2 record (header CONT line + body).
pub fn read_tab2(
    lines: &[&str],
    ofs: usize,
    opts: &ReadOpts,
) -> EndfResult<(ContRecord, Tab2Body, CtrlRecord, usize)> {
    let line = lines.get(ofs).ok_or(EndfError::UnexpectedEndOfInput { line: ofs })?;
    let (cont, ctrl) = read_cont(line, opts)?;
    let nr = read_count(cont.n1, "N1")?;
    let (body, new_ofs) = read_tab2_body(lines, ofs + 1, nr, opts)?;
    Ok((cont, body, ctrl, new_ofs))
}

// ---------------------------------------------------------------------------
// LIST record
// ---------------------------------------------------------------------------

/// Read a LIST record (header CONT line + N1 float values).
pub fn read_list(
    lines: &[&str],
    ofs: usize,
    opts: &ReadOpts,
) -> EndfResult<(ContRecord, Vec<f64>, CtrlRecord, usize)> {
    let line = lines.get(ofs).ok_or(EndfError::UnexpectedEndOfInput { line: ofs })?;
    let (cont, ctrl) = read_cont(line, opts)?;
    let npl = read_count(cont.n1, "N1")?;
    if npl == 0 {
        return Ok((cont, Vec::new(), ctrl, ofs + 1));
    }
    let (vals_with_origs, new_ofs) = read_endf_numbers(lines, npl, ofs + 1, opts)?;
    let vals: Vec<f64> = vals_with_origs.into_iter().map(|(v, _)| v).collect();
    Ok((cont, vals, ctrl, new_ofs))
}

// ---------------------------------------------------------------------------
// Section-boundary detection and writing
// ---------------------------------------------------------------------------

/// Check whether a line is a SEND record (all data fields zero, MT=0).
pub fn is_send(line: &str, opts: &ReadOpts) -> bool {
    if let Ok((cont, ctrl)) = read_cont(line, opts) {
        ctrl.mt == 0
            && cont.c1 == 0.0
            && cont.c2 == 0.0
            && cont.l1 == 0
            && cont.l2 == 0
            && cont.n1 == 0
            && cont.n2 == 0
    } else {
        false
    }
}

/// Helper: build a zero-field string for a single data slot.
fn zero_field(is_float: bool, zero_as_blank: bool, width: usize, opts: &WriteOpts) -> String {
    if zero_as_blank {
        " ".repeat(width)
    } else if is_float {
        f64_to_fortstr(0.0, opts)
    } else {
        format!("{:>w$}", 0, w = width)
    }
}

/// Write a boundary record (SEND/FEND/MEND/TEND): six zero fields plus
/// the control record and an optional line number.
fn write_boundary_record(ctrl: CtrlRecord, linenum: &str, opts: &WriteOpts) -> String {
    let w = opts.width;
    let zf = zero_field(true, opts.zero_as_blank, w, opts);
    let zi = zero_field(false, opts.zero_as_blank, w, opts);
    let ctrl_str = write_ctrl(&ctrl);
    format!("{}{}{}{}{}{}{}{}", zf, zf, zi, zi, zi, zi, ctrl_str, linenum)
}

/// Write a SEND (section-end) record.
pub fn write_send(mat: i32, mf: i32, opts: &WriteOpts) -> String {
    let linenum = if opts.include_linenum { "99999" } else { "" };
    write_boundary_record(CtrlRecord { mat, mf, mt: 0 }, linenum, opts)
}

/// Write a FEND (file-end) record.
pub fn write_fend(mat: i32, opts: &WriteOpts) -> String {
    let linenum = if opts.include_linenum { "    0" } else { "" };
    write_boundary_record(CtrlRecord { mat, mf: 0, mt: 0 }, linenum, opts)
}

/// Write a MEND (material-end) record.
pub fn write_mend(opts: &WriteOpts) -> String {
    let linenum = if opts.include_linenum { "    0" } else { "" };
    write_boundary_record(CtrlRecord { mat: 0, mf: 0, mt: 0 }, linenum, opts)
}

/// Write a TEND (tape-end) record.
pub fn write_tend(opts: &WriteOpts) -> String {
    let linenum = if opts.include_linenum { "    0" } else { "" };
    write_boundary_record(CtrlRecord { mat: -1, mf: 0, mt: 0 }, linenum, opts)
}

/// Check if a line is blank (all whitespace).
pub fn is_blank_line(line: &str) -> bool {
    line.trim().is_empty()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{ReadOpts, WriteOpts};

    fn default_read() -> ReadOpts {
        ReadOpts::default()
    }

    fn default_write() -> WriteOpts {
        WriteOpts::default()
    }

    // ── Control record ───────────────────────────────────────────────

    #[test]
    fn test_read_write_ctrl() {
        let opts = default_read();
        // Build a line with data in columns 66..75
        let mut line = " ".repeat(66);
        line.push_str("1234 5 67");
        line.push_str("     "); // line number
        let ctrl = read_ctrl(&line, &opts).unwrap();
        assert_eq!(ctrl.mat, 1234);
        assert_eq!(ctrl.mf, 5);
        assert_eq!(ctrl.mt, 67);
        let written = write_ctrl(&ctrl);
        assert_eq!(written, "1234 5 67");
    }

    #[test]
    fn test_read_ctrl_blank_fields() {
        let opts = default_read();
        let line = " ".repeat(80);
        let ctrl = read_ctrl(&line, &opts).unwrap();
        assert_eq!(ctrl.mat, 0);
        assert_eq!(ctrl.mf, 0);
        assert_eq!(ctrl.mt, 0);
    }

    // ── CONT record ─────────────────────────────────────────────────

    #[test]
    fn test_cont_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let rec = ContRecord {
            c1: 1.5,
            c2: -3.14,
            l1: 10,
            l2: 20,
            n1: 30,
            n2: 40,
        };
        let ctrl = CtrlRecord {
            mat: 125,
            mf: 3,
            mt: 1,
        };
        let line = write_cont(&rec, &ctrl, &wopts);
        let (rec2, ctrl2) = read_cont(&line, &ropts).unwrap();
        assert!((rec2.c1 - 1.5).abs() < 1e-6);
        assert!((rec2.c2 - (-3.14)).abs() < 1e-4);
        assert_eq!(rec2.l1, 10);
        assert_eq!(rec2.l2, 20);
        assert_eq!(rec2.n1, 30);
        assert_eq!(rec2.n2, 40);
        assert_eq!(ctrl2.mat, 125);
        assert_eq!(ctrl2.mf, 3);
        assert_eq!(ctrl2.mt, 1);
    }

    // ── TEXT record ─────────────────────────────────────────────────

    #[test]
    fn test_text_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let rec = TextRecord {
            text: "Hello ENDF world".to_string(),
        };
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 1,
            mt: 451,
        };
        let line = write_text(&rec, &ctrl, &wopts);
        let (rec2, ctrl2) = read_text(&line, &ropts).unwrap();
        assert!(rec2.text.starts_with("Hello ENDF world"));
        assert_eq!(ctrl2.mat, 100);
        assert_eq!(ctrl2.mf, 1);
        assert_eq!(ctrl2.mt, 451);
    }

    // ── DIR record ──────────────────────────────────────────────────

    #[test]
    fn test_dir_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let rec = DirRecord {
            l1: 1,
            l2: 2,
            n1: 3,
            n2: 4,
        };
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 1,
            mt: 451,
        };
        let line = write_dir(&rec, &ctrl, &wopts);
        let (rec2, ctrl2) = read_dir(&line, &ropts).unwrap();
        assert_eq!(rec2.l1, 1);
        assert_eq!(rec2.l2, 2);
        assert_eq!(rec2.n1, 3);
        assert_eq!(rec2.n2, 4);
        assert_eq!(ctrl2.mat, 100);
    }

    // ── INTG record ─────────────────────────────────────────────────

    #[test]
    fn test_intg_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let rec = IntgRecord {
            ii: 5,
            jj: 10,
            kij: vec![1, 2, 3, 4, 5, 6, 7, 8, 9],
        };
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 1,
            mt: 451,
        };
        let line = write_intg(&rec, &ctrl, 5, &wopts);
        let (rec2, _ctrl2) = read_intg(&line, 5, &ropts).unwrap();
        assert_eq!(rec2.ii, 5);
        assert_eq!(rec2.jj, 10);
        // The number of KIJ elements depends on available space.
        for (i, v) in rec.kij.iter().enumerate() {
            if i < rec2.kij.len() {
                assert_eq!(rec2.kij[i], *v);
            }
        }
    }

    // ── Multi-line numbers ──────────────────────────────────────────

    #[test]
    fn test_endf_numbers_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 3,
            mt: 1,
        };
        let vals: Vec<f64> = (1..=14).map(|i| i as f64 * 1.1).collect();
        let lines = write_endf_numbers(&vals, &ctrl, false, &wopts);
        // 14 values -> 3 lines (6+6+2)
        assert_eq!(lines.len(), 3);
        let line_refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let (parsed, new_ofs) = read_endf_numbers(&line_refs, 14, 0, &ropts).unwrap();
        assert_eq!(new_ofs, 3);
        assert_eq!(parsed.len(), 14);
        for (i, (orig, (got, _))) in vals.iter().zip(parsed.iter()).enumerate() {
            assert!(
                (orig - got).abs() < 1e-4,
                "field {}: orig={}, got={}",
                i,
                orig,
                got
            );
        }
    }

    #[test]
    fn test_endf_numbers_int_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 3,
            mt: 1,
        };
        let vals: Vec<f64> = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
        let lines = write_endf_numbers(&vals, &ctrl, true, &wopts);
        assert_eq!(lines.len(), 2);
        let line_refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let (parsed, _) = read_endf_numbers(&line_refs, 7, 0, &ropts).unwrap();
        for (orig, (got, _)) in vals.iter().zip(parsed.iter()) {
            assert_eq!(*orig, *got);
        }
    }

    // ── TAB1 record ─────────────────────────────────────────────────

    #[test]
    fn test_tab1_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 3,
            mt: 1,
        };
        let cont = ContRecord {
            c1: 0.0,
            c2: 0.0,
            l1: 0,
            l2: 0,
            n1: 1,  // NR
            n2: 3,  // NP
        };
        let body = Tab1Body {
            nbt: vec![3],
            int: vec![2],
            x: vec![1.0, 2.0, 3.0],
            y: vec![10.0, 20.0, 30.0],
        };

        // Build lines: header + body
        let header = write_cont(&cont, &ctrl, &wopts);
        let body_lines = write_tab1_body(&body, &ctrl, &wopts);
        let mut all_lines = vec![header];
        all_lines.extend(body_lines);
        let line_refs: Vec<&str> = all_lines.iter().map(|s| s.as_str()).collect();

        let (cont2, body2, ctrl2, _) = read_tab1(&line_refs, 0, &ropts).unwrap();
        assert_eq!(cont2.n1, 1);
        assert_eq!(cont2.n2, 3);
        assert_eq!(body2.nbt, vec![3]);
        assert_eq!(body2.int, vec![2]);
        assert_eq!(body2.x.len(), 3);
        assert_eq!(body2.y.len(), 3);
        assert!((body2.x[0] - 1.0).abs() < 1e-6);
        assert!((body2.y[2] - 30.0).abs() < 1e-4);
        assert_eq!(ctrl2.mat, 100);
    }

    // ── TAB2 record ─────────────────────────────────────────────────

    #[test]
    fn test_tab2_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 3,
            mt: 1,
        };
        let cont = ContRecord {
            c1: 0.0,
            c2: 0.0,
            l1: 0,
            l2: 0,
            n1: 2,  // NR
            n2: 0,
        };
        let body = Tab2Body {
            nbt: vec![5, 10],
            int: vec![2, 4],
        };

        let header = write_cont(&cont, &ctrl, &wopts);
        let body_lines = write_tab2_body(&body, &ctrl, &wopts);
        let mut all_lines = vec![header];
        all_lines.extend(body_lines);
        let line_refs: Vec<&str> = all_lines.iter().map(|s| s.as_str()).collect();

        let (cont2, body2, _, _) = read_tab2(&line_refs, 0, &ropts).unwrap();
        assert_eq!(cont2.n1, 2);
        assert_eq!(body2.nbt, vec![5, 10]);
        assert_eq!(body2.int, vec![2, 4]);
    }

    // ── LIST record ─────────────────────────────────────────────────

    #[test]
    fn test_list_roundtrip() {
        let wopts = default_write();
        let ropts = default_read();
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 3,
            mt: 1,
        };
        let cont = ContRecord {
            c1: 0.0,
            c2: 0.0,
            l1: 0,
            l2: 0,
            n1: 8,
            n2: 0,
        };
        let vals: Vec<f64> = (1..=8).map(|i| i as f64).collect();

        let header = write_cont(&cont, &ctrl, &wopts);
        let body_lines = write_endf_numbers(&vals, &ctrl, false, &wopts);
        let mut all_lines = vec![header];
        all_lines.extend(body_lines);
        let line_refs: Vec<&str> = all_lines.iter().map(|s| s.as_str()).collect();

        let (cont2, vals2, _, _) = read_list(&line_refs, 0, &ropts).unwrap();
        assert_eq!(cont2.n1, 8);
        assert_eq!(vals2.len(), 8);
        for (orig, got) in vals.iter().zip(vals2.iter()) {
            assert!((orig - got).abs() < 1e-6);
        }
    }

    #[test]
    fn test_list_empty() {
        let ropts = default_read();
        let wopts = default_write();
        let ctrl = CtrlRecord {
            mat: 100,
            mf: 3,
            mt: 1,
        };
        let cont = ContRecord {
            c1: 0.0,
            c2: 0.0,
            l1: 0,
            l2: 0,
            n1: 0,
            n2: 0,
        };
        let header = write_cont(&cont, &ctrl, &wopts);
        let all_lines = vec![header];
        let line_refs: Vec<&str> = all_lines.iter().map(|s| s.as_str()).collect();
        let (_, vals, _, new_ofs) = read_list(&line_refs, 0, &ropts).unwrap();
        assert!(vals.is_empty());
        assert_eq!(new_ofs, 1);
    }

    // ── Section boundary records ────────────────────────────────────

    #[test]
    fn test_is_send() {
        let opts = default_read();
        let wopts = default_write();
        let send_line = write_send(125, 3, &wopts);
        assert!(is_send(&send_line, &opts));
    }

    #[test]
    fn test_write_send_format() {
        let wopts = default_write();
        let line = write_send(125, 3, &wopts);
        // Should contain MAT=125, MF=3, MT=0 in the control area
        let ropts = default_read();
        let ctrl = read_ctrl(&line, &ropts).unwrap();
        assert_eq!(ctrl.mat, 125);
        assert_eq!(ctrl.mf, 3);
        assert_eq!(ctrl.mt, 0);
        // Should end with 99999
        assert!(line.ends_with("99999"));
    }

    #[test]
    fn test_write_fend() {
        let wopts = default_write();
        let line = write_fend(125, &wopts);
        let ropts = default_read();
        let ctrl = read_ctrl(&line, &ropts).unwrap();
        assert_eq!(ctrl.mat, 125);
        assert_eq!(ctrl.mf, 0);
        assert_eq!(ctrl.mt, 0);
    }

    #[test]
    fn test_write_mend() {
        let wopts = default_write();
        let line = write_mend(&wopts);
        let ropts = default_read();
        let ctrl = read_ctrl(&line, &ropts).unwrap();
        assert_eq!(ctrl.mat, 0);
        assert_eq!(ctrl.mf, 0);
        assert_eq!(ctrl.mt, 0);
    }

    #[test]
    fn test_write_tend() {
        let wopts = default_write();
        let line = write_tend(&wopts);
        let ropts = default_read();
        let ctrl = read_ctrl(&line, &ropts).unwrap();
        assert_eq!(ctrl.mat, -1);
        assert_eq!(ctrl.mf, 0);
        assert_eq!(ctrl.mt, 0);
    }

    // ── Blank line detection ────────────────────────────────────────

    #[test]
    fn test_is_blank_line() {
        assert!(is_blank_line(""));
        assert!(is_blank_line("   "));
        assert!(!is_blank_line("  x  "));
    }

    // ----- additional tests -----

    fn ctrl(mat: i32, mf: i32, mt: i32) -> CtrlRecord {
        CtrlRecord { mat, mf, mt }
    }

    fn no_linenum() -> WriteOpts {
        WriteOpts { include_linenum: false, ..WriteOpts::default() }
    }

    #[test]
    fn write_ctrl_widths_and_negative_mat() {
        assert_eq!(write_ctrl(&ctrl(125, 3, 1)), " 125 3  1");
        assert_eq!(write_ctrl(&ctrl(-1, 0, 0)), "  -1 0  0");
        assert_eq!(write_ctrl(&ctrl(9999, 40, 999)), "999940999");
        assert_eq!(write_ctrl(&ctrl(0, 0, 0)).len(), 9);
    }

    #[test]
    fn read_ctrl_short_and_empty_lines() {
        let c = read_ctrl("", &default_read()).unwrap();
        assert_eq!((c.mat, c.mf, c.mt), (0, 0, 0));
        // Line truncated in the middle of the control record.
        let line = format!("{:66}{}", "", " 125 3");
        let c = read_ctrl(&line, &default_read()).unwrap();
        assert_eq!((c.mat, c.mf, c.mt), (125, 3, 0));
    }

    #[test]
    fn read_ctrl_ignores_line_number_columns() {
        let line = format!("{:66}{}{}", "", " 125 3  1", "12345");
        let c = read_ctrl(&line, &default_read()).unwrap();
        assert_eq!((c.mat, c.mf, c.mt), (125, 3, 1));
    }

    #[test]
    fn read_ctrl_invalid_field_is_error() {
        let line = format!("{:66}{}", "", "ABCD 3  1");
        assert!(read_ctrl(&line, &default_read()).is_err());
    }

    #[test]
    fn read_write_ctrl_roundtrip() {
        for c in [ctrl(1, 1, 451), ctrl(9228, 3, 102), ctrl(-1, 0, 0), ctrl(0, 0, 0)] {
            let line = format!("{:66}{}", "", write_ctrl(&c));
            let back = read_ctrl(&line, &default_read()).unwrap();
            assert_eq!((back.mat, back.mf, back.mt), (c.mat, c.mf, c.mt));
        }
    }

    #[test]
    fn write_cont_layout() {
        let rec = ContRecord { c1: 1.0, c2: -2.5e-3, l1: 1, l2: -2, n1: 30, n2: 400 };
        let line = write_cont(&rec, &ctrl(125, 3, 1), &no_linenum());
        assert_eq!(line.len(), 75);
        assert_eq!(&line[22..33], "          1");
        assert_eq!(&line[33..44], "         -2");
        assert_eq!(&line[44..55], "         30");
        assert_eq!(&line[55..66], "        400");
        assert_eq!(&line[66..75], " 125 3  1");
        let (back, c) = read_cont(&line, &default_read()).unwrap();
        assert_eq!((back.c1, back.c2), (1.0, -2.5e-3));
        assert_eq!((back.l1, back.l2, back.n1, back.n2), (1, -2, 30, 400));
        assert_eq!((c.mat, c.mf, c.mt), (125, 3, 1));
    }

    #[test]
    fn head_is_cont() {
        let rec = ContRecord { c1: 26056.0, c2: 55.454, l1: 0, l2: 0, n1: 0, n2: 0 };
        let o = no_linenum();
        assert_eq!(write_head(&rec, &ctrl(1, 3, 1), &o), write_cont(&rec, &ctrl(1, 3, 1), &o));
        let line = write_head(&rec, &ctrl(1, 3, 1), &o);
        let (h, _) = read_head(&line, &default_read()).unwrap();
        assert_eq!(h.c1, 26056.0);
        assert_eq!(h.c2, 55.454);
    }

    #[test]
    fn read_cont_blank_line_is_all_zero() {
        let (c, ct) = read_cont("", &default_read()).unwrap();
        assert_eq!((c.c1, c.c2, c.l1, c.l2, c.n1, c.n2), (0.0, 0.0, 0, 0, 0, 0));
        assert_eq!((ct.mat, ct.mf, ct.mt), (0, 0, 0));
    }

    #[test]
    fn read_cont_bad_integer_is_error() {
        let line = format!("{:11}{:11}{:>11}{:>11}{:>11}{:>11} 125 3  1", "", "", "1.5x", 0, 0, 0);
        assert!(read_cont(&line, &default_read()).is_err());
    }

    #[test]
    fn extract_cont_originals_modes() {
        let line = format!("{:>11}{:>11}{:44} 125 3  1", "1.234500+3", "-2.0-5", "");
        assert_eq!(extract_cont_originals(&line, &default_read()), [None, None]);
        let opts = ReadOpts { preserve_value_strings: true, ..ReadOpts::default() };
        let [a, b] = extract_cont_originals(&line, &opts);
        assert_eq!(a.as_deref(), Some("1.234500+3"));
        assert_eq!(b.as_deref(), Some("-2.0-5"));
    }

    #[test]
    fn write_cont_preserved_uses_original_strings() {
        use crate::value::EndfValue;
        let o = no_linenum();
        let c1 = EndfValue::PreservedFloat(1.0, "1.0+0".into());
        let c2 = EndfValue::Float(2.0);
        let line = write_cont_preserved(&c1, &c2, 1, 2, 3, 4, &ctrl(1, 3, 1), &o);
        assert_eq!(line.len(), 75);
        assert_eq!(line[0..11].trim(), "1.0+0");
        assert_eq!(&line[11..22], &f64_to_fortstr(2.0, &o)[..]);
        let (back, _) = read_cont(&line, &default_read()).unwrap();
        assert_eq!((back.c1, back.c2, back.l1, back.n2), (1.0, 2.0, 1, 4));
    }

    #[test]
    fn write_cont_preserved_int_value_in_float_slot() {
        use crate::value::EndfValue;
        let o = no_linenum();
        let line = write_cont_preserved(
            &EndfValue::Int(3), &EndfValue::Str("x".into()), 0, 0, 0, 0, &ctrl(1, 1, 1), &o,
        );
        let (back, _) = read_cont(&line, &default_read()).unwrap();
        assert_eq!(back.c1, 3.0);
        assert_eq!(back.c2, 0.0, "non-numeric falls back to zero");
    }

    #[test]
    fn text_record_truncates_and_pads() {
        let o = no_linenum();
        let long = "X".repeat(100);
        let line = write_text(&TextRecord { text: long }, &ctrl(1, 1, 451), &o);
        assert_eq!(line.len(), 75);
        assert_eq!(&line[..66], "X".repeat(66));
        let line = write_text(&TextRecord { text: "short".into() }, &ctrl(1, 1, 451), &o);
        assert_eq!(&line[..66], format!("{:<66}", "short"));
        let (t, c) = read_text(&line, &default_read()).unwrap();
        assert_eq!(t.text.len(), 66);
        assert_eq!(t.text.trim_end(), "short");
        assert_eq!(c.mt, 451);
    }

    #[test]
    fn read_text_preserves_leading_spaces() {
        let line = format!("{:<66} 125 1451", "   indented");
        let (t, _) = read_text(&line, &default_read()).unwrap();
        assert!(t.text.starts_with("   indented"));
    }

    #[test]
    fn dir_record_blank_float_fields() {
        let line = write_dir(&DirRecord { l1: 1, l2: 451, n1: 101, n2: 5 }, &ctrl(125, 1, 451), &no_linenum());
        assert_eq!(&line[..22], " ".repeat(22));
        let (d, _) = read_dir(&line, &default_read()).unwrap();
        assert_eq!((d.l1, d.l2, d.n1, d.n2), (1, 451, 101, 5));
    }

    #[test]
    fn intg_roundtrip_all_ndigit() {
        let o = no_linenum();
        for ndigit in 2..=6usize {
            let max = 10i64.pow(ndigit as u32 - 1) - 1;
            let nfields = if ndigit <= 5 { (66 - 11) / (ndigit + 1) } else { (66 - 10) / (ndigit + 1) };
            let kij: Vec<i64> = (0..nfields as i64).map(|i| if i % 2 == 0 { -(i % max) } else { i % max }).collect();
            let rec = IntgRecord { ii: 12, jj: 345, kij: kij.clone() };
            let line = write_intg(&rec, &ctrl(1, 32, 151), ndigit, &o);
            assert_eq!(line.len(), 75, "ndigit={}", ndigit);
            let (back, c) = read_intg(&line, ndigit, &default_read()).unwrap();
            assert_eq!((back.ii, back.jj), (12, 345));
            assert_eq!(back.kij, kij, "ndigit={}", ndigit);
            assert_eq!((c.mf, c.mt), (32, 151));
        }
    }

    #[test]
    fn intg_blank_fields_read_as_zero() {
        let line = format!("{:>5}{:>5}{:56} 125321511", 1, 2, "");
        let (r, _) = read_intg(&line, 3, &default_read()).unwrap();
        assert!(r.kij.iter().all(|&k| k == 0));
        assert_eq!(r.kij.len(), 13);
    }

    #[test]
    fn endf_numbers_empty_writes_nothing() {
        assert!(write_endf_numbers(&[], &ctrl(1, 3, 1), false, &no_linenum()).is_empty());
        let (v, ofs) = read_endf_numbers(&[], 0, 0, &default_read()).unwrap();
        assert!(v.is_empty());
        assert_eq!(ofs, 0);
    }

    #[test]
    fn endf_numbers_chunks_six_per_line() {
        let o = no_linenum();
        let vals: Vec<f64> = (1..=13).map(|i| i as f64 * 0.5).collect();
        let lines = write_endf_numbers(&vals, &ctrl(1, 3, 1), false, &o);
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|l| l.len() == 75));
        // Last line has one value and five blank fields.
        assert_eq!(&lines[2][11..66], " ".repeat(55));
        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let (back, ofs) = read_endf_numbers(&refs, 13, 0, &default_read()).unwrap();
        assert_eq!(ofs, 3);
        assert_eq!(back.iter().map(|(v, _)| *v).collect::<Vec<_>>(), vals);
    }

    #[test]
    fn endf_numbers_to_int_truncates() {
        let lines = write_endf_numbers(&[1.9, -2.0, 300.0], &ctrl(1, 3, 1), true, &no_linenum());
        assert_eq!(&lines[0][..33], "          1         -2        300");
    }

    #[test]
    fn endf_numbers_read_starting_offset() {
        let lines = write_endf_numbers(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0], &ctrl(1, 3, 1), false, &no_linenum());
        let mut refs: Vec<&str> = vec!["header"];
        refs.extend(lines.iter().map(|s| s.as_str()));
        let (v, ofs) = read_endf_numbers(&refs, 7, 1, &default_read()).unwrap();
        assert_eq!(ofs, 3);
        assert_eq!(v[6].0, 7.0);
    }

    #[test]
    fn endf_numbers_insufficient_lines_is_error() {
        let lines = write_endf_numbers(&[1.0; 6], &ctrl(1, 3, 1), false, &no_linenum());
        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let err = read_endf_numbers(&refs, 7, 0, &default_read()).unwrap_err();
        assert!(matches!(err, EndfError::UnexpectedEndOfInput { line: 1 }));
    }

    #[test]
    fn endf_values_preserved_and_to_int() {
        use crate::value::EndfValue;
        let o = no_linenum();
        let a = EndfValue::PreservedFloat(1.5, "1.5".into());
        let b = EndfValue::Float(2.5);
        let c = EndfValue::Int(7);
        let lines = write_endf_values(&[&a, &b, &c], &ctrl(1, 3, 1), false, &o);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0][0..11].trim(), "1.5");
        let refs = [lines[0].as_str()];
        let (v, _) = read_endf_numbers(&refs, 3, 0, &default_read()).unwrap();
        assert_eq!(v.iter().map(|x| x.0).collect::<Vec<_>>(), vec![1.5, 2.5, 7.0]);

        let lines = write_endf_values(&[&b, &c, &EndfValue::Str("x".into())], &ctrl(1, 3, 1), true, &o);
        assert_eq!(&lines[0][..33], "          2          7          0");
    }

    #[test]
    fn tab1_body_preserved_matches_plain_without_originals() {
        use crate::value::EndfValue;
        let o = no_linenum();
        let body = Tab1Body {
            nbt: vec![2, 4],
            int: vec![2, 5],
            x: vec![1.0, 2.0, 3.0, 4.0],
            y: vec![0.1, 0.2, 0.3, 0.4],
        };
        let plain = write_tab1_body(&body, &ctrl(1, 3, 1), &o);
        let xs: Vec<EndfValue> = body.x.iter().map(|v| EndfValue::Float(*v)).collect();
        let ys: Vec<EndfValue> = body.y.iter().map(|v| EndfValue::Float(*v)).collect();
        let xr: Vec<&EndfValue> = xs.iter().collect();
        let yr: Vec<&EndfValue> = ys.iter().collect();
        let pres = write_tab1_body_preserved(&body.nbt, &body.int, &xr, &yr, &ctrl(1, 3, 1), &o);
        assert_eq!(plain, pres);
    }

    #[test]
    fn tab1_multi_region_multi_line() {
        let o = no_linenum();
        let np = 10;
        let body = Tab1Body {
            nbt: vec![3, 6, 8, 10],
            int: vec![1, 2, 3, 4],
            x: (0..np).map(|i| i as f64 + 1.0).collect(),
            y: (0..np).map(|i| (i as f64) * 0.125).collect(),
        };
        let head = write_cont(
            &ContRecord { c1: 0.0, c2: 0.0, l1: 0, l2: 0, n1: 4, n2: np as i64 },
            &ctrl(1, 3, 1), &o,
        );
        let mut lines = vec![head];
        lines.extend(write_tab1_body(&body, &ctrl(1, 3, 1), &o));
        // 1 header + 2 interp lines (8 ints) + 4 data lines (20 floats)
        assert_eq!(lines.len(), 7);
        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let (_, back, _, ofs) = read_tab1(&refs, 0, &default_read()).unwrap();
        assert_eq!(ofs, 7);
        assert_eq!(back.nbt, body.nbt);
        assert_eq!(back.int, body.int);
        assert_eq!(back.x, body.x);
        assert_eq!(back.y, body.y);
    }

    #[test]
    fn tab1_body_preserves_original_strings_when_enabled() {
        let line = format!("{:>11}{:>11}{:44} 125 3  1", "1.0+0", " 2.50-1", "");
        let interp = format!("{:>11}{:>11}{:44} 125 3  1", 1, 2, "");
        let refs = [interp.as_str(), line.as_str()];
        let opts = ReadOpts { preserve_value_strings: true, ..ReadOpts::default() };
        let (body, _, xo, yo) = read_tab1_body(&refs, 0, 1, 1, &opts).unwrap();
        assert_eq!(body.x, vec![1.0]);
        assert_eq!(body.y, vec![0.25]);
        assert!(xo[0].is_some() && yo[0].is_some());
        let (_, _, xo, _) = read_tab1_body(&refs, 0, 1, 1, &default_read()).unwrap();
        assert!(xo[0].is_none());
    }

    #[test]
    fn read_tab1_missing_header_is_error() {
        assert!(matches!(
            read_tab1(&[], 0, &default_read()),
            Err(EndfError::UnexpectedEndOfInput { line: 0 })
        ));
        assert!(read_tab2(&[], 3, &default_read()).is_err());
        assert!(read_list(&[], 0, &default_read()).is_err());
    }

    #[test]
    fn read_tab1_truncated_body_is_error() {
        let head = write_cont(
            &ContRecord { c1: 0.0, c2: 0.0, l1: 0, l2: 0, n1: 1, n2: 5 },
            &ctrl(1, 3, 1), &no_linenum(),
        );
        let interp = format!("{:>11}{:>11}{:44} 125 3  1", 5, 2, "");
        let refs = [head.as_str(), interp.as_str()];
        assert!(read_tab1(&refs, 0, &default_read()).is_err());
    }

    #[test]
    fn tab2_empty_interpolation() {
        let body = Tab2Body::default();
        assert!(write_tab2_body(&body, &ctrl(1, 6, 5), &no_linenum()).is_empty());
        let (b, ofs) = read_tab2_body(&[], 4, 0, &default_read()).unwrap();
        assert!(b.nbt.is_empty() && b.int.is_empty());
        assert_eq!(ofs, 4);
    }

    #[test]
    fn list_multi_line() {
        let o = no_linenum();
        let vals: Vec<f64> = (0..8).map(|i| i as f64).collect();
        let head = write_cont(
            &ContRecord { c1: 1.0, c2: 2.0, l1: 3, l2: 4, n1: 8, n2: 2 },
            &ctrl(1, 6, 2), &o,
        );
        let mut lines = vec![head];
        lines.extend(write_endf_numbers(&vals, &ctrl(1, 6, 2), false, &o));
        lines.push("trailing".into());
        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let (cont, back, c, ofs) = read_list(&refs, 0, &default_read()).unwrap();
        assert_eq!(back, vals);
        assert_eq!(ofs, 3);
        assert_eq!((cont.l1, cont.n2), (3, 2));
        assert_eq!(c.mt, 2);
    }

    #[test]
    fn is_send_rejects_non_send() {
        let o = no_linenum();
        let r = default_read();
        // MT != 0
        let l = write_cont(&ContRecord::default(), &ctrl(125, 3, 1), &o);
        assert!(!is_send(&l, &r));
        // Nonzero data field
        let l = write_cont(&ContRecord { n2: 1, ..ContRecord::default() }, &ctrl(125, 3, 0), &o);
        assert!(!is_send(&l, &r));
        let l = write_cont(&ContRecord { c1: 1e-10, ..ContRecord::default() }, &ctrl(125, 3, 0), &o);
        assert!(!is_send(&l, &r));
        // Unparseable line
        assert!(!is_send("garbage garbage garbage", &r));
    }

    #[test]
    fn boundary_records_are_send() {
        let o = WriteOpts::default();
        let r = default_read();
        for l in [write_send(125, 3, &o), write_fend(125, &o), write_mend(&o), write_tend(&o)] {
            assert!(is_send(&l, &r), "{:?}", l);
            assert_eq!(l.len(), 80);
        }
    }

    #[test]
    fn boundary_records_without_linenum_and_zero_as_blank() {
        let o = WriteOpts { include_linenum: false, zero_as_blank: true, ..WriteOpts::default() };
        let l = write_send(125, 3, &o);
        assert_eq!(l.len(), 75);
        assert_eq!(&l[..66], " ".repeat(66));
        assert_eq!(&l[66..], " 125 3  0");
        assert!(is_send(&l, &default_read()), "blank fields read as zero");
    }

    #[test]
    fn is_blank_line_cases() {
        assert!(is_blank_line("\t  \t"));
        assert!(!is_blank_line(" . "));
    }

    // ----- non-ASCII text (columns count characters, not bytes) -----

    #[test]
    fn columns_ascii_and_out_of_range() {
        assert_eq!(columns("abcdef", 1, 3), "bc");
        assert_eq!(columns("abc", 2, 10), "c");
        assert_eq!(columns("abc", 5, 10), "");
        assert_eq!(columns("abc", 2, 1), "", "end before start is empty");
        assert_eq!(columns("", 0, 11), "");
    }

    #[test]
    fn columns_count_characters() {
        let s = "aéb€c";
        assert_eq!(columns(s, 0, 2), "aé");
        assert_eq!(columns(s, 1, 4), "éb€");
        assert_eq!(columns(s, 4, 9), "c");
        assert_eq!(columns(s, 5, 9), "");
    }

    #[test]
    fn fit_width_pads_and_truncates_by_characters() {
        assert_eq!(fit_width("ab", 4), "ab  ");
        assert_eq!(fit_width("abcdef", 4), "abcd");
        assert_eq!(fit_width("éééééé", 4), "éééé");
        assert_eq!(fit_width("é", 3).chars().count(), 3);
    }

    #[test]
    fn read_text_non_ascii_keeps_columns() {
        let line = format!("{}{}", "é".repeat(40), format!("{:26} 125 1451", ""));
        let (t, c) = read_text(&line, &default_read()).unwrap();
        assert_eq!(t.text.chars().count(), 66);
        assert!(t.text.starts_with(&"é".repeat(40)));
        assert_eq!((c.mat, c.mf, c.mt), (125, 1, 451));
    }

    #[test]
    fn read_text_non_ascii_overlong_line() {
        // More than 66 characters of text: the excess is cut off and the
        // control fields are still read from their columns.
        let line = format!("{}{}", "ü".repeat(66), " 125 1451");
        let (t, c) = read_text(&line, &default_read()).unwrap();
        assert_eq!(t.text, "ü".repeat(66));
        assert_eq!((c.mat, c.mf, c.mt), (125, 1, 451));
    }

    #[test]
    fn write_text_non_ascii_roundtrip() {
        let o = no_linenum();
        let line = write_text(&TextRecord { text: "Müller, Ångström".into() }, &ctrl(125, 1, 451), &o);
        assert_eq!(line.chars().count(), 75);
        let (t, c) = read_text(&line, &default_read()).unwrap();
        assert_eq!(t.text.trim_end(), "Müller, Ångström");
        assert_eq!(c.mt, 451);
        // Truncation never splits a character.
        let line = write_text(&TextRecord { text: "€".repeat(70) }, &ctrl(1, 1, 451), &o);
        assert!(line.starts_with(&"€".repeat(66)));
    }

    #[test]
    fn non_ascii_in_numeric_field_is_error_not_panic() {
        let line = format!("{:>11}{:55} 125 3  1", "1.0é+5", "");
        assert!(read_cont(&line, &default_read()).is_err());
        let line = format!("{:>11}{:55} 125 3  1", "ééééééééééé", "");
        assert!(read_cont(&line, &default_read()).is_err());
    }

    // ----- negative and oversized counts -----

    #[test]
    fn read_count_rejects_negative() {
        assert_eq!(read_count(0, "N1").unwrap(), 0);
        assert_eq!(read_count(42, "N1").unwrap(), 42);
        let err = read_count(-1, "N2").unwrap_err();
        assert!(matches!(err, EndfError::NegativeCount { ref field, value: -1 } if field == "N2"));
        assert_eq!(err.to_string(), "negative count in field 'N2': -1");
    }

    #[test]
    fn read_list_negative_count_is_error() {
        let l = format!("{:22}{:>11}{:>11}{:>11}{:>11} 125 6  2", "", 0, 0, -1, 0);
        let err = read_list(&[l.as_str()], 0, &default_read()).unwrap_err();
        assert!(matches!(err, EndfError::NegativeCount { value: -1, .. }), "{:?}", err);
    }

    #[test]
    fn read_tab1_and_tab2_negative_counts_are_errors() {
        let r = default_read();
        let nr_neg = format!("{:22}{:>11}{:>11}{:>11}{:>11} 125 3  1", "", 0, 0, -1, 2);
        let np_neg = format!("{:22}{:>11}{:>11}{:>11}{:>11} 125 3  1", "", 0, 0, 1, -5);
        assert!(matches!(read_tab1(&[nr_neg.as_str()], 0, &r), Err(EndfError::NegativeCount { .. })));
        assert!(matches!(read_tab1(&[np_neg.as_str()], 0, &r), Err(EndfError::NegativeCount { .. })));
        assert!(matches!(read_tab2(&[nr_neg.as_str()], 0, &r), Err(EndfError::NegativeCount { .. })));
    }

    #[test]
    fn huge_count_fails_before_allocating() {
        let l = format!("{:22}{:>11}{:>11}{:>11}{:>11} 125 6  2", "", 0, 0, 99_999_999_999i64, 0);
        let err = read_list(&[l.as_str()], 0, &default_read()).unwrap_err();
        assert!(matches!(err, EndfError::UnexpectedEndOfInput { .. }), "{:?}", err);
    }
}
