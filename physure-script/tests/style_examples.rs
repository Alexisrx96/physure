//! Every PHS fence needs a marker. Use text fences for display-only fragments.
use pest::{error::InputLocation, Parser};
use physure_script::check::{check_source, Severity};
use physure_script::interpreter::eval_phs;
use physure_script::parser::{PhsParser, Rule};

const GUIDE: &str = include_str!("../../docs/tutorials/phs_style.md");

fn verify(marker: &str, source: &str, line: usize) {
    let at = format!("phs_style.md line {line}");
    // The marker quotes the source from the offending token to the end of the example.
    if let Some(suffix) = marker.strip_prefix("parse-error-at ") {
        let prefix = source
            .trim_end()
            .strip_suffix(suffix)
            .unwrap_or_else(|| panic!("{at}: expected source ending in {suffix:?}"));
        let Err(error) = PhsParser::parse(Rule::program, source) else {
            panic!("{at}: expected a syntax error");
        };
        assert_eq!(
            error.location,
            InputLocation::Pos(prefix.len()),
            "{at}: {error}"
        );
        return;
    }
    if let Some(message) = marker.strip_prefix("run-error ") {
        let error = match eval_phs(source) {
            Ok(_) => panic!("{at}: expected failure containing {message:?}"),
            Err(error) => error.to_string(),
        };
        assert!(
            error.contains(message),
            "{at}: expected {message:?} in {error:?}"
        );
        return;
    }

    let errors: Vec<_> = check_source(source)
        .unwrap_or_else(|error| panic!("{at}: {error}"))
        .into_iter()
        .filter(|d| matches!(d.severity, Severity::Error))
        .map(|d| d.code)
        .collect();
    if let Some(code) = marker.strip_prefix("check-error ") {
        assert!(
            errors.contains(&code),
            "{at}: expected {code}, got {errors:?}"
        );
    } else {
        assert!(
            matches!(marker, "good" | "discouraged"),
            "{at}: unknown marker {marker}"
        );
        assert!(errors.is_empty(), "{at}: phs check reported {errors:?}");
        eval_phs(source).unwrap_or_else(|error| panic!("{at}: {error}"));
    }
}

#[test]
fn style_examples_match_the_guide() {
    let mut lines = GUIDE.lines().enumerate();
    let mut count = 0;
    while let Some((index, line)) = lines.next() {
        let Some(marker) = line.trim_end().strip_prefix("<!-- phs-example:") else {
            assert_ne!(
                line.trim(),
                "```phs",
                "Missing or invalid marker before line {}",
                index + 1
            );
            continue;
        };
        let at = index + 1;
        let marker = marker
            .strip_suffix("-->")
            .unwrap_or_else(|| panic!("Unclosed marker at line {at}"))
            .trim();
        assert_eq!(
            lines.next().map(|(_, s)| s.trim_end()),
            Some("```phs"),
            "Expected PHS fence after line {at}"
        );
        let mut source = String::new();
        loop {
            let (_, line) = lines
                .next()
                .unwrap_or_else(|| panic!("Unclosed fence after line {at}"));
            if line.trim_end() == "```" {
                break;
            }
            source.push_str(line);
            source.push('\n');
        }
        assert!(!source.trim().is_empty(), "Empty example after line {at}");
        verify(marker, &source, at + 1);
        count += 1;
    }
    assert!(count >= 20, "Found {count} marked examples");
}
