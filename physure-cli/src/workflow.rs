use crate::config::{I18nLabels, PhysureConfig};
use physure_script::{ast::Program, parse_phs, Expr, Limits, PhsInterpreter, PhsValue, Statement};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, process::exit, sync::OnceLock, time::Duration};

static LANGUAGE: OnceLock<String> = OnceLock::new();
static STUDIO: OnceLock<bool> = OnceLock::new();
static PUBLICATION_PROFILE: OnceLock<String> = OnceLock::new();

pub fn labels() -> I18nLabels {
    match LANGUAGE.get() {
        Some(lang) => PhysureConfig { lang: lang.clone() }.i18n(),
        None => PhysureConfig::load().i18n(),
    }
}

pub fn usage(message: &str) -> ! {
    eprintln!("phs: {message}");
    exit(2)
}

pub fn set_language(args: &[String]) {
    if let Some(i) = args.iter().position(|a| a == "--language") {
        match args.get(i + 1).map(String::as_str) {
            Some(lang @ ("en" | "es" | "de" | "fr")) => {
                if LANGUAGE.set(lang.to_owned()).is_err() {
                    usage("Set --language once.");
                }
            }
            _ => usage("Use --language en, es, de or fr."),
        }
    }
}

pub fn studio_requested() -> bool {
    STUDIO.get().copied().unwrap_or(false)
}

pub fn publication_profile() -> Option<String> {
    PUBLICATION_PROFILE.get().cloned()
}

pub fn set_studio(args: &[String]) {
    let _ = STUDIO.set(
        args.iter().any(|a| a == "--studio")
            && !args
                .iter()
                .any(|a| matches!(a.as_str(), "--pdf" | "--bundle")),
    );
    if let Some(i) = args.iter().position(|a| a == "--profile") {
        match args.get(i + 1).map(String::as_str) {
            Some(p @ ("journal" | "technical" | "textbook")) => {
                let _ = PUBLICATION_PROFILE.set(p.to_owned());
            }
            _ => usage("Use --profile journal, technical or textbook."),
        }
    }
}

pub fn export_requested(args: &[String]) -> bool {
    match args
        .iter()
        .filter(|s| matches!(s.as_str(), "--pdf" | "--tex" | "--bundle"))
        .count()
    {
        0 => false,
        1 => true,
        _ => usage("Choose one of --pdf, --tex or --bundle."),
    }
}

/// Exact displayed units prevent a reference written in metres from passing against a value in cm.
/// Keep malformed references in the report as failed checks.
pub fn references(code: &str, results: &[Value]) -> Vec<Value> {
    code.lines().enumerate().filter_map(|(i, line)| {
        let body = line.trim().strip_prefix("# @reference:")?;
        let mut fields = body.split_whitespace();
        let name = fields.next().unwrap_or("");
        let mut number = || fields.next()?.parse::<f64>().ok().filter(|v| v.is_finite());
        let expected = number();
        let tolerance = number().filter(|v| *v >= 0.0);
        let unit = fields.collect::<Vec<_>>().join(" ");
        let mut hits = results.iter().filter(|r| r["name"] == name);
        let result = hits.next();
        let actual = result.and_then(|r| r["value"].as_f64());
        let found_unit = result.and_then(|r| r["unit"].as_str()).unwrap_or("");
        let error = match (expected, tolerance, actual) {
            (None, _, _) | (_, None, _) => "Expected name, finite reference, nonnegative absolute tolerance and optional unit",
            _ if hits.next().is_some() => "Ambiguous result name",
            (_, _, None) => "Missing or non-finite scalar",
            _ if unit != found_unit && !(matches!(unit.as_str(), ""|"1") && matches!(found_unit, ""|"1")) => "Display unit mismatch",
            (Some(e), Some(t), Some(a)) if (e-a).abs() > t => "Outside absolute tolerance",
            _ => "",
        };
        let message = if error.is_empty() {"Within absolute tolerance"} else {error};
        Some(json!({"line":i+1,"name":name,"expected":expected,"tolerance":tolerance,"unit":unit,
            "actual":actual,"actualUnit":found_unit,"passed":error.is_empty(),"message":message}))
    }).collect()
}

fn read(path: &str) -> Result<(String, Program), String> {
    let code = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let program = parse_phs(&code).map_err(|e| format!("{path}: {e}"))?;
    Ok((code, program))
}

type Scalars = BTreeMap<String, Value>;

fn evaluate(program: &Program) -> Result<Scalars, String> {
    let mut interp = PhsInterpreter::sandboxed(Limits {
        max_stack_bytes: Some(512 * 1024),
        ..Limits::sandboxed(Duration::from_secs(30))
    });
    let mut values = Scalars::new();
    for (stmt, line) in program.statements.iter().zip(&program.lines) {
        let result = interp
            .run_statement(stmt)
            .map_err(|e| format!("L{line}: {e}"))?;
        let Statement::Assignment(node) = stmt else {
            continue;
        };
        let (value, u, unit) = match result {
            PhsValue::Quantity(q) => q.display_parts(),
            PhsValue::Number(n) => (n, 0.0, String::new()),
            _ => continue,
        };
        if !value.is_finite() || !u.is_finite() {
            return Err(format!("L{line}: non-finite result for {}", node.name));
        }
        let item = json!({"name":node.name,"value":value,"unit":unit,"u":u});
        if values.insert(node.name.clone(), item).is_some() {
            return Err(format!(
                "Use unique scalar names for analysis. {} was assigned twice.",
                node.name
            ));
        }
    }
    if values.is_empty() {
        return Err("No named scalar results.".into());
    }
    Ok(values)
}

fn verify(path: &str, machine: bool) -> Result<bool, String> {
    let (code, program) = read(path)?;
    let values: Vec<_> = evaluate(&program)?.into_values().collect();
    let checks = references(&code, &values);
    if checks.is_empty() {
        return Err(
            "Add a # @reference: name value absoluteTolerance unit line to the script.".into(),
        );
    }
    if machine {
        println!("{}", json!(checks))
    } else {
        println!("Reference checks   {path}");
        for c in &checks {
            println!(
                "  {:4}  {}   {} {}   expected {} ± {} {}   {}",
                if c["passed"] == true { "PASS" } else { "FAIL" },
                c["name"].as_str().unwrap(),
                c["actual"],
                c["actualUnit"].as_str().unwrap(),
                c["expected"],
                c["tolerance"],
                c["unit"].as_str().unwrap(),
                c["message"].as_str().unwrap()
            );
        }
    }
    Ok(checks.iter().all(|c| c["passed"] == true))
}

fn compare(left: &str, right: &str, machine: bool) -> Result<bool, String> {
    let a = evaluate(&read(left)?.1)?;
    let b = evaluate(&read(right)?.1)?;
    let mut pairs = Vec::new();
    if !machine {
        println!(
            "Comparison   A = {left}   B = {right}\n  {:18} {:>20} {:>20} {:>18}",
            "Quantity", "A", "B", "B - A"
        )
    }
    for key in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
        let x = a.get(key).unwrap_or(&Value::Null);
        let y = b.get(key).unwrap_or(&Value::Null);
        let delta = x["value"]
            .as_f64()
            .zip(y["value"].as_f64())
            .map(|(x, y)| y - x)
            .filter(|d| d.is_finite() && x["unit"] == y["unit"]);
        let show = |v: &Value| match v["value"].as_f64() {
            Some(n) => format!("{n} {}", v["unit"].as_str().unwrap()),
            None => "—".into(),
        };
        if !machine {
            println!(
                "  {key:18} {:>20} {:>20} {:>18}",
                show(x),
                show(y),
                delta.map_or("n/a".into(), |d| d.to_string())
            )
        }
        pairs.push(json!({"name":key,"a":x,"b":y,"delta":delta}));
    }
    if machine {
        println!("{}", json!(pairs))
    }
    Ok(true)
}

fn sweep(path: &str, spec: &str, track: Option<&str>, machine: bool) -> Result<bool, String> {
    let Some((name, range)) = spec.split_once('=') else {
        usage("Use --vary name=start:end:step.")
    };
    let numbers = range
        .split(':')
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_default();
    let [start, end, step] = numbers[..] else {
        usage("Expected start:end:step.")
    };
    let count = (end - start) / step;
    if !numbers.iter().all(|x| x.is_finite())
        || !count.is_finite()
        || count < 0.0
        || count >= 10000.0
        || (start != end && start + step == start)
    {
        usage("Use a finite, directed step and at most 10,000 samples.");
    }
    let (_, mut program) = read(path)?;
    let mut assignments = program
        .statements
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| {
            if matches!(s, Statement::Assignment(node) if node.name==name) {
                Some(idx)
            } else {
                None
            }
        });
    let Some(index) = assignments.next() else {
        return Err(format!("Unknown input {name}"));
    };
    if assignments.next().is_some() {
        return Err(format!("Ambiguous input {name}"));
    }
    let mut rows = Vec::new();
    let last = (count + 4.0 * f64::EPSILON * count.max(1.0))
        .floor()
        .min(9999.0) as usize;
    for i in 0..=last {
        let mut x = (i as f64).mul_add(step, start);
        if i > 0 && (count - i as f64).abs() <= 4.0 * f64::EPSILON * count {
            x = end;
        }
        let Statement::Assignment(node) = &mut program.statements[index] else {
            unreachable!()
        };
        let Expr::Quantity(input) = &mut node.value else {
            return Err(format!("{name} must be a scalar literal."));
        };
        input.magnitude = x;
        let mut results = evaluate(&program).map_err(|e| format!("{name}={x}: {e}"))?;
        if let Some(target) = track {
            if !results.contains_key(target) {
                return Err(format!("No scalar named {target}."));
            }
            results.retain(|key, _| key == target);
        }
        let row = json!({"input":name,"value":x,"results":results});
        if machine {
            rows.push(row)
        } else {
            let text = results
                .values()
                .map(|r| {
                    format!(
                        "{} = {} {}",
                        r["name"].as_str().unwrap(),
                        r["value"],
                        r["unit"].as_str().unwrap()
                    )
                })
                .collect::<Vec<_>>()
                .join("   ");
            println!("  {name} = {x:<15}  {text}");
        }
    }
    if machine {
        println!("{}", json!(rows))
    }
    Ok(true)
}

fn steps(code: &str, program: &Program) -> Result<Vec<crate::step::ExecutionStep>, String> {
    let mut interp = PhsInterpreter::sandboxed(Limits {
        max_stack_bytes: Some(512 * 1024),
        ..Limits::sandboxed(Duration::from_secs(30))
    });
    let mut out = Vec::new();
    for (idx, (stmt, line)) in program.statements.iter().zip(&program.lines).enumerate() {
        let value = interp
            .run_statement(stmt)
            .map_err(|e| format!("L{line}: {e}"))?;
        let Statement::Assignment(node) = stmt else {
            continue;
        };
        out.push(crate::step::ExecutionStep {
            statement_index: idx,
            line: Some(*line),
            label: node.name.clone(),
            expr_code: code
                .lines()
                .nth(line.saturating_sub(1))
                .unwrap_or("")
                .trim()
                .to_owned(),
            latex_expr: String::new(),
            value,
            is_display_text: false,
            precision_override: None,
        });
    }
    Ok(out)
}

fn benchmark(path: &str, machine: bool) -> Result<bool, String> {
    let (_, program) = read(path)?;
    let mut seconds = Vec::new();
    for _ in 0..5 {
        let start = std::time::Instant::now();
        evaluate(&program)?;
        seconds.push(start.elapsed().as_secs_f64());
    }
    if machine {
        println!("{}", json!({"runs":5,"seconds":seconds}));
    } else {
        for (i, s) in seconds.iter().enumerate() {
            println!("  run {}   {s:.6} s", i + 1);
        }
    }
    Ok(true)
}

fn inspect(path: &str, machine: bool, derive: bool) -> Result<bool, String> {
    let (code, program) = read(path)?;
    let steps = steps(&code, &program)?;
    let record = crate::insights::collect(path, &code, &steps);
    let list = record["diagnostics"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if machine {
        let body = if derive {
            json!({"results":record["results"]})
        } else {
            json!({"diagnostics":list})
        };
        println!("{body}");
    } else if derive {
        for r in record["results"].as_array().into_iter().flatten() {
            let name = r["name"].as_str().unwrap_or("");
            let formula = r["text"].as_str().unwrap_or("");
            println!("{name} = {formula}");
            if r["base"].is_string() || r["propagation"].is_string() {
                println!(
                    "  base: {}   substitution: {}   propagation: {}",
                    r["base"].as_str().unwrap_or("-"),
                    r["substitution"].as_str().unwrap_or("-"),
                    r["propagation"].as_str().unwrap_or("-")
                );
            }
            if let Some(partials) = r["partials"].as_array().filter(|a| !a.is_empty()) {
                for p in partials {
                    let var = p["var"]
                        .as_str()
                        .or_else(|| p["input"].as_str())
                        .unwrap_or("");
                    let expr = p["expr"]
                        .as_str()
                        .or_else(|| p["formula"].as_str())
                        .unwrap_or("");
                    println!(
                        "  d{name}/d{var} = {expr}   [{} {}]",
                        p["value"],
                        p["unit"].as_str().unwrap_or("")
                    );
                }
            } else if let Some(partials) = r["partials"].as_object().filter(|o| !o.is_empty()) {
                for (var, expr) in partials {
                    println!(
                        "  d{name}/d{var} = {}",
                        expr.as_str().unwrap_or(&expr.to_string())
                    );
                }
            }
        }
    } else {
        if list.is_empty() {
            println!("  no diagnostics");
        }
        for d in &list {
            println!(
                "  {:6} {}  {}  {}",
                d["status"].as_str().unwrap_or(""),
                d["name"].as_str().unwrap_or(""),
                d["message"].as_str().unwrap_or(""),
                d["action"].as_str().unwrap_or("")
            );
        }
    }
    Ok(list.iter().all(|d| d["status"] != "failed"))
}

pub fn run(args: &[String]) {
    let command = args[1].as_str();
    if matches!(command, "reproduce" | "diff") {
        let Some(first) = args.get(2) else {
            usage("Provide a bundle first.")
        };
        let other = args
            .get(3)
            .map(String::as_str)
            .filter(|a| !a.starts_with('-'));
        match archive(command, first, other, args.iter().any(|a| a == "--json")) {
            Ok(true) => return,
            Ok(false) => exit(1),
            Err(e) => {
                eprintln!("phs {command}: {e}");
                exit(1)
            }
        }
    }
    let Some(path) = args.get(2).filter(|p| !p.starts_with('-')) else {
        usage("Provide a script path first.")
    };
    let mut args = args.to_vec();
    let command = match command {
        "publish" => "report",
        "visualize" => "explore",
        other => other,
    };
    set_studio(&args);
    if let Some(i) = args.iter().position(|a| a == "--profile") {
        let profile = args
            .get(i + 1)
            .cloned()
            .unwrap_or_else(|| usage("Expected a value after --profile."));
        let theme = if matches!(profile.as_str(), "technical" | "textbook") {
            "interactive".to_owned()
        } else if profile == "journal" {
            "academic".to_owned()
        } else {
            profile
        };
        args.splice(i..=i + 1, ["--theme".to_owned(), theme]);
    }
    if matches!(command, "report" | "explore") {
        let mut flags = args[3..].iter();
        while let Some(flag) = flags.next() {
            match flag.as_str() {
                "--language" | "--theme" | "-o" | "--output" => {
                    if !matches!(flags.next(), Some(value) if !value.starts_with('-')) {
                        usage(&format!("Expected a value after {flag}."));
                    }
                }
                "--web" | "--html" | "--no-open" | "--pdf" | "--tex" | "--bundle" | "--studio" => {
                    ()
                }
                _ => usage(&format!("Unknown report option {flag}.")),
            }
        }
        let mut options = args.clone();
        options.remove(1);
        options.push("--html".to_owned());
        if command == "explore" && !args.iter().any(|a| a == "--theme") {
            options.extend(["--theme".to_owned(), "interactive".to_owned()]);
        }
        crate::run_script(&options);
        return;
    }
    let machine = args.iter().any(|a| a == "--json");
    let tail = args[3..]
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--json")
        .collect::<Vec<_>>();
    let result = match (command, tail.as_slice()) {
        ("verify" | "validate", [] | ["--reference", "analytical"]) => verify(path, machine),
        ("benchmark", []) => benchmark(path, machine),
        ("diagnose", []) => inspect(path, machine, false),
        ("derive", []) => inspect(path, machine, true),
        ("compare", [other]) if !other.starts_with('-') => compare(path, other, machine),
        ("sweep", ["--vary", range]) => sweep(path, range, None, machine),
        ("sweep", ["--vary", range, "--track", target] | ["--track", target, "--vary", range]) => {
            sweep(path, range, Some(target), machine)
        }
        _ => usage("Invalid arguments. See phs --help."),
    };
    match result {
        Ok(true) => (),
        Ok(false) => exit(1),
        Err(e) => {
            eprintln!("phs {command}: {e}");
            exit(1)
        }
    }
}

const ARCHIVE_MANIFEST: &str = "manifest.json";
const ARCHIVE_MANDATORY: [&str; 7] = [
    "experiment.phs",
    "report.html",
    "report.tex",
    "results.json",
    "environment.lock",
    "measurements.csv",
    "validation/checks.json",
];

// manifest.json is {"sha256": {"<relative path>": "<sha256 hex>"}}; every bundle file except manifest.json must be listed.
// crate::insights::collect returns a Serialize value (serde_json::Value) with version, catalog, settings, seed and mode.

struct ArchiveBundle {
    root: std::path::PathBuf,
    files: BTreeMap<String, String>,
}

fn archive(command: &str, path: &str, other: Option<&str>, machine: bool) -> Result<bool, String> {
    let report = match (command, other) {
        ("reproduce", None) => archive_reproduce(path)?,
        ("diff", Some(second)) => archive_diff(path, second)?,
        ("reproduce", Some(_)) => return Err("reproduce takes exactly one bundle.".into()),
        ("diff", None) => return Err("diff needs two bundles: phs diff <bundle> <bundle>.".into()),
        _ => return Err("Use phs reproduce <bundle> or phs diff <bundle> <bundle>.".into()),
    };
    archive_print(&report, machine);
    Ok(report["passed"] == json!(true))
}

fn archive_safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('\\')
        && !name.contains(':')
        && std::path::Path::new(name)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn archive_read(root: &std::path::Path, rel: &str) -> Result<Vec<u8>, String> {
    if !archive_safe_name(rel) {
        return Err(format!("unsafe path: {rel}"));
    }
    let mut current = root.to_path_buf();
    for part in std::path::Path::new(rel).components() {
        current.push(part.as_os_str());
        let meta = fs::symlink_metadata(&current).map_err(|e| format!("{rel}: {e}"))?;
        if meta.file_type().is_symlink() {
            return Err(format!("symlink rejected: {rel}"));
        }
    }
    if !fs::metadata(&current)
        .map_err(|e| format!("{rel}: {e}"))?
        .is_file()
    {
        return Err(format!("not a regular file: {rel}"));
    }
    fs::read(&current).map_err(|e| format!("{rel}: {e}"))
}

fn archive_json_at(root: &std::path::Path, rel: &str) -> Result<Value, String> {
    serde_json::from_slice(&archive_read(root, rel)?).map_err(|e| format!("{rel}: {e}"))
}

fn archive_walk(
    root: &std::path::Path,
    dir: &std::path::Path,
    out: &mut Vec<String>,
) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!("symlink rejected: {}", path.display()));
        }
        if meta.is_dir() {
            archive_walk(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path.strip_prefix(root).map_err(|e| e.to_string())?;
            out.push(rel.to_string_lossy().replace('\\', "/"));
        } else {
            return Err(format!("unsupported entry rejected: {}", path.display()));
        }
    }
    Ok(())
}

fn archive_open(dir: &str) -> Result<ArchiveBundle, String> {
    let root = std::path::PathBuf::from(dir);
    let meta = fs::symlink_metadata(&root).map_err(|e| format!("{dir}: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!("{dir}: bundle must be a real directory"));
    }
    let manifest = archive_json_at(&root, ARCHIVE_MANIFEST)?;
    let listed = manifest["sha256"]
        .as_object()
        .ok_or("manifest.json has no sha256 object")?;
    let mut files = BTreeMap::new();
    for (name, digest) in listed {
        let valid = digest.as_str().is_some_and(|d| {
            d.len() == 64
                && d.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        });
        if !archive_safe_name(name) || !valid {
            return Err(format!("manifest entry rejected: {name}"));
        }
        files.insert(name.clone(), digest.as_str().unwrap_or_default().to_owned());
    }
    for required in ARCHIVE_MANDATORY {
        if !files.contains_key(required) {
            return Err(format!("manifest lacks mandatory entry {required}"));
        }
    }
    let mut on_disk = Vec::new();
    archive_walk(&root, &root, &mut on_disk)?;
    for rel in &on_disk {
        if rel != ARCHIVE_MANIFEST && !files.contains_key(rel) {
            return Err(format!("unlisted file in bundle: {rel}"));
        }
    }
    for (name, digest) in &files {
        let bytes = archive_read(&root, name)?;
        if physure_core::frozen::sha256::sha256_hex(&bytes) != digest.as_str() {
            return Err(format!("sha256 mismatch: {name}"));
        }
    }
    Ok(ArchiveBundle { root, files })
}

fn archive_current() -> Result<Value, String> {
    serde_json::to_value(crate::insights::collect("", "", &[])).map_err(|e| e.to_string())
}

fn archive_results(bundle: &ArchiveBundle) -> Result<BTreeMap<String, Value>, String> {
    let record = archive_json_at(&bundle.root, "results.json")?;
    let rows = record["results"]
        .as_array()
        .ok_or("results.json has no results")?;
    let mut out = BTreeMap::new();
    for row in rows {
        let name = row["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .ok_or("result without name")?
            .to_owned();
        let item = json!({
            "name": name.clone(), "value": row["value"], "unit": row["unit"], "u": row["u"]
        });
        if out.insert(name.clone(), item).is_some() {
            return Err(format!("ambiguous result name: {name}"));
        }
    }
    Ok(out)
}

fn archive_reproduce(dir: &str) -> Result<Value, String> {
    let bundle = archive_open(dir)?;
    let lock = archive_json_at(&bundle.root, "environment.lock")?;
    let record = archive_json_at(&bundle.root, "results.json")?;
    let current = archive_current()?;
    let mut reasons: Vec<String> = Vec::new();

    for key in ["version", "catalog", "settings", "seed"] {
        if lock[key] != current[key] {
            reasons.push(format!("{key} differs from the current run"));
        }
    }
    for key in [
        "dependencies",
        "seed",
        "settings",
        "catalog",
        "version",
        "seal",
    ] {
        if lock[key] != record[key] {
            reasons.push(format!(
                "{key} differs between environment.lock and results.json"
            ));
        }
    }
    if record["mode"] != current["mode"] {
        reasons.push("mode differs from the current run".into());
    }
    let mode = record["mode"].as_str().unwrap_or("");
    if matches!(mode, "frozen" | "random")
        || lock["seed"].is_null()
        || lock["seed"] == json!("random")
        || lock["settings"]["frozen"] == json!(true)
    {
        reasons.push("frozen or random runs cannot be reproduced".into());
    }
    if !lock["seal"].is_null() {
        reasons.push("sealed runs cannot be reproduced".into());
    }
    if record["ambiguous"] == json!(true) {
        reasons.push("ambiguous results cannot be reproduced".into());
    }
    let deps = &lock["dependencies"];
    let no_deps = deps.is_null()
        || deps
            .as_array()
            .is_some_and(|a| a.iter().all(|v| v == "Built in"))
        || deps
            .as_object()
            .is_some_and(|o| o.values().all(|v| v == "Built in"));
    if !no_deps {
        reasons.push("external dependencies are unsupported".into());
    }
    let source_bytes = archive_read(&bundle.root, "experiment.phs")?;
    let source_hash = physure_core::frozen::sha256::sha256_hex(&source_bytes);
    if record["sha256"].as_str() != Some(source_hash.as_str())
        || lock["sha256"].as_str().is_some_and(|h| h != source_hash)
        || lock["hash"].as_str().is_some_and(|h| h != source_hash)
    {
        reasons.push("recorded sha256 does not match experiment.phs".into());
    }

    let expected = match archive_results(&bundle) {
        Ok(map) => map,
        Err(e) => {
            reasons.push(e);
            BTreeMap::new()
        }
    };
    if expected.is_empty() && reasons.is_empty() {
        reasons.push("results.json has no named scalar results".into());
    }

    let mut reproduced: Option<Scalars> = None;
    if reasons.is_empty() {
        let source = String::from_utf8(archive_read(&bundle.root, "experiment.phs")?)
            .map_err(|e| e.to_string())?;
        match parse_phs(&source) {
            Ok(program) => match evaluate(&program) {
                Ok(values) => reproduced = Some(values),
                Err(e) => reasons.push(format!("reproduction failed: {e}")),
            },
            Err(e) => reasons.push(format!("experiment.phs does not parse: {e}")),
        }
    }

    let within_2_ulp = |a: Option<f64>, b: Option<f64>| -> bool {
        match (a, b) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
                x == y
                    || (x.is_sign_positive() == y.is_sign_positive()
                        && x.to_bits().abs_diff(y.to_bits()) <= 2)
            }
            _ => false,
        }
    };
    let mut mismatches: Vec<Value> = Vec::new();
    let mut checked = 0usize;
    if let Some(actual) = &reproduced {
        for (name, want) in &expected {
            checked += 1;
            match actual.get(name) {
                None => {
                    mismatches.push(json!({"name": name, "problem": "missing from reproduction"}))
                }
                Some(got)
                    if !within_2_ulp(want["value"].as_f64(), got["value"].as_f64())
                        || !within_2_ulp(want["u"].as_f64(), got["u"].as_f64())
                        || want["unit"].as_str() != got["unit"].as_str() =>
                {
                    mismatches.push(json!({"name": name, "expected": want, "actual": got}))
                }
                Some(_) => {}
            }
        }
        for name in actual.keys().filter(|n| !expected.contains_key(*n)) {
            mismatches.push(json!({"name": name, "problem": "not recorded in results.json"}));
        }
    }

    let status = if !reasons.is_empty() {
        "rejected"
    } else if !mismatches.is_empty() {
        "mismatch"
    } else {
        "reproduced"
    };
    Ok(json!({
        "bundle": dir,
        "status": status,
        "passed": status == "reproduced",
        "checked": checked,
        "files": bundle.files.len(),
        "reasons": reasons,
        "mismatches": mismatches
    }))
}

fn archive_checks(checks: &Value) -> BTreeMap<String, Value> {
    checks
        .as_array()
        .or_else(|| checks["references"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let name = r["name"].as_str()?;
            Some((
                name.to_owned(),
                json!({"passed": r["passed"], "actual": r["actual"], "expected": r["expected"]}),
            ))
        })
        .collect()
}

fn archive_diff(first: &str, second: &str) -> Result<Value, String> {
    let a = archive_open(first)?;
    let b = archive_open(second)?;
    let a_res = archive_results(&a)?;
    let b_res = archive_results(&b)?;

    let (mut added, mut removed, mut changed) = (Vec::new(), Vec::new(), Vec::new());
    for (name, new) in &b_res {
        match a_res.get(name) {
            None => added.push(new.clone()),
            Some(old) if old != new => changed.push(json!({"name": name, "from": old, "to": new})),
            Some(_) => {}
        }
    }
    for (name, old) in &a_res {
        if !b_res.contains_key(name) {
            removed.push(old.clone());
        }
    }

    let a_lock = archive_json_at(&a.root, "environment.lock")?;
    let b_lock = archive_json_at(&b.root, "environment.lock")?;
    let environment: Vec<Value> = [
        "version",
        "catalog",
        "settings",
        "seed",
        "seal",
        "dependencies",
    ]
    .into_iter()
    .filter(|k| a_lock[*k] != b_lock[*k])
    .map(|k| json!({"key": k, "from": a_lock[k], "to": b_lock[k]}))
    .collect();

    let names: std::collections::BTreeSet<&String> = a.files.keys().chain(b.files.keys()).collect();
    let fingerprints: Vec<Value> = names
        .into_iter()
        .filter(|n| a.files.get(*n) != b.files.get(*n))
        .map(|n| json!({"file": n, "from": a.files.get(n), "to": b.files.get(n)}))
        .collect();

    let a_checks = archive_json_at(&a.root, "validation/checks.json")?;
    let b_checks = archive_json_at(&b.root, "validation/checks.json")?;
    let a_refs = archive_checks(&a_checks);
    let b_refs = archive_checks(&b_checks);
    let mut regressions: Vec<Value> = Vec::new();
    let mut check_changes: Vec<Value> = Vec::new();
    for (name, old) in &a_refs {
        match b_refs.get(name) {
            None => {
                check_changes.push(json!({"name": name, "change": "removed"}));
                if old["passed"] == json!(true) {
                    regressions.push(
                        json!({"check": name, "problem": "passing check missing in new bundle"}),
                    );
                }
            }
            Some(new) if new["passed"] != old["passed"] => {
                check_changes.push(json!({"name": name, "change": "changed", "from": old["passed"], "to": new["passed"]}));
                if old["passed"] == json!(true) {
                    regressions.push(json!({"check": name, "problem": "passing check now fails"}));
                }
            }
            Some(_) => {}
        }
    }
    for (name, new) in &b_refs {
        if !a_refs.contains_key(name) {
            check_changes.push(json!({"name": name, "change": "added", "passed": new["passed"]}));
            if new["passed"] != json!(true) {
                regressions.push(json!({"check": name, "problem": "new check fails"}));
            }
        }
    }
    let crucible_changed = a_checks["crucible"] != b_checks["crucible"];
    let passed = regressions.is_empty();

    Ok(json!({
        "a": first,
        "b": second,
        "results": {"added": added, "removed": removed, "changed": changed},
        "environment": environment,
        "fingerprints": fingerprints,
        "checks": check_changes,
        "crucibleChanged": crucible_changed,
        "regressions": regressions,
        "passed": passed
    }))
}

fn archive_print(report: &Value, machine: bool) {
    if machine {
        println!(
            "{}",
            serde_json::to_string_pretty(report).unwrap_or_default()
        );
        return;
    }
    if let Some(status) = report["status"].as_str() {
        println!("{status}: {} value(s) checked", report["checked"]);
        for reason in report["reasons"].as_array().into_iter().flatten() {
            println!("  reason: {}", reason.as_str().unwrap_or_default());
        }
        for item in report["mismatches"].as_array().into_iter().flatten() {
            println!(
                "  mismatch: {} ({})",
                item["name"].as_str().unwrap_or_default(),
                item["problem"]
                    .as_str()
                    .unwrap_or("value differs from results.json")
            );
        }
        return;
    }
    for item in report["results"]["added"].as_array().into_iter().flatten() {
        println!("+ result {}", item["name"].as_str().unwrap_or_default());
    }
    for item in report["results"]["removed"]
        .as_array()
        .into_iter()
        .flatten()
    {
        println!("- result {}", item["name"].as_str().unwrap_or_default());
    }
    for item in report["results"]["changed"]
        .as_array()
        .into_iter()
        .flatten()
    {
        println!("~ result {}", item["name"].as_str().unwrap_or_default());
    }
    for item in report["environment"].as_array().into_iter().flatten() {
        println!("~ {}", item["key"].as_str().unwrap_or_default());
    }
    for item in report["fingerprints"].as_array().into_iter().flatten() {
        println!("~ file {}", item["file"].as_str().unwrap_or_default());
    }
    for item in report["checks"].as_array().into_iter().flatten() {
        println!(
            "check {}: {}",
            item["name"].as_str().unwrap_or_default(),
            item["change"].as_str().unwrap_or("unchanged")
        );
    }
    if report["crucibleChanged"] == json!(true) {
        println!("~ crucible checks changed");
    }
    for item in report["regressions"].as_array().into_iter().flatten() {
        println!(
            "REGRESSION {}: {}",
            item["check"].as_str().unwrap_or_default(),
            item["problem"].as_str().unwrap_or_default()
        );
    }
    println!(
        "{}",
        if report["passed"] == json!(true) {
            "no regressions"
        } else {
            "regressions found"
        }
    );
}
