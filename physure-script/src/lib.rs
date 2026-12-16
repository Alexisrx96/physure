pub mod ast;
pub mod debug;
pub mod decorators;
pub mod inspect;
pub mod lexer;
pub mod module;
pub mod parser;
pub mod pipeline;
pub mod resolver;
pub mod interpreter;
pub mod codegen;
pub mod exporter;
pub mod value;
pub mod symbolic;
pub mod builtins;
pub mod check;
pub mod globals;
pub mod reserved;
pub mod limits;
pub mod plugin;
pub mod report;

pub use codegen::{transpile, transpile_legacy, Target};
pub use ast::{Expr, Program, Statement};
pub use check::{check_program, check_source, Diagnostic, Severity};
pub use debug::{DebugAction, DebugContext, DebugHook, StackFrame};
pub use lexer::{PhsLexer, PhsToken, TokenKind};
pub use limits::{run_sandboxed, Limits};
pub use parser::{parse_phs, parse_phs_with_lines};
pub use interpreter::{eval_phs, ExternalFn, PhsInterpreter};
pub use module::{extract_function_signatures, ComposedFunction, FunctionSignature, ParamInfo, PhsModule};
pub use pipeline::{PhsPipeline, PipelineArg, PipelineStep};
pub use value::{PhsValue, PlotData};
pub use plugin::{
    PluginEntryPoint, PluginFn, PluginFnEntry, PluginRegistry, PluginState, PluginValue,
    PluginValueTag, PHS_PLUGIN_ABI_VERSION,
};
