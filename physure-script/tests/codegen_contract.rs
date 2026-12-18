//! Regressions at the public PHS-to-source boundary.
use physure_script::codegen::{transpile, Target};
use physure_script::parse_phs;

const TARGETS: [Target; 5] = [
    Target::Python,
    Target::Rust,
    Target::Java,
    Target::JavaScript,
    Target::TypeScript,
];

fn emit(source: &str, target: Target) -> String {
    transpile(&parse_phs(source).unwrap(), target).unwrap()
}

#[test]
fn names_preserve_bindings() {
    let src = "flow_rate = 10 m\nflowRate = 4 m\nresult = flow_rate - flowRate";
    for target in TARGETS {
        let code = emit(src, target.clone());
        assert_eq!(code, emit(src, target.clone()));
        let (a, b) = match target {
            Target::Python | Target::Rust => ("flow_rate", "flow_rate2"),
            _ => ("flowRate2", "flowRate"),
        };
        assert!(
            code.contains("flow_rate: ") && code.contains("flowRate: "),
            "{code}"
        );
        let operation = match target {
            Target::Python => format!("{a} - {b}"),
            Target::Rust => format!("{a}.sub(&{b})"),
            _ => format!("{a}.subtract({b})"),
        };
        assert!(code.contains(&operation), "{code}");
    }
}

#[test]
fn target_keywords_and_helpers_cannot_capture_user_values() {
    for (target, reserved) in [
        (Target::Python, "class"),
        (Target::Python, "print"),
        (Target::Rust, "match"),
        (Target::Java, "class"),
        (Target::JavaScript, "console"),
        (Target::TypeScript, "const"),
    ] {
        let src = format!("{reserved} = 2 m\nanswer = {reserved} + 1 m");
        let code = emit(&src, target);
        assert!(code.contains(&format!("{reserved}: ")), "{code}");
        assert!(code.matches(&format!("{reserved}2")).count() >= 3, "{code}");
    }
}

#[test]
fn nested_parameter_and_loop_keep_distinct_names() {
    let src = "fn distance(flow_rate, flowRate) = flow_rate - flowRate\nflowRate = 2 m\nflow_rate = 0 m\nwhile flow_rate < flowRate {\nflow_rate = flow_rate + 1 m\n}\nanswer = distance(flowRate, flow_rate)";
    for target in [Target::Java, Target::JavaScript, Target::TypeScript] {
        let code = emit(src, target.clone());
        assert!(
            code.contains("return flowRate2.subtract(flowRate)"),
            "{code}"
        );
        assert!(code.contains("flowRate2 = flowRate2.add("), "{code}");
        assert!(code.contains("distance(flowRate, flowRate2)"), "{code}");
        if target != Target::Java {
            assert!(
                code.contains("const flowRate") && code.contains("let flowRate2"),
                "{code}"
            );
        }
    }
}

#[test]
fn escaped_text_round_trips() {
    let src = "flow_rate = 3 m\nflowRate = 1 m\n\"flow_rate {flow_rate} / {flowRate}\"";
    for target in [Target::JavaScript, Target::TypeScript] {
        let code = emit(src, target);
        assert!(
            code.contains("flow_rate ${flowRate2} / ${flowRate}"),
            "{code}"
        );
    }
    let code = emit("\"literal {???}\"", Target::Rust);
    assert!(code.contains("literal {???}"), "{code}");
}

#[test]
fn unicode_and_prime_identifiers_leave_units_unchanged() {
    for target in TARGETS {
        let code = emit("length' = 4 m\nrésultat = length' => cm", target);
        assert!(
            code.contains("length': ") && code.contains("résultat: "),
            "{code}"
        );
        assert!(
            code.contains("\"cm\"") && !code.contains("length' ="),
            "{code}"
        );
    }
}

#[test]
fn precedence_is_observable() {
    let source = "first = 10 m - (4 m - 1 m)\nsecond = (10 m - 4 m) - 1 m";
    for target in TARGETS {
        let code = emit(source, target.clone());
        // A long Rust method chain can continue on the next line.
        let code = code.replace("\n        .", ".");
        let operations: Vec<_> = code.lines().filter(|line| line.contains(" = ")).collect();
        let (a, b) = match target {
            Target::Python => (" - (Q_(4.0", " - Q_(4.0"),
            Target::Rust => (".sub(&Quantity::new(4.0, \"m\")?.sub(", ".sub(&Quantity::new(4.0, \"m\")?)"),
            _ => (".subtract(", ")).subtract("),
        };
        assert!(operations.iter().any(|line| line.contains(a)), "{code}");
        assert!(operations.iter().any(|line| line.contains(b)), "{code}");
    }
}

#[test]
fn a_shared_measurement_is_constructed_once() {
    for target in TARGETS {
        let code = emit(
            "difference = measured - measured where measured = 10 +/- 0.5 m",
            target,
        );
        assert_eq!(
            code.lines()
                .filter(|line| !line.starts_with("//") && !line.starts_with('#'))
                .map(|line| line.matches("0.5").count())
                .sum::<usize>(),
            1,
            "{code}"
        );
        assert!(
            !code.contains("measured: "),
            "internal values must not be printed: {code}"
        );
    }
}

#[test]
fn positions_and_references_keep_their_source_identity() {
    use physure_script::{codegen::lower::lower, parser::parse_phs_with_spans};
    let src = "résultat = 2 m\nflow_rate = résultat\nflow_rate = flow_rate + 1 m";
    let (program, spans) = parse_phs_with_spans(src).unwrap();
    assert_eq!(program, parse_phs(src).unwrap());
    let tokens = spans
        .iter()
        .map(|s| (&src[s.start..s.end], s.line, s.column))
        .collect::<Vec<_>>();
    assert_eq!(
        tokens,
        [
            ("résultat", 1, 1),
            ("flow_rate", 2, 1),
            ("résultat", 2, 13),
            ("flow_rate", 3, 1),
            ("flow_rate", 3, 13)
        ]
    );
    let lowered = physure_script::codegen::lower::lower_source(src, &Target::JavaScript).unwrap();
    assert_eq!(lowered.identifier_spans, spans);
    assert_eq!(program.lines, lowered.program.lines);
    assert_eq!(lowered.bindings[0].references, [2]);
    assert_eq!(lowered.bindings[1].references, [3]);
    assert!(lowered.bindings[1].mutated);
    assert_eq!(lowered.label("flowRate"), Some("flow_rate"));
    let imported = parse_phs("use flowRate from tools\nflow_rate = flowRate(1 m)").unwrap();
    let lowered = lower(&imported, &Target::Python).unwrap();
    assert_eq!(lowered.imports.len(), 1);
    assert_eq!(lowered.bindings[0].emitted, "flow_rate2");
    assert_eq!(lowered.bindings[0].references, [2]);
}

#[test]
fn assertions_do_not_evaluate_operands_again_on_failure() {
    for name in ["assert", "exact_assert"] {
        let code = emit(&format!("{name}(12.5 m, 12.5 m)"), Target::Python);
        assert_eq!(code.matches("12.5").count(), 2, "{code}");
    }
}

#[test]
fn nested_binding_stays_in_the_short_circuit_branch() {
    let src = "ok = True or ((value where value = 1 m / 0) > 2 m)";
    for target in TARGETS {
        let code = emit(src, target.clone());
        let op = if target == Target::Python {
            " or "
        } else {
            " || "
        };
        let rhs = code.split_once(op).unwrap_or_else(|| panic!("{code}")).1;
        assert!(rhs.contains("value") && !rhs.contains("let("), "{code}");
    }
}

#[test]
fn fractional_and_variable_exponents_are_scalars_in_rust() {
    let code = emit("n = 2\narea = 3 m ^ n\nlength = area ^ 0.5", Target::Rust);
    assert!(code.contains(".powf((n).value.mean())"), "{code}");
    assert!(code.contains(".powf(0.5)"), "{code}");
}

#[test]
fn target_string_escapes_are_legal_and_preserve_literal_braces() {
    for target in [Target::Java, Target::Python] {
        let code = emit("\"before\u{1b}after { ??? }\"", target);
        assert!(code.contains(r"before\u001bafter { ??? }"), "{code}");
    }
}

#[test]
fn generated_temporaries_cannot_capture_a_user_spelling() {
    let mut src = String::from("phs_bound1 = 10 m\n");
    for i in 1..=12 {
        src.push_str(&format!("result{i} = val + phs_bound1 where val = 1 m\n"));
    }
    for target in [Target::JavaScript, Target::Python] {
        let code = emit(&src, target);
        assert_eq!(code.matches("phs_bound1: ").count(), 1, "{code}");
        let names = code
            .lines()
            .filter_map(|l| l.split_once(" = "))
            .filter(|(_, v)| v.starts_with("Q_(") || v.starts_with("new Quantity("))
            .map(|(l, _)| l)
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(names.len(), 13, "{code}");
    }
}

#[test]
fn python_power_uses_the_exponent_value() {
    let code = emit("n = 2\narea = 3 m ^ n", Target::Python);
    assert!(code.contains("** (n).magnitude"), "{code}");
}

#[test]
fn rust_keeps_a_quantity_available_after_an_alias_or_call() {
    let code = emit("fn identity(x) = x\nsource = 1 m\nalias = source\nother = identity(source)\nresult = source + alias", Target::Rust);
    assert!(code.contains("alias = source.clone()"), "{code}");
    assert!(code.contains("identity(source.clone())"), "{code}");
}

#[test]
fn signed_zero_is_not_rewritten_as_positive_zero() {
    for target in TARGETS {
        let code = emit("negative = -0.0 m", target);
        // Unary minus is parsed as multiplication by -1. Keep that operation.
        assert!(code.contains("-1") && code.contains("\"m\""), "{code}");
    }
}

#[test]
fn python_resolves_an_alias_without_eagerly_evaluating_the_import() {
    let code = emit(
        "use solve as solveFor from calc\nfn calculate(x) = solveFor(x, \"y\")\nconstant = 3 m",
        Target::Python,
    );
    assert!(code.contains("return solve(x, \"y\")"), "{code}");
    assert!(!code.contains("solve_for = solve"), "{code}");
}

#[cfg(feature = "codegen-guard")]
#[test]
fn static_generation_never_evaluates() {
    use physure_script::codegen::transpile_static;
    use std::process::Command;
    let flag = "PHS_CODEGEN_GUARD";
    if let Ok(mode) = std::env::var(flag) {
        let program = parse_phs("value = 2 m").unwrap();
        match mode.as_str() {
            "legacy" => {
                physure_script::transpile_legacy(&program, Target::Python).unwrap();
            }
            "expression" => {
                let interpreter = physure_script::PhsInterpreter::default();
                interpreter
                    .eval_expr(&physure_script::ast::Expr::Bool(true), &Default::default())
                    .unwrap();
            }
            "static" => {
                let spec = physure_script::codegen::ExportSpec {
                    function: "distance".into(),
                    inputs: vec!["speed".into(), "time".into()],
                    result: "result".into(),
                };
                let velocity =
                    parse_phs(include_str!("../../tests/codegen/inputs/distance.phs")).unwrap();
                let code = transpile_static(&velocity, Target::Python, Some(&spec)).unwrap();
                assert!(code.contains("def distance(") && !code.contains("print("));
                for target in TARGETS {
                    for source in [
                        "assert(False)",
                        "result = 1 m + 1 s",
                        "ok = True or (1 / 0 > 2)",
                        "area = pi * (2 m)^2",
                        "constant = molar_gas_constant",
                        "law = \"y = x * 2\"\nresult = law(x = 4 m)",
                        "use solve from calc\nlaw = \"V = R * I\"\nresistance = solve(law, \"R\")\nresult = resistance(I = 2 A, V = 8 V)",
                    ] {
                        let code = transpile_static(&parse_phs(source).unwrap(), target.clone(), None).unwrap();
                        assert_eq!(transpile(&parse_phs(source).unwrap(), target.clone()).unwrap(), code);
                        assert!(!code.contains("solve(") && !code.contains("law = \"") && !code.contains("eval_phs("), "{code}");
                        if source.contains("pi *") { assert!(code.contains("3.14159"),"{code}"); }
                    }
                    for (source, diagnostic) in [
                        ("x = 1\npi = 2", "pi"),
                        ("x = 1\nmolar_gas_constant = 2", "molar_gas_constant"),
                        ("x = 1\nlaw = \"y = {x} * 2\"", "dynamic equation"),
                        ("x = 1\nlaw = solve(x, \"y\")", "dynamic equation"),
                        ("law = \"y = x * 2\"\nresult = law(z = 3 m)", "equation"),
                    ] {
                        let error =
                            transpile_static(&parse_phs(source).unwrap(), target.clone(), None)
                                .unwrap_err()
                                .to_string();
                        assert!(
                            error.contains("line 2") && error.contains(diagnostic),
                            "{error}"
                        );
                    }
                }
            }
            _ => unreachable!(),
        }
        return;
    }
    for mode in ["legacy", "expression", "static"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "static_generation_never_evaluates",
                "--nocapture",
            ])
            .env(flag, mode)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.success(), mode == "static", "{mode}: {error}");
        assert_eq!(
            error.contains("interpreter entry forbidden"),
            mode != "static",
            "{mode}: {error}"
        );
    }
}

#[test]
fn static_callable_preserves_dependencies_and_input_identity() {
    use physure_script::codegen::{transpile_static, ExportSpec};
    let spec = ExportSpec {
        function: "calculate".into(),
        inputs: vec!["flow_rate".into(), "flowRate".into()],
        result: "finalValue".into(),
    };
    let source = "flow_rate = 81 m\nfactor = 2\nflowRate = 73 m\nfinalValue = (flow_rate - flowRate) * factor";
    let code = transpile_static(&parse_phs(source).unwrap(), Target::Python, Some(&spec)).unwrap();
    assert!(
        code.contains("flow_rate: Quantity, flow_rate2: Quantity"),
        "{code}"
    );
    assert!(
        code.contains("factor = Q_(2.0") && code.contains("return (flow_rate - flow_rate2) * factor"),
        "{code}"
    );
    assert!(
        !code.contains("81.0") && !code.contains("73.0") && !code.contains(".to("),
        "{code}"
    );
    let duplicate = parse_phs(&format!("{source}\nflowRate = 1 m")).unwrap();
    let error = transpile_static(&duplicate, Target::Python, Some(&spec)).unwrap_err();
    assert!(
        error.to_string().contains("line 5: ambiguous input"),
        "{error}"
    );
    for name in ["bad-name", "class", "", "3speed"] {
        let invalid = ExportSpec {
            function: name.to_owned(),
            ..spec.clone()
        };
        let error = transpile_static(&parse_phs(source).unwrap(), Target::Python, Some(&invalid))
            .unwrap_err();
        assert!(error.to_string().contains("function name"), "{error}");
    }
}

#[test]
fn static_rejects_unsound_equation_and_constant_rewrites() {
    use physure_script::codegen::transpile_static;
    for (source, reason) in [
        (
            "law = \"y = x * 2\"\nresult = law(x = 1 m, x = 2 m)",
            "equation",
        ),
        ("value = 1\nresult = unknown(value)", "unsupported"),
        ("value = 1\nresult = missing + value", "unbound"),
        ("value = 1\n\"{pi}\"", "interpolation"),
        (
            "force = 2\nresult = solve(\"force = mass * 2\", \"mass\")",
            "dynamic equation",
        ),
    ] {
        let error = transpile_static(&parse_phs(source).unwrap(), Target::Python, None)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("line 2") && error.contains(reason),
            "{error}"
        );
    }
}

#[test]
fn python_imports_only_used_symbols() {
    let code = emit(
        "speed = 72 km/h\ntime = 30 s\nresult = speed * time",
        Target::Python,
    );
    let imports: Vec<_> = code.lines().filter(|line| line.contains("import ")).collect();
    assert_eq!(imports, ["from physure import Q_"], "{code}");
    assert!(!code.contains("except") && !code.contains("list(args)"), "{code}");
    assert!(
        code.contains("result = speed * time\nprint(f\"result: {result}\")"),
        "{code}"
    );
    let literal = emit("message = \"vector(1) phs_compare Q_(9)\"", Target::Python);
    assert!(!literal.contains("import "), "{literal}");
    let optional = emit(
        "use solve as solveFor from calc\nfn calculate(x) = solveFor(x, \"y\")\nconstant = 3 m",
        Target::Python,
    );
    assert!(
        optional.contains("\n    from physure.builtins import solve\n"),
        "{optional}"
    );
    assert!(!optional.contains("\nfrom physure.builtins"), "{optional}");
}

#[test]
fn python_callable_has_no_import_effects() {
    use physure_script::codegen::{transpile_static, ExportSpec};
    let spec = ExportSpec {
        function: "distance".into(),
        inputs: vec!["speed".into(), "time".into()],
        result: "result".into(),
    };
    let program = parse_phs("speed = 72 km/h\ntime = 30 s\nresult = (speed * time) => m").unwrap();
    let code = transpile_static(&program, Target::Python, Some(&spec)).unwrap();
    assert!(
        code.contains("def distance(speed: Quantity, time: Quantity) -> Quantity:\n    \"\"\""),
        "{code}"
    );
    assert!(code.contains("    return (speed * time).to(\"m\")\n"), "{code}");
    assert!(
        !code.contains("print(") && !code.contains("Q_(") && !code.contains("try:"),
        "{code}"
    );
    assert!(
        code.lines()
            .filter(|line| !line.is_empty() && !line.starts_with([' ', '#']))
            .all(|line| line == "from physure import Quantity" || line.starts_with("def distance(")),
        "{code}"
    );
}

fn exported(source: &str, target: Target, inputs: &[&str], name: &str) -> Result<String, String> {
    use physure_script::codegen::{transpile_static, ExportSpec};
    let spec = ExportSpec {
        function: name.to_owned(),
        inputs: inputs.iter().map(|s| s.to_string()).collect(),
        result: "result".into(),
    };
    transpile_static(&parse_phs(source).unwrap(), target, Some(&spec)).map_err(|e| e.to_string())
}

#[test]
fn rust_fallible_arithmetic() {
    let code = exported(
        include_str!("../../tests/codegen/inputs/distance.phs"),
        Target::Rust,
        &["speed", "time"],
        "distance",
    )
    .unwrap();
    assert!(
        code.contains("pub fn distance(speed: &Quantity, time: &Quantity) -> PhysureResult<Quantity>"),
        "{code}"
    );
    assert!(code.contains("speed.mul(time)?.to(\"m\")"), "{code}");
    let mismatch = exported(
        include_str!("../../tests/codegen/inputs/mismatch.phs"),
        Target::Rust,
        &["left", "right"],
        "combine",
    )
    .unwrap();
    assert!(mismatch.contains("left.add(right)"), "{mismatch}");
    let alias = exported(
        "x = 2 m\nalias = x\nresult = alias - x",
        Target::Rust,
        &["x"],
        "difference",
    )
    .unwrap();
    for code in [code, mismatch, alias] {
        for forbidden in ["unwrap(", "expect(", "panic!", "println!", "let mut", "fn main"] {
            assert!(!code.contains(forbidden), "{code}");
        }
    }
    assert!(exported("x = 1 m\nresult = x", Target::Rust, &["x"], "match").is_err());
}


#[test]
fn java_callable_propagates_error() {
    let target = Target::JavaWithClass("Distance".into());
    let code = exported(
        include_str!("../../tests/codegen/inputs/distance.phs"),
        target.clone(),
        &["speed", "time"],
        "distance",
    )
    .unwrap();
    assert!(code.contains("public class Distance"), "{code}");
    assert!(
        code.contains("public static Quantity distance(Quantity speed, Quantity time)"),
        "{code}"
    );
    assert!(code.contains("return speed.multiply(time).to(\"m\");"), "{code}");
    let mismatch = exported(
        include_str!("../../tests/codegen/inputs/mismatch.phs"),
        Target::Java,
        &["left", "right"],
        "combine",
    )
    .unwrap();
    assert!(mismatch.contains("return left.add(right);"), "{mismatch}");
    for src in [code, mismatch] {
        assert!(
            !src.contains("catch") && !src.contains("System.out") && !src.contains("main("),
            "{src}"
        );
    }
    assert!(exported("x = 1 m\nresult = x", target, &["x"], "class").is_err());
}

#[test]
fn web_exports_use_quantity_boundaries_and_infer_locals() {
    for target in [Target::JavaScript, Target::TypeScript] {
        let code = exported(
            include_str!("../../tests/codegen/inputs/distance.phs"),
            target.clone(),
            &["speed", "time"],
            "distance",
        )
        .unwrap();
        if target == Target::TypeScript {
            assert!(code.contains("import type { Quantity } from \"physure\";"), "{code}");
            assert!(code.contains("export function distance(speed: Quantity, time: Quantity): Quantity"), "{code}");
        } else {
            assert!(code.contains("export function distance(speed, time)"), "{code}");
            assert!(!code.contains("import "), "{code}");
        }
        assert!(code.contains("return speed.multiply(time).convertTo(\"m\");"), "{code}");
        assert!(!code.contains("console.") && !code.contains("new Quantity"), "{code}");
        let body = exported(
            "x = 2 m\nstep = x + 1 m\nsum = step\nsum = sum + x\nresult = sum",
            target.clone(),
            &["x"],
            "total",
        )
        .unwrap();
        assert!(body.contains("import { Quantity } from \"physure\";"), "{body}");
        assert!(body.contains("const step = x.add("), "{body}");
        assert!(body.contains("let sum = step;\n  sum = sum.add(x);"), "{body}");
        assert!(exported("x = 1 m\nresult = x", target, &["x"], "class").is_err());
    }
}

#[cfg(feature = "codegen-guard")]
#[test]
fn runtime_guard_terminates_before_foreign_code_can_swallow_entry() {
    const FLAG: &str = "PHS_CODEGEN_GUARD";
    if std::env::var(FLAG).as_deref() == Ok("runtime") {
        let mut interpreter = physure_script::PhsInterpreter::default();
        if std::env::var_os("EXPRESSION_CONTROL").is_some() {
            interpreter.eval_expr(&physure_script::ast::Expr::Bool(true), &Default::default()).unwrap();
        } else {
            interpreter.run_statements(&parse_phs("1 + 1").unwrap()).unwrap();
        }
        return;
    }
    for kind in ["statements", "expressions"] {
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "runtime_guard_terminates_before_foreign_code_can_swallow_entry", "--nocapture"])
            .env(FLAG, "runtime").env_remove("EXPRESSION_CONTROL");
        if kind == "expressions" {
            cmd.env("EXPRESSION_CONTROL", "1");
        }
        let output = cmd.output().unwrap();
        assert_eq!(output.status.code(), Some(86));
        assert!(String::from_utf8_lossy(&output.stderr).contains(&format!("interpreter entry forbidden: {kind}")));
    }
}

#[test]
fn default_scripts_emit_runtime_errors_in_all_targets() {
    for source in [
        include_str!("../../tests/codegen/inputs/assertion.phs"),
        include_str!("../../tests/codegen/inputs/mismatch.phs"),
    ] {
        let program = parse_phs(source).unwrap();
        for target in TARGETS {
            let expected = physure_script::codegen::transpile_static(&program, target.clone(), None).unwrap();
            assert_eq!(transpile(&program, target).unwrap(), expected);
        }
    }
}
