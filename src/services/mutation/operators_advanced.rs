/// Statement Deletion Operator (SDL)
/// Advanced operator for Phase 5 - removes statements to test necessity
/// Can delete: assignments, method calls, function calls
pub struct StatementDeletionOperator;

impl MutationOperator for StatementDeletionOperator {
    fn name(&self) -> &str {
        "SDL"
    }

    fn operator_type(&self) -> MutationOperatorType {
        MutationOperatorType::StatementDeletion
    }

    fn can_mutate(&self, expr: &Expr) -> bool {
        // Can delete assignments, method calls, and function calls
        matches!(
            expr,
            Expr::Assign(_) | Expr::Call(_) | Expr::MethodCall(_) | Expr::Macro(_)
        )
    }

    fn mutate(&self, expr: &Expr, _location: SourceLocation) -> Result<Vec<Expr>> {
        // For statement deletion, we return a unit expression ()
        // This represents removing the statement
        match expr {
            Expr::Assign(_) | Expr::Call(_) | Expr::MethodCall(_) | Expr::Macro(_) => {
                Ok(vec![syn::parse_quote!(())])
            }
            _ => Ok(vec![]),
        }
    }

    fn kill_probability(&self) -> f64 {
        0.75 // Statement deletions often caught by tests
    }
}

/// Constant Replacement (CRR)
/// Advanced operator for Phase 5 - replaces constants with common alternatives
/// Handles: integers, booleans, strings, floats
pub struct ConstantReplacementOperator;

impl MutationOperator for ConstantReplacementOperator {
    fn name(&self) -> &str {
        "CRR"
    }

    fn operator_type(&self) -> MutationOperatorType {
        MutationOperatorType::ConstantReplacement
    }

    fn can_mutate(&self, expr: &Expr) -> bool {
        matches!(
            expr,
            Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Int(_) | syn::Lit::Bool(_) | syn::Lit::Str(_) | syn::Lit::Float(_),
                ..
            })
        )
    }

    fn mutate(&self, expr: &Expr, _location: SourceLocation) -> Result<Vec<Expr>> {
        if let Expr::Lit(lit_expr) = expr {
            return mutate_constant_lit(&lit_expr.lit);
        }
        Ok(vec![])
    }

    fn kill_probability(&self) -> f64 {
        0.82 // Constants are often in critical logic
    }
}

fn mutate_constant_lit(lit: &syn::Lit) -> Result<Vec<Expr>> {
    match lit {
        syn::Lit::Int(lit_int) => mutate_integer_constant(lit_int),
        syn::Lit::Bool(lit_bool) => {
            let replacement = !lit_bool.value;
            Ok(vec![syn::parse_quote!(#replacement)])
        }
        syn::Lit::Str(lit_str) => mutate_string_constant(lit_str),
        syn::Lit::Float(lit_float) => mutate_float_constant(lit_float),
        _ => Ok(vec![]),
    }
}

fn mutate_integer_constant(lit_int: &syn::LitInt) -> Result<Vec<Expr>> {
    if let Ok(value) = lit_int.base10_parse::<i64>() {
        let mutants = match value {
            0 => vec![syn::parse_quote!(1), syn::parse_quote!(-1)],
            1 => vec![syn::parse_quote!(0), syn::parse_quote!(2)],
            -1 => vec![syn::parse_quote!(0), syn::parse_quote!(1)],
            n => {
                let plus = n + 1;
                let minus = n - 1;
                vec![
                    syn::parse_quote!(0),
                    syn::parse_quote!(1),
                    syn::parse_quote!(#plus),
                    syn::parse_quote!(#minus),
                ]
            }
        };
        return Ok(mutants);
    }
    Ok(vec![])
}

fn mutate_string_constant(lit_str: &syn::LitStr) -> Result<Vec<Expr>> {
    let value = lit_str.value();
    let mutants = if value.is_empty() {
        vec![syn::parse_quote!("null"), syn::parse_quote!("undefined")]
    } else {
        vec![syn::parse_quote!(""), syn::parse_quote!("null")]
    };
    Ok(mutants)
}

fn mutate_float_constant(lit_float: &syn::LitFloat) -> Result<Vec<Expr>> {
    if let Ok(value) = lit_float.base10_parse::<f64>() {
        let plus = value + 1.0;
        let minus = value - 1.0;
        let mutants = vec![
            syn::parse_quote!(0.0),
            syn::parse_quote!(1.0),
            syn::parse_quote!(#plus),
            syn::parse_quote!(#minus),
        ];
        return Ok(mutants);
    }
    Ok(vec![])
}
