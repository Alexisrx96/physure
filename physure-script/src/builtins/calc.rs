use std::collections::HashMap;

use physure_core::error::{PhysureError, PhysureResult};
use crate::value::PhsValue;
use crate::interpreter::PhsInterpreter;
use super::preprocess_symbolic_expression;

pub(crate) fn clean_diff_var(v: &str) -> &str {
    let s = v.trim();
    if s.starts_with("d(") && s.ends_with(')') && s.len() > 3 {
        &s[2..s.len() - 1]
    } else if s.starts_with('d') && s.len() > 1 && s[1..].chars().all(|c| c.is_alphanumeric() || c == '_') {
        &s[1..]
    } else {
        s
    }
}

pub(crate) fn parse_leibniz_single_arg(spec: &str) -> Option<(String, String, usize)> {
    let (num, den) = spec.trim().split_once('/')?;
    let (num, den) = (num.trim(), den.trim());

    if num == "d" || num.starts_with("d/") {
        if den.contains('(') && den.ends_with(')') {
            let p1 = den.find('(')?;
            let v = &den[..p1];
            let expr = &den[p1 + 1..den.len() - 1];
            return Some((expr.to_string(), clean_diff_var(v).to_string(), 1));
        }
    }

    let den_var = leibniz_variable(den);
    let (order, expr) = leibniz_order_and_expression(num);

    let expr_clean = if expr.starts_with('(') && expr.ends_with(')') {
        &expr[1..expr.len() - 1]
    } else {
        expr
    };

    if !expr_clean.is_empty() && !den_var.is_empty() {
        return Some((expr_clean.to_string(), den_var.to_string(), order));
    }
    None
}

/// The variable of a Leibniz denominator: `dx`, `dx^2`, `d(x)` or a bare `x`.
fn leibniz_variable(den: &str) -> &str {
    let Some(v) = den.strip_prefix('d') else {
        return den;
    };
    if let Some(hat_idx) = v.find('^') {
        clean_diff_var(&v[..hat_idx])
    } else if v.starts_with('(') && v.ends_with(')') {
        clean_diff_var(v)
    } else if v.chars().all(|c| c.is_alphanumeric() || c == '_') {
        clean_diff_var(den)
    } else {
        clean_diff_var(v)
    }
}

/// The order of a Leibniz numerator and what is differentiated: `d^2y`, `d2y`, `dy` or a bare `y`.
fn leibniz_order_and_expression(num: &str) -> (usize, &str) {
    if num.starts_with("d^") {
        let hat_idx = num.find('^').unwrap();
        let rest = &num[hat_idx + 1..];
        let end_digit = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let ord = rest[..end_digit].parse::<usize>().unwrap_or(1);
        (ord, rest[end_digit..].trim())
    } else if num.starts_with("d2") || num.starts_with("d3") || num.starts_with("d4") {
        (num[1..2].parse::<usize>().unwrap_or(1), num[2..].trim())
    } else if num.starts_with('d') && num.len() > 1 {
        (1, num[1..].trim())
    } else {
        (1, num)
    }
}

pub(crate) fn parse_differential_integrand(s: &str) -> Option<(String, String)> {
    let trimmed = s.trim();
    if let Some(space_idx) = trimmed.rfind(' ') {
        let last_word = trimmed[space_idx + 1..].trim();
        if last_word.starts_with('d') && last_word.len() > 1 && last_word[1..].chars().all(|c| c.is_alphanumeric() || c == '_') {
            let expr = trimmed[..space_idx].trim();
            let var = clean_diff_var(last_word);
            if !expr.is_empty() && !var.is_empty() {
                return Some((expr.to_string(), var.to_string()));
            }
        }
    }
    None
}

/// A calc builtin that sees `interpreter.env` (the unit tests call the builtins this way).
#[cfg(test)]
pub(crate) fn eval_calc_builtin(name: &str, args: &[PhsValue], interpreter: &PhsInterpreter) -> PhysureResult<Option<PhsValue>> {
    eval_calc_builtin_in(name, args, &[], interpreter, &interpreter.env)
}

/// The keyword arguments a calc builtin accepts; every other one is refused, never ignored.
fn accepted_keywords(name: &str) -> &'static [&'static str] {
    match name {
        "limit" | "lim" => &["side"],
        _ => &[],
    }
}

/// An error for a keyword argument the builtin `name` does not take, or one given twice.
fn refuse_unknown_keywords(name: &str, kwargs: &[(String, PhsValue)]) -> PhysureResult<()> {
    let accepted = accepted_keywords(name);
    for (i, (key, _)) in kwargs.iter().enumerate() {
        if !accepted.contains(&key.as_str()) {
            let takes = if accepted.is_empty() {
                "it takes no keyword arguments: pass its arguments by position".to_string()
            } else {
                let names: Vec<String> = accepted.iter().map(|k| format!("`{k}`")).collect();
                format!("its keyword arguments are {}", names.join(", "))
            };
            return Err(PhysureError::Generic(format!("{name}: unknown keyword argument `{key}`; {takes}")));
        }
        if kwargs[..i].iter().any(|(k, _)| k == key) {
            return Err(PhysureError::Generic(format!("{name}: the keyword argument `{key}` is given twice")));
        }
    }
    Ok(())
}

/// A calc builtin called where the program's variables are `env` (the scope of the call, which a statement of
/// `phs eval` or a function body does not share with `interpreter.env`).
pub(crate) fn eval_calc_builtin_in(
    name: &str,
    args: &[PhsValue],
    kwargs: &[(String, PhsValue)],
    interpreter: &PhsInterpreter,
    env: &HashMap<String, PhsValue>,
) -> PhysureResult<Option<PhsValue>> {
    refuse_unknown_keywords(name, kwargs)?;
    match name {
        "deriv" | "derivative" | "diff" => deriv(args, interpreter, env),
        "grad" | "gradient" => grad(args, interpreter, env),
        "div" | "divergence" => divergence(args, interpreter, env),
        "curl" => curl(args, interpreter, env),
        "laplacian" => laplacian(args, interpreter, env),
        "series" | "taylor" => series(args, interpreter, env),
        "simplify" | "expand" => simplify(args, interpreter, env),
        "integral" | "integrate" => integral(args, interpreter, env),
        "limit" | "lim" => limit(args, kwargs, interpreter, env),
        "solve" => solve(args, interpreter, env),
        "substitute" | "sub" => substitute(args),
        "dsolve" => dsolve(args, interpreter, env),
        "laplace" => laplace(args, interpreter, env),
        "inv_laplace" | "inverse_laplace" => inv_laplace(args, interpreter, env),
        "sym_det" => {
            let mat_str = string_arg(args, 0, "sym_det expects a symbolic matrix string, e.g. sym_det(\"[[a, b], [c, d]]\")")?;
            let det_node = crate::symbolic::SymMatrix::parse_str(mat_str)?.det()?;
            Ok(Some(PhsValue::String(det_node.to_string())))
        }
        "sym_trace" => {
            let mat_str = string_arg(args, 0, "sym_trace expects a symbolic matrix string")?;
            let tr_node = crate::symbolic::SymMatrix::parse_str(mat_str)?.trace()?;
            Ok(Some(PhsValue::String(tr_node.to_string())))
        }
        "sym_charpoly" => {
            if args.is_empty() {
                return Err(generic_error("sym_charpoly expects a matrix string and optional lambda variable"));
            }
            let mat_str = string_arg(args, 0, "sym_charpoly expects a symbolic matrix string")?;
            let lambda_var = match args.get(1) {
                Some(PhsValue::String(s)) => s.as_str(),
                _ => "lambda",
            };
            let poly_node = crate::symbolic::SymMatrix::parse_str(mat_str)?.charpoly(lambda_var)?;
            Ok(Some(PhsValue::String(poly_node.to_string())))
        }
        "sym_eigenvalues" => {
            if args.is_empty() {
                return Err(generic_error("sym_eigenvalues expects a symbolic matrix string"));
            }
            let mat_str = string_arg(args, 0, "sym_eigenvalues expects a symbolic matrix string")?;
            let eigs = crate::symbolic::SymMatrix::parse_str(mat_str)?.eigenvalues("lambda")?;
            let eigs_str: Vec<String> = eigs.iter().map(|e| e.to_string()).collect();
            Ok(Some(PhsValue::String(format!("[{}]", eigs_str.join(", ")))))
        }
        "sym_transpose" => {
            let mat_str = string_arg(args, 0, "sym_transpose expects a symbolic matrix string")?;
            let mat = crate::symbolic::SymMatrix::parse_str(mat_str)?;
            Ok(Some(PhsValue::String(mat.transpose().to_phs_string())))
        }
        _ => Ok(None),
    }
}

fn generic_error(message: &str) -> PhysureError {
    PhysureError::Generic(message.into())
}

/// The string argument at `index`, or the error `message`.
fn string_arg<'a>(args: &'a [PhsValue], index: usize, message: &str) -> PhysureResult<&'a str> {
    match args.get(index) {
        Some(PhsValue::String(s)) => Ok(s.as_str()),
        _ => Err(generic_error(message)),
    }
}

/// The symbolic tree of an expression string, with the user's functions inlined.
fn parse_inlined(text: &str, interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<crate::symbolic::Node> {
    let inlined = preprocess_symbolic_expression(text, interpreter, env)?;
    crate::symbolic::SymbolicParser::parse_str(&inlined)
}

/// The byte index of the `=` that makes `text` an equation. The `=` of `<=`, `>=` and `!=` is not one: they are
/// comparisons, which the symbolic parser refuses by name, and a split at it read `x <= 3` as `x <` and `3`.
fn equation_sign(text: &str) -> Option<usize> {
    text.char_indices().find(|&(i, c)| c == '=' && !text[..i].ends_with(['<', '>', '!'])).map(|(i, _)| i)
}

/// What `deriv` was asked: the expression, the variable, the order, and the dependent variable when the
/// expression is a bare name (`y` in `dy/dx`).
fn deriv_request(args: &[PhsValue]) -> PhysureResult<(String, String, usize, Option<String>)> {
    let (e, v, o) = if args.len() == 1 {
        let spec = string_arg(args, 0, "deriv expects expression string")?;
        parse_leibniz_single_arg(spec).ok_or_else(|| {
            generic_error("deriv expects (expr_str, var_str) or Leibniz notation string like deriv(\"dy/dx\")")
        })?
    } else {
        let e = string_arg(args, 0, "deriv expects expression string")?.to_string();
        let raw_v = string_arg(args, 1, "deriv expects variable string")?;
        let o = match args.get(2) {
            Some(PhsValue::Number(n)) => *n as usize,
            Some(PhsValue::Quantity(q)) => q.value.mean() as usize,
            _ => 1,
        };
        (e, clean_diff_var(raw_v).to_string(), o)
    };
    let dep = e.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '\'').then(|| e.clone());
    Ok((e, v, o, dep))
}

fn deriv(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.is_empty() || args.len() > 3 {
        return Err(generic_error("deriv expects 1, 2, or 3 arguments: deriv(expr, [var], [order])"));
    }
    let (expr_str, var_str, order, explicit_dep) = deriv_request(args)?;

    let inlined = preprocess_symbolic_expression(&expr_str, interpreter, env)?;
    if let Some(idx) = equation_sign(&inlined) {
        let lhs = crate::symbolic::SymbolicParser::parse_str(&inlined[..idx])?;
        let rhs = crate::symbolic::SymbolicParser::parse_str(&inlined[idx + 1..])?;
        let eq_node = crate::symbolic::Node::Equation(Box::new(lhs), Box::new(rhs));
        let diff_eq = eq_node.diff_node_n(&var_str, order)?;
        return Ok(Some(PhsValue::String(diff_eq.to_string())));
    }
    let mut diff_node = crate::symbolic::SymbolicParser::parse_str(&inlined)?;
    let dep_var_ref = explicit_dep.as_deref();
    for _ in 0..order {
        diff_node = diff_node.diff_node_implicit(&var_str, dep_var_ref)?.simplify();
    }
    Ok(Some(PhsValue::String(diff_node.to_string())))
}

fn grad(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() != 2 {
        return Err(generic_error("grad expects (expression_string, variables_vector)"));
    }
    let expr_str = string_arg(args, 0, "grad expects expression string")?;
    let vars = extract_string_list(&args[1])?;
    let node = parse_inlined(expr_str, interpreter, env)?;
    let mut grads = Vec::new();
    for v in vars {
        let d = node.diff_node(clean_diff_var(&v))?.simplify();
        grads.push(PhsValue::String(d.to_string()));
    }
    Ok(Some(PhsValue::Vector(grads)))
}

fn divergence(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() != 2 {
        return Err(generic_error("div expects (vector_field, variables_vector)"));
    }
    let field_exprs = extract_string_list(&args[0])?;
    let vars = extract_string_list(&args[1])?;
    if field_exprs.len() != vars.len() {
        return Err(generic_error("Vector field and variables dimension mismatch"));
    }
    let mut sum_nodes = Vec::new();
    for (f_str, v) in field_exprs.iter().zip(vars.iter()) {
        let node = parse_inlined(f_str, interpreter, env)?;
        sum_nodes.push(node.diff_node(clean_diff_var(v))?.simplify());
    }
    let div_node = crate::symbolic::Node::Add(sum_nodes).simplify();
    Ok(Some(PhsValue::String(div_node.to_string())))
}

fn curl(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() != 2 {
        return Err(generic_error("curl expects (3D_vector_field, 3D_variables_vector)"));
    }
    let field = extract_string_list(&args[0])?;
    let vars = extract_string_list(&args[1])?;
    if field.len() != 3 || vars.len() != 3 {
        return Err(generic_error("curl requires 3D vector field and 3D variables"));
    }
    let (p, q, r) = (
        parse_inlined(&field[0], interpreter, env)?,
        parse_inlined(&field[1], interpreter, env)?,
        parse_inlined(&field[2], interpreter, env)?,
    );
    let (x, y, z) = (clean_diff_var(&vars[0]), clean_diff_var(&vars[1]), clean_diff_var(&vars[2]));

    let cx = crate::symbolic::Node::Sub(Box::new(r.diff_node(y)?), Box::new(q.diff_node(z)?)).simplify();
    let cy = crate::symbolic::Node::Sub(Box::new(p.diff_node(z)?), Box::new(r.diff_node(x)?)).simplify();
    let cz = crate::symbolic::Node::Sub(Box::new(q.diff_node(x)?), Box::new(p.diff_node(y)?)).simplify();

    Ok(Some(PhsValue::Vector(vec![
        PhsValue::String(cx.to_string()),
        PhsValue::String(cy.to_string()),
        PhsValue::String(cz.to_string()),
    ])))
}

fn laplacian(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() != 2 {
        return Err(generic_error("laplacian expects (expression_string, variables_vector)"));
    }
    let expr_str = string_arg(args, 0, "laplacian expects expression string")?;
    let vars = extract_string_list(&args[1])?;
    let node = parse_inlined(expr_str, interpreter, env)?;
    let mut second_diffs = Vec::new();
    for v in vars {
        second_diffs.push(node.diff_node_n(clean_diff_var(&v), 2)?.simplify());
    }
    let lap_node = crate::symbolic::Node::Add(second_diffs).simplify();
    Ok(Some(PhsValue::String(lap_node.to_string())))
}

fn series(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() < 2 || args.len() > 4 {
        return Err(generic_error(
            "series expects (expression_string, variable_string, [about], [order]); `order` is the highest power kept, default 6",
        ));
    }
    let expr_str = string_arg(args, 0, "series expects expression string")?;
    let var = clean_diff_var(string_arg(args, 1, "series expects variable string")?).to_string();
    let about = match args.get(2) {
        None => crate::symbolic::Node::Number(0.0),
        Some(PhsValue::Number(n)) => crate::symbolic::Node::Number(*n),
        Some(PhsValue::Quantity(q)) => crate::symbolic::Node::Number(q.value.mean()),
        Some(PhsValue::String(s)) => crate::symbolic::SymbolicParser::parse_str(s)?,
        Some(_) => return Err(generic_error("series expansion point must be a number or an expression string")),
    };
    let order = match args.get(3) {
        None => 6,
        Some(PhsValue::Number(n)) => *n as usize,
        Some(PhsValue::Quantity(q)) => q.value.mean() as usize,
        Some(_) => return Err(generic_error("series order must be a number")),
    };
    let node = parse_inlined(expr_str, interpreter, env)?;
    Ok(Some(PhsValue::String(node.series(&var, &about, order)?.to_string())))
}

fn simplify(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.is_empty() {
        return Err(generic_error("simplify expects an expression string"));
    }
    let expr_str = string_arg(args, 0, "simplify expects expression string")?;
    let node = parse_inlined(expr_str, interpreter, env)?;
    Ok(Some(PhsValue::String(node.simplify().to_string())))
}

/// What `integral` was asked: the integrand and the variable, from two arguments or from `"f(x) dx"`.
fn integral_request(args: &[PhsValue]) -> PhysureResult<(String, String)> {
    if args.len() == 1 {
        let s = string_arg(args, 0, "integral expects expression string")?;
        return parse_differential_integrand(s).ok_or_else(|| {
            generic_error("integral expects (expression_string, variable_string) or single differential string like integral(\"sin(x) dx\")")
        });
    }
    let e = string_arg(args, 0, "integral expects expression string")?.to_string();
    let raw_v = string_arg(args, 1, "integral expects variable string")?;
    Ok((e, clean_diff_var(raw_v).to_string()))
}

fn integral(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.is_empty() || args.len() > 4 {
        return Err(generic_error("integral expects (expression_string, variable_string) or (expression_string, variable_string, a, b)"));
    }
    let (expr_str, var_str) = integral_request(args)?;

    if args.len() == 4 {
        return super::definite_integral::definite_integral(&expr_str, &var_str, &args[2], &args[3], interpreter, env).map(Some);
    }

    let node = parse_inlined(&expr_str, interpreter, env)?;
    let int_node = node.integrate_node(&var_str)?.simplify();
    Ok(Some(PhsValue::String(int_node.to_string())))
}

/// `limit(expr, var, point)` or `limit(expr, var, point, side)`, `side` also as the keyword `side=`.
fn limit(
    args: &[PhsValue],
    kwargs: &[(String, PhsValue)],
    interpreter: &PhsInterpreter,
    env: &HashMap<String, PhsValue>,
) -> PhysureResult<Option<PhsValue>> {
    if args.len() < 3 || args.len() > 4 {
        return Err(generic_error(
            "limit expects (expression_string, variable_string, point) or (expression_string, variable_string, point, side) with side \"+\" or \"-\"",
        ));
    }
    let keyword_side = kwargs.iter().find(|(k, _)| k == "side").map(|(_, v)| v);
    let side = match (args.get(3), keyword_side) {
        (Some(_), Some(_)) => return Err(generic_error("limit: the side is given twice, as the fourth argument and as `side=`")),
        (positional, keyword) => positional.or(keyword),
    };
    let expr_str = string_arg(args, 0, "limit expects expression string")?;
    let var_str = clean_diff_var(string_arg(args, 1, "limit expects variable string")?);
    super::limit::limit(expr_str, var_str, &args[2], side, interpreter, env).map(Some)
}

fn solve(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() != 2 {
        return Err(generic_error("solve expects equation string and target string"));
    }
    let target_str = match &args[1] {
        PhsValue::String(s) => s,
        _ => return Err(generic_error("solve expects target string")),
    };
    let node = match &args[0] {
        PhsValue::String(eq_str) => parse_inlined(eq_str, interpreter, env)?,
        PhsValue::Equation(l, r) => crate::symbolic::Node::Sub(Box::new(l.clone()), Box::new(r.clone())),
        _ => return Err(generic_error("solve expects an equation string or a previously-solved equation")),
    };
    let solved_node = node.solve_equation(target_str)?;

    // if target resolves against bound quantities, evaluate the solved expression against the interpreter's env
    // The python tests might expect a Number/Quantity back if variables are bound
    if let Some(val) = evaluate_if_bound(&solved_node.to_string(), interpreter) {
        return Ok(Some(val));
    }
    Ok(Some(PhsValue::Equation(crate::symbolic::Node::Symbol(target_str.clone()), solved_node)))
}

/// The value of a solved expression whose variables are all bound in the interpreter; `None` if one is not.
fn evaluate_if_bound(solved_str: &str, interpreter: &PhsInterpreter) -> Option<PhsValue> {
    let program = crate::parser::parse_phs(solved_str).ok()?;
    let Some(crate::ast::Statement::Expr(expr)) = program.statements.first() else {
        return None;
    };
    if has_unbound_vars(expr, interpreter) {
        return None;
    }
    interpreter.eval_expr(expr, &interpreter.env).ok()
}

/// The text a `substitute` replacement stands for: the right side of an equation, or the value written out.
fn replacement_text(replacement: &PhsValue) -> String {
    match replacement {
        PhsValue::String(s) => match equation_sign(s) {
            Some(sign) => {
                let rest = &s[sign + 1..];
                rest[..equation_sign(rest).unwrap_or(rest.len())].trim().to_string()
            }
            None => s.clone(),
        },
        PhsValue::Equation(_, r) => r.to_phs_string(),
        other => other.to_string(),
    }
}

fn substitute(args: &[PhsValue]) -> PhysureResult<Option<PhsValue>> {
    if args.len() != 3 {
        return Err(generic_error("substitute expects (equation_or_string, target_symbol, replacement_or_equation)"));
    }
    let target_str = string_arg(args, 1, "substitute target must be a symbol string")?;
    // The texts are read before anything is replaced, so a symbol is a whole name (`x1`, `time`), the name of a
    // function (`exp`, `sin`) is never rewritten, and the replacement needs no parentheses around it.
    let replacement = crate::symbolic::SymbolicParser::parse_str(&replacement_text(&args[2]))?;

    let replace = |node: crate::symbolic::Node| node.subst(target_str, &replacement).simplify();
    let replaced_equation = |left: crate::symbolic::Node, right: crate::symbolic::Node| -> PhysureResult<Option<PhsValue>> {
        Ok(Some(PhsValue::Equation(replace(left), replace(right))))
    };
    match &args[0] {
        PhsValue::Equation(l, r) => replaced_equation(l.clone(), r.clone()),
        PhsValue::String(eq_str) => {
            if let Some(sign) = equation_sign(eq_str) {
                let (left, right) = (&eq_str[..sign], &eq_str[sign + 1..]);
                if equation_sign(right).is_none() {
                    let parse = |text: &str| crate::symbolic::SymbolicParser::parse_str(text.trim());
                    return replaced_equation(parse(left)?, parse(right)?);
                }
            }
            let new_node = replace(crate::symbolic::SymbolicParser::parse_str(eq_str)?);
            Ok(Some(PhsValue::String(new_node.to_string())))
        }
        _ => Err(generic_error("substitute base must be an equation or string")),
    }
}

fn dsolve(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() < 3 {
        return Err(generic_error("dsolve expects 3 arguments: dsolve(eq_str, dep_var, indep_var)"));
    }
    let eq_str = string_arg(args, 0, "dsolve expects equation string")?;
    let dep_var = string_arg(args, 1, "dsolve expects dependent variable string")?;
    let indep_var = string_arg(args, 2, "dsolve expects independent variable string")?;
    let inlined = preprocess_symbolic_expression(eq_str, interpreter, env)?;
    Ok(Some(PhsValue::String(crate::symbolic::dsolve_str(&inlined, dep_var, indep_var)?)))
}

fn laplace(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() < 3 {
        return Err(generic_error("laplace expects 3 arguments: laplace(expr_str, t_var, s_var)"));
    }
    let expr_str = string_arg(args, 0, "laplace expects expression string")?;
    let t_var = string_arg(args, 1, "laplace expects time variable string")?;
    let s_var = string_arg(args, 2, "laplace expects s variable string")?;
    let inlined = preprocess_symbolic_expression(expr_str, interpreter, env)?;
    Ok(Some(PhsValue::String(crate::symbolic::laplace_str(&inlined, t_var, s_var)?)))
}

fn inv_laplace(args: &[PhsValue], interpreter: &PhsInterpreter, env: &HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    if args.len() < 3 {
        return Err(generic_error("inv_laplace expects 3 arguments: inv_laplace(expr_str, s_var, t_var)"));
    }
    let expr_str = string_arg(args, 0, "inv_laplace expects expression string")?;
    let s_var = string_arg(args, 1, "inv_laplace expects s variable string")?;
    let t_var = string_arg(args, 2, "inv_laplace expects time variable string")?;
    let inlined = preprocess_symbolic_expression(expr_str, interpreter, env)?;
    Ok(Some(PhsValue::String(crate::symbolic::inv_laplace_str(&inlined, s_var, t_var)?)))
}

fn has_unbound_vars(expr: &crate::ast::Expr, interpreter: &PhsInterpreter) -> bool {
    match expr {
        crate::ast::Expr::Identifier(name) => {
            interpreter.get_var(name).is_none()
        }
        crate::ast::Expr::BinaryOp { left, right, .. } => {
            has_unbound_vars(left, interpreter) || has_unbound_vars(right, interpreter)
        }
        crate::ast::Expr::FunctionCall { args, .. } => {
            args.iter().any(|arg| has_unbound_vars(arg, interpreter))
        }
        _ => false,
    }
}

fn extract_string_list(val: &PhsValue) -> PhysureResult<Vec<String>> {
    match val {
        PhsValue::Vector(vec) => {
            let mut list = Vec::new();
            for item in vec {
                match item {
                    PhsValue::String(s) => list.push(s.clone()),
                    _ => list.push(item.to_string()),
                }
            }
            Ok(list)
        }
        PhsValue::String(s) => Ok(s.split(',').map(|item| item.trim().to_string()).collect()),
        _ => Err(PhysureError::Generic("Expected vector or comma-separated string list".into())),
    }
}
