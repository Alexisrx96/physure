//! Report evidence is taken from the completed run. Never re-run user code to explain a value.
use crate::step::ExecutionStep;
use physure_core::frozen::{self, sha256::sha256_hex};
use physure_core::uncertainty::{self, MonteCarloSeed, UncertaintyValue};
use physure_script::{ast::BinaryOp, Expr, PhsValue, Statement};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

/// Parentheses are deliberate: a displayed substitution must keep the AST grouping.
fn substitute(expr: &Expr, bindings: &HashMap<String, String>) -> Option<String> {
    match expr {
        Expr::Quantity(q) if q.uncertainty.is_none() => Some(
            format!("{} {}", q.magnitude, q.unit.as_deref().unwrap_or(""))
                .trim()
                .into(),
        ),
        Expr::Identifier(name) => bindings.get(name).cloned(),
        Expr::BinaryOp {
            left,
            op: BinaryOp::Convert,
            right,
        } => {
            let Expr::Identifier(target) = right.as_ref() else {
                return None;
            };
            Some(format!("{} → {target}", substitute(left, bindings)?))
        }
        Expr::BinaryOp { left, op, right } => {
            let sign = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "−",
                BinaryOp::Mul => "×",
                BinaryOp::Div => "/",
                BinaryOp::Pow => "^",
                _ => return None,
            };
            Some(format!(
                "({}) {sign} ({})",
                substitute(left, bindings)?,
                substitute(right, bindings)?
            ))
        }
        Expr::FunctionCall { name, args, kwargs }
            if kwargs.is_empty() && !name.starts_with("op_") =>
        {
            let values = args
                .iter()
                .map(|a| substitute(a, bindings))
                .collect::<Option<Vec<_>>>()?;
            Some(format!("{name}({})", values.join(", ")))
        }
        _ => None,
    }
}

// Dependency tracing is bounded: pathological expressions are skipped, never truncated.
const MAX_TRACE_DEPTH: usize = 32;
const MAX_TRACE_NODES: usize = 64;

/// Direct identifiers in expression order, deduplicated. A conversion target is a unit,
/// not a dependency. Returns false when part of the expression is unsupported or too deep.
fn refs(expr: &Expr, out: &mut Vec<String>, depth: usize) -> bool {
    if depth > MAX_TRACE_DEPTH {
        return false;
    }
    match expr {
        Expr::Quantity(_) => true,
        Expr::Identifier(name) => {
            if !out.contains(name) {
                out.push(name.clone());
            }
            true
        }
        Expr::BinaryOp {
            left,
            op: BinaryOp::Convert,
            ..
        } => refs(left, out, depth + 1),
        Expr::BinaryOp { left, right, .. } => {
            let a = refs(left, out, depth + 1);
            refs(right, out, depth + 1) && a
        }
        Expr::FunctionCall { args, kwargs, .. } => args
            .iter()
            .fold(kwargs.is_empty(), |ok, a| refs(a, out, depth + 1) && ok),
        _ => false,
    }
}

/// Postorder non-leaf subexpressions, symbolic and substituted. Uses only recorded display
/// values; nothing is re-executed. None if any part cannot be rendered faithfully.
fn trace(
    expr: &Expr,
    names: &HashMap<String, String>,
    bindings: &HashMap<String, String>,
    out: &mut Vec<Value>,
    depth: usize,
) -> Option<()> {
    if depth > MAX_TRACE_DEPTH || out.len() >= MAX_TRACE_NODES {
        return None;
    }
    match expr {
        Expr::BinaryOp {
            left,
            op: BinaryOp::Convert,
            ..
        } => trace(left, names, bindings, out, depth + 1)?,
        Expr::BinaryOp { left, right, .. } => {
            trace(left, names, bindings, out, depth + 1)?;
            trace(right, names, bindings, out, depth + 1)?;
        }
        Expr::FunctionCall { args, .. } => {
            for a in args {
                trace(a, names, bindings, out, depth + 1)?;
            }
        }
        _ => return Some(()),
    }
    if out.len() >= MAX_TRACE_NODES {
        return None;
    }
    out.push(json!({"formula":substitute(expr, names)?,"substituted":substitute(expr, bindings)?}));
    Some(())
}

fn dimension_of(unit: &str) -> Option<String> {
    if unit.is_empty() || unit == "Dimensionless" {
        return Some("1".into());
    }
    physure_core::units::conf::with_conf_registry(|registry| {
        let facts = registry.facts(unit).ok()?;
        let text = physure_core::units::formula_text(&facts.dimension);
        Some(if text.is_empty() { "1".into() } else { text })
    })
}

// Only represent operations whose dimensional rule is known. In particular,
// a numeric exponent is retained and a coefficient is dimensionless.
fn dimensional_expression(expr: &Expr, names: &HashMap<String, String>) -> Option<String> {
    match expr {
        Expr::Quantity(q) => dimension_of(q.unit.as_deref().unwrap_or("")),
        Expr::Identifier(name) => names.get(name).cloned(),
        Expr::BinaryOp { left, op, right } => {
            let a = dimensional_expression(left, names)?;
            match op {
                BinaryOp::Convert => Some(a),
                BinaryOp::Pow => {
                    let Expr::Quantity(n) = right.as_ref() else {
                        return None;
                    };
                    if n.unit.is_some() || n.uncertainty.is_some() {
                        return None;
                    }
                    Some(format!("({a})^{}", n.magnitude))
                }
                BinaryOp::Range => None,
                _ => {
                    let b = dimensional_expression(right, names)?;
                    let sign = match op {
                        BinaryOp::Add => "+",
                        BinaryOp::Sub => "−",
                        BinaryOp::Mul => "×",
                        BinaryOp::Div => "/",
                        _ => return None,
                    };
                    Some(format!("({a}) {sign} ({b})"))
                }
            }
        }
        _ => None,
    }
}

fn slider(code: &str, name: &str, initial: f64) -> Option<[f64; 3]> {
    for line in code
        .lines()
        .filter_map(|l| l.trim().strip_prefix("# @slider:"))
    {
        let mut words = line.split_whitespace();
        if words.next() != Some(name) {
            continue;
        }
        let [min, max, step]: [f64; 3] = words
            .map(str::parse)
            .collect::<Result<Vec<_>, _>>()
            .ok()?
            .try_into()
            .ok()?;
        if min.is_finite()
            && max.is_finite()
            && step.is_finite()
            && min <= initial
            && initial <= max
            && max > min
            && step > 0.0
            && step <= max - min
        {
            return Some([min, max, step]);
        }
    }
    None
}

pub fn collect(title: &str, code: &str, steps: &[ExecutionStep]) -> Value {
    let mut warnings = Vec::new();
    let mut settings = BTreeMap::new();
    let mut constants = BTreeMap::new();
    let mut dependencies = BTreeMap::new();
    let mut seal = None;
    let catalog = match frozen::active() {
        Ok(Some(active)) => {
            let file = &active.catalog.file;
            seal = Some(
                json!({"content":file.content_sha256(),"seal":file.seal_sha256(),
                "sources":file.sources().iter().map(|s|s.sha256()).collect::<Vec<_>>()}),
            );
            active.catalog.entries()
        }
        Ok(None) => match frozen::unfrozen_entries(Path::new(".")) {
            Ok((entries, notes)) => {
                warnings.extend(notes);
                entries
            }
            Err(e) => {
                warnings.push(e);
                vec![]
            }
        },
        Err(e) => {
            warnings.push(e.to_string());
            vec![]
        }
    };
    let catalog_hash = sha256_hex(
        &serde_json::to_vec(
            &catalog
                .iter()
                .map(|e| (e.kind, &e.name, &e.value))
                .collect::<Vec<_>>(),
        )
        .unwrap(),
    );
    let tokens: std::collections::HashSet<_> = code
        .lines()
        .map(|s| s.split('#').next().unwrap_or(""))
        .flat_map(|line| line.split(|c: char| !c.is_alphanumeric() && c != '_'))
        .collect();
    for entry in catalog {
        match entry.kind {
            "setting" => {
                settings.insert(entry.name, entry.value);
            }
            "constant" if tokens.contains(entry.name.as_str()) => {
                constants.insert(entry.name, entry.value);
            }
            _ => {}
        }
    }
    let mut inputs = Vec::new();
    let mut results = Vec::new();
    let mut bindings = HashMap::new();
    let mut dimensions = HashMap::new();
    let mut sources = HashMap::new();
    // Name -> line of the latest live scalar result; cleared exactly where `bindings` is.
    let mut defs: HashMap<String, _> = HashMap::new();
    let mut charts = Vec::new();
    let mut seen = HashMap::new();
    let mut ambiguous = false;
    if let Ok(program) = physure_script::parse_phs(code) {
        physure_core::units::conf::with_conf_registry(|reg| {
            for finding in physure_script::check_program(&program, reg) {
                warnings.push(format!(
                    "L{} · {} · {}",
                    finding.line, finding.code, finding.message
                ));
            }
        });
        for &line in &program.lines {
            *seen.entry(line).or_insert(0) += 1;
        }
        ambiguous = seen.values().any(|count| *count > 1);
        if ambiguous {
            warnings.push("Multiple statements share a line. Put each on a separate line to enable live controls.".into());
        }
        let by_statement: HashMap<_, _> = steps.iter().map(|s| (s.statement_index, s)).collect();
        for (index, (stmt, &line)) in program.statements.iter().zip(&program.lines).enumerate() {
            if let Statement::Import(node) = stmt {
                let base = Path::new(title).parent().unwrap_or(Path::new("."));
                let fingerprint = if physure_script::builtins::domain_members(&node.path).is_some()
                {
                    "Built in".to_owned()
                } else {
                    std::fs::read(base.join(node.path.replace('.', "/") + ".phs"))
                        .map(|bytes| sha256_hex(&bytes))
                        .unwrap_or_else(|_| "External · fingerprint unavailable".into())
                };
                dependencies.insert(node.path.clone(), fingerprint);
            }
            if matches!(stmt, Statement::While { .. }) {
                defs.clear();
                bindings.clear();
                dimensions.clear();
            }
            if !by_statement.contains_key(&index) {
                if let Statement::Assignment(node) = stmt {
                    defs.remove(&node.name);
                }
            }
            let Some(step) = by_statement.get(&index) else {
                continue;
            };
            if seen[&line] > 1 {
                defs.clear();
                bindings.clear();
                dimensions.clear();
                continue;
            }
            let assignment = match stmt {
                Statement::Assignment(node) => Some(node),
                _ => None,
            };
            let mut name = format!("L{line}");
            if let Some(node) = assignment {
                name.clone_from(&node.name);
            }
            let (value, u, unit) = match &step.value {
                PhsValue::Quantity(q) => q.display_parts(),
                PhsValue::Number(n) => (*n, 0.0, String::new()),
                PhsValue::Plot(_) => {
                    charts.push(line);
                    defs.remove(&name);
                    continue;
                }
                _ => {
                    bindings.remove(&name);
                    defs.remove(&name);
                    dimensions.remove(&name);
                    continue;
                }
            };
            let mut item = json!({"name":name,"line":line,"value":value,"u":u,"unit":unit,"text":step.display_value()});
            if !value.is_finite() || !u.is_finite() {
                warnings.push(format!(
                    "L{line} · {name} has a non-finite value or uncertainty."
                ));
            }
            let mut dimension = "1".to_string();
            let literal = assignment.and_then(|node| {
                if let Expr::Quantity(q) = &node.value {
                    Some(q)
                } else {
                    None
                }
            });
            if let Some(q) = literal {
                let range = slider(code, &name, q.magnitude);
                inputs.push(json!({"line":line,"name":name,"value":q.magnitude,"unit":q.unit,"range":range}));
            }
            if let PhsValue::Quantity(q) = &step.value {
                dimension = dimension_of(&unit).unwrap_or_else(|| "unresolved".into());
                item["base"] = json!(q.base_display());
                item["backend"] = json!(q.value.get_model_name());
                let raw_u = q.value.std_dev();
                if u > 0.0 && u.is_finite() && raw_u > 0.0 && raw_u.is_finite() {
                    let scale = u / raw_u;
                    if let Ok(expanded) = q.expanded(0.95) {
                        item["factor"] = json!(expanded.coverage_factor);
                        item["expanded"] = json!(expanded.coverage_factor * u);
                    }
                    match &q.value {
                        UncertaintyValue::MonteCarlo(mc) => {
                            item["distribution"] = mc
                                .samples
                                .as_slice()
                                .and_then(|s| physure_script::report::distribution(s, scale))
                                .unwrap_or(Value::Null);
                        }
                        UncertaintyValue::Gaussian(_) => {
                            let lineage = q.value.lineage();
                            let terms = lineage.terms();
                            if literal.is_some() && terms.len() == 1 {
                                sources.insert(terms[0].0, format!("{name} · L{line}"));
                            }
                            let shares: Vec<_> = terms
                                .iter()
                                .enumerate()
                                .map(|(i, (id, c))| {
                                    let label = sources
                                        .get(id)
                                        .cloned()
                                        .unwrap_or_else(|| format!("Source {}", i + 1));
                                    json!([label, (c / raw_u).powi(2) * 100.0])
                                })
                                .collect();
                            item["shares"] = json!(shares);
                        }
                        _ => {}
                    }
                }
            }
            item["dimension"] = json!(dimension);
            // Resolved before this assignment updates `defs`, so `x = x + 1` points at the older x.
            let mut parents = Vec::new();
            let mut derivation = Vec::new();
            if let Some(node) = assignment {
                let mut names = Vec::new();
                let complete = refs(&node.value, &mut names, 0);
                if !complete {
                    warnings.push(format!(
                        "L{line} · {name} dependencies may be incomplete: unsupported expression."
                    ));
                }
                parents.extend(names.iter().filter_map(|n| defs.get(n).copied()));
                if literal.is_none() && complete && names.iter().all(|n| defs.contains_key(n)) {
                    let identity: HashMap<_, _> =
                        names.iter().map(|n| (n.clone(), n.clone())).collect();
                    let mut out = Vec::new();
                    if trace(&node.value, &identity, &bindings, &mut out, 0).is_some() {
                        // The root is the final substitution, not an intermediate.
                        if matches!(
                            node.value,
                            Expr::BinaryOp { .. } | Expr::FunctionCall { .. }
                        ) {
                            out.pop();
                        }
                        derivation = out;
                    }
                }
            }
            item["parents"] = json!(parents);
            item["trace"] = json!(derivation);
            if let Some(node) = assignment {
                if literal.is_none() {
                    item["substitution"] = json!(substitute(&node.value, &bindings));
                    if matches!(node.value, Expr::BinaryOp { .. }) {
                        item["dimensions"] =
                            json!(dimensional_expression(&node.value, &dimensions));
                    }
                }
                bindings.insert(name.clone(), step.display_value());
                defs.insert(name.clone(), line);
                dimensions.insert(name, dimension);
            }
            results.push(item);
        }
    }
    let seed = match uncertainty::monte_carlo_seed() {
        MonteCarloSeed::Fixed(n) => Some(n.to_string()),
        MonteCarloSeed::Random => None,
    };
    let custom_catalog = Path::new("physure.conf").is_file()
        && frozen::embedded_entries()
            .map(|entries| {
                sha256_hex(
                    &serde_json::to_vec(
                        &entries
                            .iter()
                            .map(|e| (e.kind, &e.name, &e.value))
                            .collect::<Vec<_>>(),
                    )
                    .unwrap(),
                ) != catalog_hash
            })
            .unwrap_or(true);
    let mut results = results;
    enrich(&mut results, code);
    let references = crate::workflow::references(code, &results);
    let diagnostics = diagnostics(code, &results, &references);
    json!({"openStudio":crate::workflow::studio_requested(),"publicationProfile":crate::workflow::publication_profile(),"references":references,"diagnostics":diagnostics,"crucible":crate::publication::crucible(),"ambiguous":ambiguous,"customCatalog":custom_catalog,"inputs":inputs,"results":results,"charts":charts,"warnings":warnings,
        "version":env!("CARGO_PKG_VERSION"),"commit":option_env!("PHS_BUILD_SHA"),
        "sha256":sha256_hex(code.as_bytes()),"catalog":catalog_hash,"seal":seal,
        "settings":settings,"constants":constants,"dependencies":dependencies,
        "mode":uncertainty::propagation_mode().name(),"samples":physure_core::settings::monte_carlo_samples(),"seed":seed})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivation_follows_the_ast() {
        let program = physure_script::parse_phs("a = 2 m\nb = (a * 3) + a\n").unwrap();
        let Statement::Assignment(node) = &program.statements[1] else {
            panic!("expected assignment");
        };
        let mut names = Vec::new();
        assert!(refs(&node.value, &mut names, 0));
        assert_eq!(names, ["a"]);
        let bindings = HashMap::from([("a".to_string(), "2 m".to_string())]);
        let identity = HashMap::from([("a".to_string(), "a".to_string())]);
        let mut out = Vec::new();
        assert!(trace(&node.value, &identity, &bindings, &mut out, 0).is_some());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["formula"], "(a) × (3)");
        assert_eq!(out[0]["substituted"], "(2 m) × (3)");
    }
}

fn diag(name: &str, status: &str, message: String, action: &str, line: Option<u64>) -> Value {
    let mut obj = json!({
        "name": name,
        "status": status,
        "message": message,
        "action": action
    });
    if let (Some(l), Some(map)) = (line, obj.as_object_mut()) {
        map.insert("line".to_string(), json!(l));
    }
    obj
}

fn res_f64(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

fn res_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn res_line(v: &Value) -> Option<u64> {
    v.get("line").and_then(Value::as_u64)
}

fn lookup_scalar<'a>(
    token: &str,
    by_name: &std::collections::HashMap<&str, &'a Value>,
) -> Option<(f64, Option<f64>, Option<&'a str>)> {
    if let Some(r) = by_name.get(token) {
        let val = res_f64(r, "value")?;
        return Some((val, res_f64(r, "u"), res_str(r, "unit")));
    }
    token.parse::<f64>().ok().map(|v| (v, None, None))
}

fn is_simple_subtraction(text: &str) -> bool {
    let rhs = text.split_once('=').map_or(text, |(_, r)| r).trim();
    if rhs.is_empty() || rhs.contains(['+', '*', '/', '^', '(', ')']) {
        return false;
    }
    let mut parts = rhs.split('-');
    let first = parts.next().map(str::trim).unwrap_or("");
    let second = parts.next().map(str::trim).unwrap_or("");
    !first.is_empty() && !second.is_empty() && parts.next().is_none()
}

pub(crate) fn diagnostics(code: &str, results: &[Value], references: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut by_name: std::collections::HashMap<&str, &Value> =
        std::collections::HashMap::with_capacity(results.len());
    let mut by_line: std::collections::HashMap<u64, &Value> =
        std::collections::HashMap::with_capacity(results.len());

    for r in results {
        if let Some(name) = res_str(r, "name") {
            by_name.insert(name, r);
        }
        if let Some(line) = res_line(r) {
            by_line.insert(line, r);
        }
    }

    let mut nonfinite_count = 0usize;
    let mut temp_fail = 0usize;
    let mut high_rel_u = 0usize;

    for r in results {
        let name = res_str(r, "name").unwrap_or("unnamed");
        let line = res_line(r);
        let val = res_f64(r, "value");
        let unc = res_f64(r, "u");
        let unit = res_str(r, "unit").unwrap_or("");

        // 1. Nonfinite values or invalid uncertainties
        let bad_val = val.map_or(true, |v| !v.is_finite());
        let bad_u = unc.map_or(false, |u| !u.is_finite() || u < 0.0);
        if bad_val || bad_u {
            nonfinite_count += 1;
            out.push(diag(
                "numerical_finiteness",
                "failed",
                format!("Result '{name}' has a non-finite value or invalid uncertainty."),
                "Check for division by zero, domain errors, or overflow.",
                line,
            ));
            continue;
        }
        let v = val.unwrap_or(0.0);

        // 2. Absolute temperature bounds
        let below_abs_zero = match unit {
            "K" | "degR" => v < 0.0,
            "degC" => v < -273.15,
            "degF" => v < -459.67,
            _ => false,
        };
        if below_abs_zero {
            temp_fail += 1;
            out.push(diag(
                "absolute_temperature",
                "failed",
                format!("Result '{name}' = {v:.4} {unit} is below absolute zero."),
                "Verify temperature scale, offset conversions, or model validity.",
                line,
            ));
        }

        // 3. High relative uncertainty
        if let Some(u) = unc {
            if v.abs() > 0.0 {
                let rel = u / v.abs();
                if rel >= 0.25 {
                    high_rel_u += 1;
                    out.push(diag(
                        "relative_uncertainty",
                        "inconclusive",
                        format!(
                            "Result '{name}' has high relative uncertainty ({:.1}%).",
                            rel * 100.0
                        ),
                        "Reduce dominant input uncertainties or refine measurement model.",
                        line,
                    ));
                }
            }
        }

        // 4. Dominant variance contributor
        if let Some(shares) = r.get("shares").and_then(Value::as_array) {
            if shares.len() >= 2 {
                let top = shares
                    .iter()
                    .filter_map(|s| {
                        let arr = s.as_array()?;
                        Some((arr.first()?.as_str()?, arr.get(1)?.as_f64()?))
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((label, pct)) = top {
                    if pct >= 80.0 {
                        out.push(diag(
                            "dominant_variance",
                            "inconclusive",
                            format!("Variance of '{name}' is dominated by '{label}' ({pct:.1}%)."),
                            "Focus precision improvements on the dominant uncertainty source.",
                            line,
                        ));
                    }
                }
            }
        }

        // 5. Heuristic numerical cancellation for simple exact subtraction with same units
        if let (Some(text), Some(parents)) = (
            res_str(r, "text"),
            r.get("parents").and_then(Value::as_array),
        ) {
            if parents.len() == 2 && is_simple_subtraction(text) {
                let p0 = parents
                    .first()
                    .and_then(Value::as_u64)
                    .and_then(|l| by_line.get(&l));
                let p1 = parents
                    .get(1)
                    .and_then(Value::as_u64)
                    .and_then(|l| by_line.get(&l));
                if let (Some(a), Some(b)) = (p0, p1) {
                    let ua = res_str(a, "unit").unwrap_or("");
                    let ub = res_str(b, "unit").unwrap_or("");
                    if !ua.is_empty() && ua == ub && ua == unit {
                        if let (Some(va), Some(vb)) = (res_f64(a, "value"), res_f64(b, "value")) {
                            let scale = va.abs().max(vb.abs());
                            if scale > 0.0 && (va - vb).abs() / scale < 1e-3 {
                                out.push(diag(
                                    "numerical_cancellation",
                                    "inconclusive",
                                    format!(
                                        "Heuristic: '{name}' subtracts nearly equal values in '{unit}' (ratio {:.2e}); catastrophic cancellation possible.",
                                        (va - vb).abs() / scale
                                    ),
                                    "Reformulate algebraically or measure the difference directly.",
                                    line,
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    if nonfinite_count == 0 && !results.is_empty() {
        out.push(diag(
            "numerical_finiteness",
            "verified",
            "All evaluated results and uncertainties are finite.".to_string(),
            "No action needed.",
            None,
        ));
    }
    if temp_fail == 0 && high_rel_u == 0 && results.is_empty() {
        out.push(diag(
            "results_summary",
            "untested",
            "No evaluated results were provided for diagnostics.".to_string(),
            "Run a calculation with named results.",
            None,
        ));
    }

    // 6. Explicit directives in comments
    for (idx, raw_line) in code.lines().enumerate() {
        let line_no = Some((idx + 1) as u64);
        let trimmed = raw_line.trim();
        let Some(comment) = trimmed.strip_prefix('#') else {
            continue;
        };
        let body = comment.trim();

        if let Some(rest) = body.strip_prefix("@limit:") {
            let toks: Vec<&str> = rest.split_whitespace().collect();
            if toks.len() != 4 {
                out.push(diag(
                    "directive_limit",
                    "failed",
                    "Invalid @limit syntax; expected '# @limit: variable lower upper unit'."
                        .to_string(),
                    "Provide variable name, lower bound, upper bound, and unit.",
                    line_no,
                ));
                continue;
            }
            let (var, lo_s, hi_s, req_unit) = (toks[0], toks[1], toks[2], toks[3]);
            let (Ok(lo), Ok(hi)) = (lo_s.parse::<f64>(), hi_s.parse::<f64>()) else {
                out.push(diag(
                    "directive_limit",
                    "failed",
                    format!("Non-numeric bounds in @limit for '{var}'."),
                    "Use finite numeric lower and upper bounds.",
                    line_no,
                ));
                continue;
            };
            if !lo.is_finite() || !hi.is_finite() || lo > hi {
                out.push(diag(
                    "directive_limit",
                    "failed",
                    format!("Invalid bound range [{lo}, {hi}] in @limit for '{var}'."),
                    "Ensure lower <= upper and both are finite.",
                    line_no,
                ));
                continue;
            }
            let Some(r) = by_name.get(var) else {
                out.push(diag(
                    "directive_limit",
                    "untested",
                    format!("Variable '{var}' in @limit was not found in results."),
                    "Check the variable name.",
                    line_no,
                ));
                continue;
            };
            let unit = res_str(r, "unit").unwrap_or("");
            if unit != req_unit {
                out.push(diag(
                    "directive_limit",
                    "inconclusive",
                    format!(
                        "Unit mismatch in @limit for '{var}': result has '{unit}', directive specifies '{req_unit}'."
                    ),
                    "Match display units exactly before comparing limits.",
                    line_no,
                ));
                continue;
            }
            let Some(v) = res_f64(r, "value").filter(|x| x.is_finite()) else {
                continue;
            };
            let u = res_f64(r, "u").unwrap_or(0.0).max(0.0);
            if v < lo || v > hi {
                out.push(diag(
                    "model_limit",
                    "failed",
                    format!("'{var}' = {v:.4} {unit} is outside [{lo}, {hi}] {req_unit}."),
                    "Verify model applicability or operating regime.",
                    line_no,
                ));
            } else if v - u < lo || v + u > hi {
                out.push(diag(
                    "model_limit",
                    "inconclusive",
                    format!(
                        "'{var}' = {v:.4} ± {u:.2e} {unit} overlaps boundary of [{lo}, {hi}] {req_unit}."
                    ),
                    "Reduce uncertainty or verify boundary behavior.",
                    line_no,
                ));
            } else {
                out.push(diag(
                    "model_limit",
                    "verified",
                    format!("'{var}' = {v:.4} {unit} is within [{lo}, {hi}] {req_unit}."),
                    "No action needed.",
                    line_no,
                ));
            }
        } else if let Some(rest) = body.strip_prefix("@conserve:") {
            let toks: Vec<&str> = rest.split_whitespace().collect();
            if toks.len() != 3 {
                out.push(diag(
                    "directive_conserve",
                    "failed",
                    "Invalid @conserve syntax; expected '# @conserve: a b absoluteTolerance'."
                        .to_string(),
                    "Provide two variable names and a non-negative tolerance.",
                    line_no,
                ));
                continue;
            }
            let Ok(tol) = toks[2].parse::<f64>() else {
                out.push(diag(
                    "directive_conserve",
                    "failed",
                    "Non-numeric tolerance in @conserve.".to_string(),
                    "Provide a finite non-negative tolerance.",
                    line_no,
                ));
                continue;
            };
            if !tol.is_finite() || tol < 0.0 {
                out.push(diag(
                    "directive_conserve",
                    "failed",
                    "Tolerance in @conserve must be finite and >= 0.".to_string(),
                    "Use a non-negative tolerance.",
                    line_no,
                ));
                continue;
            }
            let (Some(ra), Some(rb)) = (by_name.get(toks[0]), by_name.get(toks[1])) else {
                out.push(diag(
                    "conservation",
                    "untested",
                    format!(
                        "Variables '{}' or '{}' not found for @conserve.",
                        toks[0], toks[1]
                    ),
                    "Check variable names.",
                    line_no,
                ));
                continue;
            };
            let (ua, ub) = (
                res_str(ra, "unit").unwrap_or(""),
                res_str(rb, "unit").unwrap_or(""),
            );
            if ua != ub {
                out.push(diag(
                    "conservation",
                    "inconclusive",
                    format!("Unit mismatch in @conserve: '{ua}' vs '{ub}'."),
                    "Convert both quantities to the same display unit.",
                    line_no,
                ));
                continue;
            }
            if let (Some(va), Some(vb)) = (res_f64(ra, "value"), res_f64(rb, "value")) {
                let diff = (va - vb).abs();
                if diff <= tol {
                    out.push(diag(
                        "conservation",
                        "verified",
                        format!(
                            "|{} - {}| = {diff:.3e} {ua} <= {tol:.3e}.",
                            toks[0], toks[1]
                        ),
                        "No action needed.",
                        line_no,
                    ));
                } else {
                    out.push(diag(
                        "conservation",
                        "failed",
                        format!(
                            "|{} - {}| = {diff:.3e} {ua} exceeds {tol:.3e}.",
                            toks[0], toks[1]
                        ),
                        "Check balance equations, losses, or unit conversions.",
                        line_no,
                    ));
                }
            }
        } else if let Some(rest) = body.strip_prefix("@converge:") {
            let toks: Vec<&str> = rest.split_whitespace().collect();
            if toks.len() != 3 {
                out.push(diag(
                    "directive_converge",
                    "failed",
                    "Invalid @converge syntax; expected '# @converge: coarse medium fine'."
                        .to_string(),
                    "Provide three ordered grid/step result names.",
                    line_no,
                ));
                continue;
            }
            let (Some(rc), Some(rm), Some(rf)) = (
                by_name.get(toks[0]),
                by_name.get(toks[1]),
                by_name.get(toks[2]),
            ) else {
                out.push(diag(
                    "convergence",
                    "untested",
                    "One or more @converge variables were not found.".to_string(),
                    "Check variable names.",
                    line_no,
                ));
                continue;
            };
            let (uc, um, uf) = (
                res_str(rc, "unit").unwrap_or(""),
                res_str(rm, "unit").unwrap_or(""),
                res_str(rf, "unit").unwrap_or(""),
            );
            if uc != um || um != uf {
                out.push(diag(
                    "convergence",
                    "inconclusive",
                    format!("Unit mismatch in @converge: '{uc}', '{um}', '{uf}'."),
                    "Use identical display units across refinement levels.",
                    line_no,
                ));
                continue;
            }
            if let (Some(vc), Some(vm), Some(vf)) = (
                res_f64(rc, "value"),
                res_f64(rm, "value"),
                res_f64(rf, "value"),
            ) {
                let d1 = (vm - vc).abs();
                let d2 = (vf - vm).abs();
                if d1 == 0.0 && d2 == 0.0 {
                    out.push(diag(
                        "convergence",
                        "verified",
                        "Successive differences are zero (stationary across refinements)."
                            .to_string(),
                        "No action needed.",
                        line_no,
                    ));
                } else if d2 < d1 {
                    out.push(diag(
                        "convergence",
                        "verified",
                        format!(
                            "Refinement differences decrease (|m-c|={d1:.3e}, |f-m|={d2:.3e}, ratio={:.3}).",
                            d2 / d1
                        ),
                        "Consider an additional refinement to confirm asymptotic order.",
                        line_no,
                    ));
                } else {
                    out.push(diag(
                        "convergence",
                        "failed",
                        format!(
                            "Refinement differences do not decrease (|m-c|={d1:.3e}, |f-m|={d2:.3e})."
                        ),
                        "Check discretization stability or grid resolution.",
                        line_no,
                    ));
                }
            }
        } else if let Some(rest) = body.strip_prefix("@condition:") {
            let toks: Vec<&str> = rest.split_whitespace().collect();
            if toks.len() != 4 {
                out.push(diag(
                    "directive_condition",
                    "failed",
                    "Invalid @condition syntax; expected '# @condition: a b c d'.".to_string(),
                    "Provide four entries for the 2x2 matrix [[a,b],[c,d]].",
                    line_no,
                ));
                continue;
            }
            let vals: Option<Vec<f64>> = toks
                .iter()
                .map(|t| {
                    lookup_scalar(t, &by_name)
                        .map(|(v, _, _)| v)
                        .filter(|v| v.is_finite())
                })
                .collect();
            let Some(m) = vals else {
                out.push(diag(
                    "conditioning",
                    "untested",
                    "Could not resolve all four finite entries for @condition.".to_string(),
                    "Check variable names or numeric literals.",
                    line_no,
                ));
                continue;
            };
            let (a, b, c, d) = (m[0], m[1], m[2], m[3]);
            let norm_a = (a.abs() + b.abs()).max(c.abs() + d.abs());
            let det = a * d - b * c;
            if norm_a == 0.0 || det.abs() <= 1e-15 * norm_a * norm_a {
                out.push(diag(
                    "conditioning",
                    "failed",
                    "2x2 matrix is singular or numerically rank-deficient (∞-norm).".to_string(),
                    "Check for linearly dependent equations or scaling.",
                    line_no,
                ));
            } else {
                let norm_inv = (d.abs() + b.abs()).max(c.abs() + a.abs()) / det.abs();
                let kappa = norm_a * norm_inv;
                let (status, action) = if kappa > 1e6 {
                    (
                        "failed",
                        "Rescale variables or regularize the linear system.",
                    )
                } else if kappa > 1e3 {
                    (
                        "inconclusive",
                        "Monitor sensitivity to input perturbations.",
                    )
                } else {
                    ("verified", "No action needed.")
                };
                out.push(diag(
                    "conditioning",
                    status,
                    format!("2x2 ∞-norm condition number κ_∞ = {kappa:.3e}."),
                    action,
                    line_no,
                ));
            }
        } else if let Some(rest) = body.strip_prefix("@residuals:") {
            let toks: Vec<&str> = rest.split_whitespace().collect();
            if toks.len() < 3 {
                out.push(diag(
                    "directive_residuals",
                    "failed",
                    "Invalid @residuals syntax; provide at least 3 residual values.".to_string(),
                    "List at least three ordered residual names or numbers.",
                    line_no,
                ));
                continue;
            }
            let vals: Option<Vec<f64>> = toks
                .iter()
                .map(|t| {
                    lookup_scalar(t, &by_name)
                        .map(|(v, _, _)| v)
                        .filter(|v| v.is_finite())
                })
                .collect();
            let Some(xs) = vals else {
                out.push(diag(
                    "residual_autocorrelation",
                    "untested",
                    "Could not resolve all finite entries for @residuals.".to_string(),
                    "Check residual variable names or numeric literals.",
                    line_no,
                ));
                continue;
            };
            let n = xs.len() as f64;
            let mean = xs.iter().sum::<f64>() / n;
            let denom: f64 = xs.iter().map(|x| (x - mean).powi(2)).sum();
            if denom == 0.0 {
                out.push(diag(
                    "residual_autocorrelation",
                    "inconclusive",
                    "Residuals have zero variance; lag-1 autocorrelation is undefined.".to_string(),
                    "Verify residual inputs.",
                    line_no,
                ));
            } else {
                let num: f64 = xs.windows(2).map(|w| (w[0] - mean) * (w[1] - mean)).sum();
                let r1 = num / denom;
                let (status, action) = if r1.abs() > 0.5 {
                    (
                        "failed",
                        "Investigate systematic model bias or missing physics.",
                    )
                } else if r1.abs() > 0.3 {
                    (
                        "inconclusive",
                        "Collect more points to check for residual structure.",
                    )
                } else {
                    ("verified", "No action needed.")
                };
                out.push(diag(
                    "residual_autocorrelation",
                    status,
                    format!(
                        "Lag-1 residual autocorrelation r1 = {r1:.3} (n = {}).",
                        xs.len()
                    ),
                    action,
                    line_no,
                ));
            }
        }
    }

    // 7. Reference checks summary
    if references.is_empty() {
        out.push(diag(
            "reference_checks",
            "untested",
            "No reference checks were supplied.".to_string(),
            "Add benchmark or literature reference checks to validate results.",
            None,
        ));
    } else {
        let mut passed = 0usize;
        let mut failed = 0usize;
        for rf in references {
            let ok = rf.get("passed").and_then(Value::as_bool).or_else(|| {
                rf.get("status")
                    .and_then(Value::as_str)
                    .map(|s| s == "passed" || s == "verified")
            });
            match ok {
                Some(true) => passed += 1,
                Some(false) => failed += 1,
                None => {}
            }
        }
        let (status, action) = if failed > 0 {
            (
                "failed",
                "Review discrepancies against failed reference checks.",
            )
        } else if passed == references.len() {
            ("verified", "No action needed.")
        } else {
            (
                "inconclusive",
                "Ensure all reference checks report pass/fail status.",
            )
        };
        out.push(diag(
            "reference_checks",
            status,
            format!(
                "Reference checks: {passed} passed, {failed} failed (total {}).",
                references.len()
            ),
            action,
            None,
        ));
    }

    out
}

const MAX_ENRICH_DEPTH: usize = 24;
const MAX_ENRICH_NODES: usize = 64;
const MAX_FORMULA_LEN: usize = 256;
const MAX_DEV_ITEMS: usize = 32;
const ROOT_REL_TOL: f64 = 1e-6;
const ROOT_ABS_TOL: f64 = 1e-9;

#[derive(Clone, Debug, PartialEq, Eq)]
struct UnitMap(BTreeMap<String, i32>);

impl UnitMap {
    fn dimensionless() -> Self {
        Self(BTreeMap::new())
    }

    fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.is_empty() || s == "1" || s == "dimensionless" {
            return Some(Self::dimensionless());
        }
        // Reject complex parenthesized or non-standard unit strings we cannot safely algebraize.
        if s.contains('(') || s.contains(')') || s.contains('+') || s.contains('→') {
            return None;
        }
        let mut map = BTreeMap::new();
        let mut parts = s.split('/');
        let num = parts.next()?;
        let den = parts.next();
        if parts.next().is_some() {
            return None;
        }
        Self::accumulate(num, 1, &mut map)?;
        if let Some(d) = den {
            Self::accumulate(d, -1, &mut map)?;
        }
        map.retain(|_, v| *v != 0);
        Some(Self(map))
    }

    fn accumulate(segment: &str, sign: i32, map: &mut BTreeMap<String, i32>) -> Option<()> {
        for tok in segment.split(|c| c == '*' || c == '·' || c == ' ') {
            let t = tok.trim();
            if t.is_empty() || t == "1" {
                continue;
            }
            let (base, exp) = if let Some((b, e)) = t.split_once('^') {
                (b.trim(), e.trim().parse::<i32>().ok()?)
            } else {
                (t, 1)
            };
            if base.is_empty()
                || !base
                    .chars()
                    .all(|c| c.is_alphabetic() || c == '°' || c == 'µ' || c == 'Ω' || c == '_')
            {
                return None;
            }
            *map.entry(base.to_string()).or_insert(0) += sign * exp;
        }
        Some(())
    }

    fn is_dimensionless(&self) -> bool {
        self.0.is_empty()
    }

    fn is_deg(&self) -> bool {
        self.0.len() == 1 && self.0.get("deg") == Some(&1)
    }

    fn is_rad(&self) -> bool {
        self.0.len() == 1 && self.0.get("rad") == Some(&1)
    }

    fn mul(&self, other: &Self) -> Self {
        let mut out = self.0.clone();
        for (k, v) in &other.0 {
            *out.entry(k.clone()).or_insert(0) += *v;
        }
        out.retain(|_, v| *v != 0);
        Self(out)
    }

    fn div(&self, other: &Self) -> Self {
        let mut out = self.0.clone();
        for (k, v) in &other.0 {
            *out.entry(k.clone()).or_insert(0) -= *v;
        }
        out.retain(|_, v| *v != 0);
        Self(out)
    }

    fn pow_int(&self, n: i32) -> Option<Self> {
        if n == 0 {
            return Some(Self::dimensionless());
        }
        let mut out = BTreeMap::new();
        for (k, v) in &self.0 {
            out.insert(k.clone(), v.checked_mul(n)?);
        }
        out.retain(|_, v| *v != 0);
        Some(Self(out))
    }

    fn sqrt(&self) -> Option<Self> {
        let mut out = BTreeMap::new();
        for (k, v) in &self.0 {
            if v % 2 != 0 {
                return None;
            }
            out.insert(k.clone(), v / 2);
        }
        out.retain(|_, v| *v != 0);
        Some(Self(out))
    }

    fn format(&self) -> String {
        if self.0.is_empty() {
            return String::new();
        }
        let mut num = Vec::new();
        let mut den = Vec::new();
        for (k, &v) in &self.0 {
            if v > 0 {
                if v == 1 {
                    num.push(k.clone());
                } else {
                    num.push(format!("{k}^{v}"));
                }
            } else if v < 0 {
                let p = -v;
                if p == 1 {
                    den.push(k.clone());
                } else {
                    den.push(format!("{k}^{p}"));
                }
            }
        }
        match (num.is_empty(), den.is_empty()) {
            (true, true) => String::new(),
            (false, true) => num.join("·"),
            (true, false) => format!("1/{}", den.join("·")),
            (false, false) => format!("{}/{}", num.join("·"), den.join("·")),
        }
    }
}

#[derive(Clone, Debug)]
struct RecordedVar {
    name: String,
    value: f64,
    unit: UnitMap,
}

#[derive(Clone, Debug)]
struct EvalVal {
    value: f64,
    unit: UnitMap,
}

#[derive(Clone, Debug)]
enum Sym {
    Const(f64),
    Var(String),
    Neg(Box<Sym>),
    Add(Box<Sym>, Box<Sym>),
    Sub(Box<Sym>, Box<Sym>),
    Mul(Box<Sym>, Box<Sym>),
    Div(Box<Sym>, Box<Sym>),
    Pow(Box<Sym>, Box<Sym>),
    Call(String, Box<Sym>),
}

impl Sym {
    fn is_zero(&self) -> bool {
        matches!(self, Sym::Const(v) if *v == 0.0)
    }

    fn is_one(&self) -> bool {
        matches!(self, Sym::Const(v) if *v == 1.0)
    }

    fn simplify(self) -> Self {
        match self {
            Sym::Const(v) => Sym::Const(if v == 0.0 { 0.0 } else { v }),
            Sym::Var(s) => Sym::Var(s),
            Sym::Neg(inner) => match inner.simplify() {
                Sym::Const(v) => Sym::Const(if v == 0.0 { 0.0 } else { -v }),
                Sym::Neg(x) => *x,
                other => Sym::Neg(Box::new(other)),
            },
            Sym::Add(a, b) => {
                let (a, b) = (a.simplify(), b.simplify());
                if a.is_zero() {
                    b
                } else if b.is_zero() {
                    a
                } else if let (Sym::Const(x), Sym::Const(y)) = (&a, &b) {
                    Sym::Const(x + y)
                } else {
                    Sym::Add(Box::new(a), Box::new(b))
                }
            }
            Sym::Sub(a, b) => {
                let (a, b) = (a.simplify(), b.simplify());
                if b.is_zero() {
                    a
                } else if a.is_zero() {
                    Sym::Neg(Box::new(b)).simplify()
                } else if let (Sym::Const(x), Sym::Const(y)) = (&a, &b) {
                    Sym::Const(x - y)
                } else {
                    Sym::Sub(Box::new(a), Box::new(b))
                }
            }
            Sym::Mul(a, b) => {
                let (a, b) = (a.simplify(), b.simplify());
                if a.is_zero() || b.is_zero() {
                    Sym::Const(0.0)
                } else if a.is_one() {
                    b
                } else if b.is_one() {
                    a
                } else if let (Sym::Const(x), Sym::Const(y)) = (&a, &b) {
                    Sym::Const(x * y)
                } else {
                    Sym::Mul(Box::new(a), Box::new(b))
                }
            }
            Sym::Div(a, b) => {
                let (a, b) = (a.simplify(), b.simplify());
                if a.is_zero() {
                    Sym::Const(0.0)
                } else if b.is_one() {
                    a
                } else if let (Sym::Const(x), Sym::Const(y)) = (&a, &b) {
                    if *y != 0.0 {
                        Sym::Const(x / y)
                    } else {
                        Sym::Div(Box::new(a), Box::new(b))
                    }
                } else {
                    Sym::Div(Box::new(a), Box::new(b))
                }
            }
            Sym::Pow(a, b) => {
                let (a, b) = (a.simplify(), b.simplify());
                if b.is_zero() {
                    Sym::Const(1.0)
                } else if b.is_one() {
                    a
                } else if a.is_zero() {
                    Sym::Const(0.0)
                } else if a.is_one() {
                    Sym::Const(1.0)
                } else if let (Sym::Const(x), Sym::Const(y)) = (&a, &b) {
                    Sym::Const(x.powf(*y))
                } else {
                    Sym::Pow(Box::new(a), Box::new(b))
                }
            }
            Sym::Call(name, arg) => Sym::Call(name, Box::new(arg.simplify())),
        }
    }

    fn pretty(&self) -> String {
        match self {
            Sym::Const(v) => format_num(*v),
            Sym::Var(s) => s.clone(),
            Sym::Neg(inner) => match inner.as_ref() {
                Sym::Var(_) | Sym::Const(_) | Sym::Call(_, _) => format!("−{}", inner.pretty()),
                _ => format!("−({})", inner.pretty()),
            },
            Sym::Add(a, b) => format!("{} + {}", a.pretty(), b.pretty()),
            Sym::Sub(a, b) => {
                let rhs = match b.as_ref() {
                    Sym::Add(_, _) | Sym::Sub(_, _) => format!("({})", b.pretty()),
                    _ => b.pretty(),
                };
                format!("{} − {rhs}", a.pretty())
            }
            Sym::Mul(a, b) => format!("{} × {}", wrap_add(a), wrap_add(b)),
            Sym::Div(a, b) => {
                let rhs = match b.as_ref() {
                    Sym::Add(_, _) | Sym::Sub(_, _) | Sym::Mul(_, _) | Sym::Div(_, _) => {
                        format!("({})", b.pretty())
                    }
                    _ => b.pretty(),
                };
                format!("{} / {rhs}", wrap_add(a))
            }
            Sym::Pow(a, b) => {
                let lhs = match a.as_ref() {
                    Sym::Var(_) | Sym::Const(_) | Sym::Call(_, _) => a.pretty(),
                    _ => format!("({})", a.pretty()),
                };
                let rhs = match b.as_ref() {
                    Sym::Var(_) | Sym::Const(_) | Sym::Call(_, _) => b.pretty(),
                    _ => format!("({})", b.pretty()),
                };
                format!("{lhs}^{rhs}")
            }
            Sym::Call(name, arg) => format!("{name}({})", arg.pretty()),
        }
    }
}

fn wrap_add(s: &Sym) -> String {
    match s {
        Sym::Add(_, _) | Sym::Sub(_, _) => format!("({})", s.pretty()),
        _ => s.pretty(),
    }
}

fn format_num(v: f64) -> String {
    if v == v.round() && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else if v != 0.0 && v.abs() < 1e-6 {
        format!("{v:e}")
    } else {
        format!("{v:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn expr_to_sym(expr: &Expr, depth: usize, nodes: &mut usize) -> Option<Sym> {
    if depth > MAX_ENRICH_DEPTH || *nodes >= MAX_ENRICH_NODES {
        return None;
    }
    *nodes += 1;
    match expr {
        Expr::Quantity(q)
            if q.uncertainty.is_none() && q.unit.as_deref().unwrap_or("").trim().is_empty() =>
        {
            if !q.magnitude.is_finite() {
                return None;
            }
            Some(Sym::Const(q.magnitude))
        }
        Expr::Identifier(name) => Some(Sym::Var(name.clone())),
        Expr::BinaryOp { left, op, right } => {
            let l = Box::new(expr_to_sym(left, depth + 1, nodes)?);
            let r = Box::new(expr_to_sym(right, depth + 1, nodes)?);
            match op {
                BinaryOp::Add => Some(Sym::Add(l, r)),
                BinaryOp::Sub => Some(Sym::Sub(l, r)),
                BinaryOp::Mul => Some(Sym::Mul(l, r)),
                BinaryOp::Div => Some(Sym::Div(l, r)),
                BinaryOp::Pow => Some(Sym::Pow(l, r)),
                _ => None,
            }
        }
        Expr::FunctionCall { name, args, kwargs }
            if kwargs.is_empty()
                && args.len() == 1
                && matches!(name.as_str(), "sin" | "cos" | "sqrt") =>
        {
            let a = Box::new(expr_to_sym(&args[0], depth + 1, nodes)?);
            Some(Sym::Call(name.clone(), a))
        }
        _ => None,
    }
}

fn eval_expr(
    expr: &Expr,
    env: &HashMap<String, RecordedVar>,
    dev: &mut Vec<Value>,
    depth: usize,
    nodes: &mut usize,
) -> Option<EvalVal> {
    if depth > MAX_ENRICH_DEPTH || *nodes >= MAX_ENRICH_NODES {
        return None;
    }
    *nodes += 1;
    let res = match expr {
        Expr::Quantity(q)
            if q.uncertainty.is_none() && q.unit.as_deref().unwrap_or("").trim().is_empty() =>
        {
            if !q.magnitude.is_finite() {
                return None;
            }
            return Some(EvalVal {
                value: q.magnitude,
                unit: UnitMap::dimensionless(),
            });
        }
        Expr::Identifier(name) => {
            let rec = env.get(name)?;
            return Some(EvalVal {
                value: rec.value,
                unit: rec.unit.clone(),
            });
        }
        Expr::BinaryOp { left, op, right } => {
            let lv = eval_expr(left, env, dev, depth + 1, nodes)?;
            let rv = eval_expr(right, env, dev, depth + 1, nodes)?;
            match op {
                BinaryOp::Add => {
                    if lv.unit != rv.unit {
                        return None;
                    }
                    EvalVal {
                        value: lv.value + rv.value,
                        unit: lv.unit,
                    }
                }
                BinaryOp::Sub => {
                    if lv.unit != rv.unit {
                        return None;
                    }
                    EvalVal {
                        value: lv.value - rv.value,
                        unit: lv.unit,
                    }
                }
                BinaryOp::Mul => EvalVal {
                    value: lv.value * rv.value,
                    unit: lv.unit.mul(&rv.unit),
                },
                BinaryOp::Div => {
                    if rv.value == 0.0 {
                        return None;
                    }
                    EvalVal {
                        value: lv.value / rv.value,
                        unit: lv.unit.div(&rv.unit),
                    }
                }
                BinaryOp::Pow => {
                    if !rv.unit.is_dimensionless() {
                        return None;
                    }
                    let unit = if lv.unit.is_dimensionless() {
                        UnitMap::dimensionless()
                    } else if (rv.value - rv.value.round()).abs() <= 1e-12 {
                        lv.unit.pow_int(rv.value.round() as i32)?
                    } else if (rv.value - 0.5).abs() <= 1e-12 {
                        lv.unit.sqrt()?
                    } else {
                        return None;
                    };
                    EvalVal {
                        value: lv.value.powf(rv.value),
                        unit,
                    }
                }
                _ => return None,
            }
        }
        Expr::FunctionCall { name, args, kwargs } if kwargs.is_empty() && args.len() == 1 => {
            let av = eval_expr(&args[0], env, dev, depth + 1, nodes)?;
            match name.as_str() {
                "sin" => {
                    let rad = angle_to_rad(av.value, &av.unit)?;
                    EvalVal {
                        value: rad.sin(),
                        unit: UnitMap::dimensionless(),
                    }
                }
                "cos" => {
                    let rad = angle_to_rad(av.value, &av.unit)?;
                    EvalVal {
                        value: rad.cos(),
                        unit: UnitMap::dimensionless(),
                    }
                }
                "sqrt" => {
                    if av.value < 0.0 {
                        return None;
                    }
                    EvalVal {
                        value: av.value.sqrt(),
                        unit: av.unit.sqrt()?,
                    }
                }
                _ => return None,
            }
        }
        _ => return None,
    };

    if !res.value.is_finite() {
        return None;
    }

    if depth > 0 && dev.len() < MAX_DEV_ITEMS {
        let mut sym_nodes = 0;
        let formula = expr_to_sym(expr, 0, &mut sym_nodes)?.simplify().pretty();
        if formula.len() <= MAX_FORMULA_LEN {
            dev.push(json!({
                "formula": formula,
                "value": res.value,
                "unit": res.unit.format(),
            }));
        }
    }
    Some(res)
}

fn angle_to_rad(val: f64, unit: &UnitMap) -> Option<f64> {
    if unit.is_dimensionless() || unit.is_rad() {
        Some(val)
    } else if unit.is_deg() {
        Some(val * std::f64::consts::PI / 180.0)
    } else {
        None
    }
}

fn diff_expr(
    expr: &Expr,
    var: &str,
    env: &HashMap<String, RecordedVar>,
    depth: usize,
    nodes: &mut usize,
) -> Option<(Sym, EvalVal, f64)> {
    if depth > MAX_ENRICH_DEPTH || *nodes >= MAX_ENRICH_NODES {
        return None;
    }
    *nodes += 1;
    match expr {
        Expr::Quantity(q)
            if q.uncertainty.is_none() && q.unit.as_deref().unwrap_or("").trim().is_empty() =>
        {
            if !q.magnitude.is_finite() {
                return None;
            }
            Some((
                Sym::Const(0.0),
                EvalVal {
                    value: q.magnitude,
                    unit: UnitMap::dimensionless(),
                },
                0.0,
            ))
        }
        Expr::Identifier(name) => {
            let rec = env.get(name)?;
            let d = if name == var { 1.0 } else { 0.0 };
            Some((
                Sym::Const(d),
                EvalVal {
                    value: rec.value,
                    unit: rec.unit.clone(),
                },
                d,
            ))
        }
        Expr::BinaryOp { left, op, right } => {
            let (dl_sym, lv, dl_val) = diff_expr(left, var, env, depth + 1, nodes)?;
            let (dr_sym, rv, dr_val) = diff_expr(right, var, env, depth + 1, nodes)?;
            let mut sn = 0;
            let l_sym = expr_to_sym(left, 0, &mut sn)?;
            let r_sym = expr_to_sym(right, 0, &mut sn)?;
            let (sym, val, dval) = match op {
                BinaryOp::Add => {
                    if lv.unit != rv.unit {
                        return None;
                    }
                    (
                        Sym::Add(Box::new(dl_sym), Box::new(dr_sym)),
                        EvalVal {
                            value: lv.value + rv.value,
                            unit: lv.unit,
                        },
                        dl_val + dr_val,
                    )
                }
                BinaryOp::Sub => {
                    if lv.unit != rv.unit {
                        return None;
                    }
                    (
                        Sym::Sub(Box::new(dl_sym), Box::new(dr_sym)),
                        EvalVal {
                            value: lv.value - rv.value,
                            unit: lv.unit,
                        },
                        dl_val - dr_val,
                    )
                }
                BinaryOp::Mul => (
                    Sym::Add(
                        Box::new(Sym::Mul(Box::new(dl_sym), Box::new(r_sym))),
                        Box::new(Sym::Mul(Box::new(l_sym), Box::new(dr_sym))),
                    ),
                    EvalVal {
                        value: lv.value * rv.value,
                        unit: lv.unit.mul(&rv.unit),
                    },
                    dl_val * rv.value + lv.value * dr_val,
                ),
                BinaryOp::Div => {
                    if rv.value == 0.0 {
                        return None;
                    }
                    let num = Sym::Sub(
                        Box::new(Sym::Mul(Box::new(dl_sym), Box::new(r_sym.clone()))),
                        Box::new(Sym::Mul(Box::new(l_sym), Box::new(dr_sym))),
                    );
                    let den = Sym::Pow(Box::new(r_sym), Box::new(Sym::Const(2.0)));
                    (
                        Sym::Div(Box::new(num), Box::new(den)),
                        EvalVal {
                            value: lv.value / rv.value,
                            unit: lv.unit.div(&rv.unit),
                        },
                        (dl_val * rv.value - lv.value * dr_val) / (rv.value * rv.value),
                    )
                }
                BinaryOp::Pow => {
                    if !rv.unit.is_dimensionless() {
                        return None;
                    }
                    let unit = if lv.unit.is_dimensionless() {
                        UnitMap::dimensionless()
                    } else if (rv.value - rv.value.round()).abs() <= 1e-12 {
                        lv.unit.pow_int(rv.value.round() as i32)?
                    } else if (rv.value - 0.5).abs() <= 1e-12 {
                        lv.unit.sqrt()?
                    } else {
                        return None;
                    };
                    let val_pow = lv.value.powf(rv.value);
                    // Constant exponent power rule vs general exponential rule
                    if dr_val == 0.0 && dr_sym.is_zero() {
                        let sym = Sym::Mul(
                            Box::new(Sym::Mul(
                                Box::new(r_sym),
                                Box::new(Sym::Pow(
                                    Box::new(l_sym),
                                    Box::new(Sym::Const(rv.value - 1.0)),
                                )),
                            )),
                            Box::new(dl_sym),
                        );
                        let dval = if rv.value == 0.0 {
                            0.0
                        } else {
                            rv.value * lv.value.powf(rv.value - 1.0) * dl_val
                        };
                        (
                            sym,
                            EvalVal {
                                value: val_pow,
                                unit,
                            },
                            dval,
                        )
                    } else {
                        if lv.value <= 0.0 {
                            return None;
                        }
                        let term1 = Sym::Mul(
                            Box::new(Sym::Div(Box::new(r_sym.clone()), Box::new(l_sym.clone()))),
                            Box::new(dl_sym),
                        );
                        let term2 = Sym::Mul(
                            Box::new(Sym::Call("ln".into(), Box::new(l_sym.clone()))),
                            Box::new(dr_sym),
                        );
                        let sym = Sym::Mul(
                            Box::new(Sym::Pow(Box::new(l_sym), Box::new(r_sym))),
                            Box::new(Sym::Add(Box::new(term1), Box::new(term2))),
                        );
                        let dval =
                            val_pow * (rv.value / lv.value * dl_val + lv.value.ln() * dr_val);
                        (
                            sym,
                            EvalVal {
                                value: val_pow,
                                unit,
                            },
                            dval,
                        )
                    }
                }
                _ => return None,
            };
            if !val.value.is_finite() || !dval.is_finite() {
                return None;
            }
            Some((sym.simplify(), val, dval))
        }
        Expr::FunctionCall { name, args, kwargs } if kwargs.is_empty() && args.len() == 1 => {
            let (da_sym, av, da_val) = diff_expr(&args[0], var, env, depth + 1, nodes)?;
            let mut sn = 0;
            let a_sym = expr_to_sym(&args[0], 0, &mut sn)?;
            let (sym, val, dval) = match name.as_str() {
                "sin" => {
                    let rad = angle_to_rad(av.value, &av.unit)?;
                    let scale = if av.unit.is_deg() {
                        std::f64::consts::PI / 180.0
                    } else {
                        1.0
                    };
                    let mut outer = Sym::Call("cos".into(), Box::new(a_sym));
                    if av.unit.is_deg() {
                        outer = Sym::Mul(Box::new(Sym::Var("π/180".into())), Box::new(outer));
                    }
                    (
                        Sym::Mul(Box::new(outer), Box::new(da_sym)),
                        EvalVal {
                            value: rad.sin(),
                            unit: UnitMap::dimensionless(),
                        },
                        rad.cos() * scale * da_val,
                    )
                }
                "cos" => {
                    let rad = angle_to_rad(av.value, &av.unit)?;
                    let scale = if av.unit.is_deg() {
                        std::f64::consts::PI / 180.0
                    } else {
                        1.0
                    };
                    let mut outer = Sym::Neg(Box::new(Sym::Call("sin".into(), Box::new(a_sym))));
                    if av.unit.is_deg() {
                        outer = Sym::Mul(Box::new(Sym::Var("π/180".into())), Box::new(outer));
                    }
                    (
                        Sym::Mul(Box::new(outer), Box::new(da_sym)),
                        EvalVal {
                            value: rad.cos(),
                            unit: UnitMap::dimensionless(),
                        },
                        -rad.sin() * scale * da_val,
                    )
                }
                "sqrt" => {
                    if av.value <= 0.0 {
                        return None;
                    }
                    let root = av.value.sqrt();
                    let den = Sym::Mul(
                        Box::new(Sym::Const(2.0)),
                        Box::new(Sym::Call("sqrt".into(), Box::new(a_sym))),
                    );
                    (
                        Sym::Div(Box::new(da_sym), Box::new(den)),
                        EvalVal {
                            value: root,
                            unit: av.unit.sqrt()?,
                        },
                        da_val / (2.0 * root),
                    )
                }
                _ => return None,
            };
            if !val.value.is_finite() || !dval.is_finite() {
                return None;
            }
            Some((sym.simplify(), val, dval))
        }
        _ => None,
    }
}

fn propagation_formula(target: &str, inputs: &[String]) -> Option<String> {
    if inputs.is_empty() {
        return None;
    }
    let var_terms: Vec<String> = inputs
        .iter()
        .map(|x| format!("(∂{target}/∂{x} · u({x}))²"))
        .collect();
    let mut cov_terms = Vec::new();
    for i in 0..inputs.len() {
        for j in (i + 1)..inputs.len() {
            cov_terms.push(format!(
                "2·(∂{target}/∂{})·(∂{target}/∂{})·cov({}, {})",
                inputs[i], inputs[j], inputs[i], inputs[j]
            ));
        }
    }
    let body = if cov_terms.is_empty() {
        var_terms.join(" + ")
    } else {
        format!("{} + {}", var_terms.join(" + "), cov_terms.join(" + "))
    };
    let text = format!("u_c({target}) = sqrt({body})");
    if text.len() <= MAX_FORMULA_LEN * 2 {
        Some(text)
    } else {
        Some(format!(
            "u_c({target}) = sqrt(Σ_i (∂{target}/∂x_i · u(x_i))² + 2·Σ_{{i<j}} (∂{target}/∂x_i)·(∂{target}/∂x_j)·cov(x_i, x_j))"
        ))
    }
}

pub(crate) fn enrich(results: &mut [Value], code: &str) {
    let Ok(program) = physure_script::parse_phs(code) else {
        return;
    };

    let mut assignments_by_line: HashMap<u64, Expr> = HashMap::new();
    for (stmt, ln) in program.statements.into_iter().zip(program.lines) {
        if let Statement::Assignment(a) = stmt {
            assignments_by_line.insert(ln as u64, a.value);
        }
    }

    let mut by_line: HashMap<u64, RecordedVar> = HashMap::new();

    for r in results.iter_mut() {
        let Some(name) = r.get("name").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        let Some(line) = r.get("line").and_then(Value::as_u64) else {
            continue;
        };
        let recorded_val = r.get("value").and_then(Value::as_f64);
        let unit_str = r
            .get("unit")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let expr = assignments_by_line.remove(&line);

        // Build environment strictly from recorded earlier-line parents (no stale reassigned facts).
        let parent_lines: Vec<u64> = r
            .get("parents")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();

        if let (Some(expr), Some(expected_val)) = (expr, recorded_val) {
            if expected_val.is_finite() && !parent_lines.is_empty() {
                let mut env: HashMap<String, RecordedVar> = HashMap::new();
                let mut ordered_inputs: Vec<String> = Vec::new();
                let mut env_ok = true;
                for pl in &parent_lines {
                    if *pl >= line {
                        env_ok = false;
                        break;
                    }
                    if let Some(rec) = by_line.get(pl) {
                        if !env.contains_key(&rec.name) {
                            ordered_inputs.push(rec.name.clone());
                            env.insert(rec.name.clone(), rec.clone());
                        }
                    } else {
                        env_ok = false;
                        break;
                    }
                }

                if env_ok {
                    let mut dev = Vec::new();
                    let mut eval_nodes = 0;
                    if let Some(root) = eval_expr(&expr, &env, &mut dev, 0, &mut eval_nodes) {
                        let tol = ROOT_ABS_TOL.max(ROOT_REL_TOL * expected_val.abs());
                        let unit_matches = UnitMap::parse(&unit_str)
                            .map(|u| u == root.unit)
                            .unwrap_or(false);
                        if (root.value - expected_val).abs() <= tol && unit_matches {
                            if !dev.is_empty() {
                                r["development"] = json!(dev);
                            }

                            let mut partials = Vec::new();
                            let mut partials_ok = true;
                            for inp in &ordered_inputs {
                                let mut d_nodes = 0;
                                if let Some((sym, _, dval)) =
                                    diff_expr(&expr, inp, &env, 0, &mut d_nodes)
                                {
                                    let formula = sym.simplify().pretty();
                                    let Some(in_rec) = env.get(inp) else {
                                        partials_ok = false;
                                        break;
                                    };
                                    if formula.len() > MAX_FORMULA_LEN || !dval.is_finite() {
                                        partials_ok = false;
                                        break;
                                    }
                                    let p_unit = root.unit.div(&in_rec.unit).format();
                                    partials.push(json!({
                                        "input": inp,
                                        "formula": formula,
                                        "value": dval,
                                        "unit": p_unit,
                                    }));
                                } else {
                                    partials_ok = false;
                                    break;
                                }
                            }

                            if partials_ok && !partials.is_empty() {
                                r["partials"] = json!(partials);
                                if let Some(prop) = propagation_formula(&name, &ordered_inputs) {
                                    r["propagation"] = json!(prop);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Record this line's completed value AFTER processing so reassignments never leak forward.
        if let (Some(val), Some(unit)) = (recorded_val, UnitMap::parse(&unit_str)) {
            if val.is_finite() {
                by_line.insert(
                    line,
                    RecordedVar {
                        name,
                        value: val,
                        unit,
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod enrich_tests {
    use super::*;

    fn mk_res(
        line: u64,
        name: &str,
        value: f64,
        u: f64,
        unit: &str,
        parents: &[u64],
        dimension: &str,
    ) -> Value {
        json!({
            "line": line,
            "name": name,
            "value": value,
            "u": u,
            "unit": unit,
            "text": format!("{value} {unit}").trim().to_string(),
            "trace": [],
            "parents": parents,
            "dimension": dimension,
        })
    }

    #[test]
    fn enrich_kinetic_energy_development_partials_and_propagation() {
        let code = "mass = 2 kg\nv = 3 m/s\nE = 0.5 * mass * v^2";
        let mut results = vec![
            mk_res(1, "mass", 2.0, 0.1, "kg", &[], "M"),
            mk_res(2, "v", 3.0, 0.2, "m/s", &[], "L/T"),
            mk_res(3, "E", 9.0, 1.3, "kg·m^2/s^2", &[1, 2], "M·L^2/T^2"),
        ];
        enrich(&mut results, code);
        let e = &results[2];
        assert!(e["development"].as_array().is_some_and(|a| !a.is_empty()));
        let partials = e["partials"].as_array().expect("partials");
        assert_eq!(partials.len(), 2);
        assert_eq!(partials[0]["input"], "mass");
        assert!((partials[0]["value"].as_f64().unwrap() - 4.5).abs() < 1e-9);
        assert_eq!(partials[0]["unit"], "m^2/s^2");
        assert_eq!(partials[1]["input"], "v");
        assert!((partials[1]["value"].as_f64().unwrap() - 6.0).abs() < 1e-9);
        assert_eq!(partials[1]["unit"], "kg·m/s");
        let prop = e["propagation"].as_str().expect("propagation");
        assert!(prop.contains("cov(mass, v)"));
    }

    #[test]
    fn enrich_deg_trig_and_sqrt() {
        let code = "theta = 30 deg\ns = sin(theta)\ny = sqrt(s)";
        let s_val = (30.0_f64 * std::f64::consts::PI / 180.0).sin();
        let y_val = s_val.sqrt();
        let mut results = vec![
            mk_res(1, "theta", 30.0, 0.5, "deg", &[], "1"),
            mk_res(2, "s", s_val, 0.01, "", &[1], "1"),
            mk_res(3, "y", y_val, 0.01, "", &[2], "1"),
        ];
        enrich(&mut results, code);
        let p_s = results[1]["partials"].as_array().expect("sin partials");
        let expected_ds =
            (30.0_f64 * std::f64::consts::PI / 180.0).cos() * std::f64::consts::PI / 180.0;
        assert!((p_s[0]["value"].as_f64().unwrap() - expected_ds).abs() < 1e-9);
        assert_eq!(p_s[0]["unit"], "1/deg");

        let p_y = results[2]["partials"].as_array().expect("sqrt partials");
        let expected_dy = 1.0 / (2.0 * y_val);
        assert!((p_y[0]["value"].as_f64().unwrap() - expected_dy).abs() < 1e-9);
    }

    #[test]
    fn enrich_reassignment_uses_earlier_line_no_stale_facts() {
        let code = "x = 2 m\nx = x + x\ny = x * 3";
        let mut results = vec![
            mk_res(1, "x", 2.0, 0.1, "m", &[], "L"),
            mk_res(2, "x", 4.0, 0.2, "m", &[1], "L"),
            mk_res(3, "y", 12.0, 0.6, "m", &[2], "L"),
        ];
        enrich(&mut results, code);
        let p2 = results[1]["partials"]
            .as_array()
            .expect("reassigned x partials");
        assert!((p2[0]["value"].as_f64().unwrap() - 2.0).abs() < 1e-9);
        let p3 = results[2]["partials"].as_array().expect("y partials");
        assert!((p3[0]["value"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    }

    #[test]
    fn enrich_declines_on_mismatch_incompatible_units_or_nonfinite() {
        // Root value mismatch
        let code1 = "a = 2 m\nb = 3 m\nc = a + b";
        let mut r1 = vec![
            mk_res(1, "a", 2.0, 0.1, "m", &[], "L"),
            mk_res(2, "b", 3.0, 0.1, "m", &[], "L"),
            mk_res(3, "c", 99.0, 0.1, "m", &[1, 2], "L"),
        ];
        enrich(&mut r1, code1);
        assert!(r1[2].get("partials").is_none());
        assert!(r1[2].get("development").is_none());

        // Incompatible units on add
        let mut r2 = vec![
            mk_res(1, "a", 2.0, 0.1, "m", &[], "L"),
            mk_res(2, "b", 3.0, 0.1, "s", &[], "T"),
            mk_res(3, "c", 5.0, 0.1, "m", &[1, 2], "L"),
        ];
        enrich(&mut r2, code1);
        assert!(r2[2].get("partials").is_none());

        // Non-finite derivative: sqrt(0)
        let code3 = "a = 0\nb = sqrt(a)";
        let mut r3 = vec![
            mk_res(1, "a", 0.0, 0.1, "", &[], "1"),
            mk_res(2, "b", 0.0, 0.1, "", &[1], "1"),
        ];
        enrich(&mut r3, code3);
        assert!(r3[1].get("partials").is_none());
    }
}
