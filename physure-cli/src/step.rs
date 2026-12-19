use physure_script::value::PhsValue;

#[derive(Debug, Clone)]
pub struct ExecutionStep {
    pub statement_index: usize,
    pub line: Option<usize>,
    pub label: String,
    pub expr_code: String,
    pub latex_expr: String,
    pub value: PhsValue,
    pub is_display_text: bool,
    /// From `@precision(N)` on this statement, if it was a variable assignment carrying one.
    /// `None` means "use the default GUM rounding" everywhere this is consulted.
    pub precision_override: Option<u32>,
}

impl ExecutionStep {
    pub fn display_value(&self) -> String {
        match &self.value {
            PhsValue::Quantity(q) => q.to_string_with_precision(self.precision_override),
            value => value.to_string(),
        }
    }
}
