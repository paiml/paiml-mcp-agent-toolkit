---
epic: null
status: active
vendors: []
---

# Loop & Harness Compliance (`pmat comply loop`, `pmat comply harness`)

- **Tracking Issues:** GH `#2065` (`loop comply`), GH `#2066` (`harness comply`)
- **Implementation:**
  - `src/services/loop_comply.rs` (`LC01`–`LC10`, `CommandRunner` trait + `SystemRunner`)
  - `src/services/harness_comply.rs` (`HC01`–`HC12`, reuses `CommandRunner`)
  - `src/cli/handlers/comply_handlers/loop_harness_handler.rs`

## `pmat comply loop <loop-dir>` (`LC01`–`LC10`)
Validates a recurring agent loop directory against `loop.toml`. Exits `0` iff `violations` and `not_measured` are both empty.
Flags: `--format text|json`, `--rules LC01,LC03`, `--list`.

- `LC01`: `loop.toml` parses and all required fields are present.
- `LC02`: Heartbeat file has a line with `heartbeat_tag` within `1.5 × cadence_secs`.
- `LC03`: Every ledger `write` row carries a non-empty `read_back` result.
- `LC04`: Jidoka — every `undone: true` write has a matching non-expired row in `stop_file`.
- `LC05`: Write kinds subset of `allowed_write_kinds`, per-round count ≤ `per_round_write_cap`, zero `never_list` actions.
- `LC06`: Every worker launch uses `worker_model`.
- `LC07`: Declared `test_command` runs via `CommandRunner` and exits `0`.
- `LC08`: Loop scripts contain no unguarded `rm $VAR`, no Python, and no swallowed read failures (`|| true` / `2>/dev/null`).
- `LC09`: Longest measured round duration `< cadence_secs` and `< command_timeout_secs`.
- `LC10`: Changelog has a timestamped retro row within `retro_interval_secs`.

## `pmat comply harness <harness-dir>` (`HC01`–`HC12`)
Validates an agent harness directory against `harness.toml`. Exits `0` iff `violations` and `not_measured` are both empty.
Flags: `--format text|json`, `--rules HC01,HC03`, `--list`.

- `HC01`: `harness.toml` parses and required fields are present.
- `HC02`: Each instruction file and the total chain are within byte budgets.
- `HC03`: No duplicate instruction files; declared deployed copy pairs are byte-identical.
- `HC04`: Every `@ref:<path>` referenced in instruction files exists on disk.
- `HC05`: Settings JSON parses and every declared key holds its expected value.
- `HC06`: Every required hook exists and passes `--self-test` via `CommandRunner`.
- `HC07`: Every agent markdown file has `model:` frontmatter in `allowed_models`.
- `HC08`: Every skill markdown file has valid `name:` and `description:` frontmatter.
- `HC09`: Memory index and memory markdown files are in bijection with valid frontmatter.
- `HC10`: No secret (`ghp_`, `sk-`, `AKIA`, `BEGIN PRIVATE KEY`) or email pattern in instructions or memory.
- `HC11`: Every declared tool answers `--version` exit `0` via `CommandRunner`.
- `HC12`: Permissions allowlist entries are within `allowed_permissions`; every `required_deny` entry is present.
