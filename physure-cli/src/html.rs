use std::env;
use std::fs;
use physure_script::value::{PhsValue, PlotData};
use physure_script::ast::unit_to_latex;
use crate::step::ExecutionStep;
use crate::katex_assets::{KATEX_CSS, KATEX_JS, AUTO_RENDER_JS};
use crate::config::I18nLabels;
use crate::latex::{render_raw_math, format_expr_latex_summary, escape_latex_text, resolve_comparison_latex};

pub(crate) struct ScriptMetadata {
    pub(crate) title: Option<String>,
    pub(crate) author: Option<String>,
    pub(crate) institution: Option<String>,
    pub(crate) date: Option<String>,
    pub(crate) abstract_text: Option<String>,
}

pub(crate) fn extract_metadata(code: &str) -> ScriptMetadata {
    let mut meta = ScriptMetadata {
        title: None,
        author: None,
        institution: None,
        date: None,
        abstract_text: None,
    };
    let mut lines = code.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.starts_with("# @title:") {
            meta.title = Some(trimmed.trim_start_matches("# @title:").trim().to_string());
        } else if trimmed.starts_with("# @author:") {
            meta.author = Some(trimmed.trim_start_matches("# @author:").trim().to_string());
        } else if trimmed.starts_with("# @institution:") {
            meta.institution = Some(trimmed.trim_start_matches("# @institution:").trim().to_string());
        } else if trimmed.starts_with("# @date:") {
            meta.date = Some(trimmed.trim_start_matches("# @date:").trim().to_string());
        } else if trimmed.starts_with("# @abstract:") {
            let mut text = trimmed.trim_start_matches("# @abstract:").trim().to_owned();
            while let Some(rest) = lines.peek().and_then(|l| l.trim_start().strip_prefix("#   ")) {
                text.push(' ');
                text.push_str(rest.trim());
                lines.next();
            }
            meta.abstract_text = Some(text);
        }
    }
    meta
}

pub(crate) fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn base64_encode(input: &str) -> String {
    const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = input.as_bytes();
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

/// `format_float`/`gum_round` both hand back plain-decimal or `1.23e4`-style strings; this
/// turns the latter into `1.23 \times 10^{4}` for LaTeX.
pub(crate) fn sci_notation_to_latex(mut s: String) -> String {
    if s.contains('e') || s.contains('E') {
        let parts: Vec<&str> = s.split(['e', 'E']).collect();
        if parts.len() == 2 {
            s = format!("{} \\times 10^{{{}}}", parts[0], parts[1].trim_start_matches('+'));
        }
    }
    s
}

/// A measurement as LaTeX: its value (GUM-rounded with its uncertainty, if it has one), then its unit.
pub(crate) fn quantity_latex(q: &physure_core::Quantity, precision_override: Option<u32>) -> String {
    let std_dev = q.value.std_dev();
    let val_s = if std_dev > 0.0 {
        // GUM rounding correlates the two, so both come from one call rather than
        // each being formatted to its own independent precision.
        let (mean_s, unc_s) = physure_core::quantity::gum_round(q.value.mean(), std_dev, precision_override);
        format!("({} \\pm {})", sci_notation_to_latex(mean_s), sci_notation_to_latex(unc_s))
    } else {
        match precision_override {
            Some(n) => sci_notation_to_latex(format!("{:.*}", n as usize, q.value.mean())),
            None => sci_notation_to_latex(physure_core::quantity::format_float(q.value.mean())),
        }
    };
    let u_s = unit_to_latex(&q.unit.__repr__());
    if u_s.is_empty() {
        format!("= {}", val_s)
    } else {
        format!("= {}\\; {}", val_s, u_s)
    }
}

/// A vector as LaTeX: all of it, or its first three items, an ellipsis and the last when it is longer than four.
fn vector_latex(v: &[PhsValue], i18n: &I18nLabels) -> String {
    let items: Vec<String> = v.iter().map(|item| {
        let s = format_val_latex(item, i18n, None);
        s.trim_start_matches("= ").to_string()
    }).collect();
    if items.len() > 4 {
        format!("= [{}, \\dots, {}]", items[..3].join(", "), items.last().unwrap_or(&String::new()))
    } else {
        format!("= [{}]", items.join(", "))
    }
}

/// Any other value, from the text it prints as: a Bool, a number with a unit, or else raw math.
pub(crate) fn printed_value_latex(val: &PhsValue, i18n: &I18nLabels) -> String {
    let raw = val.to_string();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed == "True" || trimmed == "False" {
        return format!("= \\text{{{}}}", trimmed);
    }

    let mut parts = trimmed.splitn(2, ' ');
    let first = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("").trim();

    let Ok(num) = first.parse::<f64>() else {
        return format!("= {}", render_raw_math(trimmed, i18n));
    };
    let val_s = sci_notation_to_latex(physure_core::quantity::format_float(num));
    if rest.is_empty() {
        format!("= {}", val_s)
    } else {
        format!("= {}\\; {}", val_s, unit_to_latex(rest))
    }
}

pub(crate) fn format_val_latex(val: &PhsValue, i18n: &I18nLabels, precision_override: Option<u32>) -> String {
    match val {
        PhsValue::Quantity(q) => quantity_latex(q, precision_override),
        PhsValue::Number(n) => format!("= {}", sci_notation_to_latex(physure_core::quantity::format_float(*n))),
        PhsValue::Bool(b) => format!("= \\text{{{}}}", if *b { "True" } else { "False" }),
        PhsValue::Vector(v) => vector_latex(v, i18n),
        PhsValue::Function(func) => {
            match func.body_stmts.last() {
                Some(physure_script::ast::Statement::Expr(e)) => format!("= {}", format_expr_latex_summary(e, i18n)),
                _ => format!("= \\text{{{}}}", escape_latex_text(&func.name)),
            }
        }
        _ => printed_value_latex(val, i18n),
    }
}

/// A figure: a 3D plot (an HTML page) in a frame of its own, any other plot as the SVG itself.
fn plot_figure_html(plot: &PlotData, i18n: &I18nLabels, number: usize, line: Option<usize>) -> String {
    let title = escape_html(&plot.title);
    let svg = plot.svg.trim_start();
    let frame = if svg.starts_with("<!DOCTYPE") || svg.starts_with("<html") {
        let data = base64_encode(&plot.svg);
        format!(r#"<div class="fig-frame-3d"><iframe title="{title}" src="data:text/html;charset=utf-8;base64,{data}" sandbox="allow-scripts"></iframe></div>"#)
    } else {
        format!(r#"<div class="fig-frame">{svg}</div>"#)
    };
    let source = line.map(|n| format!(r##"<a class="origin" href="#L{n}">L{n}</a>"##)).unwrap_or_default();
    let prefix = i18n.fig_prefix;
    format!(
        r#"<figure id="figure-{number}" class="latex-figure">
            <figcaption><span><strong>{prefix} {number}.</strong> {title}.</span>{source}</figcaption>
            {frame}
        </figure>"#
    )
}

/// The math of a step: a comparison with its verdict, or the expression followed by its value.
fn step_math_latex(step: &ExecutionStep, i18n: &I18nLabels) -> String {
    let is_true = matches!(&step.value, PhsValue::Quantity(q) if q.value.mean() > 0.5)
        || matches!(&step.value, PhsValue::Bool(true));

    if let Some(cmp) = resolve_comparison_latex(&step.latex_expr, is_true, i18n) {
        return cmp;
    }
    let mut eval_latex = format_val_latex(&step.value, i18n, step.precision_override);
    if !step.latex_expr.is_empty() && eval_latex.starts_with("= ") {
        let trimmed_expr = step.latex_expr.trim_end();
        if trimmed_expr.ends_with('=') || trimmed_expr.ends_with("\\Rightarrow") {
            eval_latex = eval_latex.trim_start_matches("= ").to_string();
        }
    }
    if step.latex_expr.is_empty() {
        eval_latex.trim_start_matches("= ").to_owned()
    } else {
        format!("{} {}", step.latex_expr, eval_latex)
    }
}

/// The body of the manuscript: prose paragraphs, numbered figures and numbered equations, in the order of the steps.
pub(crate) fn steps_html(steps: &[ExecutionStep], i18n: &I18nLabels) -> String {
    let mut content_html = String::new();
    let mut eq_counter = 1;
    let mut fig_counter = 1;

    for step in steps.iter() {
        if step.is_display_text {
            if let PhsValue::String(ref text) = step.value {
                content_html.push_str(&format!(
                    r#"<div class="latex-prose">
                        <p>{}</p>
                    </div>"#,
                    escape_html(text).replace("\n", "<br/>")
                ));
            }
            continue;
        }

        if let PhsValue::Plot(plot) = &step.value {
            content_html.push_str(&plot_figure_html(plot, i18n, fig_counter, step.line));
            fig_counter += 1;
            continue;
        }

        let math = escape_html(&step_math_latex(step, i18n));
        let source = escape_html(&step.expr_code);
        let link = step.line.map(|n| format!(r##"<a href="#L{n}">L{n}</a>"##)).unwrap_or_default();
        content_html.push_str(&format!(
            r#"<div class="calculation" data-line="{}">
                <div class="input">{link}<code>{source}</code></div>
                <div class="latex-eq-main">\[ {math} \]</div>
                <div class="latex-eq-num">({eq_counter})</div>
            </div>"#, step.line.unwrap_or_default()
        ));
        if let PhsValue::Vector(items) = &step.value {
            if items.len() > 4 {
                let full = escape_html(&step.value.to_string());
                content_html.push_str(&format!("<details><summary>[1 … {}]</summary><code>{full}</code></details>", items.len()));
            }
        }
        eq_counter += 1;
    }
    content_html
}

pub(crate) fn report_page(title: &str, code: &str, steps: &[ExecutionStep], theme: &str) -> String {
    render_page(title, code, steps, theme, &crate::insights::collect(title, code, steps))
}

pub(crate) fn render_page(title: &str, code: &str, steps: &[ExecutionStep], theme: &str, record: &serde_json::Value) -> String {
    let i18n = crate::workflow::labels();
    let evidence = record.to_string().replace('<', "\\u003c");
    let meta = extract_metadata(code);
    let fallback = std::path::Path::new(title).file_name().and_then(|s| s.to_str()).unwrap_or(title);
    let title = escape_html(meta.title.as_deref().unwrap_or(fallback));
    let date = meta.date.unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
    let metadata = [meta.author, meta.institution, Some(date), Some(i18n.footer_engine.to_owned())]
        .into_iter().flatten().filter(|v| !v.is_empty()).map(|v| escape_html(&v))
        .collect::<Vec<_>>().join(" &bull; ");
    let abstract_html = meta.abstract_text.map(|text| format!(
        "<aside><strong>{}</strong><p>{}</p></aside>", i18n.abstract_title, escape_html(&text)
    )).unwrap_or_default();
    let (source_label, print_label, empty) = match i18n.html_lang {
        "es" => ("Código", "Imprimir", "Sin resultados."),
        "fr" => ("Source", "Imprimer", "Aucun résultat."),
        "de" => ("Quelltext", "Drucken", "Keine Ergebnisse."),
        _ => ("Source", "Print", "No results to display."),
    };
    let mut content = steps_html(steps, &i18n);
    if content.is_empty() {
        content = format!("<p>{empty}</p>");
    }
    let lines: String = code.lines().enumerate().map(|(i, line)| {
        format!(r#"<li id="L{}"><code>{}</code></li>"#, i + 1, escape_html(line))
    }).collect();

    let runtime = if matches!(theme, "interactive" | "laboratory") { include_str!("../assets/runtime.json") } else { "null" };
    format!(include_str!("../assets/report.html"),
        evidence = evidence, theme = theme, runtime = runtime,
        analysis = include_str!("../assets/analysis.js"),
        fields = include_str!("../assets/fields.js"),
        sequence = include_str!("../assets/sequence.js"),
        journal = concat!(include_str!("../assets/journal.js"), include_str!("../assets/editorial.js"), include_str!("../assets/illustrations.js"), include_str!("../assets/studio.js"), include_str!("../assets/volume.js"), include_str!("../assets/multivariate.js"), include_str!("../assets/localize.js")),
        journal_styles = concat!(include_str!("../assets/journal.css"), include_str!("../assets/editorial.css"), include_str!("../assets/illustrations.css"), include_str!("../assets/studio.css"), include_str!("../assets/volume.css"), include_str!("../assets/multivariate.css"), include_str!("../assets/localize.css")),
        lab_styles = include_str!("../assets/lab.css"),
        analysis_styles = include_str!("../assets/analysis.css"),
        science = include_str!("../assets/science.js"),
        surface = include_str!("../assets/surface.js"),
        relationships = include_str!("../assets/relationships.js"),
        lab = if matches!(theme, "interactive" | "laboratory") { include_str!("../assets/lab.js") } else { "" },
        science_styles = include_str!("../assets/science.css"),
        lang = i18n.html_lang, document = i18n.manuscript_title,
        tools = include_str!("../assets/report.js"),
        parallel = include_str!("../assets/parallel.js"),
        styles = include_str!("../assets/report.css"),
        evaluations = i18n.sec_evaluations, appendix = i18n.sec_appendix,
        version = env!("CARGO_PKG_VERSION"),
        title = title, metadata = metadata, abstract_html = abstract_html,
        source_label = source_label, print_label = print_label,
        content = content, lines = lines, source_data = base64_encode(code),
        KATEX_CSS = KATEX_CSS, KATEX_JS = KATEX_JS, AUTO_RENDER_JS = AUTO_RENDER_JS,
    )
}

pub fn open_standalone_html(title: &str, output_path: &std::path::Path, code: &str, steps: &[ExecutionStep], theme: &str, auto_open: bool) -> Result<(), Box<dyn std::error::Error>> {
    let i18n = crate::workflow::labels();
    fs::write(output_path, report_page(title, code, steps, theme))?;
    println!("{} {}", i18n.html_generated, output_path.display());
    // Set for CLI integration tests, which must not pop an actual browser window.
    if auto_open && env::var_os("PHS_NO_OPEN").is_none() {
        open::that(output_path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use physure_core::quantity::Quantity;
    use physure_core::units::RationalUnit;

    #[test]
    fn format_val_latex_applies_gum_rounding_to_an_uncertain_quantity() {
        let i18n = crate::workflow::labels();
        let q = Quantity::new_scalar(625.0, 40.0195264839553, RationalUnit::base("J"), None, None);
        let latex = format_val_latex(&PhsValue::Quantity(q), &i18n, None);
        assert!(latex.contains("630"), "expected the GUM-rounded mean, got: {latex}");
        assert!(latex.contains("40"), "expected the GUM-rounded uncertainty, got: {latex}");
        assert!(!latex.contains("40.0195264839553"), "expected no un-rounded uncertainty, got: {latex}");
    }

    #[test]
    fn format_val_latex_respects_a_precision_override() {
        let i18n = crate::workflow::labels();
        let q = Quantity::new_scalar(std::f64::consts::PI, 0.0, RationalUnit::dimensionless(), None, None);
        let latex = format_val_latex(&PhsValue::Quantity(q), &i18n, Some(2));
        assert!(latex.contains("3.14"), "expected 2 decimal places, got: {latex}");
        assert!(!latex.contains("3.14159"), "expected the override to actually apply, got: {latex}");
    }
}
