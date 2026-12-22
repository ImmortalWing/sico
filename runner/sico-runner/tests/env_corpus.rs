//! M27 gate 3 corpus: RFC-0062 `env@1.2.0` positive + hostile security
//! corpus against the real host provider on the real host OS.
//!
//! The runner's host side is exercised directly through the typed
//! [`sico_runner::EnvHostProvider`] surface (the exact functions `link_env`
//! wires into the WIT ABI), against a real host environment. Every refusal is
//! pinned by its typed code — never by "the call failed". The guest-visible
//! end-to-end proof uses a directly-encoded Program Component (the same
//! technique as the `http@0.2.0` runner fixtures, since the compiler frontend
//! has no `sico.env` source binding; STEP-0731 did map the `sico-package`
//! `sico:script/env@1.2.0` -> `env.read` arm, but no `.sico` source can emit
//! that import yet), run through the real runner with a real `EnvGrants`
//! allowlist.

use sico_runner::{
    CancelToken, EnvClockState, EnvError, EnvGrantError, EnvGrants, EnvHostProvider, EnvOs,
    FsGrants, HttpPolicy, MAX_ENV_KEY_BYTES, MAX_ENV_VALUE_BYTES, NetGrants, Runner, RunnerLimits,
    ScriptInput,
};
use wasm_encoder::{
    BlockType, CodeSection, ComponentBuilder, ComponentExportKind, ComponentTypeRef,
    ComponentValType, ConstExpr, EntityType, ExportKind, ExportSection, Function, FunctionSection,
    GlobalSection, GlobalType, ImportSection, InstanceType, Instruction, MemArg, MemorySection,
    MemoryType, Module, ModuleArg, PrimitiveValType, TypeBounds, TypeSection, ValType,
};

const PROVIDER: EnvHostProvider = EnvHostProvider;

/// A deterministic host lookup: a fixed map plus a "not present" fallback, so
/// the corpus never depends on the host's real environment. The injected
/// lookup returns the same `VarError` shapes `std::env::var` does.
fn fixed_lookup(
    entries: &[(&str, &str)],
    non_utf8: &[&str],
) -> impl Fn(&str) -> Result<std::ffi::OsString, std::env::VarError> + use<> {
    let entries: Vec<(String, String)> = entries
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let non_utf8: Vec<String> = non_utf8.iter().map(|s| (*s).to_owned()).collect();
    move |key| {
        if let Some((_, value)) = entries.iter().find(|(k, _)| k == key) {
            return Ok(std::ffi::OsString::from(value));
        }
        if non_utf8.iter().any(|k| k == key) {
            #[cfg(windows)]
            {
                use std::os::windows::ffi::OsStringExt;
                // A lone high surrogate: `into_string()` fails -> NotUnicode.
                return Ok(std::ffi::OsString::from_wide(&[0xD800, 0x0041]));
            }
            #[cfg(not(windows))]
            {
                use std::os::unix::ffi::OsStringExt;
                return Ok(std::ffi::OsString::from_vec(vec![0xFF, 0xFE]));
            }
        }
        Err(std::env::VarError::NotPresent)
    }
}

fn grants_with(keys: &[&str]) -> EnvGrants {
    let mut grants = EnvGrants::default();
    for key in keys {
        grants.grant(key).expect("test grant parses");
    }
    grants
}

#[test]
fn grant_refusals_are_typed_and_never_store() {
    let mut grants = EnvGrants::default();

    // Empty key.
    assert_eq!(grants.grant(""), Err(EnvGrantError::Empty));
    // KEY=VALUE is not a key name (the key/value separator is not grantable).
    assert_eq!(grants.grant("FOO=bar"), Err(EnvGrantError::Unknown));
    // Wildcard/glob metacharacters are not grantable names.
    assert_eq!(grants.grant("*"), Err(EnvGrantError::Unknown));
    assert_eq!(grants.grant("FOO*"), Err(EnvGrantError::Unknown));
    // NUL byte.
    assert_eq!(grants.grant("FOO\0BAR"), Err(EnvGrantError::Unknown));
    // Locale/timezone/language keys are never grantable (no leakage).
    assert_eq!(grants.grant("LC_ALL"), Err(EnvGrantError::Unknown));
    assert_eq!(grants.grant("LANG"), Err(EnvGrantError::Unknown));
    assert_eq!(grants.grant("LANGUAGE"), Err(EnvGrantError::Unknown));
    assert_eq!(grants.grant("TZ"), Err(EnvGrantError::Unknown));

    // A valid grant stores exactly one key, sorted.
    grants.grant("BETA").expect("valid grant");
    assert_eq!(grants.keys, vec!["BETA".to_owned()]);

    // Duplicate is a typed refusal, never a silent merge.
    assert_eq!(grants.grant("BETA"), Err(EnvGrantError::Duplicate));
    assert_eq!(grants.keys.len(), 1);

    // A key over the bound is refused as unknown (non-grantable shape).
    let over: String = "A".repeat(MAX_ENV_KEY_BYTES + 1);
    assert_eq!(grants.grant(&over), Err(EnvGrantError::Unknown));
}

#[test]
fn allowlist_bound_limit_plus_one_is_a_typed_refusal() {
    let mut grants = EnvGrants::default();
    for index in 0..sico_runner::MAX_ENV_LIST_KEYS {
        let key = format!("K{index:04}");
        grants.grant(&key).expect("grant under the bound");
    }
    assert_eq!(grants.keys.len(), sico_runner::MAX_ENV_LIST_KEYS);
    // The limit+1-th grant is a typed refusal, never a silent drop.
    assert_eq!(grants.grant("OVERFLOW"), Err(EnvGrantError::Limit));
    assert_eq!(grants.keys.len(), sico_runner::MAX_ENV_LIST_KEYS);
}

#[test]
fn ungranted_key_is_denied() {
    let grants = grants_with(&["RUSTUP_TOOLCHAIN"]);
    // An ungranted key is a capability gap, not "unset".
    assert_eq!(PROVIDER.get(&grants, "DATABASE_URL"), Err(EnvError::Denied));
    // The empty allowlist fails closed for every value read.
    let empty = EnvGrants::default();
    assert_eq!(
        PROVIDER.get(&empty, "RUSTUP_TOOLCHAIN"),
        Err(EnvError::Denied)
    );
}

#[test]
fn wildcard_attempt_is_denied_not_expanded() {
    let grants = grants_with(&["RUSTUP_TOOLCHAIN"]);
    // No prefix or wildcard matching exists: a wildcard key is an ungranted
    // key, and it is `denied`, never expanded into the allowlist.
    assert_eq!(PROVIDER.get(&grants, "RUSTUP_*"), Err(EnvError::Denied));
    assert_eq!(PROVIDER.get(&grants, "*"), Err(EnvError::Denied));
    assert_eq!(
        PROVIDER.get(&grants, "RUSTUP_TOOLCHAIN_EXTRA"),
        Err(EnvError::Denied)
    );
}

#[test]
fn case_sensitivity_is_exact() {
    let grants = grants_with(&["FOO"]);
    let lookup = fixed_lookup(&[("FOO", "value-foo")], &[]);
    // Exact match reads the value.
    assert_eq!(
        PROVIDER
            .get_from(&grants, "FOO", |k| lookup(k))
            .expect("exact case reads"),
        Some("value-foo".to_owned())
    );
    // A different case is a different (ungranted) key: `denied`, not `none`.
    assert_eq!(
        PROVIDER.get_from(&grants, "foo", |k| lookup(k)),
        Err(EnvError::Denied)
    );
    assert_eq!(
        PROVIDER.get_from(&grants, "Foo", |k| lookup(k)),
        Err(EnvError::Denied)
    );
}

#[test]
fn granted_unset_is_none_not_denied() {
    let grants = grants_with(&["CI"]);
    let lookup = fixed_lookup(&[], &[]);
    assert_eq!(PROVIDER.get_from(&grants, "CI", |k| lookup(k)), Ok(None));
}

#[test]
fn granted_set_is_some() {
    let grants = grants_with(&["SICO_ENV_CORPUS_SET"]);
    let lookup = fixed_lookup(&[("SICO_ENV_CORPUS_SET", "hello-world")], &[]);
    assert_eq!(
        PROVIDER
            .get_from(&grants, "SICO_ENV_CORPUS_SET", |k| lookup(k))
            .expect("granted key reads"),
        Some("hello-world".to_owned())
    );
}

#[test]
fn empty_key_is_invalid_input() {
    let grants = grants_with(&["FOO"]);
    assert_eq!(PROVIDER.get(&grants, ""), Err(EnvError::InvalidInput));
}

#[test]
fn key_over_bound_is_invalid_input() {
    let grants = grants_with(&["FOO"]);
    let over: String = "A".repeat(MAX_ENV_KEY_BYTES + 1);
    assert_eq!(PROVIDER.get(&grants, &over), Err(EnvError::InvalidInput));
    // The bound itself is a valid (if ungranted) key length: `denied`.
    let at_bound: String = "A".repeat(MAX_ENV_KEY_BYTES);
    assert_eq!(PROVIDER.get(&grants, &at_bound), Err(EnvError::Denied));
}

#[test]
fn value_over_bound_is_resource_limit_never_truncated() {
    let grants = grants_with(&["BIG"]);
    let big = "x".repeat(MAX_ENV_VALUE_BYTES + 1);
    let lookup = fixed_lookup(&[("BIG", &big)], &[]);
    assert_eq!(
        PROVIDER.get_from(&grants, "BIG", |k| lookup(k)),
        Err(EnvError::ResourceLimit)
    );
    // The bound itself is allowed (no truncation at exactly the bound).
    let at_bound = "x".repeat(MAX_ENV_VALUE_BYTES);
    let lookup = fixed_lookup(&[("BIG", &at_bound)], &[]);
    assert_eq!(
        PROVIDER
            .get_from(&grants, "BIG", |k| lookup(k))
            .expect("at-bound value reads")
            .map(|v| v.len()),
        Some(MAX_ENV_VALUE_BYTES)
    );
}

#[test]
fn non_utf8_value_is_none_with_no_alias() {
    let grants = grants_with(&["BAD"]);
    // A non-UTF-8 host value is `none`, never a lossy replacement that could
    // alias two values.
    let lookup = fixed_lookup(&[], &["BAD"]);
    assert_eq!(PROVIDER.get_from(&grants, "BAD", |k| lookup(k)), Ok(None));
}

#[test]
fn secret_registry_wins_over_allowlist() {
    let mut grants = grants_with(&["SECRET_KEY"]);
    grants.secret_names.push("SECRET_KEY".to_owned());
    // A registered Host-owned secret is `denied` even when allowlisted, so
    // the value never materializes into guest-visible memory.
    assert_eq!(PROVIDER.get(&grants, "SECRET_KEY"), Err(EnvError::Denied));
}

#[test]
fn empty_allowlist_list_keys_is_empty_and_never_ambient() {
    let empty = EnvGrants::default();
    assert!(PROVIDER.list_keys(&empty).is_empty());
    // A granted set is returned sorted and never contains an ungranted key.
    let grants = grants_with(&["ZZZ", "AAA", "MMM"]);
    assert_eq!(PROVIDER.list_keys(&grants), vec!["AAA", "MMM", "ZZZ"]);
}

#[test]
fn secret_names_are_granted_names_but_value_read_still_denies() {
    let mut grants = grants_with(&["VISIBLE", "SECRET"]);
    grants.secret_names.push("SECRET".to_owned());
    // `list-keys` is a name enumeration, not a value read: RFC-0062 §list-keys
    // returns the granted (allowlisted) set sorted, and the invariant is only
    // "never an ungranted key" (never ambient). A name that is allowlisted and
    // also a registered secret is still a granted name, so it is reported.
    assert_eq!(PROVIDER.list_keys(&grants), vec!["SECRET", "VISIBLE"]);
    // The secret registry still wins for the *value* read: `get` on the same
    // name is `denied`, so the secret value never materializes.
    assert_eq!(PROVIDER.get(&grants, "SECRET"), Err(EnvError::Denied));
}

#[test]
fn case_variant_of_registered_secret_is_denied() {
    // The host's own `std::env::var` lookup folds case on Windows by Unicode,
    // not by ASCII, so an exact or ASCII-only `secret == key` comparison would
    // let a case-variant grant read the real secret value instead of `denied`.
    // Folding is the safe direction: it only ever over-rejects (and Unicode
    // folding is the only faithful match for the host lookup). All spellings
    // below must deny.
    let mut variant = grants_with(&["secret_key"]);
    variant.secret_names.push("SECRET_KEY".to_owned());
    assert_eq!(
        PROVIDER.get(&variant, "secret_key"),
        Err(EnvError::Denied),
        "the lower-case grant of a registered secret denies"
    );
    assert_eq!(
        PROVIDER.get(&variant, "Secret_Key"),
        Err(EnvError::Denied),
        "a mixed-case spelling denies too"
    );
    // And the exact spelling still denies, as before the folding.
    let mut exact = grants_with(&["SECRET_KEY"]);
    exact.secret_names.push("SECRET_KEY".to_owned());
    assert_eq!(
        PROVIDER.get(&exact, "SECRET_KEY"),
        Err(EnvError::Denied),
        "the exact spelling still denies"
    );
    // Non-ASCII case variant: the Windows lookup folds Unicode, not just
    // ASCII, so `töken` against a registered `TÖKEN` must also deny.
    let mut non_ascii = grants_with(&["töken"]);
    non_ascii.secret_names.push("TÖKEN".to_owned());
    assert_eq!(
        PROVIDER.get(&non_ascii, "töken"),
        Err(EnvError::Denied),
        "the lower-case non-ASCII grant of a registered secret denies"
    );
    assert_eq!(
        PROVIDER.get(&non_ascii, "TÖKEN"),
        Err(EnvError::Denied),
        "the exact non-ASCII spelling denies too"
    );
}

#[test]
fn platform_tag_matches_compiled_target_and_is_frozen() {
    let tag = PROVIDER.platform();
    // The required host: Windows x64. `unknown` would fail the closed-set
    // classification on a host the runner cannot name.
    assert_eq!(tag.os, EnvOs::Windows);
    assert_eq!(
        tag.cpu,
        sico_runner::EnvArch::X86_64,
        "the runner's compiled target is x86-64 on the required host"
    );
    // Frozen once per prepared generation: repeated reads return the same tag.
    let again = PROVIDER.platform();
    assert_eq!(tag, again);
}

#[test]
fn clock_is_monotonic_and_elapsed_starts_at_zero() {
    let clock = EnvClockState::new();
    let first = PROVIDER.now_monotonic_ms(&clock);
    assert_eq!(PROVIDER.elapsed_ms(&clock), 0, "elapsed starts at 0");
    let mut previous = first;
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        let current = PROVIDER.now_monotonic_ms(&clock);
        assert!(
            current >= previous,
            "now-monotonic-ms must never go backward"
        );
        previous = current;
    }
    let elapsed = PROVIDER.elapsed_ms(&clock);
    assert!(elapsed > 0, "elapsed increases after observable progress");
    assert!(
        PROVIDER.now_monotonic_ms(&clock) >= previous,
        "now-monotonic-ms stays monotonic across elapsed reads"
    );
}

#[test]
fn refusal_messages_never_echo_key_or_value() {
    // Structural redaction: the typed messages are class strings that cannot
    // carry a key or a value, so no environment value reaches an
    // observability event through the host provider.
    for error in [
        EnvError::Denied,
        EnvError::InvalidInput,
        EnvError::ResourceLimit,
        EnvError::Io,
    ] {
        let message = error.message();
        assert!(!message.contains("KEY"), "message echoes a key: {message}");
        assert!(
            !message.contains("VALUE"),
            "message echoes a value: {message}"
        );
        assert!(
            !message.contains('='),
            "message carries a key/value separator: {message}"
        );
        // The message is a bounded class string, never host text.
        assert!(message.len() <= 64, "message not bounded: {message}");
    }
    for error in [
        EnvGrantError::Empty,
        EnvGrantError::Duplicate,
        EnvGrantError::Unknown,
        EnvGrantError::Limit,
    ] {
        let message = error.message();
        assert!(
            !message.contains('='),
            "grant message carries a separator: {message}"
        );
    }
}

// ---------------------------------------------------------------------------
// Guest-visible end-to-end proof (M27 gate 3). The compiler frontend has no
// `sico.env` source binding (STEP-0731 mapped the `sico-package` env arm, but
// no `.sico` source can produce that import yet), so the runner evidence uses
// a directly-encoded Program Component (the same technique as the
// `sico:script/http@0.2.0` runner fixtures) driven through the real
// `run_program_with_env` path. The guest calls `env.get` on two keys and
// reports `"<digit1><value1><digit2>"`; digits are 0=some, 1=none, 2=denied,
// 3=invalid-input, 4=resource-limit, 5=io.
// ---------------------------------------------------------------------------

const ENV_INTERFACE: &str = "sico:script/env@1.2.0";
const TRANSPORT_INSTANCE: &str = "transport";
const MEMORY_PAGES: u32 = 32;
const ARENA_LIMIT: u32 = MEMORY_PAGES * 65_536;
const AREA_GET1: u32 = 2048;
const AREA_GET2: u32 = 3072;
const RESULT_AREA: u32 = 4096;
const EMPTY_LIST_PTR: u32 = 8192;
const SCRATCH: u32 = 65_536;

/// The `sico:script/types` world types the `run` function signature uses.
fn script_types() -> InstanceType {
    let mut types = InstanceType::new();
    types.ty().defined_type().list(PrimitiveValType::String);
    types.export("string-list", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    types.ty().defined_type().list(PrimitiveValType::U8);
    types.export("byte-list", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    types.ty().defined_type().record([
        ("arguments", ComponentValType::Type(1)),
        ("stdin", ComponentValType::Type(3)),
    ]);
    types.export("script-input", ComponentTypeRef::Type(TypeBounds::Eq(4)));
    types.ty().defined_type().record([
        ("stdout", ComponentValType::Type(3)),
        ("stderr", ComponentValType::Type(3)),
        (
            "exit-code",
            ComponentValType::Primitive(PrimitiveValType::S64),
        ),
    ]);
    types.export("script-output", ComponentTypeRef::Type(TypeBounds::Eq(6)));
    types.ty().defined_type().enum_type([
        "invalid-input",
        "resource-limit",
        "domain-error",
        "cancelled",
    ]);
    types.export(
        "script-error-code",
        ComponentTypeRef::Type(TypeBounds::Eq(8)),
    );
    types.ty().defined_type().record([
        ("code", ComponentValType::Type(9)),
        (
            "message",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
    ]);
    types.export("script-error", ComponentTypeRef::Type(TypeBounds::Eq(10)));
    types.ty().defined_type().result(
        Some(ComponentValType::Type(7)),
        Some(ComponentValType::Type(11)),
    );
    types.export("script-result", ComponentTypeRef::Type(TypeBounds::Eq(12)));
    types
}

/// The component-level instance type of the `env@1.2.0` subset the fixture
/// imports (width subtyping; only `get` is exercised). Combined type/function
/// index space: 0 enum env-error, 1 the `env-error` export alias, 2
/// option<string>, 3 result<option<string>, env-error>, 4 the `get` function.
/// A `Func` export consumes no index of its own, so `get` is `Func(4)`; and
/// the `result`'s error variant must reference the *named* alias (1), not the
/// raw enum (0), otherwise the validator rejects the instance as an import.
fn env_instance_type() -> InstanceType {
    let mut instance = InstanceType::new();
    instance
        .ty()
        .defined_type()
        .enum_type(["denied", "invalid-input", "resource-limit", "io"]);
    instance.export("env-error", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    instance
        .ty()
        .defined_type()
        .option(PrimitiveValType::String);
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(2)),
        Some(ComponentValType::Type(1)),
    );
    let mut get = instance.ty().function();
    get.params([("key", ComponentValType::Primitive(PrimitiveValType::String))]);
    get.result(Some(ComponentValType::Type(3)));
    instance.export("get", ComponentTypeRef::Func(4));
    instance
}

/// The component-level instance type of the `platform` slice of `env@1.2.0`:
/// `enum os`, `enum arch`, `record platform-tag { os, cpu }` and
/// `platform: func() -> platform-tag`. The record (not a tuple) is what the
/// frozen WIT spells — the host's tuple shape fails to link — and the
/// discriminant orders mirror `wit/script-env-v0/env.wit` exactly. Combined
/// index space: 0 enum os, 1 the `os` export alias, 2 enum arch, 3 the `arch`
/// export alias, 4 record platform-tag, 5 the `platform-tag` export alias,
/// 6 the `platform` function.
fn platform_instance_type() -> InstanceType {
    let mut instance = InstanceType::new();
    instance
        .ty()
        .defined_type()
        .enum_type(["windows", "linux", "macos", "unknown"]);
    instance.export("os", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    instance
        .ty()
        .defined_type()
        .enum_type(["x86-64", "aarch64", "unknown"]);
    instance.export("arch", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    instance.ty().defined_type().record([
        ("os", ComponentValType::Type(1)),
        ("cpu", ComponentValType::Type(3)),
    ]);
    instance.export("platform-tag", ComponentTypeRef::Type(TypeBounds::Eq(4)));
    let mut platform = instance.ty().function();
    // `params` must precede `result` (the encoder asserts async_encoded is
    // set by the params call); `platform` takes no parameters.
    platform.params(std::iter::empty::<(&str, ComponentValType)>());
    // The result must reference the *named* export alias (5), not the raw
    // record (4): Record/Enum/Variant are never allowed anonymous, so a func
    // result that references the raw defined type fails `all_valtypes_named`
    // when the instance is imported.
    platform.result(Some(ComponentValType::Type(5)));
    instance.export("platform", ComponentTypeRef::Func(6));
    instance
}

/// The shared transport core module: memory + bump realloc. The canonical
/// lift/lower in this component allocates returned strings in this memory.
fn transport_module() -> Vec<u8> {
    let mut types = TypeSection::new();
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    let mut functions = FunctionSection::new();
    functions.function(0);
    let mut memories = MemorySection::new();
    memories.memory(MemoryType {
        minimum: u64::from(MEMORY_PAGES),
        maximum: Some(u64::from(MEMORY_PAGES)),
        memory64: false,
        shared: false,
        page_size_log2: None,
    });
    let mut globals = GlobalSection::new();
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &ConstExpr::i32_const(EMPTY_LIST_PTR as i32),
    );
    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("realloc", ExportKind::Func, 0);
    let mut realloc = Function::new(vec![(2, ValType::I32)]);
    for instruction in [
        Instruction::GlobalGet(0),
        Instruction::LocalGet(2),
        Instruction::I32Add,
        Instruction::I32Const(-1),
        Instruction::I32Add,
        Instruction::I32Const(0),
        Instruction::LocalGet(2),
        Instruction::I32Sub,
        Instruction::I32And,
        Instruction::LocalTee(4),
        Instruction::LocalGet(3),
        Instruction::I32Add,
        Instruction::LocalTee(5),
        Instruction::LocalGet(4),
        Instruction::I32LtU,
        Instruction::If(BlockType::Empty),
        Instruction::Unreachable,
        Instruction::End,
        Instruction::LocalGet(5),
        Instruction::I32Const(i32::try_from(ARENA_LIMIT).unwrap_or(i32::MAX)),
        Instruction::I32GtU,
        Instruction::If(BlockType::Empty),
        Instruction::Unreachable,
        Instruction::End,
        Instruction::LocalGet(5),
        Instruction::GlobalSet(0),
        Instruction::LocalGet(4),
        Instruction::End,
    ] {
        realloc.instruction(&instruction);
    }
    let mut code = CodeSection::new();
    code.function(&realloc);
    let mut module = Module::new();
    module.section(&types);
    module.section(&functions);
    module.section(&memories);
    module.section(&globals);
    module.section(&exports);
    module.section(&code);
    module.finish()
}

fn load(offset: u32) -> Instruction<'static> {
    Instruction::I32Load(MemArg {
        offset: u64::from(offset),
        align: 2,
        memory_index: 0,
    })
}

fn store(offset: u32) -> Instruction<'static> {
    Instruction::I32Store(MemArg {
        offset: u64::from(offset),
        align: 2,
        memory_index: 0,
    })
}

fn store8(offset: u32) -> Instruction<'static> {
    Instruction::I32Store8(MemArg {
        offset: u64::from(offset),
        align: 0,
        memory_index: 0,
    })
}

/// The guest core module. Function index space: 0 = imported realloc,
/// 1 = lowered `get`, 2 = `run`, 3 = the no-op post-return.
fn guest_module() -> Vec<u8> {
    let mut types = TypeSection::new();
    // 0: realloc signature.
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    // 1: lowered `get(key_ptr, key_len, ret_area) -> ()`.
    types
        .ty()
        .function([ValType::I32, ValType::I32, ValType::I32], []);
    // 2: lifted `run(script-input) -> script-result`, one i32 area pointer.
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    // 3: `cabi_post_run(area_ptr)`.
    types.ty().function([ValType::I32], []);

    let mut imports = ImportSection::new();
    imports.import(
        TRANSPORT_INSTANCE,
        "memory",
        EntityType::Memory(MemoryType {
            minimum: u64::from(MEMORY_PAGES),
            maximum: Some(u64::from(MEMORY_PAGES)),
            memory64: false,
            shared: false,
            page_size_log2: None,
        }),
    );
    imports.import(TRANSPORT_INSTANCE, "realloc", EntityType::Function(0));
    imports.import(ENV_INTERFACE, "get", EntityType::Function(1));

    let mut function_section = FunctionSection::new();
    function_section.function(2);
    function_section.function(3);
    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("cabi_realloc", ExportKind::Func, 0);
    exports.export("run", ExportKind::Func, 2);
    exports.export("cabi_post_run", ExportKind::Func, 3);
    let mut code = CodeSection::new();
    code.function(&run_body());
    let mut nop = Function::new(vec![]);
    nop.instruction(&Instruction::End);
    code.function(&nop);
    let mut module = Module::new();
    module.section(&types);
    module.section(&imports);
    module.section(&function_section);
    module.section(&exports);
    module.section(&code);
    module.finish()
}

/// Reads the result of one `get` call into a digit + optional value.
/// Locals: tag, opt, value ptr, value len, digit; cursor is the write cursor.
#[allow(clippy::too_many_arguments)]
fn push_get_digit(
    instructions: &mut Vec<Instruction<'static>>,
    area: u32,
    tag_local: u32,
    opt_local: u32,
    ptr_local: u32,
    len_local: u32,
    digit_local: u32,
    cursor_local: u32,
    scratch_base: Instruction<'static>,
) {
    // Read the result area.
    for instruction in [
        Instruction::I32Const(area as i32),
        load(0),
        Instruction::LocalSet(tag_local),
        Instruction::I32Const(area as i32),
        load(4),
        Instruction::LocalSet(opt_local),
        Instruction::I32Const(area as i32),
        load(8),
        Instruction::LocalSet(ptr_local),
        Instruction::I32Const(area as i32),
        load(12),
        Instruction::LocalSet(len_local),
    ] {
        instructions.push(instruction);
    }
    // digit: error -> 1+tag (denied=2 .. io=5); none -> 1; some -> 0.
    for instruction in [
        Instruction::LocalGet(tag_local),
        Instruction::If(BlockType::Result(ValType::I32)),
        Instruction::LocalGet(tag_local),
        Instruction::I32Const(1),
        Instruction::I32Add,
        Instruction::Else,
        Instruction::LocalGet(opt_local),
        Instruction::If(BlockType::Result(ValType::I32)),
        Instruction::I32Const(0),
        Instruction::Else,
        Instruction::I32Const(1),
        Instruction::End,
        Instruction::End,
        Instruction::LocalSet(digit_local),
        // write the digit char at scratch + cursor.
        scratch_base.clone(),
        Instruction::LocalGet(cursor_local),
        Instruction::I32Add,
        Instruction::LocalGet(digit_local),
        Instruction::I32Const(48),
        Instruction::I32Add,
        store8(0),
        // cursor += 1.
        Instruction::LocalGet(cursor_local),
        Instruction::I32Const(1),
        Instruction::I32Add,
        Instruction::LocalSet(cursor_local),
        // if tag==0 && opt==1 (some): copy the value bytes, then cursor += len.
        Instruction::LocalGet(tag_local),
        Instruction::I32Eqz,
        Instruction::If(BlockType::Empty),
        Instruction::LocalGet(opt_local),
        Instruction::If(BlockType::Empty),
        scratch_base.clone(),
        Instruction::LocalGet(cursor_local),
        Instruction::I32Add,
        Instruction::LocalGet(ptr_local),
        Instruction::LocalGet(len_local),
        Instruction::MemoryCopy {
            src_mem: 0,
            dst_mem: 0,
        },
        Instruction::LocalGet(cursor_local),
        Instruction::LocalGet(len_local),
        Instruction::I32Add,
        Instruction::LocalSet(cursor_local),
        Instruction::End,
        Instruction::End,
    ] {
        instructions.push(instruction);
    }
}

fn run_body() -> Function {
    // Params 0..3 = (arguments ptr, arguments len, stdin ptr, stdin len).
    // Locals: 4 key1 ptr, 5 key1 len, 6 key2 ptr, 7 key2 len, then the
    // get-result locals and the write cursor, then exit (i64).
    let mut function = Function::new(vec![(16, ValType::I32), (1, ValType::I64)]);
    let mut instructions: Vec<Instruction<'static>> = Vec::new();
    // Read `arguments[0]` and `arguments[1]` as (ptr, len) pairs.
    for instruction in [
        Instruction::LocalGet(0),
        load(0),
        Instruction::LocalSet(4),
        Instruction::LocalGet(0),
        load(4),
        Instruction::LocalSet(5),
        Instruction::LocalGet(0),
        load(8),
        Instruction::LocalSet(6),
        Instruction::LocalGet(0),
        load(12),
        Instruction::LocalSet(7),
    ] {
        instructions.push(instruction);
    }
    // get(arguments[0]).
    for instruction in [
        Instruction::LocalGet(4),
        Instruction::LocalGet(5),
        Instruction::I32Const(AREA_GET1 as i32),
        Instruction::Call(1),
    ] {
        instructions.push(instruction);
    }
    // cursor starts at 0.
    instructions.push(Instruction::I32Const(0));
    instructions.push(Instruction::LocalSet(13));
    push_get_digit(
        &mut instructions,
        AREA_GET1,
        8,
        9,
        10,
        11,
        12,
        13,
        Instruction::I32Const(SCRATCH as i32),
    );
    // get(arguments[1]).
    for instruction in [
        Instruction::LocalGet(6),
        Instruction::LocalGet(7),
        Instruction::I32Const(AREA_GET2 as i32),
        Instruction::Call(1),
    ] {
        instructions.push(instruction);
    }
    push_get_digit(
        &mut instructions,
        AREA_GET2,
        14,
        15,
        16,
        17,
        18,
        13,
        Instruction::I32Const(SCRATCH as i32),
    );
    // exit = 0.
    instructions.push(Instruction::I64Const(0));
    instructions.push(Instruction::LocalSet(20));
    // ok(script-output): stdout = scratch[..cursor], empty stderr, exit 0.
    for instruction in [
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(0),
        store8(0),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(SCRATCH as i32),
        store(8),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::LocalGet(13),
        store(12),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(EMPTY_LIST_PTR as i32),
        store(16),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(0),
        store(20),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::LocalGet(20),
        Instruction::I64Store(MemArg {
            offset: 24,
            align: 3,
            memory_index: 0,
        }),
        Instruction::I32Const(RESULT_AREA as i32),
    ] {
        instructions.push(instruction);
    }
    for instruction in instructions {
        function.instruction(&instruction);
    }
    function.instruction(&Instruction::End);
    function
}

/// Encodes the Program Component importing `sico:script/env@1.2.0`.
fn env_fixture_component() -> Vec<u8> {
    let mut builder = ComponentBuilder::default();
    let types_ty = builder.type_instance(Some("script-types"), &script_types());
    let types_instance = builder.import("sico:script/types", ComponentTypeRef::Instance(types_ty));
    let input_ty = builder.alias_export(types_instance, "script-input", ComponentExportKind::Type);
    let result_ty =
        builder.alias_export(types_instance, "script-result", ComponentExportKind::Type);
    let (run_ty, mut run) = builder.type_function(Some("run"));
    run.params([("input", ComponentValType::Type(input_ty))]);
    run.result(Some(ComponentValType::Type(result_ty)));

    let env_ty = builder.type_instance(Some("env"), &env_instance_type());
    let env_instance = builder.import(ENV_INTERFACE, ComponentTypeRef::Instance(env_ty));

    let transport_module_index =
        builder.core_module_raw(Some(TRANSPORT_INSTANCE), &transport_module());
    let transport_instance = builder.core_instantiate(
        Some(TRANSPORT_INSTANCE),
        transport_module_index,
        std::iter::empty::<(&str, ModuleArg)>(),
    );
    let transport_memory = builder.core_alias_export(
        Some("memory"),
        transport_instance,
        "memory",
        ExportKind::Memory,
    );
    let transport_realloc = builder.core_alias_export(
        Some("realloc"),
        transport_instance,
        "realloc",
        ExportKind::Func,
    );
    let transport_exports = builder.core_instantiate_exports(
        Some("transport-exports"),
        [
            ("memory", ExportKind::Memory, transport_memory),
            ("realloc", ExportKind::Func, transport_realloc),
        ],
    );

    let get_function = builder.alias_export(env_instance, "get", ComponentExportKind::Func);
    let get_lowered = builder.lower_func(
        Some("get"),
        get_function,
        [
            wasm_encoder::CanonicalOption::UTF8,
            wasm_encoder::CanonicalOption::Memory(transport_memory),
            wasm_encoder::CanonicalOption::Realloc(transport_realloc),
        ],
    );
    let lowered_instance = builder.core_instantiate_exports(
        Some("env-lowered"),
        [("get", ExportKind::Func, get_lowered)],
    );

    let core = builder.core_module_raw(Some("guest"), &guest_module());
    let instance = builder.core_instantiate(
        Some("guest"),
        core,
        [
            (TRANSPORT_INSTANCE, ModuleArg::Instance(transport_exports)),
            (ENV_INTERFACE, ModuleArg::Instance(lowered_instance)),
        ],
    );
    let memory = builder.core_alias_export(Some("memory"), instance, "memory", ExportKind::Memory);
    let realloc = builder.core_alias_export(
        Some("cabi_realloc"),
        instance,
        "cabi_realloc",
        ExportKind::Func,
    );
    let post_return = builder.core_alias_export(
        Some("cabi_post_run"),
        instance,
        "cabi_post_run",
        ExportKind::Func,
    );
    let run_core = builder.core_alias_export(Some("run"), instance, "run", ExportKind::Func);
    let run_function = builder.lift_func(
        Some("run"),
        run_core,
        run_ty,
        [
            wasm_encoder::CanonicalOption::UTF8,
            wasm_encoder::CanonicalOption::Memory(memory),
            wasm_encoder::CanonicalOption::Realloc(realloc),
            wasm_encoder::CanonicalOption::PostReturn(post_return),
        ],
    );
    builder.export("run", ComponentExportKind::Func, run_function, None);
    builder.finish()
}

/// The `platform` guest core module. Function index space: 0 = imported
/// realloc, 1 = lowered `platform`, 2 = `run`, 3 = the no-op post-return. The
/// lowered `platform` returns the record's two flat discriminants by value.
fn platform_guest_module() -> Vec<u8> {
    let mut types = TypeSection::new();
    // 0: realloc signature.
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    // 1: lowered `platform(retptr) -> ()`. The record flattens to two i32
    // results, which exceeds the canonical ABI's single-flat-result limit, so
    // the lowering goes through a retptr into the canonical memory (the host
    // writes the two discriminants into guest memory at `retptr`).
    types.ty().function([ValType::I32], []);
    // 2: lifted `run(script-input) -> script-result`, one i32 area pointer.
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    // 3: `cabi_post_run(area_ptr)`.
    types.ty().function([ValType::I32], []);

    let mut imports = ImportSection::new();
    imports.import(
        TRANSPORT_INSTANCE,
        "memory",
        EntityType::Memory(MemoryType {
            minimum: u64::from(MEMORY_PAGES),
            maximum: Some(u64::from(MEMORY_PAGES)),
            memory64: false,
            shared: false,
            page_size_log2: None,
        }),
    );
    imports.import(TRANSPORT_INSTANCE, "realloc", EntityType::Function(0));
    imports.import(ENV_INTERFACE, "platform", EntityType::Function(1));

    let mut function_section = FunctionSection::new();
    function_section.function(2);
    function_section.function(3);
    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("cabi_realloc", ExportKind::Func, 0);
    exports.export("run", ExportKind::Func, 2);
    exports.export("cabi_post_run", ExportKind::Func, 3);
    let mut code = CodeSection::new();
    code.function(&platform_run_body());
    let mut nop = Function::new(vec![]);
    nop.instruction(&Instruction::End);
    code.function(&nop);
    let mut module = Module::new();
    module.section(&types);
    module.section(&imports);
    module.section(&function_section);
    module.section(&exports);
    module.section(&code);
    module.finish()
}

/// The `platform` guest body: call the host `platform` with a retptr and
/// report the record's two discriminants byte-exact on guest stdout. Locals:
/// 4 = exit. The host writes `os` at `SCRATCH + 0` and `cpu` at `SCRATCH + 1`
/// (each enum discriminant is one byte), so stdout is exactly `[os, cpu]`.
fn platform_run_body() -> Function {
    let mut function = Function::new(vec![(1, ValType::I64)]);
    let mut instructions: Vec<Instruction<'static>> = Vec::new();
    // Pre-fill the retptr area with 0xFF: on Windows x64 the record is
    // `[os, cpu] = [0, 0]`, which would be indistinguishable from a
    // zero-initialised linear memory if the host failed to write. `0xFF` is
    // not a discriminant, so a silent non-write shows up as `[255, 255]`.
    for instruction in [
        Instruction::I32Const(SCRATCH as i32),
        Instruction::I32Const(0xFF),
        store8(0),
        Instruction::I32Const(SCRATCH as i32),
        Instruction::I32Const(0xFF),
        store8(1),
    ] {
        instructions.push(instruction);
    }
    // `platform(retptr) -> ()`: host writes the record into guest memory.
    instructions.push(Instruction::I32Const(SCRATCH as i32));
    instructions.push(Instruction::Call(1));
    instructions.push(Instruction::I64Const(0));
    instructions.push(Instruction::LocalSet(4));
    // ok(script-output): stdout = scratch[..2], empty stderr, exit 0.
    for instruction in [
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(0),
        store8(0),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(SCRATCH as i32),
        store(8),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(2),
        store(12),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(EMPTY_LIST_PTR as i32),
        store(16),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::I32Const(0),
        store(20),
        Instruction::I32Const(RESULT_AREA as i32),
        Instruction::LocalGet(4),
        Instruction::I64Store(MemArg {
            offset: 24,
            align: 3,
            memory_index: 0,
        }),
        Instruction::I32Const(RESULT_AREA as i32),
    ] {
        instructions.push(instruction);
    }
    for instruction in instructions {
        function.instruction(&instruction);
    }
    function.instruction(&Instruction::End);
    function
}

/// Encodes a Program Component importing `env@1.2.0`'s `platform` — the
/// record-shape proof for P1-1: a tuple return shape cannot link against this
/// instance type at all.
fn platform_fixture_component() -> Vec<u8> {
    let mut builder = ComponentBuilder::default();
    let types_ty = builder.type_instance(Some("script-types"), &script_types());
    let types_instance = builder.import("sico:script/types", ComponentTypeRef::Instance(types_ty));
    let input_ty = builder.alias_export(types_instance, "script-input", ComponentExportKind::Type);
    let result_ty =
        builder.alias_export(types_instance, "script-result", ComponentExportKind::Type);
    let (run_ty, mut run) = builder.type_function(Some("run"));
    run.params([("input", ComponentValType::Type(input_ty))]);
    run.result(Some(ComponentValType::Type(result_ty)));

    let env_ty = builder.type_instance(Some("env"), &platform_instance_type());
    let env_instance = builder.import(ENV_INTERFACE, ComponentTypeRef::Instance(env_ty));

    let transport_module_index =
        builder.core_module_raw(Some(TRANSPORT_INSTANCE), &transport_module());
    let transport_instance = builder.core_instantiate(
        Some(TRANSPORT_INSTANCE),
        transport_module_index,
        std::iter::empty::<(&str, ModuleArg)>(),
    );
    let transport_memory = builder.core_alias_export(
        Some("memory"),
        transport_instance,
        "memory",
        ExportKind::Memory,
    );
    let transport_realloc = builder.core_alias_export(
        Some("realloc"),
        transport_instance,
        "realloc",
        ExportKind::Func,
    );
    let transport_exports = builder.core_instantiate_exports(
        Some("transport-exports"),
        [
            ("memory", ExportKind::Memory, transport_memory),
            ("realloc", ExportKind::Func, transport_realloc),
        ],
    );

    let platform_function =
        builder.alias_export(env_instance, "platform", ComponentExportKind::Func);
    // `platform` returns a two-field record, which flattens to two i32 results
    // and so must go through the canonical retptr path — the lowering therefore
    // requires the canonical `memory` (the shared transport memory).
    let platform_lowered = builder.lower_func(
        Some("platform"),
        platform_function,
        [wasm_encoder::CanonicalOption::Memory(transport_memory)],
    );
    let lowered_instance = builder.core_instantiate_exports(
        Some("env-lowered"),
        [("platform", ExportKind::Func, platform_lowered)],
    );

    let core = builder.core_module_raw(Some("guest"), &platform_guest_module());
    let instance = builder.core_instantiate(
        Some("guest"),
        core,
        [
            (TRANSPORT_INSTANCE, ModuleArg::Instance(transport_exports)),
            (ENV_INTERFACE, ModuleArg::Instance(lowered_instance)),
        ],
    );
    let memory = builder.core_alias_export(Some("memory"), instance, "memory", ExportKind::Memory);
    let realloc = builder.core_alias_export(
        Some("cabi_realloc"),
        instance,
        "cabi_realloc",
        ExportKind::Func,
    );
    let post_return = builder.core_alias_export(
        Some("cabi_post_run"),
        instance,
        "cabi_post_run",
        ExportKind::Func,
    );
    let run_core = builder.core_alias_export(Some("run"), instance, "run", ExportKind::Func);
    let run_function = builder.lift_func(
        Some("run"),
        run_core,
        run_ty,
        [
            wasm_encoder::CanonicalOption::UTF8,
            wasm_encoder::CanonicalOption::Memory(memory),
            wasm_encoder::CanonicalOption::Realloc(realloc),
            wasm_encoder::CanonicalOption::PostReturn(post_return),
        ],
    );
    builder.export("run", ComponentExportKind::Func, run_function, None);
    builder.finish()
}

fn run_env_guest(arguments: Vec<String>, env: &EnvGrants) -> (Vec<u8>, i64) {
    let runner = Runner::new().expect("runner builds");
    let outcome = runner
        .run_program_with_env(
            &env_fixture_component(),
            &ScriptInput {
                arguments,
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
            &FsGrants::default(),
            &NetGrants::default(),
            &HttpPolicy::default(),
            env,
        )
        .expect("input bounds hold");
    match outcome {
        sico_runner::RunOutcome::Output(output) => (output.stdout, output.exit_code),
        other => panic!("expected guest output, got {other:?}"),
    }
}

/// Drives the `platform` fixture through the real runner path.
fn run_platform_guest(env: &EnvGrants) -> (Vec<u8>, i64) {
    let runner = Runner::new().expect("runner builds");
    let outcome = runner
        .run_program_with_env(
            &platform_fixture_component(),
            &ScriptInput {
                arguments: Vec::new(),
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
            &FsGrants::default(),
            &NetGrants::default(),
            &HttpPolicy::default(),
            env,
        )
        .expect("input bounds hold");
    match outcome {
        sico_runner::RunOutcome::Output(output) => (output.stdout, output.exit_code),
        other => panic!("expected guest output, got {other:?}"),
    }
}

/// The empty allowlist is guest-visible: every `get` is `denied` (the
/// capability is not granted), so the guest sees two `denied` codes and no
/// value — the no-ambient-leak property at the WIT boundary.
#[test]
fn guest_visible_empty_allowlist_is_all_denied() {
    let env = EnvGrants::default();
    let (stdout, exit) = run_env_guest(
        vec![
            "SICO_ENV_E2E_SET".to_owned(),
            "SICO_ENV_E2E_ALSO".to_owned(),
        ],
        &env,
    );
    assert_eq!(exit, 0);
    assert_eq!(
        stdout,
        b"22".to_vec(),
        "both reads are denied with an empty allowlist (no ambient leak)"
    );
}

/// A granted key is guest-visible as `some(value)` when the host has it set,
/// and the value bytes cross the WIT ABI into the guest. The key is granted
/// and read from the real host environment; the assertion pins that the guest
/// received the exact value, so the runner host must see the same variable
/// this test process does.
#[test]
fn guest_visible_granted_value_crosses_the_abi() {
    let mut env = EnvGrants::default();
    env.grant("PATH").expect("grant parses");
    let expected = std::env::var("PATH").expect("PATH is set on the host");
    let (stdout, exit) = run_env_guest(
        vec!["PATH".to_owned(), "SICO_ENV_E2E_NOT_GRANTED".to_owned()],
        &env,
    );
    assert_eq!(exit, 0);
    assert!(
        stdout.starts_with(b"0"),
        "granted+set key must read as some (digit 0), got {stdout:?}"
    );
    // stdout = '0' + value + '2'.
    let expected: Vec<u8> = [b"0".to_vec(), expected.into_bytes(), b"2".to_vec()].concat();
    assert_eq!(stdout, expected, "the value crossed the ABI byte-exact");
}

/// P1-1 regression: `platform` is a WIT **record** `platform-tag { os, cpu }`,
/// not a tuple. The fixture imports exactly the record shape and instantiates
/// only if the host `func_wrap` returns that record (a Rust `(OsWit, ArchWit)`
/// tuple lowers to a component tuple and fails to link with "a matching
/// implementation was not found in the linker"). The two discriminants cross
/// the ABI byte-exact and match the runner's compiled target.
#[test]
fn platform_import_is_a_record_with_os_cpu() {
    let env = EnvGrants::default();
    let (stdout, exit) = run_platform_guest(&env);
    assert_eq!(exit, 0, "the record-shaped platform links and runs");
    let expected_os: u8 = if cfg!(windows) {
        0
    } else if cfg!(target_os = "macos") {
        2
    } else if cfg!(target_os = "linux") {
        1
    } else {
        3
    };
    let expected_cpu: u8 = if cfg!(target_arch = "x86_64") {
        0
    } else if cfg!(target_arch = "aarch64") {
        1
    } else {
        2
    };
    assert_eq!(
        stdout,
        vec![expected_os, expected_cpu],
        "the record os/cpu discriminants cross the ABI as the compiled target"
    );
}

/// P2-1 regression: Windows host lookups fold case, so a differently-cased
/// spelling of a forbidden locale/timezone/language key would read the host
/// value. Every ASCII case variant is refused at grant time.
#[test]
fn case_variant_of_forbidden_key_is_refused_at_grant() {
    for variant in [
        "LANG", "lang", "Lang", "lAnG", "LANGUAGE", "language", "TZ", "tz", "LC_ALL", "lc_all",
        "Lc_All",
    ] {
        let mut grants = EnvGrants::default();
        assert_eq!(
            grants.grant(variant),
            Err(EnvGrantError::Unknown),
            "case variant {variant:?} must be refused"
        );
    }
}

/// P2-2 guard (r4 nit 1, closed at r5): the `--secret-file` →
/// `env.secret_names` wiring inside `run()` is pinned by a spawn-level test
/// of the shipped binary. A unit test that calls `apply_secret_names` on its
/// own `EnvGrants` cannot fail when the call inside `run()` is deleted, so
/// this drives the real CLI instead: `--secret-file` registers `TÖKEN` and
/// `--allow-env` grants the Unicode case variant `töken`. With the registry
/// wired, the guest reads `denied` for both spellings (digit `2`). If the
/// `run()` wiring were deleted, the allowlisted `töken` would read the unset
/// host variable as `none` (digit `1`) and the outcome would be `12`.
#[test]
fn run_wires_registered_secret_names_before_any_prepare() {
    let unique = format!(
        "sico-env-secret-wire-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_nanos()
    );
    let directory = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(&directory).expect("the temp directory is created");
    let component = directory.join("env-secret-wire.component.wasm");
    std::fs::write(&component, env_fixture_component())
        .expect("the env fixture component is written");
    let secret_file = directory.join("secrets.json");
    std::fs::write(
        &secret_file,
        r#"[{"name":"TÖKEN","value":"s3cr3t","endpoint":"https+private|localhost|8443","header":"authorization"}]"#,
    )
    .expect("the secret file is written");

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sico-runner"))
        .arg("--secret-file")
        .arg(&secret_file)
        .arg("--allow-env")
        .arg("töken")
        .arg(&component)
        .arg("--")
        .arg("töken")
        .arg("TÖKEN")
        .output()
        .expect("the runner binary spawns");
    let _ = std::fs::remove_dir_all(&directory);

    assert_eq!(
        output.status.code(),
        Some(0),
        "the runner exits 0; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"22".to_vec(),
        "both spellings of the registered secret read denied through run()"
    );
}
