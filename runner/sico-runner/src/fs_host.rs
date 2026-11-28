use wasmtime::component::Linker;

use crate::RunState;
use crate::grants::{FsGrants, resolve_read, resolve_write};
use crate::limits::MAX_FS_FILE_BYTES;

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
            let outcome = (|| {
                if content.len() > MAX_FS_FILE_BYTES {
                    return Err("resource-limit: content exceeds 8 MiB".to_owned());
                }
                let resolved = resolve_write(&write_roots, &path)?;
                std::fs::write(&resolved, &content).map_err(|error| format!("io: {error}"))
            })();
            Ok((outcome,))
        },
    )?;
    Ok(())
}
