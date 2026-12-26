//! Which reusable workflow a CI file calls, for the scores that know what it does.

/// Whether a job calls `sovereign-ci.yml`. The word alone, for example in a comment, gave the
/// points of about ten checks (GH-2725).
pub(crate) fn calls_sovereign_ci(workflows: &str) -> bool {
    let calls = workflows.lines().filter_map(|line| {
        let key = line.trim_start().trim_start_matches("- ");
        key.strip_prefix("uses:")
    });
    let workflow = |call: &str| {
        let call = call.split('#').next().unwrap_or_default();
        let file = call.split('@').next().unwrap_or_default();
        let file = file.trim().trim_matches(['"', '\'']);
        file.ends_with("/.github/workflows/sovereign-ci.yml")
    };
    calls.into_iter().any(workflow)
}

/// The text without lines that are only a comment.
pub(crate) fn without_comments(workflow: &str) -> String {
    let lines = workflow.lines();
    let code = lines.filter(|line| !line.trim_start().starts_with('#'));
    code.collect::<Vec<_>>().join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_call_counts() {
        let called =
            "jobs:\n  ci:\n    uses: org/.github/.github/workflows/sovereign-ci.yml@main\n";
        assert!(calls_sovereign_ci(called));
        for text in [
            "# we might use sovereign-ci.yml one day\n",
            "    # uses: org/.github/.github/workflows/sovereign-ci.yml@main\n",
            "      - run: echo sovereign-ci\n",
            "    uses: org/x/.github/workflows/other.yml@main # not sovereign-ci.yml\n",
        ] {
            assert!(!calls_sovereign_ci(text), "{text}");
        }
        assert_eq!(
            without_comments("a: 1\n  # cargo audit\nb: 2\n"),
            "a: 1\nb: 2\n"
        );
    }
}
