# endf

A recipe-driven toolkit for reading, writing, and modifying
[ENDF-6](https://www.nndc.bnl.gov/endfdocs/ENDF-102-2023.pdf) nuclear data
files in Rust.

The crate uses the formal ENDF format descriptions ("recipes") of
[endf-parserpy](https://github.com/IAEA-NDS/endf-parserpy) to parse MF/MT
sections into structured data and to write that data back as ENDF-6 text.

## Features

- **Recipe-driven** -- one formal grammar drives both reading and writing,
  with five recipe formats: endf6, endf6-ext, jendl, pendf, errorr
- **Roundtrip support** -- parse a file, modify values, and write it back;
  optionally keep the original text of unchanged floating-point numbers
- **JSON conversion** -- convert between ENDF and JSON representations
- **Parallel parsing** -- optional multi-threaded section parsing via rayon
- **Command-line tool** -- convert, validate, compare, search, and edit ENDF
  files

## Installation

```toml
[dependencies]
endf = "0.3"
```

Parallel parsing is enabled by default. Turn it off with
`default-features = false`, for example when compiling to WebAssembly.

## Quick Start

```rust,no_run
use endf::parser::EndfParser;
use endf::value::EndfValue;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = EndfParser::new()?;
    let mut data = parser.parse_file(Path::new("neutrons.endf"))?;

    // Read the variable QM of section MF=3, MT=1
    if let Some(qm) = data.get_path("3/1/QM") {
        println!("QM = {}", qm);
    }

    // Modify it and write a new file (fails if the file already exists)
    data.set_path("3/1/QM", EndfValue::Float(1.5));
    parser.write_file(Path::new("modified.endf"), &data)?;
    Ok(())
}
```

## Data Structure

A parsed file is a tree of nested dictionaries: MF number, then MT number,
then the variable names used in the recipes. Paths such as `"3/1/QM"` walk
this tree. Sections without a recipe are kept as raw text.

| Path | Content |
|------|---------|
| `1/451/ZA` | ZA number, from the general information section |
| `3/1/AWR` | Atomic weight ratio, from the total cross section |
| `3/1/xstable/E` | Energies of the total cross section |
| `3/1/xstable/xs` | Cross section values at those energies |

## Examples

### Read a cross section

```rust,no_run
use endf::parser::EndfParser;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = EndfParser::new()?.parse_file(Path::new("neutrons.endf"))?;

    let energies = data.get_path("3/1/xstable/E").and_then(|v| v.as_list());
    let values = data.get_path("3/1/xstable/xs").and_then(|v| v.as_list());

    if let (Some(energies), Some(values)) = (energies, values) {
        for (e, xs) in energies.iter().flatten().zip(values.iter().flatten()) {
            println!("{} eV: {} b", e, xs);
        }
    }
    Ok(())
}
```

### Choose a recipe format and tolerate deviations

Released libraries do not always follow the format strictly. The builder
selects the recipe format and which deviations to accept:

```rust,no_run
use endf::parser::EndfParser;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = EndfParser::builder()
        .endf_format("jendl")
        .ignore_number_mismatch(true)
        .ignore_send_records(true)
        .ignore_missing_tpid(true)
        .nofail(true) // keep sections that cannot be parsed as raw text
        .build()?;
    let data = parser.parse_file(Path::new("neutrons.endf"))?;
    println!("has MF3: {}", data.contains_key(3));
    Ok(())
}
```

| Format | Description |
|--------|-------------|
| `endf6` | Standard ENDF-6 |
| `endf6-ext` | Default: ENDF-6 with obsolete LVT support and JENDL's MF8/MT457 |
| `jendl` | JENDL-specific MF8/MT457 handling |
| `pendf` | Pointwise ENDF (NJOY output) |
| `errorr` | ERRORR covariance format (NJOY output) |

### Edit a file without reformatting other numbers

With `preserve_value_strings`, floating-point numbers that you do not change
are written exactly as they were read:

```rust,no_run
use endf::parser::EndfParser;
use endf::value::EndfValue;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = EndfParser::builder().preserve_value_strings(true).build()?;
    let mut data = parser.parse_file(Path::new("neutrons.endf"))?;
    data.set_path("3/1/QM", EndfValue::Float(1.5));
    parser.write_file(Path::new("modified.endf"), &data)?;
    Ok(())
}
```

Other parts of a line can still change: blank integer fields may be written
as `0` (or the reverse), and fields that the format defines as zero are written
as zero even if the original file had another value there.

### Parse only some sections

Skipping sections you do not need saves time. They stay in the result as raw
text, so the file can still be written completely:

```rust,no_run
use endf::parser::{EndfParser, MfMtSelector, SectionFilter};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // All of MF=3, and MT=451 of MF=1
    let filter = SectionFilter::including([
        MfMtSelector::Mf(3),
        MfMtSelector::MfMt(1, 451),
    ]);
    let parser = EndfParser::new()?;
    let data = parser.parse_file_filtered(Path::new("neutrons.endf"), &filter)?;
    println!("ZA = {:?}", data.get_path("1/451/ZA"));
    Ok(())
}
```

### Convert to JSON and back

```rust,no_run
use endf::json::{from_json_string, to_json_string};
use endf::parser::EndfParser;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parser = EndfParser::new()?;
    let data = parser.parse_file(Path::new("neutrons.endf"))?;

    let json = to_json_string(&data, true)?; // true: indented output
    std::fs::write("neutrons.json", &json)?;

    let restored = from_json_string(&json)?;
    parser.write_file(Path::new("from_json.endf"), &restored)?;
    Ok(())
}
```

## Command-Line Tool

`cargo install endf` installs the `endf_tool` program:

```bash
endf_tool convert input.endf output.json --to json --indent 2
endf_tool validate data/*.endf
endf_tool compare original.endf modified.endf
endf_tool show 1/451/ZA input.endf
endf_tool match data/*.endf -q "/1/451/ZA > 92000"
```

The tool checks files more strictly than the library does by default. If it
rejects a file because of small deviations from the format, add
`--ignore-mismatches`.

See the
[CLI reference](https://github.com/gschnabel/endf-parserpy-rs/blob/main/docs/cli.md)
for all commands and options.

## Related Packages

The [repository](https://github.com/gschnabel/endf-parserpy-rs) also contains
Python bindings and [`endf-wasm`](https://crates.io/crates/endf-wasm),
WebAssembly bindings for parsing ENDF files in the browser.

## Status

This project is at an early stage. Parsing and writing have been tested on the
ENDF/B-VIII.1 library, but less common options and the non-default recipe
formats have seen less testing. Please
[report any issues](https://github.com/gschnabel/endf-parserpy-rs/issues).

The recipe approach is described in G. Schnabel, D. Lopez Aldama, R. Capote,
*How to explain ENDF-6 to computers: A formal ENDF format description
language*, [arXiv:2312.08249](https://arxiv.org/abs/2312.08249) (2023).

## License

[MIT](https://github.com/gschnabel/endf-parserpy-rs/blob/main/LICENSE)
