// The README is the front page on both crates.io and docs.rs. Its Rust
// examples are compiled by `cargo test`.
#![doc = include_str!("../README.md")]
//!
//! ## Where to Find Things
//!
//! - [`parser::EndfParser`] reads and writes ENDF files;
//!   [`parser::EndfParserBuilder`] lists all options.
//! - [`value::EndfValue`] is the type of all parsed data.
//! - [`parser::SectionFilter`] selects the sections to parse or write.
//! - [`endf_path::EndfPath`] offers more ways to navigate and edit the tree.
//! - [`match_query`] evaluates search expressions such as `/1/451/ZA > 92000`.
//! - [`json`] converts between ENDF data and JSON.
//! - [`error::EndfError`] is the error type of the parser and writer.

pub mod endf_float;
pub mod endf_path;
pub mod error;
pub mod match_query;
pub mod fortran;
pub mod interpreter;
pub mod json;
pub mod options;
pub mod parser;
pub mod recipe;
pub mod records;
pub mod sections;
pub mod value;
