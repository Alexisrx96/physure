use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use physure_core::error::{PhysureError, PhysureResult};
use physure_core::quantity::Quantity;
use physure_core::units::parser::Parser as UnitParser;
use physure_core::units::RationalUnit;
use crate::ast::{BinaryOp, Expr, Statement};
use crate::debug::StackFrame;
use crate::symbolic::Node;
use crate::value::PhsValue;
use super::{PhsInterpreter, coerce_equation_string};
use super::helpers::{condition_of, make_range, strip_unit_comment};

struct CallStackGuard {
    call_stack: Arc<Mutex<Vec<StackFrame>>>,
}

impl Drop for CallStackGuard {
    fn drop(&mut self) {
        self.call_stack.lock().unwrap_or_else(|e| e.into_inner()).pop();
    }
}


fn eval_template_string(text: &str, interp: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> String {
    interpolate(text.trim_matches('`').trim(), interp, env)
}

/// Substitutes every `{expr}` in `text` with the value of `expr` in `env`, leaving the
/// braces untouched when the expression does not evaluate. Unlike `eval_template_string`
/// this keeps the surrounding whitespace, which a quoted string literal is entitled to.
fn interpolate(text: &str, interp: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> String {
    let mut result = String::new();
    let mut rest = text;

    while let Some(start) = rest.find('{') {
        result.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let Some(end) = rest.find('}') else {
            result.push('{');
            break;
        };
        let expr_str = rest[..end].trim();
        rest = &rest[end + 1..];
        match evaluate_span(expr_str, interp, env) {
            Some(text) => result.push_str(&text),
            None => {
                result.push('{');
                result.push_str(expr_str);
                result.push('}');
            }
        }
    }
    result.push_str(rest);
    result
}

/// The text of one `{expr}` span's value, or `None` when it does not parse or evaluate.
fn evaluate_span(expr_str: &str, interp: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> Option<String> {
    let prog = crate::parse_phs(expr_str).ok()?;
    let stmt = prog.statements.first()?;
    interp.eval_statement_in(stmt, &mut env.clone()).ok().map(|val| val.to_string())
}

fn unit_symbol_as_quantity(name: &str) -> Option<Quantity> {
    if !crate::parser::is_known_unit_symbol(name) {
        return None;
    }
    let unit = UnitParser::parse_expression(name).ok()?;
    Some(Quantity::new_scalar(1.0, 0.0, unit, None, None))
}

/// The edit distance of `a` and `b` counting a swap of two neighbours as one edit (optimal string alignment).
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// The name bound in `env` that `name` is most likely a typo of: at most two edits away, both at least three
/// characters long (`speeed` for `speed`; `x` for `y` would be a guess). Ties go to the first in order of the text.
fn closest_binding<'a>(name: &str, env: &'a HashMap<String, PhsValue>) -> Option<&'a str> {
    if name.chars().count() < 3 {
        return None;
    }
    env.keys()
        .filter(|bound| bound.chars().count() >= 3 && !bound.starts_with("__"))
        .map(|bound| (edit_distance(name, bound), bound.as_str()))
        .filter(|(distance, _)| *distance <= 2)
        .min()
        .map(|(_, bound)| bound)
}

/// The unit `name` is most likely a typo of: the catalog's closest symbol, when it differs from `name` by its case
/// only (`Km`, `KPa`; not a one-letter `a`) or, for a name of four characters or more, by one edit (`metre`,
/// `fooz`). A shorter name or a farther symbol is more often a variable than a unit, and the catalog has a symbol
/// near almost every short word (`x` is one edit from `A`, `count` two from `pound`).
fn closest_unit(name: &str) -> Option<String> {
    let Err(PhysureError::UnknownUnit { suggestion: Some(unit), .. }) = UnitParser::parse_expression(name) else {
        return None;
    };
    let length = name.chars().count();
    let close = (length >= 2 && unit.to_lowercase() == name.to_lowercase()) || (length >= 4 && edit_distance(name, &unit) <= 1);
    close.then_some(unit)
}

/// Whether `function` takes its variables as text: a function of `calc` or `plot` (`deriv("x^2", "x")`).
fn takes_variables_as_text(function: &str) -> bool {
    ["calc", "plot"].iter().any(|domain| crate::builtins::domain_members(domain).is_some_and(|members| members.contains(&function)))
}

impl PhsInterpreter {
    /// `error` of the argument `arg` of a call of `function`, said in the words that help when it is a name with no
    /// value written where the function takes a variable as text (`deriv("x^2", x)`, `grad(f, [x, y])`): write
    /// `"x"`. These used to work only because a name with no value was its own text (audit T5).
    fn symbolic_variable_error(&self, function: &str, arg: &Expr, error: PhysureError) -> PhysureError {
        if !takes_variables_as_text(function) {
            return error;
        }
        let names: Vec<&str> = match arg {
            Expr::Identifier(var) => vec![var.as_str()],
            Expr::FunctionCall { name, args, .. } if name == "vector" => {
                args.iter().filter_map(|a| if let Expr::Identifier(var) = a { Some(var.as_str()) } else { None }).collect()
            }
            _ => Vec::new(),
        };
        match names.into_iter().find(|var| is_unbound(&error, var) && !self.is_function_of_phs(var)) {
            Some(var) => PhysureError::Generic(format!("`{var}` has no value: the variable of `{function}` is text, write \"{var}\"")),
            None => error,
        }
    }

    /// Whether `name` is a function of PHS this program can call: a core function, or one of a module it imported.
    fn is_function_of_phs(&self, name: &str) -> bool {
        crate::reserved::CORE_FUNCTIONS.contains(&name) || self.module_domain(name).is_some()
    }

    /// The error of a name that is no binding, constant or unit: `` `foo` has no value ``, with what the name most
    /// likely meant when something does: a function of PHS written as a value, a variable of the program, a unit.
    pub(crate) fn unbound_name(&self, name: &str, env: &HashMap<String, PhsValue>) -> PhysureError {
        let hint = if self.is_function_of_phs(name) {
            format!(": `{name}` is a function of PHS, not a value; pass a user function (`fn f(x) = {name}(x)`) or write the call")
        } else if let Some(bound) = closest_binding(name, env) {
            format!(": did you mean `{bound}`?")
        } else if let Some(unit) = closest_unit(name) {
            format!(" — did you mean the unit '{unit}'?")
        } else {
            String::new()
        };
        PhysureError::Generic(format!("`{name}` has no value{hint}"))
    }
}

/// Whether `error` is the [`PhsInterpreter::unbound_name`] error of `name`.
fn is_unbound(error: &PhysureError, name: &str) -> bool {
    error.to_string().starts_with(&format!("`{name}` has no value"))
}

/// A quantity literal, with the unit and uncertainty it was written with.
fn eval_quantity_literal(node: &crate::ast::QuantityNode) -> PhysureResult<PhsValue> {
    if let Some(reason) = node.asymmetric_refusal() {
        return Err(PhysureError::Generic(reason));
    }
    let clean_unit_str = node.unit.as_deref().map_or("", strip_unit_comment);
    let unit = if clean_unit_str.is_empty() {
        RationalUnit::dimensionless()
    } else {
        UnitParser::parse_expression(clean_unit_str)?
    };
    // In `t +/- k sigma` the number after `+/-` is k, not an uncertainty of the target: the target is exact.
    let sigma = if node.is_sigma { 0.0 } else { node.uncertainty.unwrap_or(0.0) };
    let q = Quantity::new_scalar(node.magnitude, sigma, unit, None, None);
    let q = match node.dof {
        Some(nu) => q.with_dof(nu)?,
        None => q,
    };
    if node.is_sigma {
        Ok(PhsValue::SigmaBound(q, node.uncertainty.unwrap_or(1.0)))
    } else {
        Ok(PhsValue::Quantity(q))
    }
}

/// Which side of an equation a call with named arguments evaluates: the one the arguments leave fully bound.
/// Algebra (e.g. multiplying both sides) can move the unknown to either side of the equation, so try whichever
/// side is fully bound by the supplied kwargs rather than assuming it's the RHS.
fn solved_side<'a>(name: &str, lhs: &'a Node, rhs: &'a Node, local_env: &HashMap<String, PhsValue>) -> PhysureResult<&'a Node> {
    // a global identifier (`pi`, a constant of the catalog) has its value: it is not an argument the call is missing
    let mut free = std::collections::HashSet::new();
    lhs.free_symbols(&mut free);
    rhs.free_symbols(&mut free);
    let mut globals = std::collections::HashSet::new();
    for symbol in free.iter().filter(|s| !local_env.contains_key(*s)) {
        if crate::globals::is_global(symbol)? {
            globals.insert(symbol.clone());
        }
    }
    let unbound = |s: &&String| !local_env.contains_key(*s) && !globals.contains(*s);
    let mut rhs_free = std::collections::HashSet::new();
    rhs.free_symbols(&mut rhs_free);
    let rhs_missing: Vec<&String> = rhs_free.iter().filter(unbound).collect();
    if rhs_missing.is_empty() {
        return Ok(rhs);
    }
    let mut lhs_free = std::collections::HashSet::new();
    lhs.free_symbols(&mut lhs_free);
    let lhs_missing: Vec<&String> = lhs_free.iter().filter(unbound).collect();
    if lhs_missing.is_empty() {
        return Ok(lhs);
    }
    // Neither side is fully bound by name alone, which is what a unit in
    // the equation text looks like: `"Q = m * 4.18 J/(g*K) * (T2 - T1)"`
    // leaves J, g and K free on the right and the unknown Q on the left.
    // Ignoring unit symbols separates the two, and only here — after both
    // strict passes have failed — so a unit-named unknown (solving for
    // `V`, `T`, `A`) is still picked up by the passes above.
    if rhs_missing.iter().all(|s| crate::parser::is_known_unit_symbol(s)) {
        return Ok(rhs);
    }
    if lhs_missing.iter().all(|s| crate::parser::is_known_unit_symbol(s)) {
        return Ok(lhs);
    }
    let mut missing = if rhs_missing.len() <= lhs_missing.len() { rhs_missing } else { lhs_missing };
    // by name: a set has no order of its own
    missing.sort();
    Err(PhysureError::Generic(format!(
        "Missing argument(s) for equation '{}': {}",
        name,
        missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
    )))
}

/// The elements a `for` expression runs over: a vector's own, or a range's whole numbers.
fn iteration_items(iterable: PhsValue) -> PhysureResult<Vec<PhsValue>> {
    match iterable {
        PhsValue::Vector(v) => Ok(v),
        PhsValue::Range(start, end) => range_items(&start, &end),
        other => Err(PhysureError::Generic(format!("Cannot iterate over {}", other))),
    }
}

fn range_items(start: &PhsValue, end: &PhsValue) -> PhysureResult<Vec<PhsValue>> {
    let (start_num, unit) = match start {
        PhsValue::Number(n) => (*n, None),
        PhsValue::Quantity(q) => {
            let u = if q.unit.dimensions.is_empty() {
                None
            } else {
                Some(q.unit.clone())
            };
            (q.value.mean(), u)
        }
        _ => return Err(PhysureError::Generic("Range start must be a number or quantity".into())),
    };
    // the items are whole numbers of the start's unit, so the end is counted in it too (`1 km .. 3000 m` is 1 km, 2 km)
    let end_num = super::helpers::range_end_in_start_unit(start, end)?;
    let start_i = start_num as i64;
    let end_i = end_num as i64;
    let count = end_i.saturating_sub(start_i).max(0) as usize;
    let ceiling = physure_core::settings::max_loop_iterations();
    if count > ceiling {
        return Err(PhysureError::Generic(format!(
            "for-loop range `{start_i}..{end_i}` would materialize {count} elements, exceeding the max_loop_iterations ceiling of {ceiling}; raise `max_loop_iterations` in physure.conf's [Settings] section if this is a legitimate workload"
        )));
    }
    Ok((start_i..end_i)
        .map(|i| match &unit {
            Some(u) => PhsValue::Quantity(Quantity::new_scalar(i as f64, 0.0, u.clone(), None, None)),
            None => PhsValue::Number(i as f64),
        })
        .collect())
}

/// `f'(x)` where `f` is a string holding an expression: the derivative, as text, by the variable of the call.
fn derivative_of_text(expr_str: &str, order: usize, args: &[Expr]) -> PhysureResult<PhsValue> {
    let var_name = match args.first() {
        Some(Expr::Identifier(v)) => v.as_str(),
        _ => "x",
    };
    let node = crate::symbolic::SymbolicParser::parse_str(expr_str)?;
    let diff_node = node.diff_node_n(var_name, order)?;
    Ok(PhsValue::String(diff_node.to_string()))
}

impl PhsInterpreter {
    pub fn eval_expr(&self, expr: &Expr, env: &HashMap<String, PhsValue>) -> PhysureResult<PhsValue> {
        #[cfg(feature = "codegen-guard")]
        assert!(std::env::var_os("PHS_CODEGEN_GUARD").is_none(), "interpreter entry forbidden: expressions");
        self.check_budget()?;
        match expr {
            Expr::Quantity(node) => eval_quantity_literal(node),
            Expr::Bool(value) => Ok(PhsValue::Bool(*value)),
            // A string literal is the text the user wrote, never a variable lookup: with
            // `v = 3 m/s` in scope, `deriv("0.5*m*v^2", "v")` used to receive the quantity
            // instead of the name. `{v}` folds a value in explicitly.
            Expr::Str(text) => Ok(PhsValue::String(interpolate(text, self, env))),
            Expr::Identifier(name) => self.eval_identifier(name, env),
            Expr::BinaryOp { op, left, right } => self.eval_binary_expr(*op, left, right, env),
            Expr::FunctionCall { name, args, kwargs } => self.eval_call(name, args, kwargs, env),
            Expr::ForExpr { var, iterable, body } => self.eval_for(var, iterable, body, env),
        }
    }

    /// A bare name, in the one resolution order of PHS (`crate::globals`): a binding in `env` (lexical, variable,
    /// user function), then `pi`/`π` and the constants of the catalog in force, then a unit; a name that is none
    /// of them is the error `` `foo` has no value `` (audit T5: it used to evaluate to its own text).
    fn eval_identifier(&self, name: &str, env: &HashMap<String, PhsValue>) -> PhysureResult<PhsValue> {
        Ok(if name.starts_with('`') || (name.contains('{') && name.contains('}')) {
            PhsValue::String(eval_template_string(name, self, env))
        } else if let Some(val) = env.get(name) {
            val.clone()
        } else if let Some(global) = crate::globals::global_value(name)? {
            global
        } else if let Some(unit) = unit_symbol_as_quantity(name) {
            // The symbolic layer has no notion of units: it parses `2.0 J / (gram * K)`
            // into plain algebra over the symbols J, gram and K. Re-evaluating such a
            // symbol as one of its unit reassembles the right dimensions, which is what
            // makes a unit-bearing equation string survive the round-trip. A binding in
            // `env` still wins, so this only ever fires for an otherwise-free name.
            PhsValue::Quantity(unit)
        } else {
            return Err(self.unbound_name(name, env));
        })
    }

    fn eval_binary_expr(&self, op: BinaryOp, left: &Expr, right: &Expr, env: &HashMap<String, PhsValue>) -> PhysureResult<PhsValue> {
        let l_val = self.eval_expr(left, env)?;
        if op == BinaryOp::Convert {
            let target_unit = crate::codegen::expr_to_unit_string(right);
            let clean_target = strip_unit_comment(&target_unit);
            if clean_target.is_empty() {
                return Ok(l_val);
            }
            let parsed_unit = UnitParser::parse_expression(clean_target)?;
            return self.convert_value_to_unit(l_val, &parsed_unit, clean_target);
        }
        let r_val = self.eval_expr(right, env)?;
        self.eval_binary_op_vals(op, l_val, r_val)
    }

    fn eval_call(&self, name: &str, args: &[Expr], kwargs: &[(String, Expr)], env: &HashMap<String, PhsValue>) -> PhysureResult<PhsValue> {
        if name == "let" && args.len() == 3 {
            if let Expr::Identifier(var_name) = &args[0] {
                let val = self.eval_expr(&args[1], env)?;
                let mut local_env = env.clone();
                local_env.insert(var_name.clone(), val);
                return self.eval_expr(&args[2], &local_env);
            }
        }

        if let Some(PhsValue::Equation(lhs, rhs)) = env.get(name).cloned().map(coerce_equation_string) {
            return self.call_equation(name, &lhs, &rhs, args, kwargs, env);
        }

        if let Some(result) = self.eval_short_circuit(name, args, kwargs, env) {
            return result;
        }

        let mut arg_vals = Vec::new();
        for arg in args {
            match (self.eval_expr(arg, env), arg) {
                // `f'(x)` with a free `x` asks for the derivative as an expression, not at a value: `x` is its variable
                (Err(error), Expr::Identifier(var)) if name.ends_with('\'') && is_unbound(&error, var) => {
                    arg_vals.push(PhsValue::String(var.clone()));
                }
                (Err(error), _) => return Err(self.symbolic_variable_error(name, arg, error)),
                (Ok(value), _) => arg_vals.push(value),
            }
        }

        let mut kwarg_vals = Vec::new();
        for (kw_name, kw_expr) in kwargs {
            let kw_val = self.eval_expr(kw_expr, env)?;
            kwarg_vals.push((kw_name.clone(), kw_val));
        }

        if let Some(composed) = self.compose_functions(name, args, kwargs, env) {
            return Ok(composed);
        }

        self.call_by_name(name, args, arg_vals, &kwarg_vals, env)
    }

    /// Calling an equation by name: `eq(x=1)` solves it for the one unknown the named arguments leave.
    fn call_equation(
        &self,
        name: &str,
        lhs: &Node,
        rhs: &Node,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        env: &HashMap<String, PhsValue>,
    ) -> PhysureResult<PhsValue> {
        if !args.is_empty() {
            return Err(PhysureError::Generic(format!(
                "Calling equation '{}' requires named arguments only, e.g. {}(x=1), got positional arguments",
                name, name
            )));
        }
        if kwargs.is_empty() {
            return Err(PhysureError::Generic(format!(
                "Calling equation '{}' requires at least one named argument",
                name
            )));
        }
        let mut local_env = env.clone();
        for (kwarg_name, kwarg_expr) in kwargs {
            crate::globals::refuse_local_binding(kwarg_name, &format!("an argument of the equation `{name}`"))?;
            let val = self.eval_expr(kwarg_expr, env)?;
            local_env.insert(kwarg_name.clone(), val);
        }
        let solved_str = solved_side(name, lhs, rhs, &local_env)?.to_phs_string();
        let program = crate::parser::parse_phs(&solved_str)?;
        let Some(Statement::Expr(expr)) = program.statements.first() else {
            return Err(PhysureError::Generic(format!("Failed to evaluate equation '{}'", name)));
        };
        self.eval_expr(expr, &local_env)
    }

    /// Short-circuit logical operators: language semantics, not an optimization,
    /// so they must run before the eager argument evaluation of an ordinary call rather than as
    /// ordinary builtins. Strict Bool checking here is what keeps `5 m and enabled` a type error instead
    /// of a silent truthiness test. The conditional (`if ... then ... else`, `? :`) is taken here too, so
    /// that a condition that is a name with no value is told so (both branches are still evaluated, as
    /// they always were). `None` when the call is not one of them.
    fn eval_short_circuit(
        &self,
        name: &str,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        env: &HashMap<String, PhsValue>,
    ) -> Option<PhysureResult<PhsValue>> {
        if !kwargs.is_empty() {
            return None;
        }
        match (name, args) {
            ("op_not", [operand]) => Some(self.eval_not(operand, env)),
            ("op_and" | "op_or", [left, right]) => Some(self.eval_and_or(name == "op_and", left, right, env)),
            ("ternary" | "if_then_else", [cond, then, otherwise]) => {
                let context = if name == "ternary" { "the condition of `? :`" } else { "the condition of `if`" };
                Some(self.eval_conditional(cond, then, otherwise, env, context))
            }
            // `assert(true)`: a name with no value is told so, as in every condition
            ("assert", [Expr::Identifier(name), ..]) if args.len() <= 2 => {
                match self.eval_condition(&args[0], env, "`assert`") {
                    Err(e) if is_unbound(&e, name) => Some(Err(e)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The truth of the condition `expr` (only a Bool has one: [`condition_of`]). A condition that is a name with
    /// no value is told which literals are Bool: `while true` names `true` and says `True` and `False`.
    pub(crate) fn eval_condition(&self, expr: &Expr, env: &HashMap<String, PhsValue>, context: &str) -> PhysureResult<bool> {
        let value = match (expr, self.eval_expr(expr, env)) {
            (Expr::Identifier(name), Err(error)) if is_unbound(&error, name) => {
                return Err(PhysureError::Generic(format!(
                    "`{name}` has no value; the Bool literals are True and False ({context} needs a Bool)"
                )));
            }
            (_, other) => other?,
        };
        condition_of(&value, context)
    }

    /// `if c then a else b` and `c ? a : b`: both branches are evaluated (an error in either is reported), and
    /// the Bool `c` chooses.
    fn eval_conditional(
        &self,
        cond: &Expr,
        then: &Expr,
        otherwise: &Expr,
        env: &HashMap<String, PhsValue>,
        context: &str,
    ) -> PhysureResult<PhsValue> {
        let holds = self.eval_condition(cond, env, context)?;
        let then = self.eval_expr(then, env)?;
        let otherwise = self.eval_expr(otherwise, env)?;
        Ok(if holds { then } else { otherwise })
    }

    fn eval_not(&self, operand: &Expr, env: &HashMap<String, PhsValue>) -> PhysureResult<PhsValue> {
        Ok(PhsValue::Bool(!self.eval_condition(operand, env, "`not`")?))
    }

    fn eval_and_or(&self, is_and: bool, left: &Expr, right: &Expr, env: &HashMap<String, PhsValue>) -> PhysureResult<PhsValue> {
        let (left_side, right_side) =
            if is_and { ("the left side of `and`", "the right side of `and`") } else { ("the left side of `or`", "the right side of `or`") };
        let left_b = self.eval_condition(left, env, left_side)?;
        // `false and _` and `true or _` are decided by the left side alone
        if left_b != is_and {
            return Ok(PhsValue::Bool(left_b));
        }
        Ok(PhsValue::Bool(self.eval_condition(right, env, right_side)?))
    }

    /// `f(g)` for a function `f` bound in `env` and a function value `g` is their composition `f_g`.
    fn compose_functions(
        &self,
        name: &str,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        env: &HashMap<String, PhsValue>,
    ) -> Option<PhsValue> {
        let Some(PhsValue::Function(func)) = env.get(name) else {
            return None;
        };
        if args.len() != 1 || !kwargs.is_empty() {
            return None;
        }
        let Ok(PhsValue::Function(arg_func)) = self.eval_expr(&args[0], env) else {
            return None;
        };
        let params = arg_func.params.clone();
        let param_units = arg_func.param_units.clone();
        let inner_args: Vec<Expr> = params.iter().map(|p| Expr::Identifier(p.clone())).collect();
        let body = Statement::Expr(Expr::FunctionCall {
            name: func.name.clone(),
            args: vec![Expr::FunctionCall {
                name: arg_func.name.clone(),
                args: inner_args,
                kwargs: Vec::new(),
            }],
            kwargs: Vec::new(),
        });
        Some(PhsValue::Function(crate::ast::FunctionDefNode {
            name: format!("{}_{}", func.name, arg_func.name),
            params,
            param_units,
            body_stmts: vec![body],
            body_lines: vec![],
            decorators: Vec::new(),
            doc: None,
            scope: None,
        }))
    }

    /// The call of `name` once its arguments are evaluated: a core builtin, an unlocked domain builtin, an
    /// external function, a user function, or the derivative of one (`f'`).
    fn call_by_name(
        &self,
        name: &str,
        args: &[Expr],
        arg_vals: Vec<PhsValue>,
        kwarg_vals: &[(String, PhsValue)],
        env: &HashMap<String, PhsValue>,
    ) -> PhysureResult<PhsValue> {
        if let Some(val) = crate::builtins::eval_core_builtin(name, &arg_vals, self, env)? {
            return Ok(val);
        }

        // The guard must be dropped before the builtin runs: in an `if let` scrutinee it would live to the end of the
        // block, and a builtin that evaluates an expression calling another domain builtin (`integral` evaluating the
        // antiderivative `integral(sqrt(x), x)`) would wait on this same lock forever.
        let unlocked = self.unlocked_builtins.lock().unwrap_or_else(|e| e.into_inner()).get(name).cloned();
        if let Some((domain, canonical)) = unlocked {
            if let Some(val) = crate::builtins::eval_domain_builtin_with_kwargs(domain, &canonical, &arg_vals, kwarg_vals, self, env)? {
                return Ok(val);
            }
        }

        let external = self.externals.get(name).cloned()
            .or_else(|| self.dynamic_externals.lock().unwrap_or_else(|e| e.into_inner()).get(name).cloned());
        if let Some(f) = external {
            return f(&arg_vals);
        }

        if let Some(PhsValue::Function(func)) = env.get(name) {
            return self.call_function_node(func, arg_vals, env);
        }

        if name.ends_with('\'') {
            let base_name = name.trim_end_matches('\'');
            let order = name.len() - base_name.len();
            if let Some(res) = self.eval_prime_function_call(base_name, order, &arg_vals, args, env)? {
                return Ok(res);
            }
        }

        Err(PhysureError::Generic(format!("Undefined function '{}'", name)))
    }

    fn eval_for(&self, var: &str, iterable: &Expr, body: &Expr, env: &HashMap<String, PhsValue>) -> PhysureResult<PhsValue> {
        let iterable_val = self.eval_expr(iterable, env)?;
        let items = iteration_items(iterable_val)?;

        // Switch to parallel evaluation if the iteration count meets the threshold.
        // Note: rayon's parallel collect stops scheduling new work on error but may
        // leave in-flight work on other threads to complete, so loop body side effects
        // (e.g. I/O in external functions) may partially execute even if evaluation fails.
        if items.len() >= physure_core::settings::parallel_threshold() && self.runs_in_parallel() {
            use rayon::prelude::*;
            super::count_parallel_loop();
            // The scopes of this thread (the catalog, the angle mode, ...) are per thread and a rayon worker is
            // another thread: read them here and open them again inside each task.
            let results: Vec<PhsValue> = super::helpers::CallerScopes::capture(|scopes| {
                items
                    .into_par_iter()
                    .map(|item| {
                        scopes.run(|| {
                            let mut local_env = env.clone();
                            local_env.insert(var.to_string(), item);
                            self.eval_expr(body, &local_env)
                        })
                    })
                    .collect::<PhysureResult<Vec<PhsValue>>>()
            })?;
            return PhsValue::vector_made_by(results, "the `for` gives one where ");
        }
        let mut local_env = env.clone();
        let mut results = Vec::with_capacity(items.len());
        for item in items {
            local_env.insert(var.to_string(), item);
            results.push(self.eval_expr(body, &local_env)?);
        }
        PhsValue::vector_made_by(results, "the `for` gives one where ")
    }

    fn eval_prime_function_call(
        &self,
        base_name: &str,
        order: usize,
        arg_vals: &[PhsValue],
        args: &[crate::ast::Expr],
        env: &HashMap<String, PhsValue>,
    ) -> PhysureResult<Option<PhsValue>> {
        match env.get(base_name) {
            Some(PhsValue::Function(func)) => self.derivative_of_function(func, base_name, order, arg_vals, env).map(Some),
            Some(PhsValue::String(expr_str)) => derivative_of_text(expr_str, order, args).map(Some),
            _ => Ok(None),
        }
    }

    /// `f'(x)` for a user function `f`: its derivative, evaluated at `x` when `x` is a number or a quantity.
    fn derivative_of_function(
        &self,
        func: &crate::ast::FunctionDefNode,
        base_name: &str,
        order: usize,
        arg_vals: &[PhsValue],
        env: &HashMap<String, PhsValue>,
    ) -> PhysureResult<PhsValue> {
        let Some(var_name) = func.params.first() else {
            return Err(PhysureError::Generic(format!("Function {} has no parameters to differentiate", base_name)));
        };
        let mut body_str = String::new();
        for stmt in &func.body_stmts {
            if let Statement::Return(expr) | Statement::Expr(expr) = stmt {
                body_str = crate::codegen::expr_to_phs_string(expr);
            }
        }
        if body_str.is_empty() {
            return Err(PhysureError::Generic(format!("Cannot extract expression for function {}", base_name)));
        }
        let node = crate::symbolic::SymbolicParser::parse_str(&body_str)?;
        let diff_node = node.diff_node_n(var_name, order)?;

        if let Some(point @ (PhsValue::Number(_) | PhsValue::Quantity(_))) = arg_vals.first() {
            // the derivative reads the names the function reads: its module's, for an imported one
            let mut local_env = func.scope.as_ref().map_or_else(|| env.clone(), |scope| (*scope.env).clone());
            local_env.insert(var_name.clone(), point.clone());
            let expr_node = crate::parser::parse_phs(&diff_node.to_phs_string())?;
            if let Some(Statement::Expr(e)) = expr_node.statements.first() {
                return self.eval_expr(e, &local_env);
            }
        }
        Ok(PhsValue::String(diff_node.to_string()))
    }

    /// `call_site_line` is always `0` here -- `Expr` carries no line numbers (only `Statement`
    /// does), and this is the only call path `Expr::FunctionCall` reaches, so there is no real
    /// line to pass. This is a known, accepted v1 limitation, not a bug: it means
    /// `StackFrame::call_site_line` (and therefore the CLI debugger's "called from line N" and
    /// `backtrace` output) always reads `0` for every call, for every debug session, today.
    /// Expression-level call-site precision is out of scope for LAB-READY.
    pub fn call_function_node(
        &self,
        func: &crate::ast::FunctionDefNode,
        arg_vals: Vec<PhsValue>,
        env: &HashMap<String, PhsValue>,
    ) -> PhysureResult<PhsValue> {
        self.call_function_node_at(func, arg_vals, env, 0)
    }

    fn call_function_node_at(
        &self,
        func: &crate::ast::FunctionDefNode,
        arg_vals: Vec<PhsValue>,
        env: &HashMap<String, PhsValue>,
        call_site_line: usize,
    ) -> PhysureResult<PhsValue> {
        if func.params.len() != arg_vals.len() {
            return Err(PhysureError::Generic(format!("Function {} expects {} args, got {}", func.name, func.params.len(), arg_vals.len())));
        }
        self.check_budget()?;
        let _depth = crate::limits::CallDepth::enter(self.limits.max_call_depth).map_err(PhysureError::Generic)?;
        let implicit_units = func.decorators.iter().any(|d| d.name == "implicit_units");
        // the body sees its parameters and the names of its module, for a function imported from one, or else those
        // of the caller
        let (mut local_env, arg_vals) = match &func.scope {
            Some(scope) => ((*scope.env).clone(), close_over_caller(arg_vals, env)),
            None => (env.clone(), arg_vals),
        };
        for (i, (param_name, arg_val)) in func.params.iter().zip(arg_vals.into_iter()).enumerate() {
            let bound_val = self.bind_param_value(&func.name, param_name, func.param_units.get(i).and_then(|u| u.as_ref()), arg_val, implicit_units)?;
            local_env.insert(param_name.clone(), bound_val);
        }
        self.check_requires(func, &local_env)?;

        // `_stack_guard` pops the pushed `StackFrame` on every exit path from this point on --
        // normal completion, an early `break` from a `Return`/`GuardReturn` arm, or `?` error
        // propagation from anywhere in the body loop below (undefined function, contract
        // violation, unit mismatch, ...). Without this, a mid-body error would leave the frame
        // on `call_stack` forever: `PhsInterpreter` is long-lived (REPL, future DAP sessions),
        // and every enclosing call in a chain hits the same unguarded early return, so a deep
        // call stack would leak one frame per active call on every error.
        let _stack_guard = if self.debug_hook.is_some() {
            self.call_stack.lock().unwrap_or_else(|e| e.into_inner())
                .push(StackFrame::new(func, call_site_line));
            Some(CallStackGuard { call_stack: self.call_stack.clone() })
        } else {
            None
        };

        let mut last_val = PhsValue::None;
        for (i, stmt) in func.body_stmts.iter().enumerate() {
            let line = func.body_lines.get(i).copied().unwrap_or(0);
            match stmt {
                Statement::Return(expr) => {
                    self.debug_checkpoint(line, &local_env)?;
                    last_val = self.eval_expr(expr, &local_env)?;
                    break;
                }
                Statement::GuardReturn { cond, value } => {
                    self.debug_checkpoint(line, &local_env)?;
                    if self.eval_condition(cond, &local_env, "the condition of `if ... then return`")? {
                        last_val = self.eval_expr(value, &local_env)?;
                        break;
                    }
                }
                _ => {
                    last_val = self.eval_statement_with_env_at(stmt, &mut local_env, line)?;
                }
            }
        }

        self.check_ensures(func, &local_env, &last_val)?;
        // a function of the module it returns keeps seeing the module
        Ok(match &func.scope {
            Some(scope) => scope.close_over(last_val),
            None => last_val,
        })
    }

    /// Evaluates every `@requires` condition against the already-bound parameters,
    /// erroring on the first one that is False. Conditions are ordinary `Expr`s —
    /// a comparison like `m > 0 kg` is a `FunctionCall { name: "op_>", .. }` under the
    /// hood — and, like every condition, must be a Bool (`eval_condition`).
    fn check_requires(&self, func: &crate::ast::FunctionDefNode, local_env: &HashMap<String, PhsValue>) -> PhysureResult<()> {
        for dec in &func.decorators {
            if dec.name == "requires" {
                let cond = &dec.args[0];
                if !self.eval_condition(cond, local_env, "the condition of `@requires`")? {
                    let message = self.eval_expr(&dec.args[1], local_env)?.to_string();
                    return Err(PhysureError::ContractViolation { decorator: "requires".to_string(), message });
                }
            }
        }
        Ok(())
    }

    /// Evaluates every `@ensures` condition with `result` bound to the function's
    /// return value. `validate_decorators` (Task 5) already rejects `@ensures` on any
    /// function with a parameter literally named `result`, so this insert can never
    /// silently shadow a caller-visible binding.
    ///
    /// Its conditions are Bools, as those of `check_requires` are.
    fn check_ensures(&self, func: &crate::ast::FunctionDefNode, local_env: &HashMap<String, PhsValue>, result: &PhsValue) -> PhysureResult<()> {
        if !func.decorators.iter().any(|d| d.name == "ensures") {
            return Ok(());
        }
        let mut result_env = local_env.clone();
        result_env.insert("result".to_string(), result.clone());
        for dec in &func.decorators {
            if dec.name == "ensures" {
                let cond = &dec.args[0];
                if !self.eval_condition(cond, &result_env, "the condition of `@ensures`")? {
                    let message = self.eval_expr(&dec.args[1], &result_env)?.to_string();
                    return Err(PhysureError::ContractViolation { decorator: "ensures".to_string(), message });
                }
            }
        }
        Ok(())
    }

    /// Binds an argument value to a function parameter, converting it to the parameter's
    /// declared unit (if any) so that dimensionally-equivalent-but-differently-scaled
    /// arguments (e.g. `5 cm` passed to a `(r: m)` parameter) produce identical results
    /// regardless of which unit the caller used.
    ///
    /// - If the parameter has no declared unit, the argument is bound as-is (no conversion).
    /// - If the argument isn't a `Quantity`, it is bound as-is (nothing to convert).
    /// - If the argument's unit is dimensionally incompatible with the declared unit,
    ///   this returns a clear error rather than silently producing a wrong result.
    /// - If `implicit_units` is set (the function carries `@implicit_units`) and the
    ///   argument is a *plain* dimensionless quantity -- exactly `RationalUnit::dimensionless()`,
    ///   which a bare number like the `1` in `calc(1, 2, 3)` always evaluates to, as opposed
    ///   to a `%`/ppm-style ratio the caller already tagged with its own unit symbol -- the
    ///   declared unit is assigned to it rather than attempted as a conversion (which would
    ///   otherwise fail: dimensionless and `m/s2` are not the same dimension). A real
    ///   dimension mismatch (`5 kg` for an `m/s2` parameter) still errors exactly as before;
    ///   this only fills in a *missing* unit, it never overrides a wrong one.
    fn bind_param_value(
        &self,
        fn_name: &str,
        param_name: &str,
        declared_unit: Option<&String>,
        arg_val: PhsValue,
        implicit_units: bool,
    ) -> PhysureResult<PhsValue> {
        let Some(unit_str) = declared_unit else {
            return Ok(arg_val);
        };
        let PhsValue::Quantity(q) = arg_val else {
            return Ok(arg_val);
        };
        let clean_unit_str = strip_unit_comment(unit_str);
        if clean_unit_str.is_empty() {
            return Ok(PhsValue::Quantity(q));
        }
        let target_unit = UnitParser::parse_expression(clean_unit_str)?;
        if implicit_units && q.unit == RationalUnit::dimensionless() && target_unit != RationalUnit::dimensionless() {
            return Ok(PhsValue::Quantity(q.with_unit(target_unit)));
        }
        let converted = q.convert_to(&target_unit).map_err(|e| {
            PhysureError::Generic(format!(
                "Argument for parameter '{}' of function '{}' has a unit incompatible with declared unit '{}': {}",
                param_name, fn_name, clean_unit_str, e
            ))
        })?;
        Ok(PhsValue::Quantity(converted))
    }

    fn convert_value_to_unit(&self, val: PhsValue, unit: &RationalUnit, target: &str) -> PhysureResult<PhsValue> {
        match val {
            PhsValue::Quantity(q) => Ok(PhsValue::Quantity(q.convert_to(unit)?)),
            PhsValue::Vector(vec) => {
                let mut results = Vec::new();
                for item in vec {
                    results.push(self.convert_value_to_unit(item, unit, target)?);
                }
                Ok(PhsValue::Vector(results))
            }
            // A range is its endpoints, so converting it converts both: `(0 m .. 100 m) => km`
            // is `0 km .. 0.1 km`. Without this arm it fell to the catch-all below and came
            // back as the metres it went in as, with nothing said about the `=> km`.
            PhsValue::Range(start, end) => make_range(
                self.convert_value_to_unit(*start, unit, target)?,
                self.convert_value_to_unit(*end, unit, target)?,
            ),
            // A plain number is dimensionless, as a literal `5` is: `0.5 => %` is 50 %, `5 => km` is refused.
            PhsValue::Number(n) => {
                let q = Quantity::new_scalar(n, 0.0, RationalUnit::dimensionless(), None, None);
                Ok(PhsValue::Quantity(q.convert_to(unit)?))
            }
            // `10.04 mm +/- 2 sigma => cm`: the target value converts, the bound in sigmas stays.
            PhsValue::SigmaBound(q, k) => Ok(PhsValue::SigmaBound(q.convert_to(unit)?, k)),
            PhsValue::Matrix(m) => {
                let rows = m
                    .data
                    .into_iter()
                    .map(|row| row.into_iter().map(|q| q.convert_to(unit)).collect::<PhysureResult<Vec<_>>>())
                    .collect::<PhysureResult<Vec<_>>>()?;
                Ok(PhsValue::Matrix(physure_core::linalg::QuantityMatrix::new(rows)?))
            }
            // Everything else has no unit: `(a < b) => km` came back as `True` and `"x" => km`
            // as `x`, with nothing said about the `=> km`.
            other => {
                let shown = match &other {
                    PhsValue::Function(_) | PhsValue::Plot(_) => String::new(),
                    value => format!(" ({value})"),
                };
                Err(PhysureError::Generic(format!(
                    "cannot convert a {}{shown} to `{}`: only a quantity or a number, or a vector, matrix or range \
                     of them, has a unit to convert",
                    other.type_name(),
                    target
                )))
            }
        }
    }

}

/// The arguments of a call of a function of a module: a function among them that sees whoever calls it is made to see
/// `caller_env`, the names of the caller that handed it over, and not the module's.
fn close_over_caller(arg_vals: Vec<PhsValue>, caller_env: &HashMap<String, PhsValue>) -> Vec<PhsValue> {
    if !arg_vals.iter().any(|v| matches!(v, PhsValue::Function(f) if f.scope.is_none())) {
        return arg_vals;
    }
    let caller = crate::value::ModuleScope::new("the caller", caller_env.clone());
    arg_vals.into_iter().map(|v| caller.close_over(v)).collect()
}
