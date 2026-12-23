//! `sico-runner`: in-process runner for `sico:script/program@0.1.0` Program
//! Components with the RFC-0029 exit mapping.
//!
//! Usage: `sico-runner [--json] [--grant-ui] [--show-window] [--picker] [--fs-read-root PATH]... [--fs-write-root PATH]... [--allow-net HOST:PORT]... [--allow-endpoint scheme://HOST[:PORT]]... [--allow-env KEY]... [--allow-exec ALIAS=PATH]... [--exec-sha256 ALIAS HEX] [--max-child-procs N] [--child-timeout-ms MS] [--timeout-ms MS] [--http-trust-roots FILE]... [--secret-file FILE] PROGRAM.component.wasm [-- ARGS...]`
//!
//! Guest stdin is the process stdin (bounded, 8 MiB). Guest stdout goes to
//! process stdout; everything else is a machine-readable JSON diagnostic on
//! stderr. The process exit code follows RFC-0029: 0–119 guest values,
//! 122 domain error, 123 cancelled, 124 timeout, 125 resource limit/trap,
//! 126 launch failure, 127 incompatible component, and 121 for CLI/IO
//! failures of the runner itself. Scoped filesystem roots are canonicalized
//! once at startup; without them the fs channel fails closed.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sico_runner::{
    CancelToken, CancellationSource, EnvGrants, FsGrants, HttpPolicy, NetGrants, ObservationError,
    ObservedRun, RunOutcome, Runner, RunnerLimits, ScriptInput, apply_cancel_request,
    register_console_cancellation, ui::UiGrants,
};

const EXIT_TOOL_ERROR: i32 = 121;
const MAX_WATCH_COMPONENT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DEBUG_MAP_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DEBUG_IDENTITY_BYTES: u64 = 1024 * 1024;
const MAX_CANCEL_REQUEST_BYTES: u64 = 4 * 1024;
const WATCH_DEBOUNCE: Duration = Duration::from_millis(100);

/// Hard ceiling for the `--timeout-ms` run budget, in milliseconds (2 hours).
///
/// `limits.timeout` is the guest's **total** wall clock and it is the ceiling
/// every `process@1` child inherits (`min(child timeout_ms, remaining run
/// budget)`, `process_host.rs::validate`). The longest legitimate single
/// harness step measured so far is `tools/verify.ps1 -Scope core` at ~19
/// minutes (1124 s, recorded in `docs/evidence/m27/step-0763-h4-verify-orchestrator-parity.md`
/// §10), so two hours leaves ~6x headroom. Above the ceiling a caller is
/// asking for effectively unbounded wall time, which would defeat the
/// deterministic bounded-resource contract (RFC-0061), so the value is
/// refused typed with a stable message — never silently clamped down.
const MAX_RUN_TIMEOUT_MS: u64 = 2 * 60 * 60 * 1000;

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let mut json = false;
    let mut grant_ui = false;
    let mut grant_clipboard = false;
    let mut show_window = false;
    let mut disable_motion = false;
    let mut dump_frame: Option<std::path::PathBuf> = None;
    let mut grant_picker = false;
    let mut component = None;
    let mut arguments = Vec::new();
    let mut passthrough = false;
    let mut grants = FsGrants::default();
    let mut net = NetGrants::default();
    let mut env = EnvGrants::default();
    // RFC-0061 `--allow-exec` allowlist and per-child bounds (default-deny).
    let mut exec = sico_runner::ExecGrants::default();
    let mut max_child_procs = None;
    let mut child_timeout_ms = None;
    let mut high_integrity = false;
    let mut trusted_host_tools = std::collections::BTreeSet::new();
    let mut trust_root_paths: Vec<PathBuf> = Vec::new();
    let mut secret_file_path: Option<PathBuf> = None;
    let mut cancel_after_ms = None;
    let mut fuel = None;
    let mut run_timeout_ms = None;
    let mut watch = false;
    let mut watch_runs = None;
    let mut watch_poll_ms = 25_u64;
    let mut debug_map_path = None;
    let mut debug_identity_path = None;
    let mut cancel_request_path = None;
    let mut package_paths = Vec::<std::path::PathBuf>::new();
    let mut args = std::env::args().skip(1);
    while let Some(argument) = args.next() {
        if passthrough {
            arguments.push(argument);
        } else if argument == "--" {
            passthrough = true;
        } else if argument == "--json" {
            json = true;
        } else if argument == "--grant-ui" {
            grant_ui = true;
        } else if argument == "--grant-clipboard" {
            grant_clipboard = true;
        } else if argument == "--show-window" {
            show_window = true;
        } else if argument == "--disable-motion" {
            disable_motion = true;
        } else if argument == "--theme" {
            let Some(name) = args.next() else {
                return diagnostic(json, "cli", "--theme requires a value");
            };
            let Some(spec) = sico_ui_renderer_d2d::theme::ThemeSpec::parse(&name) else {
                return diagnostic(
                    json,
                    "cli",
                    &format!(
                        "unknown --theme '{name}'; expected one of: {}",
                        sico_ui_renderer_d2d::theme::SUPPORTED_THEME_NAMES
                    ),
                );
            };
            sico_ui_renderer_d2d::theme::set_active_theme(spec);
        } else if argument == "--dump-frame" {
            let Some(path) = args.next() else {
                return diagnostic(json, "cli", "--dump-frame requires a path");
            };
            dump_frame = Some(std::path::PathBuf::from(path));
        } else if argument == "--picker" {
            grant_picker = true;
        } else if argument == "--watch" {
            watch = true;
        } else if argument == "--watch-runs" {
            let Some(value) = args.next() else {
                return diagnostic(json, "cli", "missing value after --watch-runs");
            };
            match value.parse::<u32>() {
                Ok(runs) if runs > 0 => watch_runs = Some(runs),
                _ => return diagnostic(json, "cli", "--watch-runs expects a positive integer"),
            }
        } else if argument == "--watch-poll-ms" {
            let Some(value) = args.next() else {
                return diagnostic(json, "cli", "missing value after --watch-poll-ms");
            };
            match value.parse::<u64>() {
                Ok(ms) if (5..=1000).contains(&ms) => watch_poll_ms = ms,
                _ => return diagnostic(json, "cli", "--watch-poll-ms expects 5..=1000"),
            }
        } else if argument == "--package" {
            let Some(path) = args.next() else {
                return diagnostic(json, "cli", "missing value after --package");
            };
            package_paths.push(std::path::PathBuf::from(path));
        } else if argument == "--cancel-after-ms" {
            let Some(value) = args.next() else {
                return diagnostic(json, "cli", "missing value after --cancel-after-ms");
            };
            match value.parse::<u64>() {
                Ok(ms) => cancel_after_ms = Some(ms),
                Err(_) => return diagnostic(json, "cli", "--cancel-after-ms expects milliseconds"),
            }
        } else if argument == "--fuel" {
            let Some(value) = args.next() else {
                return diagnostic(json, "cli", "missing value after --fuel");
            };
            match value.parse::<u64>() {
                Ok(value) if value > 0 => fuel = Some(value),
                _ => return diagnostic(json, "cli", "--fuel expects a positive integer"),
            }
        } else if argument == "--timeout-ms" {
            let Some(value) = args.next() else {
                return diagnostic(json, "cli", "missing value after --timeout-ms");
            };
            match value.parse::<u64>() {
                Ok(ms) if ms > 0 && ms <= MAX_RUN_TIMEOUT_MS => {
                    run_timeout_ms = Some(Duration::from_millis(ms));
                }
                Ok(ms) if ms > MAX_RUN_TIMEOUT_MS => {
                    return diagnostic(
                        json,
                        "cli",
                        &format!(
                            "--timeout-ms {ms} exceeds the {MAX_RUN_TIMEOUT_MS} ms ceiling \
                             (the run budget bounds the guest's total wall clock and is never \
                             silently clamped)"
                        ),
                    );
                }
                _ => {
                    return diagnostic(json, "cli", "--timeout-ms expects a positive integer");
                }
            }
        } else if argument == "--debug-map" || argument == "--debug-identity" {
            let map = argument == "--debug-map";
            let Some(path) = args.next() else {
                return diagnostic(json, "cli", &format!("missing path after {argument}"));
            };
            if map {
                debug_map_path = Some(PathBuf::from(path));
            } else {
                debug_identity_path = Some(PathBuf::from(path));
            }
        } else if argument == "--cancel-request-file" {
            let Some(path) = args.next() else {
                return diagnostic(json, "cli", "missing path after --cancel-request-file");
            };
            cancel_request_path = Some(PathBuf::from(path));
        } else if argument == "--allow-net" {
            let Some(endpoint) = args.next() else {
                return diagnostic(json, "cli", "missing endpoint after --allow-net");
            };
            if let Err(error) = net.grant(&endpoint) {
                return diagnostic(json, "cli", &format!("invalid --allow-net: {error}"));
            }
        } else if argument == "--allow-endpoint" {
            let Some(endpoint) = args.next() else {
                return diagnostic(json, "cli", "missing endpoint after --allow-endpoint");
            };
            if let Err(error) = net.grant_secure(&endpoint) {
                return diagnostic(json, "cli", &format!("invalid --allow-endpoint: {error}"));
            }
        } else if argument == "--allow-env" {
            let Some(key) = args.next() else {
                return diagnostic(json, "cli", "missing key after --allow-env");
            };
            if let Err(message) = parse_env_grant(&mut env, &key) {
                return diagnostic(json, "cli", &message);
            }
        } else if argument == "--allow-exec" {
            let Some(spec) = args.next() else {
                return diagnostic(json, "cli", "missing <alias>=<path> after --allow-exec");
            };
            if let Err(message) = parse_exec_grant(&mut exec, &spec) {
                return diagnostic(json, "cli", &message);
            }
        } else if argument == "--exec-sha256" {
            let Some(alias) = args.next() else {
                return diagnostic(json, "cli", "missing alias after --exec-sha256");
            };
            let Some(digest) = args.next() else {
                return diagnostic(json, "cli", "missing digest after --exec-sha256");
            };
            if let Err(error) = exec.pin(&alias, &digest) {
                return diagnostic(
                    json,
                    "cli",
                    &format!("invalid --exec-sha256 '{alias}': {}", error.message()),
                );
            }
        } else if argument == "--max-child-procs" {
            let Some(value) = args.next() else {
                return diagnostic(json, "cli", "missing value after --max-child-procs");
            };
            match value.parse::<usize>() {
                Ok(count) if count > 0 => max_child_procs = Some(count),
                _ => {
                    return diagnostic(json, "cli", "--max-child-procs expects a positive integer");
                }
            }
        } else if argument == "--child-timeout-ms" {
            let Some(value) = args.next() else {
                return diagnostic(json, "cli", "missing value after --child-timeout-ms");
            };
            match value.parse::<u64>() {
                Ok(ms) if ms > 0 => child_timeout_ms = Some(ms),
                _ => {
                    return diagnostic(
                        json,
                        "cli",
                        "--child-timeout-ms expects a positive integer",
                    );
                }
            }
        } else if argument == "--high-integrity" {
            high_integrity = true;
        } else if argument == "--trusted-host-tool" {
            let Some(alias) = args.next() else {
                return diagnostic(json, "cli", "missing alias after --trusted-host-tool");
            };
            trusted_host_tools.insert(alias);
        } else if argument == "--http-trust-roots" {
            let Some(path) = args.next() else {
                return diagnostic(json, "cli", "missing path after --http-trust-roots");
            };
            trust_root_paths.push(PathBuf::from(path));
        } else if argument == "--secret-file" {
            let Some(path) = args.next() else {
                return diagnostic(json, "cli", "missing path after --secret-file");
            };
            secret_file_path = Some(PathBuf::from(path));
        } else if argument == "--fs-read-root" || argument == "--fs-write-root" {
            let read = argument == "--fs-read-root";
            let Some(path) = args.next() else {
                return diagnostic(json, "cli", "missing path after fs root flag");
            };
            let canonical = match std::fs::canonicalize(PathBuf::from(&path)) {
                Ok(path) => path,
                Err(error) => {
                    return diagnostic(
                        json,
                        "cli",
                        &format!("cannot canonicalize fs root {path}: {error}"),
                    );
                }
            };
            if !canonical.is_dir() {
                return diagnostic(json, "cli", &format!("fs root is not a directory: {path}"));
            }
            if read {
                grants.read_roots.push(canonical);
            } else {
                grants.write_roots.push(canonical);
            }
        } else if component.is_none() {
            component = Some(argument);
        } else {
            arguments.push(argument);
        }
    }
    let Some(component) = component else {
        return diagnostic(
            json,
            "cli",
            "usage: sico-runner [--watch] [--json] [--grant-ui] [--show-window] [--disable-motion] [--picker] [--debug-map PATH --debug-identity PATH] [--cancel-request-file PATH] [--fs-read-root PATH]... [--fs-write-root PATH]... [--allow-net HOST:PORT]... [--allow-env KEY]... [--allow-exec ALIAS=PATH]... [--exec-sha256 ALIAS HEX]... [--high-integrity] [--trusted-host-tool ALIAS]... [--max-child-procs N] [--child-timeout-ms MS] [--timeout-ms MS] PROGRAM.component.wasm [-- ARGS...]",
        );
    };
    if !watch && watch_runs.is_some() {
        return diagnostic(json, "cli", "--watch-runs requires --watch");
    }
    if dump_frame.is_some() && show_window {
        return diagnostic(
            json,
            "cli",
            "--dump-frame is headless/offline only; omit --show-window",
        );
    }
    if dump_frame.is_some() && !grant_ui {
        return diagnostic(json, "cli", "--dump-frame requires --grant-ui");
    }
    if debug_map_path.is_some() != debug_identity_path.is_some() {
        return diagnostic(
            json,
            "cli",
            "--debug-map and --debug-identity must be provided together",
        );
    }
    if watch && debug_map_path.is_some() {
        return diagnostic(
            json,
            "cli",
            "watch v0 refuses a fixed debug identity across changing generations",
        );
    }
    // The secret registry is read ONCE, before any prepare (debug or watch):
    // the registered names must reach `env.secret_names` on every run path so
    // the RFC-0037 registry-wins rule is honoured even under `--watch` and
    // `--debug-map` (not only on the plain run path).
    let secret_store = match secret_file_path.as_deref() {
        Some(path) => match load_secret_store(path) {
            Ok((store, names)) => {
                apply_secret_names(&mut env, names);
                Some(std::sync::Arc::new(store))
            }
            Err(error) => return diagnostic(json, "cli", &error),
        },
        None => None,
    };
    let mut packages = Vec::with_capacity(package_paths.len());
    for path in &package_paths {
        let bytes = match read_component(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                return diagnostic(json, "cli", &format!("cannot read package: {error}"));
            }
        };
        let bytes = match decode_package_component(bytes) {
            Ok(bytes) => bytes,
            Err(error) => {
                return diagnostic(json, "cli", &format!("cannot read package: {error}"));
            }
        };
        packages.push(sico_runner::PackageBinary { bytes });
    }
    let component_path = PathBuf::from(component);
    let component = match read_component(&component_path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return diagnostic(json, "cli", &format!("cannot read component: {error}"));
        }
    };
    let mut runner = match Runner::new() {
        Ok(runner) => runner,
        Err(error) => return diagnostic(json, "cli", &format!("engine setup failed: {error}")),
    };
    // RFC-0061 `process@1.2.0`: the allowlisted-subprocess capability is
    // default-deny unless `--allow-exec` was supplied; the per-child bounds
    // default to the frozen constants (`limits.rs`). The capability is probed
    // at prepare time and refused (fail-closed) if containment is unavailable.
    let mut process_config = sico_runner::ProcessHostConfig {
        exec,
        high_integrity,
        trusted_host_tools,
        ..Default::default()
    };
    if let Some(count) = max_child_procs {
        process_config.max_child_procs = count;
    }
    if let Some(ms) = child_timeout_ms {
        process_config.default_timeout_ms = ms;
    }
    // ADR-0021 §D5 & Replan §5: probe nested Job Object / process containment
    // and enforce --exec-sha256 / --trusted-host-tool at runner startup before
    // preparing or executing the component.
    let process_enabled = runner.component_imports_process(&component)
        || max_child_procs.is_some()
        || child_timeout_ms.is_some();
    if let Err(message) = process_config.probe_startup(process_enabled) {
        return diagnostic(json, "process-capability-unavailable", &message);
    }
    runner = runner.with_process_config(process_config);
    // The shipped executable host must wire `ui@1` explicitly. A declared but
    // ungranted or unsupported UI capability, or an unavailable backend, is a
    // typed host diagnostic — never a silent "no window" success.
    match runner.component_ui_import(&component) {
        sico_runner::UiImport::Absent => {}
        sico_runner::UiImport::Unsupported(name) => {
            return diagnostic(
                json,
                "ui-capability-unsupported",
                &format!(
                    "unsupported UI import {name}; supported versions are sico:script/ui@1.0.0, @1.1.0, and @2.0.0"
                ),
            );
        }
        sico_runner::UiImport::Supported if !grant_ui => {
            return diagnostic(
                json,
                "ui-capability-declined",
                "guest declares a supported UI import; pass --grant-ui to grant the window capability",
            );
        }
        sico_runner::UiImport::Supported => {
            let mode = if show_window {
                sico_ui_renderer_d2d::shell::PresentationMode::Interactive
            } else {
                sico_ui_renderer_d2d::shell::PresentationMode::Headless
            };
            let motion = sico_ui_renderer_d2d::shell::MotionConfig {
                motion_enabled: !disable_motion,
            };
            let renderer =
                match sico_runner::ui::D2dUiRenderer::with_presentation_and_motion(mode, motion) {
                    Ok(renderer) => std::sync::Arc::new(renderer),
                    Err(error) => {
                        return diagnostic(
                            json,
                            "ui-backend-unavailable",
                            &format!("native UI backend unavailable: {error:?}"),
                        );
                    }
                };
            runner = runner
                .with_ui_backend(UiGrants { window: true }, renderer)
                .with_clipboard_grant(grant_clipboard);
        }
    }
    if grant_picker {
        runner = match runner.with_native_picker_backend(sico_runner::picker::PickerGrants {
            open: true,
            save: true,
        }) {
            Ok(runner) => runner,
            Err(error) => {
                return diagnostic(
                    json,
                    "picker-backend-unavailable",
                    &format!("native picker backend unavailable: {error:?}"),
                );
            }
        };
    }
    let cancel_bridge = cancel_request_path.map(ClientCancelBridge::start);
    let debug_prepared = if let (Some(map_path), Some(identity_path)) =
        (debug_map_path.as_deref(), debug_identity_path.as_deref())
    {
        let map = match read_bounded(map_path, MAX_DEBUG_MAP_BYTES, "debug map") {
            Ok(bytes) => bytes,
            Err(error) => return diagnostic(json, "cli", &error),
        };
        let identity = match read_bounded(identity_path, MAX_DEBUG_IDENTITY_BYTES, "debug identity")
        {
            Ok(bytes) => bytes,
            Err(error) => return diagnostic(json, "cli", &error),
        };
        match runner.prepare_program_with_debug_packages(
            &component, &map, &identity, &grants, &net, &env, &packages,
        ) {
            Ok(prepared) => Some(prepared),
            Err(outcome) => {
                let observed = ObservedRun::from_outcome(outcome, "run-0", 0)
                    .expect("fixed runner identity is valid");
                return report_observed(json, &observed);
            }
        }
    } else {
        None
    };
    // RFC-0030 mixing rule: each channel is consumed exactly once. When the
    // component imports the streams interface the buffered stdin stays empty
    // and the OS stream belongs to the streaming host calls.
    let streams_component = debug_prepared.as_ref().map_or_else(
        || runner.component_imports_streams(&component),
        sico_runner::PreparedProgram::imports_streams,
    );
    let mut stdin = Vec::new();
    if !streams_component && let Err(error) = std::io::stdin().read_to_end(&mut stdin) {
        return diagnostic(json, "cli", &format!("cannot read stdin: {error}"));
    }
    let input = ScriptInput { arguments, stdin };
    let mut limits = RunnerLimits::default();
    if let Some(fuel) = fuel {
        limits.fuel = fuel;
    }
    if let Some(timeout) = run_timeout_ms {
        // The default (`limits.timeout` = 10 s) is untouched when no
        // `--timeout-ms` is given, so no existing caller changes behaviour.
        limits.timeout = timeout;
    }
    if watch {
        if streams_component {
            return diagnostic(
                json,
                "incompatible",
                "watch v0 refuses streaming stdin; use buffered Script input",
            );
        }
        return watch_program(
            &runner,
            &component_path,
            component,
            &input,
            &grants,
            &net,
            &env,
            &packages,
            json,
            watch_runs,
            Duration::from_millis(watch_poll_ms),
            cancel_after_ms,
            cancel_bridge.as_ref(),
            &limits,
        );
    }
    let cancel = CancelToken::new();
    let _console = match register_console_cancellation(&cancel) {
        Ok(guard) => guard,
        Err(error) => return diagnostic(json, "cli", &format!("signal bridge failed: {error}")),
    };
    if let Some(bridge) = &cancel_bridge {
        bridge.publish(&cancel, "run-0", 0);
    }
    if let Some(ms) = cancel_after_ms {
        let token = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            let _ = token.request(CancellationSource::Timer);
        });
    }
    if let Some(prepared) = debug_prepared {
        return match prepared.run_observed(&input, &limits, &cancel, "run-0", 0) {
            Ok(observed) => report_observed(json, &observed),
            Err(ObservationError::Input(violation)) => diagnostic(
                json,
                "resource-limit.input",
                &format!("input bound violated: {violation:?}"),
            ),
            Err(ObservationError::Contract(error)) => {
                diagnostic(json, "internal-invariant", &error.to_string())
            }
        };
    }
    let http_policy = match build_http_policy(&trust_root_paths, secret_store) {
        Ok(policy) => policy,
        Err(error) => return diagnostic(json, "cli", &error),
    };
    let outcome = match runner.run_program_with_policy_and_packages(
        &component,
        &input,
        &limits,
        &cancel,
        &grants,
        &net,
        &http_policy,
        &env,
        &packages,
    ) {
        Ok(outcome) => outcome,
        Err(violation) => {
            return diagnostic(
                json,
                "resource-limit.input",
                &format!("input bound violated: {violation:?}"),
            );
        }
    };
    if let Some(frame_path) = dump_frame {
        if outcome.exit_code() != 0 {
            return report(json, &outcome);
        }
        let (width, height, pixels) = match runner.read_presented_ui_frame() {
            Ok(frame) => frame,
            Err(error) => {
                return diagnostic(
                    json,
                    "ui-frame-unavailable",
                    &format!("failed to read presented UI frame: {error:?}"),
                );
            }
        };
        let mut bytes = Vec::with_capacity(8 + pixels.len());
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&pixels);
        if let Err(error) = std::fs::write(&frame_path, &bytes) {
            return diagnostic(
                json,
                "ui-frame-write-failed",
                &format!(
                    "failed to write frame dump '{}': {error}",
                    frame_path.display()
                ),
            );
        }
    }
    report(json, &outcome)
}

#[allow(clippy::too_many_arguments)]
fn watch_program(
    runner: &Runner,
    path: &Path,
    initial: Vec<u8>,
    input: &ScriptInput,
    grants: &FsGrants,
    net: &NetGrants,
    env: &EnvGrants,
    packages: &[sico_runner::PackageBinary],
    json: bool,
    max_runs: Option<u32>,
    poll: Duration,
    cancel_after_ms: Option<u64>,
    cancel_bridge: Option<&ClientCancelBridge>,
    limits: &RunnerLimits,
) -> i32 {
    let session_cancel = CancelToken::new();
    let _console = match register_console_cancellation(&session_cancel) {
        Ok(guard) => guard,
        Err(error) => return diagnostic(json, "cli", &format!("signal bridge failed: {error}")),
    };
    if let Some(bridge) = cancel_bridge {
        bridge.publish(&session_cancel, "watch", 1);
    }
    let mut prepared =
        match runner.prepare_program_with_net_packages(&initial, grants, net, env, packages) {
            Ok(prepared) => prepared,
            Err(outcome) => return report(json, &outcome),
        };
    let mut accepted = initial;
    let mut pending: Option<(Vec<u8>, Instant)> = None;
    let mut generation = 1_u32;
    let mut last_exit = run_watch_generation(
        &prepared,
        input,
        limits,
        json,
        generation,
        cancel_after_ms,
        cancel_bridge,
    );
    if let Some(bridge) = cancel_bridge {
        bridge.publish(&session_cancel, "watch", generation.into());
    }
    if session_cancel.is_cancelled() {
        return last_exit;
    }
    if max_runs.is_some_and(|runs| generation >= runs) {
        return last_exit;
    }

    loop {
        std::thread::sleep(poll);
        if session_cancel.is_cancelled() {
            return i32::from(RunOutcome::Cancelled.exit_code());
        }
        let Ok(candidate) = read_component(path) else {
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
        let (candidate, _) = pending.take().expect("stable pending generation");
        accepted.clone_from(&candidate);
        match runner.prepare_program_with_net_packages(&candidate, grants, net, env, packages) {
            Ok(next) => prepared = next,
            Err(outcome) => {
                watch_event("generation-rejected", generation + 1, outcome.exit_code());
                continue;
            }
        }
        generation += 1;
        last_exit = run_watch_generation(
            &prepared,
            input,
            limits,
            json,
            generation,
            cancel_after_ms,
            cancel_bridge,
        );
        if let Some(bridge) = cancel_bridge {
            bridge.publish(&session_cancel, "watch", generation.into());
        }
        if session_cancel.is_cancelled() {
            return last_exit;
        }
        if max_runs.is_some_and(|runs| generation >= runs) {
            return last_exit;
        }
    }
}

fn run_watch_generation(
    prepared: &sico_runner::PreparedProgram,
    input: &ScriptInput,
    limits: &RunnerLimits,
    json: bool,
    generation: u32,
    cancel_after_ms: Option<u64>,
    cancel_bridge: Option<&ClientCancelBridge>,
) -> i32 {
    let cancel = CancelToken::new();
    let _console = match register_console_cancellation(&cancel) {
        Ok(guard) => guard,
        Err(error) => return diagnostic(json, "cli", &format!("signal bridge failed: {error}")),
    };
    if let Some(bridge) = cancel_bridge {
        bridge.publish(&cancel, "watch", generation.into());
    }
    if let Some(ms) = cancel_after_ms {
        let token = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            let _ = token.request(CancellationSource::Timer);
        });
    }
    let outcome = prepared
        .run(input, limits, &cancel)
        .unwrap_or(RunOutcome::MemoryLimit);
    let exit = report(json, &outcome);
    watch_event("run-complete", generation, outcome.exit_code());
    exit
}

fn watch_event(event: &str, generation: u32, exit: u8) {
    let _ = writeln!(
        std::io::stderr().lock(),
        "{}",
        serde_json::json!({
            "schema": "sico.runner.watch.v0",
            "event": event,
            "pid": std::process::id(),
            "generation": generation,
            "exit": exit,
        })
    );
}

#[derive(Clone)]
struct CancelTarget {
    token: CancelToken,
    run_id: String,
    generation_id: u64,
}

struct ClientCancelBridge {
    target: Arc<Mutex<Option<CancelTarget>>>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl ClientCancelBridge {
    fn start(path: PathBuf) -> Self {
        let target = Arc::new(Mutex::new(None::<CancelTarget>));
        let stop = Arc::new(AtomicBool::new(false));
        let worker_target = target.clone();
        let worker_stop = stop.clone();
        let worker = std::thread::spawn(move || {
            let mut last = None;
            while !worker_stop.load(Ordering::Acquire) {
                // Read only while a target is published: a request file that
                // exists before the first generation registers must still be
                // applied once that generation arrives, so pre-publish reads
                // must not consume it into `last`.
                if let Some(target) = worker_target
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .clone()
                    && let Ok(bytes) =
                        read_bounded(&path, MAX_CANCEL_REQUEST_BYTES, "cancel request")
                    && last.as_deref() != Some(bytes.as_slice())
                {
                    last = Some(bytes.clone());
                    let _ = apply_cancel_request(
                        &target.token,
                        &bytes,
                        &target.run_id,
                        target.generation_id,
                    );
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        Self {
            target,
            stop,
            worker: Some(worker),
        }
    }

    fn publish(&self, token: &CancelToken, run_id: &str, generation_id: u64) {
        *self
            .target
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(CancelTarget {
            token: token.clone(),
            run_id: run_id.to_owned(),
            generation_id,
        });
    }
}

impl Drop for ClientCancelBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn decode_package_component(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if bytes.starts_with(b"SAPP") {
        return sico_package::verify(&bytes)
            .map(|package| package.component)
            .map_err(|error| format!("invalid SAPP package: {error}"));
    }
    Ok(bytes)
}

fn read_component(path: &Path) -> std::io::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_WATCH_COMPONENT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_WATCH_COMPONENT_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "component exceeds the 64 MiB watch bound",
        ));
    }
    Ok(bytes)
}

fn read_bounded(path: &Path, maximum: u64, label: &str) -> Result<Vec<u8>, String> {
    let file =
        std::fs::File::open(path).map_err(|error| format!("cannot open {label}: {error}"))?;
    let mut bytes = Vec::new();
    file.take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {label}: {error}"))?;
    if bytes.len() as u64 > maximum {
        return Err(format!("{label} exceeds its {maximum}-byte bound"));
    }
    Ok(bytes)
}

fn report_observed(json: bool, observed: &ObservedRun) -> i32 {
    let Some(fault) = observed.fault.as_ref() else {
        return report(json, &observed.outcome);
    };
    if json {
        match sico_observability::canonical_json(fault) {
            Ok(bytes) => {
                let mut stderr = std::io::stderr().lock();
                let _ = stderr.write_all(&bytes);
                let _ = stderr.write_all(b"\n");
            }
            Err(error) => {
                return diagnostic(
                    true,
                    "internal-invariant",
                    &format!("cannot serialize Runtime fault: {error}"),
                );
            }
        }
    } else {
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(
            stderr,
            "{} [{}]: {}",
            fault.class, fault.code, fault.message
        );
        if let Some(provider) = &fault.provider_id {
            let _ = writeln!(stderr, "  provider: {provider}");
        }
        for (index, frame) in fault.frames.iter().enumerate() {
            if let Some(source) = &frame.source {
                let _ = writeln!(
                    stderr,
                    "  #{index} {} at {}:{}..{}{}",
                    frame.function_id,
                    source.document_id,
                    source.start,
                    source.end,
                    if frame.generated { " [generated]" } else { "" }
                );
            } else {
                let _ = writeln!(
                    stderr,
                    "  #{index} {} [{}]",
                    frame.function_id,
                    frame
                        .unavailable_reason
                        .as_deref()
                        .unwrap_or("source-unavailable")
                );
            }
        }
    }
    i32::from(observed.outcome.exit_code())
}

fn report(_json: bool, outcome: &RunOutcome) -> i32 {
    if let RunOutcome::Output(output) = outcome {
        let mut stdout = std::io::stdout().lock();
        let mut stderr = std::io::stderr().lock();
        let _ = stdout.write_all(&output.stdout);
        let _ = stdout.flush();
        let _ = stderr.write_all(&output.stderr);
        let _ = stderr.flush();
    } else {
        let class = outcome.class();
        let detail = serde_json::to_string(&serde_json::json!({
            "schema": "sico.runner.outcome.v0",
            "class": class,
            "exit": outcome.exit_code(),
            "detail": format!("{outcome:?}"),
        }))
        .expect("outcome JSON serialization cannot fail");
        let _ = writeln!(std::io::stderr().lock(), "{detail}");
    }
    i32::from(outcome.exit_code())
}

fn diagnostic(json: bool, class: &str, message: &str) -> i32 {
    let _ = json;
    let _ = writeln!(
        std::io::stderr().lock(),
        "{}",
        serde_json::json!({
            "schema": "sico.runner.outcome.v0",
            "class": class,
            "exit": EXIT_TOOL_ERROR,
            "detail": message,
        })
    );
    EXIT_TOOL_ERROR
}

const MAX_TRUST_ROOTS_BYTES: u64 = 1024 * 1024;
const MAX_SECRET_FILE_BYTES: u64 = 64 * 1024;

/// Reads `--secret-file` once and builds the Host secret registry (values
/// enter via a file, never argv, and never reach the guest). Returns the
/// registry and the registered secret names; the names must reach
/// `EnvGrants::secret_names` before any program prepare so that a key that is
/// both `--allow-env`-granted and a Host-owned secret is still `denied` by the
/// env provider (RFC-0037 registry wins, RFC-0062 §Semantics item 3) — on
/// every run path, including `--watch` and `--debug-map`.
fn load_secret_store(
    path: &Path,
) -> Result<(sico_http_provider::secrets::SecretStore, Vec<String>), String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("--secret-file {}: {error}", path.display()))?;
    if bytes.len() as u64 > MAX_SECRET_FILE_BYTES {
        return Err("--secret-file exceeds 64 KiB".to_owned());
    }
    #[derive(serde::Deserialize)]
    struct SecretEntry {
        name: String,
        value: String,
        /// Binding identity: `scheme|host|port` (for example
        /// `https+private|localhost|8443`).
        endpoint: String,
        /// Header the Host injects (bearer/basic/header policy follows
        /// the provider's frozen header-only model).
        header: String,
    }
    let entries: Vec<SecretEntry> =
        serde_json::from_slice(&bytes).map_err(|error| format!("--secret-file: {error}"))?;
    let mut store = sico_http_provider::secrets::SecretStore::new();
    let mut names = Vec::with_capacity(entries.len());
    for entry in entries {
        store.insert(&entry.name, &entry.value);
        store.authorize(sico_http_provider::secrets::SecretBinding {
            name: entry.name.clone(),
            endpoint: entry.endpoint,
            policy: sico_http_provider::secrets::InjectionPolicy::Header { name: entry.header },
        });
        names.push(entry.name);
    }
    Ok((store, names))
}

/// Wires the registered secret names into the env grants (RFC-0037 registry
/// wins). Split out so the `run()` wiring is exercised directly by the bin
/// unit test and, across `run()`, by the spawn-level corpus test
/// `run_wires_registered_secret_names_before_any_prepare`, which drives the
/// shipped binary and fails if this call is removed from `run()`.
fn apply_secret_names(env: &mut EnvGrants, names: Vec<String>) {
    env.secret_names.extend(names);
}

/// Builds the HTTP 0.2.0 policy from Host-provided inputs: pinned PEM trust
/// roots and an opaque secret registry (loaded once by [`load_secret_store`]
/// before any prepare).
fn build_http_policy(
    trust_roots: &[PathBuf],
    secret_store: Option<std::sync::Arc<sico_http_provider::secrets::SecretStore>>,
) -> Result<HttpPolicy, String> {
    let mut pem = Vec::new();
    for path in trust_roots {
        let bytes = std::fs::read(path)
            .map_err(|error| format!("--http-trust-roots {}: {error}", path.display()))?;
        if pem.len() as u64 + bytes.len() as u64 > MAX_TRUST_ROOTS_BYTES {
            return Err("--http-trust-roots bundle exceeds 1 MiB".to_owned());
        }
        pem.extend_from_slice(&bytes);
    }
    let mut policy = HttpPolicy::with_trust_roots(pem);
    if let Some(store) = secret_store {
        policy = policy.with_secrets(store);
    }
    Ok(policy)
}

/// Parses one `--allow-env KEY` grant into `env` (RFC-0062). Accepts a bare
/// key name only — `KEY=VALUE` is a typed refusal, never a value assignment;
/// the grant is exact, case-sensitive, and refuses wildcard/spelling that
/// the provider cannot honour. The refusal message names the offending key
/// so the operator sees which flag argument was bad; the provider's own
/// `message()` class string stays key/value-free (ADR-0021 D8 holds for the
/// provider surface, and CLI stderr is operator-facing).
///
/// A `KEY=VALUE` argument names only the part before the `=` separator — the
/// value is a potential secret and must never reach stderr, so the message
/// either names the bare key part or says the argument contains `=`.
fn parse_env_grant(env: &mut EnvGrants, key: &str) -> Result<(), String> {
    env.grant(key).map_err(|error| {
        if key.contains('=') {
            let shown = key.split('=').next().unwrap_or("");
            if shown.is_empty() {
                return "invalid --allow-env: argument contains '=' (bare key name only, never a value)"
                    .to_owned();
            }
            return format!("invalid --allow-env '{shown}': {}", error.message());
        }
        format!("invalid --allow-env '{key}': {}", error.message())
    })
}

/// Parses one `--allow-exec <alias>=<path>` grant into `exec` (RFC-0061
/// §Grant surface). The alias is a grant lookup, never a path: an empty
/// alias, a separator-bearing alias, a directory or a reparse-point path are
/// typed CLI refusals that name the offending argument so the operator sees
/// which flag argument was bad (CLI stderr is operator-facing; the provider
/// surface keeps its value-free class strings).
fn parse_exec_grant(exec: &mut sico_runner::ExecGrants, spec: &str) -> Result<(), String> {
    let (alias, path) = spec
        .split_once('=')
        .ok_or_else(|| format!("invalid --allow-exec '{spec}': expected <alias>=<path>"))?;
    exec.grant(alias, path).map_err(|error| {
        format!(
            "invalid --allow-exec '{alias}' -> '{path}': {}",
            error.message()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_reader_extracts_verified_sapp_component() {
        let component = b"\0asm\x01\0\0\0".to_vec();
        let package = sico_package::build_unsigned(sico_package::BuildInput {
            app_id: "dev.sico.runner-package-test".to_owned(),
            app_version: "0.1.0".to_owned(),
            component: component.clone(),
            resources: Vec::new(),
            source_effects: Vec::new(),
            capabilities: Vec::new(),
            limits: sico_package::RuntimeLimits::default(),
        })
        .expect("build unsigned package fixture");
        assert_eq!(
            decode_package_component(package).expect("verified SAPP package"),
            component
        );
    }

    #[test]
    fn bare_key_grants_and_is_case_exact() {
        let mut env = EnvGrants::default();
        assert!(parse_env_grant(&mut env, "PATH").is_ok());
        assert!(parse_env_grant(&mut env, "HOME").is_ok());
        // No case folding, no dedup of spellings: `path` is a distinct name.
        assert!(parse_env_grant(&mut env, "path").is_ok());
    }

    #[test]
    fn key_equals_value_is_never_accepted() {
        let mut env = EnvGrants::default();
        let error = parse_env_grant(&mut env, "PATH=secret").unwrap_err();
        // The key part is named; the value (a potential secret) is never echoed.
        assert!(
            error.contains("PATH") && !error.contains("secret"),
            "must name the key part and never echo the value, got {error}"
        );
        assert!(
            error.contains("not a grantable"),
            "typed class, got {error}"
        );
        // A leading `=` names nothing and says the argument contains `=`.
        let bare = parse_env_grant(&mut env, "=secret").unwrap_err();
        assert!(
            bare.contains("argument contains '='") && !bare.contains("secret"),
            "leading '=' must name nothing and never echo the value, got {bare}"
        );
    }

    #[test]
    fn refusals_are_typed_and_name_the_key() {
        let mut env = EnvGrants::default();
        let empty = parse_env_grant(&mut env, "").unwrap_err();
        assert!(empty.contains("empty"), "empty key, got {empty}");

        assert!(parse_env_grant(&mut env, "PATH").is_ok());
        let dup = parse_env_grant(&mut env, "PATH").unwrap_err();
        assert!(
            dup.contains("PATH") && dup.contains("already granted"),
            "duplicate, got {dup}"
        );

        let lang = parse_env_grant(&mut env, "LANG").unwrap_err();
        assert!(
            lang.contains("LANG") && lang.contains("not a grantable"),
            "forbidden locale key, got {lang}"
        );
        let lc = parse_env_grant(&mut env, "LC_ALL").unwrap_err();
        assert!(
            lc.contains("LC_ALL") && lc.contains("not a grantable"),
            "forbidden LC_ key, got {lc}"
        );
        // Case variants of a forbidden key are refused too (Windows host
        // lookups fold case, so `lang` would read the host `LANG`).
        for variant in [
            "lang", "Lang", "lAnG", "lc_all", "Lc_All", "tz", "TZ", "language",
        ] {
            let refused = parse_env_grant(&mut env, variant).unwrap_err();
            assert!(
                refused.contains(variant) && refused.contains("not a grantable"),
                "case variant {variant:?} must be refused, got {refused}"
            );
        }
    }

    #[test]
    fn limit_plus_one_is_a_typed_refusal() {
        let mut env = EnvGrants::default();
        for i in 0..sico_runner::MAX_ENV_LIST_KEYS {
            let key = format!("K{i}");
            assert!(parse_env_grant(&mut env, &key).is_ok(), "grant {i}");
        }
        let error = parse_env_grant(&mut env, "OVERFLOW").unwrap_err();
        assert!(
            error.contains("OVERFLOW") && error.contains("bound exceeded"),
            "limit+1, got {error}"
        );
    }

    #[test]
    fn secret_file_names_are_wired_into_env_grants() {
        let payload = r#"[{"name":"SECRET_KEY","value":"v","endpoint":"https+private|localhost|8443","header":"authorization"}]"#;
        let path =
            std::env::temp_dir().join(format!("sico-secret-wire-{}.json", std::process::id()));
        std::fs::write(&path, payload).expect("writes the temp secret file");
        // The names come out of the single read and reach `env.secret_names`
        // before any prepare (the `run()` early step extends exactly this).
        let (store, names) = load_secret_store(&path).expect("the secret file loads");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            names,
            vec!["SECRET_KEY".to_owned()],
            "the registered secret name is returned by the load"
        );
        let mut env = EnvGrants::default();
        apply_secret_names(&mut env, names);
        assert_eq!(
            env.secret_names,
            vec!["SECRET_KEY".to_owned()],
            "the run() wiring reaches env.secret_names"
        );
        // A name that is BOTH allowlisted and a registered Host secret: the
        // registry must win, so the grant still lands but the read is denied.
        env.grant("SECRET_KEY")
            .expect("the secret name still grants");
        // The case-fold of the secret check itself is guarded by the corpus
        // case `case_variant_of_registered_secret_is_denied` at the provider
        // level (`is_secret` is lib-private, so it is not called here).
        let policy =
            build_http_policy(&[], Some(std::sync::Arc::new(store))).expect("the policy builds");
        assert!(policy.secrets.is_some(), "the secret registry is attached");
    }
}
