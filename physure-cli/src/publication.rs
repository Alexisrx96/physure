//! Standalone deliverables from one completed execution.
use crate::{html, step::ExecutionStep};
use physure_core::frozen::sha256::sha256_hex;
use physure_script::PhsValue;
use serde_json::{json, Value};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Only publish aggregate counts bound to this executable. Raw reports can contain
/// private paths, commands, case descriptions and process output.
pub(crate) fn crucible() -> Option<Value> {
    let path = env::var_os("PHS_CRUCIBLE_REPORT")?;
    let read = || -> Result<Value> {
        let data = fs::read(path)?;
        let report: Value = serde_json::from_slice(&data)?;
        let hash = sha256_hex(&fs::read(env::current_exe()?)?);
        let mut matched = 0;
        let mut passed = 0;
        let total;
        if let Some(cases) = report["cases"].as_array() {
            if report["candidate"]["phs"]["sha256"].as_str() != Some(hash.as_str()) {
                return Err("candidate does not match this executable".into());
            }
            total = cases.len();
            for case in cases {
                let surfaces = case["surfaces"]
                    .as_array()
                    .ok_or("missing surface verdicts")?;
                if let Some(phs) = surfaces.iter().find(|v| v["surface"] == "phs") {
                    matched += 1;
                    if phs["passed"].as_bool().ok_or("missing PHS verdict")? {
                        passed += 1
                    }
                }
            }
        } else {
            let cases = report["results"]
                .as_array()
                .ok_or("unrecognized report format")?;
            total = cases.len();
            for case in cases {
                if case["executable_sha256"].as_str() != Some(hash.as_str()) {
                    continue;
                }
                matched += 1;
                if case["passed"].as_bool().ok_or("missing case verdict")? {
                    passed += 1
                }
            }
        }
        if matched == 0 {
            return Err("no cases match this executable".into());
        }
        Ok(
            json!({"matched":matched,"passed":passed,"other":total-matched,
            "executable":hash,"report":sha256_hex(&data)}),
        )
    };
    Some(read().unwrap_or_else(|e| json!({"error":e.to_string()})))
}

fn tex_text(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str(r"\textbackslash{}"),
            '^' => out.push_str(r"\textasciicircum{}"),
            '~' => out.push_str(r"\textasciitilde{}"),
            '{' | '}' | '&' | '%' | '#' | '_' | '$' => {
                out.push('\\');
                out.push(c)
            }
            _ if c.is_control() => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn tex(title: &str, code: &str, steps: &[ExecutionStep]) -> String {
    use std::fmt::Write;
    let meta = html::extract_metadata(code);
    let mut out=String::from("\\documentclass{article}\n\\usepackage{fontspec,amsmath,geometry}\n\\setlength{\\parindent}{0pt}\n");
    writeln!(
        out,
        "\\title{{{}}}\n\\author{{{}}}\n\\date{{{}}}\n\\begin{{document}}\n\\maketitle",
        tex_text(meta.title.as_deref().unwrap_or(title)),
        tex_text(
            &[meta.author, meta.institution]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
        ),
        tex_text(&meta.date.unwrap_or_default())
    )
    .unwrap();
    if let Some(text) = meta.abstract_text {
        writeln!(
            out,
            "\\begin{{abstract}}{}\\end{{abstract}}",
            tex_text(&text)
        )
        .unwrap();
    }
    let mut n = 0;
    for step in steps {
        if let PhsValue::Plot(plot) = &step.value {
            n += 1;
            writeln!(
                out,
                "\\paragraph{{Figure {n}}} {} (see the HTML report)\\par",
                tex_text(&plot.title)
            )
            .unwrap();
        } else if let PhsValue::String(text) = &step.value {
            writeln!(out, "\\medskip {}\\par", tex_text(text)).unwrap();
        } else {
            // Avoid executing arbitrary TeX in source strings or unit labels.
            writeln!(
                out,
                "\\medskip\\texttt{{{}}}\\par\\noindent\\textbf{{{}}}\\hfill L{}\\par",
                tex_text(&step.expr_code),
                tex_text(&step.display_value()),
                step.line.unwrap_or_default()
            )
            .unwrap();
        }
    }
    out.push_str("\\end{document}\n");
    out
}

fn write_new(path: &Path, data: &str) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(data.as_bytes())?;
    Ok(())
}

fn collect_local_imports(raw_input: &str, record: &Value) -> Result<Vec<(String, String)>> {
    const MAX_IMPORT_BYTES: u64 = 1024 * 1024;
    const MAX_TOTAL_IMPORT_BYTES: u64 = 8 * 1024 * 1024;

    let source_path = Path::new(raw_input);
    if !source_path.is_file() {
        return Err("Local import bundling requires a source file path".into());
    }
    let source_canonical = fs::canonicalize(source_path)?;
    let source_dir = source_canonical
        .parent()
        .ok_or("Source file has no parent directory")?;

    let Some(deps) = record["dependencies"].as_object() else {
        return Ok(Vec::new());
    };

    let mut bundled = Vec::new();
    let mut total_bytes: u64 = 0;

    for (name, value) in deps {
        let expected = value
            .as_str()
            .ok_or_else(|| format!("Invalid dependency entry for '{name}'"))?;
        if expected == "Built in" {
            continue;
        }
        if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("Cannot bundle unavailable dependency '{name}'").into());
        }
        let parts: Vec<&str> = name.split('.').collect();
        if parts.is_empty()
            || parts.iter().any(|part| {
                part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
        {
            return Err(format!("Unsafe dependency name '{name}'").into());
        }
        let mut rel = PathBuf::new();
        for part in &parts[..parts.len() - 1] {
            rel.push(part);
        }
        rel.push(format!("{}.phs", parts[parts.len() - 1]));

        let canonical = fs::canonicalize(source_dir.join(&rel))?;
        if !canonical.starts_with(source_dir) || canonical == source_dir || !canonical.is_file() {
            return Err(format!("Dependency '{name}' resolves outside source directory").into());
        }

        let meta = fs::metadata(&canonical)?;
        if !meta.is_file() {
            return Err(format!("Dependency '{name}' is not a regular file").into());
        }
        if meta.len() > MAX_IMPORT_BYTES {
            return Err(format!("Dependency '{name}' exceeds 1 MiB limit").into());
        }
        total_bytes = total_bytes
            .checked_add(meta.len())
            .ok_or("Bundled dependencies size overflow")?;
        if total_bytes > MAX_TOTAL_IMPORT_BYTES {
            return Err("Bundled dependencies exceed 8 MiB total limit".into());
        }

        let content = fs::read_to_string(&canonical)?;
        if content.len() as u64 > MAX_IMPORT_BYTES {
            return Err(format!("Dependency '{name}' exceeds 1 MiB limit").into());
        }
        if !sha256_hex(content.as_bytes()).eq_ignore_ascii_case(expected) {
            return Err(format!("Dependency '{name}' hash mismatch").into());
        }
        bundled.push((name.clone(), content));
    }

    Ok(bundled)
}

fn bundle(
    dest: &Path,
    raw_input: &str,
    code: &str,
    page: &str,
    steps: &[ExecutionStep],
    record: &Value,
    latex: &str,
) -> Result<()> {
    // Never merge a new run into an older experiment.
    let staging = dest.with_file_name(format!(
        ".physure-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&staging)?;
    let result =
        write_bundle(&staging, raw_input, code, page, steps, record, latex).and_then(|_| {
            if dest.exists() {
                return Err("Output path already exists".into());
            }
            fs::rename(&staging, dest)?;
            Ok(())
        });
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn write_bundle(
    dest: &Path,
    raw_input: &str,
    code: &str,
    page: &str,
    steps: &[ExecutionStep],
    record: &Value,
    latex: &str,
) -> Result<()> {
    let mut files = std::collections::BTreeMap::new();
    let mut write = |name: &str, data: &str| -> Result<()> {
        fs::write(dest.join(name), data)?;
        files.insert(name.to_owned(), sha256_hex(data.as_bytes()));
        Ok(())
    };
    write("experiment.phs", code)?;
    write("report.html", page)?;
    write("report.tex", latex)?;
    write("results.json", &serde_json::to_string_pretty(record)?)?;
    write(
        "environment.lock",
        &serde_json::to_string_pretty(&json!({
            "version":record["version"],"catalog":record["catalog"],"settings":record["settings"],
            "seed":record["seed"],"seal":record["seal"],"dependencies":record["dependencies"]
        }))?,
    )?;
    let mut csv = String::from("line,name,value,standard_uncertainty,unit\r\n");
    let quote = |v: &Value| {
        let s = v.as_str().unwrap_or("");
        let prefix = if s.trim_start().starts_with(['=', '+', '-', '@']) {
            "'"
        } else {
            ""
        };
        format!("\"{prefix}{}\"", s.replace('"', "\"\""))
    };
    for row in record["results"].as_array().ok_or("missing results")? {
        if !row["line"].is_u64()
            || ["value", "u"]
                .iter()
                .any(|k| !row[*k].is_number() && !row[*k].is_null())
        {
            return Err("Invalid measurement record".into());
        }
        csv.push_str(&format!(
            "{},{},{},{},{}\r\n",
            row["line"],
            quote(&row["name"]),
            row["value"],
            row["u"],
            quote(&row["unit"])
        ));
    }
    write("measurements.csv", &csv)?;
    fs::create_dir(dest.join("validation"))?;
    write(
        "validation/checks.json",
        &serde_json::to_string_pretty(&json!({
            "references":record["references"],"diagnostics":record["diagnostics"],"crucible":record["crucible"],"warnings":record["warnings"]
        }))?,
    )?;
    fs::create_dir(dest.join("figures"))?;
    let mut i = 0;
    for step in steps {
        if let PhsValue::Plot(plot) = &step.value {
            i += 1;
            let ext = if plot.svg.trim_start().starts_with("<svg") {
                "svg"
            } else {
                "html"
            };
            write(&format!("figures/{i:02}.{ext}"), &plot.svg)?;
        }
    }
    let capture_local_imports = code
        .lines()
        .any(|line| line.trim() == "# @bundle-imports: local");
    let mut bundled_local_imports = false;
    if capture_local_imports {
        let local_imports = collect_local_imports(raw_input, record)?;
        if !local_imports.is_empty() {
            fs::create_dir(dest.join("dependencies"))?;
            for (name, content) in &local_imports {
                write(&format!("dependencies/{name}.phs"), content)?;
            }
            bundled_local_imports = true;
        }
    }
    let note = if bundled_local_imports {
        "Direct project-local PHS imports are bundled under dependencies/ (opt-in). External dependencies, local catalogs, and external replay remain disabled; environment.lock records run settings for comparison."
    } else {
        "External dependencies and local catalogs are not bundled. environment.lock records run settings for comparison."
    };
    fs::write(
        dest.join("manifest.json"),
        serde_json::to_vec_pretty(&json!({
            "format":1,"sha256":files,"entry":"experiment.phs","profile":"snapshot",
            "note":note
        }))?,
    )?;
    Ok(())
}

fn pdf(dest: &Path, page: &str) -> Result<()> {
    let dir = env::temp_dir().join(format!(
        "physure-pdf-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&dir)?;
    let render = || -> Result<()> {
        fs::write(dir.join("report.html"), page)?;
        let mut choices: Vec<PathBuf> = env::var_os("PHS_BROWSER")
            .map(PathBuf::from)
            .into_iter()
            .collect();
        if choices.is_empty() {
            for key in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
                if let Some(base) = env::var_os(key) {
                    for path in [
                        "Microsoft/Edge/Application/msedge.exe",
                        "Google/Chrome/Application/chrome.exe",
                    ] {
                        choices.push(PathBuf::from(&base).join(path));
                    }
                }
            }
            choices.extend(
                [
                    "chromium",
                    "chromium-browser",
                    "google-chrome",
                    "msedge",
                    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                ]
                .map(PathBuf::from),
            );
        }
        let pdf = dir.join("report.pdf");
        let url =
            url::Url::from_file_path(dir.join("report.html")).map_err(|_| "invalid report path")?;
        let mut child=choices.iter().find_map(|browser| Command::new(browser)
            .args(["--headless","--no-first-run","--disable-background-networking","--no-pdf-header-footer","--virtual-time-budget=3000"])
            .arg(format!("--user-data-dir={}",dir.join("profile").display()))
            .arg(format!("--print-to-pdf={}",pdf.display())).arg(url.as_str())
            .stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok())
            .ok_or("PDF rendering requires Chromium, Chrome or Edge. Set PHS_BROWSER to its executable.")?;
        let start = Instant::now();
        loop {
            let status = child.try_wait().map_err(|e| {
                let _ = child.kill();
                let _ = child.wait();
                e
            })?;
            if let Some(status) = status {
                if !status.success() || !pdf.is_file() {
                    return Err("Browser did not produce a PDF".into());
                }
                break;
            }
            if start.elapsed().as_secs() > 60 {
                let _ = child.kill();
                let _ = child.wait();
                return Err("PDF rendering timed out".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let mut file = fs::File::open(pdf)?;
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)?;
        std::io::copy(&mut file, &mut output)?;
        Ok(())
    };
    let result = render();
    let _ = fs::remove_dir_all(dir);
    result
}

pub(crate) fn export(
    args: &[String],
    title: &str,
    raw_input: &str,
    code: &str,
    steps: &[ExecutionStep],
    theme: &str,
) -> Result<()> {
    let output = |ext: &str| -> Result<PathBuf> {
        if let Some(i) = args.iter().position(|a| a == "-o" || a == "--output") {
            return Ok(args.get(i + 1).ok_or("expected output path")?.into());
        }
        let input = Path::new(raw_input);
        Ok(if input.is_file() {
            input.with_extension(ext)
        } else {
            Path::new("physure_report").with_extension(ext)
        })
    };
    let kind = if args.iter().any(|a| a == "--pdf") {
        "pdf"
    } else if args.iter().any(|a| a == "--tex") {
        "tex"
    } else {
        "physure"
    };
    let dest = output(kind)?;
    if dest.exists() {
        return Err(format!(
            "{} already exists. Choose a new output path.",
            dest.display()
        )
        .into());
    }
    let latex = tex(title, code, steps);
    if kind == "tex" {
        write_new(&dest, &latex)?
    } else {
        let record = crate::insights::collect(title, code, steps);
        let profile = if kind == "pdf" && theme == "presentation" {
            "academic"
        } else {
            theme
        };
        let page = html::render_page(title, code, steps, profile, &record);
        if kind == "pdf" {
            pdf(&dest, &page)?
        } else {
            bundle(&dest, raw_input, code, &page, steps, &record, &latex)?
        }
    }
    println!("Saved  {}", dest.display());
    Ok(())
}
