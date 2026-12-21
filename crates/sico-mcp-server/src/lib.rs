//! Model Context Protocol stdio server for the frozen `sico.ai-tool.v0`
//! surface (M13 STEP-0121) plus the M27 gate-4c harness tools
//! (`harness_check` / `harness_run`).
//!
//! The `sico.ai-tool.v0` surface is a thin, dependency-free JSON-RPC 2.0
//! envelope over [`sico_ai_tools::execute_value`], which stays the single
//! security boundary: bounded input and zero side effects (no filesystem
//! writes, no process launches, no network, no model calls). The harness
//! tools are the one deliberate exception: they compile and execute a
//! caller-supplied harness script through the real `sico run --profile
//! harness` path (STEP-0747 / M84) in-process, with the caller's explicit
//! grant declarations forwarded verbatim and default-deny when no grant
//! declaration — or an empty one — is present. `harness_run` also supports
//! `dry_run`, which compiles under the harness profile (script-v0) without
//! executing anything (grants are validated but never forwarded). MCP method
//! support is exactly `initialize`,
//! `ping`, `tools/list` and `tools/call`; `tools/call` maps 1:1 onto one
//! operation whose response JSON is embedded verbatim.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;
use serde_json::{Value, json};
use sico_ai_tools::{MAX_REQUEST_BYTES, execute_value};

/// MCP protocol revision this server implements.
pub const MCP_PROTOCOL_VERSION: &str = "2025-06-18";
/// Server identity announced during `initialize`.
pub const SERVER_NAME: &str = "sico-ai-tool";
pub const SERVER_VERSION: &str = "0.1.0";
/// The four frozen `sico.ai-tool.v0` operations plus the two M27 gate-4c
/// harness tools, exposed 1:1 as MCP tools.
pub const TOOL_NAMES: [&str; 6] = [
    "inspect",
    "validate_fix",
    "plan_execution",
    "summarize_execution",
    "harness_check",
    "harness_run",
];

/// Response schema for a `harness_check` result (the check itself ran).
pub const HARNESS_CHECK_RESPONSE_SCHEMA: &str = "sico.mcp.harness_check.response.v0";
/// Response schema for a `harness_run` result (the run itself ran).
pub const HARNESS_RUN_RESPONSE_SCHEMA: &str = "sico.mcp.harness_run.response.v0";
/// Response schema for a `harness_run` dry-run result (compiled, nothing ran).
pub const HARNESS_DRY_RUN_RESPONSE_SCHEMA: &str = "sico.mcp.harness_dry_run.response.v0";
/// Response schema for a typed harness refusal (the tool did not run).
pub const HARNESS_ERROR_RESPONSE_SCHEMA: &str = "sico.mcp.harness.response.v0";

/// Inline harness source is bounded by the shared protocol request cap.
const MAX_HARNESS_SOURCE_BYTES: usize = MAX_REQUEST_BYTES;
/// The staging file name is a single, bounded path component.
const MAX_HARNESS_NAME_BYTES: usize = 255;
/// At most this many grant declarations per run.
const MAX_HARNESS_GRANTS: usize = 16;
/// Each grant value and each script argument is a bounded string.
const MAX_HARNESS_VALUE_BYTES: usize = 4096;
/// At most this many script arguments per run.
const MAX_HARNESS_ARGS: usize = 64;
/// The run/check response carries at most the two captured guest streams
/// (each capped at 1 MiB by the CLI summary) plus the envelope.
const MAX_HARNESS_RESPONSE_BYTES: usize = 2 * MAX_REQUEST_BYTES;
/// Captured CLI stderr retained for an agent is bounded; longer text is
/// truncated with a marker.
const MAX_HARNESS_DIAGNOSTIC_BYTES: usize = 64 * 1024;

/// Sequential staging id, so each call gets a distinct temp directory.
static HARNESS_STAGING: AtomicU64 = AtomicU64::new(0);

/// A bounded, explicit grant declaration for one harness run. Exactly one
/// authority kind must be present; unknown fields are refused.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    #[serde(rename = "fs-read-root")]
    fs_read_root: Option<String>,
    #[serde(rename = "fs-write-root")]
    fs_write_root: Option<String>,
    #[serde(rename = "allow-net")]
    allow_net: Option<String>,
}

impl Grant {
    /// The single authority this grant declares, or `None` when it declares
    /// zero or more than one. The flag is returned CLI-ready (with `--`).
    fn declare(&self) -> Option<(&'static str, &str)> {
        let declared = [
            self.fs_read_root.is_some(),
            self.fs_write_root.is_some(),
            self.allow_net.is_some(),
        ];
        if declared.iter().filter(|present| **present).count() != 1 {
            return None;
        }
        if let Some(value) = &self.fs_read_root {
            return Some(("--fs-read-root", value));
        }
        if let Some(value) = &self.fs_write_root {
            return Some(("--fs-write-root", value));
        }
        if let Some(value) = &self.allow_net {
            return Some(("--allow-net", value));
        }
        None
    }
}

/// Strict `harness_check` input: inline source only, no authority needed.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HarnessCheckInput {
    source: String,
    #[serde(default)]
    name: Option<String>,
}

/// Strict `harness_run` input: inline source plus the explicit grant
/// declarations (absent or empty grants are a typed refusal) and bounded args.
/// `dry_run` compiles under the harness profile and returns without executing.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HarnessRunInput {
    source: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    grants: Option<Vec<Grant>>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    dry_run: bool,
}

/// The staging directory the server writes the inline source into. Dropping
/// the guard removes it, so a run or check never leaves a script behind.
struct HarnessStage {
    directory: PathBuf,
    script: PathBuf,
}

impl Drop for HarnessStage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

/// Server-side protocol budget: bounded defaults, never widened by the
/// client (each value sits inside the `sico.ai-tool.v0` protocol caps).
fn server_budget() -> Value {
    json!({
        "max_files": 16,
        "max_input_bytes": 1024 * 1024,
        "max_symbols": 256,
        "max_diagnostics": 100,
        "max_response_bytes": MAX_REQUEST_BYTES,
    })
}

/// A typed harness refusal: the tool did not run, and nothing was executed.
fn harness_failure(code: &str, message: &str) -> Value {
    json!({
        "schema": HARNESS_ERROR_RESPONSE_SCHEMA,
        "ok": false,
        "error": { "code": code, "message": message },
    })
}

/// A bounded, single path component used as the staging file name.
fn staging_file_name(name: Option<&str>) -> Option<String> {
    let Some(name) = name else {
        return Some("harness.sico".to_owned());
    };
    if name.is_empty() || name.len() > MAX_HARNESS_NAME_BYTES {
        return None;
    }
    if name == "." || name == ".." {
        return None;
    }
    let safe = name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if !safe || is_windows_reserved_device_name(name) {
        return None;
    }
    Some(name.to_owned())
}

/// Windows reserves a fixed set of device names; a staging file named after
/// one targets the device instead of a regular file — `fs::write(dir\\NUL,
/// source)` discards the source and `sico check` reads an empty file, so a
/// broken script can report a false `clean: true`. Windows matches the base
/// name before the first dot, so `NUL`, `nul`, `NUL.` and `NUL.txt` are all
/// the NUL device. Refused as typed `invalid_input` (untrusted input).
fn is_windows_reserved_device_name(name: &str) -> bool {
    const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if DEVICES.contains(&base.as_str()) {
        return true;
    }
    if let Some(digit) = base
        .strip_prefix("COM")
        .and_then(|rest| rest.parse::<u8>().ok())
    {
        return (1..=9).contains(&digit);
    }
    if let Some(digit) = base
        .strip_prefix("LPT")
        .and_then(|rest| rest.parse::<u8>().ok())
    {
        return (1..=9).contains(&digit);
    }
    false
}

/// Stages the inline harness source into a private temp directory and
/// returns a guard that removes it on drop. Only the server's own staging
/// is written; no guest authority is implied by the staging itself.
fn stage_source(
    source: &str,
    name: Option<&str>,
) -> Result<HarnessStage, (&'static str, &'static str)> {
    let file_name =
        staging_file_name(name).ok_or(("invalid_input", "harness source name is invalid"))?;
    let sequence = HARNESS_STAGING.fetch_add(1, Ordering::Relaxed);
    let directory = std::env::temp_dir().join(format!(
        "sico-mcp-harness-{}-{sequence}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).map_err(|_| {
        (
            "source_unreadable",
            "cannot create harness staging directory",
        )
    })?;
    let script = directory.join(file_name);
    std::fs::write(&script, source.as_bytes())
        .map_err(|_| ("source_unreadable", "cannot write harness staging source"))?;
    Ok(HarnessStage { directory, script })
}

/// Dispatches one CLI subcommand in-process through the same verified
/// `sico` entry point the toolchain uses, capturing the injected streams.
/// The argv is built from bounded, caller-supplied strings only — never a
/// shell, never a command string.
fn cli(args: &[&str]) -> (i32, Vec<u8>, Vec<u8>) {
    let mut stdin = std::io::empty();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut program_args: Vec<String> = Vec::with_capacity(args.len() + 1);
    program_args.push("sico".to_owned());
    program_args.extend(args.iter().map(|arg| (*arg).to_owned()));
    let exit = sico_cli::run(program_args, &mut stdin, &mut stdout, &mut stderr);
    (exit, stdout, stderr)
}

/// Bounded UTF-8 lossy text: at most [`MAX_HARNESS_DIAGNOSTIC_BYTES`] bytes,
/// with an explicit truncation marker when the source is longer.
fn bounded_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    if text.len() <= MAX_HARNESS_DIAGNOSTIC_BYTES {
        return text.into_owned();
    }
    let mut kept = String::new();
    for ch in text.chars() {
        if kept.len() + ch.len_utf8() > MAX_HARNESS_DIAGNOSTIC_BYTES {
            break;
        }
        kept.push(ch);
    }
    kept.push_str("\n… (truncated)");
    kept
}

/// `harness_check`: compile-checks an inline harness script (syntax +
/// static semantics) without executing it. No grant is needed and no grant
/// is accepted — a static check grants nothing. A clean check does NOT imply
/// the script is executable under the harness profile: `sico check` runs
/// neither the script-profile ABI gate (`validate_script_declarations`) nor
/// codegen, so it can pass on scripts `harness_run` rejects. Use
/// `harness_run` with `dry_run: true` for the harness-profile gate.
fn harness_check(input: &Value) -> Value {
    let check: HarnessCheckInput = match serde_json::from_value(input.clone()) {
        Ok(check) => check,
        Err(_) => return harness_failure("invalid_input", "harness_check input is invalid"),
    };
    if check.source.len() > MAX_HARNESS_SOURCE_BYTES {
        return harness_failure(
            "request_too_large",
            "harness source exceeds the one MiB limit",
        );
    }
    let stage = match stage_source(&check.source, check.name.as_deref()) {
        Ok(stage) => stage,
        Err((code, message)) => return harness_failure(code, message),
    };
    let script = stage.script.to_str().unwrap_or("harness.sico");
    let (exit, stdout, stderr) = cli(&["check", "--json", script]);
    let diagnostics = serde_json::from_slice::<Value>(&stdout)
        .ok()
        .filter(|value| value["schema"] == json!("sico.diagnostics.v0"))
        .and_then(|value| value["diagnostics"].as_array().cloned())
        .unwrap_or_default();
    let clean = exit == 0 && diagnostics.is_empty();
    json!({
        "schema": HARNESS_CHECK_RESPONSE_SCHEMA,
        "ok": true,
        "clean": clean,
        "exit_code": exit,
        "diagnostics": diagnostics,
        "stderr": bounded_text(&stderr),
    })
}

/// `harness_run`: executes an inline harness script under the harness
/// profile with the caller's explicit grant declarations and passes the
/// `sico.run.summary.v0` summary through. Default-deny: an absent or empty
/// grant declaration is a typed refusal and nothing is executed. With
/// `dry_run: true` it compiles under the harness profile (script-v0) and
/// returns `executed: false` with no summary — nothing executes.
fn harness_run(input: &Value) -> Value {
    let run: HarnessRunInput = match serde_json::from_value(input.clone()) {
        Ok(run) => run,
        Err(_) => return harness_failure("invalid_input", "harness_run input is invalid"),
    };
    if run.source.len() > MAX_HARNESS_SOURCE_BYTES {
        return harness_failure(
            "request_too_large",
            "harness source exceeds the one MiB limit",
        );
    }
    let Some(grants) = run.grants.as_deref().filter(|grants| !grants.is_empty()) else {
        // Default-deny: an absent or empty grants declaration declares no
        // authority, so nothing is executed and the run is a typed refusal.
        return harness_failure(
            "harness_grant_missing",
            "harness_run requires an explicit grants declaration; nothing was executed",
        );
    };
    if grants.len() > MAX_HARNESS_GRANTS {
        return harness_failure("invalid_grant", "too many grant declarations");
    }
    if run.args.len() > MAX_HARNESS_ARGS {
        return harness_failure("invalid_args", "too many script arguments");
    }
    let mut argv: Vec<&str> = vec!["run", "--profile", "harness", "--json"];
    for grant in grants {
        let Some((kind, value)) = grant.declare() else {
            return harness_failure(
                "invalid_grant",
                "a grant must declare exactly one authority",
            );
        };
        if value.len() > MAX_HARNESS_VALUE_BYTES {
            return harness_failure("invalid_grant", "a grant value exceeds the 4 KiB bound");
        }
        // A dry-run declares the authority but must not forward it: `build`
        // takes no grant flags and nothing executes, so the declaration is
        // validated for policy consistency and then left out of the argv.
        if !run.dry_run {
            argv.push(kind);
            argv.push(value);
        }
    }
    for arg in &run.args {
        if arg.len() > MAX_HARNESS_VALUE_BYTES {
            return harness_failure("invalid_args", "a script argument exceeds the 4 KiB bound");
        }
    }
    let stage = match stage_source(&run.source, run.name.as_deref()) {
        Ok(stage) => stage,
        Err((code, message)) => return harness_failure(code, message),
    };
    let script = stage.script.to_str().unwrap_or("harness.sico");
    if run.dry_run {
        return harness_dry_run(script);
    }
    argv.push(script);
    if !run.args.is_empty() {
        argv.push("--");
        argv.extend(run.args.iter().map(String::as_str));
    }
    let (exit, stdout, stderr) = cli(&argv);
    // `sico run --json` emits either a `sico.run.summary.v0` on success or a
    // `sico.diagnostics.v0` on a frontend failure. Keep the summary when it
    // parses; otherwise surface the compiler diagnostics so a failed compile
    // carries a reason instead of `{ok:false, summary:null, stderr:""}`.
    let parsed = serde_json::from_slice::<Value>(&stdout).ok();
    let summary = parsed
        .as_ref()
        .filter(|value| value["schema"] == json!("sico.run.summary.v0"))
        .cloned();
    let diagnostics = parsed
        .as_ref()
        .filter(|value| value["schema"] == json!("sico.diagnostics.v0"))
        .and_then(|value| value["diagnostics"].as_array().cloned())
        .unwrap_or_default();
    let response = json!({
        "schema": HARNESS_RUN_RESPONSE_SCHEMA,
        "ok": summary.as_ref().and_then(|summary| summary["exit_code"].as_i64()) == Some(0),
        "exit_code": exit,
        "summary": summary.unwrap_or(Value::Null),
        "diagnostics": diagnostics,
        "stderr": bounded_text(&stderr),
    });
    let size = serde_json::to_vec(&response).map_or(usize::MAX, |bytes| bytes.len());
    if size > MAX_HARNESS_RESPONSE_BYTES {
        return harness_failure(
            "response_too_large",
            "harness run response exceeds the 2 MiB bound",
        );
    }
    response
}

/// Compiles the staged source under the harness profile without executing
/// anything. `sico build --profile script-v0` runs the script-profile ABI
/// gate (`validate_script_declarations`) that `sico check` alone does not,
/// so `compiled` reflects the real harness-profile gate; `sico check --json`
/// supplies the structured diagnostics that `build` reports only as text.
/// The response is deliberately distinct from a run: `executed: false`, no
/// summary and no execution `exit_code`, so a caller cannot mistake it for
/// one. Same source/response bounds and default-deny as a run.
fn harness_dry_run(script: &str) -> Value {
    let (build_exit, _build_stdout, build_stderr) =
        cli(&["build", "--profile", "script-v0", script]);
    let (check_exit, check_stdout, _check_stderr) = cli(&["check", "--json", script]);
    let diagnostics = serde_json::from_slice::<Value>(&check_stdout)
        .ok()
        .filter(|value| value["schema"] == json!("sico.diagnostics.v0"))
        .and_then(|value| value["diagnostics"].as_array().cloned())
        .unwrap_or_default();
    let compiled = build_exit == 0 && check_exit == 0;
    let response = json!({
        "schema": HARNESS_DRY_RUN_RESPONSE_SCHEMA,
        "ok": compiled,
        "executed": false,
        "compiled": compiled,
        "diagnostics": diagnostics,
        "stderr": bounded_text(&build_stderr),
    });
    let size = serde_json::to_vec(&response).map_or(usize::MAX, |bytes| bytes.len());
    if size > MAX_HARNESS_RESPONSE_BYTES {
        return harness_failure(
            "response_too_large",
            "harness dry run response exceeds the 2 MiB bound",
        );
    }
    response
}

fn tool_schema(name: &str) -> Value {
    match name {
        "harness_check" => json!({
            "type": "object",
            "properties": {
                "input": {
                    "type": "object",
                    "description": "Inline harness script to syntax + static-semantics check; nothing is executed and no grant is needed. A clean check does not imply the script is executable under the harness profile — use harness_run with dry_run for that gate",
                    "properties": {
                        "source": { "type": "string", "maxLength": MAX_HARNESS_SOURCE_BYTES },
                        "name": {
                            "type": "string",
                            "maxLength": MAX_HARNESS_NAME_BYTES,
                            "description": "Staging file name for the source (default harness.sico)"
                        },
                    },
                    "required": ["source"],
                    "additionalProperties": false,
                }
            },
            "required": ["input"],
            "additionalProperties": false,
        }),
        "harness_run" => json!({
            "type": "object",
            "properties": {
                "input": {
                    "type": "object",
                    "description": "Inline harness script plus the explicit grant declarations the run is allowed to use; the summary is sico.run.summary.v0. With dry_run, compiles under the harness profile and returns without executing",
                    "properties": {
                        "source": { "type": "string", "maxLength": MAX_HARNESS_SOURCE_BYTES },
                        "name": {
                            "type": "string",
                            "maxLength": MAX_HARNESS_NAME_BYTES,
                            "description": "Staging file name for the source (default harness.sico)"
                        },
                        "grants": {
                            "type": "array",
                            "description": "Explicit grants for this run. Required: an absent or empty grants declaration is refused and nothing is executed (default-deny). Each element declares exactly one authority.",
                            "minItems": 1,
                            "maxItems": MAX_HARNESS_GRANTS,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "fs-read-root": { "type": "string", "maxLength": MAX_HARNESS_VALUE_BYTES },
                                    "fs-write-root": { "type": "string", "maxLength": MAX_HARNESS_VALUE_BYTES },
                                    "allow-net": { "type": "string", "maxLength": MAX_HARNESS_VALUE_BYTES },
                                },
                                "minProperties": 1,
                                "maxProperties": 1,
                                "additionalProperties": false,
                            },
                        },
                        "args": {
                            "type": "array",
                            "description": "Script arguments, passed after --",
                            "maxItems": MAX_HARNESS_ARGS,
                            "items": { "type": "string", "maxLength": MAX_HARNESS_VALUE_BYTES },
                        },
                        "dry_run": {
                            "type": "boolean",
                            "default": false,
                            "description": "Compile under the harness profile (script-v0) without executing: returns executed:false and compiled, and never a run summary"
                        },
                    },
                    "required": ["source", "grants"],
                    "additionalProperties": false,
                }
            },
            "required": ["input"],
            "additionalProperties": false,
        }),
        _ => {
            // The JSON Schema mirrors the frozen request shape loosely on
            // purpose: exact validation stays in `execute_value` (deny-unknown-
            // fields serde contracts), the schema only guides model callers.
            let input_note = match name {
                "inspect" => "workspace files plus query for outline/symbols/diagnostics",
                "validate_fix" => "original source, digest, diagnostics, and one bounded edit",
                "plan_execution" => "recorded execution events plus optional fault record",
                _ => "recorded execution events plus optional fault record for the bounded summary",
            };
            json!({
                "type": "object",
                "properties": {
                    "input": {
                        "type": "object",
                        "description": input_note,
                    }
                },
                "required": ["input"],
                "additionalProperties": false,
            })
        }
    }
}

fn tool_description(name: &str) -> &'static str {
    match name {
        "inspect" => "Inspect Sico sources: outline, symbols, diagnostics (read-only).",
        "validate_fix" => "Validate one bounded candidate edit against expected diagnostics.",
        "plan_execution" => "Derive a bounded, redacted execution plan description.",
        "summarize_execution" => "Summarize recorded execution events into a bounded report.",
        "harness_check" => {
            "Syntax + static-semantics check of an inline Sico harness script; nothing is executed. A clean check does not imply the script is executable under the harness profile — use harness_run with dry_run for that gate."
        }
        "harness_run" => {
            "Execute an inline Sico harness script under the harness profile with explicit grants and return the sico.run.summary.v0 summary; compiler diagnostics are returned when the script does not compile. With dry_run, compiles under the harness profile and returns without executing."
        }
        _ => "sico.ai-tool.v0 operation",
    }
}

fn tools_list() -> Value {
    let tools: Vec<Value> = TOOL_NAMES
        .iter()
        .map(|name| {
            json!({
                "name": name,
                "title": format!("Sico AI tool: {name}"),
                "description": tool_description(name),
                "inputSchema": tool_schema(name),
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// Wraps one `sico.ai-tool.v0` response value as MCP text content.
fn tool_content(response: &Value) -> Value {
    let text = serde_json::to_string(response).unwrap_or_else(|_| "{}".to_owned());
    json!({ "content": [{ "type": "text", "text": text }], "isError": response["ok"] == json!(false) })
}

/// Maps one MCP `tools/call` onto the frozen protocol entry point.
fn tools_call(params: &Value) -> Result<Value, String> {
    let name = params["name"]
        .as_str()
        .ok_or("tools/call requires a tool name")?;
    if !TOOL_NAMES.contains(&name) {
        return Err(format!("unknown tool: {name}"));
    }
    let input = params
        .get("arguments")
        .and_then(|arguments| arguments.get("input"))
        .cloned()
        .ok_or("tools/call requires arguments.input")?;
    // The harness tools take the input object directly and own their own
    // bounded, deny-unknown-fields contracts; the four frozen
    // `sico.ai-tool.v0` operations keep the request envelope.
    if name == "harness_check" || name == "harness_run" {
        let response = if name == "harness_check" {
            harness_check(&input)
        } else {
            harness_run(&input)
        };
        return Ok(tool_content(&response));
    }
    // request_id is derived from the MCP id when it fits the protocol's
    // bounded identity rules; the tool validates the rest fail-closed.
    let request_id = params["_sico_request_id"].as_str().unwrap_or("mcp-call");
    let request = json!({
        "schema": "sico.ai-tool.request.v0",
        "protocol_version": 0,
        "request_id": request_id,
        "operation": name,
        "budget": server_budget(),
        "input": input,
    });
    Ok(tool_content(&execute_value(request)))
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

/// Handles one decoded JSON-RPC request value. Notification-shaped frames
/// (no `id`) yield `None`. Everything outside the supported method set is
/// a typed JSON-RPC error; nothing here can widen authority.
///
/// # Panics
///
/// Never panics on client input: the only `expect` is on the method
/// string presence proven by the guard above.
#[must_use]
pub fn handle_frame(frame: &Value) -> Option<Value> {
    if frame.get("method").and_then(Value::as_str).is_none() {
        return Some(rpc_error(&frame["id"], -32600, "invalid request"));
    }
    let method = frame["method"].as_str().expect("method checked");
    let id = frame.get("id").cloned().unwrap_or(Value::Null);
    let params = frame.get("params").cloned().unwrap_or(json!({}));
    let response = match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": SERVER_NAME, "version": SERVER_VERSION },
            }
        }),
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        "tools/list" => json!({ "jsonrpc": "2.0", "id": id, "result": tools_list() }),
        "tools/call" => match tools_call(&params) {
            Ok(mut result) => {
                result["id"] = id.clone();
                let mut request = json!({ "jsonrpc": "2.0", "id": id });
                request["result"] = result;
                request
            }
            Err(message) => rpc_error(&id, -32602, &message),
        },
        "notifications/initialized" => return None,
        _ => rpc_error(&id, -32601, "method not found"),
    };
    (frame.get("id").is_some()).then_some(response)
}

/// Reads bounded JSON-RPC frames (one JSON value per line, MCP stdio
/// framing) from `input` and appends responses to `output`. Oversize or
/// malformed frames produce typed errors, never a crash, and never touch
/// anything but the provided buffers.
#[must_use]
pub fn handle_session(input: &[u8], output: &mut Vec<u8>) -> usize {
    let mut answered = 0;
    let write = |response: &Value, output: &mut Vec<u8>| -> bool {
        serde_json::to_writer(&mut *output, response)
            .is_ok()
            .then(|| {
                output.push(b'\n');
            })
            .is_some()
    };
    for line in String::from_utf8_lossy(input).lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(frame) = serde_json::from_str::<Value>(line) else {
            let error = rpc_error(&Value::Null, -32700, "parse error");
            answered += usize::from(write(&error, output));
            continue;
        };
        if let Some(response) = handle_frame(&frame) {
            answered += usize::from(write(&response, output));
        }
    }
    answered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initialize() -> Value {
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })
    }

    #[test]
    fn initialize_negotiates_and_lists_the_registered_tools() {
        let reply = handle_frame(&initialize()).expect("initialize replies");
        assert_eq!(reply["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        assert_eq!(reply["result"]["serverInfo"]["name"], SERVER_NAME);
        let listed = handle_frame(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .expect("tools/list replies");
        let names: Vec<&str> = listed["result"]["tools"]
            .as_array()
            .expect("tools array")
            .iter()
            .map(|tool| tool["name"].as_str().expect("tool name"))
            .collect();
        assert_eq!(names, TOOL_NAMES);
        for tool in listed["result"]["tools"].as_array().expect("tools") {
            assert_eq!(tool["inputSchema"]["type"], json!("object"));
        }
    }

    #[test]
    fn tools_call_roundtrips_a_real_inspect_request() {
        let source = "function helper(value: Int) returns Int:\n  return value\nend function\n";
        let frame = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "inspect",
                "arguments": { "input": { "files": [ { "uri": "file:///helper.sico", "text": source } ] } }
            }
        });
        let reply = handle_frame(&frame).expect("tools/call replies");
        assert!(reply["error"].is_null(), "{reply}");
        let content = reply["result"]["content"][0]["text"]
            .as_str()
            .expect("text content");
        let response: Value = serde_json::from_str(content).expect("ai-tool response json");
        assert_eq!(response["schema"], "sico.ai-tool.response.v0");
        assert_eq!(response["ok"], json!(true));
        assert_eq!(reply["result"]["isError"], json!(false));
    }

    #[test]
    fn tools_call_refuses_unknown_tools_and_bad_arguments() {
        let unknown = handle_frame(&json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": { "name": "spawn_task", "arguments": {} }
        }))
        .expect("reply");
        assert_eq!(unknown["error"]["code"], -32602);
        let missing = handle_frame(&json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "inspect" }
        }))
        .expect("reply");
        assert_eq!(missing["error"]["code"], -32602);
    }

    #[test]
    fn unsupported_methods_and_malformed_frames_fail_closed() {
        assert_eq!(
            handle_frame(&json!({ "jsonrpc": "2.0", "id": 6, "method": "resources/list" }))
                .expect("reply")["error"]["code"],
            -32601
        );
        let invalid = handle_frame(&json!({ "jsonrpc": "2.0", "id": 7 })).expect("reply");
        assert_eq!(invalid["error"]["code"], -32600);
        // Notifications stay silent.
        assert_eq!(
            handle_frame(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })),
            None
        );
        let mut output = Vec::new();
        assert_eq!(
            handle_session(
                b"not-json\n\n{ \"jsonrpc\": \"2.0\", \"id\": 8, \"method\": \"ping\" }",
                &mut output
            ),
            2
        );
        let lines: Vec<&str> = std::str::from_utf8(&output).unwrap().lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("parse error"));
    }

    #[test]
    fn oversized_inputs_fail_through_the_frozen_boundary() {
        // A 2 MiB file inside one inspect request must hit the protocol's
        // request-size guard via the MCP path, not the MCP envelope.
        let big = "x".repeat(2 * 1024 * 1024);
        let frame = json!({
            "jsonrpc": "2.0", "id": 9, "method": "tools/call",
            "params": { "name": "inspect", "arguments": { "input": { "files": [ { "uri": "file:///big.sico", "text": big } ] } } }
        });
        let reply = handle_frame(&frame).expect("reply");
        let content = reply["result"]["content"][0]["text"]
            .as_str()
            .expect("text");
        let response: Value = serde_json::from_str(content).unwrap();
        assert_eq!(response["ok"], json!(false));
        assert_eq!(response["error"]["code"], "request_too_large");
    }
}

#[cfg(test)]
mod step0121_tests {
    use super::*;

    fn base_request() -> Value {
        json!({
            "schema": "sico.ai-tool.request.v0",
            "protocol_version": 0,
            "request_id": "mutation",
            "operation": "inspect",
            "budget": {
                "max_files": 16,
                "max_input_bytes": 1024 * 1024,
                "max_symbols": 256,
                "max_diagnostics": 100,
                "max_response_bytes": 1024 * 1024
            },
            "input": { "files": [ { "uri": "file:///main.sico", "text": "" } ] }
        })
    }

    fn mcp_call_is_failure(request: &Value) -> bool {
        let frame = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": request["operation"], "arguments": { "input": request["input"] } }
        });
        let Some(reply) = handle_frame(&frame) else {
            return false;
        };
        let Some(text) = reply["result"]["content"][0]["text"].as_str() else {
            return false;
        };
        let response: Value = serde_json::from_str(text).expect("embedded ai-tool response");
        response["ok"] == json!(false)
    }

    #[test]
    fn five_hundred_twelve_protocol_mutations_fail_closed_through_mcp() {
        // The frozen 512-mutation corpus replayed through the MCP
        // transport. The envelope owns schema/version/budget by design
        // (STEP-0121 §4.2: never widened by the client), so client-side
        // corruption can only target the operation name and the input
        // payload — exactly what this corpus mutates. Every variant must
        // land on the tool's typed failure, proving the transport adds no
        // bypass on the fields a client actually controls.
        let mut rejected = 0;
        let base = base_request();
        for index in 0..256 {
            let mut invalid = base.clone();
            invalid["input"] = json!({ "files": [ { "uri": format!("file:///m{index}.sico"), "text": "" } ], "intruder": index });
            rejected += usize::from(mcp_call_is_failure(&invalid));
        }
        for index in 0..256 {
            let mut invalid = base.clone();
            invalid["input"] = json!({ "files": [] });
            invalid["operation"] = json!(
                [
                    "inspect",
                    "validate_fix",
                    "plan_execution",
                    "summarize_execution"
                ][index % 4]
            );
            invalid["request_id"] = json!(format!("m{index:04x}"));
            rejected += usize::from(mcp_call_is_failure(&invalid));
        }
        assert_eq!(rejected, 512);
    }

    #[test]
    fn real_stdio_session_performs_inspect_then_validate_fix_roundtrip() {
        // MCP lifecycle against the real framing loop: initialize →
        // tools/list → inspect → validate_fix (clean) → validate_fix
        // (typed refusal on a stale digest).
        const BROKEN: &str = "function helper(value: Int) returns Int:
  return value
";
        const BROKEN_SHA256: &str =
            "348962e06364cc361344d588433266ab70c4b12850342235e9b270c3bf63906d";
        const GOOD: &str = "function helper(value: Int) returns Int:
  return value + 1
end function
";
        let mut session = String::new();
        let frames = [
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": { "name": "inspect", "arguments": { "input": { "files": [ { "uri": "file:///helper.sico", "text": BROKEN } ] } } }
            }),
            json!({
                "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": { "name": "validate_fix", "arguments": { "input": {
                    "uri": "file:///helper.sico",
                    "original": BROKEN,
                    "candidate": GOOD,
                    "original_sha256": BROKEN_SHA256,
                    "expected_diagnostics": ["SYNTAX_MISSING_FUNCTION_CLOSE"],
                    "max_changed_bytes": 256
                } } }
            }),
            json!({
                "jsonrpc": "2.0", "id": 5, "method": "tools/call",
                "params": { "name": "validate_fix", "arguments": { "input": {
                    "uri": "file:///helper.sico",
                    "original": GOOD,
                    "candidate": GOOD,
                    "original_sha256": "0".repeat(64),
                    "expected_diagnostics": ["SYNTAX_MISSING_FUNCTION_CLOSE"],
                    "max_changed_bytes": 256
                } } }
            }),
        ];
        for frame in frames {
            session.push_str(&frame.to_string());
            session.push('\n');
        }
        let mut output = Vec::new();
        let answered = handle_session(session.as_bytes(), &mut output);
        assert_eq!(answered, 5, "notifications stay silent");
        let lines: Vec<Value> = std::str::from_utf8(&output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], SERVER_NAME);
        assert_eq!(
            lines[1]["result"]["tools"].as_array().map(Vec::len),
            Some(TOOL_NAMES.len())
        );
        // Inspect sees the broken source: a diagnostic is reported.
        let inspect: Value =
            serde_json::from_str(lines[2]["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(inspect["ok"], json!(true));
        assert!(
            !inspect["result"]["diagnostics"]
                .as_array()
                .expect("diagnostics")
                .is_empty(),
            "{inspect}"
        );
        // The real fix validates clean.
        let fixed: Value =
            serde_json::from_str(lines[3]["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(fixed["ok"], json!(true), "{fixed}");
        // The stale-digest non-fix is a typed refusal through MCP.
        let refused: Value =
            serde_json::from_str(lines[4]["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(refused["ok"], json!(false));
    }
}
