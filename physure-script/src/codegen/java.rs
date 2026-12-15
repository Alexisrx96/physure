use crate::ast::{AssignmentNode, BinaryOp, Expr, FunctionDefNode, Program, Statement};
use crate::codegen::{push_block_lines, refuse_unsupported_call, terminate_statement, CodeGenerator, CodegenError};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};

#[derive(Debug, Clone)]
pub struct JavaTranspiler {
    pub class_name: String,
}

impl Default for JavaTranspiler {
    fn default() -> Self {
        Self {
            class_name: "Main".to_string(),
        }
    }
}

impl JavaTranspiler {
    pub fn new(class_name: &str) -> Self {
        Self {
            class_name: class_name.to_string(),
        }
    }
}

/// A top-level class must not shadow a type the generated program uses.
pub fn validate_class_name(name: &str) -> Result<(), CodegenError> {
    let reserved = matches!(name,
        "abstract" | "assert" | "boolean" | "break" | "byte" | "case" | "catch" | "char" |
        "class" | "const" | "continue" | "default" | "do" | "double" | "else" | "enum" |
        "extends" | "final" | "finally" | "float" | "for" | "goto" | "if" | "implements" |
        "import" | "instanceof" | "int" | "interface" | "long" | "native" | "new" |
        "package" | "private" | "protected" | "public" | "return" | "short" | "static" |
        "strictfp" | "super" | "switch" | "synchronized" | "this" | "throw" | "throws" |
        "transient" | "try" | "void" | "volatile" | "while" | "true" | "false" | "null" |
        "_" | "var" | "yield" | "record" | "sealed" | "permits" |
        "Quantity" | "PhyEquation" | "PhyFunction" | "String" | "System" | "Double" | "AssertionError"
    );
    let valid = !name.is_empty() && name.chars().enumerate().all(|(i, c)| {
        c.is_alphabetic() || matches!(c, '_' | '$') || (i > 0 && c.is_ascii_digit())
    });
    if reserved || !valid {
        return Err(CodegenError::Generic(format!(
            "Invalid or reserved Java class name '{name}'. Use a filename such as Main.java"
        )));
    }
    Ok(())
}

impl CodeGenerator for JavaTranspiler {
    fn generate_program(&self, program: &Program) -> Result<String, CodegenError> {
        validate_class_name(&self.class_name)?;
        let lowered = super::lower::lower(program, &super::Target::JavaWithClass(self.class_name.clone()))?;
        JavaEmitter::default().emit(&lowered, &self.class_name)
    }
}

/// Imports belong to a single emission, even when a transpiler is reused.
#[derive(Default)]
struct JavaEmitter {
    imports: RefCell<BTreeSet<&'static str>>,
}

impl JavaEmitter {
    fn emit(&self, lowered: &super::lower::LoweredProgram, class_name: &str) -> Result<String, CodegenError> {
        let program = &lowered.program;
        let mut functions = Vec::new();
        let mut main_stmts = Vec::new();
        let mut main_declared_vars = HashSet::new();
        let mut known_bool_vars: HashSet<String> = HashSet::new();

        for stmt in &program.statements {
            match stmt {
                Statement::FunctionDef(f) => {
                    functions.push(self.generate_function_def_stmt(f)?);
                }
                Statement::Assignment(node) => {
                    main_stmts.push(self.generate_java_assignment(node, "        ", &mut main_declared_vars, &mut known_bool_vars)?);
                    if let Some(label) = lowered.label(&node.name) {
                        main_stmts.push(format!("        System.out.println(\"{}: \" + {});", label, node.name));
                    }
                }
                Statement::Expr(expr) => {
                    match super::as_assert_call(expr, &known_bool_vars) {
                        Some(super::AssertShape::Bool { condition }) => {
                            let cond_code = self.generate_expr(condition)?;
                            main_stmts.push(format!("        if (!({})) throw new AssertionError(\"assertion failed\");", cond_code));
                        }
                        Some(super::AssertShape::BoolWithMessage { condition, message }) => {
                            let cond_code = self.generate_expr(condition)?;
                            let msg_code = self.generate_expr(message)?;
                            main_stmts.push(format!("        if (!({})) throw new AssertionError({});", cond_code, msg_code));
                        }
                        Some(super::AssertShape::Quantities { kind, actual, expected }) => {
                            let a_code = self.generate_expr(actual)?;
                            let b_code = self.generate_expr(expected)?;
                            let method = if kind == "assert" { "physAssert" } else { "physExactAssert" };
                            main_stmts.push(format!("        {}.{}({});", a_code, method, b_code));
                        }
                        None => {
                            let val = self.generate_expr(expr)?;
                            main_stmts.push(format!("        System.out.println({});", val));
                        }
                    }
                }
                Statement::While { .. } => {
                    main_stmts.push(format!("        {}", self.generate_statement(stmt, &mut main_declared_vars, &mut known_bool_vars)?));
                }
                _ => {}
            }
        }

        let mut out = String::from(concat!("// Generated by PhysureScript (PHS) Compiler v", env!("CARGO_PKG_VERSION"), "\n"));
        for name in self.imports.borrow().iter() {
            out.push_str(&format!("import com.physure.{name};\n"));
        }
        out.push_str(&format!("\npublic class {class_name} {{\n"));

        for func in functions {
            out.push_str(&func);
            out.push('\n');
        }

        if !main_stmts.is_empty() {
            out.push_str("    public static void main(String[] args) {\n");
            out.push_str(&main_stmts.join("\n"));
            out.push_str("\n    }\n");
        }

        out.push_str("}\n");
        Ok(out)
    }

    /// Emits one Java local-variable declaration or reassignment, tracking `known_bool_vars` so a
    /// later use of this name (another assignment, or an `assert` call) knows whether it holds a
    /// `boolean`. `indent` is the caller's own per-line prefix.
    fn generate_java_assignment(
        &self,
        node: &AssignmentNode,
        indent: &str,
        declared_vars: &mut HashSet<String>,
        known_bool_vars: &mut HashSet<String>,
    ) -> Result<String, CodegenError> {
        let val = self.generate_expr(&node.value)?;
        let var_name = node.name.clone();
        let is_reassign = declared_vars.contains(&var_name);
        let is_bool_now = super::is_definitely_bool(&node.value, known_bool_vars);

        if is_reassign && known_bool_vars.contains(&var_name) && !is_bool_now {
            return Err(CodegenError::Generic(format!(
                "'{}' was previously assigned a Bool expression and cannot be reassigned to a non-Bool value in Java codegen",
                node.name
            )));
        }
        if !is_reassign {
            declared_vars.insert(var_name.clone());
        }
        if is_bool_now {
            known_bool_vars.insert(var_name.clone());
        } else {
            known_bool_vars.remove(&var_name);
        }

        if is_reassign {
            return Ok(format!("{}{} = {};", indent, var_name, val));
        }
        if is_bool_now {
            return Ok(format!("{}boolean {} = {};", indent, var_name, val));
        }
        Ok(java_declaration(indent, &var_name, &node.value, val, &mut self.imports.borrow_mut()))
    }

    fn generate_function_def_stmt(&self, f: &FunctionDefNode) -> Result<String, CodegenError> {
        self.imports.borrow_mut().insert("Quantity");
        let mut out = String::new();
        out.push_str(&format!("    public static Quantity {}(", f.name));
        let params: Vec<String> = f.params.iter().map(|p| format!("Quantity {}", p)).collect();
        out.push_str(&params.join(", "));
        out.push_str(") {\n");
        let mut fn_declared_vars = HashSet::new();
        let mut fn_known_bool_vars: HashSet<String> = HashSet::new();
        for p in &f.params {
            fn_declared_vars.insert(p.clone());
        }
        let last_idx = f.body_stmts.len().saturating_sub(1);
        for (i, stmt) in f.body_stmts.iter().enumerate() {
            if i == last_idx {
                if let Statement::Expr(ref e) = stmt {
                    out.push_str(&format!("        return {};\n", self.generate_expr(e)?));
                } else {
                    let stmt_code = self.generate_statement(stmt, &mut fn_declared_vars, &mut fn_known_bool_vars)?;
                    out.push_str(&format!("        {}\n", terminate_statement(stmt_code)));
                }
            } else {
                let stmt_code = self.generate_statement(stmt, &mut fn_declared_vars, &mut fn_known_bool_vars)?;
                out.push_str(&format!("        {}\n", terminate_statement(stmt_code)));
            }
        }
        out.push_str("    }\n");
        Ok(out)
    }

    fn generate_statement(&self, stmt: &Statement, declared_vars: &mut HashSet<String>, known_bool_vars: &mut HashSet<String>) -> Result<String, CodegenError> {
        match stmt {
            Statement::FunctionDef(f) => self.generate_function_def_stmt(f),
            Statement::Assignment(node) => self.generate_java_assignment(node, "", declared_vars, known_bool_vars),
            Statement::Expr(expr) => self.generate_expr_statement(expr, known_bool_vars),
            Statement::Return(expr) => Ok(format!("return {}", self.generate_expr(expr)?)),
            Statement::GuardReturn { cond, value } => {
                Ok(format!("if ({}) {{ return {}; }}", self.generate_expr(cond)?, self.generate_expr(value)?))
            }
            Statement::While { cond, body, .. } => self.generate_while(cond, body, declared_vars, known_bool_vars),
            _ => Ok(String::new()),
        }
    }

    fn string_expr(&self, text: &str) -> Result<String, CodegenError> {
        // Java has no interpolating literal, but `+` concatenates and calls
        // toString() on each operand, which is what the interpreter does too.
        let parts = super::split_interpolated(text);
        let mut pieces = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            match part {
                super::StrPart::Text(t) => pieces.push(super::quoted_string(t)?),
                super::StrPart::Expr(e) => {
                    // The chain has to start from a String, or `+` between two
                    // numbers would add them instead of concatenating.
                    if i == 0 {
                        pieces.push("\"\"".to_string());
                    }
                    pieces.push(self.generate_expr(e)?);
                }
            }
        }
        Ok(if pieces.len() == 1 { pieces.remove(0) } else { format!("({})", pieces.join(" + ")) })
    }

    fn binary_expr(&self, op: BinaryOp, left: &Expr, right: &Expr) -> Result<String, CodegenError> {
        let l = self.generate_expr(left)?;
        super::method_binary_expr(op, &l, right, "getValue()", |e| self.generate_expr(e))
    }

    fn call_expr(&self, expr: &Expr, name: &str, args: &[Expr], kwargs: &[(String, Expr)]) -> Result<String, CodegenError> {
        if let ("let", [Expr::Identifier(bound), value, body]) = (name, args) {
            let value = self.generate_expr(value)?;
            let body = self.generate_expr(body)?;
            return Ok(format!("java.util.Optional.of({value}).map({bound} -> {body}).get()"));
        }
        if let Some((op_sym, l, r)) = super::as_comparison_op(expr) {
            let (l_str, r_str) = (self.generate_expr(l)?, self.generate_expr(r)?);
            if super::both_definitely_bool(l, r) {
                return Ok(format!("({} {} {})", l_str, op_sym, r_str));
            }
            return Ok(comparison_expr(op_sym, &l_str, &r_str));
        }
        if let Some(logical) = super::as_logical_op(expr) {
            return super::c_logical_expr(logical, |e| self.generate_expr(e));
        }
        refuse_unsupported_call("Java", name, args, kwargs)?;
        let arg_strs = args.iter().map(|a| self.generate_expr(a)).collect::<Result<Vec<_>, _>>()?;
        Ok(format!("{}({})", name, arg_strs.join(", ")))
    }

    /// An expression statement: an `assert` call becomes the check it stands for.
    fn generate_expr_statement(&self, expr: &Expr, known_bool_vars: &HashSet<String>) -> Result<String, CodegenError> {
        match super::as_assert_call(expr, known_bool_vars) {
            Some(super::AssertShape::Bool { condition }) => {
                Ok(format!("if (!({})) throw new AssertionError(\"assertion failed\")", self.generate_expr(condition)?))
            }
            Some(super::AssertShape::BoolWithMessage { condition, message }) => {
                Ok(format!("if (!({})) throw new AssertionError({})", self.generate_expr(condition)?, self.generate_expr(message)?))
            }
            Some(super::AssertShape::Quantities { kind, actual, expected }) => {
                let a_code = self.generate_expr(actual)?;
                let b_code = self.generate_expr(expected)?;
                let method = if kind == "assert" { "physAssert" } else { "physExactAssert" };
                Ok(format!("{}.{}({})", a_code, method, b_code))
            }
            None => self.generate_expr(expr),
        }
    }

    fn generate_while(
        &self,
        cond: &Expr,
        body: &[Statement],
        declared_vars: &mut HashSet<String>,
        known_bool_vars: &mut HashSet<String>,
    ) -> Result<String, CodegenError> {
        let cond_str = self.generate_expr(cond)?;
        let mut lines = Vec::new();
        for s in body {
            push_block_lines(&mut lines, self.generate_statement(s, declared_vars, known_bool_vars)?);
        }
        Ok(format!("while ({}) {{\n{}\n}}", cond_str, lines.join("\n")))
    }

    fn generate_expr(&self, expr: &Expr) -> Result<String, CodegenError> {
        match expr {
            Expr::Str(text) => self.string_expr(text),
            Expr::Bool(b) => Ok(if *b { "true" } else { "false" }.to_string()),
            Expr::Identifier(id) => Ok(id.clone()),
            Expr::Quantity(q) => {
                self.imports.borrow_mut().insert("Quantity");
                quantity_expr(q)
            }
            Expr::BinaryOp { op, left, right } => self.binary_expr(*op, left, right),
            Expr::FunctionCall { name, args, kwargs } => self.call_expr(expr, name, args, kwargs),
            Expr::ForExpr { var, iterable, body } => {
                let it_str = self.generate_expr(iterable)?;
                let var_str = var.clone();
                let body_str = self.generate_expr(body)?;
                Ok(format!("({}).stream().map({} -> {}).collect(java.util.stream.Collectors.toList())", it_str, var_str, body_str))
            }
        }
    }
}

/// A quantity literal, with its uncertainty and unit when it has them.
fn quantity_expr(q: &crate::ast::QuantityNode) -> Result<String, CodegenError> {
    super::refuse_literal(q)?;
    let mut args = vec![format!("{:?}", q.magnitude)];
    if let Some(unc) = q.uncertainty {
        args.push(format!("{:?}", unc));
    }
    if let Some(ref unit) = q.unit {
        args.push(format!("\"{}\"", unit));
    }
    let constructor = if q.uncertainty.is_some() { "withUncertainty" } else { "of" };
    // the degrees of freedom of the uncertainty (JCGM 100:2008 4.3.2) go with it: `withDof` returns the quantity
    let dof = match q.dof {
        Some(nu) if nu.is_infinite() => ".withDof(Double.POSITIVE_INFINITY)".to_string(),
        Some(nu) => format!(".withDof({:?})", nu),
        None => String::new(),
    };
    Ok(format!("Quantity.{}({}){}", constructor, args.join(", "), dof))
}

/// A comparison operator as Java: `Quantity.phsCompare`, the core's comparison through JNI, so that the program
/// answers what the interpreter answers. `greaterThan`/`lessThan` converted the right side to the left's unit and
/// compared, and `equals` was exact (same unit, same bits): `1 km == 1000 m` was false.
fn comparison_expr(op_sym: &str, l_str: &str, r_str: &str) -> String {
    format!("{}.phsCompare({}, \"{}\")", l_str, r_str, op_sym)
}

/// The declaration of a variable first assigned `val`, typed by what the expression is.
fn java_declaration(indent: &str, var_name: &str, value: &Expr, val: String, imports: &mut BTreeSet<&'static str>) -> String {
    let literal = match value {
        Expr::Str(text) => Some(text.as_str()),
        _ => None,
    };
    let is_equation = literal.is_some_and(|t| t.contains('=') && !t.contains('{'));
    if literal.is_some() && !is_equation {
        format!("{}String {} = {};", indent, var_name, val)
    } else if (val.starts_with('"') && val.contains('=')) || val.contains(".solve(") || val.starts_with("PhyEquation") {
        let init = if val.starts_with('"') { format!("PhyEquation.of({})", val) } else { val };
        imports.insert("PhyEquation");
        format!("{}PhyEquation {} = {};", indent, var_name, init)
    } else if val.starts_with("PhyFunction") {
        imports.insert("PhyFunction");
        format!("{}PhyFunction {} = {};", indent, var_name, val)
    } else {
        imports.insert("Quantity");
        format!("{}Quantity {} = {};", indent, var_name, val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{FunctionDefNode, QuantityNode};

    #[test]
    fn java_class_validation_at_library_boundary() {
        let program = crate::parser::parse_phs("v = 1 m").unwrap();
        for name in ["", "bad-class", "class", "false", "_", "9Speed", "System", "Quantity", "A.B"] {
            assert!(JavaTranspiler::new(name).generate_program(&program).is_err(), "{name}");
        }
        for name in ["Main", "Velocity2", "A_B", "Speed$Test"] {
            assert!(JavaTranspiler::new(name).generate_program(&program).is_ok(), "{name}");
        }
    }

    #[test]
    fn java_invalid_target_precedes_program_evaluation() {
        let program = crate::parser::parse_phs("result = 1 m + 1 s").unwrap();
        let target = crate::codegen::Target::JavaWithClass("bad-name".into());
        let error = crate::codegen::transpile(&program, target).unwrap_err();
        assert!(error.to_string().contains("Java class name"), "{error}");
    }

    #[test]
    fn java_imports_only_types_used_by_the_program() {
        let generator = JavaTranspiler::default();
        for (source, expected) in [
            ("speed = 72 km/h\ntime = 30 s\nresult = speed * time", vec!["import com.physure.Quantity;"]),
            ("\"Quantity.of(1) PhyEquation PhyFunction\"", vec![]),
            ("\"x = y\"", vec![]),
            ("law = \"x = y\"", vec!["import com.physure.PhyEquation;"]),
            ("fn identity(x) = x", vec!["import com.physure.Quantity;"]),
        ] {
            let code = generator.generate_program(&crate::parser::parse_phs(source).unwrap()).unwrap();
            assert_eq!(code.lines().filter(|line| line.starts_with("import ")).collect::<Vec<_>>(), expected, "{code}");
        }
    }

    #[test]
    fn test_transpile_function_def() {
        let transpiler = JavaTranspiler::default();
        let func = Statement::FunctionDef(FunctionDefNode {
            name: "kinetic_energy".to_string(),
            params: vec!["m".to_string(), "v".to_string()],
            param_units: vec![None, None],
            body_stmts: vec![Statement::Expr(Expr::BinaryOp {
                op: BinaryOp::Mul,
                left: Box::new(Expr::Identifier("m".to_string())),
                right: Box::new(Expr::Identifier("v".to_string())),
            })],
            body_lines: vec![],
            decorators: Vec::new(),
            doc: None,
            scope: None,
        });
        
        let result = transpiler.generate_program(&Program { statements: vec![func], lines: vec![1] }).unwrap();
        assert!(result.contains("public static Quantity kineticEnergy(Quantity m, Quantity v)"));
        assert!(result.contains("return m.multiply(v);"));
    }

    #[test]
    fn test_transpile_quantity_with_uncertainty() {
        let transpiler = JavaEmitter::default();
        let q = Expr::Quantity(QuantityNode {
            magnitude: 75.0,
            uncertainty: Some(0.5),
            uncertainty_lower: None,
            is_sigma: false,
            dof: None,
            unit: Some("kg".to_string()),
        });
        let result = transpiler.generate_expr(&q).unwrap();
        assert_eq!(result, "Quantity.withUncertainty(75.0, 0.5, \"kg\")");
    }

    #[test]
    fn transpiles_bool_literals_java() {
        let tp = JavaEmitter::default();
        assert_eq!(tp.generate_expr(&Expr::Bool(true)).unwrap(), "true");
        assert_eq!(tp.generate_expr(&Expr::Bool(false)).unwrap(), "false");
    }

    #[test]
    fn transpiles_assert_call_to_phys_assert_call() {
        let transpiler = JavaTranspiler::default();
        let program = crate::parser::parse_phs("assert(1.0 km, 1000.0 m)").unwrap();
        let code = transpiler.generate_program(&program).unwrap();
        assert!(code.contains(".physAssert("), "expected physAssert call:\n{code}");
    }

    #[test]
    fn transpiles_exact_assert_call_to_phys_exact_assert_call() {
        let transpiler = JavaTranspiler::default();
        let program = crate::parser::parse_phs("exact_assert(5.0 m, 5.0 m)").unwrap();
        let code = transpiler.generate_program(&program).unwrap();
        assert!(code.contains(".physExactAssert("), "expected physExactAssert call:\n{code}");
    }

    #[test]
    fn rejects_assert_used_as_a_nested_expression_java() {
        let transpiler = JavaTranspiler::default();
        let program = crate::parser::parse_phs("x = assert(1.0 m, 1.0 m)").unwrap();
        assert!(transpiler.generate_program(&program).is_err());
    }

    #[test]
    fn test_transpile_for_expr_and_while_stmt_java() {
        let tp = JavaEmitter::default();
        let for_expr = Expr::ForExpr {
            var: "x".to_string(),
            iterable: Box::new(Expr::Identifier("items".to_string())),
            body: Box::new(Expr::Identifier("x".to_string())),
        };
        let code_for = tp.generate_expr(&for_expr).unwrap();
        assert_eq!(code_for, "(items).stream().map(x -> x).collect(java.util.stream.Collectors.toList())");

        let while_stmt = Statement::While {
            cond: Expr::Identifier("flag".to_string()),
            body: vec![Statement::Return(Expr::Identifier("x".to_string()))],
            body_lines: vec![],
        };
        let code_while = tp.generate_statement(&while_stmt, &mut HashSet::new(), &mut HashSet::new()).unwrap();
        assert_eq!(code_while, "while (flag) {\n  return x;\n}");
    }

    #[test]
    fn test_java_reassignment_in_while_loop() {
        let tp = JavaTranspiler::default();
        let program = crate::parser::parse_phs("i = 0\nwhile i < 5 {\n  i = i + 1\n}").unwrap();
        let code = tp.generate_program(&program).unwrap();
        assert!(code.contains("Quantity i = Quantity.of(0"));
        assert!(code.contains("i = i.add("));
        assert!(!code.contains("Quantity i = i.add"));
    }

    #[test]
    fn transpiles_logical_operators_java() {
        let tp = JavaEmitter::default();
        let and_expr = Expr::FunctionCall { name: "op_and".to_string(), args: vec![Expr::Bool(true), Expr::Bool(false)], kwargs: vec![] };
        assert_eq!(tp.generate_expr(&and_expr).unwrap(), "(true && false)");
    }

    #[test]
    fn named_bool_assignment_gets_an_explicit_boolean_type_java() {
        let tp = JavaTranspiler::default();
        let program = crate::parser::parse_phs("ok = 1.0 m > 0.0 m\nassert(ok, \"should hold\")").unwrap();
        let code = tp.generate_program(&program).unwrap();
        assert!(code.contains("boolean ok = "), "expected an explicit boolean declaration:\n{code}");
        assert!(code.contains("throw new AssertionError(\"should hold\")"), "{code}");
    }

    #[test]
    fn reassigning_a_known_bool_variable_to_a_quantity_is_a_codegen_error_java() {
        let tp = JavaTranspiler::default();
        let program = crate::parser::parse_phs("ok = 1.0 m > 0.0 m\nok = 5.0 m\n").unwrap();
        assert!(tp.generate_program(&program).is_err());
    }

    #[test]
    fn rejects_one_argument_assert_nested_in_an_expression_java() {
        let tp = JavaTranspiler::default();
        let program = crate::parser::parse_phs("x = assert(1.0 m > 0.0 m)").unwrap();
        assert!(tp.generate_program(&program).is_err());
    }

    #[test]
    fn transpiles_a_bool_assert_inside_a_function_body_java() {
        let tp = JavaTranspiler::default();
        let program = crate::parser::parse_phs(
            "fn f(x) =\n  ok = x > 0.0 m\n  assert(ok, \"x must be positive\")\n  x * 2.0",
        )
        .unwrap();
        let code = tp.generate_program(&program).unwrap();
        assert!(code.contains("throw new AssertionError(\"x must be positive\")"), "{code}");
        assert!(!code.contains(";;"), "a non-tail assert/assignment inside a function body must not double-terminate:\n{code}");
    }

    #[test]
    fn transpiles_a_bool_assert_inside_a_while_loop_java() {
        let tp = JavaTranspiler::default();
        let program = crate::parser::parse_phs(
            "i = 0.0\nwhile i < 5.0 {\n  assert(i >= 0.0, \"i went negative\")\n  i = i + 1.0\n}",
        )
        .unwrap();
        let code = tp.generate_program(&program).unwrap();
        assert!(code.contains("throw new AssertionError(\"i went negative\")"), "{code}");
    }

    #[test]
    fn known_bool_vars_does_not_leak_across_functions_java() {
        let tp = JavaTranspiler::default();
        let program = crate::parser::parse_phs("fn f(x) =\n  ok = x > 0.0 m\n  ok\nfn g(ok) =\n  ok").unwrap();
        let code = tp.generate_program(&program).unwrap();
        // f's `ok` is boolean-typed (a comparison); g's `ok` is a Quantity parameter, never
        // classified boolean by a parameter alone -- both must transpile without one
        // function's classification bleeding into the other's return-type handling.
        assert!(code.contains("boolean ok"), "f's ok should be boolean-typed:\n{code}");
        assert!(code.contains("public static Quantity g(Quantity ok)"), "g's ok should stay an ordinary Quantity parameter:\n{code}");
    }
}
