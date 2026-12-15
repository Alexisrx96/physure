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
            Target::Rust => format!("&({a}) - &({b})"),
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
        let operations: Vec<_> = code.lines().filter(|line| line.contains(" = ")).collect();
        let (a, b) = match target {
            Target::Python => (" - (Q_(4.0", " - Q_(4.0"),
            Target::Rust => (" - &((&(", " - &(Quantity::new(4.0"),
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
