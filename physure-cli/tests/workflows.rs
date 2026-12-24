use serde_json::Value;
use std::fs;
use std::process::{Command, Output};

fn run(args: &[&str], code: i32) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_phs"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{args:?}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn data(args: &[&str], code: i32) -> Value {
    serde_json::from_slice(&run(args, code).stdout).unwrap()
}

#[test]
fn verification_requires_finite_references_correct_units_and_absolute_tolerance() {
    let path = "temp_reference_workflow.phs";
    fs::write(
        path,
        "x = 3 m\np = 2\n# @reference: x 3.02 0.03 m\n# @reference: p 2 0\n",
    )
    .unwrap();
    let checks = data(&["verify", path, "--reference", "analytical", "--json"], 0);
    assert_eq!(checks[0]["passed"], true);
    assert_eq!(checks[1]["passed"], true);
    fs::write(path,"x = 3 m\n# @reference: x 3 0 cm\n# @reference: x NaN 0 m\n# @reference: x 2 0.99 m\n# @reference: absent 1 0\n").unwrap();
    let checks = data(&["verify", path, "--json"], 1);
    assert_eq!(checks.as_array().unwrap().len(), 4);
    assert!(checks
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["passed"] == false));
    fs::remove_file(path).unwrap();
}

#[test]
fn comparison_only_subtracts_matching_units() {
    let (a, b) = ("temp_compare_workflow_a.phs", "temp_compare_workflow_b.phs");
    fs::write(a, "x = 3 m\ny = 10 kg").unwrap();
    fs::write(b, "x = 4 m\ny = 10 s\nz = 5").unwrap();
    let rows = data(&["compare", a, b, "--json"], 0);
    assert_eq!(rows[0]["delta"], 1.0);
    assert!(rows[1]["delta"].is_null());
    assert!(rows[2]["delta"].is_null());
    fs::remove_file(a).unwrap();
    fs::remove_file(b).unwrap();
}

#[test]
fn sweep_preserves_units_and_avoids_fractional_step_drift() {
    let path = "temp_sweep_workflow.phs";
    fs::write(path, "length = 3 m\nwidth = length * 2").unwrap();
    let rows = data(
        &[
            "sweep",
            path,
            "--vary",
            "length=0.3:0:-0.1",
            "--track",
            "width",
            "--json",
        ],
        0,
    );
    assert_eq!(rows.as_array().unwrap().len(), 4);
    assert_eq!(rows[0]["results"]["width"]["unit"], "m");
    assert_eq!(rows[0]["results"]["width"]["value"], 0.6);
    assert_eq!(rows[3]["results"]["width"]["value"], 0.0);
    for range in ["length=0:1:0", "length=0:2:-1", "length=0:10000:1"] {
        run(&["sweep", path, "--vary", range], 2);
    }
    run(&["sweep", path, "--vary", "width=0:2:1"], 1);
    fs::remove_file(path).unwrap();
}

#[test]
fn report_aliases_respect_language_and_theme() {
    let path = "temp_alias_workflow.html";
    let script = "../docs/tutorials/flight_lab.phs";
    for (command, theme) in [("report", "academic"), ("explore", "interactive")] {
        run(
            &[command, script, "--language", "es", "-o", path, "--no-open"],
            0,
        );
        let text = fs::read_to_string(path).unwrap();
        assert!(text.contains("<html lang=\"es\">"));
        assert!(text.contains(&format!("<body class=\"{theme}\">")));
        fs::remove_file(path).unwrap();
    }
    run(&["report", script, "--language", "invalid", "--no-open"], 2);
    run(&["report", script, "--bundle", "--pdf", "--no-open"], 2);
}

#[test]
fn snapshot_declines_mismatched_crucible_evidence_and_keeps_prior_output() {
    let dir = std::env::temp_dir().join(format!(
        "phs-publication-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&dir).unwrap();
    let output = dir.join("case.physure");
    let evidence = dir.join("external.json");
    fs::write(
        &evidence,
        r#"{"candidate":{"phs":{"sha256":"another executable"}},"cases":[]}"#,
    )
    .unwrap();
    let script = "../docs/tutorials/energy_balance.phs";
    let generate = || {
        Command::new(env!("CARGO_BIN_EXE_phs"))
            .env("PHS_CRUCIBLE_REPORT", &evidence)
            .args(["report", script, "--bundle", "-o"])
            .arg(&output)
            .output()
            .unwrap()
    };
    assert!(generate().status.success());
    let checks: Value =
        serde_json::from_slice(&fs::read(output.join("validation/checks.json")).unwrap()).unwrap();
    assert!(checks["crucible"]["error"]
        .as_str()
        .unwrap()
        .contains("does not match"));
    assert_eq!(checks["references"].as_array().unwrap().len(), 3);
    assert!(checks["references"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["passed"] == true));
    fs::write(output.join("report.tex"), "previous run").unwrap();
    assert!(!generate().status.success());
    assert_eq!(
        fs::read_to_string(output.join("report.tex")).unwrap(),
        "previous run"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn derive_editorial_tutorial() {
    let out = run(&["derive", "../docs/tutorials/editorial.phs"], 0);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("ddistance/dspeed = time"), "{stdout}");
    assert!(stdout.contains("6.0 m"), "{stdout}");
}

#[test]
fn validate_editorial_and_unknown_profile_publish() {
    run(&["validate", "../docs/tutorials/editorial.phs"], 0);
    run(
        &[
            "publish",
            "../docs/tutorials/editorial.phs",
            "--profile",
            "unknown-profile",
        ],
        2,
    );
}

#[test]
fn report_bundle_reproduce_detects_tampering() {
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let unique = format!(
        "physure-bundle-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let dir = std::env::temp_dir().join(unique);
    let _cleanup = Cleanup(dir.clone());
    let dir_str = dir.to_str().unwrap();

    run(
        &[
            "report",
            "../docs/tutorials/precision.phs",
            "--bundle",
            "-o",
            dir_str,
        ],
        0,
    );

    let repro = data(&["reproduce", dir_str, "--json"], 0);
    assert_eq!(repro["passed"], Value::Bool(true));

    let results_path = dir.join("results.json");
    let mut content = fs::read_to_string(&results_path).unwrap();
    content.push(' ');
    fs::write(&results_path, content).unwrap();

    run(&["reproduce", dir_str], 1);
}
