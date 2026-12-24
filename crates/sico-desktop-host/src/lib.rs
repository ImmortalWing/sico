//! Windows-first native Desktop Host entrypoint.

#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use clap::{Arg, ArgAction, ArgMatches, Command as ClapCommand};
use serde::Serialize;
use sico_host_core::{
    HostError, HostStore, InstallOptions, InstalledRevision, OpenedPackage, PermissionChoice,
    PermissionOutcome, PermissionPrompt, PermissionSession, PermissionStore, RenderPlan, UiModel,
    capability_fingerprint,
};
use sico_package::{PackageError, TrustPolicy, TrustStatus, authorize, sha256_hex, verify_trusted};
use sico_runtime::{
    HostLimits, prepare_storage, requires_ui_runner, resolve_ui_runner,
    run_authorized_package_with_arguments,
};

mod platform;
pub use platform::{
    EvidenceLevel, PlatformContract, PlatformKind, SAPP_EXTENSION, SAPP_MEDIA_TYPE, SAPP_UTI,
    contracts as platform_contracts, linux_desktop_entry, linux_mime_package, linux_mimeapps_list,
    macos_info_plist, write_artifacts as write_platform_artifacts,
};

pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_ERROR: i32 = 2;

pub fn run<I, T>(args: I, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let matches = match command().try_get_matches_from(args) {
        Ok(matches) => matches,
        Err(error) => {
            let _ = write!(stderr, "{error}");
            return error.exit_code();
        }
    };
    match matches.subcommand() {
        Some(("install", matches)) => install_command(matches, stdout, stderr),
        Some(("open", matches)) => open_command(matches, stdout, stderr),
        Some(("uninstall", matches)) => uninstall_command(matches, stdout, stderr),
        Some(("association-plan", matches)) => association_plan_command(matches, stdout, stderr),
        Some(("association-apply", matches)) => association_apply_command(matches, stderr),
        Some(("association-remove", _)) => association_remove_command(stderr),
        Some(("platform-artifacts", matches)) => {
            platform_artifacts_command(matches, stdout, stderr)
        }
        Some(("ui-preview", matches)) => ui_preview_command(matches, stdout, stderr),
        _ => EXIT_ERROR,
    }
}

fn command() -> ClapCommand {
    ClapCommand::new("sico-desktop-host")
        .about("Install and open verified Sico .sapp applications")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            ClapCommand::new("install")
                .arg(Arg::new("package").required(true))
                .arg(store_arg())
                .arg(trusted_key_arg())
                .arg(
                    Arg::new("allow-downgrade")
                        .long("allow-downgrade")
                        .action(ArgAction::SetTrue),
                ),
        )
        .subcommand(open_subcommand())
        .subcommand(
            ClapCommand::new("uninstall")
                .arg(Arg::new("app-identity").required(true))
                .arg(store_arg()),
        )
        .subcommand(
            ClapCommand::new("association-plan")
                .arg(Arg::new("executable").long("executable").required(true)),
        )
        .subcommand(
            ClapCommand::new("association-apply")
                .arg(Arg::new("executable").long("executable").required(true)),
        )
        .subcommand(ClapCommand::new("association-remove"))
        .subcommand(
            ClapCommand::new("platform-artifacts")
                .arg(Arg::new("output").long("output").required(true))
                .arg(Arg::new("executable").long("executable").required(true)),
        )
        .subcommand(
            ClapCommand::new("ui-preview")
                .arg(Arg::new("model").required(true))
                .arg(
                    Arg::new("validate-only")
                        .long("validate-only")
                        .action(ArgAction::SetTrue),
                ),
        )
}

fn open_subcommand() -> ClapCommand {
    ClapCommand::new("open")
        .arg(Arg::new("package").required(true))
        .arg(store_arg())
        .arg(trusted_key_arg())
        .arg(Arg::new("runtime").long("runtime").value_name("WASMTIME"))
        .arg(
            Arg::new("grant")
                .long("grant")
                .action(ArgAction::Append)
                .value_name("CAPABILITY"),
        )
        .arg(Arg::new("permission").long("permission").value_parser([
            "deny",
            "allow-once",
            "allow-persistent",
        ]))
}

fn store_arg() -> Arg {
    Arg::new("store").long("store").value_name("DIRECTORY")
}

fn trusted_key_arg() -> Arg {
    Arg::new("trusted-key")
        .long("trusted-key")
        .value_name("PUBLIC_KEY_FILE")
}

fn install_command(matches: &ArgMatches, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let result = (|| -> Result<_, Box<dyn std::error::Error>> {
        let store = HostStore::open(path_arg(matches, "store"))?;
        let keys = BTreeSet::from([read_key(path_arg(matches, "trusted-key"))?]);
        Ok(store.install_path(
            path_arg(matches, "package"),
            &keys,
            InstallOptions {
                allow_downgrade: matches.get_flag("allow-downgrade"),
            },
        )?)
    })();
    match result {
        Ok(installed) => {
            let output = serde_json::to_string(&installed).expect("installed metadata serializes");
            if writeln!(stdout, "{output}").is_ok() {
                EXIT_SUCCESS
            } else {
                EXIT_ERROR
            }
        }
        Err(error) => fail(stderr, &error),
    }
}

fn open_command(matches: &ArgMatches, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    match prepare_open(matches) {
        Ok((opened, storage, runtime)) => {
            // A granted `script.ui` capability runs under the in-process Script
            // runner (`sico-runner --grant-ui`); Wasmtime cannot serve the
            // `sico:script/ui@1.0.0` host imports, and a missing runner stays a
            // typed refusal rather than a silent wasmtime fallback.
            let limits = if requires_ui_runner(&opened.package) {
                HostLimits {
                    timeout_ms: 0,
                    ..HostLimits::default()
                }
            } else {
                HostLimits::default()
            };
            let output = run_authorized_package_with_arguments(
                &runtime,
                &opened.package,
                storage.as_ref(),
                &limits,
                &[],
            );
            match output {
                Ok(output) => {
                    if stdout.write_all(&output.stdout).is_err()
                        || stderr.write_all(&output.stderr).is_err()
                    {
                        return EXIT_ERROR;
                    }
                    if output.status.success() {
                        EXIT_SUCCESS
                    } else {
                        let _ = writeln!(stderr, "Desktop guest terminated: {:?}", output.fault);
                        EXIT_ERROR
                    }
                }
                Err(error) => fail(stderr, &error),
            }
        }
        Err(error) => fail(stderr, &error),
    }
}

type PreparedOpen = (
    sico_host_core::OpenedPackage,
    Option<sico_runtime::AppStorage>,
    OsString,
);

fn prepare_open(matches: &ArgMatches) -> Result<PreparedOpen, Box<dyn std::error::Error>> {
    // `--permission deny` is an explicit denial that no persisted
    // allow-persistent decision may override: fail closed before any
    // install/open or persisted-decision fallback runs.
    if matches.get_one::<String>("permission").map(String::as_str) == Some("deny") {
        return Err("permission denied".into());
    }
    let store = HostStore::open(&resolve_store(matches))
        .map_err(|error| format!("host store open failed: {error}"))?;
    let keys = resolve_trust(matches, store.root())
        .map_err(|error| format!("trust resolution failed: {error}"))?;
    let installed = store
        .install_path(
            path_arg(matches, "package"),
            &keys,
            InstallOptions::default(),
        )
        .map_err(|error| format!("package install failed: {error}"))?;
    let grants: BTreeSet<String> = matches
        .get_many::<String>("grant")
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let (opened, already_prompted) =
        open_with_persisted_decisions(matches, &store, &installed, &keys, &grants)
            .map_err(|error| format!("package open failed: {error}"))?;
    if !already_prompted {
        apply_permissions(matches, &store, &opened)
            .map_err(|error| format!("permission apply failed: {error}"))?;
    }
    let limits = HostLimits::default();
    let storage = if opened
        .package
        .granted_capabilities
        .contains("storage.read-write")
    {
        Some(prepare_storage(
            &store.root().join("storage"),
            &opened.package,
            limits.storage_bytes,
        )?)
    } else {
        None
    };
    // A `script.ui` package runs under the in-process Script runner; the
    // Wasmtime runtime is never resolved for it, so a machine without
    // Wasmtime can still open a UI application (STEP-0713).
    let runtime = if requires_ui_runner(&opened.package) {
        resolve_ui_runner()?
    } else {
        resolve_runtime(matches)?
    };
    Ok((opened, storage, runtime))
}

/// Opens the installed revision with the explicit `--grant` set, falling back
/// to the app's persisted allow-persistent decisions when those grants do not
/// cover the package's requested capabilities.
///
/// The persisted fallback is what lets an already-authorized UI application
/// open from a bare double-click (no `--grant` flags) without an implicit
/// auto-grant: the decision was made by the user in a previous run and is
/// bound to the package's capability fingerprint.
fn open_with_persisted_decisions(
    matches: &ArgMatches,
    store: &HostStore,
    installed: &InstalledRevision,
    keys: &BTreeSet<[u8; 32]>,
    grants: &BTreeSet<String>,
) -> Result<(OpenedPackage, bool), Box<dyn std::error::Error>> {
    match store.open_installed(
        &installed.app_identity,
        &installed.revision_digest,
        keys,
        grants,
    ) {
        Ok(opened) => Ok((opened, false)),
        Err(HostError::Package(PackageError::HostDenied(_))) => {
            let persisted = persisted_decisions(store, installed, keys)?;
            let mut merged = grants.clone();
            merged.extend(persisted);
            match store.open_installed(
                &installed.app_identity,
                &installed.revision_digest,
                keys,
                &merged,
            ) {
                Ok(opened) => Ok((opened, false)),
                Err(HostError::Package(PackageError::HostDenied(_))) if grants.is_empty() => {
                    // Bare double-click with no `--grant` and no prior persisted
                    // decision: prompt the user for the package's full requested
                    // capabilities right here instead of failing before
                    // `apply_permissions` is ever reached.
                    let full = full_request_opened(store, installed, keys)?;
                    apply_permissions(matches, store, &full)?;
                    Ok((full, true))
                }
                Err(error) => Err(error.into()),
            }
        }
        Err(error) => Err(error.into()),
    }
}

/// Reads the app's persisted allow-persistent capability decisions.
fn persisted_decisions(
    store: &HostStore,
    installed: &InstalledRevision,
    keys: &BTreeSet<[u8; 32]>,
) -> Result<BTreeSet<String>, Box<dyn std::error::Error>> {
    let permissions = PermissionStore::open(store.root())?;
    let opened = full_request_opened(store, installed, keys)?;
    match permissions.resolve(&opened, &PermissionSession::default())? {
        PermissionOutcome::Granted(granted) => Ok(granted),
        PermissionOutcome::Denied(_) | PermissionOutcome::PromptRequired(_) => Ok(BTreeSet::new()),
    }
}

/// Builds the authorized package for the app's full requested capability set,
/// which is what the persisted permission record is bound to.
fn full_request_opened(
    store: &HostStore,
    installed: &InstalledRevision,
    keys: &BTreeSet<[u8; 32]>,
) -> Result<OpenedPackage, Box<dyn std::error::Error>> {
    let package_path = store
        .root()
        .join("apps")
        .join(&installed.app_identity)
        .join("revisions")
        .join(&installed.revision_digest)
        .join("app.sapp");
    let bytes = fs::read(&package_path)?;
    let trusted = verify_trusted(&bytes, &TrustPolicy::RequireDevelopment(keys.clone()))?;
    let requested: BTreeSet<String> = trusted
        .package
        .manifest
        .capabilities
        .iter()
        .cloned()
        .collect();
    let package = authorize(trusted, &requested)?;
    Ok(OpenedPackage {
        metadata: installed.clone(),
        package_path,
        package,
    })
}

/// Resolves the on-disk host store, defaulting to a per-user location so a
/// double-clicked `.sapp` needs no `--store`. `SICO_HOST_STORE` overrides.
fn resolve_store(matches: &ArgMatches) -> PathBuf {
    if let Some(store) = matches.get_one::<String>("store") {
        return PathBuf::from(store);
    }
    if let Ok(store) = std::env::var("SICO_HOST_STORE") {
        return PathBuf::from(store);
    }
    default_host_store()
}

#[cfg(windows)]
fn default_host_store() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from);
    local.join("Sico").join("host-store")
}

#[cfg(not(windows))]
fn default_host_store() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".local")
        .join("share")
        .join("sico")
        .join("host-store")
}

/// Resolves the Wasmtime executable, defaulting to the same lookup order as
/// `sico-app run` (`SICO_WASMTIME` -> SDK-bundled -> `PATH`) so a double-click
/// needs no `--runtime`. An explicit `--runtime` still wins.
///
/// The SDK layout bundles the runtime at `<install-root>/runtime/wasmtime.exe`
/// while the host exe lives at `<install-root>/bin/sico-desktop-host.exe`, so
/// the bundled runtime is resolved relative to the running executable first
/// (which also honors a custom `-InstallDirectory`), then the default per-user
/// install root.
fn resolve_runtime(matches: &ArgMatches) -> Result<OsString, Box<dyn std::error::Error>> {
    if let Some(runtime) = matches.get_one::<String>("runtime") {
        return Ok(runtime.clone().into());
    }
    if let Some(runtime) = std::env::var_os("SICO_WASMTIME") {
        return Ok(runtime);
    }
    #[cfg(windows)]
    {
        if let Ok(exe) = std::env::current_exe()
            && let Some(root) = exe.parent().and_then(Path::parent)
        {
            for relative in [["runtime", "wasmtime.exe"], ["bin", "wasmtime.exe"]] {
                let bundled = root.join(relative.iter().collect::<PathBuf>());
                if bundled.is_file() {
                    return Ok(bundled.into_os_string());
                }
            }
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            for relative in [
                ["Programs", "Sico", "runtime", "wasmtime.exe"],
                ["Programs", "Sico", "bin", "wasmtime.exe"],
            ] {
                let bundled = relative.iter().collect::<PathBuf>();
                let bundled = PathBuf::from(&local).join(bundled);
                if bundled.is_file() {
                    return Ok(bundled.into_os_string());
                }
            }
        }
    }
    Err("no Wasmtime runtime found; pass --runtime or set SICO_WASMTIME".into())
}

/// Resolves the set of trusted development signing keys.
///
/// An explicit `--trusted-key` is used verbatim. Without it, the package is
/// signature-checked (structure verified, no key trusted yet) and — for a valid
/// signature from a not-yet-trusted signer — the user is asked to trust that
/// signer before anything is installed. The dialog offers to trust an already
/// verified signer; it never bypasses signature verification. Unsigned or
/// malformed packages are refused without a dialog.
const TRUSTED_SIGNERS_FILE: &str = "trusted-signers.json";

fn load_trusted_signers(store_root: &Path) -> Result<BTreeSet<String>, Box<dyn std::error::Error>> {
    let path = store_root.join(TRUSTED_SIGNERS_FILE);
    if !path.exists() {
        return Ok(BTreeSet::new());
    }
    let bytes = fs::read(&path)?;
    let list: Vec<String> = serde_json::from_slice(&bytes)?;
    let mut keys = BTreeSet::new();
    for entry in list {
        let _ = decode_hex_32(&entry)?;
        keys.insert(entry.to_ascii_lowercase());
    }
    Ok(keys)
}

fn save_trusted_signer(
    store_root: &Path,
    public_key_hex: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut keys = load_trusted_signers(store_root)?;
    keys.insert(public_key_hex.to_ascii_lowercase());
    let encoded = serde_json::to_vec_pretty(&keys.into_iter().collect::<Vec<_>>())?;
    fs::create_dir_all(store_root)?;
    let path = store_root.join(TRUSTED_SIGNERS_FILE);
    let tmp = store_root.join(format!("{TRUSTED_SIGNERS_FILE}.{}.tmp", std::process::id()));
    fs::write(&tmp, encoded)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn resolve_trust(
    matches: &ArgMatches,
    store_root: &Path,
) -> Result<BTreeSet<[u8; 32]>, Box<dyn std::error::Error>> {
    if let Some(key) = matches.get_one::<String>("trusted-key") {
        return Ok(BTreeSet::from([read_key(Path::new(key))?]));
    }
    let bytes = fs::read(path_arg(matches, "package"))?;
    let verified = verify_trusted(&bytes, &TrustPolicy::AllowUnsignedDevelopment)?;
    let public_key = match &verified.trust {
        TrustStatus::Development { public_key } => decode_hex_32(public_key)?,
        TrustStatus::UnsignedDevelopment => {
            return Err("unsigned packages cannot be opened without --trusted-key".into());
        }
    };
    let signer_hex = hex_lower(&public_key);
    let trusted = load_trusted_signers(store_root)?;
    if trusted.contains(&signer_hex) {
        return Ok(BTreeSet::from([public_key]));
    }
    let prompt = pre_install_prompt(&verified, &public_key, &sha256_hex(&bytes));
    let choice = match matches.get_one::<String>("permission") {
        Some(choice) => parse_choice(choice)?,
        None => native_permission_dialog(&prompt)?,
    };
    if choice == PermissionChoice::Deny {
        return Err("package signer was not trusted".into());
    }
    if choice == PermissionChoice::AllowPersistent {
        save_trusted_signer(store_root, &signer_hex)?;
    }
    Ok(BTreeSet::from([public_key]))
}

fn decode_hex_32(text: &str) -> Result<[u8; 32], Box<dyn std::error::Error>> {
    let mut key = [0_u8; 32];
    let decoded = hex_decode(text)?;
    if decoded.len() != key.len() {
        return Err("signer public key is not 32 bytes".into());
    }
    key.copy_from_slice(&decoded);
    Ok(key)
}

fn hex_decode(text: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("signer public key is not valid hex".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).map_err(Into::into))
        .collect()
}

/// Builds the pre-install permission prompt shown when a double-clicked
/// package carries a valid signature from a not-yet-trusted signer.
fn pre_install_prompt(
    verified: &sico_package::TrustedPackage,
    public_key: &[u8; 32],
    package_digest: &str,
) -> PermissionPrompt {
    let capabilities: BTreeSet<String> = verified
        .package
        .manifest
        .capabilities
        .iter()
        .cloned()
        .collect();
    PermissionPrompt {
        schema: "sico.desktop.permission-prompt.v0".to_owned(),
        app_id: verified.package.manifest.app.id.clone(),
        app_version: verified.package.manifest.app.version.clone(),
        signer_fingerprint: hex_lower(public_key),
        package_digest: package_digest.to_owned(),
        capability_fingerprint: capability_fingerprint(&capabilities),
        capabilities: capabilities.into_iter().collect(),
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(output, "{byte:02x}").expect("writing to String cannot fail");
    }
    output
}

fn apply_permissions(
    matches: &ArgMatches,
    store: &HostStore,
    opened: &sico_host_core::OpenedPackage,
) -> Result<(), Box<dyn std::error::Error>> {
    let permissions = PermissionStore::open(store.root())?;
    let mut session = PermissionSession::default();
    if matches!(
        permissions.resolve(opened, &session)?,
        PermissionOutcome::Granted(_)
    ) {
        return Ok(());
    }
    let prompt = PermissionStore::prompt(opened);
    let choice = match matches.get_one::<String>("permission") {
        Some(choice) => parse_choice(choice)?,
        None => native_permission_dialog(&prompt)?,
    };
    let decisions: BTreeMap<_, _> = prompt
        .capabilities
        .iter()
        .map(|capability| (capability.clone(), choice))
        .collect();
    match permissions.apply(opened, &decisions, &mut session)? {
        PermissionOutcome::Granted(_) => Ok(()),
        PermissionOutcome::Denied(_) | PermissionOutcome::PromptRequired(_) => {
            Err("permission denied".into())
        }
    }
}

fn parse_choice(choice: &str) -> Result<PermissionChoice, Box<dyn std::error::Error>> {
    match choice {
        "deny" => Ok(PermissionChoice::Deny),
        "allow-once" => Ok(PermissionChoice::AllowOnce),
        "allow-persistent" => Ok(PermissionChoice::AllowPersistent),
        _ => Err("unknown permission choice".into()),
    }
}

fn uninstall_command(matches: &ArgMatches, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let result = (|| -> Result<_, Box<dyn std::error::Error>> {
        let store = HostStore::open(path_arg(matches, "store"))?;
        let app_identity = string_arg(matches, "app-identity");
        let removed = store.uninstall(app_identity)?;
        PermissionStore::open(store.root())?.remove_app(app_identity)?;
        Ok(removed)
    })();
    match result {
        Ok(removed) => {
            if writeln!(stdout, "removed={removed}").is_ok() {
                EXIT_SUCCESS
            } else {
                EXIT_ERROR
            }
        }
        Err(error) => fail(stderr, &error),
    }
}

fn association_plan_command(
    matches: &ArgMatches,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    match windows_association_plan(path_arg(matches, "executable")) {
        Ok(plan) => {
            let output = serde_json::to_string_pretty(&plan).expect("association plan serializes");
            if writeln!(stdout, "{output}").is_ok() {
                EXIT_SUCCESS
            } else {
                EXIT_ERROR
            }
        }
        Err(error) => fail(stderr, &error),
    }
}

fn association_apply_command(matches: &ArgMatches, stderr: &mut dyn Write) -> i32 {
    match windows_association_plan(path_arg(matches, "executable"))
        .and_then(|plan| apply_windows_association(&plan))
    {
        Ok(()) => EXIT_SUCCESS,
        Err(error) => fail(stderr, &error),
    }
}

fn association_remove_command(stderr: &mut dyn Write) -> i32 {
    match remove_windows_association() {
        Ok(()) => EXIT_SUCCESS,
        Err(error) => fail(stderr, &error),
    }
}

fn platform_artifacts_command(
    matches: &ArgMatches,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    match write_platform_artifacts(path_arg(matches, "output"), path_arg(matches, "executable")) {
        Ok(()) => {
            if writeln!(stdout, "platform-artifacts=windows,macos,linux").is_ok() {
                EXIT_SUCCESS
            } else {
                EXIT_ERROR
            }
        }
        Err(error) => fail(stderr, &error),
    }
}

fn ui_preview_command(matches: &ArgMatches, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    let result = (|| {
        let bytes = fs::read(path_arg(matches, "model"))?;
        let model: UiModel = serde_json::from_slice(&bytes)?;
        let plan = model.validate()?;
        if !matches.get_flag("validate-only") {
            show_native_ui_preview(&plan)?;
        }
        Ok::<_, Box<dyn std::error::Error>>(plan.nodes.len())
    })();
    match result {
        Ok(nodes) => {
            if writeln!(stdout, "validated-ui-nodes={nodes}").is_ok() {
                EXIT_SUCCESS
            } else {
                EXIT_ERROR
            }
        }
        Err(error) => fail(stderr, &error),
    }
}

fn path_arg<'a>(matches: &'a ArgMatches, name: &str) -> &'a Path {
    Path::new(string_arg(matches, name))
}

fn string_arg<'a>(matches: &'a ArgMatches, name: &str) -> &'a str {
    matches.get_one::<String>(name).unwrap()
}

fn read_key(path: &Path) -> Result<[u8; 32], Box<dyn std::error::Error>> {
    let text = fs::read_to_string(path)?;
    let text = text.trim();
    if text.len() != 64
        || !text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err("trusted key must contain 64 lowercase hex characters".into());
    }
    let mut key = [0_u8; 32];
    for (index, output) in key.iter_mut().enumerate() {
        *output = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)?;
    }
    Ok(key)
}

fn fail(stderr: &mut dyn Write, error: &dyn std::fmt::Display) -> i32 {
    let _ = writeln!(stderr, "sico-desktop-host: {error}");
    EXIT_ERROR
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RegistryOperation {
    pub key: String,
    pub name: String,
    pub value: String,
}

/// Default Windows file icon shared by `.sico` source/packaged artifacts and
/// `.sapp` packages that do not define a custom icon.
pub const DEFAULT_FILE_ICON: &str = "sico-file.ico";

// Explorer's executable lookup rejects verbatim paths returned by canonicalize.
#[cfg(windows)]
fn shell_path(canonical: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let text = canonical
        .to_str()
        .ok_or("invalid Unicode in association path")?;
    let path = if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{share}"))
    } else {
        PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text))
    };
    if !path.is_absolute() || path.canonicalize()? != canonical {
        return Err("association path cannot be represented for Explorer".into());
    }
    Ok(path)
}

/// Creates the exact per-user Windows registry write plan for `.sapp` and
/// `.sico`.
///
/// # Errors
///
/// Rejects missing, non-canonical or non-`.exe` executable paths.
pub fn windows_association_plan(
    executable: &Path,
) -> Result<Vec<RegistryOperation>, Box<dyn std::error::Error>> {
    let executable = executable.canonicalize()?;
    #[cfg(windows)]
    let executable = shell_path(&executable)?;
    if executable.extension() != Some(OsStr::new("exe")) {
        return Err("association executable must be an .exe".into());
    }
    let quoted = format!("\"{}\" open \"%1\"", executable.display());
    let icon = executable.with_file_name(DEFAULT_FILE_ICON);
    let icon_value = icon.display().to_string();
    let exe_name = executable
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("sico-desktop-host.exe");
    let supported_types_key =
        format!(r"HKCU\Software\Classes\Applications\{exe_name}\SupportedTypes");
    Ok(vec![
        operation(
            r"HKCU\Software\Classes\.sapp\OpenWithProgids",
            "Sico.Sapp",
            "",
        ),
        operation(
            r"HKCU\Software\Classes\Sico.Sapp",
            "",
            "Sico Application Package",
        ),
        operation(
            r"HKCU\Software\Classes\Sico.Sapp\DefaultIcon",
            "",
            &icon_value,
        ),
        operation(
            r"HKCU\Software\Classes\Sico.Sapp\shell\open\command",
            "",
            &quoted,
        ),
        operation(&supported_types_key, ".sapp", ""),
        operation(r"HKCU\Software\Classes\.sico", "", "Sico.Source"),
        operation(r"HKCU\Software\Classes\Sico.Source", "", "Sico Source File"),
        operation(
            r"HKCU\Software\Classes\Sico.Source\DefaultIcon",
            "",
            &icon_value,
        ),
    ])
}

fn operation(key: &str, name: &str, value: &str) -> RegistryOperation {
    RegistryOperation {
        key: key.to_owned(),
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

#[cfg(windows)]
fn apply_windows_association(
    operations: &[RegistryOperation],
) -> Result<(), Box<dyn std::error::Error>> {
    for operation in operations {
        let mut command = Command::new("reg.exe");
        command.args(["add", &operation.key, "/f"]);
        if operation.name.is_empty() {
            command.arg("/ve");
        } else {
            command.args(["/v", &operation.name]);
        }
        let status = command
            .args(["/d", &operation.value])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err("Windows association registration failed".into());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn apply_windows_association(
    _operations: &[RegistryOperation],
) -> Result<(), Box<dyn std::error::Error>> {
    Err("Windows association adapter is unavailable".into())
}

#[cfg(windows)]
fn remove_windows_association() -> Result<(), Box<dyn std::error::Error>> {
    for key in [
        r"HKCU\Software\Classes\Sico.Sapp",
        r"HKCU\Software\Classes\Sico.Source",
        r"HKCU\Software\Classes\.sico",
        r"HKCU\Software\Classes\Applications\sico-desktop-host.exe",
        r"HKCU\Software\Classes\Applications\sico-desktop-launcher.exe",
    ] {
        let _ = Command::new("reg.exe")
            .args(["delete", key, "/f"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn remove_windows_association() -> Result<(), Box<dyn std::error::Error>> {
    Err("Windows association adapter is unavailable".into())
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn apply_no_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(windows)]
fn native_permission_dialog(
    prompt: &sico_host_core::PermissionPrompt,
) -> Result<PermissionChoice, Box<dyn std::error::Error>> {
    if let Ok(choice) = std::env::var("SICO_TEST_PERMISSION_CHOICE") {
        return parse_choice(&choice);
    }
    let data = sico_ui_renderer_d2d::dialog::PermissionPromptData {
        app_id: prompt.app_id.clone(),
        app_version: prompt.app_version.clone(),
        signer_fingerprint: prompt.signer_fingerprint.clone(),
        package_digest: prompt.package_digest.clone(),
        capabilities: prompt.capabilities.clone(),
    };
    let decision = sico_ui_renderer_d2d::dialog::show_permission_dialog(
        &data,
        sico_ui_renderer_d2d::theme::ThemeSpec::default(),
    )?;
    match decision {
        sico_ui_renderer_d2d::dialog::PermissionDialogDecision::AllowOnce => {
            Ok(PermissionChoice::AllowOnce)
        }
        sico_ui_renderer_d2d::dialog::PermissionDialogDecision::AllowPersistent => {
            Ok(PermissionChoice::AllowPersistent)
        }
        sico_ui_renderer_d2d::dialog::PermissionDialogDecision::Deny => Ok(PermissionChoice::Deny),
    }
}

#[cfg(not(windows))]
fn native_permission_dialog(
    _prompt: &sico_host_core::PermissionPrompt,
) -> Result<PermissionChoice, Box<dyn std::error::Error>> {
    if let Ok(choice) = std::env::var("SICO_TEST_PERMISSION_CHOICE") {
        return parse_choice(&choice);
    }
    Err("native permission dialog is unavailable".into())
}

#[cfg(windows)]
fn show_native_ui_preview(plan: &RenderPlan) -> Result<(), Box<dyn std::error::Error>> {
    let text = plan
        .nodes
        .iter()
        .filter_map(|node| node.escaped_text.as_deref())
        .collect::<Vec<_>>()
        .join("\r\n");
    let mut command = Command::new("powershell.exe");
    apply_no_window(&mut command);
    let status = command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-Command",
            UI_PREVIEW_SCRIPT,
        ])
        .env("SICO_UI_TEXT", text)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err("native UI preview failed".into())
    }
}

/// Shows a native error dialog without flashing a console window or launching
/// PowerShell.
///
/// Falls back to stderr when native dialogs are unavailable (non-Windows) or
/// fail to display.
pub fn show_native_error_dialog(message: &str) {
    let bounded = sico_ui_renderer_d2d::dialog::bound_dialog_message(
        message,
        sico_ui_renderer_d2d::dialog::MAX_DIALOG_MESSAGE_BYTES,
    );
    if sico_ui_renderer_d2d::dialog::show_error_dialog("Sico Application Error", &bounded).is_err()
    {
        eprintln!("sico-desktop-launcher: {message}");
    }
}

#[cfg(not(windows))]
fn show_native_ui_preview(_plan: &RenderPlan) -> Result<(), Box<dyn std::error::Error>> {
    Err("native UI preview is unavailable".into())
}

#[cfg(windows)]
const UI_PREVIEW_SCRIPT: &str = r"
Add-Type -AssemblyName System.Windows.Forms
$form = New-Object System.Windows.Forms.Form; $form.Text = 'Sico App'; $form.Width = 640; $form.Height = 420
$label = New-Object System.Windows.Forms.Label; $label.SetBounds(24,24,570,320); $label.Text = $env:SICO_UI_TEXT
$form.Controls.Add($label); [void]$form.ShowDialog(); exit 0
";
