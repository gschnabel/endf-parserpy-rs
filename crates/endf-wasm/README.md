# endf-wasm

WebAssembly bindings for [`endf`](https://crates.io/crates/endf), a
recipe-driven parser and writer for
[ENDF-6](https://www.nndc.bnl.gov/endfdocs/ENDF-102-2023.pdf) nuclear data
files. Parse ENDF text into plain JavaScript objects, edit them, and write
them back to ENDF, entirely client-side in the browser.

This crate is meant to be compiled to WebAssembly and called from JavaScript.
To work with ENDF files in Rust, use [`endf`](https://docs.rs/endf) directly.

## Building

Run these commands in a checkout of the
[repository](https://github.com/gschnabel/endf-parserpy-rs), in
`crates/endf-wasm`.

Build the JavaScript package with [wasm-pack](https://rustwasm.github.io/wasm-pack/):

```bash
cargo install wasm-pack
wasm-pack build --target web --release
```

This produces a `pkg/` directory with `endf_wasm.js`, the `.wasm` binary,
and TypeScript declarations.

## Usage

```js
import init, { WasmEndfParser } from './pkg/endf_wasm.js';

await init();

// Formats: "endf6" (default), "endf6-ext", "jendl", "pendf", "errorr"
const parser = new WasmEndfParser("endf6");

const data = parser.parse(endfText);    // { mf: { mt: { field: value, ... } } }
console.log(data[3][1].AWR);

data[3][1].QM = 1.25e6;
const text = parser.write(data, { preserve_value_strings: true });
```

### List a cross section

```js
const { E, xs } = data[3][1].xstable;   // MF=3, MT=1: total cross section
E.forEach((energy, i) => console.log(`${energy} eV: ${xs[i]} b`));
```

### Open a file chosen by the user

`parse` and `write` throw an `Error` if the data is not valid:

```js
document.querySelector('input[type=file]').addEventListener('change', async (event) => {
  const text = await event.target.files[0].text();
  try {
    const data = parser.parse(text);
    console.log('MF numbers:', Object.keys(data));
  } catch (err) {
    console.error('Not a valid ENDF file:', err.message);
  }
});
```

### API

- `new WasmEndfParser(format?)` creates a parser for the given recipe
  flavour. Parsing is tolerant: number, zero and variable-spec mismatches,
  missing SEND records, a missing tape header and blank lines are accepted.
- `parse(text)` returns the parsed file as nested objects keyed by MF, MT
  and variable name. Sections without a recipe are returned as raw text.
- `write(data, opts?)` returns ENDF text. `opts` may contain the booleans
  `preserve_value_strings`, `keep_E`, `abuse_signpos`, `skip_intzero` and
  `prefer_noexp`. With `preserve_value_strings`, floating-point numbers
  left unchanged since the last `parse` are written exactly as they were read.
  Integer fields may still change between blank and `0`, and fields that the
  format defines as zero are always written as zero.
- `WasmEndfParser.available_formats()` returns the supported format names.

## Demo

The [repository](https://github.com/gschnabel/endf-parserpy-rs) includes an
ENDF Explorer web page (`crates/endf-wasm/www/`) built on this crate, plus a
script that bundles it into a single offline HTML file.

## License

[MIT](https://github.com/gschnabel/endf-parserpy-rs/blob/main/LICENSE)
