---
schema_version: "1.0"
kind: spec
entrypoints: [docs/architecture/ARCHITECTURE.md]
contract_count: 176
---

# PMAT Architecture Documentation

## Overview

This directory contains architectural documentation for PMAT.

## Contents

- [Architecture Overview](../architecture.md)
- [Polyglot AST Architecture](./polyglot-ast-architecture.md)
- [Decisions](./decisions/) - Architecture Decision Records (ADRs)
- [Execution](./execution/) - Execution and roadmap documentation

## Related Documentation

- [Main Architecture Doc](../architecture.md)
- [Features](../features/)

## Verify

This README is a checked document. `pv-readme` turns it into one `readme:Readme` node and validates it against the SHACL shape in [`contracts/readme-root.yaml`](../../contracts/readme-root.yaml). Every command in a `bash` fence must be one a merge-path CI job runs; fences labelled `console` or `text` are illustration. Run locally from the repository root:

```text
pv-readme --check --readme docs/architecture/README.md --contracts contracts
sh tests/readme-shape-falsifier.sh
```

The second command grades `README.md` and every `docs/**/README.md`, then plants defects in copies and requires each to be refused.

## Contracts

pmat carries <!-- CONTRACT_COUNT_START -->176<!-- CONTRACT_COUNT_END --> contract files under [`contracts/`](../../contracts/). `pv-readme --write` renders that number by walking the directory for regular `*.yaml` files; the frontmatter `contract_count:` is `contracts/census.json` `n_files`.
