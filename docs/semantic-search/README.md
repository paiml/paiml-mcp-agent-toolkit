---
schema_version: "1.0"
kind: spec
entrypoints: [docs/semantic-search/README.md]
contract_count: 194
---

# Semantic Code Search

Find functions by the words in them, compare files, and group a project by topic. pmat calculates everything itself and needs no API key.

```console
pmat embed sync
pmat semantic search "read a number and report an error"
pmat semantic similar src/main.rs --limit 10
pmat analyze cluster --method kmeans --k 5
pmat analyze topics --num-topics 10
```

- [Guide](../SEMANTIC-SEARCH-GUIDE.md): all commands and what helps when something goes wrong
- [Architecture](./architecture.md): how the index and the search work

## Contributing

See [CONTRIBUTING.md](../../CONTRIBUTING.md) for development guidelines.

## Verify

This README is a checked document. `pv-readme` turns it into one `readme:Readme` node and validates it against the SHACL shape in [`contracts/readme-root.yaml`](../../contracts/readme-root.yaml). Every command in a `bash` fence must be one a merge-path CI job runs; fences labelled `console` or `text` are illustration. Run locally from the repository root:

```text
pv-readme --check --readme docs/semantic-search/README.md --contracts contracts
sh tests/readme-shape-falsifier.sh
```

The second command grades `README.md` and every `docs/**/README.md`, then plants defects in copies and requires each to be refused.

## Contracts

pmat carries <!-- CONTRACT_COUNT_START -->194<!-- CONTRACT_COUNT_END --> contract files under [`contracts/`](../../contracts/). `pv-readme --write` renders that number by walking the directory for regular `*.yaml` files; the frontmatter `contract_count:` is `contracts/census.json` `n_files`.

## License

See [LICENSE](../../LICENSE) for details.

