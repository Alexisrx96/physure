use std::collections::HashMap;
use std::env;
use std::fs;
use physure_script::codegen::{transpile_legacy, transpile_static, ExportSpec};
use physure_script::{parse_phs, transpile, PhsInterpreter, PhsValue, Target};

mod check;
mod conf;
mod conf_witness;
mod config;
mod debug;
mod eval;
mod export;
mod html;
mod katex_assets;
mod latex;
mod mcp;
mod package;
mod protocol;
mod rich;
mod scaffold;
mod server;
mod step;
mod tui;
mod upgrade;
mod web;

use config::PhysureConfig;
use rich::RichRenderer;
use step::ExecutionStep;

fn print_help() {
    println!(
        "PhysureScript (PHS) CLI & Transpiler Engine v{}",
        env!("CARGO_PKG_VERSION")
    );
    println!();
    println!("USAGE:");
    println!("    phs <script.phs> [OPTIONS]");
    println!("    phs --repl");
    println!("    Scripts are translated without execution by default. Runtime errors occur in the target.");
    println!("    --legacy                 Execute trusted PHS during translation (incompatible with --static)");
    println!("    phs transpile <script.phs> [--target <rust|python|java|js|ts>] [--output <file>]");
    println!("    phs transpile <script.phs> --static [-t python|rust|java|js|ts --function NAME --inputs NAME,... --result NAME]");
    println!("    phs export <script.phs> --fn <name> [--native] [-o <dir>]");
    println!("    phs debug <script.phs> [--break-fn name] [--break N[:cond]]");
    println!("    phs pack [dir|manifest]  [-o <bundle.phspkg>] [--allow-execution] Package repository into .phspkg bundle");
    println!("    phs serve [dir|file]     [--port 8080] [--host 127.0.0.1] [--token <secret>] Run Model REST Server");
    println!("    phs check <file.phs>... [--json]   Check dimensions without running (--json for tools)");
    println!("    phs eval <file.phs|-> [--seed N] [--timeout-ms N]   Sandboxed run, one JSON document (- reads stdin)");
    println!("    phs unit <symbol>        Dimension, kind and alias of a unit, as JSON");
    println!("    phs mcp                  Model Context Protocol server on stdio, for agents");
    println!("    phs new-plugin <name> [--lang rust|python|both] [--dir PATH]   Scaffold a plugin");
    println!("    phs doc [--save]         Generate full Markdown language & syntax specification");
    println!("    phs upgrade [--nightly]  Update phs and physure-lsp to the latest release (or main, with --nightly)");
    println!("    phs conf [status]        The frozen configuration in force (physure.frozen.conf); phs conf --help");
    println!("    phs conf show [KEY] | diff [A] [B] | freeze | verify [FILE] | update | seal | history");
    println!();
    println!("FLAGS & OPTIONS:");
    println!("    -h, --help               Print this help information");
    println!("    -V, --version            Print version and build commit");
    println!("    -r, --repl               Start interactive PHS REPL environment");
    println!("    -t, --target <lang>      Transpile target: rust, python, java, js, ts (default: from the -o extension, else rust; py, javascript and typescript are accepted; unknown values are rejected with --static and otherwise read as rust)");
    println!("    -o, --output <file>      Specify output file path (e.g. out.py, Main.java)");
    println!("    --doc, doc [--save]      Generate full Markdown reference specification");
    println!("    --tui                    Launch terminal UI dashboard mode");
    println!("    --web                    Launch local web visualizer server");
    println!("    --html, --view           Generate and open HTML report");
    println!();
    println!("EXAMPLES:");
    println!("    phs 1_loads.phs");
    println!("    phs --repl");
    println!("    phs doc --save");
    println!("    phs transpile 1_loads.phs --target python");
    println!("    phs transpile 1_loads.phs -t java -o Calculator.java");
    println!("    phs new-plugin myplugin --lang rust");
    println!("    phs check orbit_sim.phs                (dimensions, without running; --json for tools)");
    println!("    phs eval orbit_sim.phs --seed 1        (sandboxed run, one JSON document; - reads stdin)");
    println!("    phs unit kWh                           (dimension, kind and alias of a unit, as JSON)");
    println!("    phs mcp                                (Model Context Protocol server on stdio, for agents)");
    println!("    phs export orbit_sim.phs --fn kinetic_energy --native -o dist/");
    println!("    phs debug orbit_sim.phs --break 12");
    println!("    phs upgrade");
    println!("    phs upgrade --nightly");
}

fn print_version() {
    match option_env!("PHS_BUILD_SHA") {
        Some(sha) => println!("phs {} ({})", env!("CARGO_PKG_VERSION"), sha),
        None => println!("phs {}", env!("CARGO_PKG_VERSION")),
    }
}

fn run_repl() {
    use std::io::{self, Write};
    // Padded to the frame's inner width so the right edge lines up whatever
    // the version string's length turns out to be.
    const W: usize = 62;
    let title = format!(
        " Physure Interactive REPL (PHS v{})",
        env!("CARGO_PKG_VERSION")
    );
    println!("┌{}┐", "─".repeat(W));
    println!("│{title:<W$}│");
    println!("│{:<W$}│", " Type 'exit', 'quit', or 'help' for instructions.");
    println!("└{}┘", "─".repeat(W));

    let interp = PhsInterpreter::default();
    let mut env = HashMap::new();
    let stdin = io::stdin();

    loop {
        print!("phs> ");
        if io::stdout().flush().is_err() { break; }

        let mut line = String::new();
        if stdin.read_line(&mut line).is_err() || line.is_empty() {
            println!("\nGoodbye!");
            break;
        }

        match line.trim() {
            "" => {}
            "exit" | "quit" => {
                println!("Goodbye!");
                break;
            }
            "help" => print_repl_help(),
            trimmed => eval_repl_line(&interp, &mut env, trimmed),
        }
    }
}

fn print_repl_help() {
    println!("Enter physical expressions, assignments, or functions.");
    println!("Examples:");
    println!("  mass = 75.0 kg");
    println!("  vel = 10 m / s");
    println!("  E = 0.5 * mass * vel^2 => J");
    println!("  f(x: m) = x * 2");
}

/// Evaluates what was typed at the prompt in the session's environment, reporting each error.
fn eval_repl_line(interp: &PhsInterpreter, env: &mut HashMap<String, PhsValue>, line: &str) {
    let program = match parse_phs(line) {
        Ok(program) => program,
        Err(e) => {
            eprintln!("Parse Error: {:?}", e);
            return;
        }
    };
    for stmt in &program.statements {
        match interp.eval_statement_with_env(stmt, env) {
            Ok(val) => {
                if val != PhsValue::None {
                    println!("=> {}", val);
                }
            }
            Err(e) => {
                eprintln!("Error: {}", e);
            }
        }
    }
}

pub(crate) fn get_flag_value(args: &[String], flag: &str) -> Option<String> {
    if let Some(pos) = args.iter().position(|a| a == flag) {
        if pos + 1 < args.len() {
            return Some(args[pos + 1].clone());
        }
    }
    None
}

/// Validate explicit modes before reading the input or executing trusted PHS.
fn transpile_options(args: &[String]) -> Result<Option<ExportSpec>, String> {
    let mut values = std::collections::HashMap::new();
    let mut paths = 0;
    let mut args = args.iter().skip(1).peekable();
    if args.peek().is_some_and(|s| s.as_str() == "transpile") {
        args.next();
    }
    while let Some(arg) = args.next() {
        let flag = match arg.as_str() {
            "-t" => "--target",
            "-o" => "--output",
            "--static" | "--legacy" | "--target" | "--output" | "--function" | "--inputs" | "--result" => {
                arg.as_str()
            }
            word if word.starts_with('-') => return Err(format!("unknown option '{word}'")),
            _ => {
                paths += 1;
                continue;
            }
        };
        let value = if matches!(flag, "--static" | "--legacy") {
            ""
        } else {
            args.next()
                .filter(|v| !v.starts_with('-') && !v.trim().is_empty())
                .ok_or_else(|| format!("missing value for {flag}"))?
                .as_str()
        };
        if values.insert(flag, value).is_some() {
            return Err(format!("duplicate option {flag}"));
        }
    }
    if values.contains_key("--legacy") {
        if ["--static", "--function", "--inputs", "--result"].iter().any(|k| values.contains_key(k)) {
            return Err("--legacy cannot be combined with static or callable options".into());
        }
        if paths != 1 {
            return Err("expected one script file path for --legacy".into());
        }
        return Ok(None);
    }
    if !values.contains_key("--static") {
        return Err("callable options require --static".into());
    }
    if paths != 1 {
        return Err("expected one script file path for static transpilation".into());
    }
    if let Some(&target) = values.get("--target") {
        if !matches!(
            target,
            "rust" | "python" | "py" | "java" | "js" | "javascript" | "ts" | "typescript"
        ) {
            return Err(format!("unknown target '{target}'"));
        }
    }
    match (
        values.get("--function"),
        values.get("--inputs"),
        values.get("--result"),
    ) {
        (None, None, None) => Ok(None),
        (Some(function), Some(inputs), Some(result)) => Ok(Some(ExportSpec {
            function: function.to_string(),
            inputs: inputs.split(',').map(|s| s.trim().to_owned()).collect(),
            result: result.to_string(),
        })),
        _ => Err("--function, --inputs and --result must be supplied together".into()),
    }
}

fn handle_transpile(args: &[String]) -> bool {
    let is_transpile_cmd = args.get(1).map(|s| s == "transpile").unwrap_or(false);
    let has_target_flag = args.iter().any(|a| a == "--target" || a == "-t");

    let static_mode = args.iter().any(|a| matches!(a.as_str(), "--static" | "--function" | "--inputs" | "--result"));
    let legacy = args.iter().any(|a| a == "--legacy");
    // Output alone is also used for HTML reports. Translation must
    // never fall through to ordinary script execution, even without a target.
    if !is_transpile_cmd && !has_target_flag && !static_mode && !legacy {
        return false;
    }

    let export = if static_mode || legacy {
        transpile_options(args).unwrap_or_else(|error| {
            eprintln!("Transpilation error: {error}");
            exit(1);
        })
    } else {
        None
    };

    let script_path = match transpile_script_path(args) {
        Some(p) => p,
        None => {
            eprintln!("Error: missing script file path for transpilation");
            exit(1);
        }
    };

    let target_flag_val = get_flag_value(args, "--target").or_else(|| get_flag_value(args, "-t"));
    let output_flag_val = get_flag_value(args, "--output").or_else(|| get_flag_value(args, "-o"));
    let target = transpile_target(target_flag_val.as_deref(), output_flag_val.as_deref());

    let (target, out_file_path) = if target == Target::Java {
        java_output(&script_path, output_flag_val).unwrap_or_else(|error| {
            eprintln!("Transpilation error: {error}");
            exit(1);
        })
    } else {
        let path = match output_flag_val {
            Some(p) => p,
            None => {
                let stem = std::path::Path::new(&script_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("output");
                let ext = match target {
                    Target::Python => "py",
                    Target::Java | Target::JavaWithClass(_) => "java",
                    Target::Rust => "rs",
                    Target::JavaScript => "js",
                    Target::TypeScript => "ts",
                };
                format!("{}.{}", stem, ext)
            }
        };
        (target, path)
    };

    let code = match fs::read_to_string(&script_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error reading file '{}': {}", script_path, e);
            exit(1);
        }
    };

    let program = match parse_phs(&code) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Error parsing script '{}': {:?}", script_path, e);
            exit(1);
        }
    };

    let generated = if legacy {
        transpile_legacy(&program, target.clone())
    } else if static_mode {
        transpile_static(&program, target.clone(), export.as_ref())
    } else {
        transpile(&program, target.clone())
    };
    let result = match generated {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Transpilation error: {}", e);
            exit(1);
        }
    };

    if let Err(e) = fs::write(&out_file_path, &result) {
        eprintln!("Error writing output file '{}': {}", out_file_path, e);
        exit(1);
    }

    let target_name = match target {
        Target::Python => "Python",
        Target::Java | Target::JavaWithClass(_) => "Java",
        Target::Rust => "Rust",
        Target::JavaScript => "JavaScript",
        Target::TypeScript => "TypeScript",
    };
    let profile = if legacy {
        "legacy-script"
    } else if export.is_some() {
        "callable"
    } else if static_mode {
        "static-script"
    } else {
        "default-script"
    };
    println!("Generated profile: {profile}");
    println!("✓ Transpiled '{}' -> '{}' ({} target)", script_path, out_file_path, target_name);
    true
}

/// The script to transpile: the first argument that is neither the subcommand, a flag nor a flag's value.
fn transpile_script_path(args: &[String]) -> Option<String> {
    let is_flag = |a: &str| matches!(a, "--target" | "-t" | "--output" | "-o" | "--function" | "--inputs" | "--result");
    args.iter()
        .enumerate()
        .skip(1)
        .find(|(i, arg)| !(matches!(arg.as_str(), "transpile" | "--static" | "--legacy") || is_flag(arg)) && !is_flag(&args[i - 1]))
        .map(|(_, arg)| arg.clone())
}

/// Choose the filename and public class together. An explicit path is never silently renamed.
fn java_output(script: &str, output: Option<String>) -> Result<(Target, String), String> {
    use physure_script::codegen::java::validate_class_name;
    use std::path::Path;

    let (class, path) = if let Some(path) = output {
        let file = Path::new(&path);
        if file.extension().and_then(|ext| ext.to_str()) != Some("java") {
            return Err("Java output requires a .java filename such as Main.java".to_string());
        }
        let class = file.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        (class.to_owned(), path)
    } else {
        let stem = Path::new(script).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let mut class = String::new();
        for word in stem.split(|c: char| !c.is_alphabetic() && !c.is_ascii_digit()) {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                class.extend(first.to_uppercase());
                class.push_str(chars.as_str());
            }
        }
        if class.is_empty() {
            class = "Main".to_string();
        } else if validate_class_name(&class).is_err() {
            class.insert_str(0, "Phs");
        }
        let path = format!("{class}.java");
        (class, path)
    };
    validate_class_name(&class).map_err(|err| err.to_string())?;
    Ok((Target::JavaWithClass(class), path))
}

/// The target a transpile asks for: the `--target` if there is one, else what the output file's extension says.
fn transpile_target(target_flag: Option<&str>, output_flag: Option<&str>) -> Target {
    match (target_flag, output_flag) {
        (Some("python") | Some("py"), _) => Target::Python,
        (Some("java"), _) => Target::Java,
        (Some("js") | Some("javascript"), _) => Target::JavaScript,
        (Some("ts") | Some("typescript"), _) => Target::TypeScript,
        (Some(_), _) => Target::Rust,
        (None, Some(out_p)) if out_p.ends_with(".py") => Target::Python,
        (None, Some(out_p)) if out_p.ends_with(".java") => Target::Java,
        (None, Some(out_p)) if out_p.ends_with(".ts") => Target::TypeScript,
        (None, Some(out_p)) if out_p.ends_with(".js") => Target::JavaScript,
        (None, _) => Target::Rust,
    }
}

fn format_statement_latex(stmt: &physure_script::ast::Statement, i18n: &config::I18nLabels) -> (String, String, String, bool) {
    match stmt {
        physure_script::ast::Statement::Assignment(node) => {
            let sym_latex = latex::format_symbol_latex(&node.name);
            match &node.value {
                physure_script::ast::Expr::FunctionCall { name, args, .. } if name == "solve" && args.len() == 2 => {
                    let clean_eq = latex::escape_latex_text(&latex::raw_identifier_text(&args[0], i18n));
                    let clean_var = latex::escape_latex_text(&latex::raw_identifier_text(&args[1], i18n));
                    let precursor = format!(
                        "\\text{{{} }} \\text{{{}}} \\text{{ {} }} \\text{{{}}}: \\quad {} =",
                        i18n.solve_from, clean_eq, i18n.solve_solving_for, clean_var, sym_latex
                    );
                    (node.name.clone(), format!("{} = ...", node.name), precursor, false)
                }
                physure_script::ast::Expr::FunctionCall { name, args, .. } if (name == "deriv" || name == "diff") && args.len() == 2 => {
                    let expr_math = latex::render_raw_math(&latex::raw_identifier_text(&args[0], i18n), i18n);
                    let clean_var = latex::escape_latex_text(&latex::raw_identifier_text(&args[1], i18n));
                    let precursor = format!("{} = \\frac{{d}}{{d {}}}\\!\\left[{}\\right] =", sym_latex, clean_var, expr_math);
                    (node.name.clone(), format!("{} = ...", node.name), precursor, false)
                }
                physure_script::ast::Expr::FunctionCall { name, args, .. } if (name == "integral" || name == "integrate") && args.len() == 2 => {
                    let expr_math = latex::render_raw_math(&latex::raw_identifier_text(&args[0], i18n), i18n);
                    let clean_var = latex::escape_latex_text(&latex::raw_identifier_text(&args[1], i18n));
                    let precursor = format!("{} = \\int {} \\; d{} =", sym_latex, expr_math, clean_var);
                    (node.name.clone(), format!("{} = ...", node.name), precursor, false)
                }
                physure_script::ast::Expr::FunctionCall { name, args, .. } if (name == "ternary" || name == "if_then_else") && args.len() == 3 => {
                    let cond_s = latex::format_expr_latex_summary(&args[0], i18n);
                    let precursor = format!("\\text{{{} }} {} \\quad \\Rightarrow \\quad {} =", i18n.given_prefix, cond_s, sym_latex);
                    (node.name.clone(), format!("{} = ...", node.name), precursor, false)
                }
                _ => {
                    (node.name.clone(), format!("{} = ...", node.name), format!("{} =", sym_latex), false)
                }
            }
        }
        physure_script::ast::Statement::Expr(physure_script::ast::Expr::Identifier(s)) if s.starts_with('`') => {
            ("note".to_string(), "note".to_string(), String::new(), true)
        }
        physure_script::ast::Statement::Expr(physure_script::ast::Expr::BinaryOp { op: physure_script::ast::BinaryOp::Convert, left, .. }) => {
            let l = latex::format_expr_latex_summary(left, i18n);
            ("expr".to_string(), "expr".to_string(), format!("{} \\Rightarrow", l), false)
        }
        physure_script::ast::Statement::Expr(physure_script::ast::Expr::FunctionCall { name, args, .. })
            if matches!(name.as_str(), "op_==" | "op_eq" | "op_!=" | "op_neq") && args.len() == 2 =>
        {
            let l = latex::format_expr_latex_summary(&args[0], i18n);
            let r = latex::format_expr_latex_summary(&args[1], i18n);
            let (true_sym, false_sym) = if matches!(name.as_str(), "op_!=" | "op_neq") {
                ("\\neq", "=")
            } else {
                ("=", "\\neq")
            };
            ("expr".to_string(), "expr".to_string(), latex::format_comparison_latex_expr(&l, &r, true_sym, false_sym), false)
        }
        physure_script::ast::Statement::Expr(expr) => {
            let latex_s = latex::format_expr_latex_summary(expr, i18n);
            ("expr".to_string(), "expr".to_string(), latex_s, false)
        }
        _ => ("expr".to_string(), "expr".to_string(), String::new(), false)
    }
}

#[derive(serde::Deserialize)]
struct DaemonRequest {
    id: usize,
    source: String,
    /// Path of the file being edited, sent by the editor so `use ... from
    /// <plugin/module>` can be resolved relative to it. `None` for ad-hoc
    /// snippets with no file (falls back to no plugin/module resolution).
    #[serde(default)]
    path: Option<String>,
}

#[derive(serde::Serialize)]
struct DaemonLineResult {
    line: usize,
    output: String,
}

#[derive(serde::Serialize)]
struct DaemonDiagnostic {
    line: usize,
    message: String,
    severity: String,
}

#[derive(serde::Serialize)]
struct DaemonResponse {
    id: usize,
    results: Vec<DaemonLineResult>,
    diagnostics: Vec<DaemonDiagnostic>,
}

/// How the editor shows a value: a plot as an image (or, for an HTML page, a data URL), anything else as text.
fn daemon_output(val: &PhsValue) -> String {
    let PhsValue::Plot(p) = val else {
        return val.to_string();
    };
    let trimmed = p.svg.trim_start();
    if trimmed.starts_with("<!DOCTYPE") || trimmed.starts_with("<html") {
        let b64 = base64_encode_bytes(p.svg.as_bytes());
        format!("[PLOT_HTML:data:text/html;charset=utf-8;base64,{}]", b64)
    } else {
        format!("[PLOT_IMAGE:data:image/svg+xml;utf8,{}]", p.svg)
    }
}

fn daemon_error(line: usize, message: String) -> DaemonDiagnostic {
    DaemonDiagnostic { line, message, severity: "error".to_string() }
}

/// Runs one request's source statement by statement: each value is a result on its line, each error a diagnostic.
fn run_daemon_request(req: &DaemonRequest) -> DaemonResponse {
    let mut results = Vec::new();
    let mut diagnostics = Vec::new();
    let interp = match req.path.as_deref().and_then(|p| std::path::Path::new(p).parent()) {
        Some(dir) if !dir.as_os_str().is_empty() => PhsInterpreter::with_base_dir(dir),
        _ => PhsInterpreter::default(),
    };
    let mut env = HashMap::new();

    match physure_script::parse_phs_with_lines(&req.source) {
        Ok(statements_with_lines) => {
            for (line_num, stmt) in statements_with_lines {
                match interp.eval_statement_with_env(&stmt, &mut env) {
                    Ok(val) if val != PhsValue::None => {
                        results.push(DaemonLineResult { line: line_num, output: daemon_output(&val) });
                    }
                    Ok(_) => {}
                    Err(e) => diagnostics.push(daemon_error(line_num, e.to_string())),
                }
            }
        }
        Err(e) => diagnostics.push(daemon_error(0, format!("{:?}", e))),
    }

    DaemonResponse { id: req.id, results, diagnostics }
}

fn run_daemon() {
    use std::io::{self, BufRead, Write};

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut handle = stdout.lock();

    for line_res in stdin.lock().lines() {
        let Ok(line_str) = line_res else { break };

        let trimmed = line_str.trim();
        if trimmed.is_empty() {
            continue;
        }

        let Ok(req) = serde_json::from_str::<DaemonRequest>(trimmed) else { continue };

        if let Ok(json_str) = serde_json::to_string(&run_daemon_request(&req)) {
            let _ = writeln!(handle, "{}", json_str);
            let _ = handle.flush();
        }
    }
}

fn base64_encode_bytes(bytes: &[u8]) -> String {
    const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i] as u32;
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(CHARSET[((triple >> 18) & 63) as usize] as char);
        out.push(CHARSET[((triple >> 12) & 63) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(CHARSET[((triple >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(CHARSET[(triple & 63) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

/// The names as a list of code spans (`a`, `b`, `c`) for a table cell of the guide.
fn code_list(names: &[&str]) -> String {
    names.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
}

/// The functions a domain module exports, sorted and without repeats (an alias of a module may list a name twice).
fn module_functions(domain: &str) -> String {
    let mut names: Vec<&str> = physure_script::builtins::domain_members(domain).expect("a built-in module").to_vec();
    names.sort_unstable();
    names.dedup();
    code_list(&names)
}

fn generate_language_docs_md() -> String {
    let (registry, _) = physure_core::units::conf::build_registry_from_conf();
    let mut md = String::new();

    md.push_str("# 📐 Physure Language & Syntax Reference Specification\n\n");
    md.push_str("Physure (PHS) is a high-performance domain-specific programming language and computation engine for physical quantities, dimensional analysis, uncertainty propagation, symbolic calculus, and 3D WebGL scientific visualization.\n\n");

    md.push_str("---\n\n");
    md.push_str("## 1. Syntax & Language Constructs\n\n");

    md.push_str("### 1.1 Physical Quantities & Unit Conversions\n");
    md.push_str("Quantities consist of a numerical magnitude, an optional uncertainty, and a physical unit expression.\n\n");
    md.push_str("```phs\n");
    md.push_str("# Quantity literals with SI or derived units\n");
    md.push_str("pressure = 100.0 kPa\n");
    md.push_str("speed = 25.0 m / s\n");
    md.push_str("resistance = 50.0 Ohm\n");
    md.push_str("measurement = 10.0 +/- 0.5 m        # Measurement with 0.5 m standard deviation\n");
    md.push_str("percentage = 5.0 %               # Relative uncertainty or percentage\n\n");
    md.push_str("# Unit Conversion Operator '=>'\n");
    md.push_str("p_bar = 100.0 kPa => bar         # Converts 100.0 kPa to bar\n");
    md.push_str("v_kmh = 25.0 m / s => km / h     # Converts 25 m/s to km/h\n");
    md.push_str("```\n\n");
    md.push_str("#### Angles in a conversion\n\n");
    md.push_str("The SI gives the radian and the steradian the expression 1, and `=>` follows it: an angle is read as 1 when a conversion needs it, so the formulas of mechanics, circuits and photometry convert without ceremony.\n\n");
    md.push_str("```phs\n");
    md.push_str("energy = 0.5 * (0.5 kg * m^2) * (10 rad/s)^2   # kg * m^2 * rad^2 * s^-2\n");
    md.push_str("e_j = energy => J                              # 25 J\n");
    md.push_str("v = (10 rad/s) * (0.5 m) => m/s                # 5 m/s\n");
    md.push_str("lux = (100 cd) / (2 m)^2 => lx                 # 25 lx\n");
    md.push_str("```\n\n");
    md.push_str("A sum or a comparison never reads an angle as 1: `2 rad + 1` and `2 m*rad + 1 m` are errors, and the way is to convert first, `(2 rad => unity) + 1`. A rate of angle is not a frequency (they differ by 2π), so `10 rad/s => Hz` is an error; divide by the angle of a cycle instead, `(10 rad/s) / (6.283185307179586 rad) => Hz`. `angle_mode = dimension` in `physure.conf` makes the angle a dimension like any other.\n\n");
    md.push_str("#### Comparisons\n\n");
    md.push_str("`==` compares what two quantities stand for, whatever units they are written in: `1 km == 1000 m` and `0.01 degC == 273.16 K` are true in either order. Two values are equal when they agree within a relative 1e-12 of the larger (the rounding of a conversion or of ordinary arithmetic): `1 pm == 2 pm` is false and `(0.1 m + 0.2 m) == 0.3 m` is true. A relative bound never accepts a difference against an exact zero, so `cos(90 deg) == 0` is false: write `abs(cos(90 deg)) < 1e-12`, or `abs(x) < 1e-9 m` with the unit of `x`. Near the bound `==` is not transitive. `inf == inf` is true and NaN equals nothing. `!=` is exactly `not (a == b)`.\n\n");
    md.push_str("`a ≈ b` is `|a − b| <= rel · max(|a|, |b|)` with `rel` from `[Settings] approx_rel_tol` in `physure.conf` (default `1e-3`); `approx(a, b, rel)` names the tolerance (`approx(x, y, 1 %)`). `≈` with exactly one operand zero is an error: no relative tolerance says how close to zero is close.\n\n");
    md.push_str("`x == t +/- k sigma` asks whether the measured `x` lies within `k` of its own standard uncertainties of the exact target `t`: `(9.81 +/- 0.01) m/s^2 == 9.80 m/s^2 +/- 2 sigma` is true. An `x` with no uncertainty is an error; use `==`.\n\n");
    md.push_str("Different dimensions, and operand types that have no comparison (two vectors, a string and a quantity), are errors, never `False`. Arithmetic and conversion bind tighter than a comparison, so `0.1 m + 0.2 m == 0.3 m` is true and `x => km < 5 km` converts, then compares (see the operator table below).\n\n");
    md.push_str("**A zero needs a unit.** A plain number has no dimension, so it compares only with a dimensionless value: `x > 0` with `x` in metres is an error, as `x > 5` is. Zeros of different scales are different values (0 degC is 273.15 K, 0 degF is 255.37 K, 0 dB is a ratio of 1), and only the unit says which one is meant. `==`, `!=`, `<`, `<=`, `>`, `>=`, `≈`, `approx`, `assert(a, b)`, `phs check` and transpiled code all follow the same rule, and its error texts say what to write:\n\n");
    md.push_str("| Comparison | Answer | Write instead |\n");
    md.push_str("| :--- | :--- | :--- |\n");
    md.push_str("| `x > 0` with `x = 2 m` | error: \"cannot compare 2.0 m with the plain number 0: a zero needs a unit, write `x > 0 m` (for a temperature point or a level, each scale's zero is a different value: 0 degC is 273.15 K, 0 dB is a ratio of 1)\" | `x > 0 m` |\n");
    md.push_str("| `x > 5` with `x = 2 m` | error: \"... a number compared with a quantity needs a unit, write `x > 5 m`\" | `x > 5 m` |\n");
    md.push_str("| `t > 0` with `t = 20 degC` | error: the zero message | `t > 0 degC` (or `t > 273.15 K`, the same point) |\n");
    md.push_str("| `30 deg > 0`, `1 rad > 0.5` | error: an angle is a dimension in a comparison, in either angle mode | `30 deg > 0 deg`, `1 rad > 0.5 rad` |\n");
    md.push_str("| `20 dB == 100` | error: \"cannot compare 20.0 dB with the plain number 100: write the level with its unit (`x > 20 dB`) or compare the ratio explicitly (`(x => unity) > 100`)\": whether 100 is a ratio, a power ratio or 100 dB is written nowhere | `20 dB > 10 dB`; `(20 dB => unity) == 100` is true |\n");
    md.push_str("| `5 dB > 0`, `0 dB == 0` | error: the zero message | `5 dB > 0 dB` |\n");
    md.push_str("| `5 delta_degC < 20 degC`, `5 delta_degC == 5 degC` | error: \"cannot compare a temperature point (`20.0 degC`) with a temperature interval (`5.0 delta_degC`): ...\": an interval (`delta_degC`, `delta_degF`, any unit the catalog flags `interval`) is how far apart two points (`degC`, `degF`) are, not where one is; `max`, `min`, a vector and `linspace` refuse the pair too. An interval times a ratio (`2`, `50 %`), an interval plus or minus an interval, and a point minus a point (printed in `K`) are intervals: `(20 degC - 10 degC) < 20 degC` is refused too; a step through another dimension (`x / 1 m * 1 m`) loses the kind. A `K` or `degR` that comes out of a point (`20 degC => K`, `68 degF => degR`), or such a point moved by an interval, is a known point: `(20 degC => K) < 5 delta_degC` is refused, two of them make an interval (`T2 - T1`), and so does one with a `degC` (`20 degC - (10 degC => K)` is 10 K; `20 degC + (10 degC => K)` is refused). A `K` or `degR` written by hand is of unknown kind (it may be an absolute temperature or a difference), and so is its sum with anything, a scaled point (`T * 2`) and a sum of two points (`(T1 + T2) / 2`, an average): `20 degC > 10 K`, `(300 K + 5 delta_degC) < 40 degC` and `(30 degC - 20 degC) > 5 delta_degC` are true | `T2 - T1 > 5 delta_degC`: compare a difference of two points with the interval. `x => K` does not make an interval a point: an interval in K is still an interval (`(5 delta_degC => K) < 20 degC` is refused); a point moved by the interval is a point, `T1 + 5 delta_degC` |\n");
    md.push_str("| `20 degC => delta_degC`, `5 delta_degC => degC` | error: \"cannot convert a temperature point (`20.0 degC`) to a temperature interval (`delta_degC`): a point says where, an interval says how far ...\" (and the reverse): it read the point's absolute value (293.15 delta_degC) or the interval as kelvin above absolute zero (-268.15 degC). A point converted to `K` is still a point: `T = 20 degC => K; T => delta_degC` is refused too. `10 K => delta_degC` and `5 delta_degC => K` convert, each keeping its kind: an interval in K is still an interval, a `K` written by hand stands for either | a difference of two points, `(20 degC - 0 degC) => delta_degC` (20 delta_degC); a point moved by an interval, `T1 + 5 delta_degC` |\n");
    md.push_str("| `50 % == 0.5`, `1 % > 0`, `3 ppm == 3e-6`, `(2 m / 1 m) > 1` | true: a dimensionless ratio in any unit (not a level) compares with plain numbers by its ratio | |\n\n");
    md.push_str("A test against zero with a tolerance writes the tolerance in the unit of `x`: `abs(x) < 1e-9 m`.\n\n");
    md.push_str("#### Conditions\n\n");
    md.push_str("A condition is a Bool: `True`, `False`, a comparison, or `and`, `or`, `not` of those. This holds wherever PHS reads one: `if c then a else b`, `c ? a : b`, `while c { ... }`, `if c then return v`, `@requires(c, \"...\")`, `@ensures(c, \"...\")`, a conditional breakpoint of `phs debug`, the operands of `and`, `or` and `not`, and `assert(c)`. Anything else is an error that names what it got, after \"the condition of `if` needs a Bool (True or False), got\" (the place changes: `while`, `? :`, `@requires`, \"the left side of `and`\"...):\n\n");
    md.push_str("| The condition is | The error says | Write instead |\n");
    md.push_str("| :--- | :--- | :--- |\n");
    md.push_str("| a number, `if n` with `n = 3` | a Number (3.0): a number is not a condition; compare it, e.g. `x != 0` | `if n != 0` |\n");
    md.push_str("| a quantity, `if x` with `x = 2 m` | a Quantity (2.0 m): a quantity is not a condition; compare it, e.g. `x != 0 m` | `if x != 0 m` |\n");
    md.push_str("| the text `\"true\"` or `\"false\"` | a String (\"true\"): text is not a condition; the Bool literals are True and False | `if True` |\n");
    md.push_str("| other text, `if s` with `s = \"on\"` | a String (\"on\"): text is not a condition; compare it, e.g. `s == \"on\"` | `if s == \"on\"` |\n");
    md.push_str("| a name with no value, `while true` | `true` has no value; the Bool literals are True and False | `while True` |\n");
    md.push_str("| a vector, a range, a function, None, a sigma bound, an equation, a matrix, a plot | a Vector: a Vector is not a condition (and so on) | the comparison that is meant |\n\n");
    md.push_str("A number is not a condition because \"zero is false\" is a convention the reader cannot see, and the zero of a quantity depends on its unit (above). `phs check` reports the same error without running the program wherever it knows the type of the condition (a literal, a variable assigned one, a parameter with a unit, a name with no value); where it does not, the error comes when the line runs.\n\n");

    md.push_str("#### Operator precedence\n\n");
    md.push_str("Tightest first; the operators of one row bind equally and, where they repeat, from left to right.\n\n");
    md.push_str("| Operators | Reading |\n");
    md.push_str("| :--- | :--- |\n");
    md.push_str("| `^`, unary `-` | `-2 ^ 2` is `-(2 ^ 2)`, -4; a power of a power needs parentheses: `(2 ^ 3) ^ 2` or `2 ^ (3 ^ 2)` |\n");
    md.push_str("| `*`, `/`, implicit multiplication | `6 m / 2 * 3` is 9 m; `2 3 m` is 6 m |\n");
    md.push_str("| `+`, `-` | `a - b + c` is `(a - b) + c` |\n");
    md.push_str("| `=>` | converts everything to its left: `1 m + 2 m => cm` is 300 cm; the target is a unit |\n");
    md.push_str("| `==`, `!=`, `<`, `<=`, `>`, `>=`, `≈` | one per expression: `0.1 + 0.2 == 0.3` is true |\n");
    md.push_str("| `..` | one per expression; each endpoint is a whole expression: `0 m .. 10 m => km` is `0 m .. 0.01 km` |\n");
    md.push_str("| `: spec` | formats the whole expression: `0.1 + 0.2: .3f` |\n");
    md.push_str("| `not` | `not a + b > c` is `not ((a + b) > c)` |\n");
    md.push_str("| `and` | |\n");
    md.push_str("| `or` | |\n");
    md.push_str("| `c ? a : b` | |\n");
    md.push_str("| `where` | |\n\n");
    md.push_str("Two forms are errors that say which parentheses to write. A `+` or `-` after `=> unit`: `x => km - 5 m` cannot subtract from the unit, and the standard order does not say `(x => km) - 5 m`, so write that. A chain of comparisons: `a < b < c` would compare the `True` or `False` of `a < b` with `c`, so write `a < b and b < c`. The strings the symbolic builtins read (`deriv`, `integral`, `limit`, ...) follow the same order: `deriv(\"-x^2\", \"x\")` is `-2 * x`, and `x^2^3` needs parentheses there too; in them an exponent may carry its own sign (`e^-x`) and `**` is `^`.\n\n");

    md.push_str("### 1.2 Function Definitions & Docstrings\n");
    md.push_str("Functions can be defined with or without the optional `fn` keyword. Unit constraints on parameters are checked automatically.\n\n");
    md.push_str("```phs\n");
    md.push_str("/// Computes kinetic energy in Joules\n");
    md.push_str("/// @param m Mass of the body in kg\n");
    md.push_str("/// @param v Velocity of the body in m/s\n");
    md.push_str("/// @returns Energy in Joules\n");
    md.push_str("fn E_k(m: kg, v: m/s) = 0.5 * m * v^2\n\n");
    md.push_str("# Direct mathematical function syntax (without 'fn')\n");
    md.push_str("P(x, y) = 100.0 kPa * sin(x / 1.0 m) * cos(y / 1.0 m)\n");
    md.push_str("```\n\n");

    md.push_str("### 1.3 Control Flow & Local Bindings\n");
    md.push_str("```phs\n");
    md.push_str("pressure = 75.0 kPa\n");
    md.push_str("doubled = x * 2.0 where x = 10.0 m\n");
    md.push_str("status = if pressure > 50.0 kPa then \"High Pressure\" else \"Normal Pressure\"\n");
    md.push_str("doubles = for x in 1 .. 4 { x * 2 }         # [2.0, 4.0, 6.0]: the end of a range is exclusive\n");
    md.push_str("counter = 0\n");
    md.push_str("while counter < 3 {\n  counter = counter + 1\n}\n");
    md.push_str("fn clip(x: m) =\n  if x > 5 m then return 5 m   # a function body may be an indented block\n  return x\n");
    md.push_str("```\n\n");
    md.push_str("A `while` loop stops with the error \"while loop did not converge after N iterations\" after `[Settings] max_while_iterations` iterations (default 10000, at least 1), as `max_loop_iterations` (default 1000000) bounds the range or vector a `for` loop may build (section 1.6).\n\n");
    md.push_str("A decorator goes on the line before a function definition: `@requires(cond, \"message\")`, `@ensures(cond, \"message\")`, `@range(var, lo, hi)` (the same as a `@requires` for each bound), `@stable`, `@experimental` and `@implicit_units`; `@precision(n)` goes on a variable assignment instead.\n\n");
    md.push_str("A format spec follows an expression after a colon (`x: .3f`): `.Nf` and `.Ne` (N decimals, fixed or scientific), `base`, `frac` (`0.75: frac` is `3/4`) and `ifrac` (`3.25: ifrac` is `3 1/4`). Any other word after the colon is a parse error (`expected format_spec`).\n\n");

    md.push_str("### 1.4 Imports & Domain Modules\n");
    md.push_str("```phs\n");
    md.push_str("use solve, deriv, integral from calc\n");
    md.push_str("use plot, plot3d, export3d from plot\n");
    md.push_str("use linspace, gradient, trapz from array\n");
    md.push_str("```\n\n");
    md.push_str("`use a, b from \"lib\"` (also `use * from \"lib\"` and `use a as b from \"lib\"`) imports from the module file `lib.phs`. A module is a program of its own:\n\n- It runs once per interpreter (again only when its file changed), whole and in definition order, in an environment of its own: the importer's names never reach it. With `lib.phs` holding `k = 2`, `r = 3*k` and `f(x) = k*x`, the program `k = 10; use r, f from \"lib\"` gets `r` = 6 and `f(1)` = 2.\n- An imported value is the value the module computed, so a measurement imported twice is one measurement. An imported function sees the names of its module and its parameters; a function you pass to it keeps seeing yours, and a function it returns keeps its module.\n- Errors name the module: a name it does not define, a cyclic import (`a -> b -> a`), a file that cannot be parsed, and a module that binds a reserved name (section 1.5): a module with `pi = 3` makes every import from it an error, whichever name is imported.\n\n");

    md.push_str("### 1.5 Names: variables, `pi` and the constants of the catalog\n");
    md.push_str("A bare name resolves in one order, which the interpreter, the text of `integral` and `limit`, and `phs check` follow: a parameter, a `where` binding or a `for` variable, then a variable or a function of the program; then `pi` (or `π`), the number π; then a constant of the catalog in force, a quantity in the unit the catalog gives it; then a unit (`J` alone is one joule). Any other name is an error when its line runs: `` `foo` has no value `` (with the likely fix when there is one: a variable two edits away, a unit one edit away, a function of PHS written as a value). `phs check` reports it before the run only where the name meets a quantity (`5 foo`, `x + foo`).\n\n");
    md.push_str("```phs\n");
    md.push_str("area = pi * (2 m)^2                                   # 12.566 m^2\n");
    md.push_str("rt = molar_gas_constant * 300 K => J/mol              # 2494.3 J/mol\n");
    md.push_str("photon = planck_constant * speed_of_light_in_vacuum / (500 nm) => eV   # 2.48 eV\n");
    md.push_str("```\n\n");
    md.push_str("The constants are the `[Constants]` of the catalog in force, by their catalog names: the embedded catalog (411 CODATA values, with no uncertainties), a project's `physure.conf`, a frozen file, or the registry a binding evaluates for. An override or a frozen configuration changes them. Only the catalog's own names are constants: `e`, `c`, `k` and `R` are not (write `exp(1)`, `speed_of_light_in_vacuum`, `boltzmann_constant`, `molar_gas_constant`), and `h`, `g`, `G` are units (hour, gram, gauss). Seven names are a unit and a constant at once (`bohr_radius`, `electron_mass`, `electron_volt`, `planck_length`, `planck_mass`, `planck_temperature`, `planck_time`): the catalog gives both one value (a frozen file or a unit system where they differ is refused; a `physure.conf` where they differ loses the constant, with a message), so `2 bohr_radius` (the unit) and `2 * bohr_radius` (the constant) are the same length. A constant carries no uncertainty: a catalog line is `name = number unit`, and one written with `+/-` is an error when it is used.\n\n");
    md.push_str("Binding one of these names is an error, whatever binds it: `pi = 3`, `f(pi) = ...`, `for pi in ...`, `... where pi = 3`, a function called `pi`, an import of a module that defines it, a value a host passes under that name. The catalog in force decides which names those are, so a `physure.conf` or a frozen file that adds a `[Constants]` entry makes a script that binds that name an error under that configuration only. `phs transpile` cannot read a catalog when the generated code runs: it writes each constant's value at generation, listed in a comment at the top of the file. Section 1.7 lists the other names that can never be bound.\n\n");
    md.push_str("### 1.6 Settings that change a run\nThe `[Settings]` of the frozen file in force (`phs conf`), or else of the `physure.conf` in the working directory, govern these. A key that is not set takes its default, which is the behaviour from before the key existed (but for the seed, below).\n\n| Key | Default | What it governs |\n| :--- | :--- | :--- |\n| `propagation_mode` | `correlated` | how uncertainties combine: `correlated`, `uncorrelated`, `monte_carlo` or `unscented` |\n| `angle_mode` | `dimensionless` | how a conversion reads the radian and the steradian: `dimension` makes the angle a dimension like any other |\n| `parallel_threshold` | `10000` | the element count from which a `for` expression is evaluated in parallel |\n| `max_loop_iterations` | `1000000` | the ceiling on the elements one `for` range or one `parallel_map` input vector may materialize |\n| `max_pipeline_steps` | `1000` | the ceiling on the steps one pipeline execution may run |\n| `approx_rel_tol` | `1e-3` | the relative tolerance of `≈` and the default of `approx(a, b, rel)` |\n| `asymmetric_shape` | `dimidiated` | what an asymmetric uncertainty means: `dimidiated` (equal area) or `fechner` (equal height) |\n| `max_while_iterations` | `10000` | the ceiling of one `while` loop (at least 1) |\n| `monte_carlo_samples` | `1000` | the samples a Monte Carlo measurement draws (2 to 10000000) |\n| `monte_carlo_seed` | `0` | the seed of the Monte Carlo draws, or `random` |\n| `default_dof` | `inf` | the degrees of freedom of an uncertainty that declares none (`dof`, `coverage_factor`, `expanded`) |\n| `display_significant_digits` | `15` | the significant digits of a printed decimal number (1 to 17; 17 prints every number exactly); not the scientific form |\n| `display_scientific_below` | `1e-4` | below this magnitude a number prints in scientific notation (1e-6 to 1) |\n| `display_scientific_from` | `1e16` | from this magnitude a number prints in scientific notation (finite, at least 1) |\n| `uncertainty_digits` | `gum` | the significant figures of a printed uncertainty: `gum` (the GUM rule) or a count from 1 to 17; the value is rounded to the same decimal place |\n\n**Monte Carlo draws are reproducible by default.** Under `propagation_mode = monte_carlo` each unit of evaluation draws one stream from the seed: a program run (`phs file.phs` and its viewers), a REPL session, a request of the editor daemon, one start of `phs serve`, a document of the language server. So the same program gives the same samples on every run, and two measurements of one run are independent. `monte_carlo_seed = random` draws operating-system entropy, different on every run (`phs conf status` warns that a frozen file with this setting is not reproducible). `phs eval --seed N` wins over the setting, and the JSON says which seed was used and where it came from. A `for` loop or `parallel_map` in `monte_carlo` mode runs on one thread, so its values never depend on the number of threads.\n\n**Printed text.** `@precision` wins over the display keys, and `x: base` follows the digits and thresholds without GUM rounding. The keys do not govern `format()` with a spec, `frac` and `ifrac`, plot axes or the symbolic printer. With `display_significant_digits = 6` and `uncertainty_digits = 3`, `x = 1/3` prints `0.333333` (by default `0.333333333333333`) and `10.0 +/- 0.15 m` prints `10.000 ± 0.150 m` (by default `10.0 ± 0.2 m`).\n\nSix old keys are accepted and do nothing: `default_output`, `auto_simplify`, `default_system`, `readable_representation`, `verbose`, `mkml_recursion_limit`. `phs conf status` warns where a file of yours sets one.\n\n");

    md.push_str("### 1.7 Reserved names\n");
    md.push_str("A program can never bind a reserved name: not as a variable, a parameter, a function name, a `for` variable, a `where` binding or an import alias. The interpreter refuses it just before the statement runs, and `phs check` reports it before the program runs, with the code `reserved-name`; the message says what the name is and what to do:\n\n");
    md.push_str("| Class | Names |\n| :--- | :--- |\n");
    md.push_str(&format!("| Keywords | {} |\n", code_list(&physure_script::reserved::KEYWORDS)));
    md.push_str(&format!("| Statement words | {} |\n", code_list(&physure_script::reserved::STATEMENT_WORDS)));
    md.push_str(&format!("| Literals | {} |\n", code_list(&physure_script::reserved::LITERALS)));
    md.push_str(&format!("| Functions of the core | {} |\n", code_list(&physure_script::reserved::CORE_FUNCTIONS)));
    md.push_str(&format!("| Functions of `calc` | {} |\n", module_functions("calc")));
    md.push_str(&format!("| Functions of `array` | {} |\n", module_functions("array")));
    md.push_str(&format!("| Functions of `plot` | {} |\n", module_functions("plot")));
    md.push_str("| Constants | `pi`, `π` and every constant of the catalog (section 1.5) |\n\n");
    md.push_str("```phs\n");
    md.push_str("max = 3          # error: `max` is a function of PHS and cannot be bound as a variable; choose another name\n");
    md.push_str("use = 3          # error: `use` is a word of the language and cannot be bound as a variable; choose another name\n");
    md.push_str("```\n\n");
    md.push_str("* The functions of a module are reserved from the `use` that imports them: `use * from calc` reserves all of `calc`, `use solve from calc` reserves `solve`, and `use solve as sv from calc` reserves `sv` and leaves `solve` free. Importing a function over a name the program already holds, or that a host or a plugin registered, is an error too.\n");
    md.push_str("* Not reserved: unit names (`m`, `s`, `kg`), `e`, the words of a format (`base`, `frac`).\n");
    md.push_str("* A value a host gives a program, and the arguments of an equation call (`eq(sigma=5, A=2)`), are local to the run and never hide a call, so they may be named like a function (`sigma`, `max`, `dof`); a keyword, a literal, `pi` and the constants are still refused there.\n");
    md.push_str("* A host function or a plugin function cannot be installed under a reserved name: a call would reach the builtin first.\n");
    md.push_str("* In a symbolic text (`deriv`, `integral`, `solve`, ...), the keywords, the literals and the functions the symbolic parser knows (`sin`, `log`, `deriv`, `integral`, ...) are not symbols; `sigma`, `max`, `min`, `dof` and `sec` are.\n\n");

    md.push_str("---\n\n");
    md.push_str("## 2. 3D WebGL Surface Visualization & Mesh Export\n\n");
    md.push_str("Physure includes native 3D physical surface rendering (WebGL 100% offline) and CAD/3D mesh export.\n\n");
    md.push_str("```phs\n");
    md.push_str("use plot3d, export3d from plot\n\n");
    md.push_str("fn P(x, y) = 100.0 kPa * sin(x / 1.0 m) * cos(y / 1.0 m)\n");
    md.push_str("rango_x = -2.0 m .. 2.0 m\n");
    md.push_str("rango_y = -2.0 m .. 2.0 m\n\n");
    md.push_str("# 1. Render interactive 3D WebGL viewer\n");
    md.push_str("plot3d(P, x: rango_x, y: rango_y, title: \"Pressure Surface Distribution P(x, y)\")\n\n");
    md.push_str("# 2. Export standard 3D CAD meshes\n");
    md.push_str("export3d(P, x: rango_x, y: rango_y, file: \"mesh.stl\", format: \"stl\")\n");
    md.push_str("export3d(P, x: rango_x, y: rango_y, file: \"mesh.obj\", format: \"obj\")\n");
    md.push_str("export3d(P, x: rango_x, y: rango_y, file: \"mesh.gltf\", format: \"gltf\")\n");
    md.push_str("export3d(P, x: rango_x, y: rango_y, file: \"mesh.ply\", format: \"ply\")\n");
    md.push_str("```\n\n");

    md.push_str("---\n\n");
    md.push_str("## 3. Built-in Function Modules\n\n");
    md.push_str("| Domain / Module | Function | Description | Example |\n");
    md.push_str("| :--- | :--- | :--- | :--- |\n");
    md.push_str("| `core` | `sqrt(x)` | Square root | `sqrt(16.0 m^2)` |\n");
    md.push_str("| `core` | `sin(x)`, `cos(x)`, `tan(x)`, `sec(x)`, `csc(x)`, `cot(x)`, `erf(x)` | Trigonometric functions (of an angle or a plain number); `erf`, the error function (of a plain number) | `sin(3.14159 / 2)`, `sec(60 deg)` |\n");
    md.push_str("| `core` | `exp(x)`, `ln(x)`, `log(x)` | Exponents and logarithms | `ln(10.0)` |\n");
    md.push_str("| `core` | `abs(x)` | Absolute value | `abs(-5.0 m)` |\n");
    md.push_str("| `core` | `round(x, n)` | Round to n decimal places, ties away from zero; `n` is a whole, plain number, negative to round to tens (`round(1.5 m, 1 s)` and `round(x, 2.7)` are errors). The uncertainty and its degrees of freedom are kept; a place finer than the value has digits for leaves it as it is (`round(1.5 m, 400)` is `1.5 m`), one above every digit gives 0 | `round(3.14159, 2)` |\n");
    md.push_str("| `core` | `min(a, b, ...)`, `max(a, b, ...)` | The smallest or largest of values of one dimension, in the unit it was written in; one vector argument is the extremum of its elements. Values of different dimensions are an error (`max(1 m, 1 s)`, `min(1 m, 2)`, `max(1 rad, 1)`, a level and a plain number `max(20 dB, 2)`): compare values of one dimension | `max(1 m, 30 cm)`, `min(vector(3 s, 2 s))` |\n");
    md.push_str("| `core` | `vector(a, b, ...)`, `[a, b, ...]` | A vector. Its numbers and quantities share one dimension, in any of its units; `vector(1 m, 2 s)` is an error, and so is any vector that would mix dimensions, whatever builds it (an elementwise operation such as `2 m ^ vector(1, 2)`, a `for`, `parallel_map`, `transpose`, a host function): put each dimension in its own vector. The rows of a matrix may differ from one another (`[[1 m, 2 m], [1 s, 2 s]]`), not within a row | `[1 m, 2 km]` |\n");
    md.push_str("| `calc` | `solve(eq, target)` | Symbolic equation solver | `solve(\"P = F / A\", \"F\")` |\n");
    md.push_str("| `calc` | `deriv(expr, var)` | Symbolic derivative | `deriv(\"0.5 * m * v^2\", \"v\")` |\n");
    md.push_str("| `calc` | `integral(expr, var)` | Symbolic integral | `integral(\"m * g\", \"h\")` |\n| `calc` | `integral(expr, var, a, b)` | Definite integral (closed form confirmed numerically, or tanh-sinh quadrature with an error estimate) | `integral(\"v\", \"t\", 0 s, 1 h)` |\n");
    md.push_str("| `calc` | `limit(expr, var, point, side?)` | Limit (value at a point of continuity, or Richardson extrapolation with a convergence check); two-sided, or from one side with `side` `\"+\"` (right) or `\"-\"` (left) | `limit(\"sin(x)/x\", \"x\", 0)`, `limit(\"1/x\", \"x\", 0, \"+\")` |\n");
    md.push_str("| `array` | `linspace(a, b, n)` | Vector generation: `a` and `b` numbers or quantities of one dimension, the points in the unit of `a` (`linspace(0 m, 1 km, 3)` is `0 m, 500 m, 1000 m`); `n` is a whole, non-negative plain number (50 when it is left out) | `linspace(0.0 m, 10.0 m, 100)` |\n");
    md.push_str("| `array` | `gradient(y, x)` | Numerical derivative dy/dx | `gradient([1, 4, 9] Pa, [1, 2, 3] m)` |\n");
    md.push_str("| `array` | `trapz(y, x)` | Numerical integration (area) | `trapz([1, 2, 3] N, [0, 1, 2] m)` |\n\n");
    md.push_str("The functions of `calc`, `array` and `plot` need `use name from module` first (`matrix` is another name of `array`); the functions of the core do not. `log(x)` is the base-10 logarithm and `ln(x)` the natural one.\n\n");
    let table = md[md.find("## 3. Built-in Function Modules").unwrap_or(0)..].to_string();
    let undescribed = |names: Vec<&str>| -> String {
        let mut rest: Vec<&str> = names.into_iter().filter(|n| !table.contains(&format!("{n}("))).collect();
        rest.sort_unstable();
        rest.dedup();
        code_list(&rest)
    };
    md.push_str("Functions this table does not describe, by name only:\n\n");
    md.push_str(&format!("- core: {}\n", undescribed(physure_script::reserved::CORE_FUNCTIONS.to_vec())));
    for domain in ["calc", "array", "plot"] {
        md.push_str(&format!("- `{domain}`: {}\n", undescribed(physure_script::builtins::domain_members(domain).expect("a built-in module").to_vec())));
    }
    md.push_str("\n");
    md.push_str("#### Definite integrals\n\n");
    md.push_str("`integral(expr, var, a, b)` (after `use integral from calc`) is the definite integral of `expr` over `var` from `a` to `b`; `integral(expr, var)` is the symbolic antiderivative.\n\n");
    md.push_str("- **Bounds**: a number, a quantity, `\"inf\"` or `\"-inf\"`, or a name or an expression written as text (`pi`, `\"pi/2\"`, `\"bohr_radius\"`, a variable of the program). A name that resolves to nothing is an error, never 0. A quantity bound makes `var` a quantity of that unit; the other bound must have the same dimension, or be a plain `0` or an infinity. A temperature point or a level is not a bound.\n- **Names**: the integrand sees the program's variables (and a function's parameters). A free name resolves as everywhere in PHS (section 1.5): a variable, `pi`, a constant of the catalog, a unit; any other name is an error.\n- **Result**: a quantity in (unit of `expr`) times (unit of `var`) whenever a unit or an uncertainty is involved, otherwise a number. With `v = 3 m/s`, `integral(\"v\", \"t\", 0 s, 1 h)` is `10800 m`.\n- **Uncertainty** propagates, from the program's uncertain variables and from uncertain bounds, and the result stays correlated with them.\n- **Method**: the closed form `F(b) - F(a)` when the symbolic engine has an antiderivative *and* the quadrature confirms it, so a closed form that jumps across a pole is refused (`integral(\"x^(-2)\", \"x\", -1, 1)` is an error, not -2). Otherwise tanh-sinh quadrature with an error estimate: accepted when two successive levels agree within a relative 1e-12 of max(|I|, the integral of |f|), from level 4 on, with at most 20000 samples per piece. An infinite end is mapped by x = c ± (1 - u)/u.\n- **Refused, not guessed**: a singularity at a non-zero end (`1/sqrt(1-x)` on [0, 1]: substitute so that it sits at 0), a jump or a kink inside the interval (split the interval there), `sin(1/x)` next to 0, an integrand that decays too slowly towards an infinite end. An integrand that cannot be evaluated, or is not finite, at a sample is an error.\n- **Known failure mode**: a peak much narrower than the spacing of the first levels' samples is never sampled, and every level agrees on a wrong value: a Gaussian of width 1e-4 at x = 0.3 on [0, 1] integrates to a confident 0. Split the interval around a known peak.\n\n");
    md.push_str("#### Limits\n\n`limit(expr, var, point)` (after `use limit from calc`) is the limit of `expr` as `var` tends to `point`, from both sides; `limit(expr, var, point, \"+\")` is the limit from the right (`var -> point+`) and `\"-\"` from the left, also written `side=\"+\"`. The symbolic engine has no limit: the answer is numeric, and it is given only when it converged; otherwise the call is an error, never a guessed `0` or `inf`.\n\n- **Point**: a number, a quantity, `\"inf\"` or `\"-inf\"`, or a name or an expression written as text (`pi`, `\"pi/2\"`, a variable, a constant of the catalog). A name that resolves to nothing is an error. A quantity point makes `var` a quantity of that unit; a temperature point or a level is refused. Towards an infinite point `var` is a plain number.\n- **Side**: without a side the limit is two-sided and needs `expr` defined on both sides of the point: `limit(\"sqrt(x)\", \"x\", 0)` and `limit(\"x*ln(x)\", \"x\", 0)` are errors (undefined for x < 0: use side `\"+\"`), `limit(\"x*ln(x)\", \"x\", 0, \"+\")` is 0. With a side only that side is sampled, and `expr` must be defined there (`limit(\"sqrt(x)\", \"x\", 0, \"-\")` is an error). A side other than `\"+\"` or `\"-\"` is an error, and so is a side at `\"inf\"` or `\"-inf\"` (approached from one side already). Every other keyword argument of a calc builtin is an error too, never ignored.\n- **Names**: `expr` sees the program's variables (and a function's parameters), as the integrand of `integral` does; any other free name is an error.\n- **Continuous point**: when `expr` calls only `sin`, `cos`, `tan`, `exp`, `ln`, `log`, `sqrt`, `abs`, `min`, `max` and arithmetic (no exponent involving `var`) and its value at the point is defined and finite, and `expr` is defined at the first step of each side approached and at its closest sample (1/2048 of that step from the point), the limit is that value, with the units and the uncertainty the core gives it (`limit(\"2000000+x\", \"x\", 1)` is `2000001`). This holds from one side too: `limit(\"1/(x-1e-9)\", \"x\", 0, \"+\")` is -1e9, its value at 0, where samples from 1/8 down would all lie past the pole. A point outside the domain is never used (`limit(\"ln(x)\", \"x\", 0, \"+\")` is `-inf`, from the samples), nor one isolated from the rest of the domain (`limit(\"sqrt(x^2*(x^2-1e-4))\", \"x\", 0)` is an error: undefined for 0 < |x| < 0.01). Known limitation: a gap in the domain narrower than the closest sample is not seen, and the value at such a point is taken.\n- **Extrapolation**: otherwise (a removable singularity such as `sin(x)/x` at 0, or `floor`, `ceil`, `round`, a comparison, a ternary in `expr`) the samples at `point ± h`, `h = 1/8, 1/16, ...` (12 steps), are extrapolated to `h = 0` (Richardson, by Neville's algorithm) separately on each side. A side is accepted when its error estimate is below `1e-9` of max(|L|, the largest sample) at two successive steps, so a limit of 0 works; the two sides of a two-sided limit must agree to the same tolerance. Where `expr` is undefined at the first step (a boundary of its domain or a pole closer than 1/8), that side starts closer, halving the step up to 20 times: `limit(\"abs(ln(x+0.1))\", \"x\", 0)` is ln 10. Measured: `(1-cos(x))/x^2` at 0 is 0.5 within 5e-11 (its samples cancel), `sin(x)/x` within 1e-15; `limit(\"sin(sqrt(x))/sqrt(x)\", \"x\", 0, \"+\")` is 1.\n- **Infinite point**: `var = ±8, ±16, ±32, ...` (24 steps), extrapolated in `1/var`: `limit(\"1/x\", \"x\", \"inf\")` is 0, `limit(\"(1+1/x)^x\", \"x\", \"inf\")` is e.\n- **Zero and infinity**: samples of one sign falling geometrically give 0 (`x*ln(x)` at 0); samples of one sign growing with non-decreasing increments give `inf` or `-inf`, for a two-sided limit when both sides agree: `limit(\"1/x^2\", \"x\", 0)` is `inf`, `limit(\"1/x\", \"x\", 0)` is an error, `limit(\"1/x\", \"x\", 0, \"+\")` is `inf` and `\"-\"` gives `-inf`.\n- **Uncertainty** propagates: at a continuous point through the core, and an extrapolated limit is a weighted sum of samples formed with the core's arithmetic. An uncertain point where the limit must be extrapolated is refused.\n- **Refused, not guessed**: sides that disagree (`abs(x)/x` at 0, `floor(x)` at 1: ask for one side, `limit(\"floor(x)\", \"x\", 1, \"-\")` is 0), a side where `expr` is undefined (`sqrt(x)` at -1, `sqrt(x)` at 0 without `\"+\"`), oscillation (`sin(1/x)` at 0, `sin(x)` at `\"inf\"`), a change on a scale smaller than the smallest step (`(1-cos(1000*x))/x^2` at 0), and samples that rounding has made equal (`min(x, 100)` at `\"inf\"`).\n\n");
    md.push_str("#### Your functions inside calc texts\n\nThe calc builtins (`deriv`, `integral`, `limit`, `solve`, `simplify`, `series`, `laplace`, `dsolve`, `grad`, ...) and `plot3d`/`plot_field` read a call of one of your functions inside their text by writing its body there, every argument in place of its parameter and in parentheses: with `f(x) = 2*x`, `deriv(\"f(t)\", \"t\")` is 2; with `f(x) = x^2`, `deriv(\"f(2*t)\", \"t\")` is `8 * t` and `deriv(\"f(t) + f(2*t)\", \"t\")` is `10 * t`; nested calls are read too (`g(y) = f(3*y) + y` gives `deriv(\"g(t)\", \"t\")` = `18 * t + 1`). A function is looked up where the builtin is called, then in the program. Refused, naming the function: recursion (`f -> g -> f`), a wrong number of arguments, a parameter with a declared unit, a decorator, an uncertain literal, a body of more than one expression, a body that is not algebra (a comparison, a conditional, text, a vector, `=>`, `..`, a loop), and an imported function whose body reads a name of its module.\n\n");

    md.push_str("---\n\n");
    md.push_str("## 4. Physical Units & Aliases Registry\n\n");
    let mut bases: Vec<&String> = registry.base_units.keys().collect();
    bases.sort();
    md.push_str(&format!("The base units are {}. A unit symbol takes an SI prefix or its spelled-out form (`kPa`, `mm`, `µs`, `kilometer`) unless the catalog marks it `noprefix`. The table lists the derived units and the aliases of the catalog; its dimension column prints the base units of a unit, so it does not tell a level (`dB`, `pH`) from a plain ratio or a temperature point (`degC`) from `K`: `phs unit <symbol>` gives the dimension, the kind and whether the unit is linear.\n\n", code_list(&bases.iter().map(|b| b.as_str()).collect::<Vec<_>>())));
    md.push_str("| Symbol / Alias | Base SI Dimensions |\n");
    md.push_str("| :--- | :--- |\n");

    let mut keys: Vec<&String> = registry.derived_units.keys().collect();
    keys.sort();
    for name in keys {
        let unit = &registry.derived_units[name];
        let dim = unit.base_repr();
        md.push_str(&format!("| `{}` | `{}` |\n", name, if dim.is_empty() { "dimensionless".into() } else { dim }));
    }

    let mut alias_keys: Vec<&String> = registry.aliases.keys().collect();
    alias_keys.sort();
    for alias in alias_keys {
        let target = &registry.aliases[alias];
        if target != alias {
            md.push_str(&format!("| `{}` | alias of `{}` |\n", alias, target));
        }
    }

    md.push_str("\n---\n\n");
    md.push_str("## 5. Greek Letters & Mathematical Symbols\n\n");
    md.push_str("Greek letters are ordinary characters of a name. The second column is what the editor offers when you type the name or the LaTeX form (the completions of `physure-lsp`); those spellings are not names of the language (`delta` and `Δ` are two variables, `\\delta` is a parse error). The language itself reads `π` (`pi`), `Ω` (ohm), `σ` and `±` (in `+/- 2 σ`), `ν` (after an uncertainty, the degrees of freedom) and `∞` (infinity).\n\n");
    md.push_str("| Symbol | Editor completion | Description |\n");
    md.push_str("| :--- | :--- | :--- |\n");
    md.push_str("| `Δ` | `delta`, `Delta`, `\\delta` | Difference / Variation / Change |\n");
    md.push_str("| `σ` | `sigma`, `\\sigma` | Standard deviation / Uncertainty / Stress |\n");
    md.push_str("| `Ω` | `omega`, `Omega`, `\\Omega` | Electric resistance (Ohm) |\n");
    md.push_str("| `π` | `pi`, `\\pi` | Circle constant (3.14159...) |\n");
    md.push_str("| `θ` | `theta`, `\\theta` | Angle / Temperature |\n");
    md.push_str("| `λ` | `lambda`, `\\lambda` | Wavelength |\n");
    md.push_str("| `μ` | `mu`, `micro`, `\\mu` | Micro prefix / Friction / Permeability |\n");
    md.push_str("| `α` | `alpha`, `\\alpha` | Thermal expansion / Alpha coefficient |\n");
    md.push_str("| `β` | `beta`, `\\beta` | Beta coefficient / Ratio |\n");
    md.push_str("| `γ` | `gamma`, `\\gamma` | Heat capacity ratio |\n");
    md.push_str("| `ε` | `epsilon`, `\\epsilon` | Permittivity / Strain |\n");
    md.push_str("| `η` | `eta`, `\\eta` | Efficiency |\n");
    md.push_str("| `ρ` | `rho`, `\\rho` | Density / Electrical resistivity |\n");
    md.push_str("| `τ` | `tau`, `\\tau` | Torque / Time constant |\n");
    md.push_str("| `ϕ` | `phi`, `\\phi` | Magnetic flux / Phase |\n");
    md.push_str("| `ψ` | `psi`, `\\psi` | Wavefunction |\n");
    md.push_str("| `ω` | `\\omega` | Lowercase Angular frequency |\n");
    md.push_str("| `∞` | `infinity`, `\\infty` | Infinity symbol |\n");
    md.push_str("| `±` | `+/-`, `\\pm` | Plus-minus uncertainty |\n");

    md.push_str("\n---\n\n");
    md.push_str("## 6. Transpilation & Integration Targets\n\n");
    md.push_str("Physure scripts (`.phs`) can be transpiled natively into high-performance target code:\n\n");
    md.push_str("```bash\n");
    md.push_str("# Transpile to Python (the generated code uses the physure package)\n");
    md.push_str("phs transpile script.phs --target python --output script.py\n\n");
    md.push_str("# Transpile to Rust\n");
    md.push_str("phs transpile script.phs --target rust --output main.rs\n\n");
    md.push_str("# Transpile to Java\n");
    md.push_str("phs transpile script.phs --target java --output Main.java\n\n");
    md.push_str("# Transpile to TypeScript\n");
    md.push_str("phs transpile script.phs --target ts --output script.ts\n\n");
    md.push_str("# Transpile to JavaScript\n");
    md.push_str("phs transpile script.phs --target js --output script.js\n");
    md.push_str("```\n");

    md
}

fn run_doc_generator(args: &[String]) {
    let md = generate_language_docs_md();
    if args.iter().any(|a| a == "--save" || a == "-s") {
        let out_path = "PHYSURE_LANGUAGE_GUIDE.md";
        if let Err(e) = fs::write(out_path, &md) {
            eprintln!("Failed to save documentation: {}", e);
        } else {
            println!("📄 Language reference specification saved to: {}", out_path);
        }
    } else {
        println!("{}", md);
    }
}

/// The commands named by a flag anywhere in the arguments (and bare `help`/`doc`/`repl`/`daemon`). True when one ran.
fn run_flag_command(args: &[String]) -> bool {
    // With static options a bare word like "help" may name the exported function.
    let explicit_mode = args.iter().any(|arg| matches!(arg.as_str(), "--static" | "--legacy"));
    let has = |names: &[&str]| {
        args.iter().any(|a| (!explicit_mode || a.starts_with('-')) && names.contains(&a.as_str()))
    };
    if has(&["--daemon", "-d", "daemon"]) {
        run_daemon();
    } else if has(&["--version", "-V"]) {
        print_version();
    } else if args.len() < 2 || has(&["--help", "-h", "help"]) {
        print_help();
    } else if has(&["--doc", "doc", "docs", "--docs"]) {
        run_doc_generator(args);
    } else if has(&["--repl", "-r", "repl"]) {
        run_repl();
    } else {
        return false;
    }
    true
}

/// The subcommands named by the first argument. True when one ran.
fn run_subcommand(args: &[String]) -> bool {
    match args[1].as_str() {
        "register-protocol" => {
            if let Err(e) = protocol::register_phs_protocol() {
                eprintln!("Failed to register phs:// protocol: {}", e);
                exit(1);
            }
        }
        "new-plugin" => scaffold::run_new_plugin(args),
        "check" => check::run_check(args),
        "eval" => eval::run_eval(args),
        "unit" => eval::run_unit(args),
        "mcp" => mcp::run_mcp(),
        "export" => export::run_export(args),
        "debug" => debug::run_debug(args),
        "pack" => package::run_pack(args),
        "serve" => server::run_serve(args),
        "upgrade" => upgrade::run_upgrade(args.iter().any(|a| a == "--nightly")),
        _ => return false,
    }
    true
}

/// The text of a script argument: the file it names, or, when it names none, the argument itself as a snippet.
fn read_script_or_snippet(raw_input: &str) -> String {
    if let Ok(content) = fs::read_to_string(raw_input) {
        content
    } else if raw_input.ends_with(".phs") {
        eprintln!("error: file not found '{}'", raw_input);
        exit(1);
    } else {
        raw_input.to_string()
    }
}

/// The label under which a statement's value is shown: for a bare expression, the statement's own source line.
///
/// `format_statement_latex` gives every bare (unassigned) expression statement the
/// same generic "expr" label -- fine for the LaTeX/TUI paths, which also carry
/// `expr_code`/a table column alongside it, but the plain `label = value` card
/// has no other column, so two such statements printed identically with no way to
/// tell which value came from which line. Swap in the statement's own source line
/// (already available from the parser's `Program::lines`) for that one case.
fn display_label(stmt: &physure_script::ast::Statement, line: Option<usize>, code: &str, label: &str) -> String {
    if !matches!(stmt, physure_script::ast::Statement::Expr(_)) {
        return label.to_string();
    }
    line.and_then(|n| code.lines().nth(n.saturating_sub(1)))
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| label.to_string())
}

/// `@precision(N)` decorates a variable assignment; `decorators.rs` already guarantees
/// (at parse time) that when present it's exactly 1 positive whole-number argument, so
/// this only needs to read it back out, not re-validate it.
fn precision_override(stmt: &physure_script::ast::Statement) -> Option<u32> {
    let physure_script::ast::Statement::Assignment(node) = stmt else {
        return None;
    };
    node.decorators
        .iter()
        .find(|d| d.name == "precision")
        .and_then(|d| d.args.first())
        .and_then(|arg| match arg {
            physure_script::ast::Expr::Quantity(q) if q.magnitude > 0.0 && q.magnitude.fract() == 0.0 => Some(q.magnitude as u32),
            _ => None,
        })
}

/// Prints a value the way the terminal shows it: a display text as it is, anything else as a `label = value` card.
fn print_value(shown_label: &str, val: &PhsValue, is_disp: bool, precision_override: Option<u32>) {
    match val {
        PhsValue::String(txt) if is_disp => println!("{}", txt),
        _ if is_disp => {}
        _ => RichRenderer::render_variable_card(shown_label, val, precision_override),
    }
}

/// Runs the program, printing each value as it comes unless a viewer will show them, and returns the steps.
fn run_statements(
    interp: &mut PhsInterpreter,
    program: &physure_script::ast::Program,
    code: &str,
    raw_input: &str,
    i18n: &config::I18nLabels,
    quiet: bool,
) -> Vec<ExecutionStep> {
    let mut steps = Vec::new();
    for (stmt_idx, stmt) in program.statements.iter().enumerate() {
        let (label, expr_code, latex_expr, is_disp) = format_statement_latex(stmt, i18n);
        let line_no = program.lines.get(stmt_idx).copied();
        let shown_label = display_label(stmt, line_no, code, &label);
        let precision_override = precision_override(stmt);

        match interp.run_statement(stmt) {
            Ok(val) if val != PhsValue::None => {
                // A bare (unassigned) expression that evaluates to a String is a print,
                // not a named quantity -- showing it as `"<template source>" = <computed
                // text>` repeats the message twice with a confusing "=" between them. This
                // folds into the same `is_disp` signal the backtick-note convention
                // already used (both mean "render as plain text, not a label=value card"),
                // so both the terminal print below and the HTML report's existing
                // `is_display_text` handling pick it up with no separate fix needed there.
                let is_disp = is_disp
                    || (matches!(stmt, physure_script::ast::Statement::Expr(_)) && matches!(val, PhsValue::String(_)));
                if !quiet {
                    print_value(&shown_label, &val, is_disp, precision_override);
                }

                steps.push(ExecutionStep {
                    label,
                    expr_code,
                    latex_expr,
                    value: val,
                    is_display_text: is_disp,
                    precision_override,
                });
            }
            Ok(_) => {}
            Err(e) => {
                let line_text = line_no
                    .and_then(|n| code.lines().nth(n.saturating_sub(1)))
                    .unwrap_or("");
                RichRenderer::render_runtime_error(raw_input, &e, &expr_code, line_no, line_text);
                exit(1);
            }
        }
    }
    steps
}

/// Ends the process with `code`, running what the C runtime registered with `atexit` on the way out.
///
/// On Windows `std::process::exit` is `ExitProcess`, which skips those handlers, and one of them writes the
/// coverage profile of an instrumented build: every run of `phs` that ended in an exit code (each `phs conf`
/// command, each refusal) recorded nothing, however many tests ran it. The C runtime's `exit` runs the handlers and
/// then ends the process the same way; elsewhere `std::process::exit` already is the C `exit`.
pub(crate) fn exit(code: i32) -> ! {
    #[cfg(windows)]
    {
        extern "C" {
            #[link_name = "exit"]
            fn c_runtime_exit(code: i32) -> !;
        }
        // SAFETY: the C runtime's `exit` accepts any status and does not return; Rust registers no `atexit`
        // handler of its own, so nothing runs that `std::process::exit` would not have allowed.
        unsafe { c_runtime_exit(code) }
    }
    #[cfg(not(windows))]
    std::process::exit(code)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    // `phs conf` first: its own arguments (`--reason help`, `show doc`) must never reach `run_flag_command`, and it
    // exists to inspect a configuration the pre-command check would refuse (it sets the engine file itself).
    if args.get(1).map(String::as_str) == Some("conf") {
        conf::run_conf(&args);
    }
    refuse_an_unusable_configuration();
    if run_flag_command(&args) || run_subcommand(&args) || handle_transpile(&args) {
        return;
    }
    run_script(&args);
}

/// Before anything runs: the configuration in force (a frozen `physure.frozen.conf`, `PHYSURE_CONF`, ...) must be
/// usable, or the program stops with its message on stderr and an exit code that says what kind of problem it is:
/// 1 for the integrity of the file, 2 for resolution, 3 for the engine. Without this the first computation would
/// refuse in the middle of the run. The engine file of the policy `binary` is this executable.
fn refuse_an_unusable_configuration() {
    if let Ok(exe) = env::current_exe() {
        physure_core::frozen::set_engine_file(Some(exe));
    }
    if let Err(e) = physure_core::frozen::ensure_valid() {
        eprintln!("phs: refusing to run: {e}");
        exit(e.exit_code());
    }
}

/// Runs the script (or snippet) named by the first argument and shows the result the way the flags ask.
fn run_script(args: &[String]) {
    let viewer = viewer_for(args);

    let mut raw_input = args[1].as_str();
    if raw_input.starts_with("phs://") {
        raw_input = raw_input.trim_start_matches("phs://").trim_start_matches('/');
    }

    let code = read_script_or_snippet(raw_input);

    let program = match parse_phs(&code) {
        Ok(s) => s,
        Err(e) => {
            RichRenderer::render_parse_error(raw_input, &e, &code);
            exit(1);
        }
    };

    let script_dir = match std::path::Path::new(raw_input).parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => std::path::Path::new("."),
    };
    let mut interp = PhsInterpreter::with_base_dir(script_dir);
    let vars_map = HashMap::new();
    let i18n = PhysureConfig::load().i18n();

    let quiet = viewer != Viewer::Terminal;
    if !quiet {
        RichRenderer::render_header(raw_input);
    }

    let steps = run_statements(&mut interp, &program, &code, raw_input, &i18n, quiet);

    match viewer {
        Viewer::Tui => {
            if let Err(e) = tui::run_tui(&code, &steps, &vars_map) {
                eprintln!("TUI Error: {}", e);
            }
        }
        Viewer::Web => {
            if let Err(e) = web::start_web_server(raw_input, &code, &steps, &vars_map) {
                eprintln!("Web Visualizer Error: {}", e);
            }
        }
        Viewer::Html => {
            let html_output_path = html_report_path(args, raw_input);
            if let Err(e) = html::open_standalone_html(raw_input, &html_output_path, &code, &steps, &vars_map) {
                eprintln!("HTML Report Error: {}", e);
            }
        }
        Viewer::Terminal => RichRenderer::render_summary_box(&vars_map),
    }
}

/// Where a script's values are shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Viewer {
    Tui,
    Web,
    Html,
    Terminal,
}

fn viewer_for(args: &[String]) -> Viewer {
    if args.iter().any(|a| a == "--tui") {
        Viewer::Tui
    } else if args.iter().any(|a| a == "--web") {
        Viewer::Web
    } else if args.iter().any(|a| a == "--view" || a == "--html") {
        Viewer::Html
    } else {
        Viewer::Terminal
    }
}

/// Where the HTML report of a script is written.
///
/// Default: next to the script, same base name -- `calc.phs --html` used to always
/// land in the OS temp dir under a timestamp nobody could predict or find again once
/// the browser tab closed, which defeats the report's own point as a keepable
/// artifact. `-o`/`--output` overrides it; safe to reuse now that `-o` alone no
/// longer also means "transpile" (see `handle_transpile`).
fn html_report_path(args: &[String], raw_input: &str) -> std::path::PathBuf {
    match get_flag_value(args, "--output").or_else(|| get_flag_value(args, "-o")) {
        Some(custom) => std::path::PathBuf::from(custom),
        None if std::path::Path::new(raw_input).exists() => std::path::Path::new(raw_input).with_extension("html"),
        None => std::path::PathBuf::from("physure_report.html"),
    }
}
