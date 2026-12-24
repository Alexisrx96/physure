use physure_script::value::{PhsValue, PlotData};
use std::io::{self, IsTerminal};

pub struct RichRenderer;

fn styled(stream: impl IsTerminal, style: &str, text: &str) -> String {
    if stream.is_terminal() && std::env::var_os("NO_COLOR").is_none()
        && std::env::var("TERM").as_deref() != Ok("dumb")
    {
        format!("\x1b[{style}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

impl RichRenderer {
    pub fn render_header(title: &str) {
        println!("{}  {title}\n", styled(io::stdout(), "1;36", "Physure"));
    }

    pub fn render_variable_card(line: Option<usize>, name: &str, val: &PhsValue, precision: Option<u32>) {
        let value = match val {
            PhsValue::Quantity(q) => q.to_string_with_precision(precision),
            PhsValue::Plot(PlotData { ascii, .. }) => {
                println!("{ascii}");
                return;
            }
            _ => val.to_string(),
        };
        let location = line.map(|n| format!("L{n}")).unwrap_or_default();
        let location = styled(io::stdout(), "36", &format!("{location:>5}"));
        let value = styled(io::stdout(), "1", &value);
        println!("{location}  {name} = {value}");
    }

    pub fn render_completion(count: usize) {
        let noun = if count == 1 { "result" } else { "results" };
        println!("\n{}  {count} {noun}", styled(io::stdout(), "1;32", "Completed"));
    }

    pub fn render_parse_error(file: &str, err: &dyn std::fmt::Debug, _code: &str) {
        let raw = format!("{err:?}");
        let message = raw.trim_start_matches("Generic(\"").trim_end_matches("\")")
            .replace("\\n", "\n").replace(['␊', '␍'], "");
        eprintln!("{}  {file}\n{message}", styled(io::stderr(), "1;31", "Syntax error"));
    }

    pub fn render_runtime_error(file: &str, err: &dyn std::fmt::Display, stmt: &str, line: Option<usize>, source: &str) {
        let heading = styled(io::stderr(), "1;31", "Execution error");
        match line {
            Some(n) => eprintln!("{heading}  {file}, line {n}"),
            None => eprintln!("{heading}  {file}"),
        }
        let context = if source.is_empty() { stmt } else { source };
        if !context.is_empty() {
            eprintln!("  | {context}");
        }
        eprintln!("{err}");
    }
}
