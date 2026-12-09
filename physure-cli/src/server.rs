//! Standalone Model Server (`phs serve`) exposing `.phs` formulas via REST/JSON API.
//!
//! Provides Tier 3 execution: containerized/microservice engine hosting formulas with
//! signature catalog discovery, dynamic function invocation with parameter coercion and
//! dimensional validation, multi-step pipelines (steps run in the order given, each may use earlier results), and optional token authentication.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;

use physure_core::error::{PhysureError, PhysureResult};
use physure_script::pipeline::{PipelineArg, PipelineStep};
use physure_script::{PhsModule, PhsValue};
use serde::{Deserialize, Serialize};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

/// Configuration options for [`ModelServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelServerConfig {
    pub host: String,
    pub port: u16,
    pub auth_token: Option<String>,
}

/// Maximum request body size accepted by the server (10 MB).
pub const MAX_REQUEST_BODY_BYTES: u64 = 10 * 1024 * 1024;

/// Fixed size of the request-handling worker pool started by [`ModelServer::run`]. A
/// generous-but-bounded default for a local/small-deployment model server; bounding it at
/// all (rather than the previous unbounded one-thread-per-connection) is the point -- see
/// `run`'s doc comment for the pentest finding (I1) this closes.
const SERVER_WORKER_THREADS: usize = 32;

impl Default for ModelServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8080,
            auth_token: None,
        }
    }
}

/// A serialized parameter descriptor returned by `/api/v1/catalog`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogParam {
    pub name: String,
    pub expected_unit: Option<String>,
}

/// A serialized function signature returned by `/api/v1/catalog`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogFunction {
    pub name: String,
    pub docstring: Option<String>,
    pub params: Vec<CatalogParam>,
}

/// A serialized module descriptor returned by `/api/v1/catalog`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogModule {
    pub name: String,
    pub functions: HashMap<String, CatalogFunction>,
}

/// Catalog response payload returned by `GET /api/v1/catalog`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogResponse {
    pub status: String,
    pub modules: HashMap<String, CatalogModule>,
}

/// A step in a pipeline JSON payload for `POST /api/v1/pipeline`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PipelineStepJson {
    pub module: String,
    pub function: String,
    pub inputs: HashMap<String, serde_json::Value>,
    pub output: String,
}

/// Request payload for `POST /api/v1/pipeline`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PipelineRequestJson {
    pub steps: Vec<PipelineStepJson>,
}

/// Model server hosting loaded `.phs` modules.
pub struct ModelServer {
    pub modules: HashMap<String, PhsModule>,
    pub config: ModelServerConfig,
    /// Where the Monte Carlo stream of the seed setting stands after the modules were loaded: every request is an
    /// evaluation unit that starts here (see [`ModelServer::in_request`]).
    requests_stream: physure_core::uncertainty::EvaluationStream,
}

impl ModelServer {
    /// Constructs a new [`ModelServer`] by parsing and evaluating the provided module sources.
    ///
    /// Only `modules` (the parsed result) is retained -- `sources` is consumed here and not
    /// kept as a struct field. It used to be kept around so `/api/v1/pipeline` could
    /// re-parse from it on every request; that re-parse was removed (a pentest-flagged
    /// waste, see `execute_pipeline_steps`'s doc comment) in favor of executing directly
    /// against the already-parsed `modules`, so nothing reads the raw source text again
    /// after construction.
    ///
    /// The modules are evaluated in name order inside one evaluation unit of the Monte Carlo seed setting
    /// (`[Settings] monte_carlo_seed`, read here): the measurements of two modules get independent samples (each module
    /// starting the stream of the seed again would give them identical ones, and a pipeline combining them would see
    /// a perfect correlation), and the same modules give the same samples on every start.
    pub fn new(sources: HashMap<String, String>, config: ModelServerConfig) -> PhysureResult<Self> {
        // the working directory's `physure.conf` is read on first use: read it before its seed is looked at
        let _ = physure_core::units::conf::try_with_conf_registry(|_| ());
        let mut stream = physure_core::uncertainty::EvaluationStream::from_setting();
        let mut names: Vec<&String> = sources.keys().collect();
        names.sort();
        let modules = stream.run(|| {
            names
                .into_iter()
                .map(|name| PhsModule::from_source(name, &sources[name]).map(|module| (name.clone(), module)))
                .collect::<PhysureResult<HashMap<String, PhsModule>>>()
        })?;
        Ok(Self { modules, config, requests_stream: stream })
    }

    /// Runs `f` as the evaluation unit of one request: the Monte Carlo stream of the seed setting, from where the
    /// loading of the modules left it. Every request starts at the same place, so a request is deterministic (the
    /// same request gives the same samples: repeated requests are **not** independent replicates) and its draws are
    /// never those of a module's measurements.
    fn in_request<R>(&self, f: impl FnOnce() -> R) -> R {
        let mut unit = self.requests_stream;
        unit.run(f)
    }

    /// Loads `.phs` modules from a directory, manifest file, or single `.phs` file.
    pub fn from_path(path: impl AsRef<Path>, config: ModelServerConfig) -> PhysureResult<Self> {
        let p = path.as_ref();

        let sources = if p.is_file() {
            sources_from_file(p)?
        } else if p.is_dir() {
            let manifest_candidate = p.join("phs.toml");
            if manifest_candidate.is_file() {
                return Self::from_path(&manifest_candidate, config);
            }
            sources_from_dir(p)?
        } else {
            return Err(PhysureError::Generic(format!(
                "Path '{}' does not exist",
                p.display()
            )));
        };

        if sources.is_empty() {
            return Err(PhysureError::Generic(format!(
                "No .phs modules found in '{}'",
                p.display()
            )));
        }

        Self::new(sources, config)
    }

    /// Generates the catalog description for all loaded modules.
    pub fn build_catalog(&self) -> CatalogResponse {
        let mut cat_modules = HashMap::new();
        for (mod_name, module) in &self.modules {
            let mut fn_map = HashMap::new();
            for (fn_name, sig) in &module.functions {
                let params = sig
                    .params
                    .iter()
                    .map(|p| CatalogParam {
                        name: p.name.clone(),
                        expected_unit: p.expected_unit.clone(),
                    })
                    .collect();
                fn_map.insert(
                    fn_name.clone(),
                    CatalogFunction {
                        name: sig.name.clone(),
                        docstring: sig.docstring.clone(),
                        params,
                    },
                );
            }
            cat_modules.insert(
                mod_name.clone(),
                CatalogModule {
                    name: mod_name.clone(),
                    functions: fn_map,
                },
            );
        }
        CatalogResponse {
            status: "success".to_string(),
            modules: cat_modules,
        }
    }

    /// Executes `steps` against this server's already-parsed `self.modules`, threading each
    /// step's result forward by `output_alias`, exactly like
    /// [`physure_script::pipeline::PhsPipeline::execute`] does.
    ///
    /// This is a deliberate, minimal reimplementation of that function's loop body against
    /// borrowed (`&PhsModule`) rather than owned modules -- not a divergent second
    /// implementation of pipeline semantics. It exists only because
    /// `PhsPipeline::add_module` takes ownership of a `PhsModule`, and `PhsModule`
    /// deliberately doesn't implement `Clone` (see its struct doc comment in
    /// `physure-script/src/module.rs`): going through `PhsPipeline` from a server request
    /// handler would force re-parsing every loaded module's source from scratch on every
    /// single pipeline request, even though `self.modules` already holds every module
    /// parsed once at server startup (confirmed wasteful -- a pentest finding, since the
    /// re-parse cost is O(module count) on every request regardless of pipeline size).
    /// Keeping this loop here avoids that waste without adding a public "run a pipeline
    /// against borrowed modules" API to `physure-script` that nothing else currently needs.
    ///
    /// The pipeline-size ceiling (`physure_core::max_pipeline_steps`) is intentionally NOT
    /// re-checked here: the `/api/v1/pipeline` handler rejects an oversized request right
    /// after parsing its JSON body, before calling this method at all, so by the time
    /// `steps` reaches here it has already been validated.
    fn execute_pipeline_steps(&self, steps: &[PipelineStep]) -> PhysureResult<HashMap<String, PhsValue>> {
        let mut scope: HashMap<String, PhsValue> = HashMap::new();

        for step in steps {
            let module = self.modules.get(&step.module_name).ok_or_else(|| {
                PhysureError::Generic(format!(
                    "Module '{}' not found in pipeline (step '{}')",
                    step.module_name, step.output_alias
                ))
            })?;

            let sig = module.functions.get(&step.function_name).ok_or_else(|| {
                PhysureError::Generic(format!(
                    "Function '{}' not found in module '{}' (step '{}')",
                    step.function_name, step.module_name, step.output_alias
                ))
            })?;

            for input_key in step.inputs.keys() {
                if !sig.params.iter().any(|p| &p.name == input_key) {
                    return Err(PhysureError::Generic(format!(
                        "Unexpected input '{}' for {}.{}() in step '{}'",
                        input_key, step.module_name, step.function_name, step.output_alias
                    )));
                }
            }

            let mut call_args = Vec::with_capacity(sig.params.len());
            for param in &sig.params {
                let arg_spec = step.inputs.get(&param.name).ok_or_else(|| {
                    PhysureError::Generic(format!(
                        "Missing input '{}' for step '{}'",
                        param.name, step.output_alias
                    ))
                })?;

                let val = match arg_spec {
                    PipelineArg::Literal(v) => v.clone(),
                    PipelineArg::Reference(ref_name) => scope.get(ref_name).cloned().ok_or_else(|| {
                        PhysureError::Generic(format!(
                            "Unresolved reference '{}' in step '{}'",
                            ref_name, step.output_alias
                        ))
                    })?,
                };
                call_args.push(val);
            }

            let result = module.invoke(&step.function_name, &call_args)?;
            scope.insert(step.output_alias.clone(), result);
        }

        Ok(scope)
    }

    /// Authenticates incoming request against configured auth token.
    fn check_auth(&self, request: &Request) -> bool {
        if let Some(ref required_token) = self.config.auth_token {
            // Defense in depth: `run_serve` rejects `--token ""` at startup (a blank
            // token would otherwise be a full auth bypass, since an empty-valued header
            // like `X-API-Key:` would satisfy `"" == ""`), so this should be
            // unreachable in practice. But if an empty token ever gets through some
            // other construction path (e.g. `ModelServerConfig` built directly rather
            // than via the CLI), fail closed rather than silently accepting anything.
            if required_token.is_empty() {
                return false;
            }
            for header in request.headers() {
                let name = header.field.as_str().as_str();
                let val = header.value.as_str();
                if name.eq_ignore_ascii_case("authorization") {
                    let token_part = val
                        .trim_start_matches("Bearer ")
                        .trim_start_matches("bearer ")
                        .trim();
                    if constant_time_eq(token_part, required_token) {
                        return true;
                    }
                } else if name.eq_ignore_ascii_case("x-api-key") && constant_time_eq(val, required_token) {
                    return true;
                }
            }
            false
        } else {
            true
        }
    }

    /// Whether responses to the current request should carry CORS headers. Only true when
    /// an auth token is configured.
    ///
    /// With no token configured, `phs serve` documents and prints itself as "local
    /// development mode" -- but sending `Access-Control-Allow-Origin: *` unconditionally
    /// would mean any webpage a user's browser happens to visit could script a fetch to
    /// `http://127.0.0.1:<port>/api/v1/...` and both invoke arbitrary loaded functions and
    /// read the results (confirmed live in the pentest, finding I5). Omitting CORS headers
    /// in that mode leaves the browser's own same-origin policy as the default protection,
    /// which is the safe behavior for an unauthenticated local server. When a token *is*
    /// configured, an attacker without it can't do anything useful with a cross-origin
    /// request anyway, so enabling CORS there is fine.
    fn cors_enabled(&self) -> bool {
        self.config.auth_token.is_some()
    }

    /// Adds `Access-Control-Allow-Origin: *` to `response`, but only when [`cors_enabled`]
    /// is true. See [`ModelServer::cors_enabled`] for why this is conditional.
    ///
    /// [`cors_enabled`]: ModelServer::cors_enabled
    fn with_cors<R: std::io::Read>(&self, response: Response<R>) -> Response<R> {
        if self.cors_enabled() {
            response.with_header(Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap())
        } else {
            response
        }
    }

    /// Processes an incoming HTTP request and returns the serialized response.
    pub fn handle_request(&self, mut request: Request) -> PhysureResult<()> {
        let method = request.method().clone();
        let raw_url = request.url().to_string();
        let path = raw_url.split('?').next().unwrap_or("").trim_end_matches('/');

        // CORS preflight. Only answer with actual CORS grant headers when an auth token is
        // configured -- see `cors_enabled`'s doc comment. With no token, still answer 200
        // (so same-origin callers aren't broken) but without the headers that would let a
        // cross-origin browser request through.
        if method == Method::Options {
            self.respond_to_preflight(request);
            return Ok(());
        }

        // Authenticate
        if !self.check_auth(&request) {
            self.respond(request, error_reply(401, "Unauthorized: missing or invalid API token".to_string()));
            return Ok(());
        }

        let reply = self.in_request(|| self.route(&mut request, &method, path));
        self.respond(request, reply);
        Ok(())
    }

    fn respond_to_preflight(&self, request: Request) {
        let mut response = Response::empty(200);
        if self.cors_enabled() {
            response = response
                .with_header(Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap())
                .with_header(Header::from_bytes(&b"Access-Control-Allow-Methods"[..], &b"GET, POST, OPTIONS"[..]).unwrap())
                .with_header(Header::from_bytes(&b"Access-Control-Allow-Headers"[..], &b"Content-Type, Authorization, X-API-Key"[..]).unwrap());
        }
        let _ = request.respond(response);
    }

    /// Sends a JSON reply, with the content type and CORS header it asks for.
    fn respond(&self, request: Request, reply: Reply) {
        let mut response = Response::from_string(reply.body.to_string()).with_status_code(StatusCode(reply.status));
        if reply.content_type {
            response = response.with_header(Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap());
        }
        if reply.cors {
            response = self.with_cors(response);
        }
        let _ = request.respond(response);
    }

    fn route(&self, request: &mut Request, method: &Method, path: &str) -> Reply {
        match (method, path) {
            (Method::Get, "" | "/health" | "/api/v1/health") => self.health_reply(),
            (Method::Get, "/api/v1/catalog" | "/catalog") => {
                let catalog = self.build_catalog();
                let resp_json = serde_json::to_value(&catalog).unwrap_or(serde_json::json!({"status": "error"}));
                cors_reply(200, resp_json)
            }
            (Method::Post, "/api/v1/pipeline" | "/pipeline") => self.pipeline_reply(request),
            (Method::Post, p) if p.starts_with("/api/v1/") => self.function_reply(request, p),
            _ => error_reply(404, format!("Not Found: {} {}", method, path)),
        }
    }

    fn health_reply(&self) -> Reply {
        let mut loaded_names: Vec<&String> = self.modules.keys().collect();
        loaded_names.sort();
        cors_reply(
            200,
            serde_json::json!({
                "status": "ok",
                "version": env!("CARGO_PKG_VERSION"),
                "modules_loaded": self.modules.len(),
                "modules": loaded_names
            }),
        )
    }

    fn pipeline_reply(&self, request: &mut Request) -> Reply {
        let mut body = String::new();
        if let Err(e) = std::io::Read::take(request.as_reader(), MAX_REQUEST_BODY_BYTES).read_to_string(&mut body) {
            // the one error answer without a content type
            return Reply {
                status: 400,
                body: serde_json::json!({ "status": "error", "error": format!("Failed to read body: {}", e) }),
                content_type: false,
                cors: false,
            };
        }

        let pipeline_req: PipelineRequestJson = match serde_json::from_str(&body) {
            Ok(p) => p,
            Err(e) => return error_reply(400, format!("Invalid JSON pipeline request: {}", e)),
        };

        // Reject an oversized pipeline immediately, before doing any further work
        // (JSON-to-PipelineStep conversion, module lookups, execution). Defense in
        // depth on top of the interpreter-level `max_pipeline_steps` ceiling: cheap,
        // and avoids the below step-building work entirely for the oversized case.
        let max_steps = physure_core::max_pipeline_steps();
        if pipeline_req.steps.len() > max_steps {
            return error_reply(
                400,
                format!(
                    "pipeline has {} steps, exceeding the max_pipeline_steps ceiling of {}; raise `max_pipeline_steps` in physure.conf's [Settings] section if this is a legitimate workload",
                    pipeline_req.steps.len(), max_steps
                ),
            );
        }

        // Build the step list directly against `self.modules` (already parsed once
        // at server startup) instead of instantiating a `physure_script::pipeline::
        // PhsPipeline`, which would require re-parsing every loaded module's source
        // from scratch on every request -- see `execute_pipeline_steps`'s doc
        // comment for why.
        let steps = match build_pipeline_steps(pipeline_req.steps) {
            Ok(steps) => steps,
            Err(message) => return error_reply(400, message),
        };

        match self.execute_pipeline_steps(&steps) {
            Ok(outputs) => {
                let mut results_json = serde_json::Map::new();
                for (alias, val) in outputs {
                    results_json.insert(alias, phs_value_to_json(&val));
                }
                cors_reply(
                    200,
                    serde_json::json!({
                        "status": "success",
                        "results": serde_json::Value::Object(results_json)
                    }),
                )
            }
            Err(e) => cors_reply(400, serde_json::json!({ "status": "error", "error": e.to_string() })),
        }
    }

    /// `POST /api/v1/:module/:function`: calls the function with the JSON body's arguments.
    fn function_reply(&self, request: &mut Request, p: &str) -> Reply {
        let segments: Vec<&str> = p.trim_start_matches("/api/v1/").split('/').collect();
        if segments.len() != 2 {
            return error_reply(404, format!("Invalid function route '{}'. Expected /api/v1/:module/:function", p));
        }

        let module_name = percent_decode(segments[0]);
        let fn_name = percent_decode(segments[1]);

        let Some(module) = self.modules.get(&module_name) else {
            let mut available: Vec<&String> = self.modules.keys().collect();
            available.sort();
            return error_reply(404, format!("Module '{}' not found. Available modules: {:?}", module_name, available));
        };

        let Some(sig) = module.functions.get(&fn_name) else {
            let mut available: Vec<&String> = module.functions.keys().collect();
            available.sort();
            return error_reply(
                404,
                format!("Function '{}' not found in module '{}'. Available functions: {:?}", fn_name, module_name, available),
            );
        };

        let mut body = String::new();
        if let Err(e) = std::io::Read::take(request.as_reader(), MAX_REQUEST_BODY_BYTES).read_to_string(&mut body) {
            return error_reply(400, format!("Failed to read request body: {}", e));
        }

        let json_args: serde_json::Value = if body.trim().is_empty() {
            serde_json::Value::Object(serde_json::Map::new())
        } else {
            match serde_json::from_str(&body) {
                Ok(v) => v,
                Err(e) => return error_reply(400, format!("Invalid JSON request body: {}", e)),
            }
        };

        let call_args = match call_arguments(&json_args, sig, &module_name, &fn_name) {
            Ok(args) => args,
            Err(e) => return error_reply(400, e.to_string()),
        };

        match module.invoke(&fn_name, &call_args) {
            Ok(result) => cors_reply(
                200,
                serde_json::json!({
                    "status": "success",
                    "result": phs_value_to_json(&result)
                }),
            ),
            Err(e) => cors_reply(400, serde_json::json!({ "status": "error", "error": e.to_string() })),
        }
    }

    /// Starts the request-handling worker pool on `server`, bounded to
    /// [`SERVER_WORKER_THREADS`] concurrent handler threads.
    ///
    /// Previously this spawned a fresh `std::thread::spawn` per accepted connection with no
    /// cap. Confirmed exploitable live (pentest finding I1): a client that sends a
    /// `Content-Length` header and then never finishes sending the body blocks its handler
    /// thread inside `request.as_reader().read_to_string(..)` indefinitely -- `tiny_http`
    /// 0.12's `Request` doesn't expose the underlying stream or any way to set a read
    /// timeout on it (checked its public API: `as_reader()` returns an opaque
    /// `&mut dyn Read`, and there is no `set_read_timeout`-equivalent anywhere in `Server`,
    /// `ServerConfig`, or `Request`), so that is a documented limitation rather than
    /// something this fix can close directly. On top of that, `std::thread::spawn` itself
    /// panics if the OS refuses to create a new thread, and that spawn sat directly in the
    /// accept loop, so exhausting the OS thread limit would have taken down the whole
    /// server process.
    ///
    /// A fixed-size pool bounds both problems: exactly [`SERVER_WORKER_THREADS`] threads
    /// are ever created, all up front inside this call rather than per-request. `Server`'s
    /// own `recv()` is documented safe to call from multiple threads concurrently (it pops
    /// from an internal `Mutex`-guarded queue), so each worker just loops on
    /// `server.recv()`. A pile of slow/malicious clients can now only ever starve this
    /// fixed pool -- new requests queue up in `tiny_http`'s own internal message queue
    /// instead of spawning unbounded OS threads -- and legitimate traffic keeps flowing on
    /// whichever workers aren't currently stuck.
    pub fn run(self, server: Server) -> PhysureResult<()> {
        let model = std::sync::Arc::new(self);
        std::thread::scope(|scope| {
            for _ in 0..SERVER_WORKER_THREADS {
                let model = std::sync::Arc::clone(&model);
                let server = &server;
                scope.spawn(move || model.serve_requests(server));
            }
        });
        Ok(())
    }

    /// One worker of the pool: takes requests off `server` until it fails.
    fn serve_requests(&self, server: &Server) {
        loop {
            match server.recv() {
                Ok(request) => {
                    if let Err(e) = self.handle_request(request) {
                        eprintln!("Error handling request: {}", e);
                    }
                }
                Err(e) => {
                    eprintln!("Server connection error, worker thread exiting: {}", e);
                    // Wake exactly one more sibling worker blocked in `recv()` so
                    // shutdown cascades through the whole pool (each exiting
                    // worker wakes the next) instead of leaving the other workers
                    // parked in `recv()` forever, which would otherwise make this
                    // `thread::scope` block never return.
                    server.unblock();
                    break;
                }
            }
        }
    }
}

/// An HTTP reply with a JSON body: its status, whether it carries the content type, and whether it carries
/// the CORS header (when CORS is enabled at all).
struct Reply {
    status: u16,
    body: serde_json::Value,
    content_type: bool,
    cors: bool,
}

/// A JSON error answer: the status and `{"status": "error", "error": message}`.
fn error_reply(status: u16, message: String) -> Reply {
    Reply {
        status,
        body: serde_json::json!({ "status": "error", "error": message }),
        content_type: true,
        cors: false,
    }
}

/// An answer to a call that was understood: carries the CORS header when the server grants it.
fn cors_reply(status: u16, body: serde_json::Value) -> Reply {
    Reply { status, body, content_type: true, cors: true }
}

/// The module sources of a single file: a `phs.toml` manifest's exports, or one `.phs` module.
fn sources_from_file(p: &Path) -> PhysureResult<HashMap<String, String>> {
    let mut sources = HashMap::new();
    let file_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if file_name == "phs.toml" {
        // Load from manifest exports
        let manifest = crate::package::Manifest::from_file(p)?;
        let base_dir = p.parent().unwrap_or_else(|| Path::new("."));
        // Syntax-only: this call only needs `report.modules`' paths/names to build the
        // `sources` map below. The actual execution of each module's top-level code
        // happens deliberately, right after, in `Self::new`'s own `PhsModule::from_source`
        // call per module -- that's the operator-trusted "instantiate for serving" step,
        // not a "check an unknown package" step, so it's unaffected by this `false`.
        let report = manifest.validate(base_dir, false)?;
        for mod_info in report.modules {
            let full_path = base_dir.join(&mod_info.relative_path);
            let source = fs::read_to_string(&full_path).map_err(|e| {
                PhysureError::Generic(format!(
                    "Error reading module '{}': {}",
                    full_path.display(),
                    e
                ))
            })?;
            sources.insert(mod_info.export_name, source);
        }
    } else if p.extension().and_then(|e| e.to_str()) == Some("phs") {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("main");
        let source = fs::read_to_string(p).map_err(|e| {
            PhysureError::Generic(format!("Error reading file '{}': {}", p.display(), e))
        })?;
        sources.insert(stem.to_string(), source);
    } else {
        return Err(PhysureError::Generic(format!(
            "Unrecognized file format '{}'. Expected .phs or phs.toml",
            p.display()
        )));
    }
    Ok(sources)
}

/// The module sources of every top-level `*.phs` file in a directory.
fn sources_from_dir(p: &Path) -> PhysureResult<HashMap<String, String>> {
    let mut sources = HashMap::new();
    let entries = fs::read_dir(p).map_err(|e| {
        PhysureError::Generic(format!(
            "Cannot read directory '{}': {}",
            p.display(),
            e
        ))
    })?;

    for entry in entries {
        let entry = entry.map_err(|e| {
            PhysureError::Generic(format!("Error reading directory entry: {}", e))
        })?;
        let file_path = entry.path();
        if file_path.is_file() && file_path.extension().and_then(|e| e.to_str()) == Some("phs") {
            if let Some(stem) = file_path.file_stem().and_then(|s| s.to_str()) {
                let source = fs::read_to_string(&file_path).map_err(|e| {
                    PhysureError::Generic(format!(
                        "Error reading '{}': {}",
                        file_path.display(),
                        e
                    ))
                })?;
                sources.insert(stem.to_string(), source);
            }
        }
    }
    Ok(sources)
}

/// The pipeline steps of a request: each input is a literal value or a `{"$ref": "alias"}` to an earlier step.
fn build_pipeline_steps(steps_json: Vec<PipelineStepJson>) -> Result<Vec<PipelineStep>, String> {
    let mut steps = Vec::with_capacity(steps_json.len());
    for step_json in steps_json {
        let mut inputs = HashMap::new();
        for (param_name, arg_val) in step_json.inputs {
            let reference = arg_val.as_object().and_then(|o| o.get("$ref")).and_then(|r| r.as_str());
            if let Some(ref_name) = reference {
                inputs.insert(param_name, PipelineArg::Reference(ref_name.to_string()));
                continue;
            }
            match json_value_to_phs_value(&arg_val) {
                Ok(val) => {
                    inputs.insert(param_name, PipelineArg::Literal(val));
                }
                Err(e) => {
                    return Err(format!("Invalid argument '{}' in step '{}': {}", param_name, step_json.output, e));
                }
            }
        }
        steps.push(PipelineStep {
            module_name: step_json.module,
            function_name: step_json.function,
            inputs,
            output_alias: step_json.output,
        });
    }
    Ok(steps)
}

/// The arguments of a function call from the JSON body: positional under `"args"`, or by parameter name.
///
/// Every failure here is this function's own `Err(...)` value -- never a `return` or `?` that would unwind
/// out of `handle_request` itself. An escape like that would skip the match on this result (which exists
/// specifically to turn a bad request into a clean 400 JSON response) and fall through to `tiny_http`'s
/// "request dropped without `.respond()`" fallback -- an opaque, bodyless HTTP 500 (pentest finding I4,
/// confirmed live with both a missing parameter and a wrong-JSON-type parameter).
fn call_arguments(
    json_args: &serde_json::Value,
    sig: &physure_script::module::FunctionSignature,
    module_name: &str,
    fn_name: &str,
) -> PhysureResult<Vec<PhsValue>> {
    if let Some(arr) = json_args.get("args").and_then(|a| a.as_array()) {
        // Positional args
        return arr.iter().map(json_value_to_phs_value).collect();
    }
    let Some(map) = json_args.as_object() else {
        return Err(PhysureError::Generic("Request body must be a JSON object of parameters or {\"args\": [...]}".into()));
    };
    // Keyword args mapped to parameter order.
    if let Some(unexpected) = map.keys().find(|k| !sig.params.iter().any(|p| &p.name == *k)) {
        return Err(PhysureError::Generic(format!(
            "Unexpected parameter '{}' for {}.{}()",
            unexpected, module_name, fn_name
        )));
    }
    sig.params
        .iter()
        .map(|param| match map.get(&param.name) {
            Some(val_json) => json_value_to_phs_value(val_json),
            None => Err(PhysureError::Generic(format!(
                "Missing required parameter '{}' for {}.{}()",
                param.name, module_name, fn_name
            ))),
        })
        .collect()
}

/// Coerces a [`serde_json::Value`] into a [`PhsValue`]./// Coerces a [`serde_json::Value`] into a [`PhsValue`].
pub fn json_value_to_phs_value(val: &serde_json::Value) -> PhysureResult<PhsValue> {
    match val {
        serde_json::Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                Ok(PhsValue::Number(f))
            } else {
                Err(PhysureError::Generic(format!("Invalid number: {}", n)))
            }
        }
        serde_json::Value::Bool(b) => Ok(PhsValue::Bool(*b)),
        serde_json::Value::String(s) => string_to_phs_value(s),
        _ => Err(PhysureError::Generic(format!(
            "Unsupported JSON value type for calculation: {:?}",
            val
        ))),
    }
}

/// A string argument as the value it spells: a quantity (`"9.81 m/s^2"`), a number, a Bool, or else the text.
fn string_to_phs_value(s: &str) -> PhysureResult<PhsValue> {
    let trimmed = s.trim();
    if let Some((magnitude, unit)) = trimmed.split_once(' ') {
        if let Ok(mag) = magnitude.parse::<f64>() {
            let unit_str = unit.trim();
            return physure_core::Quantity::new(mag, unit_str)
                .map(PhsValue::Quantity)
                .map_err(|e| PhysureError::Generic(format!("Invalid unit '{}' in quantity '{}': {}", unit_str, s, e)));
        }
    } else if let Ok(n) = trimmed.parse::<f64>() {
        return Ok(PhsValue::Number(n));
    } else if trimmed == "true" {
        return Ok(PhsValue::Bool(true));
    } else if trimmed == "false" {
        return Ok(PhsValue::Bool(false));
    }
    Ok(PhsValue::String(trimmed.to_string()))
}

/// Formats a [`PhsValue`] into a structured JSON response object.
pub fn phs_value_to_json(val: &PhsValue) -> serde_json::Value {
    match val {
        PhsValue::Quantity(q) => {
            serde_json::json!({
                "type": "quantity",
                "magnitude": q.value.mean(),
                "unit": q.unit.__repr__(),
                "uncertainty": q.value.std_dev(),
                "repr": format!("{}", q)
            })
        }
        PhsValue::Number(n) => serde_json::json!({
            "type": "number",
            "value": n
        }),
        PhsValue::Bool(b) => serde_json::json!({
            "type": "bool",
            "value": b
        }),
        PhsValue::String(s) => serde_json::json!({
            "type": "string",
            "value": s
        }),
        PhsValue::None => serde_json::json!({
            "type": "none"
        }),
        other => serde_json::json!({
            "type": "other",
            "repr": format!("{}", other)
        }),
    }
}

/// Compares two strings for equality without leaking (via observable timing) information
/// about *where* they first differ, to close a timing side-channel on the auth token
/// comparisons in `check_auth` (pentest finding I2, `token_part == required_token` /
/// `val == required_token` were plain, potentially short-circuiting `PartialEq`).
///
/// This is not the stronger guarantee of being independent of *length* -- a mismatched
/// length still returns immediately, which is observable, but there is no length-independent
/// padding scheme worth picking here (both sides of every real comparison are already the
/// same untrusted-request-controlled and configured-token strings every time, so a length
/// oracle reveals nothing an attacker doesn't already know how to probe for by other means).
/// For two candidates of equal length, every byte is visited and the differences are
/// accumulated with a bitwise OR and no early return, so the comparison takes the same
/// number of steps regardless of where (or whether) a mismatch occurs.
fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Decodes percent-encoded UTF-8 strings (e.g. `%20` -> ` `, `%C3%AD` -> `í`).
fn percent_decode(s: &str) -> String {
    let mut result = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(val) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..=i + 2]).unwrap_or(""), 16) {
                result.push(val);
                i += 3;
                continue;
            }
        }
        result.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&result).to_string()
}

/// Validates a `--token` value before it is allowed to become the server's configured auth
/// token. Returns `Err` with a user-facing message when `token` is `Some` but empty or
/// all-whitespace; `None` (no `--token` flag at all, i.e. local development mode) and any
/// non-blank token are both valid.
///
/// This exists to close a full auth bypass (pentest finding I3): starting the server with
/// `--token ""` printed the startup banner's "🔒 Authentication: Enabled" while actually
/// accepting any request carrying an empty-valued auth header (e.g. the real HTTP header
/// `X-API-Key:` with nothing after the colon), because `check_auth`'s comparison against an
/// empty `required_token` degenerates to `"" == ""`. Rejecting the empty token at startup,
/// before it ever becomes `self.config.auth_token`, means the server can never end up in
/// that silently-open "Enabled" state. It's a free function (not inlined into `run_serve`)
/// specifically so it can be unit-tested directly -- `run_serve` itself exits the process on
/// failure via `crate::exit`, which isn't practical to exercise in-process.
fn validate_auth_token(token: &Option<String>) -> Result<(), String> {
    if let Some(t) = token {
        if t.trim().is_empty() {
            return Err(
                "--token was given an empty (or all-whitespace) value. An empty token would \
                 silently disable authentication while still reporting it as enabled -- a full \
                 auth bypass, since a request with a blank auth header would then match it. \
                 Omit --token entirely for local development mode, or supply a non-empty token."
                    .to_string(),
            );
        }
    }
    Ok(())
}

/// What `phs serve` was given.
struct ServeArgs {
    target: Option<String>,
    port: u16,
    host: String,
    token: Option<String>,
}

/// Reads the value after the flag at `i` with `parse` and hands it to `set`. True when there was one, which the
/// caller then skips.
fn take_flag_value<T>(args: &[String], i: usize, parse: impl Fn(&str) -> Option<T>, set: impl FnOnce(T)) -> bool {
    match args.get(i + 1).and_then(|v| parse(v)) {
        Some(value) => {
            set(value);
            true
        }
        None => false,
    }
}

fn parse_serve_args(args: &[String]) -> ServeArgs {
    let mut parsed = ServeArgs { target: None, port: 8080, host: "127.0.0.1".to_string(), token: None };

    let mut skip_next = false;
    for (i, arg) in args.iter().enumerate().skip(1) {
        if skip_next {
            skip_next = false;
            continue;
        }
        match arg.as_str() {
            "serve" => {}
            "--port" | "-p" => skip_next = take_flag_value(args, i, |v| v.parse::<u16>().ok(), |p| parsed.port = p),
            "--host" => skip_next = take_flag_value(args, i, |v| Some(v.to_string()), |h| parsed.host = h),
            "--token" => skip_next = take_flag_value(args, i, |v| Some(v.to_string()), |t| parsed.token = Some(t)),
            _ => {
                if parsed.target.is_none() && !arg.starts_with('-') {
                    parsed.target = Some(arg.clone());
                }
            }
        }
    }
    parsed
}

fn print_server_banner(server: &ModelServer, bind_addr: &str, has_token: bool) {
    println!("✓ Loaded {} module(s):", server.modules.len());
    for (name, module) in &server.modules {
        let fn_names: Vec<&String> = module.functions.keys().collect();
        println!("  - module '{}' ({} function(s))", name, fn_names.len());
    }

    if has_token {
        println!("🔒 Authentication: Enabled (Bearer token or X-API-Key header required)");
    } else {
        println!("⚠️  Authentication: Disabled (local development mode)");
    }

    println!("\n🌐 Physure Model Server running at http://{}", bind_addr);
    println!("   - Health Check: GET  http://{}/health", bind_addr);
    println!("   - API Catalog:  GET  http://{}/api/v1/catalog", bind_addr);
    println!("   - Call Formula: POST http://{}/api/v1/:module/:function", bind_addr);
    println!("   - Run Pipeline: POST http://{}/api/v1/pipeline", bind_addr);
    println!("\nPress Ctrl+C to stop.\n");
}

/// CLI runner for `phs serve [dir_or_file_or_manifest] [--port <port>] [--host <host>] [--token <auth_token>]`.
pub fn run_serve(args: &[String]) {
    let ServeArgs { target, port, host, token } = parse_serve_args(args);

    if let Err(msg) = validate_auth_token(&token) {
        eprintln!("Configuration Error: {}", msg);
        crate::exit(1);
    }

    let input_path = target.unwrap_or_else(|| ".".to_string());
    let config = ModelServerConfig {
        host: host.clone(),
        port,
        auth_token: token.clone(),
    };

    println!("🚀 Initializing Physure Model Server from '{}'...", input_path);
    let server_inst = match ModelServer::from_path(&input_path, config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Initialization Error: {}", e);
            crate::exit(1);
        }
    };

    let bind_addr = format!("{}:{}", host, port);
    let http_server = match Server::http(&bind_addr) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to bind server to '{}': {}", bind_addr, e);
            crate::exit(1);
        }
    };

    print_server_banner(&server_inst, &bind_addr, token.is_some());

    if let Err(e) = server_inst.run(http_server) {
        eprintln!("Server error: {}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn create_test_server(token: Option<&str>) -> (Arc<ModelServer>, String) {
        let mut sources = HashMap::new();
        sources.insert(
            "geom".to_string(),
            "fn pipe_area(d: m) = 3.1415926535 * (d / 2)^2\n".to_string(),
        );
        sources.insert(
            "hydr".to_string(),
            "/// Hydraulic force\n/// @param P Pressure in kg/(m*s^2)\n/// @param A Area in m^2\nfn thrust_force(P: kg/(m*s^2), A: m^2) = P * A\n".to_string(),
        );

        let server = Server::http("127.0.0.1:0").unwrap();
        let addr = server.server_addr().to_ip().unwrap();
        let base_url = format!("http://{}", addr);

        let config = ModelServerConfig {
            host: addr.ip().to_string(),
            port: addr.port(),
            auth_token: token.map(|s| s.to_string()),
        };

        let model_server = Arc::new(ModelServer::new(sources, config).unwrap());
        let server_clone = Arc::clone(&model_server);

        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                let _ = server_clone.handle_request(req);
            }
        });

        (model_server, base_url)
    }

    /// The Monte Carlo samples a module function returns (Monte Carlo mode is scoped on the calling thread).
    fn samples_of(server: &ModelServer, module: &str, function: &str) -> Vec<f64> {
        match server.in_request(|| server.modules[module].invoke(function, &[]).unwrap()) {
            PhsValue::Quantity(q) => match &q.value {
                physure_core::uncertainty::UncertaintyValue::MonteCarlo(mc) => mc.samples.to_vec(),
                other => panic!("not Monte Carlo: {}", other.get_model_name()),
            },
            other => panic!("{other:?}"),
        }
    }

    /// The seed policy of `phs serve` (conf freeze Phase 4b): the modules load in one unit, so two modules'
    /// measurements are independent (each module starting the stream again gave them identical samples); a request
    /// starts where loading left off, so its draws are never a module's, and the same request gives the same samples
    /// (repeated requests are not independent replicates); another start of the same modules gives the same samples.
    #[test]
    fn the_modules_load_in_one_unit_and_every_request_starts_where_loading_left_off() {
        use physure_core::uncertainty::{mode::scoped, scoped_monte_carlo_seed, MonteCarloSeed, PropagationMode};
        let _mode = scoped(PropagationMode::MonteCarlo);
        let _seed = scoped_monte_carlo_seed(MonteCarloSeed::Fixed(0));
        let sources = || {
            HashMap::from([
                ("a".to_string(), "g = 10 +/- 1 m\nfn get_g() = g\nfn fresh() = 10 +/- 1 m\n".to_string()),
                ("b".to_string(), "h = 10 +/- 1 m\nfn get_h() = h\n".to_string()),
            ])
        };
        let server = ModelServer::new(sources(), ModelServerConfig::default()).unwrap();
        let (g, h) = (samples_of(&server, "a", "get_g"), samples_of(&server, "b", "get_h"));
        assert!(g != h, "two modules, two independent measurements");
        let fresh = samples_of(&server, "a", "fresh");
        assert_eq!(samples_of(&server, "a", "fresh"), fresh, "the same request, the same samples");
        assert!(fresh != g && fresh != h, "a request never redraws a module's samples");
        let again = ModelServer::new(sources(), ModelServerConfig::default()).unwrap();
        assert_eq!(samples_of(&again, "a", "get_g"), g, "the same modules, the same samples on every start");
        let _seven = scoped_monte_carlo_seed(MonteCarloSeed::Fixed(7));
        let seven = ModelServer::new(sources(), ModelServerConfig::default()).unwrap();
        assert_ne!(samples_of(&seven, "a", "get_g"), g, "the seed setting is read at start");
    }

    #[test]
    fn test_server_catalog_and_health() {
        let (_server, base_url) = create_test_server(None);

        // Health
        let health: serde_json::Value = ureq::get(&format!("{}/health", base_url))
            .call()
            .unwrap()
            .into_json()
            .unwrap();
        assert_eq!(health["status"], "ok");
        assert_eq!(health["modules_loaded"], 2);

        // Catalog
        let catalog: CatalogResponse = ureq::get(&format!("{}/api/v1/catalog", base_url))
            .call()
            .unwrap()
            .into_json()
            .unwrap();
        assert_eq!(catalog.status, "success");
        assert!(catalog.modules.contains_key("geom"));
        assert!(catalog.modules.contains_key("hydr"));

        let hydr = &catalog.modules["hydr"];
        assert!(hydr.functions.contains_key("thrust_force"));
        let f = &hydr.functions["thrust_force"];
        assert_eq!(f.params.len(), 2);
        assert_eq!(f.params[0].name, "P");
        assert_eq!(f.params[0].expected_unit.as_deref(), Some("kg/(m*s^2)"));
    }

    #[test]
    fn test_server_invoke_function_success_and_kwargs() {
        let (_server, base_url) = create_test_server(None);

        let resp: serde_json::Value = ureq::post(&format!("{}/api/v1/geom/pipe_area", base_url))
            .send_json(serde_json::json!({
                "d": "0.05 m"
            }))
            .unwrap()
            .into_json()
            .unwrap();

        assert_eq!(resp["status"], "success");
        let result = &resp["result"];
        assert_eq!(result["type"], "quantity");
        assert_eq!(result["unit"], "m^2");
        let mag = result["magnitude"].as_f64().unwrap();
        assert!((mag - 0.001963495).abs() < 1e-6);
    }

    #[test]
    fn test_server_invoke_wrong_dimensions_returns_400() {
        let (_server, base_url) = create_test_server(None);

        let resp = ureq::post(&format!("{}/api/v1/geom/pipe_area", base_url))
            .send_json(serde_json::json!({
                "d": "10 s" // seconds instead of meters
            }));

        assert!(resp.is_err());
        let err = resp.unwrap_err();
        if let ureq::Error::Status(code, response) = err {
            assert_eq!(code, 400);
            let body: serde_json::Value = response.into_json().unwrap();
            assert_eq!(body["status"], "error");
            assert!(body["error"].as_str().unwrap().contains("incompatible"));
        } else {
            panic!("Expected Status(400)");
        }
    }

    #[test]
    fn test_server_invoke_missing_function_returns_404() {
        let (_server, base_url) = create_test_server(None);

        let resp = ureq::post(&format!("{}/api/v1/geom/non_existent_fn", base_url))
            .send_json(serde_json::json!({}));

        assert!(resp.is_err());
        if let ureq::Error::Status(code, _) = resp.unwrap_err() {
            assert_eq!(code, 404);
        } else {
            panic!("Expected 404");
        }
    }

    #[test]
    fn test_server_pipeline_execution() {
        let (_server, base_url) = create_test_server(None);

        let pipeline_body = serde_json::json!({
            "steps": [
                {
                    "module": "geom",
                    "function": "pipe_area",
                    "inputs": {
                        "d": "0.05 m"
                    },
                    "output": "area"
                },
                {
                    "module": "hydr",
                    "function": "thrust_force",
                    "inputs": {
                        "P": "500000 kg/(m*s^2)",
                        "A": { "$ref": "area" }
                    },
                    "output": "force"
                }
            ]
        });

        let resp: serde_json::Value = ureq::post(&format!("{}/api/v1/pipeline", base_url))
            .send_json(pipeline_body)
            .unwrap()
            .into_json()
            .unwrap();

        assert_eq!(resp["status"], "success");
        let results = &resp["results"];
        assert!(results["area"].is_object());
        assert!(results["force"].is_object());

        let force_mag = results["force"]["magnitude"].as_f64().unwrap();
        assert!((force_mag - 981.7477).abs() < 0.1);
    }

    #[test]
    fn test_server_auth_token_enforcement() {
        let (_server, base_url) = create_test_server(Some("secret-key-123"));

        // 1. Without auth -> 401
        let resp_no_auth = ureq::get(&format!("{}/api/v1/catalog", base_url)).call();
        assert!(resp_no_auth.is_err());
        if let ureq::Error::Status(code, _) = resp_no_auth.unwrap_err() {
            assert_eq!(code, 401);
        } else {
            panic!("Expected 401");
        }

        // 2. With Bearer token -> 200
        let resp_bearer = ureq::get(&format!("{}/api/v1/catalog", base_url))
            .set("Authorization", "Bearer secret-key-123")
            .call();
        assert!(resp_bearer.is_ok());

        // 3. With X-API-Key -> 200
        let resp_api_key = ureq::get(&format!("{}/api/v1/catalog", base_url))
            .set("X-API-Key", "secret-key-123")
            .call();
        assert!(resp_api_key.is_ok());
    }

    #[test]
    fn test_server_percent_encoded_url_routes() {
        let (_server, base_url) = create_test_server(None);

        // POST /api/v1/geom/pipe_area with percent-encoded characters e.g. %70%69%70%65_area ("pipe_area")
        let resp: serde_json::Value = ureq::post(&format!("{}/api/v1/geom/%70%69%70%65_area", base_url))
            .send_json(serde_json::json!({
                "d": "0.05 m"
            }))
            .unwrap()
            .into_json()
            .unwrap();

        assert_eq!(resp["status"], "success");
        let result = &resp["result"];
        assert_eq!(result["type"], "quantity");
        assert_eq!(result["unit"], "m^2");
    }

    // --- Finding I3: empty --token is a full auth bypass -----------------------------------

    #[test]
    fn validate_auth_token_rejects_empty_string() {
        assert!(validate_auth_token(&Some(String::new())).is_err());
    }

    #[test]
    fn validate_auth_token_rejects_whitespace_only() {
        assert!(validate_auth_token(&Some("   ".to_string())).is_err());
    }

    #[test]
    fn validate_auth_token_accepts_none() {
        assert!(validate_auth_token(&None).is_ok());
    }

    #[test]
    fn validate_auth_token_accepts_nonblank_token() {
        assert!(validate_auth_token(&Some("secret-key-123".to_string())).is_ok());
    }

    #[test]
    fn check_auth_fails_closed_if_an_empty_token_somehow_gets_through() {
        // `validate_auth_token` is the mandatory startup guard, but `check_auth` itself must
        // also refuse to match against an empty configured token as defense in depth --
        // constructing `ModelServerConfig` directly (bypassing `run_serve`'s CLI parsing, as
        // some other caller of this library-shaped code always could) is exactly the "somehow
        // gets through" scenario. Without the defensive guard, an empty-valued X-API-Key
        // header would satisfy the old `"" == ""` comparison and authenticate successfully.
        let (_server, base_url) = create_test_server(Some(""));

        let resp = ureq::get(&format!("{}/api/v1/catalog", base_url))
            .set("X-API-Key", "")
            .call();
        assert!(resp.is_err(), "empty token must not authenticate an empty header");
        if let ureq::Error::Status(code, _) = resp.unwrap_err() {
            assert_eq!(code, 401);
        } else {
            panic!("Expected 401");
        }
    }

    // --- Finding I2: constant-time token comparison -----------------------------------------

    #[test]
    fn constant_time_eq_matches_equal_strings() {
        assert!(constant_time_eq("secret-key-123", "secret-key-123"));
    }

    #[test]
    fn constant_time_eq_rejects_same_length_mismatch() {
        assert!(!constant_time_eq("secret-key-123", "secret-key-124"));
    }

    #[test]
    fn constant_time_eq_rejects_different_length() {
        assert!(!constant_time_eq("short", "much-longer-string"));
    }

    #[test]
    fn constant_time_eq_matches_empty_strings() {
        assert!(constant_time_eq("", ""));
    }

    // --- Finding I4: kwargs branch must produce a clean 400, never an empty 500 ------------

    #[test]
    fn test_server_kwargs_missing_parameter_returns_400_not_500() {
        let (_server, base_url) = create_test_server(None);

        // pipe_area requires "d"; sending an empty object used to `return Err(..)` straight
        // out of `handle_request`, producing tiny_http's bodyless fallback 500 instead of a
        // clean 400 JSON error.
        let resp = ureq::post(&format!("{}/api/v1/geom/pipe_area", base_url)).send_json(serde_json::json!({}));

        assert!(resp.is_err());
        match resp.unwrap_err() {
            ureq::Error::Status(code, response) => {
                assert_eq!(code, 400, "expected a clean 400, not an opaque 500");
                let body: serde_json::Value = response.into_json().expect("response must have a JSON body");
                assert_eq!(body["status"], "error");
                assert!(body["error"].as_str().unwrap().contains("Missing required parameter"));
            }
            other => panic!("Expected Status(400), got {other:?}"),
        }
    }

    #[test]
    fn test_server_kwargs_wrong_json_type_returns_400_not_500() {
        let (_server, base_url) = create_test_server(None);

        // `d: null` fails `json_value_to_phs_value` (falls into its catch-all `Err` arm).
        // The `?` on that call used to propagate straight out of `handle_request` via
        // `PhysureResult<()>`, again producing tiny_http's bodyless fallback 500.
        let resp = ureq::post(&format!("{}/api/v1/geom/pipe_area", base_url))
            .send_json(serde_json::json!({ "d": null }));

        assert!(resp.is_err());
        match resp.unwrap_err() {
            ureq::Error::Status(code, response) => {
                assert_eq!(code, 400, "expected a clean 400, not an opaque 500");
                let body: serde_json::Value = response.into_json().expect("response must have a JSON body");
                assert_eq!(body["status"], "error");
            }
            other => panic!("Expected Status(400), got {other:?}"),
        }
    }

    // --- Finding M1: kwargs branch should reject unexpected parameter names ----------------

    #[test]
    fn test_server_kwargs_unexpected_parameter_returns_400() {
        let (_server, base_url) = create_test_server(None);

        let resp = ureq::post(&format!("{}/api/v1/geom/pipe_area", base_url)).send_json(serde_json::json!({
            "d": "0.05 m",
            "not_a_real_param": 1
        }));

        assert!(resp.is_err());
        match resp.unwrap_err() {
            ureq::Error::Status(code, response) => {
                assert_eq!(code, 400);
                let body: serde_json::Value = response.into_json().unwrap();
                assert!(body["error"].as_str().unwrap().contains("Unexpected parameter"));
            }
            other => panic!("Expected Status(400), got {other:?}"),
        }
    }

    // --- Finding I5: CORS only when a token is configured -----------------------------------

    #[test]
    fn test_server_cors_header_present_when_token_configured() {
        let (_server, base_url) = create_test_server(Some("secret-key-123"));

        let resp = ureq::get(&format!("{}/api/v1/catalog", base_url))
            .set("X-API-Key", "secret-key-123")
            .call()
            .unwrap();
        assert_eq!(resp.header("Access-Control-Allow-Origin"), Some("*"));

        let preflight = ureq::request("OPTIONS", &format!("{}/api/v1/catalog", base_url))
            .call()
            .unwrap();
        assert_eq!(preflight.status(), 200);
        assert_eq!(preflight.header("Access-Control-Allow-Origin"), Some("*"));
        assert!(preflight.header("Access-Control-Allow-Methods").is_some());
        assert!(preflight.header("Access-Control-Allow-Headers").is_some());
    }

    #[test]
    fn test_server_cors_header_absent_when_no_token_configured() {
        let (_server, base_url) = create_test_server(None);

        let resp = ureq::get(&format!("{}/api/v1/catalog", base_url)).call().unwrap();
        assert_eq!(
            resp.header("Access-Control-Allow-Origin"),
            None,
            "an unauthenticated local server must not grant cross-origin access"
        );

        // /health goes through the same auth gate + CORS logic; check it too.
        let health = ureq::get(&format!("{}/health", base_url)).call().unwrap();
        assert_eq!(health.header("Access-Control-Allow-Origin"), None);

        let preflight = ureq::request("OPTIONS", &format!("{}/api/v1/catalog", base_url))
            .call()
            .unwrap();
        assert_eq!(preflight.status(), 200, "preflight must still answer 200");
        assert_eq!(preflight.header("Access-Control-Allow-Origin"), None);
        assert_eq!(preflight.header("Access-Control-Allow-Methods"), None);
        assert_eq!(preflight.header("Access-Control-Allow-Headers"), None);
    }

    #[test]
    fn test_server_cors_header_absent_on_error_responses_without_token() {
        let (_server, base_url) = create_test_server(None);

        let resp = ureq::post(&format!("{}/api/v1/geom/pipe_area", base_url)).send_json(serde_json::json!({}));
        match resp.unwrap_err() {
            ureq::Error::Status(code, response) => {
                assert_eq!(code, 400);
                assert_eq!(response.header("Access-Control-Allow-Origin"), None);
            }
            other => panic!("Expected Status(400), got {other:?}"),
        }
    }

    // --- Finding I1/I6: pipeline step-count rejected before doing any work -----------------

    #[test]
    fn test_server_pipeline_exceeding_max_steps_returns_400_before_executing() {
        let (_server, base_url) = create_test_server(None);

        // Default `max_pipeline_steps` ceiling is 1,000 (see
        // `physure_core::settings::max_pipeline_steps`'s doc comment); this repo's own
        // embedded `physure.conf` agrees, and this test doesn't touch the process-wide
        // setting (it runs in a separate thread from the request handler, so a
        // `scoped_max_pipeline_steps` thread-local override wouldn't even reach it). Naming
        // a nonexistent module in every step proves the ceiling check runs before any
        // per-step module lookup: a "Module ... not found" error would mean the check didn't
        // run first.
        let steps: Vec<PipelineStepJson> = (0..1001)
            .map(|i| PipelineStepJson {
                module: "does_not_exist".to_string(),
                function: "f".to_string(),
                inputs: HashMap::new(),
                output: format!("out_{i}"),
            })
            .collect();
        let pipeline_req = PipelineRequestJson { steps };

        let resp = ureq::post(&format!("{}/api/v1/pipeline", base_url)).send_json(serde_json::to_value(&pipeline_req).unwrap());

        assert!(resp.is_err());
        match resp.unwrap_err() {
            ureq::Error::Status(code, response) => {
                assert_eq!(code, 400);
                let body: serde_json::Value = response.into_json().unwrap();
                let msg = body["error"].as_str().unwrap();
                assert!(msg.contains("max_pipeline_steps"), "unexpected message: {msg}");
                assert!(msg.contains("1001") && msg.contains("1000"), "unexpected message: {msg}");
                assert!(
                    !msg.contains("not found"),
                    "ceiling check must reject before any module lookup: {msg}"
                );
            }
            other => panic!("Expected Status(400), got {other:?}"),
        }
    }

    #[test]
    fn test_server_pipeline_still_executes_via_borrowed_modules() {
        // Regression check for the finding-5 rewrite (server now executes pipeline steps
        // directly against `&self.modules` instead of re-parsing every module's source into
        // a fresh `PhsPipeline` on every request): correctness must be unchanged.
        let (_server, base_url) = create_test_server(None);

        let pipeline_body = serde_json::json!({
            "steps": [
                { "module": "geom", "function": "pipe_area", "inputs": { "d": "0.05 m" }, "output": "area" },
                {
                    "module": "hydr",
                    "function": "thrust_force",
                    "inputs": { "P": "500000 kg/(m*s^2)", "A": { "$ref": "area" } },
                    "output": "force"
                }
            ]
        });

        let resp: serde_json::Value = ureq::post(&format!("{}/api/v1/pipeline", base_url))
            .send_json(pipeline_body)
            .unwrap()
            .into_json()
            .unwrap();

        assert_eq!(resp["status"], "success");
        let force_mag = resp["results"]["force"]["magnitude"].as_f64().unwrap();
        assert!((force_mag - 981.7477).abs() < 0.1);
    }

    // --- Finding I1: bounded worker pool, exercised through the real `ModelServer::run` -----

    #[test]
    fn test_server_run_bounded_pool_serves_many_concurrent_requests() {
        // Unlike `create_test_server` (which hand-rolls a single-threaded request loop just
        // for test convenience), this drives the real `ModelServer::run` -- the code path
        // that now uses a fixed-size worker pool instead of one `thread::spawn` per
        // connection. This doesn't reproduce the pentest's slow-body-never-finishes scenario
        // (deliberately: that needs a real stalled TCP stream and a timeout, which is hard to
        // make fast/deterministic here -- see the report for what was verified manually
        // instead). What it does prove: the refactored `run()` doesn't panic and still
        // correctly serves a burst of concurrent requests larger than a single connection.
        let mut sources = HashMap::new();
        sources.insert(
            "geom".to_string(),
            "fn pipe_area(d: m) = 3.1415926535 * (d / 2)^2\n".to_string(),
        );
        let config = ModelServerConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            auth_token: None,
        };
        let model_server = ModelServer::new(sources, config).unwrap();
        let http_server = Server::http("127.0.0.1:0").unwrap();
        let addr = http_server.server_addr().to_ip().unwrap();
        let base_url = format!("http://{}", addr);

        std::thread::spawn(move || {
            let _ = model_server.run(http_server);
        });

        let handles: Vec<_> = (0..64)
            .map(|_| {
                let url = base_url.clone();
                std::thread::spawn(move || -> serde_json::Value {
                    ureq::post(&format!("{}/api/v1/geom/pipe_area", url))
                        .send_json(serde_json::json!({ "d": "0.05 m" }))
                        .expect("request must succeed")
                        .into_json()
                        .expect("response must be valid JSON")
                })
            })
            .collect();

        let mut ok_count = 0;
        for h in handles {
            let body = h.join().expect("request thread must not panic");
            assert_eq!(body["status"], "success");
            ok_count += 1;
        }
        assert_eq!(ok_count, 64);
    }

    fn scratch_dir(label: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("phs_server_unit_{label}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_server_loads_the_modules_of_a_directory_a_file_and_a_manifest() {
        let dir = scratch_dir("load");
        fs::write(dir.join("one.phs"), "fn one() = 1 m\n").unwrap();
        fs::write(dir.join("two.phs"), "fn two() = 2 m\n").unwrap();
        fs::write(dir.join("notes.txt"), "not a module").unwrap();

        let from_dir = ModelServer::from_path(&dir, ModelServerConfig::default()).unwrap();
        let mut names: Vec<&String> = from_dir.modules.keys().collect();
        names.sort();
        assert_eq!(names, ["one", "two"]);

        let from_file = ModelServer::from_path(dir.join("one.phs"), ModelServerConfig::default()).unwrap();
        assert_eq!(from_file.modules.len(), 1);

        fs::write(dir.join("phs.toml"), "[package]\nname = \"pkg\"\nversion = \"1.0.0\"\n\n[exports]\nfirst = \"one.phs\"\n").unwrap();
        let from_manifest = ModelServer::from_path(&dir, ModelServerConfig::default()).unwrap();
        assert!(from_manifest.modules.contains_key("first") && from_manifest.modules.len() == 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_server_says_why_it_could_not_load_what_it_was_given() {
        let dir = scratch_dir("load_errors");
        let empty = ModelServer::from_path(&dir, ModelServerConfig::default()).err().unwrap().to_string();
        assert!(empty.contains("No .phs modules"), "{empty}");
        let absent = ModelServer::from_path(dir.join("nowhere"), ModelServerConfig::default()).err().unwrap().to_string();
        assert!(absent.contains("does not exist"), "{absent}");
        fs::write(dir.join("data.json"), "{}").unwrap();
        let wrong_kind = ModelServer::from_path(dir.join("data.json"), ModelServerConfig::default()).err().unwrap().to_string();
        assert!(wrong_kind.contains("Unrecognized file format"), "{wrong_kind}");
        fs::write(dir.join("broken.phs"), "fn broken( = ").unwrap();
        assert!(ModelServer::from_path(dir.join("broken.phs"), ModelServerConfig::default()).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn serve_arguments_are_read_in_any_order_and_a_bad_port_is_left_out() {
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        let parsed = parse_serve_args(&args(&["phs", "serve", "models", "--port", "9100", "--host", "0.0.0.0", "--token", "t"]));
        assert_eq!(
            (parsed.target.as_deref(), parsed.port, parsed.host.as_str(), parsed.token.as_deref()),
            (Some("models"), 9100, "0.0.0.0", Some("t"))
        );
        let defaults = parse_serve_args(&args(&["phs", "serve"]));
        assert_eq!((defaults.target, defaults.port, defaults.host.as_str(), defaults.token), (None, 8080, "127.0.0.1", None));
        // a port that is not a number is not consumed with its value: the value is then the target
        let bad_port = parse_serve_args(&args(&["phs", "serve", "-p", "many", "--host"]));
        assert_eq!((bad_port.port, bad_port.target.as_deref()), (8080, Some("many")));
        // a flag is never the target
        assert_eq!(parse_serve_args(&args(&["phs", "serve", "--other"])).target, None);
    }

    #[test]
    fn the_banner_lists_the_modules_and_the_endpoints() {
        let (model, _) = create_test_server(None);
        print_server_banner(&model, "127.0.0.1:8080", false);
        print_server_banner(&model, "127.0.0.1:8080", true);
    }

    #[test]
    fn json_values_become_phs_values_by_what_they_spell() {
        let phs = |value: serde_json::Value| json_value_to_phs_value(&value);
        assert_eq!(phs(serde_json::json!(2.5)).unwrap(), PhsValue::Number(2.5));
        assert_eq!(phs(serde_json::json!(true)).unwrap(), PhsValue::Bool(true));
        assert_eq!(phs(serde_json::json!("7")).unwrap(), PhsValue::Number(7.0));
        assert_eq!(phs(serde_json::json!("false")).unwrap(), PhsValue::Bool(false));
        assert_eq!(phs(serde_json::json!("true")).unwrap(), PhsValue::Bool(true));
        assert_eq!(phs(serde_json::json!("just words")).unwrap(), PhsValue::String("just words".to_string()));
        assert!(matches!(phs(serde_json::json!("3 m")).unwrap(), PhsValue::Quantity(_)));
        // a number followed by something that is not a unit is an error, not a string
        assert!(phs(serde_json::json!("3 notaunit")).unwrap_err().to_string().contains("Invalid unit"));
        // words with a space that do not start with a number stay words
        assert_eq!(phs(serde_json::json!("two words")).unwrap(), PhsValue::String("two words".to_string()));
        assert!(phs(serde_json::json!([1, 2])).unwrap_err().to_string().contains("Unsupported JSON value"));
        assert!(phs(serde_json::json!(null)).is_err());
    }

    #[test]
    fn phs_values_are_described_for_the_wire() {
        let metre = physure_core::Quantity::new(2.0, "m").unwrap();
        assert_eq!(phs_value_to_json(&PhsValue::Quantity(metre))["type"], "quantity");
        assert_eq!(phs_value_to_json(&PhsValue::Number(1.5))["value"], 1.5);
        assert_eq!(phs_value_to_json(&PhsValue::Bool(true))["type"], "bool");
        assert_eq!(phs_value_to_json(&PhsValue::String("s".to_string()))["value"], "s");
        assert_eq!(phs_value_to_json(&PhsValue::None)["type"], "none");
        assert_eq!(phs_value_to_json(&PhsValue::Vector(vec![PhsValue::Number(1.0)]))["type"], "other");
    }

    #[test]
    fn a_percent_encoded_name_is_decoded_and_a_broken_escape_is_left_alone() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn a_preflight_request_is_answered_and_granted_only_with_a_token() {
        let (_, url) = create_test_server(Some("tok"));
        let granted = ureq::request("OPTIONS", &format!("{url}/api/v1/geom/pipe_area")).call().unwrap();
        assert_eq!(granted.status(), 200);
        assert_eq!(granted.header("Access-Control-Allow-Origin"), Some("*"));
        assert!(granted.header("Access-Control-Allow-Headers").unwrap().contains("X-API-Key"));
        let (_, open_url) = create_test_server(None);
        let plain = ureq::request("OPTIONS", &format!("{open_url}/health")).call().unwrap();
        assert_eq!(plain.status(), 200);
        assert_eq!(plain.header("Access-Control-Allow-Origin"), None);
    }

    #[test]
    fn a_request_that_cannot_be_served_gets_a_json_error() {
        let (_, url) = create_test_server(None);
        let status = |answer: Result<ureq::Response, ureq::Error>| match answer {
            Ok(response) => response.status(),
            Err(ureq::Error::Status(code, _)) => code,
            Err(other) => panic!("{other}"),
        };
        assert_eq!(status(ureq::get(&format!("{url}/nowhere")).call()), 404);
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/geom")).send_json(serde_json::json!({}))), 404);
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/nothing/pipe_area")).send_json(serde_json::json!({}))), 404);
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/geom/nothing")).send_json(serde_json::json!({}))), 404);
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/geom/pipe_area")).send_string("{")), 400);
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/geom/pipe_area")).send_json(serde_json::json!([1]))), 400);
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/pipeline")).send_string("nope")), 400);
        let bad_reference = serde_json::json!({"steps": [
            {"module": "geom", "function": "pipe_area", "inputs": {"d": {"$ref": "missing"}}, "output": "a"}]});
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/pipeline")).send_json(bad_reference)), 400);
        let bad_input = serde_json::json!({"steps": [
            {"module": "geom", "function": "pipe_area", "inputs": {"d": [1]}, "output": "a"}]});
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/pipeline")).send_json(bad_input)), 400);
        let unknown_module = serde_json::json!({"steps": [
            {"module": "nope", "function": "pipe_area", "inputs": {"d": "1 m"}, "output": "a"}]});
        assert_eq!(status(ureq::post(&format!("{url}/api/v1/pipeline")).send_json(unknown_module)), 400);
    }
}
