# endf-parserpy-rs

A high-performance Rust toolkit for reading, writing, and modifying
[ENDF-6](https://www.nndc.bnl.gov/endfdocs/ENDF-102-2023.pdf) nuclear data
files. Based on the recipe-driven approach of
[endf-parserpy](https://github.com/IAEA-NDS/endf-parserpy), reimplemented
in Rust for speed and safety.

## Features

- **Recipe-driven parsing** -- uses a formal grammar of ENDF recipes to parse
  and write any MF/MT section, supporting the same recipe formats as
  endf-parserpy (endf6, endf6-ext, jendl, pendf, errorr)
- **Two parsing backends** -- a flexible recipe interpreter and a compiled
  parser with statically generated Rust code for each MF/MT combination
- **Python bindings** -- drop-in replacement for endf-parserpy with identical
  data structures (nested dicts), via PyO3
- **CLI tool** -- `endf-tool` for converting, validating, comparing, searching,
  and editing ENDF files ([CLI reference](docs/cli.md))
- **Roundtrip support** -- parse an ENDF file, modify values, and write it
  back to valid ENDF-6 format (data values are preserved; number formatting
  may differ from the original)

## Project Structure

| Crate | Description |
|-------|-------------|
| [`endf`](https://crates.io/crates/endf) | Core library: recipe grammar, interpreter, records, Fortran number formatting, JSON conversion |
| `endf-compiled` | Compiled parser with generated Rust functions for each MF/MT |
| `endf-parserpy-rs` | Python bindings via PyO3 (exposes `EndfParser` and `CompiledParser`) |
| `endf-wasm` | WebAssembly bindings for client-side browser parsing |

## Installation

### Python (via maturin)

Requires Rust >= 1.85 and [maturin](https://www.maturin.rs/).

```bash
pip install maturin

cd crates/endf-parserpy-rs
maturin develop --release
```

### Rust

Add to your `Cargo.toml`:

```toml
[dependencies]
endf = "0.3"
```

### CLI tool

```bash
cargo build --release --bin endf_tool
```

## Performance

Parsing the complete ENDF/B-VIII.1 neutron sublibrary (558 files,
1,280 MiB), one file at a time on a single thread, called from Python:

| Parser | Time | Speed |
|--------|-----:|------:|
| endf-parserpy Python interpreter (`endf6-ext`) | ~463 s | 2.8 MiB/s |
| endf-parserpy C++ compiled parser (`endf6-ext`) | 5.0 s | 255 MiB/s |
| endf-parserpy-rs interpreter (`endf6-ext`) | 43.4 s | 29.5 MiB/s |
| endf-parserpy-rs compiled parser (`endf6`) | 22.0 s | 58.2 MiB/s |

Times include building the Python dicts. The Python interpreter time is
extrapolated from every third file (186 files, 389 MiB, 141 s); all other
parsers were timed on the full library. Measured with
`benchmarks/benchmark_parsers.py`.

Pure Rust performance (no Python overhead), measured with the `bench_all`
binary of `endf-compiled`:

| Parser | Time | Speed |
|--------|-----:|------:|
| Rust interpreter (`endf6-ext`) | 36.4 s | 35.2 MiB/s |
| Rust compiled parser (`endf6`) | 15.2 s | 84.3 MiB/s |

All parsers report zero errors. Setup: AMD Ryzen AI 9 HX 370, Linux,
Python 3.14, endf-parserpy 0.19.0, endf-parserpy-rs 0.3.0; best of two runs
(the Python interpreter ran once). For parsing speed alone, the C++ parser
of endf-parserpy 0.19 is the fastest option; endf-parserpy-rs runs without
a C++ toolchain, also in the browser via WebAssembly, and its pure-Rust API
avoids the dict conversion.

To reproduce:

```bash
pip install endf-parserpy          # reference parsers
maturin develop --release -m crates/endf-parserpy-rs/Cargo.toml
python benchmarks/benchmark_parsers.py /path/to/neutrons-version.VIII.1
cargo run --release -p endf-compiled --bin bench_all -- /path/to/neutrons-version.VIII.1
```

## Quick Start

### Python

```python
from endf_parserpy_rs import EndfParser

parser = EndfParser()
data = parser.parsefile("neutrons.endf")

# Access MF=3, MT=1
section = data[3][1]
print(f"ZA = {section['ZA']}, AWR = {section['AWR']}")

# Modify and write back
section["QM"] = 1.5
parser.writefile("modified.endf", data)
```

The compiled parser offers better performance for the built-in recipes:

```python
from endf_parserpy_rs import CompiledParser

parser = CompiledParser()
data = parser.parsefile("neutrons.endf")
```

### Rust

```rust
use endf::parser::EndfParser;
use std::path::Path;

let parser = EndfParser::new()?;
let data = parser.parse_file(Path::new("neutrons.endf"))?;

if let Some(qm) = data.get_path("3/1/QM") {
    println!("QM = {}", qm);
}

let output = parser.write(&data)?;
std::fs::write("modified.endf", output)?;
```

### CLI

```bash
# Convert ENDF to JSON
endf-tool convert input.endf output.json --to json --indent 2

# Convert JSON back to ENDF
endf-tool convert output.json roundtrip.endf --to endf

# Validate files
endf-tool validate data/*.endf

# Compare two files
endf-tool compare original.endf modified.endf

# Inspect a variable
endf-tool show 1/451/ZA input.endf

# Search across files
endf-tool match data/*.endf -q "/1/451/ZA > 92000"

# Replace a variable
endf-tool replace 1/451/ZA source.endf dest.endf
```

See the full [CLI reference](docs/cli.md) for all commands and options.

## Relationship to endf-parserpy

This project reimplements the core of
[endf-parserpy](https://github.com/IAEA-NDS/endf-parserpy) in Rust.
The Python bindings provide the same API shape and identical data structures
(nested Python dicts keyed by MF/MT), making migration straightforward:

```python
# endf-parserpy
from endf_parserpy import EndfParserPy
parser = EndfParserPy(ignore_zero_mismatch=True)

# endf-parserpy-rs (this project)
from endf_parserpy_rs import EndfParser
parser = EndfParser(ignore_zero_mismatch=True)
```

## Status

This project is in an early stage. Core parsing and writing functionality
works and has been validated against endf-parserpy on the ENDF/B-VIII.1
neutron sublibrary, but not all features and options have been
comprehensively tested. In particular, write-mode formatting options,
edge cases in less common MF/MT sections, and non-default recipe formats
may contain bugs. Use with appropriate caution and please report any
issues you encounter.

## References

The recipe-driven approach used in this project is described in:

> G. Schnabel, D. Lopez Aldama, R. Capote,
> *How to explain ENDF-6 to computers: A formal ENDF format description language*,
> [arXiv:2312.08249](https://arxiv.org/abs/2312.08249) (2023)

## WebAssembly Demo

The interpreter also compiles to WebAssembly, enabling client-side ENDF
parsing in the browser. A small demo app lets you upload an ENDF file,
explore the parsed data as a collapsible tree, edit values, and save the
result back to ENDF format. All parsing and writing happens in the browser's
WebAssembly sandbox — no data ever leaves the machine.

```bash
# requires wasm-pack: cargo install wasm-pack
cd crates/endf-wasm
wasm-pack build --target web --release
python3 -m http.server 8080
# open http://localhost:8080/www/
```

The local web server above is only needed because the `--target web` build
loads the `.wasm` via `fetch()` and ES-module `import`, which browsers block
on the `file://` protocol — it is **not** a network dependency (it serves
local files over `localhost`).

### Fully offline single-file build

To produce a single self-contained `.html` that runs by **double-clicking**
it (no server, no network, works from `file://`), build the `no-modules`
target and inline everything with the bundled script:

```bash
cd crates/endf-wasm
wasm-pack build --target no-modules --release --out-dir pkg-nomod
python3 build_standalone.py
# produces www/endf-explorer-offline.html (~0.9 MB, wasm base64-embedded)
```

The resulting file embeds the WebAssembly binary as base64 and instantiates
it from bytes (`WebAssembly.instantiate`) instead of fetching it, so it makes
no network requests whatsoever — ideal for offline demos.

## Testing

`cargo test --workspace` runs the unit and integration tests, which need no
external data.

Tests that read real evaluations are ignored by default. To run them, point
`ENDF_DIR` at an ENDF/B library: either its root, with sublibrary folders
such as `neutrons-version.VIII.1`, or a single folder of `.endf` files.

```bash
ENDF_DIR=/path/to/ENDF-B-VIII.1 cargo test -p endf --release -- --ignored
```

These tests parse, write and re-parse every file in every sublibrary, and
check that nothing changes beyond the rounding of floats to 11-character
fields. With `preserve_value_strings`, no values may change at all. A full
run over ENDF/B-VIII.1 (5,135 files) takes about 10 minutes.

## Documentation

- [CLI Reference](docs/cli.md)
- [Python API](docs/python-api.md)
- [Rust API](docs/rust-api.md)

## License

[MIT](LICENSE)

Copyright (c) 2022-2025 International Atomic Energy Agency\
Copyright (c) 2025-2026 Georg Schnabel
