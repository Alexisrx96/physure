mod dimensions;
mod i18n;
mod incremental;

use std::collections::HashMap;
use std::sync::RwLock;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer, LspService, Server};

struct Backend {
    client: Client,
    documents: RwLock<HashMap<Url, String>>,
    doc_states: RwLock<HashMap<Url, incremental::DocState>>,
    /// The language the client asked for in `initialize` (`InitializeParams.locale`); English
    /// until it says otherwise.
    locale: RwLock<String>,
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> Result<InitializeResult> {
        if let Some(locale) = params.locale {
            *self.locale.write().unwrap() = locale;
        }
        // Resolved and loaded here, before any document: a frozen configuration that cannot be used is said once
        // when the client is ready (`initialized`), and as a diagnostic on every document; the server keeps running
        // (a crash would only make the client restart it in a loop).
        let _ = physure_core::frozen::ensure_valid();
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                completion_provider: Some(CompletionOptions {
                    resolve_provider: Some(false),
                    trigger_characters: Some(vec![
                        ":".to_string(),
                        "|".to_string(),
                        ".".to_string(),
                        "\\".to_string(),
                        " ".to_string(),
                    ]),
                    completion_item: None,
                    ..Default::default()
                }),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "physure-lsp".to_string(),
                version: Some("0.2.1".to_string()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        if let Some(message) = configuration_problem() {
            self.client.show_message(MessageType::ERROR, message).await;
        }
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri;
        let text = params.text_document.text;
        self.documents.write().unwrap().insert(uri.clone(), text.clone());
        self.on_change(uri, text).await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri;
        if let Some(change) = params.content_changes.into_iter().last() {
            let text = change.text;
            self.documents.write().unwrap().insert(uri.clone(), text.clone());
            self.on_change(uri, text).await;
        }
    }

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        let text_opt = self
            .documents
            .read()
            .unwrap()
            .get(&params.text_document.uri)
            .cloned();
        if let Some(text) = text_opt {
            self.on_change(params.text_document.uri, text).await;
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri;
        self.documents.write().unwrap().remove(&uri);
        self.doc_states.write().unwrap().remove(&uri);
        self.client.publish_diagnostics(uri, vec![], None).await;
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let uri = params.text_document_position.text_document.uri;
        let pos = params.text_document_position.position;
        let trigger_character = params.context.and_then(|c| c.trigger_character);

        let line_prefix = self.documents.read().unwrap().get(&uri).and_then(|text| {
            text.lines()
                .nth(pos.line as usize)
                .map(|line| line.chars().take(pos.character as usize).collect::<String>())
        });

        if let Some(prefix) = line_prefix {
            match use_statement_context(&prefix) {
                UseContext::FromTarget => {
                    return Ok(Some(CompletionResponse::Array(from_target_completions(&uri))));
                }
                UseContext::Names => {
                    return Ok(Some(CompletionResponse::Array(use_name_completions())));
                }
                UseContext::None => {}
            }
        }

        if trigger_character.as_deref() == Some(" ") {
            // Space is only registered as a trigger character so the `use`/`from` cases above
            // pop up automatically; elsewhere a bare space shouldn't spam the full list.
            return Ok(Some(CompletionResponse::Array(Vec::new())));
        }

        let mut items = builtin_completions();
        items.extend(keyword_completions());
        items.extend(domain_completions());
        items.extend(unit_completions());
        items.extend(constant_completions());
        items.extend(symbol_completions());

        Ok(Some(CompletionResponse::Array(items)))
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;

        let text_opt = self.documents.read().unwrap().get(&uri).cloned();
        if let Some(text) = text_opt {
            let line = text.lines().nth(pos.line as usize).unwrap_or("");
            let word = extract_word_at_pos(line, pos.character as usize);

            let locale = self.locale.read().unwrap().clone();
            if let Some(doc) = lookup_hover_doc(&word, &locale) {
                return Ok(Some(Hover {
                    contents: HoverContents::Markup(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: doc,
                    }),
                    range: None,
                }));
            } else if let Some(doc) = constant_hover(&word) {
                return Ok(Some(Hover {
                    contents: HoverContents::Markup(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: doc,
                    }),
                    range: None,
                }));
            } else if let Some(user_doc) = extract_user_docstring(&text, &word) {
                return Ok(Some(Hover {
                    contents: HoverContents::Markup(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: user_doc,
                    }),
                    range: None,
                }));
            }
        }
        Ok(None)
    }
}

impl Backend {
    async fn on_change(&self, uri: Url, text: String) {
        if let Some(message) = configuration_problem() {
            self.client.publish_diagnostics(uri, vec![configuration_diagnostic(message)], None).await;
            return;
        }
        // Take ownership of any previous state before the panic guard: on a panic the
        // closure's argument is dropped along with the unwind, which correctly leaves no
        // entry behind (next edit falls back to a full bootstrap run, the same graceful
        // degradation as today).
        let prev = self.doc_states.write().unwrap().remove(&uri);

        // Analysing a half-typed buffer must never take the process down. A panic here used to
        // exit(101); the client restarts a few times, then gives up and the user loses
        // diagnostics for the rest of the session. Degrade to one diagnostic instead.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            incremental::apply_change(prev, &text)
        }));

        let diagnostics = match outcome {
            Ok(outcome) => {
                self.doc_states.write().unwrap().insert(uri.clone(), outcome.state);
                // what the buffer says about dimensions, from the program the checker parses (nothing if it does not parse)
                let mut diagnostics = outcome.diagnostics;
                diagnostics.extend(dimensions::dimension_diagnostics(&text));
                diagnostics
            }
            Err(_) => vec![Diagnostic {
                range: Range {
                    start: Position { line: 0, character: 0 },
                    end: Position { line: 0, character: 1 },
                },
                severity: Some(DiagnosticSeverity::WARNING),
                code: None,
                code_description: None,
                source: Some("physure-lsp".to_string()),
                message: "Internal error while analysing this file — \
                          diagnostics are unavailable until it changes again. \
                          Please report the buffer contents."
                    .to_string(),
                related_information: None,
                tags: None,
                data: None,
            }],
        };

        self.client.publish_diagnostics(uri, diagnostics, None).await;
    }
}

/// Why the configuration in force (a frozen `physure.frozen.conf`, `PHYSURE_CONF`, ...) cannot be used, if it cannot:
/// nothing is analysed against another catalog then.
fn configuration_problem() -> Option<String> {
    physure_core::frozen::ensure_valid()
        .err()
        .map(|e| format!("physure: the configuration in force cannot be used, nothing is analysed: {e}"))
}

/// One error at the top of a document that says why it is not analysed.
fn configuration_diagnostic(message: String) -> Diagnostic {
    Diagnostic {
        range: Range { start: Position { line: 0, character: 0 }, end: Position { line: 0, character: 1 } },
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("physure-lsp".to_string()),
        message,
        ..Default::default()
    }
}

/// The always-available builtin functions.
fn builtin_completions() -> Vec<CompletionItem> {
    let mut items = Vec::new();

    // 1. Built-in Functions
    let builtins = vec![
        ("abs", "abs(x)", "Absolute value of a physical quantity"),
        ("round", "round(x, ndigits?)", "Round quantity to decimal places"),
        ("sqrt", "sqrt(x)", "Square root of a physical quantity"),
        ("sin", "sin(x)", "Sine of an angle or dimensionless quantity"),
        ("cos", "cos(x)", "Cosine of an angle or dimensionless quantity"),
        ("tan", "tan(x)", "Tangent of an angle or dimensionless quantity"),
        ("sec", "sec(x)", "Secant 1/cos(x) of an angle or dimensionless quantity"),
        ("csc", "csc(x)", "Cosecant 1/sin(x) of an angle or dimensionless quantity; csc(0) is an error"),
        ("cot", "cot(x)", "Cotangent 1/tan(x) of an angle or dimensionless quantity; cot(0) is an error"),
        ("erf", "erf(x)", "Error function of a dimensionless quantity"),
        ("exp", "exp(x)", "Exponential e^x"),
        ("log", "log(x)", "Natural logarithm"),
        ("ln", "ln(x)", "Natural logarithm (alias)"),
        ("approx", "approx(a, b, rel?)", "Relative approximate equality |a − b| <= rel·max(|a|, |b|); rel defaults to [Settings] approx_rel_tol (1e-3)"),
        ("solve", "solve(equation, target)", "Solve an equation symbolically — requires `use solve from calc`"),
        ("deriv", "deriv(expression, variable)", "Symbolic derivative — requires `use deriv from calc`"),
        ("diff", "diff(expression, variable)", "Symbolic derivative (alias) — requires `use diff from calc`"),
        ("integral", "integral(expression, variable, a?, b?)", "Symbolic indefinite integral; with bounds, the definite integral (a confirmed closed form, or tanh-sinh quadrature with an error estimate; refuses what it cannot resolve) — requires `use integral from calc`"),
        ("integrate", "integrate(expression, variable, a?, b?)", "Alias of integral — requires `use integrate from calc`"),
        ("limit", "limit(expression, variable, point, side?)", "Numeric limit, never a guess: two-sided (both sides must be defined), or from one side with side \"+\" (from the right) or \"-\" (from the left) — requires `use limit from calc`"),
        ("gradient", "gradient(y_array, x_array)", "Numerical derivative dy/dx for vector data — requires `use gradient from array`"),
        ("trapz", "trapz(y_array, x_array)", "Numerical integration (area under curve) — requires `use trapz from array`"),
        ("linspace", "linspace(start, stop, n)", "Evenly spaced vector range — requires `use linspace from array`"),
        ("plot", "plot(x_array, y_array)", "Plot one vector array against another — requires `use plot from plot`"),
        ("dof", "dof(x)", "Effective degrees of freedom of a measurement (Welch–Satterthwaite); `inf` when none is finite"),
        ("coverage_factor", "coverage_factor(x, p)", "Student-t coverage factor for the coverage probability p, at the effective degrees of freedom truncated to an integer"),
        ("expanded", "expanded(x, p)", "Expanded uncertainty U = k·u_c in the unit of x (an interval in K for a temperature point), for the coverage probability p"),
        ("from_samples", "from_samples([x1, x2, ...] unit)", "Type A evaluation: the mean with its standard error and n−1 degrees of freedom"),
    ];

    for (name, label, doc) in builtins {
        items.push(CompletionItem {
            label: name.to_string(),
            kind: Some(CompletionItemKind::FUNCTION),
            detail: Some(label.to_string()),
            documentation: Some(Documentation::String(doc.to_string())),
            insert_text: Some(format!("{}($1)", name)),
            insert_text_format: Some(InsertTextFormat::SNIPPET),
            sort_text: Some(format!("m_builtin_{}", name)),
            ..Default::default()
        });
    }

    items
}

/// The control keywords.
fn keyword_completions() -> Vec<CompletionItem> {
    let mut items = Vec::new();

    // 2. Control Keywords
    let keywords = vec![
        ("where", "expr where var = value", "Local binding, `a * b where a = 2 m, b = 3 m`"),
        ("if", "if cond then expr1 else expr2", "Conditional expression; cond is a Bool"),
        ("then", "then expr1", "Conditional then branch"),
        ("else", "else expr2", "Conditional else branch"),
        ("use", "use name from <domain|module>", "Import name(s) from a domain (calc/plot/array), .phs module, or plugin/ext file"),
        ("from", "use name from <domain|module>", "Source clause of a `use` statement"),
        ("as", "use name as alias from <domain|module>", "Aliases an imported name"),
        ("import", "import \"path/to/module\"", "Imports an entire module"),
        ("export", "export name", "Exports a name from the current module"),
    ];

    for (kw, label, doc) in keywords {
        items.push(CompletionItem {
            label: kw.to_string(),
            kind: Some(CompletionItemKind::KEYWORD),
            detail: Some(label.to_string()),
            documentation: Some(Documentation::String(doc.to_string())),
            sort_text: Some(format!("m_keyword_{}", kw)),
            ..Default::default()
        });
    }

    items
}

/// The builtin domains, the targets of `use ... from <domain>`.
fn domain_completions() -> Vec<CompletionItem> {
    let mut items = Vec::new();

    // 2b. Builtin domains (targets of `use ... from <domain>`)
    let domains = vec![
        ("core", "Always-available builtins: format, comparisons, ternary, vector, sqrt, sin, cos, exp, ln, abs, log, tan, floor, ceil, min, max, round"),
        ("calc", "Symbolic calculus: deriv, diff, integral, integrate, solve"),
        ("plot", "Plotting: plot"),
        ("array", "Array/numeric helpers: linspace, gradient, trapz"),
    ];

    for (name, doc) in domains {
        items.push(CompletionItem {
            label: name.to_string(),
            kind: Some(CompletionItemKind::MODULE),
            detail: Some(format!("domain '{}'", name)),
            documentation: Some(Documentation::String(doc.to_string())),
            sort_text: Some(format!("m_domain_{}", name)),
            ..Default::default()
        });
    }

    items
}

/// The units, derived and scaled units and unit aliases of the catalog.
fn unit_completions() -> Vec<CompletionItem> {
    let mut items = Vec::new();

    // 3. Physical Units & Aliases dynamically loaded from UnitRegistry
    // no unit is offered when the configuration in force cannot be used (the diagnostics say why)
    let Ok((registry, _)) = physure_core::units::conf::try_build_registry_from_conf() else {
        return items;
    };
    let mut seen = std::collections::HashSet::new();

    // 3a. Primary Base Units
    for name in registry.base_units.keys() {
        if seen.insert(name.clone()) {
            let meta = registry.unit_meta.get(name);
            let category = meta.and_then(|m| m.category.as_deref()).unwrap_or("Base Unit");
            let desc = meta.and_then(|m| m.description.as_deref()).unwrap_or("");
            items.push(CompletionItem {
                label: name.clone(),
                kind: Some(CompletionItemKind::UNIT),
                detail: Some(format!("{} • Base Unit", category)),
                documentation: Some(Documentation::String(format!("Physure base unit `{}`. {}", name, desc))),
                sort_text: Some(format!("z_unit_0_{}", name)),
                ..Default::default()
            });
        }
    }

    // 3b. Derived & Scaled Units (V, Pa, Ohm, Ω, kPa, MPa, kN, kJ, kW, etc.)
    for (name, unit) in &registry.derived_units {
        if seen.insert(name.clone()) {
            let meta = registry.unit_meta.get(name);
            let category = meta.and_then(|m| m.category.as_deref()).unwrap_or("Derived Unit");
            let desc = meta.and_then(|m| m.description.as_deref()).unwrap_or("");
            let dim_str = unit.base_repr();
            items.push(CompletionItem {
                label: name.clone(),
                kind: Some(CompletionItemKind::UNIT),
                detail: Some(format!("{} • {}", category, if dim_str.is_empty() { "Unit".into() } else { dim_str })),
                documentation: Some(Documentation::String(format!("Physure physical unit `{}`. {}", name, desc))),
                sort_text: Some(format!("z_unit_1_{}", name)),
                ..Default::default()
            });
        }
    }

    // 3c. Unit Aliases (Volts, Volt, Pascal, Pascals, ohmio, ohmios, voltio, voltios, etc.)
    for (alias, target_symbol) in &registry.aliases {
        if seen.insert(alias.clone()) {
            let meta = registry.unit_meta.get(target_symbol);
            let category = meta.and_then(|m| m.category.as_deref()).unwrap_or("Unit Alias");
            items.push(CompletionItem {
                label: alias.clone(),
                kind: Some(CompletionItemKind::UNIT),
                detail: Some(format!("Alias for {} ({})", target_symbol, category)),
                documentation: Some(Documentation::String(format!("Physure unit alias `{}` -> `{}`", alias, target_symbol))),
                sort_text: Some(format!("z_unit_2_{}", alias)),
                ..Default::default()
            });
        }
    }

    items
}

/// `pi` and the constants of the catalog in force: global names of PHS, read where they are used (an override or a
/// frozen configuration changes them) and never rebound. None when the configuration in force cannot be used (the
/// diagnostics say why).
fn constant_completions() -> Vec<CompletionItem> {
    let mut items = vec![CompletionItem {
        label: "pi".to_string(),
        kind: Some(CompletionItemKind::CONSTANT),
        detail: Some("Constant • the number π = 3.141592653589793".to_string()),
        documentation: Some(Documentation::String("The circle constant, also written `π`. A global name: it cannot be bound.".to_string())),
        sort_text: Some("y_constant_pi".to_string()),
        ..Default::default()
    }];
    let Ok(constants) = physure_core::units::conf::try_with_conf_registry(|registry| {
        let mut all: Vec<(String, String, Option<String>)> = registry
            .constants_meta
            .iter()
            .map(|(name, meta)| (name.clone(), meta.value.clone(), meta.description.clone()))
            .collect();
        all.sort();
        all
    }) else {
        return items;
    };
    for (name, value, description) in constants {
        let what = description.map(|d| format!("{d}. ")).unwrap_or_default();
        items.push(CompletionItem {
            label: name.clone(),
            kind: Some(CompletionItemKind::CONSTANT),
            detail: Some(format!("Constant of the catalog • {value}")),
            documentation: Some(Documentation::String(format!(
                "{what}`{name}` = {value}, from the catalog in force. A global name: it cannot be bound."
            ))),
            sort_text: Some(format!("y_constant_{name}")),
            ..Default::default()
        });
    }
    items
}

/// The hover of `pi`, `π` or a constant of the catalog in force.
fn constant_hover(word: &str) -> Option<String> {
    if physure_script::globals::PI_NAMES.contains(&word) {
        return Some(format!(
            "**Constant**: `{word}`\n\nThe number π = {}. A global name of PHS: it cannot be bound (`{word} = 3` is an error).",
            std::f64::consts::PI
        ));
    }
    let (value, description) = physure_core::units::conf::try_with_conf_registry(|registry| {
        registry.constants_meta.get(word).map(|meta| (meta.value.clone(), meta.description.clone()))
    })
    .ok()??;
    let what = description.map(|d| format!("{d}\n\n")).unwrap_or_default();
    Some(format!(
        "**Constant of the catalog**: `{word}` = {value}\n\n{what}Read from the catalog in force where it is used (an override or a frozen configuration changes it). A global name of PHS: it cannot be bound."
    ))
}

/// Greek letters and mathematical symbols, by Unicode, name and LaTeX alias.
fn symbol_completions() -> Vec<CompletionItem> {
    let mut items = Vec::new();

    // 4. Greek Letters & Mathematical Symbols (Unicode, names & LaTeX aliases)
    let greek_symbols = vec![
        ("Δ", "Δ", "Delta", "Greek letter Delta (Difference / Change / Variation)"),
        ("delta", "Δ", "Delta (-> Δ)", "Inserts Greek letter Delta (Δ)"),
        ("Delta", "Δ", "Delta (-> Δ)", "Inserts Greek letter Delta (Δ)"),
        ("\\delta", "Δ", "LaTeX \\delta (-> Δ)", "Inserts Greek letter Delta (Δ)"),
        ("σ", "σ", "Sigma", "Greek letter Sigma (Uncertainty / Standard Deviation / Stress)"),
        ("sigma", "σ", "Sigma (-> σ)", "Inserts Greek letter Sigma (σ)"),
        ("\\sigma", "σ", "LaTeX \\sigma (-> σ)", "Inserts Greek letter Sigma (σ)"),
        ("Ω", "Ω", "Omega", "Greek letter Omega (Electric resistance unit Ohm)"),
        ("omega", "Ω", "Omega (-> Ω)", "Inserts Greek letter Omega (Ω)"),
        ("Omega", "Ω", "Omega (-> Ω)", "Inserts Greek letter Omega (Ω)"),
        ("\\omega", "ω", "LaTeX \\omega (-> ω)", "Inserts Greek letter lowercase Omega (ω)"),
        ("\\Omega", "Ω", "LaTeX \\Omega (-> Ω)", "Inserts Greek letter capital Omega (Ω)"),
        ("π", "π", "Pi", "Greek letter Pi: the number π (3.14159...), like `pi`"),
        ("\\pi", "π", "LaTeX \\pi (-> π)", "Inserts Greek letter Pi (π)"),
        ("θ", "θ", "Theta", "Greek letter Theta (Angle / Temperature)"),
        ("theta", "θ", "Theta (-> θ)", "Inserts Greek letter Theta (θ)"),
        ("\\theta", "θ", "LaTeX \\theta (-> θ)", "Inserts Greek letter Theta (θ)"),
        ("λ", "λ", "Lambda", "Greek letter Lambda (Wavelength)"),
        ("lambda", "λ", "Lambda (-> λ)", "Inserts Greek letter Lambda (λ)"),
        ("\\lambda", "λ", "LaTeX \\lambda (-> λ)", "Inserts Greek letter Lambda (λ)"),
        ("μ", "μ", "Mu / Micro", "Greek letter Mu / Micro prefix"),
        ("mu", "μ", "Mu (-> μ)", "Inserts Greek letter Mu (μ)"),
        ("micro", "μ", "Micro (-> μ)", "Inserts Micro prefix (μ)"),
        ("\\mu", "μ", "LaTeX \\mu (-> μ)", "Inserts Greek letter Mu (μ)"),
        ("α", "α", "Alpha", "Greek letter Alpha (Coefficient)"),
        ("alpha", "α", "Alpha (-> α)", "Inserts Greek letter Alpha (α)"),
        ("\\alpha", "α", "LaTeX \\alpha (-> α)", "Inserts Greek letter Alpha (α)"),
        ("β", "β", "Beta", "Greek letter Beta"),
        ("beta", "β", "Beta (-> β)", "Inserts Greek letter Beta (β)"),
        ("\\beta", "β", "LaTeX \\beta (-> β)", "Inserts Greek letter Beta (β)"),
        ("γ", "γ", "Gamma", "Greek letter Gamma"),
        ("gamma", "γ", "Gamma (-> γ)", "Inserts Greek letter Gamma (γ)"),
        ("\\gamma", "γ", "LaTeX \\gamma (-> γ)", "Inserts Greek letter Gamma (γ)"),
        ("ε", "ε", "Epsilon", "Greek letter Epsilon (Permittivity / Strain)"),
        ("epsilon", "ε", "Epsilon (-> ε)", "Inserts Greek letter Epsilon (ε)"),
        ("\\epsilon", "ε", "LaTeX \\epsilon (-> ε)", "Inserts Greek letter Epsilon (ε)"),
        ("η", "η", "Eta", "Greek letter Eta (Efficiency)"),
        ("eta", "η", "Eta (-> η)", "Inserts Greek letter Eta (η)"),
        ("\\eta", "η", "LaTeX \\eta (-> η)", "Inserts Greek letter Eta (η)"),
        ("ρ", "ρ", "Rho", "Greek letter Rho (Density / Resistivity)"),
        ("rho", "ρ", "Rho (-> ρ)", "Inserts Greek letter Rho (ρ)"),
        ("\\rho", "ρ", "LaTeX \\rho (-> ρ)", "Inserts Greek letter Rho (ρ)"),
        ("τ", "τ", "Tau", "Greek letter Tau (Torque / Time constant)"),
        ("tau", "τ", "Tau (-> τ)", "Inserts Greek letter Tau (τ)"),
        ("\\tau", "τ", "LaTeX \\tau (-> τ)", "Inserts Greek letter Tau (τ)"),
        ("ϕ", "ϕ", "Phi", "Greek letter Phi (Magnetic flux / Phase)"),
        ("phi", "ϕ", "Phi (-> ϕ)", "Inserts Greek letter Phi (ϕ)"),
        ("\\phi", "ϕ", "LaTeX \\phi (-> ϕ)", "Inserts Greek letter Phi (ϕ)"),
        ("ψ", "ψ", "Psi", "Greek letter Psi (Wavefunction)"),
        ("psi", "ψ", "Psi (-> ψ)", "Inserts Greek letter Psi (ψ)"),
        ("\\psi", "ψ", "LaTeX \\psi (-> ψ)", "Inserts Greek letter Psi (ψ)"),
        ("ω", "ω", "Omega (lowercase)", "Greek letter lowercase Omega (Angular frequency)"),
        ("∞", "∞", "Infinity", "Infinity symbol ∞"),
        ("infinity", "∞", "Infinity (-> ∞)", "Inserts infinity symbol ∞"),
        ("\\infty", "∞", "LaTeX \\infty (-> ∞)", "Inserts infinity symbol ∞"),
        ("±", "±", "Plus-Minus", "Uncertainty operator ±"),
        ("+/-", "±", "Plus-Minus (-> ±)", "Inserts uncertainty operator ±"),
        ("\\pm", "±", "LaTeX \\pm (-> ±)", "Inserts uncertainty operator ±"),
        ("Å", "Å", "Angstrom", "Angstrom length unit Å"),
        ("°", "°", "Degree", "Degree angle symbol °"),
    ];

    for (label, insert_text, detail, doc) in greek_symbols {
        items.push(CompletionItem {
            label: label.to_string(),
            kind: Some(CompletionItemKind::CONSTANT),
            detail: Some(format!("Greek Symbol • {}", detail)),
            documentation: Some(Documentation::String(doc.to_string())),
            insert_text: Some(insert_text.to_string()),
            sort_text: Some(format!("z_greek_{}", label)),
            ..Default::default()
        });
    }

    items
}

enum UseContext {
    /// Cursor is between `use` and `from`, expecting imported name(s).
    Names,
    /// Cursor is after `from`, expecting a domain/module/plugin target.
    FromTarget,
    None,
}

/// Classifies the cursor position within a `use name[, ...] [as alias] from <target>` statement,
/// based on the tokens of the line up to the cursor.
fn use_statement_context(line_prefix: &str) -> UseContext {
    let tokens: Vec<&str> = line_prefix.split_whitespace().collect();
    if tokens.first() != Some(&"use") {
        return UseContext::None;
    }
    if tokens.iter().any(|t| *t == "from") {
        UseContext::FromTarget
    } else {
        UseContext::Names
    }
}

/// Completions for the name(s)/wildcard position of a `use` statement: the members of every
/// gated builtin domain (`calc`/`plot`/`array`; `core` is always-on and never a `use` target).
fn use_name_completions() -> Vec<CompletionItem> {
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for domain in ["calc", "plot", "array"] {
        if let Some(members) = physure_script::builtins::domain_members(domain) {
            for name in members {
                if seen.insert(name.to_string()) {
                    items.push(CompletionItem {
                        label: name.to_string(),
                        kind: Some(CompletionItemKind::FUNCTION),
                        detail: Some(format!("from domain '{domain}'")),
                        documentation: Some(Documentation::String(format!(
                            "Member of builtin domain `{domain}`. Completes `use {name} from {domain}`."
                        ))),
                        sort_text: Some(format!("m_use_{domain}_{name}")),
                        ..Default::default()
                    });
                }
            }
        }
    }
    items.push(CompletionItem {
        label: "*".to_string(),
        kind: Some(CompletionItemKind::OPERATOR),
        detail: Some("wildcard import".to_string()),
        documentation: Some(Documentation::String(
            "Imports every member of the target domain or module.".to_string(),
        )),
        sort_text: Some("m_use_wildcard".to_string()),
        ..Default::default()
    });
    items
}

/// Completions for the `from` clause of a `use` statement: gated builtin domains, sibling `.phs`
/// module stems, and native plugin stems discovered under `<dir>/ext/*.<DLL_EXTENSION>`.
/// Python `.py` ext files are intentionally never suggested — they are no longer a valid `use ... from` target.
fn from_target_completions(uri: &Url) -> Vec<CompletionItem> {
    let mut items = Vec::new();

    for (name, doc) in [
        ("calc", "Symbolic calculus: deriv, diff, integral, integrate, solve"),
        ("plot", "Plotting: plot"),
        ("array", "Array/numeric helpers: linspace, gradient, trapz"),
    ] {
        items.push(CompletionItem {
            label: name.to_string(),
            kind: Some(CompletionItemKind::MODULE),
            detail: Some(format!("builtin domain '{name}'")),
            documentation: Some(Documentation::String(doc.to_string())),
            sort_text: Some(format!("m_from_domain_{name}")),
            ..Default::default()
        });
    }

    if let Ok(path) = uri.to_file_path() {
        if let Some(dir) = path.parent() {
            let current_stem = path.file_stem().and_then(|s| s.to_str());

            for stem in stems_with_extension(dir, "phs") {
                if Some(stem.as_str()) == current_stem {
                    continue;
                }
                items.push(CompletionItem {
                    label: stem.clone(),
                    kind: Some(CompletionItemKind::MODULE),
                    detail: Some(format!("PhysureScript module `{stem}.phs`")),
                    documentation: Some(Documentation::String(format!(
                        "Local module `{stem}.phs`"
                    ))),
                    sort_text: Some(format!("m_from_module_{stem}")),
                    ..Default::default()
                });
            }

            let dll_ext = std::env::consts::DLL_EXTENSION;
            for stem in stems_with_extension(&dir.join("ext"), dll_ext) {
                items.push(CompletionItem {
                    label: stem.clone(),
                    kind: Some(CompletionItemKind::CLASS),
                    detail: Some(format!("Native plugin `ext/{stem}.{dll_ext}`")),
                    documentation: Some(Documentation::String(format!(
                        "Native `.rs` plugin loaded from `ext/{stem}.{dll_ext}`"
                    ))),
                    sort_text: Some(format!("m_from_plugin_{stem}")),
                    ..Default::default()
                });
            }
        }
    }

    items
}

/// The names, without extension, of the files in `dir` that have the extension `ext`.
fn stems_with_extension(dir: &std::path::Path, ext: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let candidate = entry.path();
            if candidate.extension().and_then(|e| e.to_str()) != Some(ext) {
                return None;
            }
            candidate.file_stem().and_then(|s| s.to_str()).map(str::to_string)
        })
        .collect()
}

// LSP `Position.character` is a UTF-16 code-unit offset, not a byte offset.
fn utf16_offset_to_byte_offset(line: &str, utf16_offset: usize) -> usize {
    let mut utf16_count = 0;
    for (byte_idx, ch) in line.char_indices() {
        if utf16_count >= utf16_offset {
            return byte_idx;
        }
        utf16_count += ch.len_utf16();
    }
    line.len()
}

fn extract_word_at_pos(line: &str, utf16_char_idx: usize) -> String {
    let char_idx = utf16_offset_to_byte_offset(line, utf16_char_idx);
    if char_idx >= line.len() {
        return "".to_string();
    }
    let start = line[..char_idx]
        .rfind(|c: char| !c.is_alphanumeric() && c != '_')
        .map_or(0, |idx| idx + 1);
    let end = line[char_idx..]
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .map_or(line.len(), |idx| char_idx + idx);
    line[start..end].to_string()
}

/// The hover of a unit: the same lines for every language, with the name of the quantity it
/// measures taken from the table of `locale`.
fn unit_hover(unit: &str, locale: &str, si_base: Option<&str>, dimension: &str) -> Option<String> {
    let quantity = i18n::quantity_name(unit, locale)?;
    let mut doc = format!("**Physical Unit**: `{unit}`\n\n* **Quantity**: {quantity}\n");
    if let Some(base) = si_base {
        doc.push_str(&format!("* **SI Base**: `{base}`\n"));
    }
    doc.push_str(&format!("* **Dimension**: `{dimension}`"));
    Some(doc)
}

fn lookup_hover_doc(word: &str, locale: &str) -> Option<String> {
    match word {
        "solve" => Some("**Built-in Function**: `solve(equation, target)`\n\nSolves an equation symbolically for target variable.\n\n**Domain**: `calc` (requires `use solve from calc`).".to_string()),
        "deriv" | "diff" => Some("**Built-in Function**: `deriv(expression, variable)`\n\nDifferentiates a mathematical expression symbolically.\n\n**Domain**: `calc` (requires `use deriv from calc`).".to_string()),
        "integral" | "integrate" => Some("**Built-in Function**: `integral(expression, variable)` or `integral(expression, variable, a, b)`\n\nWithout bounds: the antiderivative, symbolically. With bounds: the definite integral, in (unit of the expression) times (unit of the variable), with its uncertainty. A closed form is used only when the quadrature confirms it; otherwise tanh-sinh quadrature, accepted at a relative 1e-12 with an error estimate. Bounds: numbers, quantities, \"inf\", or names (`pi`, a variable, a catalog constant). Refused: a singularity at a non-zero end, a jump or kink inside (split the interval), a non-finite sample. A peak much narrower than the first samples' spacing can be missed (split the interval around it).\n\n**Domain**: `calc` (requires `use integral from calc`).".to_string()),
        "gradient" => Some("**Built-in Function**: `gradient(y_array, x_array)`\n\nComputes numerical derivative dy/dx across vector arrays.\n\n**Domain**: `array` (requires `use gradient from array`).".to_string()),
        "trapz" => Some("**Built-in Function**: `trapz(y_array, x_array)`\n\nComputes trapezoidal numerical integration across vector arrays.\n\n**Domain**: `array` (requires `use trapz from array`).".to_string()),
        "linspace" => Some("**Built-in Function**: `linspace(start, stop, n)`\n\nReturns a vector of evenly spaced quantities.\n\n**Domain**: `array` (requires `use linspace from array`).".to_string()),
        "dot" => Some("**Built-in Function**: `dot(vec_a, vec_b)`\n\nComputes dot product of two vectors.\n\n**Domain**: `array` (requires `use dot from array`).".to_string()),
        "cross" => Some("**Built-in Function**: `cross(vec_a, vec_b)`\n\nComputes 3D cross product of two vectors.\n\n**Domain**: `array` (requires `use cross from array`).".to_string()),
        "norm" => Some("**Built-in Function**: `norm(vector)`\n\nComputes Euclidean norm (magnitude) of a vector.\n\n**Domain**: `array` (requires `use norm from array`).".to_string()),
        "transpose" => Some("**Built-in Function**: `transpose(matrix)`\n\nTransposes a 2D matrix.\n\n**Domain**: `array` (requires `use transpose from array`).".to_string()),
        "matmul" => Some("**Built-in Function**: `matmul(matrix_a, matrix_b)`\n\nComputes matrix multiplication of two matrices.\n\n**Domain**: `array` (requires `use matmul from array`).".to_string()),
        "det" => Some("**Built-in Function**: `det(matrix)`\n\nComputes determinant of a square matrix.\n\n**Domain**: `array` (requires `use det from array`).".to_string()),
        "unit_vector" => Some("**Built-in Function**: `unit_vector(vec)`\n\nNormalizes vector to a unit vector.\n\n**Domain**: `array` (requires `use unit_vector from array`).".to_string()),
        "dof" | "ν" => Some("**Degrees of freedom**: `dof(x)` is the effective degrees of freedom of a measurement (Welch–Satterthwaite, JCGM 100:2008 G.4); in a literal, `10.003 +/- 0.002 dof 9 V` declares that the uncertainty rests on 9 degrees of freedom (`ν 9` and `dof inf` also work).".to_string()),
        "coverage_factor" => Some("**Built-in Function**: `coverage_factor(x, p)`\n\nThe two-sided Student-t factor k_p for the coverage probability p (0.95 gives about 2 for many degrees of freedom), at the effective degrees of freedom of `x` truncated to an integer, as the Guide recommends.".to_string()),
        "expanded" => Some("**Built-in Function**: `expanded(x, p)`\n\nThe expanded uncertainty U = k_p · u_c in the unit of `x`, an exact bound and not a measurement. For a temperature point (`degC`, `degF`) it is an interval in kelvin: `T - U` and `T + U` are the ends of the coverage interval.".to_string()),
        "from_samples" => Some("**Built-in Function**: `from_samples([x1, x2, ...] unit)`\n\nA Type A evaluation: the mean of the observations, `s/√n` as its standard uncertainty and n−1 degrees of freedom.".to_string()),
        "plot" => Some("**Built-in Function**: `plot(x_array, y_array)`\n\nPlots one vector array against another in 2D.\n\n**Domain**: `plot` (requires `use plot from plot`).".to_string()),
        "plot3d" => Some("**Built-in Function**: `plot3d(expr: string, title?: string)`\n\nRenders a 3D physical surface Z = f(x, y) in WebGL with interactive OrbitControls, Colorbar legend, and Raycaster point inspection.\n\n**Domain**: `plot` (requires `use plot3d from plot`).".to_string()),
        "export3d" | "export_3d" => Some("**Built-in Function**: `export3d(expr: string, filename: string, format?: string)`\n\nExports 3D physical surface geometries to standard 3D formats (`html`, `stl`, `obj`, `gltf`, `ply`).\n\n**Domain**: `plot` (requires `use export3d from plot`).".to_string()),
        "substitute" | "sub" => Some("**Built-in Function**: `substitute(expr, var, val)`\n\nSubstitutes variable in symbolic expression.\n\n**Domain**: `calc` (requires `use substitute from calc`).".to_string()),
        "limit" | "lim" => Some("**Built-in Function**: `limit(expr, var, point)` or `limit(expr, var, point, side)`\n\nThe limit of `expr` as `var` tends to `point` (a number, a quantity, `\"inf\"` or `\"-inf\"`, or a name such as `pi`). Without `side` it is two-sided and needs `expr` defined on both sides (`sqrt(x)` at 0 is an error); `side` `\"+\"` is the limit from the right, `\"-\"` from the left (also `side=\"+\"`; not at an infinite point). Numeric, never a guess: the value at the point when `expr` is continuous there and defined at the first step and at the closest sample of each side approached; otherwise Richardson extrapolation of each side, accepted only when it converges (relative 1e-9) and, two-sided, both sides agree. A monotone divergence gives `inf` or `-inf`; sides that disagree, oscillation or an undefined side are errors. There is no symbolic limit.\n\n**Domain**: `calc` (requires `use limit from calc`).".to_string()),
        "grad" => Some("**Built-in Function**: `grad(expr, vars)`\n\nComputes symbolic gradient vector.\n\n**Domain**: `calc` (requires `use grad from calc`).".to_string()),
        "div" | "divergence" => Some("**Built-in Function**: `div(vector_field, vars)`\n\nComputes symbolic divergence.\n\n**Domain**: `calc` (requires `use div from calc`).".to_string()),
        "curl" => Some("**Built-in Function**: `curl(vector_field, vars)`\n\nComputes symbolic curl.\n\n**Domain**: `calc` (requires `use curl from calc`).".to_string()),
        "laplacian" => Some("**Built-in Function**: `laplacian(expr, vars)`\n\nComputes symbolic Laplacian.\n\n**Domain**: `calc` (requires `use laplacian from calc`).".to_string()),
        "simplify" => Some("**Built-in Function**: `simplify(expr)`\n\nSimplifies symbolic expression.\n\n**Domain**: `calc` (requires `use simplify from calc`).".to_string()),
        "expand" => Some("**Built-in Function**: `expand(expr)`\n\nExpands algebraic products in expression.\n\n**Domain**: `calc` (requires `use expand from calc`).".to_string()),
        "if" => Some("**PHS Keyword**: `if`\n\nConditional expression construct: `if cond then expr1 else expr2`. `cond` is a Bool (`True`, `False`, a comparison): a number, a quantity or text is an error (write `x != 0 m`).".to_string()),
        "then" => Some("**PHS Keyword**: `then`\n\nConditional then-branch.".to_string()),
        "else" => Some("**PHS Keyword**: `else`\n\nConditional else-branch.".to_string()),
        "where" => Some("**PHS Keyword**: `where`\n\nLocal binding clause: `expr where name = value[, name2 = value2]`. A later binding can use an earlier one.".to_string()),
        "use" => Some("**PHS Keyword**: `use`\n\nImports name(s) into scope: `use name1[, name2, ...] from <domain|module>` or `use * from <domain|module>`.".to_string()),
        "from" => Some("**PHS Keyword**: `from`\n\nSource clause of a `use` statement: `use name from <domain|module>`".to_string()),
        "as" => Some("**PHS Keyword**: `as`\n\nAliases an imported name: `use name as alias from <domain|module>`".to_string()),
        "import" => Some("**PHS Keyword**: `import`\n\nImports an entire module: `import \"path/to/module\" [as alias]`".to_string()),
        "export" => Some("**PHS Keyword**: `export`\n\nExports a name from the current module: `export name [as alias]`".to_string()),
        "core" => Some("**Builtin domain**: `core`\n\nAlways available without `use`: format, comparisons, ternary, vector, sqrt, sin, cos, exp, ln, abs, log, tan, floor, ceil, min, max, round.".to_string()),
        "calc" => Some("**Builtin domain**: `calc`\n\n`use ... from calc` unlocks: deriv, diff, integral, integrate, solve, substitute, limit, grad, div, curl, laplacian, simplify, expand.".to_string()),
        "array" => Some("**Builtin domain**: `array`\n\n`use ... from array` unlocks: linspace, gradient, trapz, dot, cross, norm, unit_vector, transpose, matmul, det.".to_string()),
        "m" => unit_hover("m", locale, None, "[L]"),
        "kg" => unit_hover("kg", locale, None, "[M]"),
        "s" => unit_hover("s", locale, None, "[T]"),
        "N" => unit_hover("N", locale, Some("kg·m·s⁻²"), "[M·L·T⁻²]"),
        "Pa" => unit_hover("Pa", locale, Some("kg·m⁻¹·s⁻²"), "[M·L⁻¹·T⁻²]"),
        "J" => unit_hover("J", locale, Some("kg·m²·s⁻²"), "[M·L²·T⁻²]"),
        "W" => unit_hover("W", locale, Some("kg·m²·s⁻³"), "[M·L²·T⁻³]"),
        _ => None,
    }
}

fn normalize_html_to_markdown(input: &str) -> String {
    let mut s = input.to_string();

    // Convert HTML block and inline tags to clean Markdown equivalents for VS Code hover rendering
    s = s.replace("<p>", "\n\n").replace("</p>", "\n\n");
    s = s.replace("<ul>", "\n").replace("</ul>", "\n");
    s = s.replace("<ol>", "\n").replace("</ol>", "\n");
    s = s.replace("<li>", "\n* ").replace("</li>", "");
    s = s.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n");
    s = s.replace("<b>", "**").replace("</b>", "**");
    s = s.replace("<strong>", "**").replace("</strong>", "**");
    s = s.replace("<i>", "*").replace("</i>", "*");
    s = s.replace("<em>", "*").replace("</em>", "*");
    s = s.replace("<code>", "`").replace("</code>", "`");

    let mut result_lines = Vec::new();
    for line in s.lines() {
        result_lines.push(line.trim_end());
    }
    result_lines.join("\n").trim().to_string()
}

/// Extract user-defined docstrings (`///` doc comments or `'''...'''` / `"""..."""` blocks)
/// for user functions and variables declared in the PHS script.
/// Note: regular `#` comments are ignored as docstrings.
fn extract_user_docstring(text: &str, word: &str) -> Option<String> {
    if word.is_empty() {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    let (idx, is_fn) = find_definition(&lines, word)?;
    let trimmed = lines[idx].trim();

    // 1. Look upwards ONLY for contiguous `///` doc comment lines (ignoring `#` regular comments)
    let doc_lines = doc_comments_above(&lines, idx);

    // 2. Look inside function body / definition for a triple-quoted docstring block
    let raw_doc_text = if !doc_lines.is_empty() {
        doc_lines.join("\n")
    } else {
        docstring_below(&lines, idx)
    };

    let doc_text = normalize_html_to_markdown(&raw_doc_text);
    let kind = if is_fn { "User Function" } else { "User Variable" };
    let mut markdown = format!("**{}**: `{}`\n\n", kind, trimmed);
    if !doc_text.is_empty() {
        markdown.push_str(&doc_text);
    } else {
        markdown.push_str("*Defined in current PhysureScript module.*");
    }
    Some(markdown)
}

/// The first line that defines `word` as a function or a variable, and whether it is a function.
fn find_definition(lines: &[&str], word: &str) -> Option<(usize, bool)> {
    let fn_prefix1 = format!("fn {}", word);
    let var_prefix1 = format!("{} =", word);
    let var_prefix2 = format!("{}=", word);

    lines.iter().enumerate().find_map(|(idx, line)| {
        let trimmed = line.trim();
        let is_fn = trimmed.starts_with(&fn_prefix1) || (trimmed.contains(&format!("{}(", word)) && trimmed.contains('=')) || trimmed.starts_with(&format!("fn {}(", word));
        let is_var = trimmed.starts_with(&var_prefix1) || trimmed.starts_with(&var_prefix2);
        (is_fn || is_var).then_some((idx, is_fn))
    })
}

/// The contiguous `///` lines right above line `idx`, in reading order, without the marker.
fn doc_comments_above<'a>(lines: &[&'a str], idx: usize) -> Vec<&'a str> {
    let mut doc_lines = Vec::new();
    for prev_line in lines[..idx].iter().rev() {
        let prev_line = prev_line.trim();
        if !prev_line.starts_with("///") {
            break;
        }
        let content = prev_line.trim_start_matches("///");
        doc_lines.insert(0, content.strip_prefix(' ').unwrap_or(content));
    }
    doc_lines
}

/// The one-line triple-quoted docstring on the line after `idx`; empty when there is none.
fn docstring_below(lines: &[&str], idx: usize) -> String {
    let Some(next_line) = lines.get(idx + 1).map(|l| l.trim()) else {
        return String::new();
    };
    if next_line.starts_with("\'\'\'") || next_line.starts_with("\"\"\"") {
        next_line.trim_matches('\'').trim_matches('"').trim().to_string()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_hover_is_english_by_default() {
        let doc = lookup_hover_doc("m", "").unwrap();
        assert!(doc.contains("* **Quantity**: Length\n"), "{doc}");
        assert!(doc.contains("`[L]`"));
        assert!(!doc.contains("Longitud"));
        let force = lookup_hover_doc("N", "en").unwrap();
        assert!(force.contains("* **Quantity**: Force\n* **SI Base**: `kg·m·s⁻²`\n* **Dimension**: `[M·L·T⁻²]`"), "{force}");
    }

    #[test]
    fn a_unit_hover_follows_the_locale_of_the_client() {
        let doc = lookup_hover_doc("m", "es-MX").unwrap();
        assert!(doc.contains("* **Quantity**: Longitud\n"), "{doc}");
        assert!(!doc.contains("Length"));
        // the rest of the hover does not change with the language
        assert!(lookup_hover_doc("W", "es").unwrap().contains("`kg·m²·s⁻³`"));
        // a keyword has one text for everybody
        assert_eq!(lookup_hover_doc("else", "es"), lookup_hover_doc("else", "en"));
    }

    #[test]
    fn pi_and_the_catalog_constants_are_completed_and_hovered() {
        let items = constant_completions();
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        for name in ["pi", "molar_gas_constant", "speed_of_light_in_vacuum", "bohr_radius"] {
            assert!(labels.contains(&name), "{name}");
        }
        assert!(!labels.contains(&"e") && !labels.contains(&"c"), "only the catalog's own names");
        let r = items.iter().find(|i| i.label == "molar_gas_constant").unwrap();
        assert_eq!(r.kind, Some(CompletionItemKind::CONSTANT));
        assert!(r.detail.as_deref().unwrap().contains("8.31446261815324 J*mol^-1*K^-1"), "{:?}", r.detail);
        // `pi` is one completion, the constant (no longer also a "Greek letter" item that inserts π)
        assert_eq!(builtin_and_symbol_labels().iter().filter(|l| **l == "pi").count(), 1);
        let hover = constant_hover("molar_gas_constant").unwrap();
        assert!(hover.contains("8.31446261815324 J*mol^-1*K^-1") && hover.contains("cannot be bound"), "{hover}");
        assert!(constant_hover("π").unwrap().contains("3.141592653589793"));
        assert_eq!(constant_hover("zz_not_a_constant"), None);
    }

    fn builtin_and_symbol_labels() -> Vec<String> {
        constant_completions().into_iter().chain(symbol_completions()).map(|i| i.label).collect()
    }

    #[test]
    fn use_statement_context_detects_names_vs_from_target() {
        assert!(matches!(use_statement_context("let x"), UseContext::None));
        assert!(matches!(use_statement_context("use "), UseContext::Names));
        assert!(matches!(use_statement_context("use solve, deriv"), UseContext::Names));
        assert!(matches!(use_statement_context("use solve from "), UseContext::FromTarget));
        assert!(matches!(use_statement_context("use solve from ca"), UseContext::FromTarget));
    }

    #[test]
    fn use_name_completions_covers_all_gated_domains_plus_wildcard() {
        let items = use_name_completions();
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"solve"));
        assert!(labels.contains(&"plot"));
        assert!(labels.contains(&"linspace"));
        assert!(labels.contains(&"*"));
    }

    #[test]
    fn test_extract_user_docstring_ignores_hash_comments_and_supports_html() {
        let script = r#"
# --- 4. User-defined functions and typed parameters ---
/// <b>Kinetic energy calculation</b>
/// <p>Computes the energy of an object of mass <i>m</i> at speed <i>v</i>.</p>
/// <ul>
///   <li><b>m</b>: Mass of the body [kg]</li>
///   <li><b>v</b>: Speed of the body [m/s]</li>
/// </ul>
f(v: m / s) =
    offset = 1 m / s
    v * 2 - offset
"#;
        let doc = extract_user_docstring(script, "f");
        assert!(doc.is_some());
        let doc_str = doc.unwrap();
        assert!(doc_str.contains("**Kinetic energy calculation**"));
        assert!(doc_str.contains("Computes the energy"));
        assert!(doc_str.contains("* **m**: Mass of the body [kg]"));
        assert!(doc_str.contains("* **v**: Speed of the body [m/s]"));
        assert!(!doc_str.contains("Funciones Definidas"));
    }
}

#[tokio::main]
async fn main() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(|client| Backend {
        client,
        documents: RwLock::new(HashMap::new()),
        doc_states: RwLock::new(HashMap::new()),
        locale: RwLock::new("en".to_string()),
    });

    // Serialized, not the default concurrency_level(4): on_change persists a DocState that
    // feeds forward into the next edit's incremental diff, so two edits (or an edit racing a
    // close) for the same document completing out of order could silently corrupt that state
    // -- resurrecting a closed document's entry, or overwriting a newer edit's result with an
    // older one's. tower-lsp dispatches every request AND notification (hover, completion,
    // did_change, did_close, ...) through the same buffer_unordered(concurrency_level) stream,
    // so concurrency_level(1) serializes the whole server, not just edit-related notifications
    // -- a hover/completion request now queues behind an in-flight on_change instead of running
    // alongside it, and this also disables `$/cancelRequest` support (tower-lsp's own doc
    // comment on concurrency_level(1) states this). A per-document lock around just on_change's
    // critical section would avoid both costs, but is real added complexity for a single-user
    // local language server with no real need for concurrent notification handling in the first
    // place -- accepted here as the simpler, safer trade-off, not an oversight.
    Server::new(stdin, stdout, socket)
        .concurrency_level(1)
        .serve(service)
        .await;
}
