// CB-1603 Inherited Clause Integrity + CB-1604 Postcondition Weakening —
// included from check_binding_scope.rs.
// Do NOT add `use` imports or `#!` attributes here.

/// Extract `preconditions:` entries for a specific equation from a source
/// YAML's `equations:` block. Returns `None` if the equation or its
/// `preconditions:` key is absent (nothing to inherit); `Some(vec![])` if the
/// list exists but is empty.
///
/// Recognized shape:
/// ```yaml
/// equations:
///   rope:
///     preconditions:
///     - "foo"
///     - "bar"
/// ```
fn yaml_equation_preconditions(content: &str, equation: &str) -> Option<Vec<String>> {
    let lines = yaml_lines::code(content);
    let equations = yaml_lines::block(&lines, 0, "equations")?;
    let fields = yaml_lines::block(equations, 2, equation)?;
    let mut preconditions: Vec<String> = Vec::new();
    for line in yaml_lines::block(fields, 4, "preconditions")? {
        let trimmed = line.trim();
        if let Some(item) = trimmed.strip_prefix('-') {
            preconditions.extend(yaml_lines::unquoted(item));
        } else if let Some(last) = preconditions.last_mut() {
            // A line without a dash goes on with the item above it.
            last.push(' ');
            last.push_str(trimmed);
        }
    }
    Some(preconditions)
}

/// CB-1603 (L3): verify each bound equation's YAML-declared `preconditions:`
/// are reflected in the ticket's `contract.require[]`. Catches inheritance
/// pipeline regressions where a tightening of the bound equation's precond
/// set isn't propagated to in-flight tickets.
///
/// Spec §Inheritance: a ticket inherits preconditions from each bound
/// equation. This check enforces that inheritance at the contract level —
/// equivalent to verifying `inherited-clauses.json` against source YAML,
/// without requiring the intermediate artifact.
pub(crate) fn check_binding_inherited_clauses(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1603: Inherited Clause Integrity";
    let contracts = load_active_contracts(project_path);
    let checked = iter_bindings(&contracts).count();
    if checked == 0 {
        return skip_no_bindings(name);
    }

    let mut missing: Vec<String> = Vec::new();
    let mut with_preconditions = 0usize;
    for contract in &contracts {
        // A YAML precondition matches as a clause id (e.g. "require.compiles") or as
        // the human-readable description.
        let clauses = contract.require.iter();
        let required: std::collections::HashSet<&str> = clauses
            .flat_map(|c| [c.id.as_str(), c.description.as_str()])
            .collect();
        for binding in &contract.implements {
            let yaml =
                std::fs::read_to_string(project_path.join(&binding.file)).unwrap_or_default();
            let inherited =
                yaml_equation_preconditions(&yaml, &binding.equation).unwrap_or_default();
            with_preconditions += usize::from(!inherited.is_empty());
            let (id, key) = (&contract.work_item_id, binding.key());
            let absent = inherited.iter().filter(|p| !required.contains(p.as_str()));
            missing.extend(absent.map(|p| format!("  {id} [{key}] missing inherited: {p}")));
        }
    }

    if with_preconditions == 0 {
        return ComplianceCheck::skip(
            name,
            format!("{checked} binding(s) checked; none declare YAML preconditions to inherit"),
        );
    }
    if missing.is_empty() {
        return ComplianceCheck::pass(
            name,
            format!(
                "{with_preconditions} binding(s) with preconditions — all inherited into `require:`"
            ),
        );
    }
    ComplianceCheck::fail(name, listed(&missing, "inherited precondition(s) missing"))
}

/// CB-1604 (L3): a ticket cannot override an inherited postcondition with a
/// weaker threshold. Reuses the DbC subcontracting validator
/// (`validate_subcontracting`) against each ticket's
/// `inherited_postconditions` → `ensure` relationship.
///
/// # Skip semantics (tiered)
///
/// * no `.pmat-work/*/contract.json` tickets        → Skip
/// * no ticket declares `inherited_postconditions`  → Skip (iteration 1 tickets, no parent)
///
/// # Fail
///
/// * any clause weakened, dropped, or incompatible between the inherited
///   parent and the child's `ensure:` vector
pub(crate) fn check_binding_postcondition_weakening(project_path: &Path) -> ComplianceCheck {
    let name = "CB-1604: Postcondition Weakening";
    let contracts = load_active_contracts(project_path);
    if contracts.is_empty() {
        return ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Skip,
            message: "No `.pmat-work/*/contract.json` tickets present".into(),
            severity: Severity::Info,
        };
    }

    let mut checked = 0usize;
    let mut violations: Vec<String> = Vec::new();

    for c in &contracts {
        if c.inherited_postconditions.is_empty() {
            continue;
        }
        checked += 1;
        if let Err(v) = crate::cli::handlers::work_contract::validate_subcontracting(
            &c.inherited_postconditions,
            &c.ensure,
        ) {
            violations.push(format!("  {} — {}", c.work_item_id, v));
        }
    }

    if checked == 0 {
        return ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Skip,
            message: "No ticket carries inherited postconditions (all iteration 1)".into(),
            severity: Severity::Info,
        };
    }

    if !violations.is_empty() {
        let mut msg = format!(
            "{} ticket(s) weaken inherited postconditions:\n",
            violations.len()
        );
        for line in &violations {
            msg.push_str(line);
            msg.push('\n');
        }
        return ComplianceCheck {
            name: name.into(),
            status: CheckStatus::Fail,
            message: msg,
            severity: Severity::Error,
        };
    }

    ComplianceCheck {
        name: name.into(),
        status: CheckStatus::Pass,
        message: format!("{} ticket(s) preserve inherited postconditions", checked),
        severity: Severity::Info,
    }
}
