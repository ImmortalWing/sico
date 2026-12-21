//! M27 gate 4c: the `sico-mcp-server` harness tools, exercised end to end.
//!
//! The server is driven as a real MCP stdio subprocess, so the transport,
//! the grant declarations in the tool schema, the grant forwarding to
//! `sico run --profile harness`, and the `sico.run.summary.v0` passthrough
//! are all verified against the real CLI and the real `sico-runner`.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

static SERVER_ID: AtomicUsize = AtomicUsize::new(0);

/// A granted read: the harness reports what it read, for the summary passthrough.
const FS_READ_SOURCE: &str = "\
record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record

record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record

enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum

record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  match sico.fs.read(\"data.txt\"):
    case ok(content):
      return ok(ScriptOutput(stdout: content, stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))
    case error(_):
      return ok(ScriptOutput(stdout: sico.text.encode(\"read-denied\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(1)))
  end match
end function
";

/// Joins its `--` arguments, for the argument-passing assertion.
const ARGS_ECHO_SOURCE: &str = "\
record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record

record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record

enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum

record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(sico.text.join(input.arguments, \"|\")), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))
end function
";

/// Missing its `end function`, so a check reports a real diagnostic.
const BROKEN_SOURCE: &str = "\
record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record

record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record

enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum

record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  return ok(ScriptOutput(stdout: sico.text.encode(\"\"), stderr: sico.text.encode(\"\"), exit_code: I64.literal(0)))
";

struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: std::io::Lines<BufReader<ChildStdout>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    /// One MCP request/response round trip through the real stdio framing.
    fn call(&mut self, method: &str, params: &Value) -> Value {
        let frame = json!({
            "jsonrpc": "2.0",
            "id": SERVER_ID.fetch_add(1, Ordering::Relaxed),
            "method": method,
            "params": params,
        });
        let line = frame.to_string();
        self.stdin.write_all(line.as_bytes()).expect("stdin write");
        self.stdin.write_all(b"\n").expect("newline write");
        self.stdin.flush().expect("stdin flush");
        let mut reply = String::new();
        let line = self
            .stdout
            .next()
            .expect("server replies to the frame")
            .expect("utf-8 reply");
        reply.push_str(&line);
        serde_json::from_str(&reply).expect("reply parses")
    }

    /// Sends `tools/call` for `name` and decodes the embedded tool response.
    fn tool(&mut self, name: &str, input: &Value) -> Value {
        let reply = self.call(
            "tools/call",
            &json!({ "name": name, "arguments": { "input": input } }),
        );
        assert!(reply["error"].is_null(), "tools/call error: {reply}");
        let text = reply["result"]["content"][0]["text"]
            .as_str()
            .expect("text content");
        serde_json::from_str(text).expect("embedded tool response")
    }
}

fn spawn() -> Server {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runner/sico-runner/target/debug/sico-runner.exe");
    let mut command = Command::new(env!("CARGO_BIN_EXE_sico-mcp-server"));
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("SICO_CACHE_DIR", temp_dir("cache"));
    if runner.is_file() {
        command.env("SICO_RUNNER", runner);
    }
    let mut child = command.spawn().expect("sico-mcp-server starts");
    let stdin = child.stdin.take().expect("server stdin");
    let stdout = BufReader::new(child.stdout.take().expect("server stdout")).lines();
    Server {
        child,
        stdin,
        stdout,
    }
}

fn temp_dir(tag: &str) -> String {
    let id = SERVER_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "sico-mcp-harness-{tag}-{}-{id}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("temp dir");
    dir.to_str().expect("utf-8 path").to_owned()
}

fn cleanup(dir: &str) {
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn harness_tools_are_listed_with_explicit_grant_declarations() {
    let mut server = spawn();
    let initialize = server.call("initialize", &json!({}));
    assert_eq!(initialize["result"]["serverInfo"]["name"], "sico-ai-tool");
    let list = server.call("tools/list", &json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), sico_mcp_server::TOOL_NAMES.len());
    let by_name = |name: &str| -> &Value {
        tools
            .iter()
            .find(|tool| tool["name"] == json!(name))
            .unwrap_or_else(|| panic!("tool {name} is listed"))
    };
    for frozen in [
        "inspect",
        "validate_fix",
        "plan_execution",
        "summarize_execution",
    ] {
        let schema = &by_name(frozen)["inputSchema"];
        assert_eq!(schema["required"], json!(["input"]));
        assert_eq!(schema["additionalProperties"], json!(false));
    }
    let run_input = &by_name("harness_run")["inputSchema"]["properties"]["input"];
    assert_eq!(run_input["required"], json!(["source", "grants"]));
    assert_eq!(run_input["additionalProperties"], json!(false));
    let grants = &run_input["properties"]["grants"];
    assert_eq!(grants["type"], json!("array"));
    assert!(grants["description"].as_str().is_some());
    let item = &grants["items"];
    assert_eq!(item["additionalProperties"], json!(false));
    for kind in ["fs-read-root", "fs-write-root", "allow-net"] {
        assert!(item["properties"].get(kind).is_some(), "{kind}");
    }
    let check_input = &by_name("harness_check")["inputSchema"]["properties"]["input"];
    assert_eq!(check_input["required"], json!(["source"]));
    assert!(check_input["properties"].get("grants").is_none());
}

#[test]
fn granted_harness_check_reports_clean_and_dirty_scripts() {
    let mut server = spawn();
    let clean = server.tool("harness_check", &json!({ "source": FS_READ_SOURCE }));
    assert_eq!(clean["schema"], "sico.mcp.harness_check.response.v0");
    assert_eq!(clean["ok"], json!(true));
    assert_eq!(clean["clean"], json!(true), "{clean}");
    assert_eq!(clean["exit_code"], json!(0));
    assert_eq!(
        clean["diagnostics"].as_array().expect("diagnostics").len(),
        0,
        "{clean}"
    );

    let broken = server.tool("harness_check", &json!({ "source": BROKEN_SOURCE }));
    assert_eq!(broken["ok"], json!(true), "{broken}");
    assert_eq!(broken["clean"], json!(false), "{broken}");
    assert!(
        !broken["diagnostics"]
            .as_array()
            .expect("diagnostics")
            .is_empty(),
        "{broken}"
    );
}

#[test]
fn granted_harness_run_passes_the_sico_run_summary_through() {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runner/sico-runner/target/debug/sico-runner.exe");
    assert!(
        runner.is_file(),
        "sico-runner is not built ({}); build it with `cargo build -p sico-runner` under \
         runner/sico-runner (or `tools/verify.ps1 -Scope runner`) so this gate-4c test \
         actually executes instead of passing vacuously",
        runner.display()
    );
    let work = temp_dir("run");
    fs::write(Path::new(&work).join("data.txt"), b"payload").expect("data.txt");

    let mut server = spawn();
    let reply = server.call(
        "tools/call",
        &json!({
            "name": "harness_run",
            "arguments": { "input": {
                "source": FS_READ_SOURCE,
                "grants": [ { "fs-read-root": work.as_str() } ],
                "args": ["alpha", "beta"],
            } }
        }),
    );
    assert!(reply["error"].is_null(), "{reply}");
    assert_eq!(reply["result"]["isError"], json!(false), "{reply}");
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    let response: Value = serde_json::from_str(text).expect("run response");
    assert_eq!(response["schema"], "sico.mcp.harness_run.response.v0");
    assert_eq!(response["ok"], json!(true), "{response}");
    assert_eq!(response["exit_code"], json!(0), "{response}");
    let summary = &response["summary"];
    assert_eq!(summary["schema"], "sico.run.summary.v0");
    assert_eq!(summary["profile"], "harness");
    assert_eq!(summary["exit_code"], json!(0));
    assert!(summary["wall_ms"].as_u64().is_some());
    assert!(matches!(summary["cache"].as_str(), Some("hit" | "miss")));
    assert_eq!(summary["stdout"], "payload", "{summary}");
    assert_eq!(summary["stdout_bytes"], 7, "{summary}");
    let grants = summary["grants"].as_array().expect("grants");
    assert_eq!(grants.len(), 1, "{summary}");
    assert_eq!(grants[0]["fs-read-root"], work.as_str(), "{summary}");
    // The diagnostics field is present and empty on a successful run.
    assert_eq!(
        response["diagnostics"].as_array().map(Vec::len),
        Some(0),
        "{response}"
    );
    let echo = server.tool(
        "harness_run",
        &json!({
            "source": ARGS_ECHO_SOURCE,
            "grants": [ { "fs-read-root": work.as_str() } ],
            "args": ["alpha", "beta"],
        }),
    );
    assert_eq!(echo["summary"]["stdout"], "alpha|beta", "{echo}");

    cleanup(&work);
}

#[test]
fn harness_run_without_a_grant_declaration_is_a_typed_refusal() {
    let mut server = spawn();
    let reply = server.call(
        "tools/call",
        &json!({
            "name": "harness_run",
            "arguments": { "input": { "source": FS_READ_SOURCE } }
        }),
    );
    assert!(reply["error"].is_null(), "{reply}");
    assert_eq!(reply["result"]["isError"], json!(true), "{reply}");
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    let response: Value = serde_json::from_str(text).expect("refusal response");
    assert_eq!(response["schema"], "sico.mcp.harness.response.v0");
    assert_eq!(response["ok"], json!(false));
    assert_eq!(response["error"]["code"], "harness_grant_missing");
    assert!(response.get("summary").is_none(), "{response}");

    // A dry-run request is refused the same way: absent grants never compile,
    // let alone execute.
    let dry = server.tool(
        "harness_run",
        &json!({ "source": FS_READ_SOURCE, "dry_run": true }),
    );
    assert_eq!(dry["schema"], "sico.mcp.harness.response.v0");
    assert_eq!(dry["ok"], json!(false));
    assert_eq!(dry["error"]["code"], "harness_grant_missing");
    assert!(dry.get("summary").is_none(), "{dry}");
}

#[test]
fn harness_run_with_an_empty_grant_declaration_is_a_typed_refusal() {
    // Regression (review-m97-r1 P1): `grants: []` deserializes to
    // `Some(vec![])`, which must not slip past the absent-grants guard and
    // execute with no grant flag. It is the same default-deny typed refusal,
    // and nothing is executed (no summary, no exit_code).
    let mut server = spawn();
    let reply = server.call(
        "tools/call",
        &json!({
            "name": "harness_run",
            "arguments": { "input": { "source": FS_READ_SOURCE, "grants": [] } }
        }),
    );
    assert!(reply["error"].is_null(), "{reply}");
    assert_eq!(reply["result"]["isError"], json!(true), "{reply}");
    let text = reply["result"]["content"][0]["text"]
        .as_str()
        .expect("text content");
    let response: Value = serde_json::from_str(text).expect("refusal response");
    assert_eq!(response["schema"], "sico.mcp.harness.response.v0");
    assert_eq!(response["ok"], json!(false));
    assert_eq!(response["error"]["code"], "harness_grant_missing");
    assert!(response.get("summary").is_none(), "{response}");
    assert!(response.get("exit_code").is_none(), "{response}");

    // An empty declaration is equally refused with dry_run: nothing compiles.
    let dry = server.tool(
        "harness_run",
        &json!({ "source": FS_READ_SOURCE, "grants": [], "dry_run": true }),
    );
    assert_eq!(dry["schema"], "sico.mcp.harness.response.v0");
    assert_eq!(dry["ok"], json!(false));
    assert_eq!(dry["error"]["code"], "harness_grant_missing");
    assert!(dry.get("summary").is_none(), "{dry}");
}

#[test]
fn harness_run_surfaces_compiler_diagnostics_without_a_summary() {
    // A frontend failure (missing `end function`) emits sico.diagnostics.v0
    // on stdout and exits non-zero with no summary; the run response must
    // carry the diagnostics so the caller learns why instead of getting
    // `{ok:false, summary:null, stderr:""}`. No runner is needed here: the
    // compile fails before codegen.
    let work = temp_dir("diag");
    let mut server = spawn();
    let broken = server.tool(
        "harness_run",
        &json!({
            "source": BROKEN_SOURCE,
            "grants": [ { "fs-read-root": work.as_str() } ],
        }),
    );
    assert_eq!(broken["schema"], "sico.mcp.harness_run.response.v0");
    assert_eq!(broken["ok"], json!(false), "{broken}");
    assert!(
        broken["exit_code"].as_i64().is_some_and(|code| code != 0),
        "{broken}"
    );
    assert!(broken["summary"].is_null(), "{broken}");
    let diagnostics = broken["diagnostics"].as_array().expect("diagnostics array");
    assert!(!diagnostics.is_empty(), "{broken}");

    cleanup(&work);
}

#[test]
fn harness_dry_run_compiles_a_valid_script_without_executing() {
    // `FS_READ_SOURCE` reads data.txt, which this work dir does not provide: a
    // real run would fail closed with read-denied. A dry-run compiles the
    // script under the harness profile and reports no execution at all.
    let work = temp_dir("dry-run");
    let mut server = spawn();
    let dry = server.tool(
        "harness_run",
        &json!({
            "source": FS_READ_SOURCE,
            "grants": [ { "fs-read-root": work.as_str() } ],
            "dry_run": true,
        }),
    );
    assert_eq!(dry["schema"], "sico.mcp.harness_dry_run.response.v0");
    assert_eq!(dry["ok"], json!(true), "{dry}");
    assert_eq!(dry["executed"], json!(false), "{dry}");
    assert_eq!(dry["compiled"], json!(true), "{dry}");
    assert_eq!(
        dry["diagnostics"].as_array().expect("diagnostics").len(),
        0,
        "{dry}"
    );
    assert!(dry.get("summary").is_none(), "{dry}");
    assert!(dry.get("exit_code").is_none(), "{dry}");

    cleanup(&work);
}

#[test]
fn harness_dry_run_fails_the_profile_gate_for_a_script_with_no_records() {
    // An empty source is clean under `harness_check` (syntax + static
    // semantics only) but fails the script-profile ABI gate, so `compiled`
    // must be false and the profile message must carry the reason.
    let mut server = spawn();
    let dry = server.tool(
        "harness_run",
        &json!({
            "source": "",
            "grants": [ { "fs-read-root": "C:/" } ],
            "dry_run": true,
        }),
    );
    assert_eq!(dry["schema"], "sico.mcp.harness_dry_run.response.v0");
    assert_eq!(dry["ok"], json!(false), "{dry}");
    assert_eq!(dry["executed"], json!(false), "{dry}");
    assert_eq!(dry["compiled"], json!(false), "{dry}");
    let stderr = dry["stderr"].as_str().unwrap_or("");
    assert!(stderr.contains("ScriptInput"), "{dry}");
    assert!(dry.get("summary").is_none(), "{dry}");
    assert!(dry.get("exit_code").is_none(), "{dry}");
}

#[test]
fn harness_inputs_refuse_unknown_fields_and_overflow() {
    let mut server = spawn();

    let unknown = server.tool(
        "harness_check",
        &json!({ "source": FS_READ_SOURCE, "intruder": "value" }),
    );
    assert_eq!(unknown["ok"], json!(false));
    assert_eq!(unknown["error"]["code"], "invalid_input", "{unknown}");

    let big = "x".repeat(2 * 1024 * 1024);
    let oversized = server.tool("harness_check", &json!({ "source": big }));
    assert_eq!(oversized["ok"], json!(false));
    assert_eq!(oversized["error"]["code"], "request_too_large");

    let ambiguous = server.tool(
        "harness_run",
        &json!({ "source": FS_READ_SOURCE, "grants": [
            { "fs-read-root": "a", "fs-write-root": "b" }
        ] }),
    );
    assert_eq!(ambiguous["error"]["code"], "invalid_grant", "{ambiguous}");
    let unknown_grant = server.tool(
        "harness_run",
        &json!({ "source": FS_READ_SOURCE, "grants": [ { "spawn-shell": "cmd.exe" } ] }),
    );
    assert_eq!(
        unknown_grant["error"]["code"], "invalid_input",
        "{unknown_grant}"
    );
    let traversal = server.tool(
        "harness_check",
        &json!({ "source": FS_READ_SOURCE, "name": "..\\..\\win.ini" }),
    );
    assert_eq!(traversal["error"]["code"], "invalid_input", "{traversal}");

    // Windows reserved device names would make the staging write target the
    // device instead of a file (NUL discards the source, so `sico check`
    // reads an empty file and reports a false `clean: true`). Refused as
    // typed `invalid_input`; a name with a dot but no reserved base is fine.
    for reserved in ["NUL", "nul", "NUL.", "com1", "LPT9.txt"] {
        let device = server.tool(
            "harness_check",
            &json!({ "source": BROKEN_SOURCE, "name": reserved }),
        );
        assert_eq!(device["ok"], json!(false), "{device}");
        assert_eq!(
            device["error"]["code"], "invalid_input",
            "{reserved}: {device}"
        );
    }
    let named = server.tool(
        "harness_check",
        &json!({ "source": FS_READ_SOURCE, "name": "check.sico" }),
    );
    assert_eq!(named["ok"], json!(true), "{named}");
}
