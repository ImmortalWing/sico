use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use wasmtime::component::{ComponentType, Lift, Linker, Lower};

use crate::CancelToken;
use crate::RunState;
use crate::grants::{
    DirError, EntryKind, FsGrants, open_write_target, resolve_read, resolve_read_dir,
    resolve_write, scope_path_dir, walk_nofollow,
};
use crate::limits::{MAX_FS_DIR_ENTRIES, MAX_FS_FILE_BYTES, MAX_FS_PATH_BYTES};

/// Wires the scoped `sico:script/fs-read/fs-write@0.1.0` host functions.
/// Both instances always exist so a component built with fs imports links;
/// every call re-checks the grants and fails closed with a typed message.
/// The outer `wasmtime::Result` is the host trap channel; the inner
/// `Result<_, String>` is the WIT `result<_, string>` the guest matches on.
type FsReadOutcome = Result<(Result<Vec<u8>, String>,), wasmtime::Error>;
type FsExistsOutcome = Result<(Result<bool, String>,), wasmtime::Error>;
type FsWriteOutcome = Result<(Result<(), String>,), wasmtime::Error>;

pub(crate) fn link_fs(linker: &mut Linker<RunState>, fs: &FsGrants) -> Result<(), wasmtime::Error> {
    let read_roots = fs.read_roots.clone();
    let write_roots = fs.write_roots.clone();
    let mut fs_read = linker.instance("sico:script/fs-read@0.1.0")?;
    let roots = read_roots.clone();
    fs_read.func_wrap("read", move |_store, (path,): (String,)| -> FsReadOutcome {
        let outcome = (|| {
            let resolved = resolve_read(&roots, &path)?;
            let metadata = std::fs::metadata(&resolved).map_err(|error| format!("io: {error}"))?;
            if metadata.len() > MAX_FS_FILE_BYTES as u64 {
                return Err("resource-limit: file exceeds 8 MiB".to_owned());
            }
            std::fs::read(&resolved).map_err(|error| format!("io: {error}"))
        })();
        Ok((outcome,))
    })?;
    fs_read.func_wrap(
        "exists",
        move |_store, (path,): (String,)| -> FsExistsOutcome {
            Ok((resolve_read(&read_roots, &path).map(|resolved| resolved.is_file()),))
        },
    )?;
    let mut fs_write = linker.instance("sico:script/fs-write@0.1.0")?;
    fs_write.func_wrap(
        "write",
        move |_store, (path, content): (String, Vec<u8>)| -> FsWriteOutcome {
            let outcome = buffered_fs_write(&write_roots, &path, &content);
            Ok((outcome,))
        },
    )?;
    Ok(())
}

static ATOMIC_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Atomic sibling-temp write backing `sico:script/fs-write@0.1.0` `write`.
///
/// Writes the full payload into a unique sibling temporary file in the same
/// directory (`create_new(true)` so a symlink/collision is refused), calls
/// `sync_all()`, re-checks that the final target path is not a symlink/reparse
/// point (ADR-0021 D6), and atomically replaces the target with
/// `std::fs::rename`. Any failure before rename removes the temporary file and
/// leaves any pre-existing target untouched.
pub(crate) fn buffered_fs_write(
    write_roots: &[PathBuf],
    path: &str,
    content: &[u8],
) -> Result<(), String> {
    if content.len() > MAX_FS_FILE_BYTES {
        return Err("resource-limit: content exceeds 8 MiB".to_owned());
    }
    let resolved = resolve_write(write_roots, path)?;
    if let Ok(meta) = std::fs::symlink_metadata(&resolved) {
        if meta.file_type().is_symlink() {
            return Err("storage.write: path escapes the granted scope".to_owned());
        }
        if meta.is_dir() {
            return Err("io: target is a directory".to_owned());
        }
    }
    let parent = resolved
        .parent()
        .ok_or_else(|| "storage.write: path escapes the granted scope".to_owned())?;
    let seq = ATOMIC_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".sico-tmp-{}-{seq}", std::process::id()));
    let mut tmp_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)
        .map_err(|error| format!("io: {error}"))?;
    let write_outcome = (|| -> Result<(), String> {
        tmp_file
            .write_all(content)
            .map_err(|error| format!("io: {error}"))?;
        tmp_file
            .sync_all()
            .map_err(|error| format!("io: {error}"))?;
        Ok(())
    })();
    drop(tmp_file);
    if let Err(err) = write_outcome {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }
    if std::fs::symlink_metadata(&resolved).is_ok_and(|meta| meta.file_type().is_symlink()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err("storage.write: path escapes the granted scope".to_owned());
    }
    if let Err(error) = std::fs::rename(&tmp_path, &resolved) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("io: {error}"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// RFC-0060 `fs-dir` host provider.
//
// The operation functions below are the typed, directly-testable security
// surface: every bound is checked before allocation (D8), every refusal is a
// typed `DirError` code, and the write side is no-follow at every segment
// (D6). `link_fs_dir` delegates to them with the WIT ABI.
// ---------------------------------------------------------------------------

/// One listed entry (RFC-0060 `dir-entry`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirEntry {
    pub name: String,
    pub kind: EntryKind,
}

/// `stat` result (RFC-0060 `file-info`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileInfo {
    pub kind: EntryKind,
    pub size: u64,
}

/// `walk` options (RFC-0060 `walk-options`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WalkOptions {
    pub max_entries: u64,
    pub max_depth: u64,
    pub follow_symlinks: bool,
}

/// One `walk` result entry (RFC-0060 `walk-entry`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalkEntry {
    pub relative_path: String,
    pub kind: EntryKind,
    pub size: u64,
}

/// `min(max_entries, MAX_FS_DIR_ENTRIES)` — the effective absolute cap.
fn effective_entries(max_entries: u64) -> usize {
    usize::try_from(max_entries.min(MAX_FS_DIR_ENTRIES as u64)).unwrap_or(MAX_FS_DIR_ENTRIES)
}

fn host_kind(meta: &std::fs::Metadata) -> Result<EntryKind, DirError> {
    if meta.file_type().is_symlink() {
        Ok(EntryKind::Link)
    } else if meta.is_dir() {
        Ok(EntryKind::Directory)
    } else if meta.is_file() {
        Ok(EntryKind::File)
    } else {
        Err(DirError::Io)
    }
}

/// RFC-0060 `list-entries`: the sorted direct children of `dir` below the
/// read roots. `max_entries` (absolutely capped at `MAX_FS_DIR_ENTRIES`) is a
/// hard bound; at `max_entries + 1` the call refuses with `resource-limit` and
/// never truncates. A directory entry whose name is not representable as
/// UTF-8 refuses the whole call as `io` (never a lossy replacement).
pub(crate) fn list_entries(
    fs: &FsGrants,
    dir: &str,
    max_entries: u64,
) -> Result<Vec<DirEntry>, DirError> {
    let resolved = resolve_read_dir(&fs.read_roots, dir)?;
    let meta = std::fs::metadata(&resolved).map_err(|_| DirError::NotFound)?;
    if !meta.is_dir() {
        return Err(DirError::NotDirectory);
    }
    let effective = effective_entries(max_entries);
    let mut entries: Vec<DirEntry> = Vec::new();
    let iterator = std::fs::read_dir(&resolved).map_err(|_| DirError::Io)?;
    for entry in iterator {
        let entry = entry.map_err(|_| DirError::Io)?;
        if entries.len() >= effective {
            return Err(DirError::ResourceLimit); // the (max_entries+1)-th entry
        }
        let name = entry.file_name().to_str().ok_or(DirError::Io)?.to_owned();
        let meta = std::fs::symlink_metadata(entry.path()).map_err(|_| DirError::Io)?;
        let kind = host_kind(&meta)?;
        entries.push(DirEntry { name, kind });
    }
    entries.sort_by(|left, right| left.name.as_bytes().cmp(right.name.as_bytes()));
    Ok(entries)
}

/// RFC-0060 `stat`: metadata below the read roots. A directory reports
/// `size: 0`; no mtime/permissions are exposed. A symlink is followed only
/// when its resolution stays inside the granted root.
pub(crate) fn stat(fs: &FsGrants, path: &str) -> Result<FileInfo, DirError> {
    let resolved = resolve_read_dir(&fs.read_roots, path)?;
    let meta = std::fs::metadata(&resolved).map_err(|_| DirError::NotFound)?;
    let kind = host_kind(&meta)?;
    let size = if meta.is_file() { meta.len() } else { 0 };
    Ok(FileInfo { kind, size })
}

/// RFC-0060 `mkdir-all`: creates `path` and missing parents below the write
/// roots; idempotent (a second call is a no-op success). A component that is
/// an existing file is `exists`, never a silent overwrite. `.` is idempotent
/// success (the root already exists).
pub(crate) fn mkdir_all(fs: &FsGrants, path: &str) -> Result<(), DirError> {
    let Some(root) = fs.write_roots.first() else {
        return Err(DirError::Denied);
    };
    let clean = scope_path_dir(path)?;
    if clean.as_os_str().is_empty() {
        let meta = std::fs::metadata(root).map_err(|_| DirError::Io)?;
        if !meta.is_dir() {
            return Err(DirError::NotDirectory);
        }
        return Ok(()); // mkdir-all(".") is idempotent success
    }
    let mut prefix = root.clone();
    for component in clean.components() {
        prefix.push(component.as_os_str());
        match std::fs::symlink_metadata(&prefix) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(DirError::Escape); // no-follow at every segment
                }
                if meta.is_dir() {
                    continue; // exists: idempotent
                }
                return Err(DirError::Exists); // a file where a directory is needed
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::create_dir(&prefix) {
                    Ok(()) => {}
                    Err(create) if create.kind() == std::io::ErrorKind::AlreadyExists => {
                        let meta = std::fs::symlink_metadata(&prefix).map_err(|_| DirError::Io)?;
                        if meta.file_type().is_symlink() {
                            return Err(DirError::Escape);
                        }
                        if !meta.is_dir() {
                            return Err(DirError::Exists);
                        }
                    }
                    Err(_) => return Err(DirError::Io),
                }
            }
            Err(_) => return Err(DirError::Io),
        }
    }
    let meta = std::fs::symlink_metadata(&prefix).map_err(|_| DirError::Io)?;
    if meta.file_type().is_symlink() || !meta.is_dir() || !prefix.starts_with(root) {
        return Err(DirError::Escape);
    }
    Ok(())
}

/// RFC-0060 `remove-file`: removes a single file below the write roots. A
/// directory target (empty or not) is `not-directory` — v0 removes no
/// directory. `.` is `not-directory`.
pub(crate) fn remove_file(fs: &FsGrants, path: &str) -> Result<(), DirError> {
    let Some(root) = fs.write_roots.first() else {
        return Err(DirError::Denied);
    };
    let clean = scope_path_dir(path)?;
    if clean.as_os_str().is_empty() {
        return Err(DirError::NotDirectory); // remove-file(".") is not-directory
    }
    let resolved = walk_nofollow(root, &clean, true)?;
    if !resolved.exists {
        return Err(DirError::NotFound);
    }
    if resolved.kind == EntryKind::Directory {
        return Err(DirError::NotDirectory);
    }
    if resolved.kind == EntryKind::Link {
        return Err(DirError::Escape); // defensive: no-follow refuses earlier
    }
    std::fs::remove_file(&resolved.path).map_err(|_| DirError::Io)
}

/// RFC-0060 `rename`: renames within the first granted write root. The
/// source must exist; an existing target is `exists`; a cross-device move is
/// `io`. `.` as source resolves to the granted root itself.
pub(crate) fn rename(fs: &FsGrants, from_path: &str, to_path: &str) -> Result<(), DirError> {
    let Some(root) = fs.write_roots.first() else {
        return Err(DirError::Denied);
    };
    let from_clean = scope_path_dir(from_path)?;
    let to_clean = scope_path_dir(to_path)?;
    let from = walk_nofollow(root, &from_clean, true)?;
    if !from.exists {
        return Err(DirError::NotFound);
    }
    if from.kind == EntryKind::Link {
        return Err(DirError::Escape);
    }
    let to = walk_nofollow(root, &to_clean, true)?;
    if to.exists {
        return Err(DirError::Exists); // rename to an existing path → exists
    }
    std::fs::rename(&from.path, &to.path).map_err(|_| DirError::Io)
}

/// RFC-0060 `walk`: bounded recursive walk below the read roots, ordered
/// lexicographically by `relative-path`. `max-entries` is a hard bound (at
/// `max_entries + 1` the walk refuses with `resource-limit`, never a silent
/// truncation); `max-depth` is a NORMAL STOP — a directory at `max-depth` is
/// listed but not descended, and the walk succeeds. The walk fails closed on
/// the first escaping or unreadable entry.
pub(crate) fn walk(
    fs: &FsGrants,
    root_path: &str,
    options: WalkOptions,
) -> Result<Vec<WalkEntry>, DirError> {
    let resolved_root = resolve_read_dir(&fs.read_roots, root_path)?;
    let meta = std::fs::metadata(&resolved_root).map_err(|_| DirError::NotFound)?;
    if !meta.is_dir() {
        return Err(DirError::NotDirectory);
    }
    let effective = effective_entries(options.max_entries);
    // RFC-0060 walk bounds: containment is against the GRANTED root the walk
    // operates under, not the walk sub-root. A symlink to a sibling directory
    // inside the same granted root is traversable; one that leaves the granted
    // root fails closed. `resolve_read_dir` only returns a path under a
    // granted read root, so the root below is always found.
    let granted_root = fs
        .read_roots
        .iter()
        .find(|root| resolved_root.starts_with(root))
        .cloned();
    let containment_root = granted_root.as_deref().unwrap_or(&resolved_root);
    let mut result: Vec<WalkEntry> = Vec::new();
    // (absolute directory, "/"-separated relative prefix, depth)
    let mut stack: Vec<(PathBuf, String, u64)> = vec![(resolved_root.clone(), String::new(), 0)];
    while let Some((dir_path, relative_prefix, depth)) = stack.pop() {
        let iterator = std::fs::read_dir(&dir_path).map_err(|_| DirError::Io)?;
        for entry in iterator {
            let entry = entry.map_err(|_| DirError::Io)?;
            if result.len() >= effective {
                return Err(DirError::ResourceLimit); // the (max_entries+1)-th entry
            }
            let name = entry.file_name().to_str().ok_or(DirError::Io)?.to_owned();
            let relative = if relative_prefix.is_empty() {
                name.clone()
            } else {
                format!("{relative_prefix}/{name}")
            };
            if relative.len() > MAX_FS_PATH_BYTES {
                return Err(DirError::ResourceLimit);
            }
            let entry_abs = entry.path();
            let meta = std::fs::symlink_metadata(&entry_abs).map_err(|_| DirError::Io)?;
            let (kind, size, descend) = if meta.file_type().is_symlink() {
                if options.follow_symlinks {
                    let target = entry_abs.canonicalize().map_err(|_| DirError::Io)?;
                    if !target.starts_with(containment_root) {
                        return Err(DirError::Escape); // fail closed
                    }
                    let target_meta = std::fs::metadata(&target).map_err(|_| DirError::Io)?;
                    let target_kind = if target_meta.is_dir() {
                        EntryKind::Directory
                    } else if target_meta.is_file() {
                        EntryKind::File
                    } else {
                        return Err(DirError::Io);
                    };
                    let target_size = if target_meta.is_file() {
                        target_meta.len()
                    } else {
                        0
                    };
                    let descend = if target_meta.is_dir() {
                        Some(target)
                    } else {
                        None
                    };
                    (target_kind, target_size, descend)
                } else {
                    (EntryKind::Link, 0, None)
                }
            } else if meta.is_dir() {
                (EntryKind::Directory, 0, Some(entry_abs))
            } else if meta.is_file() {
                (EntryKind::File, meta.len(), None)
            } else {
                return Err(DirError::Io);
            };
            if let Some(target) = descend
                && depth < options.max_depth
            {
                // The child's own relative path is its prefix (never leading
                // `/`), which becomes its children's prefix.
                stack.push((target, relative.clone(), depth + 1));
            }
            result.push(WalkEntry {
                relative_path: relative,
                kind,
                size,
            });
        }
    }
    result.sort_by(|left, right| {
        left.relative_path
            .as_bytes()
            .cmp(right.relative_path.as_bytes())
    });
    Ok(result)
}

/// RFC-0060 `open-read`: opens a file below the read roots for streaming.
/// The containment check happens at open time; an escaping path or symlink is
/// `escape` and no handle exists. A directory target is `not-directory`.
pub(crate) fn open_read(fs: &FsGrants, path: &str) -> Result<std::fs::File, DirError> {
    let resolved = resolve_read_dir(&fs.read_roots, path)?;
    let meta = std::fs::metadata(&resolved).map_err(|_| DirError::NotFound)?;
    if meta.is_dir() {
        return Err(DirError::NotDirectory); // open-read(".") is not-directory
    }
    std::fs::File::open(&resolved).map_err(|_| DirError::Io)
}

/// RFC-0060 `open-write`: opens (create-if-missing + truncate-existing, never
/// append) a file below the write roots. The parent must already exist; a
/// directory target is `not-directory`. The final segment is opened no-follow.
pub(crate) fn open_write(fs: &FsGrants, path: &str) -> Result<std::fs::File, DirError> {
    let Some(root) = fs.write_roots.first() else {
        return Err(DirError::Denied);
    };
    let clean = scope_path_dir(path)?;
    if clean.as_os_str().is_empty() {
        return Err(DirError::NotDirectory); // open-write(".") is not-directory
    }
    let resolved = walk_nofollow(root, &clean, true)?;
    if resolved.exists && resolved.kind == EntryKind::Directory {
        return Err(DirError::NotDirectory);
    }
    open_write_target(&resolved.path, resolved.exists)
}

/// Bounded streaming read from a file handle: at most `max` bytes, clamped to
/// the M9 read bound (64 KiB). Never consults the 8 MiB buffered ceiling, so
/// a file larger than 8 MiB streams in bounded chunks. An empty result is EOF
/// (never an error). `max == 0` mirrors the M9 `resource-limit` refusal.
pub(crate) fn read_file_chunk(
    file: &mut std::fs::File,
    max: u64,
    cancel: &CancelToken,
) -> Result<Vec<u8>, DirError> {
    if cancel.is_cancelled() {
        return Err(DirError::Cancelled);
    }
    let want =
        usize::try_from(max.min(crate::MAX_STREAM_READ)).unwrap_or(crate::MAX_STREAM_READ as usize);
    if want == 0 {
        return Err(DirError::ResourceLimit);
    }
    let mut buffer = vec![0_u8; want];
    let read = file.read(&mut buffer).map_err(|_| DirError::Io)?;
    buffer.truncate(read);
    Ok(buffer)
}

/// One bounded streaming write to a file handle: at most `MAX_STREAM_WRITE`
/// (1 MiB) per call. `bytes.len() > MAX_STREAM_WRITE` is a typed
/// `resource-limit` (the M9 write bound), never a silent truncation.
pub(crate) fn write_file_chunk(
    file: &mut std::fs::File,
    bytes: &[u8],
    cancel: &CancelToken,
) -> Result<(), DirError> {
    if cancel.is_cancelled() {
        return Err(DirError::Cancelled);
    }
    if bytes.len() > crate::MAX_STREAM_WRITE {
        return Err(DirError::ResourceLimit);
    }
    file.write_all(bytes).map_err(|_| DirError::Io)
}

/// The RFC-0060 `fs-dir` host provider, exposed so the M27 gate-2 corpus can
/// drive the exact host-side security surface (typed refusals, no-follow,
/// bounds) against real fixtures. Each method delegates to the typed
/// operation above; `link_fs_dir` uses the same operations through the WIT
/// ABI.
#[derive(Clone, Copy, Debug, Default)]
pub struct FsDirProvider;

impl FsDirProvider {
    pub fn list_entries(
        &self,
        fs: &FsGrants,
        dir: &str,
        max_entries: u64,
    ) -> Result<Vec<DirEntry>, DirError> {
        list_entries(fs, dir, max_entries)
    }

    pub fn stat(&self, fs: &FsGrants, path: &str) -> Result<FileInfo, DirError> {
        stat(fs, path)
    }

    pub fn mkdir_all(&self, fs: &FsGrants, path: &str) -> Result<(), DirError> {
        mkdir_all(fs, path)
    }

    pub fn remove_file(&self, fs: &FsGrants, path: &str) -> Result<(), DirError> {
        remove_file(fs, path)
    }

    pub fn rename(&self, fs: &FsGrants, from_path: &str, to_path: &str) -> Result<(), DirError> {
        rename(fs, from_path, to_path)
    }

    pub fn walk(
        &self,
        fs: &FsGrants,
        root: &str,
        options: WalkOptions,
    ) -> Result<Vec<WalkEntry>, DirError> {
        walk(fs, root, options)
    }

    pub fn open_read(&self, fs: &FsGrants, path: &str) -> Result<std::fs::File, DirError> {
        open_read(fs, path)
    }

    pub fn open_write(&self, fs: &FsGrants, path: &str) -> Result<std::fs::File, DirError> {
        open_write(fs, path)
    }

    /// Bounded streaming read (never consults the 8 MiB buffered ceiling).
    pub fn read_chunk(
        &self,
        file: &mut std::fs::File,
        max: u64,
        cancel: &CancelToken,
    ) -> Result<Vec<u8>, DirError> {
        read_file_chunk(file, max, cancel)
    }

    /// One bounded streaming write (≤ 1 MiB, all-or-error for the call).
    pub fn write_chunk(
        &self,
        file: &mut std::fs::File,
        bytes: &[u8],
        cancel: &CancelToken,
    ) -> Result<(), DirError> {
        write_file_chunk(file, bytes, cancel)
    }
}

// ---------------------------------------------------------------------------
// WIT ABI. The enum types below mirror the frozen WIT `dir-error` and
// `entry-kind`; `link_fs_dir` registers the `sico:script/fs-dir@1.2.0`
// instance and delegates to the typed provider above.
// ---------------------------------------------------------------------------

/// WIT `dir-error` discriminant.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
enum DirErrorWit {
    #[component(name = "denied")]
    Denied,
    #[component(name = "escape")]
    Escape,
    #[component(name = "not-found")]
    NotFound,
    #[component(name = "not-directory")]
    NotDirectory,
    #[component(name = "exists")]
    Exists,
    #[component(name = "invalid-input")]
    InvalidInput,
    #[component(name = "resource-limit")]
    ResourceLimit,
    #[component(name = "cancelled")]
    Cancelled,
    #[component(name = "io")]
    Io,
}

impl From<DirError> for DirErrorWit {
    fn from(error: DirError) -> Self {
        match error {
            DirError::Denied => DirErrorWit::Denied,
            DirError::Escape => DirErrorWit::Escape,
            DirError::NotFound => DirErrorWit::NotFound,
            DirError::NotDirectory => DirErrorWit::NotDirectory,
            DirError::Exists => DirErrorWit::Exists,
            DirError::InvalidInput => DirErrorWit::InvalidInput,
            DirError::ResourceLimit => DirErrorWit::ResourceLimit,
            DirError::Cancelled => DirErrorWit::Cancelled,
            DirError::Io => DirErrorWit::Io,
        }
    }
}

/// WIT `entry-kind` discriminant.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ComponentType, Lower)]
#[component(enum)]
#[repr(u8)]
enum EntryKindWit {
    #[component(name = "file")]
    File,
    #[component(name = "directory")]
    Directory,
    #[component(name = "symlink")]
    Symlink,
}

impl From<EntryKind> for EntryKindWit {
    fn from(kind: EntryKind) -> Self {
        match kind {
            EntryKind::File => EntryKindWit::File,
            EntryKind::Directory => EntryKindWit::Directory,
            EntryKind::Link => EntryKindWit::Symlink,
        }
    }
}

#[derive(Clone, Copy, Debug, ComponentType, Lift)]
#[component(record)]
struct ListOptionsWit {
    #[component(name = "max-entries")]
    max_entries: u64,
}

#[derive(Clone, Debug, ComponentType, Lower)]
#[component(record)]
struct DirEntryWit {
    name: String,
    kind: EntryKindWit,
}

#[derive(Clone, Copy, Debug, ComponentType, Lower)]
#[component(record)]
struct FileInfoWit {
    kind: EntryKindWit,
    size: u64,
}

#[derive(Clone, Copy, Debug, ComponentType, Lift)]
#[component(record)]
struct WalkOptionsWit {
    #[component(name = "max-entries")]
    max_entries: u64,
    #[component(name = "max-depth")]
    max_depth: u64,
    #[component(name = "follow-symlinks")]
    follow_symlinks: bool,
}

#[derive(Clone, Debug, ComponentType, Lower)]
#[component(record)]
struct WalkEntryWit {
    #[component(name = "relative-path")]
    relative_path: String,
    kind: EntryKindWit,
    size: u64,
}

type DirListOutcome = Result<(Result<Vec<DirEntryWit>, DirErrorWit>,), wasmtime::Error>;
type DirStatOutcome = Result<(Result<FileInfoWit, DirErrorWit>,), wasmtime::Error>;
type DirVoidOutcome = Result<(Result<(), DirErrorWit>,), wasmtime::Error>;
type DirWalkOutcome = Result<(Result<Vec<WalkEntryWit>, DirErrorWit>,), wasmtime::Error>;
type DirOpenReadOutcome = Result<
    (Result<wasmtime::component::Resource<crate::HostInputStream>, DirErrorWit>,),
    wasmtime::Error,
>;
type DirOpenWriteOutcome = Result<
    (Result<wasmtime::component::Resource<crate::HostOutputStream>, DirErrorWit>,),
    wasmtime::Error,
>;

/// Wires the `sico:script/fs-dir@1.2.0` host functions (RFC-0060). Every call
/// delegates to the typed provider; every refusal is the WIT `dir-error`.
/// `open-read`/`open-write` return the M9 stream resources (file-backed).
pub(crate) fn link_fs_dir(
    linker: &mut Linker<RunState>,
    fs: &FsGrants,
) -> Result<(), wasmtime::Error> {
    let read_roots = fs.read_roots.clone();
    let write_roots = fs.write_roots.clone();
    let mut fs_dir = linker.instance("sico:script/fs-dir@1.2.0")?;
    let roots = read_roots.clone();
    fs_dir.func_wrap(
        "list-entries",
        move |_store, (dir, options): (String, ListOptionsWit)| -> DirListOutcome {
            let outcome = list_entries(
                &FsGrants {
                    read_roots: roots.clone(),
                    write_roots: Vec::new(),
                },
                &dir,
                options.max_entries,
            )
            .map(|entries| {
                entries
                    .into_iter()
                    .map(|entry| DirEntryWit {
                        name: entry.name,
                        kind: EntryKindWit::from(entry.kind),
                    })
                    .collect()
            })
            .map_err(DirErrorWit::from);
            Ok((outcome,))
        },
    )?;
    let roots = read_roots.clone();
    fs_dir.func_wrap(
        "stat",
        move |_store, (path,): (String,)| -> DirStatOutcome {
            let outcome = stat(
                &FsGrants {
                    read_roots: roots.clone(),
                    write_roots: Vec::new(),
                },
                &path,
            )
            .map(|info| FileInfoWit {
                kind: EntryKindWit::from(info.kind),
                size: info.size,
            })
            .map_err(DirErrorWit::from);
            Ok((outcome,))
        },
    )?;
    let roots = write_roots.clone();
    fs_dir.func_wrap(
        "mkdir-all",
        move |_store, (path,): (String,)| -> DirVoidOutcome {
            let outcome = mkdir_all(
                &FsGrants {
                    read_roots: Vec::new(),
                    write_roots: roots.clone(),
                },
                &path,
            )
            .map_err(DirErrorWit::from);
            Ok((outcome,))
        },
    )?;
    let roots = write_roots.clone();
    fs_dir.func_wrap(
        "remove-file",
        move |_store, (path,): (String,)| -> DirVoidOutcome {
            let outcome = remove_file(
                &FsGrants {
                    read_roots: Vec::new(),
                    write_roots: roots.clone(),
                },
                &path,
            )
            .map_err(DirErrorWit::from);
            Ok((outcome,))
        },
    )?;
    let roots = write_roots.clone();
    fs_dir.func_wrap(
        "rename",
        move |_store, (from_path, to_path): (String, String)| -> DirVoidOutcome {
            let outcome = rename(
                &FsGrants {
                    read_roots: Vec::new(),
                    write_roots: roots.clone(),
                },
                &from_path,
                &to_path,
            )
            .map_err(DirErrorWit::from);
            Ok((outcome,))
        },
    )?;
    let roots = read_roots.clone();
    fs_dir.func_wrap(
        "walk",
        move |_store, (root, options): (String, WalkOptionsWit)| -> DirWalkOutcome {
            let outcome = walk(
                &FsGrants {
                    read_roots: roots.clone(),
                    write_roots: Vec::new(),
                },
                &root,
                WalkOptions {
                    max_entries: options.max_entries,
                    max_depth: options.max_depth,
                    follow_symlinks: options.follow_symlinks,
                },
            )
            .map(|entries| {
                entries
                    .into_iter()
                    .map(|entry| WalkEntryWit {
                        relative_path: entry.relative_path,
                        kind: EntryKindWit::from(entry.kind),
                        size: entry.size,
                    })
                    .collect()
            })
            .map_err(DirErrorWit::from);
            Ok((outcome,))
        },
    )?;
    let roots = read_roots;
    fs_dir.func_wrap(
        "open-read",
        move |mut store: wasmtime::StoreContextMut<'_, RunState>,
              (path,): (String,)|
              -> DirOpenReadOutcome {
            let outcome = match open_read(
                &FsGrants {
                    read_roots: roots.clone(),
                    write_roots: Vec::new(),
                },
                &path,
            ) {
                Ok(file) => {
                    if store.data().streams_live >= crate::MAX_LIVE_STREAMS {
                        Err(DirErrorWit::ResourceLimit)
                    } else {
                        match store.data_mut().table.push(crate::HostInputStream {
                            terminal: false,
                            file: Some(file),
                        }) {
                            Ok(resource) => {
                                store.data_mut().streams_live += 1;
                                Ok(resource)
                            }
                            Err(_) => Err(DirErrorWit::Io),
                        }
                    }
                }
                Err(error) => Err(DirErrorWit::from(error)),
            };
            Ok((outcome,))
        },
    )?;
    fs_dir.func_wrap(
        "open-write",
        move |mut store: wasmtime::StoreContextMut<'_, RunState>,
              (path,): (String,)|
              -> DirOpenWriteOutcome {
            let outcome = match open_write(
                &FsGrants {
                    read_roots: Vec::new(),
                    write_roots: write_roots.clone(),
                },
                &path,
            ) {
                Ok(file) => {
                    if store.data().streams_live >= crate::MAX_LIVE_STREAMS {
                        Err(DirErrorWit::ResourceLimit)
                    } else {
                        match store.data_mut().table.push(crate::HostOutputStream {
                            stderr: false,
                            terminal: false,
                            file: Some(file),
                        }) {
                            Ok(resource) => {
                                store.data_mut().streams_live += 1;
                                Ok(resource)
                            }
                            Err(_) => Err(DirErrorWit::Io),
                        }
                    }
                }
                Err(error) => Err(DirErrorWit::from(error)),
            };
            Ok((outcome,))
        },
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// The buffered `fs-write` no-follow fix (the path the archived T1 finding
// sat on) is pinned here against the REAL resolution + open, not a recreated
// implementation: `buffered_fs_write` is the exact body the `link_fs`
// `[method]fs-write.write` closure delegates to.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod buffered_write_tests {
    use super::*;
    use crate::grants::FsGrants;
    use std::path::{Path, PathBuf};

    /// One isolated fixture: a canonicalized grant root plus a sibling
    /// `outside` directory for escape targets.
    struct TestFixture {
        base: PathBuf,
        root: PathBuf,
        outside: PathBuf,
    }

    impl TestFixture {
        fn new(tag: &str) -> Self {
            let base = std::env::temp_dir()
                .join(format!("sico-m27-fsdir-buf-{tag}-{}", std::process::id()));
            let root = base.join("root");
            let outside = base.join("outside");
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            Self {
                base,
                root,
                outside,
            }
        }

        fn grants(&self) -> FsGrants {
            FsGrants {
                read_roots: vec![self.root.canonicalize().unwrap()],
                write_roots: vec![self.root.canonicalize().unwrap()],
            }
        }
    }

    impl Drop for TestFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    #[cfg(windows)]
    fn make_junction(target: &Path, link: &Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }

    #[cfg(windows)]
    fn make_file_symlink(target: &Path, link: &Path) -> bool {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }

    #[cfg(not(windows))]
    fn make_junction(target: &Path, link: &Path) -> bool {
        std::os::unix::fs::symlink(target, link).is_ok()
    }

    #[cfg(not(windows))]
    fn make_file_symlink(target: &Path, link: &Path) -> bool {
        std::os::unix::fs::symlink(target, link).is_ok()
    }

    /// The buffered `fs-write.write` path refuses a final-segment reparse
    /// point with the typed `escape` string and never writes outside the
    /// granted root — the archived T1 finding, pinned on the real path.
    #[test]
    fn buffered_fs_write_refuses_final_segment_reparse_point() {
        let fixture = TestFixture::new("final");
        let grants = fixture.grants();
        std::fs::write(fixture.outside.join("target.txt"), b"original").unwrap();

        // A file symlink at the final segment (needs
        // `SeCreateSymbolicLinkPrivilege`), otherwise a directory junction —
        // both are reparse points the no-follow write must refuse.
        let link = fixture.root.join("leak");
        let created = if make_file_symlink(&fixture.outside.join("target.txt"), &link) {
            true
        } else {
            make_junction(&fixture.outside, &link)
        };
        assert!(created, "could not plant a reparse point on this host");

        let error = buffered_fs_write(&grants.write_roots, "leak", b"pwned").unwrap_err();
        assert!(
            error.contains("escape"),
            "the buffered write must refuse with the typed escape code, got: {error}"
        );
        assert_eq!(
            std::fs::read(fixture.outside.join("target.txt")).unwrap(),
            b"original",
            "the buffered write must not have followed the reparse point"
        );
        assert!(!fixture.outside.join("leak").exists());

        // The happy path still writes through the same real path.
        buffered_fs_write(&grants.write_roots, "ok.txt", b"fine")
            .expect("a normal buffered write succeeds");
        assert_eq!(std::fs::read(fixture.root.join("ok.txt")).unwrap(), b"fine");
    }

    fn temp_leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.starts_with(".sico-tmp-"))
            .collect()
    }

    #[test]
    fn atomic_fs_write_creates_overwrites_and_cleans_up() {
        let fixture = TestFixture::new("atomic");
        let grants = fixture.grants();

        buffered_fs_write(&grants.write_roots, "data.bin", b"first-version").unwrap();
        assert_eq!(
            std::fs::read(fixture.root.join("data.bin")).unwrap(),
            b"first-version"
        );
        assert!(temp_leftovers(&fixture.root).is_empty());

        buffered_fs_write(&grants.write_roots, "data.bin", b"second").unwrap();
        assert_eq!(
            std::fs::read(fixture.root.join("data.bin")).unwrap(),
            b"second"
        );
        assert!(temp_leftovers(&fixture.root).is_empty());

        let too_big = vec![0u8; MAX_FS_FILE_BYTES + 1];
        let err = buffered_fs_write(&grants.write_roots, "data.bin", &too_big).unwrap_err();
        assert!(err.contains("resource-limit"), "unexpected error: {err}");
        assert_eq!(
            std::fs::read(fixture.root.join("data.bin")).unwrap(),
            b"second",
            "rejected oversized write must leave existing file intact"
        );
        assert!(temp_leftovers(&fixture.root).is_empty());

        std::fs::create_dir_all(fixture.root.join("subdir")).unwrap();
        let dir_err = buffered_fs_write(&grants.write_roots, "subdir", b"nope").unwrap_err();
        assert!(dir_err.contains("directory"), "unexpected error: {dir_err}");
        assert!(temp_leftovers(&fixture.root).is_empty());
    }
}
