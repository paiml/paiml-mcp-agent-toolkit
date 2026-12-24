# Single File Mode

Two commands look at one Rust file instead of the whole project:

```bash
# The clippy findings of one file
pmat analyze lint-hotspot --file src/lib.rs
pmat analyze lint-hotspot --file src/lib.rs --format json

# One file against the `extreme` profile
pmat enforce extreme --file src/lib.rs
pmat enforce extreme --file src/lib.rs --ci-mode
```

- `pmat analyze lint-hotspot` runs `cargo clippy`, so the project has to compile. It exits with 1 when
  the file has more than 0.05 findings per line (`--max-density`).
- `pmat enforce extreme` measures the complexity of the file. Debt markers, dead code and duplication are
  those of the folder that the file is in. The coverage comes from an lcov report, which
  `cargo llvm-cov --lcov --output-path lcov.info` writes; without one, pmat says that it was not measured.
- `pmat enforce extreme` exits with 0 even when it finds violations. Use `--ci-mode` in a git hook or in CI:
  with it, violations give exit code 1.
- Neither command changes the file.

`pmat refactor auto` has a `--single-file-mode` too, but it is not implemented for source files: since
3.75.1 it refuses them with exit code 2. `pmat analyze complexity --file src/lib.rs` names the functions
to simplify.
