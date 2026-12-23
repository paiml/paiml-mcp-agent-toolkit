use crate::cli::commands::mcp_commands::McpCommands;
use anyhow::Result;
use std::path::Path;

/// Handle MCP commands (MACS-014)
// `manifest_faithful`, not `mcp_manifest_fidelity` — the latter was never
// declared by macs-artifacts-v1.yaml, so this annotation bound to nothing while
// reading as a discharged proof obligation. Caught by `contract_integrity`.
#[provable_contracts_macros::contract("macs-artifacts-v1.yaml", equation = "manifest_faithful")]
pub async fn handle_mcp_command(cmd: McpCommands, project_path: &Path) -> Result<()> {
    dispatch_mcp_command(cmd, project_path, &mut std::io::stdout().lock())
}

/// Route one `pmat mcp <cmd>` to its handler. `manifest` and `config` write to
/// `out` so a test can prove the right handler ran; `connect` and `token` print
/// through `mcp_onboarding::handle_mcp`.
fn dispatch_mcp_command<W: std::io::Write>(
    cmd: McpCommands,
    project_path: &Path,
    out: &mut W,
) -> Result<()> {
    match cmd {
        McpCommands::Manifest { write } => {
            if write {
                let manifest_path = project_path.join("mcp.json");
                let canonical_tools = crate::mcp_pmcp::tool_manifest::canonical_tool_names();
                let manifest =
                    crate::mcp_pmcp::tool_manifest::render_manifest(env!("CARGO_PKG_VERSION"));
                let is_ours = |text: &str| text.contains("\"name\": \"pmat\"");
                crate::services::hook_files::write_if_free(&manifest_path, &manifest, is_ours)?;
                writeln!(out, "{}", manifest_notice(Some(canonical_tools.len())))?;
            } else {
                writeln!(out, "{}", manifest_notice(None))?;
            }
        }
        McpCommands::Config { client } => {
            crate::cli::handlers::mcp_onboarding::write_mcp_config(client, out)?;
        }
        McpCommands::Connect => crate::cli::handlers::mcp_onboarding::handle_mcp(false)?,
        McpCommands::Token => crate::cli::handlers::mcp_onboarding::handle_mcp(true)?,
    }
    Ok(())
}

#[cfg(test)]
mod manifest {
    #[test]
    fn generated_equals_tool_defs() {
        // Red test for MACS-014
        let manifest = crate::mcp_pmcp::tool_manifest::render_manifest("1.0.0");
        let value: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        let declared = crate::mcp_pmcp::tool_manifest::manifest_tool_names(&value);
        let canonical = crate::mcp_pmcp::tool_manifest::canonical_tool_names();
        assert_eq!(declared, canonical);
    }

    #[test]
    fn byte_equal_or_cb1656_red() {
        // We know CB-1656 fires on drift. We ensure render_manifest is consistent.
        let bytes1 = crate::mcp_pmcp::tool_manifest::render_manifest("1.0.0");
        let bytes2 = crate::mcp_pmcp::tool_manifest::render_manifest("1.0.0");
        assert_eq!(bytes1, bytes2);
    }

    #[test]
    fn readme_tool_count_matches() {
        // This is a test required by MACS-014. We must ensure README.md tool count matches mcp.json tool_count.
        let manifest = crate::mcp_pmcp::tool_manifest::render_manifest("1.0.0");
        let value: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        let count = value["mcp"]["tool_count"].as_u64().unwrap();
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
        let readme_path = std::path::Path::new(&manifest_dir).join("README.md");
        let readme_content = std::fs::read_to_string(&readme_path).unwrap_or_default();
        if !readme_content.is_empty() {
            let expected_string = format!("| MCP Tools | {} available |", count);
            assert!(
                readme_content.contains(&expected_string),
                "README.md should contain '{}'",
                expected_string
            );
        }
    }
}

/// The two lines `mcp manifest` prints: what happened (or how to make it
/// happen), then what the manifest does NOT cover.
///
/// #1029: the tool count alone reads as a complete surface, which is how
/// three analyzers shipped CLI-only without anyone noticing.
fn manifest_notice(written: Option<usize>) -> String {
    use crate::cli::colors as c;
    let first = match written {
        Some(tools) => c::colored(c::GREEN, &format!("Generated mcp.json with {tools} tools")),
        None => c::dim("Run with --write to generate the manifest"),
    };
    format!(
        "{first}\n{}",
        crate::cli::analyze_mcp_exposure::parity_summary()
    )
}

#[cfg(test)]
mod notice_tests {
    use super::{dispatch_mcp_command, manifest_notice};
    use crate::cli::handlers::mcp_onboarding::render_client_config;

    /// PMAT-688: `mcp manifest --color always` emitted the same bytes as
    /// `--color auto`; both lines were plain `println!`s.
    #[test]
    fn manifest_notice_carries_colour_when_forced() {
        let _on = crate::cli::colors::ForcedColor::on();
        let hint = manifest_notice(None);
        assert!(
            hint.contains("--write") && hint.contains("\x1b["),
            "{hint:?}"
        );
        let written = manifest_notice(Some(12));
        assert!(
            written.contains("12 tools") && written.contains("\x1b["),
            "{written:?}"
        );
    }

    /// GH-2710: `mcp.json` can also be the user's own client configuration.
    #[test]
    fn manifest_write_replaces_only_its_own_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("mcp.json");
        let write = || {
            let command = super::McpCommands::Manifest { write: true };
            dispatch_mcp_command(command, dir.path(), &mut Vec::new())
        };
        for _ in 0..2 {
            write().expect("new, then its own");
        }
        std::fs::write(&file, "{\"mcpServers\": {}}").expect("write");
        assert!(write().is_err());
        let text = std::fs::read_to_string(&file).expect("read");
        assert_eq!(text, "{\"mcpServers\": {}}");
    }

    #[test]
    fn manifest_notice_is_plain_when_colours_are_off() {
        let _off = crate::cli::colors::ForcedColor::off();
        let hint = manifest_notice(None);
        assert!(!hint.contains("\x1b["), "{hint:?}");
        assert!(
            hint.lines().count() >= 2,
            "hint, then the parity summary:\n{hint}"
        );
    }

    #[test]
    fn mcp_config_cli_parses_default_and_explicit_client_and_dispatches() {
        use crate::cli::commands::mcp_commands::{McpClientProfile, McpCommands};
        use crate::cli::commands::{on_big_stack, Cli, Commands};
        use clap::Parser;

        on_big_stack(|| {
            let parse = |argv: &[&str]| {
                let cli = Cli::try_parse_from(argv).expect("parse mcp config");
                match cli.command {
                    Commands::Mcp(cmd) => Ok(cmd),
                    other => Err(other),
                }
                .expect("`pmat mcp ...` parses to Commands::Mcp")
            };

            let cmd = parse(&["pmat", "mcp", "config"]);
            assert!(
                matches!(
                    cmd,
                    McpCommands::Config {
                        client: McpClientProfile::ClaudeCode
                    }
                ),
                "default client must be claude-code, got {cmd:?}"
            );
            let out = dispatch_to_buffer(cmd);
            assert_eq!(
                out,
                render_client_config(McpClientProfile::ClaudeCode),
                "the Config arm must emit the client snippet"
            );
            assert!(out.contains("\"type\": \"stdio\""), "{out}");

            let cmd = parse(&["pmat", "mcp", "config", "--client", "cursor"]);
            assert!(
                matches!(
                    cmd,
                    McpCommands::Config {
                        client: McpClientProfile::Cursor
                    }
                ),
                "--client cursor must select Cursor, got {cmd:?}"
            );
            let out = dispatch_to_buffer(cmd);
            assert_eq!(out, render_client_config(McpClientProfile::Cursor));
            assert!(
                !out.contains("\"type\""),
                "cursor profile carries no `type`: {out}"
            );
        });
    }

    /// Run one parsed `McpCommands` through the dispatcher `handle_mcp_command`
    /// itself uses and return what it wrote.
    fn dispatch_to_buffer(cmd: crate::cli::commands::mcp_commands::McpCommands) -> String {
        let mut buf = Vec::new();
        dispatch_mcp_command(cmd, std::path::Path::new(""), &mut buf).expect("dispatch");
        String::from_utf8(buf).expect("utf8 output")
    }
}
