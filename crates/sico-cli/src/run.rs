//! `sico run` and `sico eval`: compile through the Script profile, execute
//! through `sico-runner` across the executable boundary, and cache compiled
//! Program Components under the frozen RFC-0029 cache identity.

#![forbid(unsafe_code)]

use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command as ProcessCommand, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use clap::{Arg, ArgAction, ArgMatches, Command};
use serde_json::json;
use sha2::{Digest, Sha256};
use sico_ir::{Operation, Terminator, Type, ValueId};
use sico_package::compose;
use sico_source::{SourceFile, SourceId};

use crate::cache::{CacheKeyParts, SourceCache, cache_key};
use crate::modules::Assembled;
use crate::{
    EXIT_DIAGNOSTIC, EXIT_TOOL_ERROR, compile_assembled, compile_source_bytes, lower_error,
    read_input_bytes,
};

pub const EXIT_COMPILE_DIAGNOSTIC: i32 = 120;
pub const EXIT_CLI_FAILURE: i32 = 121;
pub const EXIT_RESOURCE_LIMIT: i32 = 125;
pub const EXIT_RUNNER_INCOMPATIBLE: i32 = 127;

const MAX_GUEST_STDIN: usize = 8 * 1024 * 1024;
/// How much guest output content a `--json` summary retains per stream. The
/// summary always reports the true byte count even when the content is capped.
const SUMMARY_CAPTURE_LIMIT: usize = 1024 * 1024;
const WATCH_DEBOUNCE: Duration = Duration::from_millis(100);
static WATCH_ID: AtomicU64 = AtomicU64::new(0);

pub fn run_command() -> Command {
    Command::new("run")
        .about("Compile and execute a Script source through sico-runner")
        .arg(
            Arg::new("input")
                .value_name("FILE|-")
                .help("Script source file, or - to read source from stdin (guest stdin is then empty)")
                .required(true)
                .allow_hyphen_values(true),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .help("Emit JSON tool diagnostics on stderr and the execution summary on stdout")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("profile")
                .long("profile")
                .value_name("PROFILE")
                .help("Run profile: script-v0 (default) or harness (frozen preset over script-v0)")
                .default_value("script-v0"),
        )
        .arg(
            Arg::new("fs-read-root")
                .long("fs-read-root")
                .value_name("PATH")
                .help("Grant a storage.read root for sico.fs.read/exists (repeatable)")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("fs-write-root")
                .long("fs-write-root")
                .value_name("PATH")
                .help("Grant a storage.write root for sico.fs.write (repeatable)")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("allow-net")
                .long("allow-net")
                .value_name("HOST:PORT")
                .help("Grant one exact outbound HTTP endpoint (repeatable)")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("args")
                .value_name("ARG")
                .help("Script arguments after --")
                .num_args(0..)
                .last(true)
                .allow_hyphen_values(true),
        )
}

pub fn eval_command() -> Command {
    Command::new("eval")
        .about("Evaluate a compile-time constant Int expression as a Script")
        .arg(
            Arg::new("expression")
                .value_name("EXPR")
                .help("Compile-time constant Int expression")
                .required(true),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .help("Emit JSON tool diagnostics on stderr")
                .action(ArgAction::SetTrue),
        )
}

pub fn watch_command() -> Command {
    Command::new("watch")
        .about("Recompile and rerun a Script after coalesced source changes")
        .arg(
            Arg::new("input")
                .value_name("FILE")
                .help("Script source file; stdin sources are not supported in watch v0")
                .required(true),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .help("Emit JSON runner diagnostics on stderr")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("fs-read-root")
                .long("fs-read-root")
                .value_name("PATH")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("fs-write-root")
                .long("fs-write-root")
                .value_name("PATH")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("allow-net")
                .long("allow-net")
                .value_name("HOST:PORT")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("max-runs")
                .long("max-runs")
                .value_name("COUNT")
                .help("Stop after COUNT accepted generations (useful for automation)"),
        )
        .arg(
            Arg::new("poll-ms")
                .long("poll-ms")
                .value_name("MILLISECONDS")
                .help("Filesystem polling interval in 5..=1000")
                .default_value("25"),
        )
        .arg(
            Arg::new("args")
                .value_name("ARG")
                .num_args(0..)
                .last(true)
                .allow_hyphen_values(true),
        )
}

pub fn run_run(
    matches: &ArgMatches,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    let started = Instant::now();
    let json = matches.get_flag("json");
    let profile = matches.get_one::<String>("profile").unwrap();
    if profile != "script-v0" && profile != "harness" {
        return tool_failure(
            stderr,
            json,
            "cli",
            &format!("sico: unknown run profile {profile}"),
        );
    }
    let input = matches.get_one::<String>("input").unwrap();
    let arguments: Vec<String> = matches
        .get_many::<String>("args")
        .map_or_default(|values| values.cloned().collect());
    let (name, source) = match read_input_bytes(input, stdin) {
        Ok(source) => source,
        Err(message) => return tool_failure(stderr, json, "cli", &message),
    };
    // RFC-0039 (STEP-0143): assemble the module set before the cache key so
    // module files contribute to the identity; link failures surface here.
    let assembled = match crate::modules::assemble_from_bytes(&name, &source) {
        Ok(assembled) => assembled,
        Err(crate::modules::AssembleError::Frontend(failure)) => {
            let crate::modules::FrontendFailure { source, parsed } = *failure;
            return crate::emit_frontend_failure(&source, &parsed, json, stdout, stderr);
        }
        Err(crate::modules::AssembleError::Diagnostics(lines)) => {
            for line in &lines {
                let _ = writeln!(stderr, "{line}");
            }
            return EXIT_DIAGNOSTIC;
        }
        Err(crate::modules::AssembleError::Tool(message)) => {
            return tool_failure(stderr, json, "cli", &message);
        }
    };
    let module_blob = assembled.cache_blob();
    let identity = match CacheIdentity::new(&source, &module_blob) {
        Ok(identity) => identity,
        Err(message) => return tool_failure(stderr, json, "cli", &message),
    };
    let (component_path, cache_hit) =
        match identity.cached_component_assembled(&assembled, json, stdout, stderr) {
            Ok(found) => found,
            Err(exit) => return exit,
        };
    let package_args = match package_runner_args(&assembled, stderr) {
        Ok(args) => args,
        Err(exit) => return exit,
    };
    // RFC-0030 mixing rule: when the compiled component imports the streams
    // interface, the CLI never buffers stdin — the runner inherits it so
    // backpressure reaches the producer; the 8 MiB bound does not apply.
    let streams_component = component_imports_streams(&component_path);
    let guest_stdin = match read_guest_stdin(stdin, input, streams_component, json, stderr) {
        Ok(bytes) => bytes,
        Err(exit) => return exit,
    };
    let provider_flags = collect_provider_flags(matches);
    let grants = collect_grants(matches);
    let outcome = match execute_runner(
        &component_path,
        &provider_flags,
        &package_args,
        &arguments,
        &guest_stdin,
        streams_component,
        json,
        json,
        stdout,
        stderr,
    ) {
        Ok(outcome) => outcome,
        Err(exit) => return exit,
    };
    if json {
        emit_run_summary(
            stdout,
            profile,
            &outcome,
            cache_hit,
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            &grants,
        );
    }
    outcome.exit_code
}

/// Reads the bounded guest stdin buffer for a buffered Script run. A streams
/// component or a `-` stdin source never buffers: the runner inherits stdin.
fn read_guest_stdin(
    stdin: &mut dyn Read,
    input: &str,
    streams_component: bool,
    json: bool,
    stderr: &mut dyn Write,
) -> Result<Vec<u8>, i32> {
    if streams_component || input == "-" {
        return Ok(Vec::new());
    }
    let mut bytes = Vec::new();
    if let Err(error) = stdin
        .take((MAX_GUEST_STDIN + 1) as u64)
        .read_to_end(&mut bytes)
    {
        return Err(tool_failure(
            stderr,
            json,
            "cli",
            &format!("sico: cannot read stdin: {error}"),
        ));
    }
    if bytes.len() > MAX_GUEST_STDIN {
        return Err(tool_failure(
            stderr,
            json,
            "resource-limit.input",
            "sico: stdin exceeds the 8 MiB Script v0 bound",
        ));
    }
    Ok(bytes)
}

pub fn run_watch(matches: &ArgMatches, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let input = matches.get_one::<String>("input").unwrap();
    if input == "-" {
        return tool_failure(stderr, false, "cli", "sico: watch requires a source file");
    }
    let poll_ms = match matches
        .get_one::<String>("poll-ms")
        .and_then(|value| value.parse::<u64>().ok())
    {
        Some(ms) if (5..=1000).contains(&ms) => ms,
        _ => return tool_failure(stderr, false, "cli", "sico: --poll-ms expects 5..=1000"),
    };
    let max_runs = match matches.get_one::<String>("max-runs") {
        Some(value) => match value.parse::<u32>() {
            Ok(value) if value > 0 => Some(value),
            _ => {
                return tool_failure(
                    stderr,
                    false,
                    "cli",
                    "sico: --max-runs expects a positive integer",
                );
            }
        },
        None => None,
    };
    let source_path = PathBuf::from(input);
    let initial = match read_watch_source(&source_path) {
        Ok(bytes) => bytes,
        Err(message) => return tool_failure(stderr, false, "cli", &message),
    };
    let component = match compile_source_bytes(input, &initial, "script-v0", stdout, stderr) {
        Ok(component) => component,
        Err(exit) => return exit,
    };
    let artifact = match create_watch_artifact(&component) {
        Ok(path) => path,
        Err(error) => {
            return tool_failure(
                stderr,
                false,
                "cli",
                &format!("sico: cannot create watch artifact: {error}"),
            );
        }
    };
    let result = watch_source_loop(
        matches,
        &source_path,
        initial,
        &artifact,
        max_runs,
        Duration::from_millis(poll_ms),
        stdout,
        stderr,
    );
    let _ = fs::remove_file(artifact);
    result
}

#[allow(clippy::too_many_arguments)]
fn watch_source_loop(
    matches: &ArgMatches,
    source_path: &Path,
    mut accepted: Vec<u8>,
    artifact: &Path,
    max_runs: Option<u32>,
    poll: Duration,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    let Some(runner) = find_runner() else {
        return tool_failure(
            stderr,
            false,
            "incompatible",
            "sico: sico-runner executable not found",
        );
    };
    let mut command = ProcessCommand::new(runner);
    command
        .arg("--watch")
        .arg("--watch-poll-ms")
        .arg(poll.as_millis().to_string());
    if matches.get_flag("json") {
        command.arg("--json");
    }
    if let Some(runs) = max_runs {
        command.arg("--watch-runs").arg(runs.to_string());
    }
    command.args(collect_provider_flags(matches)).arg(artifact);
    if let Some(arguments) = matches.get_many::<String>("args") {
        command.arg("--").args(arguments);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return tool_failure(
                stderr,
                false,
                "incompatible",
                &format!("sico: cannot launch watch runner: {error}"),
            );
        }
    };
    let mut pending: Option<(Vec<u8>, Instant)> = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code().unwrap_or(EXIT_RUNNER_INCOMPATIBLE),
            Ok(None) => {}
            Err(error) => {
                return tool_failure(
                    stderr,
                    false,
                    "cli",
                    &format!("sico: watch runner wait failed: {error}"),
                );
            }
        }
        std::thread::sleep(poll);
        let Ok(candidate) = read_watch_source(source_path) else {
            continue;
        };
        if candidate == accepted {
            pending = None;
            continue;
        }
        match &mut pending {
            Some((bytes, since)) if *bytes == candidate => {
                if since.elapsed() < WATCH_DEBOUNCE {
                    continue;
                }
            }
            _ => {
                pending = Some((candidate, Instant::now()));
                continue;
            }
        }
        let (candidate, _) = pending.take().expect("stable watch source");
        accepted.clone_from(&candidate);
        let Ok(component) = compile_source_bytes(
            &source_path.display().to_string(),
            &candidate,
            "script-v0",
            stdout,
            stderr,
        ) else {
            continue;
        };
        if let Err(error) = replace_watch_artifact(artifact, &component) {
            let _ = child.kill();
            return tool_failure(
                stderr,
                false,
                "cli",
                &format!("sico: cannot replace watch artifact: {error}"),
            );
        }
    }
}

fn collect_provider_flags(matches: &ArgMatches) -> Vec<String> {
    let mut flags = Vec::new();
    for name in ["fs-read-root", "fs-write-root", "allow-net"] {
        if let Some(values) = matches.get_many::<String>(name) {
            for value in values {
                flags.push(format!("--{name}"));
                flags.push(value.clone());
            }
        }
    }
    flags
}

/// The explicit grant set the run forwarded to the runner, reported by kind and
/// value. Grant values are the caller's own explicit choices; no ambient
/// authority, script argument, or environment value is reported.
fn collect_grants(matches: &ArgMatches) -> Vec<(String, String)> {
    let mut grants = Vec::new();
    for name in ["fs-read-root", "fs-write-root", "allow-net"] {
        if let Some(values) = matches.get_many::<String>(name) {
            for value in values {
                grants.push((name.to_owned(), value.clone()));
            }
        }
    }
    grants
}

/// `sico.run.summary.v0` (M27 H3, STEP-0747): the machine-readable execution
/// summary for AI agents. It reports the guest exit code, the wall time, the
/// RFC-0029 cache verdict, the guest output byte counts, the guest output
/// content (capped, see [`SUMMARY_CAPTURE_LIMIT`]) and the explicit grant
/// list. It never carries script arguments or environment values, so the
/// summary is safe for an agent to record.
fn emit_run_summary(
    stdout: &mut dyn Write,
    profile: &str,
    outcome: &ExecutionOutcome,
    cache_hit: bool,
    wall_ms: u64,
    grants: &[(String, String)],
) {
    let grants_json: Vec<serde_json::Map<String, serde_json::Value>> = grants
        .iter()
        .map(|(kind, value)| {
            let mut map = serde_json::Map::new();
            map.insert(kind.clone(), json!(value));
            map
        })
        .collect();
    let _ = writeln!(
        stdout,
        "{}",
        json!({
            "schema": "sico.run.summary.v0",
            "profile": profile,
            "exit_code": outcome.exit_code,
            "wall_ms": wall_ms,
            "cache": if cache_hit { "hit" } else { "miss" },
            "stdout_bytes": outcome.stdout_bytes,
            "stderr_bytes": outcome.stderr_bytes,
            "stdout": String::from_utf8_lossy(&outcome.captured_stdout),
            "stderr": String::from_utf8_lossy(&outcome.captured_stderr),
            "stdout_truncated": outcome.stdout_truncated,
            "stderr_truncated": outcome.stderr_truncated,
            "grants": grants_json,
        })
    );
}

fn read_watch_source(path: &Path) -> Result<Vec<u8>, String> {
    let file =
        fs::File::open(path).map_err(|error| format!("sico: cannot open watch source: {error}"))?;
    let mut bytes = Vec::new();
    file.take((MAX_GUEST_STDIN + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("sico: cannot read watch source: {error}"))?;
    if bytes.len() > MAX_GUEST_STDIN {
        return Err("sico: watch source exceeds 8 MiB".to_owned());
    }
    Ok(bytes)
}

fn replace_watch_artifact(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let next = path.with_extension(format!(
        "next-{}.wasm",
        WATCH_ID.fetch_add(1, Ordering::Relaxed)
    ));
    write_exclusive(&next, bytes)?;
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            let _ = fs::remove_file(&next);
            return Err(error);
        }
    }
    if let Err(error) = fs::rename(&next, path) {
        let _ = fs::remove_file(next);
        return Err(error);
    }
    Ok(())
}

fn create_watch_artifact(bytes: &[u8]) -> std::io::Result<PathBuf> {
    for _ in 0..16 {
        let path = std::env::temp_dir().join(format!(
            "sico-watch-{}-{}.component.wasm",
            std::process::id(),
            WATCH_ID.fetch_add(1, Ordering::Relaxed)
        ));
        match write_exclusive(&path, bytes) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "cannot allocate an exclusive watch artifact",
    ))
}

fn write_exclusive(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    if let Err(error) = file.write_all(bytes) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error);
    }
    file.flush()
}

/// True when the compiled component imports `sico:script/streams@0.1.0`.
/// An unreadable artifact reports false and fails later at the runner.
pub(crate) fn component_imports_streams(component: &std::path::Path) -> bool {
    let Ok(bytes) = std::fs::read(component) else {
        return false;
    };
    for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
        match payload {
            Ok(wasmparser::Payload::ComponentImportSection(section)) => {
                for import in section.into_iter().flatten() {
                    if import.name.name == "sico:script/streams@0.1.0" {
                        return true;
                    }
                }
            }
            Ok(wasmparser::Payload::End(_)) => break,
            Err(_) => return false,
            _ => {}
        }
    }
    false
}

pub fn run_eval(matches: &ArgMatches, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let json = matches.get_flag("json");
    let expression = matches.get_one::<String>("expression").unwrap();
    let value = match eval_constant(expression) {
        Ok(value) => value,
        Err(message) => return tool_failure(stderr, json, "compile", &message),
    };
    let mut synthesized = b"eval\0".to_vec();
    synthesized.extend_from_slice(expression.as_bytes());
    let identity = match CacheIdentity::new(&synthesized, &[]) {
        Ok(identity) => identity,
        Err(message) => return tool_failure(stderr, json, "cli", &message),
    };
    let component_path = match identity.cached_component_eval(value, json, stderr) {
        Ok(path) => path,
        Err(exit) => return exit,
    };
    match execute_runner(
        &component_path,
        &[],
        &[],
        &[],
        &[],
        false,
        json,
        false,
        stdout,
        stderr,
    ) {
        Ok(outcome) => outcome.exit_code,
        Err(exit) => exit,
    }
}

/// Evaluates a compile-time constant `Int` expression through the scalar
/// frontend, refusing anything else without executing code.
pub(crate) fn eval_constant(expression: &str) -> Result<i64, String> {
    let text = format!("function main() returns Int:\n  return {expression}\nend function\n");
    let source = SourceFile::from_text(SourceId::new(0), "eval.sico", text)
        .map_err(|error| format!("sico: eval source contract error {error:?}"))?;
    let module = sico_ir::lower_core(&source).map_err(|error| {
        format!(
            "sico: eval expression is not valid: {}",
            lower_error(&error, &source)
        )
    })?;
    let mut constants: BTreeMap<ValueId, i64> = BTreeMap::new();
    let mut result = None;
    for function in &module.functions {
        if function.name != "main" {
            return Err("sico: eval synthesizes exactly one main function".to_owned());
        }
        for block in &function.blocks {
            for instruction in &block.instructions {
                let value = match &instruction.operation {
                    Operation::ConstInt(value) => value
                        .parse::<i64>()
                        .map_err(|_| "sico: eval integer literal is outside i64".to_owned())?,
                    Operation::Copy(source) => {
                        *constants.get(source).ok_or_else(unsupported_eval)?
                    }
                    Operation::AddInt { left, right } => constants
                        .get(left)
                        .and_then(|left| {
                            constants
                                .get(right)
                                .and_then(|right| left.checked_add(*right))
                        })
                        .ok_or_else(unsupported_eval)?,
                    _ => return Err(unsupported_eval()),
                };
                constants.insert(instruction.result, value);
            }
            if let Terminator::Return(Some(value)) = block.terminator {
                result = constants.get(&value).copied();
            }
        }
    }
    result.ok_or_else(unsupported_eval)
}

fn unsupported_eval() -> String {
    "sico: eval v0 supports compile-time constant Int expressions only".to_owned()
}

pub(crate) struct CacheIdentity {
    key: [u8; 32],
}

impl CacheIdentity {
    pub(crate) fn new(source: &[u8], module_sources: &[u8]) -> Result<Self, String> {
        let executable = std::env::current_exe()
            .map_err(|error| format!("sico: cannot locate the compiler executable: {error}"))?;
        let executable_bytes = std::fs::read(&executable)
            .map_err(|error| format!("sico: cannot read the compiler executable: {error}"))?;
        let compiler_digest: [u8; 32] = Sha256::digest(&executable_bytes).into();
        let adapter = compose::script_adapter_component();
        let adapter_digest: [u8; 32] = Sha256::digest(&adapter).into();
        Ok(Self {
            key: cache_key(&CacheKeyParts {
                compiler_digest: &compiler_digest,
                compiler_build_id: env!("CARGO_PKG_VERSION"),
                semantics_id: sico_ir::SCHEMA,
                script_wit_version: "sico:script@0.1.0",
                adapter_digest: &adapter_digest,
                source,
                module_sources,
                app_id: "sico",
                app_version: env!("CARGO_PKG_VERSION"),
                profile_id: "script-v0",
                manifest_schema: sico_package::MANIFEST_SCHEMA_V1,
                codegen_options: &[],
            }),
        })
    }

    pub(crate) fn cached_component_assembled(
        &self,
        assembled: &Assembled,
        json: bool,
        stdout: &mut dyn Write,
        stderr: &mut dyn Write,
    ) -> Result<(PathBuf, bool), i32> {
        let Some(cache) = SourceCache::open() else {
            return compile_and_cache(None, &self.key, || {
                compile_assembled(assembled, "script-v0", stdout, stderr)
            })
            .map(|path| (path, false));
        };
        match cache.get(&self.key) {
            Ok(Some(_)) => Ok((cache.entry_for(&self.key), true)),
            Ok(None) => compile_and_cache(Some(&cache), &self.key, || {
                compile_assembled(assembled, "script-v0", stdout, stderr)
            })
            .map(|path| (path, false)),
            Err(error) => Err(cache_failure(stderr, json, &error)),
        }
    }

    fn cached_component_eval(
        &self,
        value: i64,
        json: bool,
        stderr: &mut dyn Write,
    ) -> Result<PathBuf, i32> {
        let Some(cache) = SourceCache::open() else {
            return compile_and_cache(None, &self.key, || compile_eval_component(value, stderr));
        };
        match cache.get(&self.key) {
            Ok(Some(_)) => Ok(cache.entry_for(&self.key)),
            Ok(None) => compile_and_cache(Some(&cache), &self.key, || {
                compile_eval_component(value, stderr)
            }),
            Err(error) => Err(cache_failure(stderr, json, &error)),
        }
    }
}

fn compile_and_cache(
    cache: Option<&SourceCache>,
    key: &[u8; 32],
    compile: impl FnOnce() -> Result<Vec<u8>, i32>,
) -> Result<PathBuf, i32> {
    let component = compile()?;
    if let Some(cache) = cache {
        cache
            .put(key, &component)
            .map_err(|error| cache_failure(&mut std::io::stderr(), false, &error))
    } else {
        let temporary = std::env::temp_dir().join(format!(
            "sico-run-{}-{}.component.wasm",
            std::process::id(),
            key.iter().take(4).fold(String::new(), |mut out, byte| {
                use std::fmt::Write as _;
                write!(out, "{byte:02x}").expect("writing to a String cannot fail");
                out
            })
        ));
        if let Err(error) = std::fs::write(&temporary, &component) {
            let _ = writeln!(std::io::stderr(), "sico: cannot write component: {error}");
            return Err(EXIT_TOOL_ERROR);
        }
        Ok(temporary)
    }
}

fn cache_failure(stderr: &mut dyn Write, json: bool, error: &crate::cache::CacheError) -> i32 {
    tool_failure(
        stderr,
        json,
        "cache",
        &format!("sico: source cache failure: {error:?}"),
    )
}

fn compile_eval_component(value: i64, stderr: &mut dyn Write) -> Result<Vec<u8>, i32> {
    use sico_ir::{
        Block, BlockId, ConstructField, Function, FunctionId, Instruction, Module, Operation,
        Parameter, SourceRange, Terminator,
    };
    let range = SourceRange { start: 0, end: 0 };
    let script_result = || Type::Result {
        ok: Box::new(Type::Named("ScriptOutput".into())),
        error: Box::new(Type::Named("ScriptError".into())),
    };
    let text = value.to_string();
    let mut module = Module::new("eval.sico", 0);
    module.functions.push(Function {
        id: FunctionId(1),
        name: "run".into(),
        parameters: vec![Parameter {
            id: ValueId(0),
            name: "input".into(),
            ty: Type::Named("ScriptInput".into()),
            range,
        }],
        return_type: script_result(),
        effects: Vec::new(),
        locals: Vec::new(),
        entry: BlockId(0),
        blocks: vec![Block {
            id: BlockId(0),
            instructions: vec![
                Instruction {
                    result: ValueId(1),
                    ty: Type::Bytes,
                    operation: Operation::ConstBytes(text.into_bytes()),
                    range,
                },
                Instruction {
                    result: ValueId(2),
                    ty: Type::Bytes,
                    operation: Operation::ConstBytes(Vec::new()),
                    range,
                },
                Instruction {
                    result: ValueId(3),
                    ty: Type::I64,
                    operation: Operation::ConstI64(0),
                    range,
                },
                Instruction {
                    result: ValueId(4),
                    ty: Type::Named("ScriptOutput".into()),
                    operation: Operation::Construct {
                        name: "ScriptOutput".into(),
                        fields: vec![
                            ConstructField {
                                name: "stdout".into(),
                                value: ValueId(1),
                            },
                            ConstructField {
                                name: "stderr".into(),
                                value: ValueId(2),
                            },
                            ConstructField {
                                name: "exit_code".into(),
                                value: ValueId(3),
                            },
                        ],
                    },
                    range,
                },
                Instruction {
                    result: ValueId(5),
                    ty: script_result(),
                    operation: Operation::Variant {
                        name: "ok".into(),
                        payload: vec![ValueId(4)],
                    },
                    range,
                },
            ],
            terminator: Terminator::Return(Some(ValueId(5))),
            range,
        }],
        range,
    });
    match sico_codegen_wasm::compile_script_program(&module) {
        Ok(component) => Ok(component),
        Err(error) => {
            let _ = writeln!(stderr, "sico: eval Component generation failed: {error:?}");
            Err(EXIT_TOOL_ERROR)
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// RFC-0039 §2.3 (STEP-0147): stores every resolved package's verified
/// component bytes in the source cache under their content digest and
/// returns the `--package <path>` runner arguments. Content addressing
/// deduplicates identical package components across programs.
pub(crate) fn package_runner_args(
    assembled: &crate::modules::Assembled,
    stderr: &mut dyn Write,
) -> Result<Vec<String>, i32> {
    use sha2::{Digest, Sha256};
    let mut args = Vec::new();
    if assembled.packages.is_empty() {
        return Ok(args);
    }
    let Some(cache) = crate::cache::SourceCache::open() else {
        let _ = writeln!(stderr, "sico: package components need the source cache");
        return Err(crate::run::EXIT_TOOL_ERROR);
    };
    for package in &assembled.packages {
        let key: [u8; 32] = Sha256::digest(&package.component).into();
        match cache.put(&key, &package.component) {
            Ok(path) => {
                args.push("--package".to_owned());
                args.push(path.display().to_string());
            }
            Err(error) => {
                let _ = writeln!(stderr, "sico: cannot cache package component: {error:?}");
                return Err(crate::run::EXIT_TOOL_ERROR);
            }
        }
    }
    Ok(args)
}

#[allow(clippy::too_many_arguments)] // the runner hand-off is one flat contract
fn execute_runner(
    component: &std::path::Path,
    provider_flags: &[String],
    package_args: &[String],
    arguments: &[String],
    guest_stdin: &[u8],
    streams_component: bool,
    json: bool,
    capture: bool,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<ExecutionOutcome, i32> {
    let Some(runner) = find_runner() else {
        return Err(tool_failure(
            stderr,
            json,
            "incompatible",
            "sico: sico-runner executable not found (SICO_RUNNER, sibling, or PATH)",
        ));
    };
    let mut command = ProcessCommand::new(runner);
    command.args(provider_flags);
    for argument in package_args {
        command.arg(argument);
    }
    command.arg(component);
    if !arguments.is_empty() {
        command.arg("--");
        command.args(arguments);
    }
    // Streaming components inherit stdin so backpressure reaches the
    // producer; buffered components receive one bounded pipe.
    if streams_component {
        command.stdin(Stdio::inherit());
    } else {
        command.stdin(Stdio::piped());
    }
    // `--json` runs capture both guest streams so the summary can count them;
    // every other run keeps inheriting the terminal streams.
    if capture {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
    } else {
        command.stdout(Stdio::inherit()).stderr(Stdio::inherit());
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return Err(tool_failure(
                stderr,
                json,
                "incompatible",
                &format!("sico: cannot launch sico-runner: {error}"),
            ));
        }
    };
    if !streams_component
        && let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(guest_stdin).is_err()
    {
        let _ = child.kill();
    }
    let _ = stdout.flush();
    if capture {
        let stdout_handle = child.stdout.take().expect("piped runner stdout");
        let stderr_handle = child.stderr.take().expect("piped runner stderr");
        let stdout_reader = capture_stream(stdout_handle);
        let stderr_reader = capture_stream(stderr_handle);
        let status = match child.wait() {
            Ok(status) => status,
            Err(error) => {
                return Err(tool_failure(
                    stderr,
                    json,
                    "cli",
                    &format!("sico: runner wait failed: {error}"),
                ));
            }
        };
        let (stdout_bytes, captured_stdout) =
            stdout_reader.join().unwrap_or_else(|_| (0, Vec::new()));
        let (stderr_bytes, captured_stderr) =
            stderr_reader.join().unwrap_or_else(|_| (0, Vec::new()));
        return Ok(ExecutionOutcome {
            exit_code: status.code().unwrap_or(EXIT_RUNNER_INCOMPATIBLE),
            stdout_bytes,
            stderr_bytes,
            stdout_truncated: (captured_stdout.len() as u64) < stdout_bytes,
            stderr_truncated: (captured_stderr.len() as u64) < stderr_bytes,
            captured_stdout,
            captured_stderr,
        });
    }
    match child.wait() {
        Ok(status) => Ok(ExecutionOutcome {
            exit_code: status.code().unwrap_or(EXIT_RUNNER_INCOMPATIBLE),
            stdout_bytes: 0,
            stderr_bytes: 0,
            stdout_truncated: false,
            stderr_truncated: false,
            captured_stdout: Vec::new(),
            captured_stderr: Vec::new(),
        }),
        Err(error) => Err(tool_failure(
            stderr,
            json,
            "cli",
            &format!("sico: runner wait failed: {error}"),
        )),
    }
}

/// Guest output measured across the `sico` to `sico-runner` hand-off.
struct ExecutionOutcome {
    exit_code: i32,
    stdout_bytes: u64,
    stderr_bytes: u64,
    captured_stdout: Vec<u8>,
    captured_stderr: Vec<u8>,
    stdout_truncated: bool,
    stderr_truncated: bool,
}

/// Reads a guest stream to end on a side thread, counting every byte produced
/// while retaining at most [`SUMMARY_CAPTURE_LIMIT`] bytes for the summary.
fn capture_stream<R>(reader: R) -> std::thread::JoinHandle<(u64, Vec<u8>)>
where
    R: Read + Send + 'static,
{
    std::thread::spawn(move || read_capped(reader, SUMMARY_CAPTURE_LIMIT))
}

fn read_capped<R>(mut reader: R, limit: usize) -> (u64, Vec<u8>)
where
    R: Read,
{
    let mut total = 0u64;
    let mut kept = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                total += count as u64;
                if kept.len() < limit {
                    let take = (limit - kept.len()).min(count);
                    kept.extend_from_slice(&buffer[..take]);
                }
            }
        }
    }
    (total, kept)
}

pub(crate) fn find_runner() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SICO_RUNNER") {
        // An explicit override is authoritative: a broken path fails closed
        // at launch instead of silently falling through to another runner.
        return Some(PathBuf::from(path));
    }
    if let Ok(executable) = std::env::current_exe() {
        for name in ["sico-runner.exe", "sico-runner"] {
            let sibling = executable.with_file_name(name);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    which("sico-runner")
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let executable = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    std::env::split_paths(&path)
        .map(|dir| dir.join(&executable))
        .find(|candidate| candidate.is_file())
}

fn tool_failure(stderr: &mut dyn Write, json: bool, class: &str, message: &str) -> i32 {
    let exit = match class {
        "compile" => EXIT_COMPILE_DIAGNOSTIC,
        "resource-limit.input" => EXIT_RESOURCE_LIMIT,
        "incompatible" => EXIT_RUNNER_INCOMPATIBLE,
        _ => EXIT_CLI_FAILURE,
    };
    if json {
        let _ = writeln!(
            stderr,
            "{}",
            json!({
                "schema": "sico.run.diagnostic.v0",
                "class": class,
                "exit": exit,
                "detail": message,
            })
        );
    } else {
        let _ = writeln!(stderr, "{message}");
    }
    exit
}
