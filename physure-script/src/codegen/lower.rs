//! Resolve lexical identities before emitting any target syntax. The cloned tree
//! retains PHS grouping, argument order and short-circuit expression boundaries.
use super::{names::Scope, CodegenError, ExportSpec, Target};
use crate::ast::*;
use crate::parser::{parse_phs_with_spans, IdentifierSpan};
use crate::symbolic::{Node, SymbolicParser};
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub struct Binding {
    pub original: String,
    pub emitted: String,
    pub line: usize,
    pub references: Vec<usize>,
    pub mutated: bool,
}

pub struct LoweredProgram {
    pub program: Program,
    pub bindings: Vec<Binding>,
    pub imports: Vec<ImportNode>,
    /// Original source order. Empty for AST-only callers, whose input carries
    /// statement lines but no token offsets.
    pub identifier_spans: Vec<IdentifierSpan>,
    labels: HashMap<String, usize>,
}

impl LoweredProgram {
    pub fn label(&self, emitted: &str) -> Option<&str> {
        self.labels
            .get(emitted)
            .map(|&id| self.bindings[id].original.as_str())
    }

    pub(super) fn reassigned(&self) -> HashSet<String> {
        self.labels
            .iter()
            .filter(|(_, id)| self.bindings[**id].mutated)
            .map(|(name, _)| name.clone())
            .collect()
    }
}

/// Parse and resolve directly from source, preserving token positions for
/// diagnostics without changing the serialized Program or running a script.
pub fn lower_source(source: &str, target: &Target) -> Result<LoweredProgram, CodegenError> {
    let (program, spans) =
        parse_phs_with_spans(source).map_err(|error| CodegenError::Generic(error.to_string()))?;
    let mut lowered = lower(&program, target)?;
    lowered.identifier_spans = spans;
    Ok(lowered)
}

pub fn lower(program: &Program, target: &Target) -> Result<LoweredProgram, CodegenError> {
    let mut resolver = Resolver {
        target,
        bindings: Vec::new(),
        imports: Vec::new(),
        parameters: HashMap::new(),
        written: HashSet::new(),
        temporary: 0,
    };
    let mut scope = Scope::new(target);
    let mut program = program.clone();
    resolver.declare_block(&mut scope, &program.statements, &program.lines, &[], 0);
    let labels = scope
        .symbols
        .values()
        .map(|&id| (resolver.bindings[id].emitted.clone(), id))
        .collect();
    resolver.block(&scope, &mut program.statements, &mut program.lines, false)?;
    Ok(LoweredProgram {
        program,
        bindings: resolver.bindings,
        imports: resolver.imports,
        identifier_spans: Vec::new(),
        labels,
    })
}

struct Resolver<'a> {
    target: &'a Target,
    bindings: Vec<Binding>,
    imports: Vec<ImportNode>,
    parameters: HashMap<usize, HashMap<String, String>>,
    written: HashSet<usize>,
    temporary: usize,
}

fn declarations(stmts: &[Statement], lines: &[usize], out: &mut Vec<(String, usize)>) {
    for (i, stmt) in stmts.iter().enumerate() {
        let line = lines.get(i).copied().unwrap_or_default();
        match stmt {
            Statement::Assignment(node) => out.push((node.name.clone(), line)),
            Statement::FunctionDef(f) => out.push((f.name.clone(), line)),
            Statement::While {
                body, body_lines, ..
            } => declarations(body, body_lines, out),
            Statement::Import(node) => match &node.specifier {
                ImportSpecifier::Symbols(symbols) => {
                    for s in symbols {
                        out.push((s.alias.as_ref().unwrap_or(&s.name).clone(), line));
                    }
                }
                ImportSpecifier::ModuleAlias(name) => out.push((name.clone(), line)),
                ImportSpecifier::Wildcard => {}
            },
            _ => {}
        }
    }
}

impl Resolver<'_> {
    fn bind(&mut self, scope: &mut Scope, original: String, emitted: String, line: usize) {
        scope.symbols.insert(original.clone(), self.bindings.len());
        self.bindings.push(Binding {
            original,
            emitted,
            line,
            references: Vec::new(),
            mutated: false,
        });
    }

    fn declare_block(
        &mut self,
        scope: &mut Scope,
        stmts: &[Statement],
        lines: &[usize],
        params: &[String],
        line: usize,
    ) {
        let mut names: Vec<_> = params.iter().map(|p| (p.clone(), line)).collect();
        declarations(stmts, lines, &mut names);
        let mut seen = HashSet::new();
        names.retain(|(s, _)| seen.insert(s.clone()));
        for (name, _) in &names {
            if let Some(&id) = scope.symbols.get(name) {
                scope.release(&self.bindings[id].emitted);
            }
        }
        let originals: Vec<_> = names.iter().map(|(s, _)| s.clone()).collect();
        for ((original, line), emitted) in names
            .into_iter()
            .zip(scope.allocate(self.target, &originals))
        {
            self.bind(scope, original, emitted, line);
        }
        // Python's prelude supplies these names. Resolve explicit PHS aliases
        // directly to the helper so an unused optional import stays lazy.
        if *self.target == Target::Python {
            for stmt in stmts {
                let Statement::Import(ImportNode {
                    path,
                    specifier: ImportSpecifier::Symbols(symbols),
                }) = stmt
                else {
                    continue;
                };
                if matches!(path.as_str(), "calc" | "builtins") {
                    for symbol in symbols {
                        let local = symbol.alias.as_ref().unwrap_or(&symbol.name);
                        self.bindings[scope.symbols[local]]
                            .emitted
                            .clone_from(&symbol.name);
                    }
                }
            }
        }
    }

    fn reference(&mut self, scope: &Scope, name: &mut String, line: usize) {
        if let Some(&id) = scope.symbols.get(name) {
            self.bindings[id].references.push(line);
            name.clone_from(&self.bindings[id].emitted);
        }
    }

    fn block(
        &mut self,
        scope: &Scope,
        stmts: &mut Vec<Statement>,
        lines: &mut Vec<usize>,
        in_loop: bool,
    ) -> Result<(), CodegenError> {
        let old_lines = std::mem::take(lines);
        for (i, mut stmt) in std::mem::take(stmts).into_iter().enumerate() {
            let line = old_lines.get(i).copied().unwrap_or_default();
            match &mut stmt {
                Statement::Assignment(a) => {
                    let id = scope.symbols[&a.name];
                    let binding = &mut self.bindings[id];
                    binding.mutated |= !self.written.insert(id) || in_loop;
                    a.name.clone_from(&binding.emitted);
                    self.decorators(scope, &mut a.decorators, line)?;
                    self.value(scope, &mut a.value, line, stmts, lines)?;
                }
                Statement::Expr(e) | Statement::Return(e) => {
                    self.value(scope, e, line, stmts, lines)?
                }
                Statement::GuardReturn { cond, value } => {
                    self.expr(scope, cond, line)?;
                    self.expr(scope, value, line)?;
                }
                Statement::While {
                    cond,
                    body,
                    body_lines,
                } => {
                    self.expr(scope, cond, line)?;
                    self.block(scope, body, body_lines, true)?;
                }
                Statement::FunctionDef(f) => {
                    let id = scope.symbols[&f.name];
                    f.name.clone_from(&self.bindings[id].emitted);
                    let mut child = scope.clone();
                    self.declare_block(&mut child, &f.body_stmts, &f.body_lines, &f.params, line);
                    let mut params = HashMap::new();
                    for p in &mut f.params {
                        let param = child.symbols[p];
                        self.written.insert(param);
                        let emitted = self.bindings[param].emitted.clone();
                        params.insert(std::mem::replace(p, emitted.clone()), emitted);
                    }
                    self.parameters.insert(id, params);
                    self.decorators(&child, &mut f.decorators, line)?;
                    self.block(&child, &mut f.body_stmts, &mut f.body_lines, false)?;
                }
                Statement::Export(node) => self.reference(scope, &mut node.symbol, line),
                Statement::Import(node) => {
                    match &mut node.specifier {
                        ImportSpecifier::ModuleAlias(alias) => self.reference(scope, alias, line),
                        ImportSpecifier::Symbols(symbols) => {
                            for s in symbols {
                                let original = s.alias.as_ref().unwrap_or(&s.name);
                                let name = &self.bindings[scope.symbols[original]].emitted;
                                s.alias = (*name != s.name).then(|| name.clone());
                            }
                        }
                        ImportSpecifier::Wildcard => {}
                    }
                    self.imports.push(node.clone());
                }
            }
            stmts.push(stmt);
            lines.push(line);
        }
        Ok(())
    }

    fn decorators(
        &mut self,
        scope: &Scope,
        decorators: &mut [DecoratorNode],
        line: usize,
    ) -> Result<(), CodegenError> {
        for d in decorators {
            for arg in &mut d.args {
                self.expr(scope, arg, line)?;
            }
        }
        Ok(())
    }

    // A leading 'where' chain evaluates at the statement's position. Give each
    // value one private local, so reusing a measurement retains its correlation.
    fn value(
        &mut self,
        scope: &Scope,
        expr: &mut Expr,
        line: usize,
        out: &mut Vec<Statement>,
        lines: &mut Vec<usize>,
    ) -> Result<(), CodegenError> {
        if !matches!(expr,Expr::FunctionCall{name,..} if name == "let") {
            return self.expr(scope, expr, line);
        }
        let mut local = scope.clone();
        while let Expr::FunctionCall { name, args, .. } = expr {
            if name != "let" {
                break;
            }
            let [Expr::Identifier(bound), value, body] = args.as_mut_slice() else {
                return Err(CodegenError::Generic(format!(
                    "Invalid where binding at line {line}"
                )));
            };
            self.expr(&local, value, line)?;
            let name = local.temporary(self.target, &mut self.temporary);
            self.bind(&mut local, bound.clone(), name.clone(), line);
            out.push(Statement::Assignment(AssignmentNode {
                name,
                value: std::mem::replace(value, Expr::Bool(false)),
                decorators: vec![],
            }));
            lines.push(line);
            *expr = std::mem::replace(body, Expr::Bool(false));
        }
        self.expr(&local, expr, line)
    }

    fn expr(&mut self, scope: &Scope, expr: &mut Expr, line: usize) -> Result<(), CodegenError> {
        match expr {
            Expr::Identifier(name) => self.reference(scope, name, line),
            Expr::BinaryOp { op, left, right } => {
                self.expr(scope, left, line)?;
                if *op != BinaryOp::Convert {
                    self.expr(scope, right, line)?;
                }
            }
            Expr::FunctionCall { name, args, .. } if name == "let" => {
                // Never hoist across a conditional, a loop, or an earlier operand.
                let [Expr::Identifier(var), value, body] = args.as_mut_slice() else {
                    return Err(CodegenError::Generic(format!(
                        "Invalid where binding at line {line}"
                    )));
                };
                self.local_expr(scope, var, value, body, line)?;
            }
            Expr::FunctionCall { name, args, kwargs } => {
                let id = scope.symbols.get(name);
                self.reference(scope, name, line);
                for arg in args {
                    self.expr(scope, arg, line)?;
                }
                for (key, value) in kwargs {
                    if let Some(param) = id
                        .and_then(|id| self.parameters.get(id))
                        .and_then(|params| params.get(key))
                    {
                        key.clone_from(param);
                    }
                    self.expr(scope, value, line)?;
                }
            }
            Expr::ForExpr {
                var,
                iterable,
                body,
            } => self.local_expr(scope, var, iterable, body, line)?,
            Expr::Str(text) => self.interpolation(scope, text, line),
            Expr::Quantity(_) | Expr::Bool(_) => {}
        }
        Ok(())
    }

    fn local_expr(
        &mut self,
        scope: &Scope,
        var: &mut String,
        value: &mut Expr,
        body: &mut Expr,
        line: usize,
    ) -> Result<(), CodegenError> {
        self.expr(scope, value, line)?;
        let mut local = scope.clone();
        let name = local
            .allocate(self.target, std::slice::from_ref(var))
            .remove(0);
        self.bind(&mut local, std::mem::replace(var, name.clone()), name, line);
        self.expr(&local, body, line)
    }

    // Only replace identifier tokens inside a parsed interpolation. Byte ranges
    // leave unit spellings, Unicode text and unparseable brace pairs intact.
    fn interpolation(&mut self, scope: &Scope, text: &mut String, line: usize) {
        let mut replacements = Vec::new();
        let mut at = 0;
        while let Some(start) = text[at..].find('{') {
            let start = at + start + 1;
            let Some(end) = text[start..].find('}') else {
                break;
            };
            at = start + end + 1;
            let inner = &text[start..start + end];
            let Ok((parsed, spans)) = parse_phs_with_spans(inner) else {
                continue;
            };
            if !matches!(parsed.statements.first(), Some(Statement::Expr(_))) {
                continue;
            }
            for span in spans {
                let mut name = inner[span.start..span.end].to_owned();
                self.reference(scope, &mut name, line);
                replacements.push((start + span.start..start + span.end, name));
            }
        }
        for (range, name) in replacements.into_iter().rev() {
            text.replace_range(range, &name);
        }
    }
}

fn problem(line: usize, message: impl std::fmt::Display) -> CodegenError {
    CodegenError::Generic(format!("line {line}: {message}"))
}

// A callable uses the caller's quantities in place of the selected declarations.
// Resolve these before removing anything, so duplicate assignments cannot silently
// change which initializer was selected.
fn validate_export(program: &Program, spec: &ExportSpec, target: &Target) -> Result<(), CodegenError> {
    let mut scope = Scope::new(target);
    if spec.function.is_empty()
        || !spec
            .function
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        || scope.allocate(target, std::slice::from_ref(&spec.function))[0] != spec.function
    {
        return Err(CodegenError::Generic(format!(
            "invalid {target:?} function name '{}'",
            spec.function
        )));
    }
    let mut inputs = HashSet::new();
    if spec.inputs.is_empty() {
        return Err(CodegenError::Generic("missing callable inputs".into()));
    }
    for name in &spec.inputs {
        if name.is_empty() || !inputs.insert(name) {
            return Err(CodegenError::Generic(format!(
                "empty or duplicate input '{name}'"
            )));
        }
    }
    let mut assigned = HashSet::new();
    let mut non_quantity = HashSet::new();
    for (i, stmt) in program.statements.iter().enumerate() {
        let line = program.lines.get(i).copied().unwrap_or_default();
        match stmt {
            Statement::Assignment(a) if a.decorators.is_empty() => {
                if !assigned.insert(&a.name) && inputs.contains(&a.name) {
                    return Err(problem(line, format!("ambiguous input '{}'", a.name)));
                }
                let is_non_quantity = matches!(a.value, Expr::Str(_))
                    || super::is_definitely_bool(&a.value, &non_quantity);
                if is_non_quantity {
                    non_quantity.insert(a.name.clone());
                } else {
                    non_quantity.remove(&a.name);
                }
                if (inputs.contains(&a.name) || a.name == spec.result) && is_non_quantity {
                    return Err(problem(line, format!("'{}' must be a quantity", a.name)));
                }
            }
            Statement::Expr(Expr::FunctionCall { name, .. })
                if matches!(name.as_str(), "assert" | "exact_assert") => {}
            _ => return Err(problem(line, "unsupported statement in callable")),
        }
    }
    for name in spec.inputs.iter().chain(std::iter::once(&spec.result)) {
        if !assigned.contains(name) {
            return Err(CodegenError::Generic(format!(
                "missing assignment for '{name}'"
            )));
        }
    }
    Ok(())
}

type Equation = (Node, Node);

#[derive(Default)]
struct StaticScript {
    script: bool,
    declared: HashSet<String>,
    equations: HashMap<String, Equation>,
    signatures: HashMap<String, Vec<String>>,
    functions: Vec<FunctionDefNode>,
    values: HashSet<String>,
    solvers: HashSet<String>,
}

fn literal_equation(text: &str, line: usize) -> Result<Option<Equation>, CodegenError> {
    if !text.contains('=') {
        return Ok(None);
    }
    if text.contains(['{', '}']) {
        return Err(problem(
            line,
            "unsupported dynamic equation with interpolation",
        ));
    }
    SymbolicParser::parse_equation_str(text)
        .map_err(|e| problem(line, format!("unsupported equation: {e}")))
}

impl StaticScript {
    // Only literal algebra enters the symbolic parser. Never resolve an unknown
    // equation by running its producer, even when the other operand is literal.
    fn equation(&self, expr: &Expr, line: usize) -> Result<Option<Equation>, CodegenError> {
        match expr {
            Expr::Str(text) => literal_equation(text, line),
            Expr::FunctionCall { name, args, kwargs }
                if self.solvers.contains(name) || name == "solve" =>
            {
                let unsupported = || {
                    problem(
                        line,
                        "unsupported dynamic equation: solve needs a literal equation and target",
                    )
                };
                let [source, Expr::Str(symbol)] = args.as_slice() else {
                    return Err(unsupported());
                };
                if !kwargs.is_empty() || symbol.contains(['{', '}']) {
                    return Err(unsupported());
                }
                let (lhs, rhs) = match source {
                    Expr::Identifier(id) => self.equations.get(id).cloned(),
                    Expr::Str(text) => literal_equation(text, line)?,
                    _ => None,
                }
                .ok_or_else(unsupported)?;
                let expression = Node::Sub(Box::new(lhs), Box::new(rhs));
                let solution = expression
                    .solve_equation(symbol)
                    .map_err(|e| problem(line, e))?;
                // With all variables bound the interpreter would compute a
                // quantity immediately. Emitting a function would drop that value.
                let mut symbols = HashSet::new();
                solution.free_symbols(&mut symbols);
                let mut unbound = false;
                for name in symbols {
                    if !self.values.contains(&name)
                        && !crate::globals::is_global(&name).map_err(|e| problem(line, e))?
                    {
                        unbound = true;
                        break;
                    }
                }
                if !unbound {
                    return Err(problem(
                        line,
                        "unsupported dynamic equation: solve would evaluate a bound expression",
                    ));
                }
                Ok(Some((Node::Symbol(symbol.clone()), solution)))
            }
            _ => Ok(None),
        }
    }

    fn check_expr(
        &self,
        expr: &Expr,
        line: usize,
        locals: &mut Vec<String>,
        interpolated: bool,
    ) -> Result<(), CodegenError> {
        match expr {
            Expr::Identifier(id) => {
                if self.equations.contains_key(id) {
                    return Err(problem(
                        line,
                        format!("unsupported dynamic equation reference '{id}'"),
                    ));
                }
                if !self.values.contains(id) && !locals.contains(id) {
                    if !crate::globals::is_global(id).map_err(|e| problem(line, e))? {
                        return Err(problem(line, format!("unbound name '{id}'")));
                    }
                    if interpolated {
                        return Err(problem(
                            line,
                            format!("unsupported constant '{id}' in interpolation"),
                        ));
                    }
                }
            }
            Expr::BinaryOp { op, left, right } => {
                self.check_expr(left, line, locals, interpolated)?;
                if *op != BinaryOp::Convert {
                    self.check_expr(right, line, locals, interpolated)?;
                }
            }
            Expr::FunctionCall { name, args, kwargs } => {
                if let ("let", [Expr::Identifier(id), value, body]) =
                    (name.as_str(), args.as_slice())
                {
                    self.check_expr(value, line, locals, interpolated)?;
                    locals.push(id.clone());
                    self.check_expr(body, line, locals, interpolated)?;
                    locals.pop();
                    return Ok(());
                }
                if let Some((lhs, rhs)) = self.equations.get(name) {
                    if interpolated {
                        return Err(problem(line, "unsupported equation call in interpolation"));
                    }
                    let keys: Vec<_> = kwargs.iter().map(|(k, _)| k.clone()).collect();
                    let mut needed = HashSet::new();
                    rhs.free_symbols(&mut needed);
                    let mut missing = false;
                    for key in &needed {
                        if !keys.contains(key)
                            && !crate::globals::is_global(key).map_err(|e| problem(line, e))?
                        {
                            missing = true;
                        }
                    }
                    if !matches!(lhs, Node::Symbol(_))
                        || !args.is_empty()
                        || keys.is_empty()
                        || keys.iter().collect::<HashSet<_>>().len() != keys.len()
                        || missing
                        || keys.iter().any(|key| !needed.contains(key))
                        || self
                            .signatures
                            .get(name)
                            .is_some_and(|order| order != &keys)
                    {
                        return Err(problem(
                            line,
                            format!("unsupported equation arguments for '{name}'"),
                        ));
                    }
                } else if !kwargs.is_empty() || name == "solve" || self.solvers.contains(name) {
                    return Err(problem(
                        line,
                        format!("unsupported dynamic equation call '{name}'"),
                    ));
                } else if super::as_comparison_op(expr).is_none()
                    && super::as_logical_op(expr).is_none()
                    && !matches!(name.as_str(), "assert" | "exact_assert")
                    && !(self.script
                        && (self.declared.contains(name)
                            || crate::reserved::CORE_FUNCTIONS.contains(&name.as_str())))
                {
                    return Err(problem(line, format!("unsupported static call '{name}'")));
                }
                for arg in args {
                    self.check_expr(arg, line, locals, interpolated)?;
                }
                for (_, arg) in kwargs {
                    self.check_expr(arg, line, locals, interpolated)?;
                }
            }
            Expr::Str(text) => {
                for part in super::split_interpolated(text) {
                    if let super::StrPart::Expr(inner) = part {
                        self.check_expr(&inner, line, locals, true)?;
                    }
                }
            }
            Expr::Quantity(q) => super::refuse_literal(q).map_err(|e| problem(line, e))?,
            Expr::Bool(_) => {}
            Expr::ForExpr { var, iterable, body } if self.script => {
                self.check_expr(iterable, line, locals, interpolated)?;
                locals.push(var.clone());
                self.check_expr(body, line, locals, interpolated)?;
                locals.pop();
            }
            Expr::ForExpr { .. } => return Err(problem(line, "unsupported static comprehension")),
        }
        Ok(())
    }

    fn rewrite(&mut self, expr: &Expr, line: usize) -> Result<Expr, CodegenError> {
        self.check_expr(expr, line, &mut Vec::new(), false)?;
        let before = self.functions.len();
        let result = super::rewrite_equation_calls(
            expr,
            &self.equations,
            &mut self.functions,
            &mut self.signatures,
        )
        .map_err(|e| problem(line, e))?;
        for f in &self.functions[before..] {
            if let [Statement::Expr(body)] = f.body_stmts.as_slice() {
                self.check_expr(body, line, &mut f.params.clone(), false)?;
            }
        }
        Ok(result)
    }
}

pub(super) fn static_program(
    program: &Program,
    export: Option<&ExportSpec>,
    target: &Target,
) -> Result<Program, CodegenError> {
    if let Some(spec) = export {
        validate_export(program, spec, target)?;
    }
    let mut state = StaticScript {
        script: export.is_none(),
        ..StaticScript::default()
    };
    let mut statements = Vec::new();
    let mut lines = Vec::new();
    for (i, stmt) in program.statements.iter().enumerate() {
        let line = program.lines.get(i).copied().unwrap_or_default();
        crate::globals::refuse_global_bindings(stmt, &|_| None).map_err(|e| problem(line, e))?;
        let output = match stmt {
            Statement::Import(node) if node.path == "calc" => {
                match &node.specifier {
                    ImportSpecifier::Symbols(syms) if syms.iter().all(|s| s.name == "solve") => {
                        state.solvers.extend(
                            syms.iter()
                                .map(|s| s.alias.clone().unwrap_or_else(|| s.name.clone())),
                        );
                    }
                    ImportSpecifier::Wildcard => {
                        state.solvers.insert("solve".into());
                    }
                    _ => return Err(problem(line, "unsupported static import")),
                }
                // Retain aliases for native function bodies. Calls lowered
                // symbolically at the top level no longer use the import.
                if !state.script {
                    continue;
                }
                stmt.clone()
            }
            Statement::FunctionDef(f) if state.script && f.decorators.is_empty() => {
                state.declared.insert(f.name.clone());
                stmt.clone()
            }
            Statement::While { .. } if state.script => stmt.clone(),
            Statement::Assignment(a) if a.decorators.is_empty() => {
                if state.equations.contains_key(&a.name) || state.solvers.contains(&a.name) {
                    return Err(problem(line, format!("cannot rebind '{}'", a.name)));
                }
                if export.is_some_and(|e| e.inputs.contains(&a.name)) {
                    state.values.insert(a.name.clone());
                    continue;
                }
                if let Some(equation) = state.equation(&a.value, line)? {
                    if export.is_some() || state.values.contains(&a.name) {
                        return Err(problem(line, "unsupported equation binding"));
                    }
                    state.equations.insert(a.name.clone(), equation);
                    continue;
                }
                let value = state.rewrite(&a.value, line)?;
                state.values.insert(a.name.clone());
                Statement::Assignment(AssignmentNode { value, ..a.clone() })
            }
            Statement::Expr(expr) => Statement::Expr(state.rewrite(expr, line)?),
            _ => return Err(problem(line, "unsupported static statement")),
        };
        statements.push(output);
        lines.push(line);
    }
    let mut all_lines = vec![0; state.functions.len()];
    all_lines.extend(lines);
    let mut all = state
        .functions
        .into_iter()
        .map(Statement::FunctionDef)
        .collect::<Vec<_>>();
    all.extend(statements);
    Ok(Program {
        statements: all,
        lines: all_lines,
    })
}

pub(super) fn callable(
    program: &Program,
    spec: &ExportSpec,
    target: &Target,
) -> Result<FunctionDefNode, CodegenError> {
    // Introduce the parameters before allocating target names. This lets input
    // references, locals and the selected result share one lexical scope.
    let mut body_stmts = program.statements.clone();
    body_stmts.push(Statement::Return(Expr::Identifier(spec.result.clone())));
    let function = FunctionDefNode {
        name: spec.function.clone(),
        params: spec.inputs.clone(),
        param_units: vec![None; spec.inputs.len()],
        body_stmts,
        body_lines: program.lines.clone(),
        decorators: Vec::new(),
        doc: None,
        scope: None,
    };
    let wrapper = Program {
        statements: vec![Statement::FunctionDef(function)],
        lines: vec![0],
    };
    let mut lowered = lower(&wrapper, target)?;
    let Statement::FunctionDef(f) = lowered.program.statements.remove(0) else {
        unreachable!()
    };
    Ok(f)
}
