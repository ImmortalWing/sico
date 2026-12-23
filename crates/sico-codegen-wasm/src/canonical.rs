//! WIT-driven Script v0 Canonical ABI layout and Component wrapping.
//!
//! The layout table frozen in `docs/development/script-canonical-abi-layout-v0.md`
//! is derived here from the embedded `wit/script-profile-v0/world.wit` text; the
//! backend never hand-codes a byte offset that the WIT does not determine.

use std::collections::BTreeMap;

use wasm_encoder::{
    Alias, CanonicalOption, CodeSection, ComponentBuilder, ComponentExportKind,
    ComponentOuterAliasKind, ComponentTypeRef, ComponentValType, ConstExpr, ExportKind, Function,
    FunctionSection, GlobalSection, GlobalType, InstanceType, Instruction, MemorySection,
    MemoryType, Module, PrimitiveValType, TypeBounds, TypeSection, ValType,
};
use wit_parser::{PackageId, Resolve, SizeAlign, Type, TypeDefKind, TypeId, WorldItem};

pub const SCRIPT_WIT: &str = include_str!("../../../wit/script-profile-v0/world.wit");
pub(crate) const TYPES_INSTANCE: &str = "sico:script/types@0.1.0";
/// RFC-0029 guest **arena** ceiling — the bump arena the guest owns inside
/// its linear memory, *not* the linear-memory ceiling. STEP-0454 raised it to
/// 2 GiB (32,768 Wasm pages) so the self-host whole-module walk clears the
/// arena.
pub(crate) const ARENA_LIMIT: u32 = 2048 * 1024 * 1024;
/// RFC-0029 Amendment (2026-11-28, owner-authorized): initial guest linear
/// memory floor declared as `minimum` on every script and package component
/// (64 Wasm pages = 4 MiB). Guest allocators grow on demand via `memory.grow`
/// up to [`MEMORY_PAGES`], failing closed (`unreachable`) when the host's
/// `max-memory-size` ceiling refuses growth.
pub(crate) const INITIAL_MEMORY_PAGES: u32 = 64;
/// RFC-0029 guest **linear memory** maximum declaration: the arena ceiling
/// plus 1,024 Wasm pages (64 MiB) of linear memory the arena does not own.
/// Declared as `maximum` on every script and package component.
pub(crate) const MEMORY_PAGES: u32 = 33792;
/// The initial guest linear memory every script component declares, in bytes
/// (`INITIAL_MEMORY_PAGES` Wasm pages of 64 KiB = 4 MiB).
///
/// A host that enforces a guest memory ceiling (the `sico-runtime` app path
/// applies `-W max-memory-size`) must cover this initial minimum so Wasmtime
/// can instantiate the component; any runtime growth beyond the host's
/// ceiling fails closed via `memory.grow == -1`.
pub const SCRIPT_MEMORY_BYTES: u64 = INITIAL_MEMORY_PAGES as u64 * 65536;
/// The declared maximum guest linear memory a script component may grow to,
/// in bytes (`MEMORY_PAGES` Wasm pages of 64 KiB).
pub const SCRIPT_MAX_MEMORY_BYTES: u64 = MEMORY_PAGES as u64 * 65536;

/// Emits instructions ensuring linear memory 0 covers `end_local` bytes
/// (`end_local <= ARENA_LIMIT = 0x8000_0000`, so `end + 65535` never wraps).
/// Traps (`unreachable`) if `memory.grow` returns `-1`.
pub(crate) fn emit_ensure_memory_end(body: &mut Function, end_local: u32, scratch_local: u32) {
    body.instruction(&Instruction::LocalGet(end_local));
    body.instruction(&Instruction::I32Const(65_535));
    body.instruction(&Instruction::I32Add);
    body.instruction(&Instruction::I32Const(16));
    body.instruction(&Instruction::I32ShrU);
    body.instruction(&Instruction::LocalTee(scratch_local));
    body.instruction(&Instruction::MemorySize(0));
    body.instruction(&Instruction::I32GtU);
    body.instruction(&Instruction::If(wasm_encoder::BlockType::Empty));
    body.instruction(&Instruction::LocalGet(scratch_local));
    body.instruction(&Instruction::MemorySize(0));
    body.instruction(&Instruction::I32Sub);
    body.instruction(&Instruction::MemoryGrow(0));
    body.instruction(&Instruction::I32Const(-1));
    body.instruction(&Instruction::I32Eq);
    body.instruction(&Instruction::If(wasm_encoder::BlockType::Empty));
    body.instruction(&Instruction::Unreachable);
    body.instruction(&Instruction::End);
    body.instruction(&Instruction::End);
}

/// Component import name of the scoped read-side file channel.
pub(crate) const FS_READ_INTERFACE: &str = "sico:script/fs-read@0.1.0";
/// Component import name of the scoped write-side file channel.
pub(crate) const FS_WRITE_INTERFACE: &str = "sico:script/fs-write@0.1.0";
/// Component import name of the M9 streaming channel (RFC-0030).
pub(crate) const STREAMS_INTERFACE: &str = "sico:script/streams@0.1.0";
/// Core module name carrying the shared transport memory and bump allocator
/// for the fs-enabled Script program shape (STEP-0083).
pub(crate) const FS_TRANSPORT_MODULE: &str = "sico:script/fs-transport";
/// Canonical ABI result area shared by every fs call: variant tag at byte 0
/// and the largest payload (`list`/`string` pointer+length) at bytes 4/8.
pub(crate) const FS_RESULT_SIZE: u32 = 12;
/// Canonical ABI result area for `input-stream.read` (same 12-byte shape as
/// fs: tag at 0, payload pointer/length at 4/8, error enum at 4).
pub(crate) const STREAM_READ_RESULT_SIZE: u32 = 12;
/// Canonical ABI result area for `output-stream.write/flush` (tag at 0,
/// error enum at 4).
pub(crate) const STREAM_WRITE_RESULT_SIZE: u32 = 8;
/// Stream error discriminants in WIT declaration order (RFC-0030).
pub(crate) const STREAM_ERROR_TEXTS: &[&str] = &["io", "cancelled", "closed", "resource-limit"];
/// Component import name of the scoped HTTP provider (RFC-0031).
pub(crate) const HTTP_INTERFACE: &str = "sico:script/http@0.1.0";
/// Canonical ABI result area for `http.request` (tag at 0, 16-byte response
/// record or string payload at 8, size 24).
pub(crate) const HTTP_RESULT_SIZE: u32 = 24;

/// STEP-0136 source-visible `sico:script/http@0.2.0` buffered request.
pub(crate) const HTTP2_INTERFACE: &str = "sico:script/http@0.2.0";
/// Canonical ABI result area for `http2.request`: tag at 0; the response
/// payload at 8 (status s64 @8, headers ptr/len @16/20, body ptr/len
/// @24/28); the http-error discriminant i32 @8 on the error side.
pub(crate) const HTTP2_RESULT_SIZE: u32 = 32;
/// `http-error` case names in WIT declaration order (the wire discriminant
/// order). The guest maps the tag to the case name through a data-segment
/// table — no Host text ever crosses the boundary.
pub(crate) const HTTP2_ERROR_TEXTS: &[&str] = &[
    "permission",
    "authority",
    "tls",
    "dns",
    "limit",
    "cancel",
    "protocol",
    "io",
];

/// STEP-0627 source-visible `sico:script/path-picker@1.0.0` surface
/// (RFC-0055). The WIT `result<option<string>, picker-error>` stays on the
/// host-provider surface; the guest sees a flattened
/// `result<string, picker-error>` (empty ok path = `cancelled`).
pub(crate) const PICKER_INTERFACE: &str = "sico:script/path-picker@1.0.0";
/// Canonical ABI result area for the guest-facing flattened
/// `result<string, picker-error>` (RFC-0055): tag byte @0; on ok the string
/// `(ptr, len)` at @4/@8; on error the picker-error discriminant byte @4
/// (the union starts at @4 — both ok and err payloads have alignment 4).
pub(crate) const PICKER_RESULT_SIZE: u32 = 12;
/// `picker-error` case names in WIT declaration order (the wire discriminant
/// order). The guest maps the tag to the case name through a data-segment
/// table — no Host text ever crosses the boundary.
pub(crate) const PICKER_ERROR_TEXTS: &[&str] =
    &["cancelled", "no-window", "limit", "authority-denied"];

/// STEP-0628 source-visible `sico:script/ui@1.0.0` surface (RFC-0052 §2 +
/// Amendment A1, M24 #5). The WIT records/variants stay on the
/// host-provider surface; the guest sees the `ui-handle` id as a U64 and
/// the typed `ui-error` variant as its case-name Text (zero grammar growth).
pub(crate) const UI_INTERFACE: &str = "sico:script/ui@1.0.0";
pub(crate) const UI_INTERFACE_V1_1: &str = "sico:script/ui@1.1.0";
pub(crate) const UI_INTERFACE_V2: &str = "sico:script/ui@2.0.0";
/// Canonical ABI result area for the handle family (`window`/`column`/`row`/
/// `text`/`button`/`dropdown`/`image-preview`/`progress`): the
/// `result` tag byte @0, the payload union @8 (the `ui-handle` record
/// aligns to 8) — the u64 id on ok, the `ui-error` discriminant byte on err.
pub(crate) const UI_HANDLE_RESULT_SIZE: u32 = 16;
/// Canonical ABI result area for the bool family (`set-text`/`set-progress`/
/// `draw-image`/`run`): tag byte @0, the payload union @1 (a 1-byte bool
/// and a 1-byte enum, so the union aligns to 1). Allocated 8 so the
/// zeroing loop steps in whole words.
pub(crate) const UI_BOOL_RESULT_SIZE: u32 = 8;
/// Canonical ABI result area for `poll-event` (the STEP-0628 §1 residual):
/// the host returns `option<ui-event>`, encoded as the `option` tag byte @0,
/// the `ui-event` variant tag byte @8, and the payload union @16 (the
/// `click` u64 id / the `select` (handle, index) u64 pair / `closed` empty),
/// the union aligning to 8.
pub(crate) const UI_EVENT_RESULT_SIZE: u32 = 32;
/// `ui-error` case names in WIT declaration order (the wire discriminant
/// order, pinned by `UiError::as u8` in `runner/sico-runner/src/ui.rs`). The
/// guest maps the tag to the case name through a data-segment table — no
/// Host text ever crosses the boundary.
pub(crate) const UI_ERROR_TEXTS: &[&str] = &[
    "unknown-handle",
    "wrong-parent-kind",
    "limit",
    "no-window",
    "event-overflow",
    "authority-denied",
    "not-enabled",
    "wrong-role",
];
pub(crate) const UI_ERROR_TEXTS_V2: &[&str] = &[
    "unknown-handle",
    "wrong-parent-kind",
    "limit",
    "no-window",
    "event-overflow",
    "authority-denied",
    "not-enabled",
    "out-of-range",
    "text-too-long",
    "wrong-role",
    "closed-overlay",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UiVersion {
    V1_0,
    V1_1,
    V2_0,
}

impl UiVersion {
    pub(crate) fn from_flags(ui_1_1: bool, ui_2_0: bool) -> Self {
        if ui_2_0 {
            Self::V2_0
        } else if ui_1_1 {
            Self::V1_1
        } else {
            Self::V1_0
        }
    }

    pub(crate) fn interface(self) -> &'static str {
        match self {
            Self::V1_0 => UI_INTERFACE,
            Self::V1_1 => UI_INTERFACE_V1_1,
            Self::V2_0 => UI_INTERFACE_V2,
        }
    }

    pub(crate) fn error_texts(self) -> &'static [&'static str] {
        match self {
            Self::V1_0 => &UI_ERROR_TEXTS[..6],
            Self::V1_1 => UI_ERROR_TEXTS,
            Self::V2_0 => UI_ERROR_TEXTS_V2,
        }
    }
}
// Event-kind names the guest sees from `sico.ui.poll_event`: retired by
// RFC-0056 D7 (STEP-0632) — the emitter binds the canonical ABI area into
// the typed `Option[ui_event]` union directly, so there is no guest-visible
// Text vocabulary (and no Host text ever crossed the boundary).

/// RFC-0062 (`sico:script/env@1.2.0`): full S1–S4 environment and clock
/// interface, with canonical ABI result-area sizes for `get`, `list-keys`,
/// and `platform`.
pub(crate) const ENV_INTERFACE: &str = "sico:script/env@1.2.0";
/// Canonical ABI result area for `get(key) -> result<option<string>, env-error>`:
/// result tag @0, option tag / env-error discriminant @4, ok string (ptr, len) @8/@12.
pub(crate) const ENV_GET_RESULT_SIZE: u32 = 16;
/// Canonical ABI result area for `list-keys() -> list<string>`:
/// table pointer @0, element count @4.
pub(crate) const ENV_LIST_KEYS_RESULT_SIZE: u32 = 8;
/// Canonical ABI result area for `platform() -> platform-tag`:
/// `os` discriminant @0, `cpu` discriminant @1 (4-byte aligned zeroing slot).
pub(crate) const ENV_PLATFORM_RESULT_SIZE: u32 = 4;

/// RFC-0060 (`sico:script/fs-dir@1.2.0`): scoped directory operations and
/// streaming file opens.
pub(crate) const FS_DIR_INTERFACE: &str = "sico:script/fs-dir@1.2.0";
/// Canonical ABI result area for `list-entries` and `walk` (`result<list<...>, dir-error>`):
/// tag @0, list (ptr, len) @4/@8, error enum @4.
pub(crate) const FS_DIR_LIST_RESULT_SIZE: u32 = 12;
/// Canonical ABI element size of `dir-entry` (`name: (ptr, len)` @0/@4, `kind: u8` @8, align 4).
pub(crate) const FS_DIR_ENTRY_SIZE: u32 = 12;
/// Canonical ABI element size of `walk-entry` (`relative-path: (ptr, len)` @0/@4, `kind: u8` @8, `size: u64` @16, align 8).
pub(crate) const FS_DIR_WALK_ENTRY_SIZE: u32 = 24;
/// Canonical ABI result area for `stat` (`result<file-info, dir-error>`):
/// tag @0, payload @8 (`kind: u8` @8, `size: u64` @16; or `dir-error: u8` @8).
pub(crate) const FS_DIR_STAT_RESULT_SIZE: u32 = 24;
/// Canonical ABI result area for `mkdir-all`/`remove-file`/`rename` (`result<_, dir-error>`):
/// tag @0, `dir-error: u8` @1 (align 1).
pub(crate) const FS_DIR_VOID_RESULT_SIZE: u32 = 2;
/// Canonical ABI result area for `open-read`/`open-write` (`result<input/output-stream, dir-error>`):
/// tag @0, handle/error @4.
pub(crate) const FS_DIR_OPEN_RESULT_SIZE: u32 = 8;

/// RFC-0061 (`sico:script/process@1.2.0`): allowlisted subprocess orchestration.
pub(crate) const PROCESS_INTERFACE: &str = "sico:script/process@1.2.0";
/// Canonical ABI result area for `run` and `[method]child.wait` (`result<exit-status, process-error>`):
/// tag @0, `exit-status` @8 (`code` @8, `signal` @16/@24, `stdout` @32/@36, `stderr` @40/@44,
/// `wall-ms` @48, `timed-out` @56), or `process-error` @8. Total size 64, align 8.
pub(crate) const PROCESS_EXIT_RESULT_SIZE: u32 = 64;
/// Canonical ABI result area for `spawn` (`result<child, process-error>`): tag @0, handle/error @4.
pub(crate) const PROCESS_SPAWN_RESULT_SIZE: u32 = 8;
/// Canonical ABI result area for `[method]child.kill` (`result<_, process-error>`): tag @0, error @1.
pub(crate) const PROCESS_VOID_RESULT_SIZE: u32 = 2;

/// Which `sico:script/fs-*@0.1.0` functions one program calls.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FsUse {
    pub read: bool,
    pub exists: bool,
    pub write: bool,
}

impl FsUse {
    #[must_use]
    pub fn any(self) -> bool {
        self.read || self.exists || self.write
    }

    fn read_interface(self) -> bool {
        self.read || self.exists
    }

    /// Core import function count: the transport realloc plus one per call.
    #[must_use]
    pub fn import_count(self) -> u32 {
        u32::from(self.any())
            + u32::from(self.read)
            + u32::from(self.exists)
            + u32::from(self.write)
    }
}

/// One frozen fs function import: intrinsic name, Component interface and
/// flattened core parameters (including the trailing result-area pointer).
pub(crate) struct FsImport {
    pub intrinsic: &'static str,
    pub interface: &'static str,
    pub function: &'static str,
    pub core_params: &'static [Flat],
}

/// Frozen fs import table in deterministic core-import order (transport
/// realloc first, then `fs-read` functions, then `fs-write`).
pub(crate) const FS_IMPORTS: &[FsImport] = &[
    FsImport {
        intrinsic: "sico.fs.exists",
        interface: FS_READ_INTERFACE,
        function: "exists",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
    },
    FsImport {
        intrinsic: "sico.fs.read",
        interface: FS_READ_INTERFACE,
        function: "read",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
    },
    FsImport {
        intrinsic: "sico.fs.write",
        interface: FS_WRITE_INTERFACE,
        function: "write",
        core_params: &[Flat::I32, Flat::I32, Flat::I32, Flat::I32, Flat::I32],
    },
];

fn fs_used(usage: FsUse, import: &FsImport) -> bool {
    match import.function {
        "read" => usage.read,
        "exists" => usage.exists,
        "write" => usage.write,
        _ => false,
    }
}

/// Which `sico:script/streams@0.1.0` functions one program calls (RFC-0030).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct StreamUse {
    pub stdin: bool,
    pub stdout: bool,
    pub stderr: bool,
    pub read: bool,
    pub write: bool,
    pub flush: bool,
    pub pump: bool,
    pub close_input: bool,
    pub close_output: bool,
}

impl StreamUse {
    #[must_use]
    pub fn any(self) -> bool {
        self.stdin
            || self.stdout
            || self.stderr
            || self.read
            || self.write
            || self.flush
            || self.pump
            || self.close_input
            || self.close_output
    }

    #[must_use]
    pub fn import_count(self) -> u32 {
        u32::from(self.stdin)
            + u32::from(self.stdout)
            + u32::from(self.stderr)
            + u32::from(self.read)
            + u32::from(self.write)
            + u32::from(self.flush)
            + u32::from(self.pump)
            + u32::from(self.close_input)
            + u32::from(self.close_output)
    }
}

/// One frozen streams function import: intrinsic, core field name and
/// flattened core parameters (including the result-area pointer).
pub(crate) struct StreamImport {
    pub intrinsic: &'static str,
    pub function: &'static str,
    pub core_params: &'static [Flat],
    pub core_results: &'static [Flat],
}

/// Frozen streams import table in deterministic core-import order.
pub(crate) const STREAM_IMPORTS: &[StreamImport] = &[
    StreamImport {
        intrinsic: "sico.stream.stdin",
        function: "stdin",
        core_params: &[],
        core_results: &[Flat::I32],
    },
    StreamImport {
        intrinsic: "sico.stream.stdout",
        function: "stdout",
        core_params: &[],
        core_results: &[Flat::I32],
    },
    StreamImport {
        intrinsic: "sico.stream.stderr",
        function: "stderr",
        core_params: &[],
        core_results: &[Flat::I32],
    },
    StreamImport {
        intrinsic: "sico.stream.read",
        function: "read",
        core_params: &[Flat::I32, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.stream.write",
        function: "write",
        core_params: &[Flat::I32, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.stream.flush",
        function: "flush",
        core_params: &[Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.stream.pump",
        function: "pump",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.stream.close_input",
        function: "drop-input",
        core_params: &[Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.stream.close_output",
        function: "drop-output",
        core_params: &[Flat::I32],
        core_results: &[],
    },
];

/// The single frozen http import (RFC-0031): method/url/body plus the
/// result-area pointer.
pub(crate) const HTTP_IMPORT: StreamImport = StreamImport {
    intrinsic: "sico.http.request",
    function: "request",
    core_params: &[
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
    ],
    core_results: &[],
};

/// The buffered `http@0.2.0` one-shot (STEP-0136): method/url, the
/// flattened default `options` (headers pair, two bool flags, timeout
/// u64), body, and the result-area pointer.
pub(crate) const HTTP2_IMPORT: StreamImport = StreamImport {
    intrinsic: "sico.http2.request",
    function: "request",
    core_params: &[
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I32,
        Flat::I64,
        Flat::I32,
        Flat::I32,
        Flat::I32,
    ],
    core_results: &[],
};

/// Frozen path-picker import table (STEP-0627, RFC-0055) in deterministic
/// core-import order. Strings ride `(ptr, len)` pairs; `filters` is the
/// flattened `list<string>` (one `"name|pattern"` pair per entry) and rides
/// `(ptr, len)`; the caller-allocated return-area pointer is pushed last
/// (mirroring the fs/stream/http lowering pattern).
pub(crate) const PICKER_IMPORTS: &[StreamImport] = &[
    StreamImport {
        intrinsic: "sico.picker.open",
        function: "open",
        core_params: &[Flat::I32, Flat::I32, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.picker.save",
        function: "save",
        core_params: &[
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
        ],
        core_results: &[],
    },
];

/// STEP-0628 frozen `sico:script/ui@1.0.0` source-slice imports in
/// deterministic core-import order (matching the `ui_indices` assignment in
/// lib.rs and the `ui_instance()` export order). Strings ride `(ptr, len)`
/// pairs; the `ui-handle` record rides its u64 id as one i64; the
/// caller-allocated return-area pointer is pushed last (mirroring the
/// picker/stream/http lowering pattern).
pub(crate) const UI_IMPORTS: &[StreamImport] = &[
    StreamImport {
        intrinsic: "sico.ui.window",
        function: "window",
        core_params: &[Flat::I32, Flat::I32, Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.column",
        function: "column",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.row",
        function: "row",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.text",
        function: "text",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.button",
        function: "button",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.dropdown",
        function: "dropdown",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.image_preview",
        function: "image-preview",
        core_params: &[Flat::I64, Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.progress",
        function: "progress",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_text",
        function: "set-text",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_progress",
        function: "set-progress",
        core_params: &[Flat::I64, Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.draw_image",
        function: "draw-image",
        core_params: &[
            Flat::I64,
            Flat::I64,
            Flat::I64,
            Flat::I32,
            Flat::I32,
            Flat::I32,
        ],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.poll_event",
        function: "poll-event",
        core_params: &[Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.run",
        function: "run",
        core_params: &[Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_enabled",
        function: "set-enabled",
        core_params: &[Flat::I64, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_focus",
        function: "set-focus",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.wait_event",
        function: "wait-event",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.button_role",
        function: "button-role",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    // --- ui@2.0.0 additions (17..29) ---
    StreamImport {
        intrinsic: "sico.ui.card",
        function: "card",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.divider",
        function: "divider",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.checkbox",
        function: "checkbox",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.toggle",
        function: "toggle",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.slider",
        function: "slider",
        core_params: &[Flat::I64, Flat::I64, Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.text_input",
        function: "text-input",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.scroll",
        function: "scroll",
        core_params: &[Flat::I64, Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.tabs",
        function: "tabs",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_checked",
        function: "set-checked",
        core_params: &[Flat::I64, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_value",
        function: "set-value",
        core_params: &[Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_scroll_offset",
        function: "set-scroll-offset",
        core_params: &[Flat::I64, Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_active_tab",
        function: "set-active-tab",
        core_params: &[Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_text_role",
        function: "set-text-role",
        core_params: &[Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.badge",
        function: "badge",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.radio_group",
        function: "radio-group",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_selected",
        function: "set-selected",
        core_params: &[Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.spacer",
        function: "spacer",
        core_params: &[Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_theme",
        function: "set-theme",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.split",
        function: "split",
        core_params: &[Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.nav_list",
        function: "nav-list",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.table",
        function: "table",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_table_rows",
        function: "set-table-rows",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.tree_view",
        function: "tree-view",
        core_params: &[Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_tree_items",
        function: "set-tree-items",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.text_area",
        function: "text-area",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.context_menu",
        function: "context-menu",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.open_context_menu",
        function: "open-context-menu",
        core_params: &[Flat::I64, Flat::I64, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.modal",
        function: "modal",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_modal_open",
        function: "set-modal-open",
        core_params: &[Flat::I64, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.toast",
        function: "toast",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.toast_push",
        function: "toast-push",
        core_params: &[Flat::I64, Flat::I32, Flat::I32, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.toast_clear",
        function: "toast-clear",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_window_title",
        function: "set-window-title",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.set_window_state",
        function: "set-window-state",
        core_params: &[Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.tray_set",
        function: "tray-set",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.tray_clear",
        function: "tray-clear",
        core_params: &[Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.clipboard_read",
        function: "clipboard-read",
        core_params: &[Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.clipboard_write",
        function: "clipboard-write",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.ui.take_dropped_files",
        function: "take-dropped-files",
        core_params: &[Flat::I32],
        core_results: &[],
    },
];

pub(crate) fn ui_imports(version: UiVersion) -> &'static [StreamImport] {
    match version {
        UiVersion::V1_0 => &UI_IMPORTS[..13],
        UiVersion::V1_1 => &UI_IMPORTS[..17],
        UiVersion::V2_0 => UI_IMPORTS,
    }
}

/// RFC-0062 frozen `sico:script/env@1.2.0` imports (S1–S4) in deterministic
/// core-import order matching `env_instance()`.
/// - `get`: `(key_ptr, key_len, retptr) -> ()`
/// - `list-keys`: `(retptr) -> ()`
/// - `platform`: `(retptr) -> ()`
/// - `now-monotonic-ms` / `elapsed-ms`: `() -> i64`
pub(crate) const ENV_IMPORTS: &[StreamImport] = &[
    StreamImport {
        intrinsic: "sico.env.get",
        function: "get",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.env.list_keys",
        function: "list-keys",
        core_params: &[Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.env.platform",
        function: "platform",
        core_params: &[Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.env.now_monotonic_ms",
        function: "now-monotonic-ms",
        core_params: &[],
        core_results: &[Flat::I64],
    },
    StreamImport {
        intrinsic: "sico.env.elapsed_ms",
        function: "elapsed-ms",
        core_params: &[],
        core_results: &[Flat::I64],
    },
];

/// Frozen `sico:script/fs-dir@1.2.0` imports (RFC-0060) in deterministic
/// core-import order. Every function spills its `result<_, dir-error>` return
/// (>1 flat slot) via the caller-allocated return-area pointer pushed last.
pub(crate) const FS_DIR_IMPORTS: &[StreamImport] = &[
    StreamImport {
        intrinsic: "sico.fs_dir.list_entries",
        function: "list-entries",
        core_params: &[Flat::I32, Flat::I32, Flat::I64, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.fs_dir.stat",
        function: "stat",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.fs_dir.mkdir_all",
        function: "mkdir-all",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.fs_dir.remove_file",
        function: "remove-file",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.fs_dir.rename",
        function: "rename",
        core_params: &[Flat::I32, Flat::I32, Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.fs_dir.walk",
        function: "walk",
        core_params: &[
            Flat::I32,
            Flat::I32,
            Flat::I64,
            Flat::I64,
            Flat::I32,
            Flat::I32,
        ],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.fs_dir.open_read",
        function: "open-read",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.fs_dir.open_write",
        function: "open-write",
        core_params: &[Flat::I32, Flat::I32, Flat::I32],
        core_results: &[],
    },
];

/// Frozen `sico:script/process@1.2.0` imports (RFC-0061) in deterministic
/// core-import order. Every function spills its `result` return (>1 flat slot)
/// via the caller-allocated return-area pointer pushed last.
pub(crate) const PROCESS_IMPORTS: &[StreamImport] = &[
    StreamImport {
        intrinsic: "sico.process.run",
        function: "run",
        core_params: &[
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I64,
            Flat::I32,
            Flat::I32,
            Flat::I32,
        ],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.process.spawn",
        function: "spawn",
        core_params: &[
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I64,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
            Flat::I32,
        ],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.process.wait",
        function: "[method]child.wait",
        core_params: &[Flat::I32, Flat::I32],
        core_results: &[],
    },
    StreamImport {
        intrinsic: "sico.process.kill",
        function: "[method]child.kill",
        core_params: &[Flat::I32, Flat::I32],
        core_results: &[],
    },
];

pub(crate) fn stream_used(usage: StreamUse, import: &StreamImport) -> bool {
    match import.intrinsic {
        "sico.stream.stdin" => usage.stdin,
        "sico.stream.stdout" => usage.stdout,
        "sico.stream.stderr" => usage.stderr,
        "sico.stream.read" => usage.read,
        "sico.stream.write" => usage.write,
        "sico.stream.flush" => usage.flush,
        "sico.stream.pump" => usage.pump,
        "sico.stream.close_input" => usage.close_input,
        "sico.stream.close_output" => usage.close_output,
        _ => false,
    }
}

/// RFC-0039 §2.3/§2.4 (STEP-0147): one user-WIT package interface the
/// program imports. `name` is the full component import name
/// (`sico:user/<interface>@<version>`); `functions` carry the frozen v0
/// signatures in deterministic (sorted) function order.
#[derive(Clone, Debug)]
pub struct UserImport {
    pub name: String,
    pub functions: Vec<UserFunction>,
}

/// One user-WIT function signature (RFC-0039 §2.4 amendment A7): params
/// are scalars or one-level lists; returns additionally `Result[ok, err]`
/// or plain scalars/lists. Everything rides the shared transport memory
/// exactly like the fs/stream/http imports.
#[derive(Clone, Debug)]
pub struct UserFunction {
    pub name: String,
    pub parameters: Vec<sico_ir::Type>,
    pub result: sico_ir::Type,
}

/// Caller-allocated return-area byte size for one v0 result shape.
pub(crate) fn user_result_area_size(result: &sico_ir::Type) -> u32 {
    match result {
        sico_ir::Type::Unit => 1,
        sico_ir::Type::Bool => 4,
        // I64/U64 fold into the (ptr, len)-shaped 8-byte area class.
        sico_ir::Type::I64
        | sico_ir::Type::U64
        | sico_ir::Type::String
        | sico_ir::Type::Bytes
        | sico_ir::Type::List(_) => 8,
        sico_ir::Type::Result { .. } => 12,
        // A7 confines v0 interface returns to the shapes above; anything
        // else is refused before emission.
        _ => 0,
    }
}

/// Flattened core parameter slots of one v0 param shape (canonical ABI):
/// scalars ride one slot, `Text`/`Bytes`/`List[T]` ride `(ptr, len)`.
pub(crate) fn user_param_flatten(ty: &sico_ir::Type) -> Option<Vec<Flat>> {
    Some(match ty {
        sico_ir::Type::Bool => vec![Flat::I32],
        sico_ir::Type::I64 | sico_ir::Type::U64 => vec![Flat::I64],
        sico_ir::Type::String | sico_ir::Type::Bytes => vec![Flat::I32, Flat::I32],
        sico_ir::Type::List(inner) if matches!(inner.as_ref(), sico_ir::Type::String) => {
            vec![Flat::I32, Flat::I32]
        }
        _ => return None,
    })
}

/// Pushes one v0 type as a component type, returning its reference.
/// Defined types (lists, results) are appended to the instance type and
/// cached by shape so repeated types share one definition.
fn push_component_type(
    types: &mut InstanceType,
    cache: &mut BTreeMap<String, ComponentValType>,
    next: &mut u32,
    ty: &sico_ir::Type,
) -> Option<ComponentValType> {
    if let Some(cached) = cache.get(&format!("{ty:?}")) {
        return Some(*cached);
    }
    let value = match ty {
        sico_ir::Type::Bool => ComponentValType::Primitive(PrimitiveValType::Bool),
        sico_ir::Type::I64 => ComponentValType::Primitive(PrimitiveValType::S64),
        sico_ir::Type::U64 => ComponentValType::Primitive(PrimitiveValType::U64),
        sico_ir::Type::String => ComponentValType::Primitive(PrimitiveValType::String),
        sico_ir::Type::Bytes => {
            types.ty().defined_type().list(PrimitiveValType::U8);
            let id = *next;
            *next += 1;
            ComponentValType::Type(id)
        }
        sico_ir::Type::List(inner) => {
            let inner = push_component_type(types, cache, next, inner)?;
            types.ty().defined_type().list(inner);
            let id = *next;
            *next += 1;
            ComponentValType::Type(id)
        }
        sico_ir::Type::Result { ok, error } => {
            let ok = match ok.as_ref() {
                sico_ir::Type::Unit => None,
                other => Some(push_component_type(types, cache, next, other)?),
            };
            let error = push_component_type(types, cache, next, error)?;
            types.ty().defined_type().result(ok, Some(error));
            let id = *next;
            *next += 1;
            ComponentValType::Type(id)
        }
        _ => return None,
    };
    cache.insert(format!("{ty:?}"), value);
    Some(value)
}

/// Builds the component instance type for one user-WIT interface: one
/// function declaration per signature, inline primitive/list/result types
/// only (records/enums stay outside v0 per amendment A7).
pub fn user_interface_instance(import: &UserImport) -> Option<InstanceType> {
    let mut types = InstanceType::new();
    let mut next_type = 0_u32;
    let mut cache = BTreeMap::new();
    for function in &import.functions {
        let mut param_names: Vec<String> = Vec::new();
        let mut param_values: Vec<ComponentValType> = Vec::new();
        for (index, parameter) in function.parameters.iter().enumerate() {
            let value = push_component_type(&mut types, &mut cache, &mut next_type, parameter)?;
            param_names.push(format!("p{index}"));
            param_values.push(value);
        }
        let params: Vec<(&str, ComponentValType)> = param_names
            .iter()
            .map(String::as_str)
            .zip(param_values)
            .collect();
        let result = match &function.result {
            sico_ir::Type::Unit => None,
            other => Some(push_component_type(
                &mut types,
                &mut cache,
                &mut next_type,
                other,
            )?),
        };
        let mut signature = types.ty().function();
        signature.params(params);
        signature.result(result);
        types.export(&function.name, ComponentTypeRef::Func(next_type));
        next_type += 1;
    }
    Some(types)
}

/// Flattened Canonical ABI slot kind for a boundary value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Flat {
    I32,
    I64,
}

/// One record field: its Canonical ABI byte offset and its flat-slot range.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FieldLayout {
    pub name: String,
    pub byte_offset: u32,
    pub slot_start: usize,
    pub slot_len: usize,
}

/// Canonical ABI layout of one WIT record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RecordLayout {
    pub size: u32,
    pub align: u32,
    pub flat: Vec<Flat>,
    pub fields: Vec<FieldLayout>,
}

impl RecordLayout {}

/// The frozen Script v0 boundary derived from `wit/script-profile-v0`.
pub(crate) struct ScriptAbi {
    pub input: RecordLayout,
    pub output: RecordLayout,
    pub error: RecordLayout,
    /// RFC-0031 `http.response` record layout (status s64, body list<u8>).
    pub http_response: RecordLayout,
    /// STEP-0136 `Http2Response` source record layout (status s64, body
    /// list<u8>): the `http@0.2.0` wire response also carries headers, but
    /// the v0 source surface deliberately narrows to status/body.
    pub http2_response: RecordLayout,
    /// `script-error-code` discriminants by bare case name, in declaration order.
    pub error_tags: BTreeMap<String, i32>,
    pub result_size: u32,
    pub result_payload_offset: u32,
    /// RFC-0047 D4 (STEP-0272): user-declared record types keyed by their
    /// (possibly module-qualified) declaration name. A record value lowers
    /// to exactly its field sequence; element storage matches the
    /// ADR-0016 parallel-array representation, so guest runtime cost at
    /// the List boundary is unchanged.
    pub user_records: BTreeMap<String, RecordLayout>,
    /// RFC-0056 D2/D3 + RFC-0062 S3/S4: user-declared enum types.
    /// Registered before `user_records` so records with enum-typed fields
    /// (such as `PlatformTag { os: EnvOs, cpu: EnvArch }`) flatten cleanly.
    pub user_enums: BTreeMap<String, EnumLayout>,
}

/// RFC-0056: one user enum's internal layout — a tag slot plus the widest
/// case payload (every case's payload is left-aligned at slot 1; inactive
/// tail slots are zero-filled at construction, mirroring the Variant
/// emission).
pub(crate) struct EnumLayout {
    /// Per-case payload flats in declaration order; the union width is the
    /// widest payload (tag slot is implicit at slot 0 everywhere).
    pub cases: Vec<EnumCaseLayout>,
}

impl EnumLayout {
    pub(crate) fn payload_types(&self) -> Vec<Flat> {
        let mut max_i64 = 0_usize;
        let mut max_i32 = 0_usize;
        for case in &self.cases {
            let mut n_i64 = 0_usize;
            let mut n_i32 = 0_usize;
            for flat in &case.payload {
                match flat {
                    Flat::I64 => n_i64 += 1,
                    Flat::I32 => n_i32 += 1,
                }
            }
            max_i64 = max_i64.max(n_i64);
            max_i32 = max_i32.max(n_i32);
        }
        let mut out = Vec::with_capacity(max_i64 + max_i32);
        out.extend(std::iter::repeat_n(Flat::I64, max_i64));
        out.extend(std::iter::repeat_n(Flat::I32, max_i32));
        out
    }

    pub(crate) fn flat_types(&self) -> Vec<Flat> {
        let mut flat = vec![Flat::I32];
        flat.extend(self.payload_types());
        flat
    }

    pub(crate) fn case(&self, name: &str) -> Option<&EnumCaseLayout> {
        self.cases.iter().find(|case| case.name == name)
    }
}

pub(crate) struct EnumCaseLayout {
    pub name: String,
    pub payload: Vec<Flat>,
    /// 1-based slot indices (relative to the enum value's discriminant slot 0)
    /// for each flat slot of this case's payload, in field order.
    pub payload_slots: Vec<usize>,
    /// Per-field 1-based slot indices (a `Text`/`Bytes` field owns 2 slots).
    pub field_slots: Vec<Vec<usize>>,
}

impl ScriptAbi {
    /// Parses the embedded Script WIT and derives the frozen layout table.
    ///
    /// # Panics
    ///
    /// Panics only if the repository-frozen WIT no longer declares the exact
    /// `sico:script/program@0.1.0` boundary; unit tests pin that contract.
    #[allow(clippy::similar_names)]
    pub(crate) fn load() -> Self {
        let mut resolve = Resolve::default();
        let package = resolve
            .push_str("world.wit", SCRIPT_WIT)
            .expect("frozen Script WIT must parse");
        let package_name = &resolve.packages[package].name;
        assert!(
            package_name.namespace == "sico"
                && package_name.name == "script"
                && package_name.version.as_ref().is_some_and(|version| {
                    version.major == 0 && version.minor == 1 && version.patch == 0
                }),
            "Script WIT package must be exactly sico:script@0.1.0"
        );
        let interface = resolve.packages[package]
            .interfaces
            .iter()
            .find_map(|(name, id)| (name == "types").then_some(*id))
            .expect("Script WIT must declare the types interface");
        let interface = &resolve.interfaces[interface];
        let type_id = |name: &str| -> TypeId {
            interface
                .types
                .get(name)
                .copied()
                .unwrap_or_else(|| panic!("Script WIT must declare {name}"))
        };
        let input_id = type_id("script-input");
        let output_id = type_id("script-output");
        let error_id = type_id("script-error");
        let code_id = type_id("script-error-code");
        assert!(
            interface.types.len() == 4,
            "Script WIT types interface must stay minimal"
        );

        let mut sizes = SizeAlign::default();
        sizes.fill(&resolve);
        let input = record_layout(&resolve, &sizes, input_id);
        let output = record_layout(&resolve, &sizes, output_id);
        let error = record_layout(&resolve, &sizes, error_id);
        let error_tags = enum_tags(&resolve, code_id);
        let http_response = http_response_layout(&resolve, &sizes, package);
        let http2_response = RecordLayout {
            size: 16,
            align: 8,
            flat: vec![Flat::I64, Flat::I32, Flat::I32],
            fields: vec![
                FieldLayout {
                    name: "status".to_owned(),
                    byte_offset: 0,
                    slot_start: 0,
                    slot_len: 1,
                },
                FieldLayout {
                    name: "body".to_owned(),
                    byte_offset: 8,
                    slot_start: 1,
                    slot_len: 2,
                },
            ],
        };

        let (result_size, result_payload_offset) = {
            let payload_align = output.align.max(error.align);
            let payload_offset = align_to(1, payload_align);
            let payload_size = output.size.max(error.size);
            (
                align_to(payload_offset + payload_size, payload_align),
                payload_offset,
            )
        };

        validate_program_world(&resolve, package, input_id, output_id, error_id);

        Self {
            input,
            output,
            error,
            http_response,
            http2_response,
            error_tags,
            result_size,
            result_payload_offset,
            user_records: BTreeMap::new(),
            user_enums: BTreeMap::new(),
        }
    }

    /// RFC-0056 D2: register the module's declared enum types for internal
    /// layouts. Mirrors `register_user_records`: a case whose payload type
    /// does not flatten leaves the WHOLE enum unregistered, so every
    /// consumer keeps the honest typed refusal instead of guessing a
    /// layout. Payload-less cases flatten to an empty payload.
    pub(crate) fn register_user_enums(
        &mut self,
        enums: &BTreeMap<String, Vec<sico_ir::EnumVariant>>,
    ) {
        for (name, variants) in enums {
            if self.user_enums.contains_key(name) {
                continue;
            }
            let mut flattenable = true;
            let mut cases = Vec::new();
            let mut raw_fields: Vec<Vec<Vec<Flat>>> = Vec::new();
            for variant in variants {
                let mut payload = Vec::new();
                let mut fields = Vec::new();
                for ty in &variant.payload {
                    if let Some(flat) = self.flat_ir_types(ty) {
                        payload.extend(flat.iter().copied());
                        fields.push(flat);
                    } else {
                        flattenable = false;
                        break;
                    }
                }
                if !flattenable {
                    break;
                }
                raw_fields.push(fields);
                cases.push(EnumCaseLayout {
                    name: variant.name.clone(),
                    payload,
                    payload_slots: Vec::new(),
                    field_slots: Vec::new(),
                });
            }
            if flattenable {
                let mut layout = EnumLayout { cases };
                let payload_union = layout.payload_types();
                let i64_count = payload_union
                    .iter()
                    .filter(|flat| matches!(flat, Flat::I64))
                    .count();
                for (case, fields) in layout.cases.iter_mut().zip(raw_fields) {
                    let mut next_i64 = 1_usize;
                    let mut next_i32 = 1 + i64_count;
                    for field in fields {
                        let mut slots = Vec::with_capacity(field.len());
                        for flat in field {
                            match flat {
                                Flat::I64 => {
                                    slots.push(next_i64);
                                    next_i64 += 1;
                                }
                                Flat::I32 => {
                                    slots.push(next_i32);
                                    next_i32 += 1;
                                }
                            }
                        }
                        case.payload_slots.extend_from_slice(&slots);
                        case.field_slots.push(slots);
                    }
                }
                self.user_enums.insert(name.clone(), layout);
            }
        }
    }

    /// RFC-0047 D4 (STEP-0272): register the module's declared record types
    /// so `flat_ir_types`/`record` flatten user records to their declared
    /// field sequence. Declaration order is preserved by the caller (IR
    /// `Module.records`); a field whose type does not flatten (for example
    /// a record used before its declaration, or a field type outside the
    /// Script v0 boundary shapes) leaves the whole record unregistered, so
    /// every consumer keeps the honest typed refusal instead of guessing a
    /// layout.
    pub(crate) fn register_user_records(
        &mut self,
        records: &BTreeMap<String, Vec<sico_ir::RecordField>>,
    ) {
        for (name, fields) in records {
            if self.user_records.contains_key(name) {
                continue;
            }
            let mut flat = Vec::new();
            let mut layouts = Vec::new();
            let mut flattenable = true;
            for field in fields {
                if let Some(field_flat) = self.flat_ir_types(&field.ty) {
                    let slot_start = flat.len();
                    flat.extend(field_flat.iter().copied());
                    layouts.push(FieldLayout {
                        name: field.name.clone(),
                        byte_offset: u32::try_from(slot_start * 8).unwrap_or(u32::MAX),
                        slot_start,
                        slot_len: field_flat.len(),
                    });
                } else {
                    flattenable = false;
                    break;
                }
            }
            if flattenable {
                self.user_records.insert(
                    name.clone(),
                    RecordLayout {
                        size: u32::try_from(flat.len() * 8).unwrap_or(u32::MAX),
                        align: 8,
                        flat,
                        fields: layouts,
                    },
                );
            }
        }
    }

    /// Flat local slots for one IR type inside a Script program, or `None`
    /// when the type is outside the accepted Script v0 boundary shapes.
    ///
    /// sequential-v1 (RFC-0036 §5.4): `Task[T]`/`Future[T]` are
    /// representation-identical to the resolved `T`, and a task-collect list
    /// `List[Task[T]]` is representation-identical to `List[T]`.
    pub(crate) fn flat_ir_types(&self, ty: &sico_ir::Type) -> Option<Vec<Flat>> {
        match ty {
            sico_ir::Type::Bool => Some(vec![Flat::I32]),
            sico_ir::Type::I64 | sico_ir::Type::U64 => Some(vec![Flat::I64]),
            // A `Text`/`Bytes` is the canonical `(ptr, len)` pair.
            // STEP-0131: an insertion-ordered map/set value shares the same
            // flat pair shape — `(entries table pointer, entry count)`;
            // entry slots carry the key (and value) scalars and only emitted
            // collection helpers dereference them.
            sico_ir::Type::String
            | sico_ir::Type::Bytes
            | sico_ir::Type::Map { .. }
            | sico_ir::Type::Set(_) => Some(vec![Flat::I32, Flat::I32]),
            sico_ir::Type::Task(inner) | sico_ir::Type::Future(inner) => self.flat_ir_types(inner),
            sico_ir::Type::List(element) => {
                let element = match element.as_ref() {
                    sico_ir::Type::Task(inner) | sico_ir::Type::Future(inner) => inner.as_ref(),
                    other => other,
                };
                // A list value is the `(table, count)` pair for every
                // executable element; numeric tables stride one 8-byte
                // little-endian slot per element (RFC-0046 D4).
                match element {
                    sico_ir::Type::String | sico_ir::Type::I64 | sico_ir::Type::U64 => {
                        Some(vec![Flat::I32, Flat::I32])
                    }
                    // RFC-0047 D5 (STEP-0274): `List[record]` rides the same
                    // `(table, count)` pair; RFC-0060 `DirEntry` / `WalkEntry`
                    // ride canonical ABI `(table, count)` pairs inline.
                    sico_ir::Type::Named(name) => self
                        .user_records
                        .get(name)
                        .filter(|record| {
                            record.flat.iter().all(|flat| matches!(flat, Flat::I64))
                                || matches!(name.as_str(), "DirEntry" | "WalkEntry")
                        })
                        .map(|_| vec![Flat::I32, Flat::I32]),
                    _ => None,
                }
            }
            // `sico.list.get`/`sico.map.get[K,I64]` results as spill cells:
            // tag, ok payload (ptr/len), and the numeric error tag. The
            // fixed-width `Result[I64|U64, NumericError]` form above stays
            // the packed two-slot [tag, payload] shape.
            sico_ir::Type::Result { ok, error }
                if matches!(ok.as_ref(), sico_ir::Type::String | sico_ir::Type::Bytes)
                    && matches!(error.as_ref(), sico_ir::Type::Named(name) if name == sico_ir::NUMERIC_ERROR_TYPE) =>
            {
                Some(vec![Flat::I32, Flat::I32, Flat::I32, Flat::I32])
            }
            sico_ir::Type::Named(name) if name == sico_ir::NUMERIC_ERROR_TYPE => {
                Some(vec![Flat::I32])
            }
            sico_ir::Type::Option(inner) => {
                let mut flat = vec![Flat::I32];
                flat.extend(self.flat_ir_types(inner)?);
                Some(flat)
            }
            sico_ir::Type::Named(name) => {
                if let Some(record) = self.user_records.get(name) {
                    return Some(record.flat.clone());
                }
                match name.as_str() {
                    "ScriptInput" => Some(self.input.flat.clone()),
                    "ScriptOutput" => Some(self.output.flat.clone()),
                    "ScriptError" => Some(self.error.flat.clone()),
                    "HttpResponse" => Some(self.http_response.flat.clone()),
                    "Http2Response" => Some(self.http2_response.flat.clone()),
                    // RFC-0030 stream handles and RFC-0061 child handles are Canonical ABI resource indices.
                    "ScriptErrorCode" | "InputStream" | "OutputStream" | "Child" => {
                        Some(vec![Flat::I32])
                    }
                    _ => self.user_enums.get(name).map(EnumLayout::flat_types),
                }
            }
            sico_ir::Type::Result { ok, error } if matches!(ok.as_ref(), sico_ir::Type::Unit) => {
                let mut flat = vec![Flat::I32];
                flat.extend(self.flat_ir_types(error)?);
                Some(flat)
            }
            sico_ir::Type::Result { ok, error } => {
                let mut flat = vec![Flat::I32];
                flat.extend(self.flat_ir_types(ok)?);
                flat.extend(self.flat_ir_types(error)?);
                Some(flat)
            }
            _ => None,
        }
    }

    /// Record field layout for a named Script record type.
    pub(crate) fn record(&self, name: &str) -> Option<&RecordLayout> {
        if let Some(record) = self.user_records.get(name) {
            return Some(record);
        }
        match name {
            "ScriptInput" => Some(&self.input),
            "ScriptOutput" => Some(&self.output),
            "ScriptError" => Some(&self.error),
            "HttpResponse" => Some(&self.http_response),
            "Http2Response" => Some(&self.http2_response),
            _ => None,
        }
    }
}

fn http_response_layout(resolve: &Resolve, sizes: &SizeAlign, package: PackageId) -> RecordLayout {
    let http_interface = resolve.packages[package]
        .interfaces
        .iter()
        .find_map(|(name, id)| (name == "http").then_some(*id))
        .expect("Script WIT must declare the http interface");
    let response_id = resolve.interfaces[http_interface]
        .types
        .get("response")
        .copied()
        .expect("Script WIT http must declare response");
    let response = record_layout(resolve, sizes, response_id);
    assert!(
        response.flat == [Flat::I64, Flat::I32, Flat::I32]
            && response.fields[0].name == "status"
            && response.fields[1].name == "body",
        "Script WIT http response must stay status/body"
    );
    response
}

fn validate_program_world(
    resolve: &Resolve,
    package: PackageId,
    input_id: TypeId,
    output_id: TypeId,
    error_id: TypeId,
) {
    let world = resolve.packages[package]
        .worlds
        .iter()
        .find_map(|(name, id)| (name == "program").then_some(*id))
        .expect("Script WIT must declare the program world");
    let run = resolve.worlds[world]
        .exports
        .iter()
        .find_map(|(key, item)| match key {
            wit_parser::WorldKey::Name(name) if name == "run" => Some(item),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Script WIT world program must export run"));
    let WorldItem::Function(run) = run else {
        panic!("Script WIT run export must be a function");
    };
    assert!(
        run.params.len() == 1
            && run.params[0].name == "input"
            && matches!(&run.params[0].ty, Type::Id(id) if unwrap_alias(resolve, *id) == input_id),
        "Script WIT run must take input: script-input"
    );
    let Some(Type::Id(result_id)) = run.result else {
        panic!("Script WIT run must return a named result");
    };
    let TypeDefKind::Result(result) = &resolve.types[unwrap_alias(resolve, result_id)].kind else {
        panic!("Script WIT run result must be a result type");
    };
    assert!(
        result.ok.as_ref().is_some_and(
            |ok| matches!(ok, Type::Id(id) if unwrap_alias(resolve, *id) == output_id)
        ) && result.err.as_ref().is_some_and(
            |err| matches!(err, Type::Id(id) if unwrap_alias(resolve, *id) == error_id)
        ),
        "Script WIT run must return result<script-output, script-error>"
    );
}

fn align_to(value: u32, align: u32) -> u32 {
    debug_assert!(align.is_power_of_two());
    (value + (align - 1)) & !(align - 1)
}

/// Follows `use`-introduced type aliases to the underlying definition.
fn unwrap_alias(resolve: &Resolve, id: TypeId) -> TypeId {
    let mut current = id;
    while let TypeDefKind::Type(Type::Id(inner)) = resolve.types[current].kind {
        current = inner;
    }
    current
}

fn primitive_flat(ty: &Type) -> Option<(&'static str, u32, u32, Vec<Flat>)> {
    match ty {
        Type::String => Some(("string", 8, 4, vec![Flat::I32, Flat::I32])),
        Type::S64 => Some(("s64", 8, 8, vec![Flat::I64])),
        Type::U64 => Some(("u64", 8, 8, vec![Flat::I64])),
        _ => None,
    }
}

fn record_layout(resolve: &Resolve, sizes: &SizeAlign, id: TypeId) -> RecordLayout {
    let TypeDefKind::Record(record) = &resolve.types[id].kind else {
        panic!("Script WIT type must be a record");
    };
    let mut flat = Vec::new();
    let mut fields = Vec::new();
    let mut offset = 0_u32;
    let mut max_align = 1_u32;
    for field in &record.fields {
        let (size, align, field_flat) = field_layout(resolve, &field.ty);
        offset = align_to(offset, align);
        let slot_start = flat.len();
        flat.extend_from_slice(&field_flat);
        fields.push(FieldLayout {
            name: field.name.clone(),
            byte_offset: offset,
            slot_start,
            slot_len: field_flat.len(),
        });
        offset += size;
        max_align = max_align.max(align);
    }
    let size = align_to(offset, max_align);
    let expected = sizes.size(&Type::Id(id)).size_wasm32();
    assert!(
        u32::try_from(expected).is_ok_and(|expected| expected == size),
        "record layout must match wit-parser SizeAlign"
    );
    RecordLayout {
        size,
        align: max_align,
        flat,
        fields,
    }
}

fn field_layout(resolve: &Resolve, ty: &Type) -> (u32, u32, Vec<Flat>) {
    if let Some((_, size, align, flat)) = primitive_flat(ty) {
        return (size, align, flat);
    }
    let Type::Id(id) = ty else {
        panic!("unsupported Script WIT field type {ty:?}");
    };
    match &resolve.types[*id].kind {
        TypeDefKind::List(element) => {
            assert!(
                matches!(element, Type::U8 | Type::String),
                "Script WIT lists stay bounded to u8 and string elements"
            );
            (8, 4, vec![Flat::I32, Flat::I32])
        }
        TypeDefKind::Enum(enum_type) => {
            assert!(
                enum_type.cases.len() <= 256,
                "Script WIT enums keep one-byte discriminants"
            );
            (1, 1, vec![Flat::I32])
        }
        other => panic!("unsupported Script WIT field type {other:?}"),
    }
}

fn enum_tags(resolve: &Resolve, id: TypeId) -> BTreeMap<String, i32> {
    let TypeDefKind::Enum(enum_type) = &resolve.types[id].kind else {
        panic!("script-error-code must be an enum");
    };
    enum_type
        .cases
        .iter()
        .enumerate()
        .map(|(index, case)| {
            (
                case.name.clone(),
                i32::try_from(index).expect("enum case count is bounded"),
            )
        })
        .collect()
}

/// Declares the frozen `sico:script/types@0.1.0` instance type. Mirrors the
/// STEP-0076 prototype: exporting a type inside an instance type occupies one
/// type index holding the named id, so each type is exported right after its
/// declaration and every later reference points at the export index.
#[must_use]
pub fn script_types_instance() -> InstanceType {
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

/// Shared transport memory and bump allocator for the fs-enabled program
/// shape. The program core imports both, so host-lowered fs calls marshal
/// strings/lists through the same linear memory the guest owns; `heap_base`
/// keeps the allocator above the program's static data segment.
fn fs_transport_module(heap_base: u32) -> Vec<u8> {
    let mut types = TypeSection::new();
    types.ty().function(
        [ValType::I32, ValType::I32, ValType::I32, ValType::I32],
        [ValType::I32],
    );
    let mut functions = FunctionSection::new();
    functions.function(0);
    let mut memories = MemorySection::new();
    memories.memory(MemoryType {
        minimum: u64::from(INITIAL_MEMORY_PAGES),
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
        &ConstExpr::i32_const(i32::try_from(heap_base).unwrap_or(i32::MAX)),
    );
    let mut exports = wasm_encoder::ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("realloc", ExportKind::Func, 0);
    // aligned = (bump + align - 1) & -align; trap on wrap, ceiling cross, or
    // refused on-demand `memory.grow`.
    let mut realloc = Function::new(vec![(3, ValType::I32)]);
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
        Instruction::If(wasm_encoder::BlockType::Empty),
        Instruction::Unreachable,
        Instruction::End,
        Instruction::LocalGet(5),
        Instruction::I32Const(i32::try_from(ARENA_LIMIT).unwrap_or(i32::MAX)),
        Instruction::I32GtU,
        Instruction::If(wasm_encoder::BlockType::Empty),
        Instruction::Unreachable,
        Instruction::End,
    ] {
        realloc.instruction(&instruction);
    }
    emit_ensure_memory_end(&mut realloc, 5, 6);
    for instruction in [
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

/// Instance type of `sico:script/fs-read@0.1.0` (read + exists).
fn fs_read_instance() -> InstanceType {
    let mut types = InstanceType::new();
    types.ty().defined_type().list(PrimitiveValType::U8);
    types.ty().defined_type().result(
        Some(ComponentValType::Type(0)),
        Some(ComponentValType::Primitive(PrimitiveValType::String)),
    );
    types.ty().defined_type().result(
        Some(ComponentValType::Primitive(PrimitiveValType::Bool)),
        Some(ComponentValType::Primitive(PrimitiveValType::String)),
    );
    types
        .ty()
        .function()
        .params([(
            "path",
            ComponentValType::Primitive(PrimitiveValType::String),
        )])
        .result(Some(ComponentValType::Type(1)));
    types
        .ty()
        .function()
        .params([(
            "path",
            ComponentValType::Primitive(PrimitiveValType::String),
        )])
        .result(Some(ComponentValType::Type(2)));
    types.export("read", ComponentTypeRef::Func(3));
    types.export("exists", ComponentTypeRef::Func(4));
    types
}

/// Instance type of `sico:script/fs-write@0.1.0` (write).
fn fs_write_instance() -> InstanceType {
    let mut types = InstanceType::new();
    types.ty().defined_type().list(PrimitiveValType::U8);
    types.ty().defined_type().result(
        None,
        Some(ComponentValType::Primitive(PrimitiveValType::String)),
    );
    types
        .ty()
        .function()
        .params([
            (
                "path",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
            ("content", ComponentValType::Type(0)),
        ])
        .result(Some(ComponentValType::Type(1)));
    types.export("write", ComponentTypeRef::Func(2));
    types
}

/// Instance type of `sico:script/http@0.2.0` (RFC-0037) restricted to the
/// buffered one-shot `request` — the only surface STEP-0136 emits from
/// source. Index bookkeeping mirrors the proven runner fixture: resource
/// exports consume one type index, `ty()` consumes one, `Eq` alias exports
/// consume one, `Func` exports consume none.
fn http2_instance() -> InstanceType {
    let mut types = InstanceType::new();
    // 0: resource response-body (declared, unused by the buffered slice)
    types.export(
        "response-body",
        ComponentTypeRef::Type(TypeBounds::SubResource),
    );
    // 1 ty list<u8>; 2 alias byte-list
    types.ty().defined_type().list(PrimitiveValType::U8);
    types.export("byte-list", ComponentTypeRef::Type(TypeBounds::Eq(1)));
    // 3 ty header; 4 alias header
    types.ty().defined_type().record([
        (
            "name",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        (
            "value",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
    ]);
    types.export("header", ComponentTypeRef::Type(TypeBounds::Eq(3)));
    // 5 ty list<header>; 6 alias header-list
    types.ty().defined_type().list(ComponentValType::Type(4));
    types.export("header-list", ComponentTypeRef::Type(TypeBounds::Eq(5)));
    // 7 ty http-error; 8 alias http-error
    types
        .ty()
        .defined_type()
        .enum_type(HTTP2_ERROR_TEXTS.iter().copied());
    types.export("http-error", ComponentTypeRef::Type(TypeBounds::Eq(7)));
    // 9 ty options; 10 alias options
    types.ty().defined_type().record([
        ("headers", ComponentValType::Type(6)),
        (
            "follow-redirects",
            ComponentValType::Primitive(PrimitiveValType::Bool),
        ),
        (
            "retry-idempotent",
            ComponentValType::Primitive(PrimitiveValType::Bool),
        ),
        (
            "timeout-ms",
            ComponentValType::Primitive(PrimitiveValType::U64),
        ),
    ]);
    types.export("options", ComponentTypeRef::Type(TypeBounds::Eq(9)));
    // 11 ty response-head (declared for parity, unused by `request`)
    types.ty().defined_type().record([
        ("status", ComponentValType::Primitive(PrimitiveValType::S64)),
        ("headers", ComponentValType::Type(6)),
    ]);
    types.export("response-head", ComponentTypeRef::Type(TypeBounds::Eq(11)));
    // 13 ty response; 14 alias response; 15 ty result<response, http-error>
    types.ty().defined_type().record([
        ("status", ComponentValType::Primitive(PrimitiveValType::S64)),
        ("headers", ComponentValType::Type(6)),
        ("body", ComponentValType::Type(2)),
    ]);
    types.export("response", ComponentTypeRef::Type(TypeBounds::Eq(13)));
    types.ty().defined_type().result(
        Some(ComponentValType::Type(14)),
        Some(ComponentValType::Type(8)),
    );
    let mut function = types.ty().function();
    function
        .params([
            (
                "method",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
            ("url", ComponentValType::Primitive(PrimitiveValType::String)),
            ("options", ComponentValType::Type(10)),
            ("body", ComponentValType::Type(2)),
        ])
        .result(Some(ComponentValType::Type(15)));
    types.export("request", ComponentTypeRef::Func(16));
    types
}

/// Instance type of `sico:script/path-picker@1.0.0` (STEP-0627, RFC-0055).
/// The WIT `result<option<string>, picker-error>` is presented to the guest
/// as the flattened `result<string, picker-error>` (empty ok string =
/// `cancelled`); the host seam keeps the `option` in its own WIT surface.
/// Filters are the flattened `list<string>` (one `"name|pattern"` pair per
/// entry), mirroring the `poll_event` Option-A flattening: the source-visible
/// surface grows no tuple type. Type indices are instance-local (each
/// `ty()` and each `Eq` alias export consumes one): 0 enum picker-error,
/// 1 alias picker-error, 2 list<string>, 3 alias filter-list,
/// 4 result<string,picker-error>, then `Func` exports 5=open, 6=save.
fn picker_instance() -> InstanceType {
    let mut types = InstanceType::new();
    types
        .ty()
        .defined_type()
        .enum_type(PICKER_ERROR_TEXTS.iter().copied());
    types.export("picker-error", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    types
        .ty()
        .defined_type()
        .list(ComponentValType::Primitive(PrimitiveValType::String));
    types.export("filter-list", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    types.ty().defined_type().result(
        Some(ComponentValType::Primitive(PrimitiveValType::String)),
        Some(ComponentValType::Type(1)),
    );

    let mut open = types.ty().function();
    open.params(vec![
        (
            "title",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("filters", ComponentValType::Type(2)),
    ]);
    open.result(Some(ComponentValType::Type(4)));
    types.export("open", ComponentTypeRef::Func(5));

    let mut save = types.ty().function();
    save.params(vec![
        (
            "title",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        (
            "suggested-name",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("filters", ComponentValType::Type(2)),
    ]);
    save.result(Some(ComponentValType::Type(4)));
    types.export("save", ComponentTypeRef::Func(6));
    types
}

/// Instance type of `sico:script/ui@1.0.0` (STEP-0628, RFC-0052 §2 +
/// Amendment A1). Unlike the picker slice, this encodes the WIT *exactly*
/// (the source-slice flattening happens on the guest side in codegen, not in
/// the component type): `ui-handle`/`ui-selection` records, the `ui-event`
/// variant, and `option<ui-event>` for `poll-event` all ride the real WIT
/// shapes, because that is what `runner/sico-runner/src/ui.rs::link_ui`
/// canonicalizes against.
///
/// Type indices are instance-local (each `ty()` consumes one, each `Eq` alias
/// export consumes one, `Func` exports consume none):
///   0 record ui-handle; 1 alias ui-handle;
///   2 enum ui-error; 3 alias ui-error;
///   4 record ui-selection; 5 alias ui-selection;
///   6 variant ui-event; 7 alias ui-event;
///   8 option<ui-event>;
///   9 result<ui-handle, ui-error>; 10 list<string>; 11 list<u8>;
///   12 result<bool, ui-error>;
///   13 window; 14 column; 15 row; 16 text; 17 button; 18 dropdown;
///   19 image-preview; 20 progress; 21 set-text; 22 set-progress;
///   23 draw-image; 24 poll-event; 25 run.
#[must_use]
#[allow(clippy::too_many_lines)]
fn ui_instance(version: UiVersion) -> InstanceType {
    let extended = version != UiVersion::V1_0;
    let v2 = version == UiVersion::V2_0;
    let function_base = if v2 {
        16
    } else if extended {
        15
    } else {
        13
    };
    let mut types = InstanceType::new();
    types
        .ty()
        .defined_type()
        .record([("id", ComponentValType::Primitive(PrimitiveValType::U64))]);
    types.export("ui-handle", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    types
        .ty()
        .defined_type()
        .enum_type(version.error_texts().iter().copied());
    types.export("ui-error", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    types.ty().defined_type().record([
        ("handle", ComponentValType::Type(1)),
        ("index", ComponentValType::Primitive(PrimitiveValType::U64)),
    ]);
    types.export("ui-selection", ComponentTypeRef::Type(TypeBounds::Eq(4)));
    let mut events = vec![
        ("click", Some(ComponentValType::Type(1))),
        ("select", Some(ComponentValType::Type(5))),
        ("closed", None),
    ];
    if extended {
        events.push(("focus", Some(ComponentValType::Type(1))));
    }
    if v2 {
        events.push((
            "text-change",
            Some(ComponentValType::Primitive(PrimitiveValType::String)),
        ));
        events.push((
            "text-submit",
            Some(ComponentValType::Primitive(PrimitiveValType::String)),
        ));
        events.push(("toggle", Some(ComponentValType::Type(1))));
        events.push((
            "slider-change",
            Some(ComponentValType::Primitive(PrimitiveValType::S64)),
        ));
        events.push((
            "tab-change",
            Some(ComponentValType::Primitive(PrimitiveValType::U64)),
        ));
    }
    types.ty().defined_type().variant(events);
    types.export("ui-event", ComponentTypeRef::Type(TypeBounds::Eq(6)));
    types.ty().defined_type().option(ComponentValType::Type(7));
    types.ty().defined_type().result(
        Some(ComponentValType::Type(1)),
        Some(ComponentValType::Type(3)),
    );
    types.ty().defined_type().list(PrimitiveValType::String);
    types.ty().defined_type().list(PrimitiveValType::U8);
    types.ty().defined_type().result(
        Some(ComponentValType::Primitive(PrimitiveValType::Bool)),
        Some(ComponentValType::Type(3)),
    );
    if extended {
        types
            .ty()
            .defined_type()
            .enum_type(["primary", "secondary"]);
        types.export("ui-role", ComponentTypeRef::Type(TypeBounds::Eq(13)));
    }
    if v2 {
        types.ty().defined_type().result(
            Some(ComponentValType::Primitive(PrimitiveValType::String)),
            Some(ComponentValType::Type(3)),
        );
    }

    let mut window = types.ty().function();
    window.params(vec![
        (
            "title",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("width", ComponentValType::Primitive(PrimitiveValType::S64)),
        ("height", ComponentValType::Primitive(PrimitiveValType::S64)),
    ]);
    window.result(Some(ComponentValType::Type(9)));
    types.export("window", ComponentTypeRef::Func(function_base));

    let mut column = types.ty().function();
    column.params(vec![("parent", ComponentValType::Type(1))]);
    column.result(Some(ComponentValType::Type(9)));
    types.export("column", ComponentTypeRef::Func(function_base + 1));

    let mut row = types.ty().function();
    row.params(vec![("parent", ComponentValType::Type(1))]);
    row.result(Some(ComponentValType::Type(9)));
    types.export("row", ComponentTypeRef::Func(function_base + 2));

    let mut text = types.ty().function();
    text.params(vec![
        ("parent", ComponentValType::Type(1)),
        (
            "content",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
    ]);
    text.result(Some(ComponentValType::Type(9)));
    types.export("text", ComponentTypeRef::Func(function_base + 3));

    let mut button = types.ty().function();
    button.params(vec![
        ("parent", ComponentValType::Type(1)),
        (
            "label",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
    ]);
    button.result(Some(ComponentValType::Type(9)));
    types.export("button", ComponentTypeRef::Func(function_base + 4));

    let mut dropdown = types.ty().function();
    dropdown.params(vec![
        ("parent", ComponentValType::Type(1)),
        ("options", ComponentValType::Type(10)),
    ]);
    dropdown.result(Some(ComponentValType::Type(9)));
    types.export("dropdown", ComponentTypeRef::Func(function_base + 5));

    let mut image_preview = types.ty().function();
    image_preview.params(vec![
        ("parent", ComponentValType::Type(1)),
        ("w", ComponentValType::Primitive(PrimitiveValType::U64)),
        ("h", ComponentValType::Primitive(PrimitiveValType::U64)),
    ]);
    image_preview.result(Some(ComponentValType::Type(9)));
    types.export("image-preview", ComponentTypeRef::Func(function_base + 6));

    let mut progress = types.ty().function();
    progress.params(vec![("parent", ComponentValType::Type(1))]);
    progress.result(Some(ComponentValType::Type(9)));
    types.export("progress", ComponentTypeRef::Func(function_base + 7));

    let mut set_text = types.ty().function();
    set_text.params(vec![
        ("handle", ComponentValType::Type(1)),
        (
            "content",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
    ]);
    set_text.result(Some(ComponentValType::Type(12)));
    types.export("set-text", ComponentTypeRef::Func(function_base + 8));

    let mut set_progress = types.ty().function();
    set_progress.params(vec![
        ("handle", ComponentValType::Type(1)),
        ("done", ComponentValType::Primitive(PrimitiveValType::U64)),
        ("of", ComponentValType::Primitive(PrimitiveValType::U64)),
    ]);
    set_progress.result(Some(ComponentValType::Type(12)));
    types.export("set-progress", ComponentTypeRef::Func(function_base + 9));

    let mut draw_image = types.ty().function();
    draw_image.params(vec![
        ("handle", ComponentValType::Type(1)),
        ("w", ComponentValType::Primitive(PrimitiveValType::U64)),
        ("h", ComponentValType::Primitive(PrimitiveValType::U64)),
        ("pixels", ComponentValType::Type(11)),
    ]);
    draw_image.result(Some(ComponentValType::Type(12)));
    types.export("draw-image", ComponentTypeRef::Func(function_base + 10));

    let mut poll_event = types.ty().function();
    poll_event.params(Vec::<(&str, ComponentValType)>::new());
    poll_event.result(Some(ComponentValType::Type(8)));
    types.export("poll-event", ComponentTypeRef::Func(function_base + 11));

    let mut ui_run = types.ty().function();
    ui_run.params(Vec::<(&str, ComponentValType)>::new());
    ui_run.result(Some(ComponentValType::Type(12)));
    types.export("run", ComponentTypeRef::Func(function_base + 12));

    if extended {
        let mut set_enabled = types.ty().function();
        set_enabled.params(vec![
            ("handle", ComponentValType::Type(1)),
            (
                "enabled",
                ComponentValType::Primitive(PrimitiveValType::Bool),
            ),
        ]);
        set_enabled.result(Some(ComponentValType::Type(12)));
        types.export("set-enabled", ComponentTypeRef::Func(function_base + 13));

        let mut set_focus = types.ty().function();
        set_focus.params(vec![("handle", ComponentValType::Type(1))]);
        set_focus.result(Some(ComponentValType::Type(12)));
        types.export("set-focus", ComponentTypeRef::Func(function_base + 14));

        let mut wait_event = types.ty().function();
        wait_event.params(vec![(
            "timeout-ms",
            ComponentValType::Primitive(PrimitiveValType::U64),
        )]);
        wait_event.result(Some(ComponentValType::Type(8)));
        types.export("wait-event", ComponentTypeRef::Func(function_base + 15));

        let mut button_role = types.ty().function();
        button_role.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "label",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
            ("role", ComponentValType::Type(14)),
        ]);
        button_role.result(Some(ComponentValType::Type(9)));
        types.export("button-role", ComponentTypeRef::Func(function_base + 16));
    }
    if v2 {
        let mut card = types.ty().function();
        card.params(vec![("parent", ComponentValType::Type(1))]);
        card.result(Some(ComponentValType::Type(9)));
        types.export("card", ComponentTypeRef::Func(function_base + 17));

        let mut divider = types.ty().function();
        divider.params(vec![("parent", ComponentValType::Type(1))]);
        divider.result(Some(ComponentValType::Type(9)));
        types.export("divider", ComponentTypeRef::Func(function_base + 18));

        let mut checkbox = types.ty().function();
        checkbox.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "label",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
        ]);
        checkbox.result(Some(ComponentValType::Type(9)));
        types.export("checkbox", ComponentTypeRef::Func(function_base + 19));

        let mut toggle = types.ty().function();
        toggle.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "label",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
        ]);
        toggle.result(Some(ComponentValType::Type(9)));
        types.export("toggle", ComponentTypeRef::Func(function_base + 20));

        let mut slider = types.ty().function();
        slider.params(vec![
            ("parent", ComponentValType::Type(1)),
            ("min", ComponentValType::Primitive(PrimitiveValType::S64)),
            ("max", ComponentValType::Primitive(PrimitiveValType::S64)),
            ("value", ComponentValType::Primitive(PrimitiveValType::S64)),
        ]);
        slider.result(Some(ComponentValType::Type(9)));
        types.export("slider", ComponentTypeRef::Func(function_base + 21));

        let mut text_input = types.ty().function();
        text_input.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "placeholder",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
        ]);
        text_input.result(Some(ComponentValType::Type(9)));
        types.export("text-input", ComponentTypeRef::Func(function_base + 22));

        let mut scroll = types.ty().function();
        scroll.params(vec![
            ("parent", ComponentValType::Type(1)),
            ("width", ComponentValType::Primitive(PrimitiveValType::S64)),
            ("height", ComponentValType::Primitive(PrimitiveValType::S64)),
        ]);
        scroll.result(Some(ComponentValType::Type(9)));
        types.export("scroll", ComponentTypeRef::Func(function_base + 23));

        let mut tabs = types.ty().function();
        tabs.params(vec![("parent", ComponentValType::Type(1))]);
        tabs.result(Some(ComponentValType::Type(9)));
        types.export("tabs", ComponentTypeRef::Func(function_base + 24));

        let mut set_checked = types.ty().function();
        set_checked.params(vec![
            ("handle", ComponentValType::Type(1)),
            (
                "checked",
                ComponentValType::Primitive(PrimitiveValType::Bool),
            ),
        ]);
        set_checked.result(Some(ComponentValType::Type(12)));
        types.export("set-checked", ComponentTypeRef::Func(function_base + 25));

        let mut set_value = types.ty().function();
        set_value.params(vec![
            ("handle", ComponentValType::Type(1)),
            ("value", ComponentValType::Primitive(PrimitiveValType::S64)),
        ]);
        set_value.result(Some(ComponentValType::Type(12)));
        types.export("set-value", ComponentTypeRef::Func(function_base + 26));

        let mut set_scroll_offset = types.ty().function();
        set_scroll_offset.params(vec![
            ("handle", ComponentValType::Type(1)),
            ("x", ComponentValType::Primitive(PrimitiveValType::U64)),
            ("y", ComponentValType::Primitive(PrimitiveValType::U64)),
        ]);
        set_scroll_offset.result(Some(ComponentValType::Type(12)));
        types.export(
            "set-scroll-offset",
            ComponentTypeRef::Func(function_base + 27),
        );

        let mut set_active_tab = types.ty().function();
        set_active_tab.params(vec![
            ("handle", ComponentValType::Type(1)),
            ("index", ComponentValType::Primitive(PrimitiveValType::U64)),
        ]);
        set_active_tab.result(Some(ComponentValType::Type(12)));
        types.export("set-active-tab", ComponentTypeRef::Func(function_base + 28));

        let mut set_text_role = types.ty().function();
        set_text_role.params(vec![
            ("handle", ComponentValType::Type(1)),
            ("role", ComponentValType::Primitive(PrimitiveValType::U64)),
        ]);
        set_text_role.result(Some(ComponentValType::Type(12)));
        types.export("set-text-role", ComponentTypeRef::Func(function_base + 29));

        let mut badge = types.ty().function();
        badge.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "label",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
            ("tone", ComponentValType::Primitive(PrimitiveValType::U64)),
        ]);
        badge.result(Some(ComponentValType::Type(9)));
        types.export("badge", ComponentTypeRef::Func(function_base + 30));

        let mut radio_group = types.ty().function();
        radio_group.params(vec![
            ("parent", ComponentValType::Type(1)),
            ("options", ComponentValType::Type(10)),
        ]);
        radio_group.result(Some(ComponentValType::Type(9)));
        types.export("radio-group", ComponentTypeRef::Func(function_base + 31));

        let mut set_selected = types.ty().function();
        set_selected.params(vec![
            ("handle", ComponentValType::Type(1)),
            ("index", ComponentValType::Primitive(PrimitiveValType::U64)),
        ]);
        set_selected.result(Some(ComponentValType::Type(12)));
        types.export("set-selected", ComponentTypeRef::Func(function_base + 32));

        let mut spacer = types.ty().function();
        spacer.params(vec![
            ("parent", ComponentValType::Type(1)),
            ("size", ComponentValType::Primitive(PrimitiveValType::S64)),
        ]);
        spacer.result(Some(ComponentValType::Type(9)));
        types.export("spacer", ComponentTypeRef::Func(function_base + 33));

        let mut set_theme = types.ty().function();
        set_theme.params(vec![(
            "name",
            ComponentValType::Primitive(PrimitiveValType::String),
        )]);
        set_theme.result(Some(ComponentValType::Type(12)));
        types.export("set-theme", ComponentTypeRef::Func(function_base + 34));

        let mut split = types.ty().function();
        split.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "left-width",
                ComponentValType::Primitive(PrimitiveValType::S64),
            ),
        ]);
        split.result(Some(ComponentValType::Type(9)));
        types.export("split", ComponentTypeRef::Func(function_base + 35));

        let mut nav_list = types.ty().function();
        nav_list.params(vec![
            ("parent", ComponentValType::Type(1)),
            ("items", ComponentValType::Type(10)),
        ]);
        nav_list.result(Some(ComponentValType::Type(9)));
        types.export("nav-list", ComponentTypeRef::Func(function_base + 36));

        let mut table = types.ty().function();
        table.params(vec![
            ("parent", ComponentValType::Type(1)),
            ("columns", ComponentValType::Type(10)),
            (
                "visible-rows",
                ComponentValType::Primitive(PrimitiveValType::U64),
            ),
        ]);
        table.result(Some(ComponentValType::Type(9)));
        types.export("table", ComponentTypeRef::Func(function_base + 37));

        let mut set_table_rows = types.ty().function();
        set_table_rows.params(vec![
            ("handle", ComponentValType::Type(1)),
            (
                "rows-tsv",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
        ]);
        set_table_rows.result(Some(ComponentValType::Type(12)));
        types.export("set-table-rows", ComponentTypeRef::Func(function_base + 38));

        let mut tree_view = types.ty().function();
        tree_view.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "visible-rows",
                ComponentValType::Primitive(PrimitiveValType::U64),
            ),
        ]);
        tree_view.result(Some(ComponentValType::Type(9)));
        types.export("tree-view", ComponentTypeRef::Func(function_base + 39));

        let mut set_tree_items = types.ty().function();
        set_tree_items.params(vec![
            ("handle", ComponentValType::Type(1)),
            (
                "items-spec",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
        ]);
        set_tree_items.result(Some(ComponentValType::Type(12)));
        types.export("set-tree-items", ComponentTypeRef::Func(function_base + 40));

        let mut text_area = types.ty().function();
        text_area.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "placeholder",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
            ("rows", ComponentValType::Primitive(PrimitiveValType::U64)),
        ]);
        text_area.result(Some(ComponentValType::Type(9)));
        types.export("text-area", ComponentTypeRef::Func(function_base + 41));

        let mut context_menu = types.ty().function();
        context_menu.params(vec![
            ("parent", ComponentValType::Type(1)),
            ("options", ComponentValType::Type(10)),
        ]);
        context_menu.result(Some(ComponentValType::Type(9)));
        types.export("context-menu", ComponentTypeRef::Func(function_base + 42));

        let mut open_context_menu = types.ty().function();
        open_context_menu.params(vec![
            ("handle", ComponentValType::Type(1)),
            ("x", ComponentValType::Primitive(PrimitiveValType::S64)),
            ("y", ComponentValType::Primitive(PrimitiveValType::S64)),
        ]);
        open_context_menu.result(Some(ComponentValType::Type(12)));
        types.export(
            "open-context-menu",
            ComponentTypeRef::Func(function_base + 43),
        );

        let mut modal = types.ty().function();
        modal.params(vec![
            ("parent", ComponentValType::Type(1)),
            (
                "title",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
        ]);
        modal.result(Some(ComponentValType::Type(9)));
        types.export("modal", ComponentTypeRef::Func(function_base + 44));

        let mut set_modal_open = types.ty().function();
        set_modal_open.params(vec![
            ("handle", ComponentValType::Type(1)),
            ("open", ComponentValType::Primitive(PrimitiveValType::Bool)),
        ]);
        set_modal_open.result(Some(ComponentValType::Type(12)));
        types.export("set-modal-open", ComponentTypeRef::Func(function_base + 45));

        let mut toast = types.ty().function();
        toast.params(vec![("parent", ComponentValType::Type(1))]);
        toast.result(Some(ComponentValType::Type(9)));
        types.export("toast", ComponentTypeRef::Func(function_base + 46));

        let mut toast_push = types.ty().function();
        toast_push.params(vec![
            ("handle", ComponentValType::Type(1)),
            (
                "message",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
            ("tone", ComponentValType::Primitive(PrimitiveValType::U64)),
        ]);
        toast_push.result(Some(ComponentValType::Type(12)));
        types.export("toast-push", ComponentTypeRef::Func(function_base + 47));

        let mut toast_clear = types.ty().function();
        toast_clear.params(vec![("handle", ComponentValType::Type(1))]);
        toast_clear.result(Some(ComponentValType::Type(12)));
        types.export("toast-clear", ComponentTypeRef::Func(function_base + 48));

        let mut set_window_title = types.ty().function();
        set_window_title.params(vec![(
            "title",
            ComponentValType::Primitive(PrimitiveValType::String),
        )]);
        set_window_title.result(Some(ComponentValType::Type(12)));
        types.export(
            "set-window-title",
            ComponentTypeRef::Func(function_base + 49),
        );

        let mut set_window_state = types.ty().function();
        set_window_state.params(vec![(
            "state",
            ComponentValType::Primitive(PrimitiveValType::U64),
        )]);
        set_window_state.result(Some(ComponentValType::Type(12)));
        types.export(
            "set-window-state",
            ComponentTypeRef::Func(function_base + 50),
        );

        let mut tray_set = types.ty().function();
        tray_set.params(vec![(
            "tooltip",
            ComponentValType::Primitive(PrimitiveValType::String),
        )]);
        tray_set.result(Some(ComponentValType::Type(12)));
        types.export("tray-set", ComponentTypeRef::Func(function_base + 51));

        let mut tray_clear = types.ty().function();
        tray_clear.params(Vec::<(&str, ComponentValType)>::new());
        tray_clear.result(Some(ComponentValType::Type(12)));
        types.export("tray-clear", ComponentTypeRef::Func(function_base + 52));

        let mut clipboard_read = types.ty().function();
        clipboard_read.params(Vec::<(&str, ComponentValType)>::new());
        clipboard_read.result(Some(ComponentValType::Type(15)));
        types.export("clipboard-read", ComponentTypeRef::Func(function_base + 53));

        let mut clipboard_write = types.ty().function();
        clipboard_write.params(vec![(
            "text",
            ComponentValType::Primitive(PrimitiveValType::String),
        )]);
        clipboard_write.result(Some(ComponentValType::Type(12)));
        types.export(
            "clipboard-write",
            ComponentTypeRef::Func(function_base + 54),
        );

        let mut take_dropped_files = types.ty().function();
        take_dropped_files.params(Vec::<(&str, ComponentValType)>::new());
        take_dropped_files.result(Some(ComponentValType::Type(15)));
        types.export(
            "take-dropped-files",
            ComponentTypeRef::Func(function_base + 55),
        );
    }
    types
}

/// Instance type of the full `sico:script/env@1.2.0` interface (S1–S4,
/// RFC-0062).
/// Type/function index space:
///   0 enum env-error; 1 alias env-error;
///   2 enum os; 3 alias os;
///   4 enum arch; 5 alias arch;
///   6 record platform-tag; 7 alias platform-tag;
///   8 option<string>; 9 result<option<string>, env-error>;
///   10 list<string>;
///   11 get; 12 list-keys; 13 platform; 14 now-monotonic-ms; 15 elapsed-ms.
#[must_use]
fn env_instance() -> InstanceType {
    let mut instance = InstanceType::new();
    instance
        .ty()
        .defined_type()
        .enum_type(["denied", "invalid-input", "resource-limit", "io"]);
    instance.export("env-error", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    instance
        .ty()
        .defined_type()
        .enum_type(["windows", "linux", "macos", "unknown"]);
    instance.export("os", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    instance
        .ty()
        .defined_type()
        .enum_type(["x86-64", "aarch64", "unknown"]);
    instance.export("arch", ComponentTypeRef::Type(TypeBounds::Eq(4)));
    instance.ty().defined_type().record([
        ("os", ComponentValType::Type(3)),
        ("cpu", ComponentValType::Type(5)),
    ]);
    instance.export("platform-tag", ComponentTypeRef::Type(TypeBounds::Eq(6)));
    instance
        .ty()
        .defined_type()
        .option(PrimitiveValType::String);
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(8)),
        Some(ComponentValType::Type(1)),
    );
    instance.ty().defined_type().list(PrimitiveValType::String);

    let mut get = instance.ty().function();
    get.params([("key", ComponentValType::Primitive(PrimitiveValType::String))]);
    get.result(Some(ComponentValType::Type(9)));
    instance.export("get", ComponentTypeRef::Func(11));

    let mut list_keys = instance.ty().function();
    list_keys.params(Vec::<(&str, ComponentValType)>::new());
    list_keys.result(Some(ComponentValType::Type(10)));
    instance.export("list-keys", ComponentTypeRef::Func(12));

    let mut platform = instance.ty().function();
    platform.params(Vec::<(&str, ComponentValType)>::new());
    platform.result(Some(ComponentValType::Type(7)));
    instance.export("platform", ComponentTypeRef::Func(13));

    let mut now = instance.ty().function();
    now.params(Vec::<(&str, ComponentValType)>::new());
    now.result(Some(ComponentValType::Primitive(PrimitiveValType::U64)));
    instance.export("now-monotonic-ms", ComponentTypeRef::Func(14));

    let mut elapsed = instance.ty().function();
    elapsed.params(Vec::<(&str, ComponentValType)>::new());
    elapsed.result(Some(ComponentValType::Primitive(PrimitiveValType::U64)));
    instance.export("elapsed-ms", ComponentTypeRef::Func(15));
    instance
}

/// Instance type of `sico:script/fs-dir@1.2.0` (RFC-0060).
/// Type/function index space:
///   0 outer input-stream; 1 outer output-stream;
///   2 enum entry-kind; 3 alias entry-kind;
///   4 record dir-entry; 5 alias dir-entry;
///   6 record list-options; 7 alias list-options;
///   8 record file-info; 9 alias file-info;
///   10 record walk-options; 11 alias walk-options;
///   12 record walk-entry; 13 alias walk-entry;
///   14 enum dir-error; 15 alias dir-error;
///   16 list<dir-entry>; 17 result<list<dir-entry>, dir-error>;
///   18 result<file-info, dir-error>; 19 result<_, dir-error>;
///   20 list<walk-entry>; 21 result<list<walk-entry>, dir-error>;
///   22 own<input-stream>; 23 result<input-stream, dir-error>;
///   24 own<output-stream>; 25 result<output-stream, dir-error>;
///   26..33 exported functions.
#[must_use]
#[allow(clippy::too_many_lines)]
fn fs_dir_instance(input_stream: u32, output_stream: u32) -> InstanceType {
    let mut instance = InstanceType::new();
    instance.alias(Alias::Outer {
        count: 1,
        kind: ComponentOuterAliasKind::Type,
        index: input_stream,
    });
    instance.alias(Alias::Outer {
        count: 1,
        kind: ComponentOuterAliasKind::Type,
        index: output_stream,
    });
    instance
        .ty()
        .defined_type()
        .enum_type(["file", "directory", "symlink"]);
    instance.export("entry-kind", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    instance.ty().defined_type().record([
        (
            "name",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("kind", ComponentValType::Type(3)),
    ]);
    instance.export("dir-entry", ComponentTypeRef::Type(TypeBounds::Eq(4)));
    instance.ty().defined_type().record([(
        "max-entries",
        ComponentValType::Primitive(PrimitiveValType::U64),
    )]);
    instance.export("list-options", ComponentTypeRef::Type(TypeBounds::Eq(6)));
    instance.ty().defined_type().record([
        ("kind", ComponentValType::Type(3)),
        ("size", ComponentValType::Primitive(PrimitiveValType::U64)),
    ]);
    instance.export("file-info", ComponentTypeRef::Type(TypeBounds::Eq(8)));
    instance.ty().defined_type().record([
        (
            "max-entries",
            ComponentValType::Primitive(PrimitiveValType::U64),
        ),
        (
            "max-depth",
            ComponentValType::Primitive(PrimitiveValType::U64),
        ),
        (
            "follow-symlinks",
            ComponentValType::Primitive(PrimitiveValType::Bool),
        ),
    ]);
    instance.export("walk-options", ComponentTypeRef::Type(TypeBounds::Eq(10)));
    instance.ty().defined_type().record([
        (
            "relative-path",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("kind", ComponentValType::Type(3)),
        ("size", ComponentValType::Primitive(PrimitiveValType::U64)),
    ]);
    instance.export("walk-entry", ComponentTypeRef::Type(TypeBounds::Eq(12)));
    instance.ty().defined_type().enum_type([
        "denied",
        "escape",
        "not-found",
        "not-directory",
        "exists",
        "invalid-input",
        "resource-limit",
        "cancelled",
        "io",
    ]);
    instance.export("dir-error", ComponentTypeRef::Type(TypeBounds::Eq(14)));
    instance.ty().defined_type().list(ComponentValType::Type(5));
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(16)),
        Some(ComponentValType::Type(15)),
    );
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(9)),
        Some(ComponentValType::Type(15)),
    );
    instance
        .ty()
        .defined_type()
        .result(None, Some(ComponentValType::Type(15)));
    instance
        .ty()
        .defined_type()
        .list(ComponentValType::Type(13));
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(20)),
        Some(ComponentValType::Type(15)),
    );
    instance.ty().defined_type().own(0);
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(22)),
        Some(ComponentValType::Type(15)),
    );
    instance.ty().defined_type().own(1);
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(24)),
        Some(ComponentValType::Type(15)),
    );

    let mut list_entries = instance.ty().function();
    list_entries.params([
        ("dir", ComponentValType::Primitive(PrimitiveValType::String)),
        ("options", ComponentValType::Type(7)),
    ]);
    list_entries.result(Some(ComponentValType::Type(17)));
    instance.export("list-entries", ComponentTypeRef::Func(26));

    let mut stat = instance.ty().function();
    stat.params([(
        "path",
        ComponentValType::Primitive(PrimitiveValType::String),
    )]);
    stat.result(Some(ComponentValType::Type(18)));
    instance.export("stat", ComponentTypeRef::Func(27));

    let mut mkdir_all = instance.ty().function();
    mkdir_all.params([(
        "path",
        ComponentValType::Primitive(PrimitiveValType::String),
    )]);
    mkdir_all.result(Some(ComponentValType::Type(19)));
    instance.export("mkdir-all", ComponentTypeRef::Func(28));

    let mut remove_file = instance.ty().function();
    remove_file.params([(
        "path",
        ComponentValType::Primitive(PrimitiveValType::String),
    )]);
    remove_file.result(Some(ComponentValType::Type(19)));
    instance.export("remove-file", ComponentTypeRef::Func(29));

    let mut rename = instance.ty().function();
    rename.params([
        (
            "from-path",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        (
            "to-path",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
    ]);
    rename.result(Some(ComponentValType::Type(19)));
    instance.export("rename", ComponentTypeRef::Func(30));

    let mut walk = instance.ty().function();
    walk.params([
        (
            "root",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("options", ComponentValType::Type(11)),
    ]);
    walk.result(Some(ComponentValType::Type(21)));
    instance.export("walk", ComponentTypeRef::Func(31));

    let mut open_read = instance.ty().function();
    open_read.params([(
        "path",
        ComponentValType::Primitive(PrimitiveValType::String),
    )]);
    open_read.result(Some(ComponentValType::Type(23)));
    instance.export("open-read", ComponentTypeRef::Func(32));

    let mut open_write = instance.ty().function();
    open_write.params([(
        "path",
        ComponentValType::Primitive(PrimitiveValType::String),
    )]);
    open_write.result(Some(ComponentValType::Type(25)));
    instance.export("open-write", ComponentTypeRef::Func(33));

    instance
}

/// Instance type of `sico:script/process@1.2.0` (RFC-0061).
/// Type/function index space:
///   0 outer input-stream; 1 outer output-stream;
///   2 sub-resource child;
///   3 list<string>; 4 list<u8>;
///   5 record spawn-options; 6 alias spawn-options;
///   7 record capture-options; 8 alias capture-options;
///   9 option<u64>; 10 record exit-status; 11 alias exit-status;
///   12 enum process-error; 13 alias process-error;
///   14 result<exit-status, process-error>;
///   15 borrow<input-stream>; 16 option<borrow<input-stream>>;
///   17 borrow<output-stream>; 18 option<borrow<output-stream>>;
///   19 own<child>; 20 result<child, process-error>;
///   21 borrow<child>; 22 result<_, process-error>;
///   23..26 exported functions (`run`, `spawn`, `[method]child.wait`, `[method]child.kill`).
#[must_use]
#[allow(clippy::too_many_lines)]
fn process_instance(input_stream: u32, output_stream: u32) -> InstanceType {
    let mut instance = InstanceType::new();
    instance.alias(Alias::Outer {
        count: 1,
        kind: ComponentOuterAliasKind::Type,
        index: input_stream,
    });
    instance.alias(Alias::Outer {
        count: 1,
        kind: ComponentOuterAliasKind::Type,
        index: output_stream,
    });
    instance.export("child", ComponentTypeRef::Type(TypeBounds::SubResource));
    instance.ty().defined_type().list(PrimitiveValType::String);
    instance.ty().defined_type().list(PrimitiveValType::U8);
    instance.ty().defined_type().record([
        (
            "alias",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("argv", ComponentValType::Type(3)),
        ("cwd", ComponentValType::Primitive(PrimitiveValType::String)),
        ("env", ComponentValType::Type(3)),
        (
            "timeout-ms",
            ComponentValType::Primitive(PrimitiveValType::U64),
        ),
    ]);
    instance.export("spawn-options", ComponentTypeRef::Type(TypeBounds::Eq(5)));
    instance.ty().defined_type().record([
        (
            "alias",
            ComponentValType::Primitive(PrimitiveValType::String),
        ),
        ("argv", ComponentValType::Type(3)),
        ("cwd", ComponentValType::Primitive(PrimitiveValType::String)),
        ("env", ComponentValType::Type(3)),
        (
            "timeout-ms",
            ComponentValType::Primitive(PrimitiveValType::U64),
        ),
        ("stdin", ComponentValType::Type(4)),
    ]);
    instance.export("capture-options", ComponentTypeRef::Type(TypeBounds::Eq(7)));
    instance.ty().defined_type().option(PrimitiveValType::U64);
    instance.ty().defined_type().record([
        ("code", ComponentValType::Primitive(PrimitiveValType::S64)),
        ("signal", ComponentValType::Type(9)),
        ("stdout", ComponentValType::Type(4)),
        ("stderr", ComponentValType::Type(4)),
        (
            "wall-ms",
            ComponentValType::Primitive(PrimitiveValType::U64),
        ),
        (
            "timed-out",
            ComponentValType::Primitive(PrimitiveValType::Bool),
        ),
    ]);
    instance.export("exit-status", ComponentTypeRef::Type(TypeBounds::Eq(10)));
    instance.ty().defined_type().enum_type([
        "denied",
        "not-found",
        "pin-mismatch",
        "invalid-input",
        "escape",
        "resource-limit",
        "cancelled",
        "io",
    ]);
    instance.export("process-error", ComponentTypeRef::Type(TypeBounds::Eq(12)));
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(11)),
        Some(ComponentValType::Type(13)),
    );
    instance.ty().defined_type().borrow(0);
    instance
        .ty()
        .defined_type()
        .option(ComponentValType::Type(15));
    instance.ty().defined_type().borrow(1);
    instance
        .ty()
        .defined_type()
        .option(ComponentValType::Type(17));
    instance.ty().defined_type().own(2);
    instance.ty().defined_type().result(
        Some(ComponentValType::Type(19)),
        Some(ComponentValType::Type(13)),
    );
    instance.ty().defined_type().borrow(2);
    instance
        .ty()
        .defined_type()
        .result(None, Some(ComponentValType::Type(13)));

    let mut run = instance.ty().function();
    run.params([("options", ComponentValType::Type(8))]);
    run.result(Some(ComponentValType::Type(14)));
    instance.export("run", ComponentTypeRef::Func(23));

    let mut spawn = instance.ty().function();
    spawn.params([
        ("options", ComponentValType::Type(6)),
        ("stdin", ComponentValType::Type(16)),
        ("stdout", ComponentValType::Type(18)),
        ("stderr", ComponentValType::Type(18)),
    ]);
    spawn.result(Some(ComponentValType::Type(20)));
    instance.export("spawn", ComponentTypeRef::Func(24));

    let mut wait = instance.ty().function();
    wait.params([("self", ComponentValType::Type(21))]);
    wait.result(Some(ComponentValType::Type(14)));
    instance.export("[method]child.wait", ComponentTypeRef::Func(25));

    let mut kill = instance.ty().function();
    kill.params([("self", ComponentValType::Type(21))]);
    kill.result(Some(ComponentValType::Type(22)));
    instance.export("[method]child.kill", ComponentTypeRef::Func(26));

    instance
}

/// Instance type of `sico:script/http@0.1.0` (RFC-0031).
fn http_instance() -> InstanceType {
    let mut types = InstanceType::new();
    types.ty().defined_type().list(PrimitiveValType::U8);
    types.export("byte-list", ComponentTypeRef::Type(TypeBounds::Eq(0)));
    types.ty().defined_type().record([
        ("status", ComponentValType::Primitive(PrimitiveValType::S64)),
        ("body", ComponentValType::Type(1)),
    ]);
    types.export("response", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    types.ty().defined_type().result(
        Some(ComponentValType::Type(3)),
        Some(ComponentValType::Primitive(PrimitiveValType::String)),
    );
    types
        .ty()
        .function()
        .params([
            (
                "method",
                ComponentValType::Primitive(PrimitiveValType::String),
            ),
            ("url", ComponentValType::Primitive(PrimitiveValType::String)),
            ("body", ComponentValType::Type(1)),
        ])
        .result(Some(ComponentValType::Type(4)));
    types.export("request", ComponentTypeRef::Func(5));
    types
}

/// Instance type of `sico:script/streams@0.1.0` (RFC-0030). Resources are
/// exported with `SubResource` bounds (the host supplies the concrete type at
/// link time); function signatures reference the export-alias indices.
fn streams_instance() -> InstanceType {
    let mut types = InstanceType::new();
    types.export(
        "input-stream",
        ComponentTypeRef::Type(TypeBounds::SubResource),
    );
    types.export(
        "output-stream",
        ComponentTypeRef::Type(TypeBounds::SubResource),
    );
    types
        .ty()
        .defined_type()
        .enum_type(["io", "cancelled", "closed", "resource-limit"]);
    types.export("stream-error", ComponentTypeRef::Type(TypeBounds::Eq(2)));
    types.ty().defined_type().list(PrimitiveValType::U8);
    types.ty().defined_type().result(
        Some(ComponentValType::Type(4)),
        Some(ComponentValType::Type(3)),
    );
    types
        .ty()
        .defined_type()
        .result(None, Some(ComponentValType::Type(3)));
    types.ty().defined_type().result(
        Some(ComponentValType::Primitive(PrimitiveValType::U64)),
        Some(ComponentValType::Type(3)),
    );
    types.ty().defined_type().borrow(0);
    types.ty().defined_type().borrow(1);
    types.ty().defined_type().own(0);
    types.ty().defined_type().own(1);
    types
        .ty()
        .function()
        .params([] as [(&str, ComponentValType); 0])
        .result(Some(ComponentValType::Type(10)));
    types.export("stdin", ComponentTypeRef::Func(12));
    types
        .ty()
        .function()
        .params([] as [(&str, ComponentValType); 0])
        .result(Some(ComponentValType::Type(11)));
    types.export("stdout", ComponentTypeRef::Func(13));
    types
        .ty()
        .function()
        .params([] as [(&str, ComponentValType); 0])
        .result(Some(ComponentValType::Type(11)));
    types.export("stderr", ComponentTypeRef::Func(14));
    types
        .ty()
        .function()
        .params([
            ("self", ComponentValType::Type(8)),
            ("max", ComponentValType::Primitive(PrimitiveValType::U64)),
        ])
        .result(Some(ComponentValType::Type(5)));
    types.export("[method]input-stream.read", ComponentTypeRef::Func(15));
    types
        .ty()
        .function()
        .params([
            ("self", ComponentValType::Type(9)),
            ("bytes", ComponentValType::Type(4)),
        ])
        .result(Some(ComponentValType::Type(6)));
    types.export("[method]output-stream.write", ComponentTypeRef::Func(16));
    types
        .ty()
        .function()
        .params([("self", ComponentValType::Type(9))])
        .result(Some(ComponentValType::Type(6)));
    types.export("[method]output-stream.flush", ComponentTypeRef::Func(17));
    types
        .ty()
        .function()
        .params([
            ("input", ComponentValType::Type(8)),
            ("output", ComponentValType::Type(9)),
        ])
        .result(Some(ComponentValType::Type(7)));
    types.export("pump", ComponentTypeRef::Func(18));
    types
}

/// Wraps a Script core module as a `sico:script/program@0.1.0` Component.
///
/// The Component imports only the types-only instance and exports `run`,
/// lifted with the guest `memory`, `cabi_realloc` and `cabi_post_run`. When
/// the program calls `sico.fs.*` intrinsics, the Component also imports the
/// used `sico:script/fs-read/fs-write@0.1.0` interfaces, lowered through the
/// shared transport memory module (`heap_base` sits above the static data).
///
/// # Errors
///
/// Returns [`CodegenError::Unsupported`] when a user-WIT import interface
/// cannot be represented as a Component instance type (a signature outside
/// the A7 value set). This fails closed rather than emitting a world whose
/// component-level import is missing while the core module still declares it.
///
/// # Panics
///
/// Panics only if the frozen fs import table no longer matches the declared
/// interface usage (a build-time inconsistency, pinned by tests).
#[allow(
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools
)]
pub fn wrap_script_component(
    core: &[u8],
    fs: FsUse,
    streams: StreamUse,
    http: bool,
    http2: bool,
    picker: bool,
    ui: bool,
    ui_version: UiVersion,
    // STEP-0741 (RFC-0062 §Clock contract): the program calls a
    // `sico.env.*` clock intrinsic (env@1.2.0).
    env: bool,
    user_imports: &[UserImport],
    heap_base: u32,
) -> Result<Vec<u8>, crate::CodegenError> {
    wrap_script_component_with_extensions(
        core,
        fs,
        streams,
        http,
        http2,
        picker,
        ui,
        ui_version,
        env,
        false,
        false,
        user_imports,
        heap_base,
    )
}

#[allow(
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools
)]
pub(crate) fn wrap_script_component_with_extensions(
    core: &[u8],
    fs: FsUse,
    streams: StreamUse,
    http: bool,
    http2: bool,
    picker: bool,
    ui: bool,
    ui_version: UiVersion,
    env: bool,
    fs_dir: bool,
    process: bool,
    user_imports: &[UserImport],
    heap_base: u32,
) -> Result<Vec<u8>, crate::CodegenError> {
    let mut builder = ComponentBuilder::default();
    let types_ty = builder.type_instance(Some("script-types"), &script_types_instance());
    let types_instance = builder.import(TYPES_INSTANCE, ComponentTypeRef::Instance(types_ty));
    let input_ty = builder.alias_export(types_instance, "script-input", ComponentExportKind::Type);
    let result_ty =
        builder.alias_export(types_instance, "script-result", ComponentExportKind::Type);
    let (run_ty, mut run) = builder.type_function(Some("run"));
    run.params([("input", ComponentValType::Type(input_ty))]);
    run.result(Some(ComponentValType::Type(result_ty)));

    let mut fs_read = None;
    if fs.read_interface() {
        let read_ty = builder.type_instance(Some("fs-read"), &fs_read_instance());
        fs_read = Some(builder.import(FS_READ_INTERFACE, ComponentTypeRef::Instance(read_ty)));
    }
    let mut fs_write = None;
    if fs.write {
        let write_ty = builder.type_instance(Some("fs-write"), &fs_write_instance());
        fs_write = Some(builder.import(FS_WRITE_INTERFACE, ComponentTypeRef::Instance(write_ty)));
    }
    let mut streams_imported = None;
    if streams.any() || fs_dir || process {
        let streams_ty = builder.type_instance(Some("streams"), &streams_instance());
        streams_imported =
            Some(builder.import(STREAMS_INTERFACE, ComponentTypeRef::Instance(streams_ty)));
    }

    let mut http_imported = None;
    if http {
        let http_ty = builder.type_instance(Some("http"), &http_instance());
        http_imported = Some(builder.import(HTTP_INTERFACE, ComponentTypeRef::Instance(http_ty)));
    }
    let mut http2_imported = None;
    if http2 {
        let http2_ty = builder.type_instance(Some("http2"), &http2_instance());
        http2_imported =
            Some(builder.import(HTTP2_INTERFACE, ComponentTypeRef::Instance(http2_ty)));
    }
    let mut picker_imported = None;
    if picker {
        let picker_ty = builder.type_instance(Some("path-picker"), &picker_instance());
        picker_imported =
            Some(builder.import(PICKER_INTERFACE, ComponentTypeRef::Instance(picker_ty)));
    }
    // RFC-0052 A1 (STEP-0628): the `sico:script/ui@1.0.0` host-provider
    // surface, imported only when the program calls a `sico.ui.*` intrinsic.
    let mut ui_imported = None;
    if ui {
        let ui_ty = builder.type_instance(Some("ui"), &ui_instance(ui_version));
        ui_imported =
            Some(builder.import(ui_version.interface(), ComponentTypeRef::Instance(ui_ty)));
    }
    // STEP-0741 (RFC-0062 §Clock contract): the `sico:script/env@1.2.0`
    // host-provider surface, imported only when the program calls a
    // `sico.env.*` clock intrinsic.
    let mut env_imported = None;
    if env {
        let env_ty = builder.type_instance(Some("env"), &env_instance());
        env_imported = Some(builder.import(ENV_INTERFACE, ComponentTypeRef::Instance(env_ty)));
    }
    let mut fs_dir_imported = None;
    if fs_dir {
        let streams_instance = streams_imported.expect("streams imported when fs-dir is used");
        let input_stream =
            builder.alias_export(streams_instance, "input-stream", ComponentExportKind::Type);
        let output_stream =
            builder.alias_export(streams_instance, "output-stream", ComponentExportKind::Type);
        let fs_dir_ty = builder.type_instance(
            Some("fs-dir"),
            &fs_dir_instance(input_stream, output_stream),
        );
        fs_dir_imported =
            Some(builder.import(FS_DIR_INTERFACE, ComponentTypeRef::Instance(fs_dir_ty)));
    }
    let mut process_imported = None;
    if process {
        let streams_instance = streams_imported.expect("streams imported when process is used");
        let input_stream =
            builder.alias_export(streams_instance, "input-stream", ComponentExportKind::Type);
        let output_stream =
            builder.alias_export(streams_instance, "output-stream", ComponentExportKind::Type);
        let process_ty = builder.type_instance(
            Some("process"),
            &process_instance(input_stream, output_stream),
        );
        process_imported =
            Some(builder.import(PROCESS_INTERFACE, ComponentTypeRef::Instance(process_ty)));
    }
    // RFC-0039 §2.4 (STEP-0147): one import instance per user-WIT package
    // interface, named by its full `sico:user/<interface>@<version>` identity.
    let mut user_instances: Vec<(String, u32)> = Vec::new();
    for import in user_imports {
        let name = import.name.as_str();
        let Some(instance_ty) = user_interface_instance(import) else {
            // Unreachable for lowered programs: every signature passed the
            // A7 value-set gate. Refuse rather than emit a world whose
            // component-level import is missing while the core module still
            // declares it (that mismatch fails instantiation downstream).
            return Err(crate::CodegenError::Unsupported {
                function: import.name.clone(),
                feature: "user import interface value set".to_owned(),
            });
        };
        let ty = builder.type_instance(Some(name), &instance_ty);
        let instance = builder.import(name, ComponentTypeRef::Instance(ty));
        user_instances.push((import.name.clone(), instance));
    }

    let mut transport = None;
    if fs.any()
        || streams.any()
        || http
        || http2
        || picker
        || ui
        || env
        || fs_dir
        || process
        || !user_imports.is_empty()
    {
        let module = builder.core_module_raw(Some("fs-transport"), &fs_transport_module(heap_base));
        let instance = builder.core_instantiate(
            Some("fs-transport"),
            module,
            std::iter::empty::<(&str, wasm_encoder::ModuleArg)>(),
        );
        let memory =
            builder.core_alias_export(Some("memory"), instance, "memory", ExportKind::Memory);
        let realloc =
            builder.core_alias_export(Some("realloc"), instance, "realloc", ExportKind::Func);
        transport = Some((memory, realloc));
    }

    // Lower every used fs import through the transport memory and gather
    // each interface's lowered functions into one core instance.
    let mut lowered: BTreeMap<&str, Vec<(&str, u32)>> = BTreeMap::new();
    if let Some((memory, realloc)) = transport {
        for import in FS_IMPORTS {
            if !fs_used(fs, import) {
                continue;
            }
            let instance = match import.interface {
                FS_READ_INTERFACE => fs_read.expect("read interface imported when used"),
                _ => fs_write.expect("write interface imported when used"),
            };
            let function =
                builder.alias_export(instance, import.function, ComponentExportKind::Func);
            let lowered_function = builder.lower_func(
                Some(import.function),
                function,
                [
                    CanonicalOption::UTF8,
                    CanonicalOption::Memory(memory),
                    CanonicalOption::Realloc(realloc),
                ],
            );
            lowered
                .entry(import.interface)
                .or_default()
                .push((import.function, lowered_function));
        }
        if http {
            let instance = http_imported.expect("http interface imported when used");
            let function = builder.alias_export(instance, "request", ComponentExportKind::Func);
            let lowered_function = builder.lower_func(
                Some("request"),
                function,
                [
                    CanonicalOption::UTF8,
                    CanonicalOption::Memory(memory),
                    CanonicalOption::Realloc(realloc),
                ],
            );
            lowered
                .entry(HTTP_INTERFACE)
                .or_default()
                .push(("request", lowered_function));
        }
        if http2 {
            let instance = http2_imported.expect("http2 interface imported when used");
            let function = builder.alias_export(instance, "request", ComponentExportKind::Func);
            let lowered_function = builder.lower_func(
                Some("request"),
                function,
                [
                    CanonicalOption::UTF8,
                    CanonicalOption::Memory(memory),
                    CanonicalOption::Realloc(realloc),
                ],
            );
            lowered
                .entry(HTTP2_INTERFACE)
                .or_default()
                .push(("request", lowered_function));
        }
        if picker {
            let instance = picker_imported.expect("path-picker interface imported when used");
            for import in PICKER_IMPORTS {
                let function =
                    builder.alias_export(instance, import.function, ComponentExportKind::Func);
                let lowered_function = builder.lower_func(
                    Some(import.function),
                    function,
                    [
                        CanonicalOption::UTF8,
                        CanonicalOption::Memory(memory),
                        CanonicalOption::Realloc(realloc),
                    ],
                );
                lowered
                    .entry(PICKER_INTERFACE)
                    .or_default()
                    .push((import.function, lowered_function));
            }
        }
        if ui {
            let instance = ui_imported.expect("ui interface imported when used");
            let interface = ui_version.interface();
            for import in ui_imports(ui_version) {
                let function =
                    builder.alias_export(instance, import.function, ComponentExportKind::Func);
                let lowered_function = builder.lower_func(
                    Some(import.function),
                    function,
                    [
                        CanonicalOption::UTF8,
                        CanonicalOption::Memory(memory),
                        CanonicalOption::Realloc(realloc),
                    ],
                );
                lowered
                    .entry(interface)
                    .or_default()
                    .push((import.function, lowered_function));
            }
        }
        if env {
            let instance = env_imported.expect("env interface imported when used");
            for import in ENV_IMPORTS {
                let function =
                    builder.alias_export(instance, import.function, ComponentExportKind::Func);
                let lowered_function = builder.lower_func(
                    Some(import.function),
                    function,
                    [
                        CanonicalOption::UTF8,
                        CanonicalOption::Memory(memory),
                        CanonicalOption::Realloc(realloc),
                    ],
                );
                lowered
                    .entry(ENV_INTERFACE)
                    .or_default()
                    .push((import.function, lowered_function));
            }
        }
        if fs_dir {
            let instance = fs_dir_imported.expect("fs-dir interface imported when used");
            for import in FS_DIR_IMPORTS {
                let function =
                    builder.alias_export(instance, import.function, ComponentExportKind::Func);
                let lowered_function = builder.lower_func(
                    Some(import.function),
                    function,
                    [
                        CanonicalOption::UTF8,
                        CanonicalOption::Memory(memory),
                        CanonicalOption::Realloc(realloc),
                    ],
                );
                lowered
                    .entry(FS_DIR_INTERFACE)
                    .or_default()
                    .push((import.function, lowered_function));
            }
        }
        if process {
            let instance = process_imported.expect("process interface imported when used");
            for import in PROCESS_IMPORTS {
                let function =
                    builder.alias_export(instance, import.function, ComponentExportKind::Func);
                let lowered_function = builder.lower_func(
                    Some(import.function),
                    function,
                    [
                        CanonicalOption::UTF8,
                        CanonicalOption::Memory(memory),
                        CanonicalOption::Realloc(realloc),
                    ],
                );
                lowered
                    .entry(PROCESS_INTERFACE)
                    .or_default()
                    .push((import.function, lowered_function));
            }
        }
        for (name, instance) in &user_instances {
            let Some(import) = user_imports.iter().find(|import| &import.name == name) else {
                continue;
            };
            for function in &import.functions {
                let fname = function.name.as_str();
                let function_alias =
                    builder.alias_export(*instance, fname, ComponentExportKind::Func);
                let lowered_function = builder.lower_func(
                    Some(fname),
                    function_alias,
                    [
                        CanonicalOption::UTF8,
                        CanonicalOption::Memory(memory),
                        CanonicalOption::Realloc(realloc),
                    ],
                );
                lowered
                    .entry(name.as_str())
                    .or_default()
                    .push((fname, lowered_function));
            }
        }
        if streams.any() {
            let instance = streams_imported.expect("streams interface imported when used");
            let input_stream =
                builder.alias_export(instance, "input-stream", ComponentExportKind::Type);
            let output_stream =
                builder.alias_export(instance, "output-stream", ComponentExportKind::Type);
            for import in STREAM_IMPORTS {
                if !stream_used(streams, import) {
                    continue;
                }
                let lowered_function = match import.intrinsic {
                    "sico.stream.close_input" => builder.resource_drop(input_stream),
                    "sico.stream.close_output" => builder.resource_drop(output_stream),
                    _ => {
                        let export = match import.function {
                            "read" => "[method]input-stream.read",
                            "write" => "[method]output-stream.write",
                            "flush" => "[method]output-stream.flush",
                            other => other,
                        };
                        let function =
                            builder.alias_export(instance, export, ComponentExportKind::Func);
                        builder.lower_func(
                            Some(import.function),
                            function,
                            [
                                CanonicalOption::UTF8,
                                CanonicalOption::Memory(memory),
                                CanonicalOption::Realloc(realloc),
                            ],
                        )
                    }
                };
                lowered
                    .entry(STREAMS_INTERFACE)
                    .or_default()
                    .push((import.function, lowered_function));
            }
        }
    }

    let mut arguments: Vec<(&str, wasm_encoder::ModuleArg)> = Vec::new();
    if let Some((memory, realloc)) = transport {
        let exports = builder.core_instantiate_exports(
            Some("fs-transport-exports"),
            [
                ("memory", ExportKind::Memory, memory),
                ("realloc", ExportKind::Func, realloc),
            ],
        );
        arguments.push((
            FS_TRANSPORT_MODULE,
            wasm_encoder::ModuleArg::Instance(exports),
        ));
    }
    for (interface, functions) in lowered {
        let instance = builder.core_instantiate_exports(
            Some("fs-lowered"),
            functions
                .into_iter()
                .map(|(name, index)| (name, ExportKind::Func, index)),
        );
        arguments.push((interface, wasm_encoder::ModuleArg::Instance(instance)));
    }

    let module = builder.core_module_raw(Some("sico-script-core"), core);
    let instance = builder.core_instantiate(Some("sico-script-core"), module, arguments);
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
    let run = builder.lift_func(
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
    builder.export("run", ComponentExportKind::Func, run, None);
    Ok(builder.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_layout_table_matches_the_documented_values() {
        let abi = ScriptAbi::load();
        assert_eq!((abi.input.size, abi.input.align), (16, 4));
        assert_eq!(abi.input.flat, [Flat::I32, Flat::I32, Flat::I32, Flat::I32]);
        assert_eq!(abi.input.fields[0].byte_offset, 0);
        assert_eq!(abi.input.fields[0].name, "arguments");
        assert_eq!(
            (abi.input.fields[0].slot_start, abi.input.fields[0].slot_len),
            (0, 2)
        );
        assert_eq!(abi.input.fields[1].byte_offset, 8);
        assert_eq!(abi.input.fields[1].name, "stdin");
        assert_eq!(
            (abi.input.fields[1].slot_start, abi.input.fields[1].slot_len),
            (2, 2)
        );

        assert_eq!((abi.output.size, abi.output.align), (24, 8));
        assert_eq!(
            abi.output.flat,
            [Flat::I32, Flat::I32, Flat::I32, Flat::I32, Flat::I64]
        );
        assert_eq!(abi.output.fields[0].byte_offset, 0);
        assert_eq!(abi.output.fields[1].byte_offset, 8);
        assert_eq!(abi.output.fields[2].byte_offset, 16);
        assert_eq!(abi.output.fields[2].name, "exit-code");

        assert_eq!((abi.error.size, abi.error.align), (12, 4));
        assert_eq!(abi.error.flat, [Flat::I32, Flat::I32, Flat::I32]);
        assert_eq!(abi.error.fields[0].byte_offset, 0);
        assert_eq!(abi.error.fields[0].name, "code");
        assert_eq!(abi.error.fields[1].byte_offset, 4);
        assert_eq!(abi.error.fields[1].name, "message");

        assert_eq!(
            abi.error_tags,
            [
                ("invalid-input".to_owned(), 0),
                ("resource-limit".to_owned(), 1),
                ("domain-error".to_owned(), 2),
                ("cancelled".to_owned(), 3),
            ]
            .into_iter()
            .collect()
        );
        assert_eq!((abi.result_size, abi.result_payload_offset), (32, 8));
    }

    #[test]
    fn ir_boundary_types_map_to_flat_slots() {
        let abi = ScriptAbi::load();
        assert_eq!(
            abi.flat_ir_types(&sico_ir::Type::String),
            Some(vec![Flat::I32, Flat::I32])
        );
        assert_eq!(
            abi.flat_ir_types(&sico_ir::Type::Bytes),
            Some(vec![Flat::I32, Flat::I32])
        );
        assert_eq!(
            abi.flat_ir_types(&sico_ir::Type::List(Box::new(sico_ir::Type::String))),
            Some(vec![Flat::I32, Flat::I32])
        );
        assert_eq!(
            abi.flat_ir_types(&sico_ir::Type::List(Box::new(sico_ir::Type::Bytes))),
            None
        );
        assert_eq!(abi.flat_ir_types(&sico_ir::Type::Int), None);
        let result = sico_ir::Type::Result {
            ok: Box::new(sico_ir::Type::Named("ScriptOutput".into())),
            error: Box::new(sico_ir::Type::Named("ScriptError".into())),
        };
        assert_eq!(abi.flat_ir_types(&result).map(|flat| flat.len()), Some(9));
    }

    /// STEP-0741 (RFC-0062 §Clock contract) exit test: a Script program that
    /// calls both `sico.env.now_monotonic_ms` and `sico.env.elapsed_ms`
    /// compiles to a Component that imports exactly `sico:script/env@1.2.0`
    /// as an instance, and the whole artifact passes the real Wasm
    /// validator. This is the structural reachability assertion: the
    /// `env_instance()` type (asserted below) plus the `link_env`
    /// registration of `now-monotonic-ms` and `elapsed-ms` in `env_host.rs`
    /// (already merged) is what makes the guest call reach the host.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn env_clock_source_produces_env_import_that_validates() {
        let range = sico_ir::SourceRange { start: 0, end: 0 };
        let script_result = || sico_ir::Type::Result {
            ok: Box::new(sico_ir::Type::Named("ScriptOutput".into())),
            error: Box::new(sico_ir::Type::Named("ScriptError".into())),
        };
        let mut module = sico_ir::Module::new("env-clock.sico", 0);
        let mut instructions = Vec::new();
        let mut next = 1_u32;
        let mut emit = |ty: sico_ir::Type, operation: sico_ir::Operation| {
            let id = sico_ir::ValueId(next);
            next += 1;
            instructions.push(sico_ir::Instruction {
                result: id,
                ty,
                operation,
                range,
            });
            id
        };
        // The two clock reads (the subject of this slice).
        let now = emit(
            sico_ir::Type::U64,
            sico_ir::Operation::Intrinsic {
                name: "sico.env.now_monotonic_ms".into(),
                arguments: vec![],
            },
        );
        let elapsed = emit(
            sico_ir::Type::U64,
            sico_ir::Operation::Intrinsic {
                name: "sico.env.elapsed_ms".into(),
                arguments: vec![],
            },
        );
        // Route both results into the output so the reads are observable
        // (mirrors a realistic source program that uses the values).
        let now_text = emit(
            sico_ir::Type::String,
            sico_ir::Operation::Intrinsic {
                name: "sico.u64.to_text".into(),
                arguments: vec![now],
            },
        );
        let elapsed_text = emit(
            sico_ir::Type::String,
            sico_ir::Operation::Intrinsic {
                name: "sico.u64.to_text".into(),
                arguments: vec![elapsed],
            },
        );
        let stdout = emit(
            sico_ir::Type::Bytes,
            sico_ir::Operation::Intrinsic {
                name: "sico.text.encode".into(),
                arguments: vec![now_text],
            },
        );
        let stderr = emit(
            sico_ir::Type::Bytes,
            sico_ir::Operation::Intrinsic {
                name: "sico.text.encode".into(),
                arguments: vec![elapsed_text],
            },
        );
        let empty = emit(
            sico_ir::Type::Bytes,
            sico_ir::Operation::ConstBytes(Vec::new()),
        );
        let zero = emit(sico_ir::Type::I64, sico_ir::Operation::ConstI64(0));
        let output = emit(
            sico_ir::Type::Named("ScriptOutput".into()),
            sico_ir::Operation::Construct {
                name: "ScriptOutput".into(),
                fields: vec![
                    sico_ir::ConstructField {
                        name: "stdout".into(),
                        value: stdout,
                    },
                    sico_ir::ConstructField {
                        name: "stderr".into(),
                        value: stderr,
                    },
                    sico_ir::ConstructField {
                        name: "exit_code".into(),
                        value: zero,
                    },
                ],
            },
        );
        let _ = empty;
        let result = emit(
            script_result(),
            sico_ir::Operation::Variant {
                name: "ok".into(),
                payload: vec![output],
            },
        );
        module.functions.push(sico_ir::Function {
            id: sico_ir::FunctionId(1),
            name: "run".into(),
            parameters: vec![sico_ir::Parameter {
                id: sico_ir::ValueId(0),
                name: "input".into(),
                ty: sico_ir::Type::Named("ScriptInput".into()),
                range,
            }],
            return_type: script_result(),
            effects: Vec::new(),
            locals: Vec::new(),
            entry: sico_ir::BlockId(0),
            blocks: vec![sico_ir::Block {
                id: sico_ir::BlockId(0),
                instructions,
                terminator: sico_ir::Terminator::Return(Some(result)),
                range,
            }],
            range,
        });

        let bytes = crate::compile_script_program(&module).expect("env clock program compiles");
        // Determinism: the same module builds the same Component.
        assert_eq!(bytes, crate::compile_script_program(&module).unwrap());
        // Real validator: a malformed instance type or a mismatched
        // import-count/function-index would be rejected here.
        wasmparser::Validator::new()
            .validate_all(&bytes)
            .expect("env clock Component must pass the real Wasm validator");

        // The Component imports exactly `sico:script/env@1.2.0` as an
        // instance, and nothing else under `sico:script/env`.
        let mut env_imports = Vec::new();
        for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
            if let Ok(wasmparser::Payload::ComponentImportSection(section)) = payload {
                for import in section.into_iter().flatten() {
                    if import.name.name.starts_with("sico:script/env") {
                        env_imports.push(import.name.name.to_owned());
                    }
                }
            }
        }
        assert_eq!(
            env_imports,
            vec!["sico:script/env@1.2.0".to_owned()],
            "the env clock slice must import exactly env@1.2.0"
        );
    }

    /// The wire names the emitter lowers match the WIT `sico:script/env@1.2.0`
    /// interface (`wit/script-profile-v1/world.wit`) and `link_env` registration.
    #[test]
    fn env_wire_names_match_the_wit_and_host_registration() {
        assert_eq!(ENV_INTERFACE, "sico:script/env@1.2.0");
        let names: Vec<&str> = ENV_IMPORTS.iter().map(|import| import.function).collect();
        assert_eq!(
            names,
            vec![
                "get",
                "list-keys",
                "platform",
                "now-monotonic-ms",
                "elapsed-ms"
            ]
        );
        let intrinsics: Vec<&str> = ENV_IMPORTS.iter().map(|import| import.intrinsic).collect();
        assert_eq!(
            intrinsics,
            vec![
                "sico.env.get",
                "sico.env.list_keys",
                "sico.env.platform",
                "sico.env.now_monotonic_ms",
                "sico.env.elapsed_ms"
            ]
        );
        assert_eq!(
            ENV_IMPORTS[0].core_params,
            &[Flat::I32, Flat::I32, Flat::I32]
        );
        assert_eq!(ENV_IMPORTS[0].core_results, &[]);
        assert_eq!(ENV_IMPORTS[1].core_params, &[Flat::I32]);
        assert_eq!(ENV_IMPORTS[1].core_results, &[]);
        assert_eq!(ENV_IMPORTS[2].core_params, &[Flat::I32]);
        assert_eq!(ENV_IMPORTS[2].core_results, &[]);
        for import in &ENV_IMPORTS[3..] {
            assert_eq!(import.core_params, &[]);
            assert_eq!(import.core_results, &[Flat::I64]);
        }
    }

    #[test]
    fn env_s2_s3_s4_abi_sizes_match_script_profile_v1_wit() {
        let mut resolve = Resolve::default();
        let wit_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wit");
        resolve
            .push_str("v0.wit", SCRIPT_WIT)
            .expect("script-profile-v0 wit must parse");
        let http2_text =
            std::fs::read_to_string(wit_dir.join("script-http2-v0/http2.wit")).expect("http2 wit");
        resolve
            .push_str("http2.wit", &http2_text)
            .expect("http2 wit must parse");
        let wit_text = std::fs::read_to_string(wit_dir.join("script-profile-v1/world.wit"))
            .expect("script-profile-v1 wit");
        let package = resolve
            .push_str("world.wit", &wit_text)
            .expect("script-profile-v1 wit must parse");
        let env_interface = resolve.packages[package]
            .interfaces
            .iter()
            .find_map(|(name, id)| (name == "env").then_some(*id))
            .expect("env interface");
        let mut sizes = SizeAlign::default();
        sizes.fill(&resolve);

        let get_fn = &resolve.interfaces[env_interface].functions["get"];
        let get_result = get_fn.result.expect("get result");
        assert_eq!(
            sizes.size(&get_result).size_wasm32(),
            usize::try_from(ENV_GET_RESULT_SIZE).unwrap()
        );

        let list_fn = &resolve.interfaces[env_interface].functions["list-keys"];
        let list_result = list_fn.result.expect("list-keys result");
        assert_eq!(
            sizes.size(&list_result).size_wasm32(),
            usize::try_from(ENV_LIST_KEYS_RESULT_SIZE).unwrap()
        );

        let platform_fn = &resolve.interfaces[env_interface].functions["platform"];
        let platform_result = platform_fn.result.expect("platform result");
        assert!(
            sizes.size(&platform_result).size_wasm32()
                <= usize::try_from(ENV_PLATFORM_RESULT_SIZE).unwrap()
        );
    }

    #[test]
    fn env_s2_s3_s4_source_fixtures_compile_and_validate() {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for relative in [
            "tests/end-to-end/m27-env-s2-list-keys.sico",
            "tests/end-to-end/m27-env-s3-get.sico",
            "tests/end-to-end/m27-env-s4-platform.sico",
        ] {
            let path = repo.join(relative);
            let text = std::fs::read_to_string(&path).expect("fixture source exists");
            let source = sico_source::SourceFile::from_text(
                sico_source::SourceId::new(0),
                path.display().to_string(),
                text,
            )
            .expect("source file builds");
            let mut module = sico_ir::lower_core(&source).unwrap_or_else(|error| {
                panic!("{relative}: lower_core failed: {error:?}");
            });
            for function in &mut module.functions {
                if function.name == "main" {
                    "run".clone_into(&mut function.name);
                }
            }
            let bytes = crate::compile_script_program(&module).unwrap_or_else(|error| {
                panic!("{relative}: compile_script_program failed: {error:?}");
            });
            assert_eq!(
                bytes,
                crate::compile_script_program(&module).unwrap(),
                "{relative}: compilation must be deterministic"
            );
            wasmparser::Validator::new()
                .validate_all(&bytes)
                .unwrap_or_else(|error| {
                    panic!("{relative}: Component failed wasmparser validation: {error:?}");
                });
            let mut env_imports = Vec::new();
            for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
                if let Ok(wasmparser::Payload::ComponentImportSection(section)) = payload {
                    for import in section.into_iter().flatten() {
                        if import.name.name.starts_with("sico:script/env") {
                            env_imports.push(import.name.name.to_owned());
                        }
                    }
                }
            }
            assert_eq!(
                env_imports,
                vec!["sico:script/env@1.2.0".to_owned()],
                "{relative}: must import sico:script/env@1.2.0"
            );
        }
    }

    #[test]
    fn fs_dir_abi_sizes_match_script_profile_v1_wit() {
        let mut resolve = Resolve::default();
        let wit_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wit");
        resolve
            .push_str("v0.wit", SCRIPT_WIT)
            .expect("script-profile-v0 wit must parse");
        let http2_text =
            std::fs::read_to_string(wit_dir.join("script-http2-v0/http2.wit")).expect("http2 wit");
        resolve
            .push_str("http2.wit", &http2_text)
            .expect("http2 wit must parse");
        let wit_text = std::fs::read_to_string(wit_dir.join("script-profile-v1/world.wit"))
            .expect("script-profile-v1 wit");
        let package = resolve
            .push_str("world.wit", &wit_text)
            .expect("script-profile-v1 wit must parse");
        let fs_dir_interface = resolve.packages[package]
            .interfaces
            .iter()
            .find_map(|(name, id)| (name == "fs-dir").then_some(*id))
            .expect("fs-dir interface");
        let mut sizes = SizeAlign::default();
        sizes.fill(&resolve);

        for name in ["list-entries", "walk"] {
            let result = resolve.interfaces[fs_dir_interface].functions[name]
                .result
                .expect("result");
            assert_eq!(
                sizes.size(&result).size_wasm32(),
                usize::try_from(FS_DIR_LIST_RESULT_SIZE).unwrap(),
                "{name} result size mismatch"
            );
        }
        let stat_result = resolve.interfaces[fs_dir_interface].functions["stat"]
            .result
            .expect("stat result");
        assert_eq!(
            sizes.size(&stat_result).size_wasm32(),
            usize::try_from(FS_DIR_STAT_RESULT_SIZE).unwrap()
        );
        for name in ["mkdir-all", "remove-file", "rename"] {
            let result = resolve.interfaces[fs_dir_interface].functions[name]
                .result
                .expect("result");
            assert_eq!(
                sizes.size(&result).size_wasm32(),
                usize::try_from(FS_DIR_VOID_RESULT_SIZE).unwrap(),
                "{name} result size mismatch"
            );
        }
        for name in ["open-read", "open-write"] {
            let result = resolve.interfaces[fs_dir_interface].functions[name]
                .result
                .expect("result");
            assert_eq!(
                sizes.size(&result).size_wasm32(),
                usize::try_from(FS_DIR_OPEN_RESULT_SIZE).unwrap(),
                "{name} result size mismatch"
            );
        }
        let dir_entry = resolve.interfaces[fs_dir_interface].types["dir-entry"];
        let dir_entry_layout = record_layout(&resolve, &sizes, dir_entry);
        assert_eq!(
            (dir_entry_layout.size, dir_entry_layout.align),
            (FS_DIR_ENTRY_SIZE, 4)
        );
        assert_eq!(dir_entry_layout.fields[0].byte_offset, 0);
        assert_eq!(dir_entry_layout.fields[1].byte_offset, 8);

        let walk_entry = resolve.interfaces[fs_dir_interface].types["walk-entry"];
        let walk_entry_layout = record_layout(&resolve, &sizes, walk_entry);
        assert_eq!(
            (walk_entry_layout.size, walk_entry_layout.align),
            (FS_DIR_WALK_ENTRY_SIZE, 8)
        );
        assert_eq!(walk_entry_layout.fields[0].byte_offset, 0);
        assert_eq!(walk_entry_layout.fields[1].byte_offset, 8);
        assert_eq!(walk_entry_layout.fields[2].byte_offset, 16);

        let file_info = resolve.interfaces[fs_dir_interface].types["file-info"];
        let file_info_layout = record_layout(&resolve, &sizes, file_info);
        assert_eq!((file_info_layout.size, file_info_layout.align), (16, 8));
        assert_eq!(file_info_layout.fields[0].byte_offset, 0);
        assert_eq!(file_info_layout.fields[1].byte_offset, 8);
    }

    #[test]
    fn fs_dir_source_fixtures_compile_and_validate() {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for relative in [
            "tests/end-to-end/m27-fs-dir-basic.sico",
            "tests/end-to-end/m27-fs-dir-stream.sico",
        ] {
            let path = repo.join(relative);
            let text = std::fs::read_to_string(&path).expect("fixture source exists");
            let source = sico_source::SourceFile::from_text(
                sico_source::SourceId::new(0),
                path.display().to_string(),
                text,
            )
            .expect("source file builds");
            let mut module = sico_ir::lower_core(&source).unwrap_or_else(|error| {
                panic!("{relative}: lower_core failed: {error:?}");
            });
            for function in &mut module.functions {
                if function.name == "main" {
                    "run".clone_into(&mut function.name);
                }
            }
            let bytes = crate::compile_script_program(&module).unwrap_or_else(|error| {
                panic!("{relative}: compile_script_program failed: {error:?}");
            });
            assert_eq!(
                bytes,
                crate::compile_script_program(&module).unwrap(),
                "{relative}: compilation must be deterministic"
            );
            wasmparser::Validator::new()
                .validate_all(&bytes)
                .unwrap_or_else(|error| {
                    panic!("{relative}: Component failed wasmparser validation: {error:?}");
                });
            let mut fs_dir_imports = Vec::new();
            let mut streams_imports = Vec::new();
            for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
                if let Ok(wasmparser::Payload::ComponentImportSection(section)) = payload {
                    for import in section.into_iter().flatten() {
                        if import.name.name == FS_DIR_INTERFACE {
                            fs_dir_imports.push(import.name.name.to_owned());
                        } else if import.name.name == STREAMS_INTERFACE {
                            streams_imports.push(import.name.name.to_owned());
                        }
                    }
                }
            }
            assert_eq!(
                fs_dir_imports,
                vec![FS_DIR_INTERFACE.to_owned()],
                "{relative}: must import {FS_DIR_INTERFACE}"
            );
            assert_eq!(
                streams_imports,
                vec![STREAMS_INTERFACE.to_owned()],
                "{relative}: must import {STREAMS_INTERFACE}"
            );
        }
    }

    #[test]
    fn process_abi_sizes_match_script_profile_v1_wit() {
        let mut resolve = Resolve::default();
        let wit_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../wit");
        resolve
            .push_str("v0.wit", SCRIPT_WIT)
            .expect("script-profile-v0 wit must parse");
        let http2_text =
            std::fs::read_to_string(wit_dir.join("script-http2-v0/http2.wit")).expect("http2 wit");
        resolve
            .push_str("http2.wit", &http2_text)
            .expect("http2 wit must parse");
        let wit_text = std::fs::read_to_string(wit_dir.join("script-profile-v1/world.wit"))
            .expect("script-profile-v1 wit");
        let package = resolve
            .push_str("world.wit", &wit_text)
            .expect("script-profile-v1 wit must parse");
        let process_interface = resolve.packages[package]
            .interfaces
            .iter()
            .find_map(|(name, id)| (name == "process").then_some(*id))
            .expect("process interface");
        let mut sizes = SizeAlign::default();
        sizes.fill(&resolve);

        for name in ["run", "[method]child.wait"] {
            let result = resolve.interfaces[process_interface].functions[name]
                .result
                .expect("result");
            assert_eq!(
                sizes.size(&result).size_wasm32(),
                usize::try_from(PROCESS_EXIT_RESULT_SIZE).unwrap(),
                "{name} result size mismatch"
            );
        }
        let spawn_result = resolve.interfaces[process_interface].functions["spawn"]
            .result
            .expect("spawn result");
        assert_eq!(
            sizes.size(&spawn_result).size_wasm32(),
            usize::try_from(PROCESS_SPAWN_RESULT_SIZE).unwrap()
        );
        let kill_result = resolve.interfaces[process_interface].functions["[method]child.kill"]
            .result
            .expect("kill result");
        assert_eq!(
            sizes.size(&kill_result).size_wasm32(),
            usize::try_from(PROCESS_VOID_RESULT_SIZE).unwrap()
        );
    }

    #[test]
    fn process_source_fixtures_compile_and_validate() {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for relative in [
            "tests/end-to-end/m27-process-basic.sico",
            "tests/end-to-end/m27-process-stream.sico",
        ] {
            let path = repo.join(relative);
            let text = std::fs::read_to_string(&path).expect("fixture source exists");
            let source = sico_source::SourceFile::from_text(
                sico_source::SourceId::new(0),
                path.display().to_string(),
                text,
            )
            .expect("source file builds");
            let mut module = sico_ir::lower_core(&source).unwrap_or_else(|error| {
                panic!("{relative}: lower_core failed: {error:?}");
            });
            for function in &mut module.functions {
                if function.name == "main" {
                    "run".clone_into(&mut function.name);
                }
            }
            let bytes = crate::compile_script_program(&module).unwrap_or_else(|error| {
                panic!("{relative}: compile_script_program failed: {error:?}");
            });
            assert_eq!(
                bytes,
                crate::compile_script_program(&module).unwrap(),
                "{relative}: compilation must be deterministic"
            );
            wasmparser::Validator::new()
                .validate_all(&bytes)
                .unwrap_or_else(|error| {
                    panic!("{relative}: Component failed wasmparser validation: {error:?}");
                });
            let mut process_imports = Vec::new();
            let mut streams_imports = Vec::new();
            for payload in wasmparser::Parser::new(0).parse_all(&bytes) {
                if let Ok(wasmparser::Payload::ComponentImportSection(section)) = payload {
                    for import in section.into_iter().flatten() {
                        if import.name.name == PROCESS_INTERFACE {
                            process_imports.push(import.name.name.to_owned());
                        } else if import.name.name == STREAMS_INTERFACE {
                            streams_imports.push(import.name.name.to_owned());
                        }
                    }
                }
            }
            assert_eq!(
                process_imports,
                vec![PROCESS_INTERFACE.to_owned()],
                "{relative}: must import {PROCESS_INTERFACE}"
            );
            assert_eq!(
                streams_imports,
                vec![STREAMS_INTERFACE.to_owned()],
                "{relative}: must import {STREAMS_INTERFACE}"
            );
        }
    }
}
