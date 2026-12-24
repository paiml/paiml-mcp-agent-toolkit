# WASM Scaffolding Guide

`pmat scaffold wasm` creates a small Rust library for WebAssembly.

## Quick Start

```bash
pmat scaffold wasm --name my_wasm
cd my_wasm
make test
```

To build the WebAssembly module you need the compiler target and the `wasm-bindgen` tool. Its
version must be the one of the `wasm-bindgen` crate in `Cargo.lock`.

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli
make wasm-full
```

`make wasm-full` writes the module and its JavaScript to `pkg/`.

## What You Get

```
my_wasm/
├── Cargo.toml
├── Makefile
├── src/
│   ├── lib.rs
│   └── vfs.rs
├── tests/
└── benches/
```

The project is a new git repository. Its pre-commit hook runs clippy, the tests and the
WebAssembly build.

| Target | What it does |
|---|---|
| `make build` | Compiles for `wasm32-unknown-unknown` |
| `make test` | Runs the tests |
| `make coverage` | Writes a coverage report with `cargo llvm-cov` |
| `make quality` | Runs the tests, `cargo fmt`, clippy, and the complexity and debt checks of `pmat`; fails when one of them does |
| `make wasm-full` | Builds, then runs `wasm-bindgen` |
| `make clean` | Removes the build output |

## Options

- `--name <NAME>`: the name of the project
- `--output <PATH>`: the directory in which the project's directory is created
- `--dry-run`: show what would be created, and create nothing
- `--force`: write into an existing directory; a file that is replaced is kept as `<file>.pmat-backup`

`--framework` has one value, `wasm-labs`, and `--quality` has one, `strict`. Both are the default.
pmat refuses other values, and `--features`, with exit code 2.

## More Information

- [Quick Start Guide](./scaffolding-quickstart.md)
- [Examples README](./README.md)
