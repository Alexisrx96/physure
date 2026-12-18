//! Target spellings are allocated once per lexical scope, before printing.
use super::Target;
use std::collections::{HashMap, HashSet};

const RUST: &str = "as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while async await dyn abstract become box do final macro override priv typeof unsized virtual yield try gen main std physure_core";
const PYTHON: &str = "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield print str float list math phy_function phs_compare dof coverage_factor expanded from_samples vector gradient trapz solve deriv integral _phs_actual _phs_expected __all_exports__";
const JAVA: &str = "abstract assert boolean break byte case catch char class const continue default do double else enum extends final finally float for goto if implements import instanceof int interface long native new package private protected public return short static strictfp super switch synchronized this throw throws transient try void volatile while true false null var yield record sealed permits args main java";
const JS: &str = "arguments eval await break case catch class const continue debugger default delete do else enum export extends false finally for function if implements import in instanceof interface let new null package private protected public return static super switch this throw true try typeof var void while with yield console undefined";

/// Scope copies retain the enclosing symbols. New names cannot silently capture them.
#[derive(Clone, Default)]
pub(super) struct Scope {
    pub symbols: HashMap<String, usize>,
    used: HashSet<String>,
}

impl Scope {
    pub fn new(target: &Target) -> Self {
        let keywords = match target {
            Target::Rust => RUST,
            Target::Python => PYTHON,
            Target::Java | Target::JavaWithClass(_) => JAVA,
            Target::JavaScript | Target::TypeScript => JS,
        };
        let mut scope = Self::default();
        scope
            .used
            .extend(keywords.split_ascii_whitespace().map(str::to_owned));
        scope.used.extend(
            [
                "Quantity",
                "PhyEquation",
                "PhyFunction",
                "Q_",
                "System",
                "Double",
                "String",
                "AssertionError",
                "Infinity",
                "_",
                "if",
                "then",
                "else",
                "where",
                "let",
                "for",
                "while",
                "and",
                "or",
                "not",
                "return",
                "ternary",
                "if_then_else",
                "assert",
                "exact_assert",
            ]
            .map(str::to_owned),
        );
        if let Target::JavaWithClass(name) = target {
            scope.used.insert(name.clone());
        }
        scope
    }

    pub fn release(&mut self, emitted: &str) {
        self.used.remove(emitted);
    }

    /// A single counter across blocks ensures generated names cannot repeat,
    /// even when the user's own names occupy part of the sequence.
    pub fn temporary(&mut self, target: &Target, counter: &mut usize) -> String {
        loop {
            *counter += 1;
            let name = spelling(target, &format!("phs_bound{counter}"));
            if self.used.insert(name.clone()) {
                return name;
            }
        }
    }

    /// Give an already idiomatic spelling priority, even if it comes later in the source.
    pub fn allocate(&mut self, target: &Target, originals: &[String]) -> Vec<String> {
        let mut preferred = originals
            .iter()
            .map(|s| spelling(target, s))
            .collect::<Vec<_>>();
        let mut kept = HashSet::new();
        for (i, (source, name)) in originals.iter().zip(&preferred).enumerate() {
            if source == name && self.used.insert(name.clone()) {
                kept.insert(i);
            }
        }
        for (i, name) in preferred.iter_mut().enumerate() {
            if kept.contains(&i) || self.used.insert(name.clone()) {
                continue;
            }
            for suffix in 2.. {
                let candidate = format!("{name}{suffix}");
                if self.used.insert(candidate.clone()) {
                    *name = candidate;
                    break;
                }
            }
        }
        preferred
    }
}

fn spelling(target: &Target, original: &str) -> String {
    let camel = matches!(
        target,
        Target::Java | Target::JavaWithClass(_) | Target::JavaScript | Target::TypeScript
    );
    let mut result = String::new();
    let mut capitalize = false;
    let mut lower = false;
    for ch in original.chars() {
        if ch == '_' && camel {
            capitalize = !result.is_empty();
            continue;
        }
        if ch == '\'' {
            result.push_str(if camel { "Prime" } else { "_prime" });
        } else if !ch.is_ascii() {
            // Avoid collisions after Python NFKC normalization or target encoding changes.
            result.push_str(&format!("u{:x}", ch as u32));
        } else if capitalize {
            result.push(ch.to_ascii_uppercase());
        } else if camel && !result.is_empty() {
            result.push(ch);
        } else {
            if !camel && lower && ch.is_ascii_uppercase() {
                result.push('_');
            }
            result.push(ch.to_ascii_lowercase());
        }
        capitalize = false;
        lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
    }
    if result.is_empty() || result.starts_with(|c: char| c.is_ascii_digit()) {
        result.insert_str(0, "value");
    }
    result
}
