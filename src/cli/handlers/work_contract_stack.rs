// Stack Manifests: third-party tool stacks for Design by Contract
// Spec: docs/specifications/dbc.md §2.5

/// Parsed stack manifest from .dbc-stack.toml
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackManifest {
    /// Stack metadata
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    /// Optional base profile to extend
    pub extends: Option<String>,

    /// Claim definitions
    pub require_claims: Vec<StackClaim>,
    pub invariant_claims: Vec<StackClaim>,
    pub ensure_claims: Vec<StackClaim>,

    /// Rescue strategies
    pub rescue_blocks: Vec<StackRescue>,

    /// Default thresholds
    pub thresholds: HashMap<String, f64>,
}

/// A single claim from a stack manifest
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackClaim {
    pub id: String,
    pub description: String,
    pub check: String,
    pub timeout: Option<u64>,
    pub threshold: Option<StackThreshold>,
    pub metric_pattern: Option<String>,
    pub metric_on_no_match: Option<String>,
}

/// Threshold from TOML inline table
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackThreshold {
    pub metric: String,
    pub op: String,
    pub value: f64,
}

/// Rescue block from stack manifest
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StackRescue {
    pub for_clause: String,
    pub strategy: String,
    pub command: Option<String>,
    pub guidance: Option<String>,
    pub description: Option<String>,
}





impl StackManifest {
    /// Parse a .dbc-stack.toml file
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn parse(content: &str) -> Result<Self> {
        let table: toml::Table = content.parse().context("Failed to parse .dbc-stack.toml")?;

        let stack = table
            .get("stack")
            .and_then(|v| v.as_table())
            .context("Missing [stack] section")?;

        let name = stack
            .get("name")
            .and_then(|v| v.as_str())
            .context("Missing stack.name")?
            .to_string();
        let version = stack
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("0.1.0")
            .to_string();
        let description = stack.get("description").and_then(|v| v.as_str()).map(String::from);
        let extends = stack.get("extends").and_then(|v| v.as_str()).map(String::from);

        let require_claims = Self::parse_claims(&table, "require")?;
        let invariant_claims = Self::parse_claims(&table, "invariant")?;
        let ensure_claims = Self::parse_claims(&table, "ensure")?;
        let rescue_blocks = Self::parse_rescues(&table)?;

        let thresholds = table
            .get("thresholds")
            .and_then(|v| v.as_table())
            .map(|t| {
                t.iter()
                    .filter_map(|(k, v)| v.as_float().map(|f| (k.clone(), f)))
                    .collect()
            })
            .unwrap_or_default();

        Ok(Self {
            name,
            version,
            description,
            extends,
            require_claims,
            invariant_claims,
            ensure_claims,
            rescue_blocks,
            thresholds,
        })
    }

    fn parse_claims(table: &toml::Table, kind: &str) -> Result<Vec<StackClaim>> {
        let arr = match table.get(kind) {
            Some(toml::Value::Array(a)) => a,
            _ => return Ok(vec![]),
        };

        arr.iter()
            .map(|entry| {
                let t = entry.as_table().context("Claim must be a table")?;
                let id = t.get("id").and_then(|v| v.as_str()).context("Missing claim id")?.to_string();
                let description = t.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let check = t.get("check").and_then(|v| v.as_str()).context("Missing claim check command")?.to_string();
                let timeout = t.get("timeout").and_then(|v| v.as_integer()).map(|v| v as u64);
                let metric_pattern = t.get("metric_pattern").and_then(|v| v.as_str()).map(String::from);
                let metric_on_no_match = t.get("metric_on_no_match").and_then(|v| v.as_str()).map(String::from);

                let threshold = t.get("threshold").and_then(|v| v.as_table()).map(|th| {
                    StackThreshold {
                        metric: th.get("metric").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        op: th.get("op").and_then(|v| v.as_str()).unwrap_or("Gte").to_string(),
                        value: th.get("value").and_then(|v| v.as_float()).unwrap_or(0.0),
                    }
                });

                Ok(StackClaim { id, description, check, timeout, threshold, metric_pattern, metric_on_no_match })
            })
            .collect()
    }

    fn parse_rescues(table: &toml::Table) -> Result<Vec<StackRescue>> {
        let arr = match table.get("rescue") {
            Some(toml::Value::Array(a)) => a,
            _ => return Ok(vec![]),
        };

        arr.iter()
            .map(|entry| {
                let t = entry.as_table().context("Rescue must be a table")?;
                Ok(StackRescue {
                    for_clause: t.get("for_clause").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    strategy: t.get("strategy").and_then(|v| v.as_str()).unwrap_or("manual").to_string(),
                    command: t.get("command").and_then(|v| v.as_str()).map(String::from),
                    guidance: t.get("guidance").and_then(|v| v.as_str()).map(String::from),
                    description: t.get("description").and_then(|v| v.as_str()).map(String::from),
                })
            })
            .collect()
    }


    /// Convert stack claims to ContractClause instances
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn to_contract_clauses(&self) -> Vec<ContractClause> {
        let mut clauses = Vec::new();
        let stack_name = self.name.clone();

        for claim in &self.require_claims {
            clauses.push(stack_claim_to_clause(claim, ClauseKind::Require, &stack_name));
        }
        for claim in &self.invariant_claims {
            clauses.push(stack_claim_to_clause(claim, ClauseKind::Invariant, &stack_name));
        }
        for claim in &self.ensure_claims {
            clauses.push(stack_claim_to_clause(claim, ClauseKind::Ensure, &stack_name));
        }

        clauses
    }

    /// Resolve the `extends` field into base profile claims.
    ///
    /// If `extends` is "rust", "universal", or "pmat", the base profile's
    /// claims are prepended before the stack's own claims. Stack claims
    /// with the same ID as a base claim override the base.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn resolve_base_claims(&self, config: &DbcConfig) -> Vec<ContractClause> {
        let base_claims = match self.extends.as_deref() {
            Some("universal") => claims_for_profile(&ContractProfile::Universal, config),
            Some("rust") => claims_for_profile(&ContractProfile::Rust, config),
            Some("pmat") => claims_for_profile(&ContractProfile::Pmat, config),
            _ => Vec::new(),
        };

        let stack_claims = self.to_contract_clauses();

        // Stack claims override base claims with the same ID
        let stack_ids: std::collections::HashSet<&str> =
            stack_claims.iter().map(|c| c.id.as_str()).collect();
        let mut merged: Vec<ContractClause> = base_claims
            .into_iter()
            .filter(|c| !stack_ids.contains(c.id.as_str()))
            .collect();
        merged.extend(stack_claims);
        merged
    }


}

fn stack_claim_to_clause(claim: &StackClaim, kind: ClauseKind, stack_name: &str) -> ContractClause {
    let threshold = claim.threshold.as_ref().map(|t| {
        let op = match t.op.as_str() {
            "Gte" | ">=" => ThresholdOp::Gte,
            "Lte" | "<=" => ThresholdOp::Lte,
            "Gt" | ">" => ThresholdOp::Gt,
            "Lt" | "<" => ThresholdOp::Lt,
            "Eq" | "==" => ThresholdOp::Eq,
            _ => ThresholdOp::Gte,
        };
        ClauseThreshold::Numeric {
            metric: t.metric.clone(),
            op,
            value: t.value,
        }
    });

    ContractClause {
        id: claim.id.clone(),
        kind,
        description: claim.description.clone(),
        falsification_method: FalsificationMethod::MetaFalsification, // Stack claims use shell checks
        threshold,
        blocking: true,
        source: ClauseSource::Stack {
            manifest_name: stack_name.to_string(),
        },
    }
}





