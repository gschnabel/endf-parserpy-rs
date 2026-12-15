//! The error type [`EndfError`] and the [`EndfResult`] alias.

use thiserror::Error;

#[derive(Error, Debug)]
pub enum EndfError {
    #[error("invalid float: '{input}'")]
    InvalidFloat { input: String },
    #[error("invalid integer: '{input}'")]
    InvalidInteger { input: String },
    #[error("number mismatch in field '{field}': expected {expected}, got {got}")]
    NumberMismatch { expected: f64, got: f64, field: String },
    #[error("zero mismatch in field '{field}': expected 0, got {got}")]
    ZeroMismatch { got: f64, field: String },
    #[error("unexpected control record: expected ({expected_mat},{expected_mf},{expected_mt}), got ({got_mat},{got_mf},{got_mt})")]
    UnexpectedControlRecord {
        expected_mat: i32,
        expected_mf: i32,
        expected_mt: i32,
        got_mat: i32,
        got_mf: i32,
        got_mt: i32,
    },
    #[error("unexpected control record: {message}")]
    UnexpectedControlRecordMsg { message: String },
    #[error("unexpected end of input at line {line}")]
    UnexpectedEndOfInput { line: usize },
    #[error("unexpected end of input: {message}")]
    UnexpectedEndOfInputMsg { message: String },
    #[error("blank line at line {line}")]
    BlankLine { line: usize },
    #[error("not a section end record at line {line}")]
    NotSectionEnd { line: usize },
    #[error("not a section end record: {message}")]
    NotSectionEndMsg { message: String },
    #[error("variable not found: '{name}'")]
    VariableNotFound { name: String },
    #[error("index not found: '{name}' with indices {indices:?}")]
    IndexNotFound { name: String, indices: Vec<i64> },
    #[error("several unbound variables in expression")]
    SeveralUnboundVariables,
    #[error("size mismatch: expected {expected}, got {got}")]
    SizeMismatch { expected: usize, got: usize },
    #[error("missing section: '{name}'")]
    MissingSection { name: String },
    #[error("inconsistent variable assignment for '{name}'")]
    InconsistentVariableAssignment { name: String },
    #[error("recipe parse error: {message}")]
    RecipeParse { message: String },
    #[error("variable in denominator: '{name}'")]
    VariableInDenominator { name: String },
    #[error("abbreviation name collision: '{name}'")]
    AbbreviationNameCollision { name: String },
    #[error("more list elements expected: got {got}, expected {expected}")]
    MoreListElementsExpected { expected: usize, got: usize },
    #[error("unconsumed list elements: {remaining} remaining")]
    UnconsumedListElements { remaining: usize },
    #[error("inconsistent section brackets")]
    InconsistentSectionBrackets,
    #[error("loop variable error: '{name}'")]
    LoopVariableError { name: String },
    #[error("stop: {message}")]
    Stop { message: String },
    #[error("non-integer float {value} in integer field '{field}'")]
    NonIntegerField { field: String, value: f64 },
    #[error("float value {value} in integer field '{field}' (strict_datatypes mode)")]
    StrictFloatInIntField { field: String, value: f64 },
    #[error("negative array index {index} cannot be stored in a list")]
    NegativeIndex { index: i64 },
    #[error("negative count in field '{field}': {value}")]
    NegativeCount { field: String, value: i64 },
    #[error("file already exists: {path}")]
    FileExists { path: std::path::PathBuf },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type EndfResult<T> = Result<T, EndfError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_include_context() {
        let cases: Vec<(EndfError, &str)> = vec![
            (EndfError::InvalidFloat { input: "1.x".into() }, "invalid float: '1.x'"),
            (EndfError::InvalidInteger { input: "abc".into() }, "invalid integer: 'abc'"),
            (
                EndfError::NumberMismatch { expected: 1.0, got: 2.0, field: "QM".into() },
                "number mismatch in field 'QM': expected 1, got 2",
            ),
            (
                EndfError::ZeroMismatch { got: 3.5, field: "L1".into() },
                "zero mismatch in field 'L1': expected 0, got 3.5",
            ),
            (
                EndfError::UnexpectedControlRecord {
                    expected_mat: 125, expected_mf: 3, expected_mt: 1,
                    got_mat: 125, got_mf: 3, got_mt: 2,
                },
                "unexpected control record: expected (125,3,1), got (125,3,2)",
            ),
            (EndfError::UnexpectedEndOfInput { line: 7 }, "unexpected end of input at line 7"),
            (EndfError::BlankLine { line: 3 }, "blank line at line 3"),
            (EndfError::NotSectionEnd { line: 9 }, "not a section end record at line 9"),
            (EndfError::VariableNotFound { name: "NP".into() }, "variable not found: 'NP'"),
            (
                EndfError::IndexNotFound { name: "E".into(), indices: vec![1, 2] },
                "index not found: 'E' with indices [1, 2]",
            ),
            (EndfError::SizeMismatch { expected: 4, got: 3 }, "size mismatch: expected 4, got 3"),
            (EndfError::MissingSection { name: "xstable".into() }, "missing section: 'xstable'"),
            (
                EndfError::MoreListElementsExpected { expected: 6, got: 4 },
                "more list elements expected: got 4, expected 6",
            ),
            (EndfError::UnconsumedListElements { remaining: 2 }, "unconsumed list elements: 2 remaining"),
            (EndfError::Stop { message: "done".into() }, "stop: done"),
            (
                EndfError::NonIntegerField { field: "NR".into(), value: 1.5 },
                "non-integer float 1.5 in integer field 'NR'",
            ),
            (
                EndfError::StrictFloatInIntField { field: "NR".into(), value: 2.0 },
                "float value 2 in integer field 'NR' (strict_datatypes mode)",
            ),
            (
                EndfError::FileExists { path: "/tmp/x.endf".into() },
                "file already exists: /tmp/x.endf",
            ),
        ];
        for (err, expected) in cases {
            assert_eq!(err.to_string(), expected);
        }
    }

    #[test]
    fn io_error_converts_via_from() {
        fn fails() -> EndfResult<()> {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "nope"))?;
            Ok(())
        }
        let err = fails().unwrap_err();
        assert!(matches!(err, EndfError::Io(ref e) if e.kind() == std::io::ErrorKind::NotFound));
        assert_eq!(err.to_string(), "I/O error: nope");
    }

    #[test]
    fn io_error_exposes_source() {
        use std::error::Error;
        let err = EndfError::from(std::io::Error::new(std::io::ErrorKind::Other, "inner"));
        assert!(err.source().is_some());
        assert!(EndfError::BlankLine { line: 0 }.source().is_none());
    }
}
