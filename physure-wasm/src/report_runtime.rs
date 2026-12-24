//! Offline reports run in a disposable Web Worker. The host enforces the deadline
//! by terminating the worker (wasm32-unknown-unknown has no Instant or threads).
use physure_core::uncertainty::{self, PropagationMode};
use physure_script::{parse_phs, Expr, Limits, PhsInterpreter, PhsValue, Statement};
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name = evaluateReport)]
pub fn evaluate_report(source: &str, options: &str) -> Result<String, JsValue> {
    evaluate(source, options).map_err(|e| JsValue::from_str(&e))
}

fn evaluate(source: &str, options: &str) -> Result<String, String> {
    let config: Value = serde_json::from_str(options).map_err(|e| e.to_string())?;
    let mode = config["mode"]
        .as_str()
        .unwrap_or("correlated")
        .parse::<PropagationMode>()
        .map_err(|_| "Unknown propagation mode")?;
    let seed = config["seed"]
        .as_str()
        .unwrap_or("0")
        .parse::<u64>()
        .map_err(|_| "Invalid seed")?;
    let _mode = uncertainty::mode::scoped(mode);
    let _seed = uncertainty::scoped_monte_carlo_seed(uncertainty::MonteCarloSeed::Fixed(seed));
    let _samples = physure_core::settings::scoped_monte_carlo_samples(
        config["samples"].as_u64().unwrap_or(1000).clamp(2, 100_000) as usize,
    );
    let _loops = physure_core::settings::scoped_max_loop_iterations(100_000);
    let _iterations = physure_core::settings::scoped_max_while_iterations(10_000);
    let mut interpreter = PhsInterpreter::sandboxed(Limits {
        max_call_depth: 48,
        allow_files: false,
        sequential: true,
        ..Limits::default()
    });
    let mut program = parse_phs(source).map_err(|e| e.to_string())?;
    let mut overrides = config["inputs"].as_object().cloned().unwrap_or_default();
    let mut visited = std::collections::HashSet::new();
    if program.lines.iter().any(|line| !visited.insert(line)) {
        return Err("Live inputs require one statement per source line".into());
    }
    let mut results = Vec::new();
    for (stmt, line) in program.statements.iter_mut().zip(program.lines) {
        if let Statement::Assignment(node) = stmt {
            if let Some(number) = overrides.remove(&line.to_string()) {
                let n = number
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or("Expected a finite input")?;
                let Expr::Quantity(literal) = &mut node.value else {
                    return Err(format!("Line {line} is not a literal input"));
                };
                literal.magnitude = n;
            }
        }
        let charts = config["charts"].as_bool().unwrap_or(false);
        if !charts
            && matches!(stmt, Statement::Expr(Expr::FunctionCall { name, .. })
            if matches!(name.as_str(), "plot" | "plot_nd" | "plot3d" | "plot_field"))
        {
            continue;
        }
        let value = interpreter
            .run_statement(stmt)
            .map_err(|e| format!("Line {line}: {e}"))?;
        let name = match stmt {
            Statement::Assignment(node) => node.name.clone(),
            _ => format!("L{line}"),
        };
        let (n, u, unit) = match &value {
            PhsValue::Quantity(q) => q.display_parts(),
            PhsValue::Number(n) => (*n, 0.0, String::new()),
            PhsValue::Plot(data) if charts => {
                results.push(json!({"line":line,"name":data.title,"plot":data.svg}));
                continue;
            }
            PhsValue::String(_) | PhsValue::Bool(_) | PhsValue::Vector(_) if charts => {
                results.push(json!({"line":line,"name":name,"text":value.to_string()}));
                continue;
            }
            _ => continue,
        };
        if !n.is_finite() || !u.is_finite() {
            return Err(format!("Non-finite value on line {line}"));
        }
        let mut result = json!({"line":line,"name":name,"value":n,"uncertainty":u,"unit":unit,"text":value.to_string()});
        if config["distribution"] == true && u > 0.0 {
            if let PhsValue::Quantity(q) = &value {
                if let uncertainty::UncertaintyValue::MonteCarlo(mc) = &q.value {
                    let raw_u = q.value.std_dev();
                    if !raw_u.is_finite() || raw_u <= 0.0 {
                        return Err("Invalid uncertainty scale".into());
                    }
                    let scale = u / raw_u;
                    result["distribution"] = mc
                        .samples
                        .as_slice()
                        .and_then(|s| physure_script::report::distribution(s, scale))
                        .unwrap_or(Value::Null);
                }
            }
        }
        results.push(result);
    }
    if !overrides.is_empty() {
        return Err("Unknown input line".into());
    }
    Ok(Value::Array(results).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_requested_literal_changes_and_units_survive() {
        let src = "mass = 2 kg\nspeed = 3 m/s\nenergy = 0.5 * mass * speed^2 => J";
        let report: Value =
            serde_json::from_str(&evaluate(src, r#"{"inputs":{"2":4}}"#).unwrap()).unwrap();
        assert_eq!(report[2]["value"], 16.0);
        assert_eq!(report[2]["unit"], "J");
        assert!(evaluate(src, r#"{"inputs":{"3":1}}"#).is_err());
        assert!(evaluate(src, r#"{"inputs":{"7":1}}"#).is_err());
        assert!(evaluate("a = 1; b = 2", "{}").is_err());
    }

    #[test]
    fn histogram_uses_repeatable_engine_draws() {
        let opts = r#"{"mode":"monte_carlo","seed":"73","samples":500,"distribution":true}"#;
        let src = "length = 3 +/- 0.1 m\narea = length^2";
        let first = evaluate(src, opts).unwrap();
        assert_eq!(first, evaluate(src, opts).unwrap());
        let report: Value = serde_json::from_str(&first).unwrap();
        let bins = report[1]["distribution"]["bins"].as_array().unwrap();
        assert_eq!(bins.iter().map(|n| n.as_u64().unwrap()).sum::<u64>(), 500);
    }
}
