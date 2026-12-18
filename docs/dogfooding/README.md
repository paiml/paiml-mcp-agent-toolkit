---
schema_version: "1.0"
kind: spec
entrypoints: [docs/dogfooding/README.md]
contract_count: 176
---

# PMAT Dogfooding Documentation

This directory contains documentation of PMAT features being dogfooded (used on itself) during development.

## Purpose

"Eating our own dog food" ensures:
- Features work in real-world scenarios
- Developer experience is validated
- Issues are caught before release
- Documentation matches actual usage

## Dogfooding Reports

### Active

- **[v2.139.0-INTEGRATION-SHOWCASE.md](./v2.139.0-INTEGRATION-SHOWCASE.md)** - Complete integration of scaffolding & maintenance system (October 2025)
  - Quality gates configuration
  - Roadmap maintenance validation
  - Health check performance (9.8s, 95% improvement)
  - Git hooks integration
  - All 28 tickets across Sprints 16-20

### Historical

- **[SPRINT-19-DOGFOODING-RESULTS.md](./SPRINT-19-DOGFOODING-RESULTS.md)** - Sprint 19 CLI integration findings (October 2025)
  - Health command timeout issues (led to Sprint 20)
  - Naming convention problems
  - UX improvement opportunities

## Quick Reference

### Commands Dogfooded

```console
# Quality gates
pmat quality-gates init
pmat quality-gates validate
pmat quality-gates run --report

# Roadmap maintenance
pmat maintain roadmap --validate
pmat maintain roadmap --health
pmat maintain roadmap --fix

# Health checks
pmat maintain health              # 9.8s
pmat maintain health --quick      # 12.5s
pmat maintain health --all        # Full checks

# Git hooks
pmat hooks install
pmat hooks status
pmat hooks verify
```

### Validation Status

| Feature | Status | Validation |
|---------|--------|------------|
| Quality Gates | ✅ Active | Configuration in `.pmat-gates.toml` |
| Roadmap Validation | ✅ Passing | All 28 tickets tracked |
| Health Checks | ✅ Working | 9.8s (95% faster) |
| Git Hooks | ✅ Active | Pre-commit blocking violations |
| Progress Indicators | ✅ Working | All operations >5s |
| Enhanced Errors | ✅ Working | Rich messages with suggestions |

## Integration Timeline

1. **Sprint 16-18** (September 2025)
   - Scaffolding foundation
   - Maintenance engine
   - Quality gate automation

2. **Sprint 19** (October 2025)
   - CLI integration
   - Initial dogfooding
   - Issue identification

3. **Sprint 20** (October 2025)
   - UX improvements
   - Performance optimization
   - Full integration

4. **v2.139.0 Release** (October 6, 2025)
   - Published to crates.io
   - Complete dogfooding validation
   - Production ready

## Lessons Learned

### What Works

1. **Rapid Feedback** - 9.8s health checks enable fast iteration
2. **Early Detection** - Pre-commit hooks catch issues immediately
3. **Clear Errors** - Rich error messages reduce debugging time
4. **Automation** - Roadmap validation prevents documentation drift

### Improvements Made

1. **Performance** - Sprint 20 addressed 300s+ timeout (95% improvement)
2. **Naming** - Fixed kebab-case vs snake_case confusion
3. **Progress** - Added visual feedback for long operations
4. **Testing** - 27 CLI integration tests ensure reliability

## Related Documentation

- **Feature Guide**: [SCAFFOLDING-AND-MAINTENANCE.md](../features/SCAFFOLDING-AND-MAINTENANCE.md)
- **Sprint Summary**: [SPRINT-20-SUMMARY.md](../sprints/SPRINT-20-SUMMARY.md)
- **Release Notes**: [v2.139.0.md](../release_notes/v2.139.0.md)
- **Roadmap**: [ROADMAP.md](../../ROADMAP.md)

## Contributing

When adding new features:

1. **Dogfood First** - Use feature in PMAT development
2. **Document Issues** - Create dogfooding report
3. **Iterate** - Address issues before release
4. **Validate** - Ensure feature works in real scenarios

---

*Last Updated: 2025-10-06 | v2.139.0*

## Verify

This README is a checked document. `pv-readme` turns it into one `readme:Readme` node and validates it against the SHACL shape in [`contracts/readme-root.yaml`](../../contracts/readme-root.yaml). Every command in a `bash` fence must be one a merge-path CI job runs; fences labelled `console` or `text` are illustration. Run locally from the repository root:

```text
pv-readme --check --readme docs/dogfooding/README.md --contracts contracts
sh tests/readme-shape-falsifier.sh
```

The second command grades `README.md` and every `docs/**/README.md`, then plants defects in copies and requires each to be refused.

## Contracts

pmat carries <!-- CONTRACT_COUNT_START -->176<!-- CONTRACT_COUNT_END --> contract files under [`contracts/`](../../contracts/). `pv-readme --write` renders that number by walking the directory for regular `*.yaml` files; the frontmatter `contract_count:` is `contracts/census.json` `n_files`.
