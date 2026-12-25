Replaces #2786, which tried another rule. Refs #2778, Refs #2730.

## Summary
`pmat analyze reachability` lists the `.rs` files that no build compiles.

**Three files in that list were wrong.** `src/demo/templates/html.rs` pulls them in with `include_str!`, so deleting them breaks the build. I noticed because it did. The scan already followed `include!`. It now follows `include_str!` and `include_bytes!` too, read as Rust tokens, but only to the file itself: a file that is included as text brings no modules with it. The limit for orphaned files goes from 40 to 37.

**The special case for `pmat_broken_tests` is gone.** The scan used to keep a second list for files behind this cfg. They are all deleted, and `src/broken_tests_quarantine_tests.rs` fails as soon as code uses the cfg again. With the list go the `quarantined_*` fields in the JSON of `pmat analyze reachability` and the limit `quarantined_files`.

#2786 tried to teach the special case about text includes instead. Its review showed that the rule was wrong in both directions, so I removed the rule.

## Checks
The limit `quarantined_files` (0) is gone, because the test in `src/broken_tests_quarantine_tests.rs` checks the same with a limit of zero and finds more: it reads Rust tokens in `src`, `tests`, `examples` and `benches`. Nothing is checked less.

GATE CHANGE: yes

## Test plan
- `a_file_included_as_text_is_no_orphan_but_its_modules_are` fails without the change.
- `text_includes_are_read_as_code`: several calls on one line, a path on the next line, calls in comments and strings, and the tuple `(include_str, ("a.rs", 1))` from the review of #2781.
- `a_module_behind_a_cfg_is_reachable`.
- RESULT

🤖 Generated with [Claude Code](https://claude.com/claude-code)
