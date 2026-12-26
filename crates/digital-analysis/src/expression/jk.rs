//! JK flip-flop equation generation and optimisation.
//!
//! Mirrors `gui/components/table/ExpressionListenerJK.java` and
//! `ExpressionListenerOptimizeJK.java`: every sequential result
//! (`Sn+1`, `A{n+1}`, …) is split into J/K control equations by
//! [`DetermineJKStateMachine`], and when several minimal solutions exist the
//! one with the simplest J/K equations is selected.

use crate::builder::DetermineJKStateMachine;
use crate::error::ExpressionError;
use crate::expression::Expression;

/// Java `ExpressionListenerJK.isSequentialVar`.
///
/// Returns the state variable name (`Sn` for `Sn+1`, `An` for `A{n+1}`) or
/// `None` when `name` is not a sequential next-state result.
pub fn is_sequential_var(name: &str) -> Option<String> {
    crate::builder::sequential_var_name(name)
}

/// The J/K equations derived from one next-state expression.
#[derive(Clone, Debug)]
pub struct JkEquations {
    /// State variable name without the `n`/`^n` suffix (`S`, `Q_1`, …).
    pub state_name: String,
    pub j: Expression,
    pub k: Expression,
    pub simplified_j: Expression,
    pub simplified_k: Expression,
    pub is_dff: bool,
}

fn base_state_name(state_name: &str) -> String {
    if let Some(stem) = state_name.strip_suffix("^n") {
        stem.to_string()
    } else {
        state_name[..state_name.len().saturating_sub(1)].to_string()
    }
}

/// Computes the J/K equations for a sequential result name/expression.
/// Returns `None` when `name` is not a sequential state variable.
pub fn jk_equations(
    name: &str,
    expression: &Expression,
) -> Result<Option<JkEquations>, ExpressionError> {
    let Some(state_name) = is_sequential_var(name) else {
        return Ok(None);
    };
    let jk = DetermineJKStateMachine::new(&state_name, expression)?;
    let j = jk.get_j().clone();
    let k = jk.get_k();
    let simplified_j = jk.get_simplified_j()?;
    let simplified_k = jk.get_simplified_k()?;
    let is_dff = jk.is_dff();
    Ok(Some(JkEquations {
        state_name: base_state_name(&state_name),
        j,
        k,
        simplified_j,
        simplified_k,
        is_dff,
    }))
}

/// Java `ExpressionListenerJK.resultFound` for one result: returns the
/// original result followed by `J_<state>`, an optional simplified J (when it
/// differs), `K_<state>` and an optional simplified K.
pub fn jk_results(
    name: &str,
    expression: &Expression,
) -> Result<Vec<(String, Expression)>, ExpressionError> {
    let mut listener = JkListener::new(CollectListener::new());
    listener.result_found(name, expression.clone())?;
    listener.close()?;
    Ok(listener.into_inner().into_results())
}

/// Java `ExpressionListener`.
pub trait ExpressionListener {
    fn result_found(&mut self, name: &str, expression: Expression) -> Result<(), ExpressionError>;

    fn close(&mut self) -> Result<(), ExpressionError> {
        Ok(())
    }
}

/// Collects every reported result in order.
#[derive(Clone, Debug, Default)]
pub struct CollectListener {
    results: Vec<(String, Expression)>,
}

impl CollectListener {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn results(&self) -> &[(String, Expression)] {
        &self.results
    }

    pub fn into_results(self) -> Vec<(String, Expression)> {
        self.results
    }
}

impl ExpressionListener for CollectListener {
    fn result_found(&mut self, name: &str, expression: Expression) -> Result<(), ExpressionError> {
        self.results.push((name.to_string(), expression));
        Ok(())
    }
}

/// Java `ExpressionListenerJK`: forwards every result to its parent and adds
/// the J/K equations for sequential results.
#[derive(Clone, Debug)]
pub struct JkListener<L: ExpressionListener> {
    parent: L,
}

impl<L: ExpressionListener> JkListener<L> {
    pub fn new(parent: L) -> Self {
        Self { parent }
    }

    pub fn parent(&self) -> &L {
        &self.parent
    }

    pub fn parent_mut(&mut self) -> &mut L {
        &mut self.parent
    }

    pub fn into_inner(self) -> L {
        self.parent
    }
}

impl<L: ExpressionListener> ExpressionListener for JkListener<L> {
    fn result_found(&mut self, name: &str, expression: Expression) -> Result<(), ExpressionError> {
        self.parent.result_found(name, expression.clone())?;
        let Some(state_name) = is_sequential_var(name) else {
            return Ok(());
        };
        let jk = DetermineJKStateMachine::new(&state_name, &expression)?;
        let base = base_state_name(&state_name);

        let j = jk.get_j().clone();
        self.parent.result_found(&format!("J_{base}"), j.clone())?;
        let simplified_j = jk.get_simplified_j()?;
        if simplified_j.to_string() != j.to_string() {
            self.parent.result_found("", simplified_j)?;
        }

        let k = jk.get_k();
        self.parent.result_found(&format!("K_{base}"), k.clone())?;
        let simplified_k = jk.get_simplified_k()?;
        if simplified_k.to_string() != k.to_string() {
            self.parent.result_found("", simplified_k)?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), ExpressionError> {
        self.parent.close()
    }
}

/// Java `ExpressionListenerOptimizeJK`: when several solutions for the same
/// sequential result are reported consecutively, keeps the one whose J/K
/// equations have the lowest complexity.
#[derive(Clone, Debug)]
pub struct OptimizeJkListener<L: ExpressionListener> {
    parent: L,
    last_name: Option<String>,
    last_expression: Option<Expression>,
    last_complexity: usize,
}

impl<L: ExpressionListener> OptimizeJkListener<L> {
    pub fn new(parent: L) -> Self {
        Self {
            parent,
            last_name: None,
            last_expression: None,
            last_complexity: 0,
        }
    }

    pub fn parent(&self) -> &L {
        &self.parent
    }

    pub fn parent_mut(&mut self) -> &mut L {
        &mut self.parent
    }

    pub fn into_inner(self) -> L {
        self.parent
    }

    fn handle_pending(&mut self) -> Result<(), ExpressionError> {
        if let Some(name) = self.last_name.take()
            && let Some(expression) = self.last_expression.take()
        {
            self.parent.result_found(&name, expression)?;
        }
        Ok(())
    }
}

impl<L: ExpressionListener> ExpressionListener for OptimizeJkListener<L> {
    fn result_found(&mut self, name: &str, expression: Expression) -> Result<(), ExpressionError> {
        if let Some(var_name) = is_sequential_var(name) {
            let complexity =
                DetermineJKStateMachine::new(&var_name, &expression)?.get_complexity()?;
            if self.last_name.as_deref() == Some(name) {
                if complexity < self.last_complexity {
                    self.last_name = Some(name.to_string());
                    self.last_expression = Some(expression);
                    self.last_complexity = complexity;
                }
            } else {
                self.handle_pending()?;
                self.last_name = Some(name.to_string());
                self.last_expression = Some(expression);
                self.last_complexity = complexity;
            }
        } else {
            self.handle_pending()?;
            self.parent.result_found(name, expression)?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), ExpressionError> {
        self.handle_pending()?;
        self.parent.close()
    }
}

/// Runs the `ExpressionListenerOptimizeJK` selection over a list of results.
pub fn optimize_jk_results(
    results: Vec<(String, Expression)>,
) -> Result<Vec<(String, Expression)>, ExpressionError> {
    let mut listener = OptimizeJkListener::new(CollectListener::new());
    for (name, expression) in results {
        listener.result_found(&name, expression)?;
    }
    listener.close()?;
    Ok(listener.into_inner().into_results())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::parser::Parser;

    fn parse(text: &str) -> Expression {
        Parser::new(text).parse().unwrap().remove(0)
    }

    #[test]
    fn sequential_var_detection_matches_java() {
        assert_eq!(is_sequential_var("A"), None);
        assert_eq!(is_sequential_var("An"), None);
        assert_eq!(is_sequential_var("An+1"), Some("An".to_string()));
        assert_eq!(is_sequential_var("A{n+1}"), Some("An".to_string()));
        assert_eq!(is_sequential_var("Q_1{n+1}"), Some("Q_1n".to_string()));
        assert_eq!(is_sequential_var("Q_1^n+1"), Some("Q_1^n".to_string()));
    }

    #[test]
    fn jk_listener_matches_java_simple_case() {
        let e1 = parse("(Sn*A)+(!Sn*B)");
        let mut listener = JkListener::new(CollectListener::new());
        listener.result_found("Sn+1", e1.clone()).unwrap();
        listener.close().unwrap();
        let results = listener.into_inner().into_results();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].0, "Sn+1");
        assert_eq!(results[0].1, e1);
        assert_eq!(results[1].0, "J_S");
        assert_eq!(results[1].1.to_string(), "B");
        assert_eq!(results[2].0, "K_S");
        assert_eq!(results[2].1.to_string(), "not(A)");
    }

    #[test]
    fn jk_results_handles_braced_state_names() {
        let expr = parse("(Q_1n*A)+(!Q_1n*B)");
        let results = jk_results("Q_1{n+1}", &expr).unwrap();
        assert_eq!(results[0].0, "Q_1{n+1}");
        assert_eq!(results[1].0, "J_Q_1");
        assert_eq!(results[1].1.to_string(), "B");
        assert_eq!(results[2].0, "K_Q_1");
        assert_eq!(results[2].1.to_string(), "not(A)");
    }

    #[test]
    fn jk_equations_for_toggle_and_d_flipflop() {
        let toggle = Expression::not(Expression::variable("Q_0n"));
        let eq = jk_equations("Q_0{n+1}", &toggle).unwrap().unwrap();
        assert_eq!(eq.state_name, "Q_0");
        assert_eq!(eq.j.to_string(), "true");
        assert_eq!(eq.k.to_string(), "true");
        assert_eq!(eq.simplified_j.to_string(), "true");
        assert_eq!(eq.simplified_k.to_string(), "true");
        assert!(!eq.is_dff);

        let d = Expression::variable("D");
        let eq = jk_equations("Q{n+1}", &d).unwrap().unwrap();
        assert_eq!(eq.state_name, "Q");
        assert_eq!(eq.j.to_string(), "D");
        assert_eq!(eq.k.to_string(), "not(D)");
        assert!(eq.is_dff);

        assert!(jk_equations("Y", &d).unwrap().is_none());
        // Java quirk: `Q+1` is not recognised by `isSequentialVar`.
        assert!(jk_equations("Q+1", &d).unwrap().is_none());
    }

    #[test]
    fn jk_rejects_terms_with_var_and_not_var() {
        let expr = parse("(Qn*!Qn)+A");
        let err = jk_results("Qn+1", &expr).unwrap_err();
        assert_eq!(err.message, "Contains [var] and [not var]");
    }

    #[test]
    fn optimize_jk_listener_picks_simplest_solution() {
        let e1 = parse("(Sn*A)+(!Sn*B)");
        let e2 = parse("(Sn*A)+(!C*B)");

        let mut listener = OptimizeJkListener::new(CollectListener::new());
        listener.result_found("Sn+1", e1.clone()).unwrap();
        listener.result_found("Sn+1", e2.clone()).unwrap();
        listener.close().unwrap();
        let results = listener.into_inner().into_results();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "Sn+1");
        assert_eq!(results[0].1, e1);

        let mut listener = OptimizeJkListener::new(CollectListener::new());
        listener.result_found("Sn+1", e2).unwrap();
        listener.result_found("Sn+1", e1.clone()).unwrap();
        listener.close().unwrap();
        let results = listener.into_inner().into_results();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].1, e1);
    }

    #[test]
    fn optimize_jk_results_passes_through_combinatorial_results() {
        let y = parse("A&B");
        let e1 = parse("(Sn*A)+(!Sn*B)");
        let e2 = parse("(Sn*A)+(!C*B)");
        let results = optimize_jk_results(vec![
            ("Y".to_string(), y.clone()),
            ("Sn+1".to_string(), e1.clone()),
            ("Sn+1".to_string(), e2),
        ])
        .unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, "Y");
        assert_eq!(results[0].1, y);
        assert_eq!(results[1].0, "Sn+1");
        assert_eq!(results[1].1, e1);
    }
}
