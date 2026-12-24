//! Expression modifiers (`analyse/expression/modify`).

use super::Expression;

/// Java `ExpressionModifier`.
pub trait ExpressionModifier {
    fn modify(&mut self, expression: Expression) -> Expression;
}

/// Java `ExpressionModifier.modifyExpression(expression, modifier)`.
pub fn modify_expression(
    mut expression: Expression,
    modifier: &mut dyn ExpressionModifier,
) -> Expression {
    expression.modify(modifier);
    modifier.modify(expression)
}

/// Java `ExpressionModifier.modifyExpression(expression, modifiers...)`.
pub fn modify_expression_all(
    mut expression: Expression,
    modifiers: &mut [&mut dyn ExpressionModifier],
) -> Expression {
    for m in modifiers.iter_mut() {
        expression = modify_expression(expression, *m);
    }
    expression
}

/// Identity modifier.
pub struct Identity;

impl ExpressionModifier for Identity {
    fn modify(&mut self, expression: Expression) -> Expression {
        expression
    }
}

/// Java `NAnd`: converts AND/OR expressions to NAND-only form.
pub struct NAnd;

impl ExpressionModifier for NAnd {
    fn modify(&mut self, expression: Expression) -> Expression {
        match expression {
            Expression::And(_) => {
                let protected = Expression::not_protected(expression);
                Expression::not(protected)
            }
            Expression::Or(es) => {
                let negated: Vec<Expression> = es.into_iter().map(Expression::not).collect();
                let and = Expression::and(negated).unwrap_or(Expression::Constant(true));
                Expression::not_protected(and)
            }
            other => other,
        }
    }
}

/// Java `NOr`: converts OR/AND expressions to NOR-only form.
pub struct NOr;

impl ExpressionModifier for NOr {
    fn modify(&mut self, expression: Expression) -> Expression {
        match expression {
            Expression::Or(_) => {
                let protected = Expression::not_protected(expression);
                Expression::not(protected)
            }
            Expression::And(es) => {
                let negated: Vec<Expression> = es.into_iter().map(Expression::not).collect();
                let or = Expression::or(negated).unwrap_or(Expression::Constant(false));
                Expression::not_protected(or)
            }
            other => other,
        }
    }
}

/// Java `NInputs`: splits n-ary operations into gates with at most `inputs`
/// operands.
pub struct NInputs {
    inputs: usize,
}

impl NInputs {
    pub fn new(inputs: usize) -> Self {
        NInputs { inputs }
    }
}

impl ExpressionModifier for NInputs {
    fn modify(&mut self, expression: Expression) -> Expression {
        let inputs = self.inputs;
        match expression {
            Expression::And(es) if es.len() > inputs => {
                generate(es, inputs, true).unwrap_or(Expression::Constant(true))
            }
            Expression::Or(es) if es.len() > inputs => {
                generate(es, inputs, false).unwrap_or(Expression::Constant(false))
            }
            other => other,
        }
    }
}

fn generate(list: Vec<Expression>, inputs: usize, is_and: bool) -> Option<Expression> {
    let op = |v: Vec<Expression>| -> Option<Expression> {
        if is_and {
            Expression::and_no_merge(v)
        } else {
            Expression::or_no_merge(v)
        }
    };
    if list.len() <= inputs {
        return op(list);
    }
    let mut res_list: Vec<Expression> = Vec::new();
    let mut desired_size = inputs;
    let res = list.len() % inputs;
    if res != 0 {
        desired_size = (res + inputs) / 2;
    }
    let mut i_list: Vec<Expression> = Vec::new();
    for e in list {
        i_list.push(e);
        if i_list.len() == desired_size {
            if let Some(x) = op(std::mem::take(&mut i_list)) {
                res_list.push(x);
            }
            desired_size = inputs;
        }
    }
    if !i_list.is_empty() {
        if let Some(x) = op(i_list) {
            res_list.push(x);
        }
    }
    generate(res_list, inputs, is_and)
}
