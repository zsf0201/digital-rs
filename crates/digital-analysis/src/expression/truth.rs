//! Builds truth tables from parsed boolean expressions.
//!
//! Mirrors the expression-dialog workflow of the original: `let` definitions
//! are resolved into later expressions, the free variables are collected in
//! sorted order and every expression becomes one result column.

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use super::parser::{ParseErrorAt, parse_expression_positioned};
use super::{ContextFiller, Expression, ExpressionError, VariableVisitor};
use crate::truth_table::{BoolTable, TruthTable};

/// Maximum number of variables accepted when building a truth table from
/// expressions (2^12 = 4096 rows).
pub const MAX_TRUTH_TABLE_VARS: usize = 12;

/// Errors raised while turning expressions into a truth table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableFromExpressionError {
    NoExpressions,
    TooManyVariables { count: usize, max: usize },
    Evaluation(ExpressionError),
}

impl fmt::Display for TableFromExpressionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TableFromExpressionError::NoExpressions => f.write_str("no expressions given"),
            TableFromExpressionError::TooManyVariables { count, max } => {
                write!(f, "too many variables ({count}); at most {max} are allowed")
            }
            TableFromExpressionError::Evaluation(err) => f.write_str(&err.message),
        }
    }
}

impl std::error::Error for TableFromExpressionError {}

impl From<ExpressionError> for TableFromExpressionError {
    fn from(err: ExpressionError) -> Self {
        TableFromExpressionError::Evaluation(err)
    }
}

/// Error returned by [`truth_table_from_text`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpressionTextError {
    Parse(ParseErrorAt),
    Table(TableFromExpressionError),
}

impl fmt::Display for ExpressionTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExpressionTextError::Parse(err) => write!(f, "{err}"),
            ExpressionTextError::Table(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for ExpressionTextError {}

/// Resolves `let` definitions (`Expression::Named`) so later expressions can
/// reference earlier names. Named wrappers are kept for the defined outputs.
pub fn resolve_named(expressions: &[Expression]) -> Vec<Expression> {
    let mut definitions: HashMap<String, Expression> = HashMap::new();
    let mut out = Vec::with_capacity(expressions.len());
    for expression in expressions {
        match expression {
            Expression::Named { name, expr } => {
                let resolved = resolve_expr(expr, &definitions);
                definitions.insert(name.clone(), resolved.clone());
                out.push(Expression::named(name.clone(), resolved));
            }
            other => out.push(resolve_expr(other, &definitions)),
        }
    }
    out
}

fn resolve_expr(expression: &Expression, definitions: &HashMap<String, Expression>) -> Expression {
    match expression {
        Expression::Variable(name) => definitions
            .get(name)
            .cloned()
            .unwrap_or_else(|| Expression::Variable(name.clone())),
        Expression::Constant(value) => Expression::Constant(*value),
        Expression::Not { expr, protect } => Expression::Not {
            expr: Box::new(resolve_expr(expr, definitions)),
            protect: *protect,
        },
        Expression::And(es) => {
            Expression::And(es.iter().map(|e| resolve_expr(e, definitions)).collect())
        }
        Expression::Or(es) => {
            Expression::Or(es.iter().map(|e| resolve_expr(e, definitions)).collect())
        }
        Expression::XOr(es) => {
            Expression::XOr(es.iter().map(|e| resolve_expr(e, definitions)).collect())
        }
        Expression::Named { name, expr } => Expression::Named {
            name: name.clone(),
            expr: Box::new(resolve_expr(expr, definitions)),
        },
    }
}

/// Collects the free variables of all expressions in sorted order.
pub fn collect_variables(expressions: &[Expression]) -> Vec<String> {
    let mut visitor = VariableVisitor::new();
    for expression in expressions {
        expression.traverse(&mut visitor);
    }
    visitor.into_variables().into_iter().collect()
}

/// Builds a truth table from parsed expressions.
///
/// Named expressions become named result columns. Unnamed expressions become
/// `Y`, `Y1`, `Y2`, ... (skipping names already used by named expressions).
pub fn expressions_to_truth_table(
    expressions: &[Expression],
) -> Result<TruthTable, TableFromExpressionError> {
    if expressions.is_empty() {
        return Err(TableFromExpressionError::NoExpressions);
    }
    let resolved = resolve_named(expressions);
    let vars = collect_variables(&resolved);
    if vars.len() > MAX_TRUTH_TABLE_VARS {
        return Err(TableFromExpressionError::TooManyVariables {
            count: vars.len(),
            max: MAX_TRUTH_TABLE_VARS,
        });
    }
    let mut table = TruthTable::with_vars(vars.clone());
    let mut used: BTreeSet<String> = resolved
        .iter()
        .filter_map(|e| e.name().map(str::to_string))
        .collect();
    let mut unnamed_counter = 0usize;
    let mut filler = ContextFiller::from_vars(vars);
    for expression in &resolved {
        let (name, inner) = match expression {
            Expression::Named { name, expr } => (name.clone(), expr.as_ref()),
            other => {
                let name = loop {
                    let candidate = if unnamed_counter == 0 {
                        "Y".to_string()
                    } else {
                        format!("Y{unnamed_counter}")
                    };
                    unnamed_counter += 1;
                    if !used.contains(&candidate) {
                        break candidate;
                    }
                };
                (name, other)
            }
        };
        used.insert(name.clone());
        let mut values = Vec::with_capacity(filler.row_count());
        for row in 0..filler.row_count() {
            filler.set_context_to(row);
            values.push(if inner.calculate(&filler)? { 1u8 } else { 0u8 });
        }
        table.add_result_with_values(name, BoolTable::ByteArray(values));
    }
    Ok(table)
}

/// Parses `text` and builds the corresponding truth table.
pub fn truth_table_from_text(text: &str) -> Result<TruthTable, ExpressionTextError> {
    let expressions = parse_expression_positioned(text).map_err(ExpressionTextError::Parse)?;
    expressions_to_truth_table(&expressions).map_err(ExpressionTextError::Table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::parser::Parser;

    fn parse(text: &str) -> Vec<Expression> {
        Parser::new(text).parse().unwrap()
    }

    #[test]
    fn builds_table_for_single_expression() {
        let table = truth_table_from_text("A & B").unwrap();
        assert_eq!(table.vars(), &["A".to_string(), "B".to_string()]);
        assert_eq!(table.get_result_names(), vec!["Y".to_string()]);
        assert_eq!(table.rows(), 4);
        assert_eq!(table.get_result(0).to_byte_array(), vec![0, 0, 0, 1]);
    }

    #[test]
    fn resolves_let_definitions_and_multiple_outputs() {
        let table = truth_table_from_text("let u = A | B, let v = u & C").unwrap();
        assert_eq!(
            table.vars(),
            &["A".to_string(), "B".to_string(), "C".to_string()]
        );
        assert_eq!(
            table.get_result_names(),
            vec!["u".to_string(), "v".to_string()]
        );
        // v = (A | B) & C
        assert_eq!(
            table.get_result(1).to_byte_array(),
            vec![0, 0, 0, 1, 0, 1, 0, 1]
        );
    }

    #[test]
    fn trailing_reference_expression_becomes_unnamed_output() {
        let table = truth_table_from_text("let u = A | B, let v = u & C, v").unwrap();
        assert_eq!(
            table.get_result_names(),
            vec!["u".to_string(), "v".to_string(), "Y".to_string()]
        );
        assert_eq!(
            table.get_result(2).to_byte_array(),
            table.get_result(1).to_byte_array()
        );
    }

    #[test]
    fn unnamed_outputs_avoid_named_collisions() {
        let table = truth_table_from_text("let Y = A, B, C").unwrap();
        assert_eq!(
            table.get_result_names(),
            vec!["Y".to_string(), "Y1".to_string(), "Y2".to_string()]
        );
    }

    #[test]
    fn constants_and_no_variables() {
        let table = truth_table_from_text("1").unwrap();
        assert!(table.vars().is_empty());
        assert_eq!(table.rows(), 1);
        assert_eq!(table.get_result(0).to_byte_array(), vec![1]);
    }

    #[test]
    fn too_many_variables_is_reported() {
        let names: Vec<String> = (0..13).map(|i| format!("V{i}")).collect();
        let text = names.join(" & ");
        let err = truth_table_from_text(&text).unwrap_err();
        assert_eq!(
            err,
            ExpressionTextError::Table(TableFromExpressionError::TooManyVariables {
                count: 13,
                max: MAX_TRUTH_TABLE_VARS
            })
        );
    }

    #[test]
    fn resolve_named_keeps_unresolved_forward_references() {
        let exprs = parse("let u = v, let v = A");
        let resolved = resolve_named(&exprs);
        assert_eq!(resolved[0].to_string(), "u=v");
        assert_eq!(resolved[1].to_string(), "v=A");
    }
}
