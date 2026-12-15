//! Resolve lexical identities before emitting any target syntax. The cloned tree
//! retains PHS grouping, argument order and short-circuit expression boundaries.
use super::{names::Scope, CodegenError, Target};
use crate::ast::*;
use crate::parser::{parse_phs_with_spans, IdentifierSpan};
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
