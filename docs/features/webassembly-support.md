# WebAssembly and AssemblyScript

pmat has two commands for them. Both print a summary; `--format json` prints the same as JSON.

## WebAssembly

```bash
pmat analyze web-assembly
```

For a folder with `add.wasm` and `math.wat`:

```text
📁 Found 2 WebAssembly files
✅ Analyzed binary: ./add.wasm
✅ Parsed WAT: ./math.wat
⚠️  Not reported: ./math.wat — .wat text format is parsed for security/complexity checks only; metrics come from binary .wasm files

1. ./add.wasm — functions 1 / memory pages 0
```

Three options add a section each:

```bash
pmat analyze web-assembly --security --memory-analysis --complexity
```

```text
## Security (--security)
- [info/security] ./add.wasm no issue found by the binary format/size rules
- [Medium/ResourceExhaustion] ./math.wat line 2: linear memory declared with initial 1 page(s) and no maximum — the module can grow memory without bound

## Memory (--memory-analysis)
- [info/linear-memory] ./add.wasm declares no linear memory

## Complexity (--complexity)
- [info/text-module-complexity] ./math.wat 1 branches (if, br_if, br_table), 0 loops
```

The security rules look at the format, the size and the memory of a module. They are not an audit.

## AssemblyScript

```bash
pmat analyze assembly-script
```

It measures the complexity of each file:

```text
1. ./index.ts — cyclomatic 2 / cognitive 2
```

`pmat analyze complexity` reads the same files and lists each function.
