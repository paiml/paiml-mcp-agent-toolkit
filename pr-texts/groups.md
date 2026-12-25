`pmat analyze dead-code` missed most unused methods, fields and enum variants. rustc puts those of one type into one message:

```
warning: methods `first`, `second`, and `third` are never used
warning: fields `step` and `limit` are never read
warning: multiple methods are never used
```

pmat read one name per message and knew only the singular forms. Of the three methods it counted `first`, with the type `other`; of the fields nothing; of the last form, which rustc uses from seven items on, nothing either.

Each item has its own primary span with file, line and name, so each span gives one item now.

| Test program with 25 unused items | 3.75.1 | this PR |
|---|---|---|
| items in the report | 11 | 25 |
| of them without a known kind | 2 | 0 |

- **Higher numbers:** projects with such groups get more dead items, more dead lines and a higher percentage. A CI job with `--fail-on-violation` or a maximum can turn red.
- **Stored reports:** they get schema 6, so a report of an older pmat is not shown again.
- **Proof:** `contracts/dead-items-v1.yaml` with two equations, both proven in `contracts/lean/Theorems/Quality/DeadItems.lean`: one item per primary span, and the total does not depend on the grouping.
- **Tests:** a program is compiled for real and all 25 items are compared by line, name and kind. The three old tests of the replaced function are rows of one table now, with nine more messages.

RESULT

Closes #2803

GATE CHANGE: no

🤖 Generated with [Claude Code](https://claude.com/claude-code)
