# Quality Gates

## Overview

PMAT enforces quality gates based on Toyota Way principles.

## Quality Checks

- Complexity, dead code, duplicates and entropy
- Test coverage
- TODO comments and security patterns
- Required sections of the README, and provability

`--checks` selects some of them, for example `--checks complexity,satd`.

## Usage

```bash
pmat quality-gate --fail-on-violation
```

## Related Documentation

- [Complexity Analysis](./COMPLEXITY_ANALYSIS.md)
- [Mutation Testing](./MUTATION_TESTING.md)
