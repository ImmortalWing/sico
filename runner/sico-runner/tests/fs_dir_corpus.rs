//! M27 gate 2 corpus: RFC-0060 `fs-dir@1.2.0` positive + hostile security
//! corpus against the real host provider on the real host OS.
//!
//! The runner's host side is exercised directly through the typed
//! [`sico_runner::FsDirProvider`] surface (the exact functions `link_fs_dir`
//! wires into the WIT ABI), against real fixture trees with real reparse
//! points. Every refusal is pinned by its typed `DirError` code — never by
//! "the call failed".
//!
//! Symlink note: creating a FILE symbolic link on Windows requires the
//! `SeCreateSymbolicLinkPrivilege` (developer mode or elevation); this test
//! runs unprivileged, so the file-symlink final-segment case falls back to a
//! DIRECTORY junction (`mklink /J`, which needs no privilege) — the no-follow
//! check is `FileType::is_symlink()`, which covers both symlinks and
//! junctions/reparse points, so the refusal identity is the same. The
//! archived `resolve_write` behaviour is reproduced in-test to demonstrate the
//! before/after difference without needing a privilege.

use std::io::Write;
use std::path::{Path, PathBuf};

use sico_runner::{
    CancelToken, DirError, EntryKind, FsDirProvider, FsGrants, MAX_FS_PATH_BYTES, WalkOptions,
};

const PROVIDER: FsDirProvider = FsDirProvider;

/// One isolated fixture: a granted root plus a sibling `outside` directory
/// for escape tests, both under one temp base.
struct Fixture {
    base: PathBuf,
    root: PathBuf,
    outside: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("sico-m27-fsdir-{tag}-{}", std::process::id()));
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

    /// The runner's contract: grant roots are canonicalized by the caller.
    fn grants(&self) -> FsGrants {
        FsGrants {
            read_roots: vec![self.root.canonicalize().unwrap()],
            write_roots: vec![self.root.canonicalize().unwrap()],
        }
    }

    /// Write a file inside the granted root.
    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
    }

    /// Write a file into the sibling `outside` directory (the escape target).
    fn write_outside(&self, relative: &str, bytes: &[u8]) {
        let path = self.outside.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Creates a directory junction (reparse point) `link -> target` without
/// elevation (Windows `mklink /J`). Returns false if creation failed.
#[cfg(windows)]
fn make_junction(target: &Path, link: &Path) -> bool {
    std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output() // capture (and discard) mklink's own stdout/stderr
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Attempts to create a FILE symbolic link; `Ok(true)` means it was created,
/// `Ok(false)` means creation failed (e.g. no `SeCreateSymbolicLinkPrivilege`).
#[cfg(windows)]
fn make_file_symlink(target: &Path, link: &Path) -> Result<bool, std::io::Error> {
    match std::os::windows::fs::symlink_file(target, link) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(not(windows))]
fn make_junction(target: &Path, link: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[cfg(not(windows))]
fn make_file_symlink(target: &Path, link: &Path) -> Result<bool, std::io::Error> {
    std::os::unix::fs::symlink(target, link).map(|_| true)
}

fn assert_code(result: Result<(), DirError>, expected: DirError, what: &str) {
    match result {
        Ok(()) => panic!(
            "expected {what} to refuse with {:?}, but it succeeded",
            expected
        ),
        Err(code) => assert_eq!(code, expected, "{what} refused with the wrong code"),
    }
}

#[test]
fn positive_corpus_covers_every_operation() {
    let fixture = Fixture::new("positive");
    let grants = fixture.grants();

    // Seed a tree below the root.
    fixture.write("log.txt", b"hello world");
    fixture.write("build/out.bin", &[1_u8, 2, 3, 4]);
    fixture.write("build/sub/deep.log", b"deep");
    std::fs::create_dir_all(fixture.root.join("empty")).unwrap();

    // list-entries(".") returns the sorted direct children of the root.
    let entries = PROVIDER
        .list_entries(&grants, ".", 100)
        .expect("list-entries('.') succeeds");
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, vec!["build", "empty", "log.txt"]);
    assert_eq!(entries[0].kind, EntryKind::Directory); // build
    assert_eq!(entries[1].kind, EntryKind::Directory); // empty
    assert_eq!(entries[2].kind, EntryKind::File); // log.txt

    // list-entries on a subdirectory.
    let build = PROVIDER
        .list_entries(&grants, "build", 100)
        .expect("list-entries('build') succeeds");
    assert_eq!(build.len(), 2);
    assert_eq!(build[0].name, "out.bin");
    assert_eq!(build[0].kind, EntryKind::File);
    assert_eq!(build[1].name, "sub");
    assert_eq!(build[1].kind, EntryKind::Directory);

    // stat.
    let info = PROVIDER.stat(&grants, "log.txt").expect("stat succeeds");
    assert_eq!(info.kind, EntryKind::File);
    assert_eq!(info.size, 11);
    let dir_info = PROVIDER.stat(&grants, "build").expect("stat dir succeeds");
    assert_eq!(dir_info.kind, EntryKind::Directory);
    assert_eq!(dir_info.size, 0); // a directory reports size 0

    // mkdir-all creates parents and is idempotent.
    PROVIDER
        .mkdir_all(&grants, "a/b/c")
        .expect("mkdir-all creates parents");
    assert!(fixture.root.join("a/b/c").is_dir());
    PROVIDER
        .mkdir_all(&grants, "a/b/c")
        .expect("mkdir-all idempotent");

    // remove-file.
    fixture.write("stale.tmp", b"stale");
    PROVIDER
        .remove_file(&grants, "stale.tmp")
        .expect("remove-file succeeds");
    assert!(!fixture.root.join("stale.tmp").exists());

    // rename.
    fixture.write("a.tmp", b"a");
    PROVIDER
        .rename(&grants, "a.tmp", "b.tmp")
        .expect("rename succeeds");
    assert!(!fixture.root.join("a.tmp").exists());
    assert_eq!(std::fs::read(fixture.root.join("b.tmp")).unwrap(), b"a");

    // walk returns the sorted bounded tree (files AND directories), ordered
    // lexicographically by relative-path.
    let walk = PROVIDER
        .walk(
            &grants,
            ".",
            WalkOptions {
                max_entries: 1000,
                max_depth: 8,
                follow_symlinks: false,
            },
        )
        .expect("walk succeeds");
    let paths: Vec<&str> = walk
        .iter()
        .map(|entry| entry.relative_path.as_str())
        .collect();
    assert_eq!(
        paths,
        vec![
            "a",
            "a/b",
            "a/b/c",
            "b.tmp",
            "build",
            "build/out.bin",
            "build/sub",
            "build/sub/deep.log",
            "empty",
            "log.txt",
        ]
    );
    let deep = walk
        .iter()
        .find(|entry| entry.relative_path == "build/sub/deep.log")
        .unwrap();
    assert_eq!(deep.kind, EntryKind::File);
    assert_eq!(deep.size, 4);

    // open-read returns a readable handle.
    let mut reader = PROVIDER
        .open_read(&grants, "log.txt")
        .expect("open-read succeeds");
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut buf).unwrap();
    assert_eq!(buf, b"hello world");

    // open-write creates the file (create-if-missing + truncate-existing).
    let mut writer = PROVIDER
        .open_write(&grants, "new.txt")
        .expect("open-write succeeds");
    writer.write_all(b"written").unwrap();
    drop(writer);
    assert_eq!(
        std::fs::read(fixture.root.join("new.txt")).unwrap(),
        b"written"
    );
    // truncate-existing on a second open.
    let mut writer = PROVIDER
        .open_write(&grants, "new.txt")
        .expect("open-write truncates");
    writer.write_all(b"x").unwrap();
    drop(writer);
    assert_eq!(std::fs::read(fixture.root.join("new.txt")).unwrap(), b"x");
}

#[test]
fn path_escape_is_refused() {
    let fixture = Fixture::new("escape");
    let grants = fixture.grants();
    fixture.write("sub/deep.log", b"deep");

    // Parent components.
    assert_code(
        PROVIDER.list_entries(&grants, "../etc", 10).map(|_| ()),
        DirError::Escape,
        "parent escape (list-entries)",
    );
    assert_code(
        PROVIDER.stat(&grants, "../../etc/passwd").map(|_| ()),
        DirError::Escape,
        "parent escape (stat)",
    );
    assert_code(
        PROVIDER.open_write(&grants, "sub/../../leak").map(|_| ()),
        DirError::Escape,
        "parent escape (open-write)",
    );

    // Absolute path.
    let absolute = format!("{}", fixture.outside.display());
    assert_code(
        PROVIDER.stat(&grants, &absolute).map(|_| ()),
        DirError::Escape,
        "absolute path (stat)",
    );

    // Windows separator / colon inside a component.
    assert_code(
        PROVIDER.list_entries(&grants, "sub\\file", 10).map(|_| ()),
        DirError::Escape,
        "backslash separator",
    );
    assert_code(
        PROVIDER.stat(&grants, "sub:file").map(|_| ()),
        DirError::Escape,
        "colon separator",
    );
}

#[test]
fn no_grant_is_denied() {
    let grants = FsGrants::default();
    assert_code(
        PROVIDER.list_entries(&grants, ".", 10).map(|_| ()),
        DirError::Denied,
        "empty read grant (list-entries)",
    );
    assert_code(
        PROVIDER.mkdir_all(&grants, "a").map(|_| ()),
        DirError::Denied,
        "empty write grant (mkdir-all)",
    );
    assert_code(
        PROVIDER.open_write(&grants, "a").map(|_| ()),
        DirError::Denied,
        "empty write grant (open-write)",
    );
}

#[test]
fn symlink_escape_parent_segment_is_refused() {
    let fixture = Fixture::new("symlink-parent");
    let grants = fixture.grants();
    fixture.write_outside("secret.txt", b"secret");
    // A junction inside the root pointing to the outside directory.
    let junction = fixture.root.join("junc");
    if !make_junction(&fixture.outside, &junction) {
        eprintln!("SKIP: junction creation not permitted on this host");
        return;
    }
    assert_code(
        PROVIDER.open_write(&grants, "junc/leak.tmp").map(|_| ()),
        DirError::Escape,
        "parent-segment reparse point (open-write)",
    );
    assert_code(
        PROVIDER.stat(&grants, "junc/secret.txt").map(|_| ()),
        DirError::Escape,
        "parent-segment reparse point (stat)",
    );
    assert!(!fixture.outside.join("leak.tmp").exists());
}

#[test]
fn symlink_escape_final_segment_is_refused() {
    let fixture = Fixture::new("symlink-final");
    let grants = fixture.grants();
    fixture.write_outside("target.txt", b"original");

    // Case 1: a FILE symbolic link at the final segment (needs elevation).
    let file_link = fixture.root.join("leak.lnk");
    let file_ok = make_file_symlink(&fixture.outside.join("target.txt"), &file_link);
    match file_ok {
        Ok(true) => {
            // The hostile write through the link must be a typed escape.
            assert_code(
                PROVIDER.open_write(&grants, "leak.lnk").map(|_| ()),
                DirError::Escape,
                "final-segment file symlink (open-write)",
            );
            assert_eq!(
                std::fs::read(fixture.outside.join("target.txt")).unwrap(),
                b"original",
                "the write must not have followed the link"
            );
        }
        Ok(false) => {
            eprintln!(
                "note: file symbolic link requires SeCreateSymbolicLinkPrivilege; \
                 exercising the equivalent directory reparse point (junction) instead"
            );
        }
        Err(error) => panic!("symlink_file failed unexpectedly: {error}"),
    }

    // Case 2: a directory junction at the final segment (no privilege needed).
    let junction = fixture.root.join("junc");
    if make_junction(&fixture.outside, &junction) {
        assert_code(
            PROVIDER.open_write(&grants, "junc").map(|_| ()),
            DirError::Escape,
            "final-segment reparse point (open-write)",
        );
        assert_code(
            PROVIDER.open_read(&grants, "junc").map(|_| ()),
            DirError::Escape,
            "final-segment reparse point (open-read)",
        );
    } else {
        eprintln!("note: junction creation not permitted on this host");
    }
}

/// Reproduces the ARCHIVED `resolve_write` (parent-only normalisation) to show
/// the before/after difference on the hostile fixture: the archived logic
/// returns the candidate (no refusal) for a final-segment reparse point and
/// the old `std::fs::write` would follow it; the fixed provider refuses
/// `escape` and never follows.
#[test]
fn symlink_escape_before_after_proof() {
    let fixture = Fixture::new("symlink-before-after");
    let grants = fixture.grants();
    fixture.write_outside("target.txt", b"original");
    let junction = fixture.root.join("junc");
    if !make_junction(&fixture.outside, &junction) {
        eprintln!("SKIP: junction creation not permitted on this host");
        return;
    }

    // BEFORE: the archived resolve_write only normalises the parent, so a
    // final-segment reparse point passes containment and the write follows it.
    let archived = archived_resolve_write(&grants.write_roots[0], "junc");
    assert!(
        archived.is_ok(),
        "archived resolve_write accepted the final-segment reparse point (the vulnerability)"
    );
    // The old code then called std::fs::write on that path. For a junction the
    // write lands on the resolved target (a directory), which is why the
    // escape was only a hard IO error for junctions but a real outside write
    // for a file symlink (needs elevation). The containment decision was
    // absent either way.

    // AFTER: the fixed provider refuses with the typed escape code.
    assert_code(
        PROVIDER.open_write(&grants, "junc").map(|_| ()),
        DirError::Escape,
        "fixed provider refuses the final-segment reparse point",
    );
    assert_eq!(
        std::fs::read(fixture.outside.join("target.txt")).unwrap(),
        b"original",
        "no write reached outside the granted root"
    );
}

#[test]
fn dot_spelling_corner_cases() {
    let fixture = Fixture::new("dot");
    let grants = fixture.grants();
    fixture.write("x.txt", b"x");

    // list-entries / stat / walk address the root itself.
    let entries = PROVIDER
        .list_entries(&grants, ".", 100)
        .expect("list-entries('.')");
    assert!(entries.iter().any(|entry| entry.name == "x.txt"));
    let root_stat = PROVIDER.stat(&grants, ".").expect("stat('.')");
    assert_eq!(root_stat.kind, EntryKind::Directory);
    let root_walk = PROVIDER
        .walk(
            &grants,
            ".",
            WalkOptions {
                max_entries: 100,
                max_depth: 8,
                follow_symlinks: false,
            },
        )
        .expect("walk('.')");
    assert_eq!(root_walk.len(), 1);

    // mkdir-all(".") is idempotent success (the root already exists).
    PROVIDER
        .mkdir_all(&grants, ".")
        .expect("mkdir-all('.') is idempotent success");

    // remove-file(".") is not-directory (the root is a directory).
    assert_code(
        PROVIDER.remove_file(&grants, ".").map(|_| ()),
        DirError::NotDirectory,
        "remove-file('.')",
    );

    // rename(".", x) takes the root as the source; renaming the root into its
    // own subtree is impossible on Windows → io.
    assert_code(
        PROVIDER.rename(&grants, ".", "renamed").map(|_| ()),
        DirError::Io,
        "rename('.', x) with the root as source",
    );

    // open-write(".") is not-directory; open-read(".") is not-directory.
    assert_code(
        PROVIDER.open_write(&grants, ".").map(|_| ()),
        DirError::NotDirectory,
        "open-write('.')",
    );
    assert_code(
        PROVIDER.open_read(&grants, ".").map(|_| ()),
        DirError::NotDirectory,
        "open-read('.')",
    );

    // The empty string is NOT the root spelling: it is invalid-input.
    assert_code(
        PROVIDER.stat(&grants, "").map(|_| ()),
        DirError::InvalidInput,
        "empty path",
    );
    assert_code(
        PROVIDER.list_entries(&grants, "", 10).map(|_| ()),
        DirError::InvalidInput,
        "empty path (list-entries)",
    );
}

#[test]
fn refusal_identity_kind_and_missing_cases() {
    let fixture = Fixture::new("kind-missing");
    let grants = fixture.grants();
    fixture.write("file.txt", b"x");
    std::fs::create_dir_all(fixture.root.join("adir")).unwrap();

    // stat on a missing path → not-found.
    assert_code(
        PROVIDER.stat(&grants, "nope.txt").map(|_| ()),
        DirError::NotFound,
        "stat missing → not-found",
    );
    // list-entries on a file → not-directory.
    assert_code(
        PROVIDER.list_entries(&grants, "file.txt", 10).map(|_| ()),
        DirError::NotDirectory,
        "list-entries on a file",
    );
    // mkdir-all where a file exists → exists (never a silent overwrite).
    assert_code(
        PROVIDER.mkdir_all(&grants, "file.txt").map(|_| ()),
        DirError::Exists,
        "mkdir-all on an existing file",
    );
    assert_code(
        PROVIDER.mkdir_all(&grants, "file.txt/sub").map(|_| ()),
        DirError::Exists,
        "mkdir-all through an existing file",
    );
    // remove-file on a directory → not-directory (v0 removes no directory).
    assert_code(
        PROVIDER.remove_file(&grants, "adir").map(|_| ()),
        DirError::NotDirectory,
        "remove-file on a directory",
    );
    // rename onto an existing target → exists.
    fixture.write("src.txt", b"s");
    assert_code(
        PROVIDER.rename(&grants, "src.txt", "file.txt").map(|_| ()),
        DirError::Exists,
        "rename onto an existing target",
    );
}

#[test]
fn cancellation_is_a_typed_code() {
    let fixture = Fixture::new("cancel");
    let grants = fixture.grants();
    fixture.write("c.txt", b"data");
    let mut reader = PROVIDER.open_read(&grants, "c.txt").expect("open-read");
    let cancelled = CancelToken::new();
    cancelled.cancel();
    assert_code(
        PROVIDER
            .read_chunk(&mut reader, 1024, &cancelled)
            .map(|_| ()),
        DirError::Cancelled,
        "read after cancellation",
    );
    let mut writer = PROVIDER.open_write(&grants, "w.txt").expect("open-write");
    assert_code(
        PROVIDER
            .write_chunk(&mut writer, b"x", &cancelled)
            .map(|_| ()),
        DirError::Cancelled,
        "write after cancellation",
    );
}

#[test]
fn entry_count_limit_plus_one_is_resource_limit() {
    let fixture = Fixture::new("limit-entries");
    let grants = fixture.grants();
    for index in 0..5 {
        fixture.write(&format!("f{index}.txt"), b"x");
    }

    // max_entries = 4 on a 5-entry tree → resource-limit (never a truncation).
    assert_code(
        PROVIDER.list_entries(&grants, ".", 4).map(|_| ()),
        DirError::ResourceLimit,
        "list-entries at max_entries+1",
    );
    // max_entries = 5 exactly → succeeds with 5.
    assert_eq!(PROVIDER.list_entries(&grants, ".", 5).unwrap().len(), 5);
    // max_entries = 0 on a non-empty tree → resource-limit.
    assert_code(
        PROVIDER.list_entries(&grants, ".", 0).map(|_| ()),
        DirError::ResourceLimit,
        "list-entries with max_entries=0 on a non-empty tree",
    );

    // walk at max_entries+1 → resource-limit.
    assert_code(
        PROVIDER
            .walk(
                &grants,
                ".",
                WalkOptions {
                    max_entries: 4,
                    max_depth: 8,
                    follow_symlinks: false,
                },
            )
            .map(|_| ()),
        DirError::ResourceLimit,
        "walk at max_entries+1",
    );
}

#[test]
fn path_bytes_limit_plus_one_is_resource_limit() {
    let fixture = Fixture::new("limit-path");
    let grants = fixture.grants();
    let long = "a".repeat(MAX_FS_PATH_BYTES + 1);
    assert_code(
        PROVIDER.stat(&grants, &long).map(|_| ()),
        DirError::ResourceLimit,
        "path over MAX_FS_PATH_BYTES",
    );
}

#[test]
fn walk_max_depth_is_a_normal_stop() {
    let fixture = Fixture::new("walk-depth");
    let grants = fixture.grants();
    fixture.write("l0/l1/l2/leaf.txt", b"x");

    // max_depth = 0: list the root's children, never descend.
    let walk = PROVIDER
        .walk(
            &grants,
            ".",
            WalkOptions {
                max_entries: 100,
                max_depth: 0,
                follow_symlinks: false,
            },
        )
        .expect("walk at max_depth=0 succeeds (a normal stop, not a refusal)");
    assert_eq!(walk.len(), 1);
    assert_eq!(walk[0].relative_path, "l0");
    assert_eq!(walk[0].kind, EntryKind::Directory);

    // max_depth = 1: descend one level (l0/l1 listed), never l1/l2.
    let walk = PROVIDER
        .walk(
            &grants,
            ".",
            WalkOptions {
                max_entries: 100,
                max_depth: 1,
                follow_symlinks: false,
            },
        )
        .expect("walk at max_depth=1 succeeds");
    let paths: Vec<&str> = walk.iter().map(|e| e.relative_path.as_str()).collect();
    assert_eq!(paths, vec!["l0", "l0/l1"]);

    // max_depth = 3 reaches the leaf.
    let walk = PROVIDER
        .walk(
            &grants,
            ".",
            WalkOptions {
                max_entries: 100,
                max_depth: 3,
                follow_symlinks: false,
            },
        )
        .expect("walk at max_depth=3 succeeds");
    assert!(walk.iter().any(|e| e.relative_path == "l0/l1/l2/leaf.txt"));
}

#[test]
fn walk_follow_symlinks_semantics() {
    let fixture = Fixture::new("walk-follow");
    let grants = fixture.grants();
    // `other` is a sibling of `real`, inside the granted root but OUTSIDE the
    // walk sub-root `real` — a symlink from `real` to `other` must traverse
    // under RFC containment (the granted root), and would be falsely refused
    // under a walk-sub-root containment check.
    fixture.write("other/outside.txt", b"y");
    std::fs::create_dir_all(fixture.root.join("real")).unwrap();
    let alias = fixture.root.join("real").join("alias");
    assert!(
        make_junction(&fixture.root.join("other"), &alias),
        "junction into a same-root sibling outside the walk sub-root"
    );

    // follow=false: reported as `symlink`, never followed, never descended.
    let walk = PROVIDER
        .walk(
            &grants,
            "real",
            WalkOptions {
                max_entries: 100,
                max_depth: 8,
                follow_symlinks: false,
            },
        )
        .expect("walk at follow=false succeeds");
    let alias_entry = walk
        .iter()
        .find(|entry| entry.relative_path == "alias")
        .expect("alias is listed");
    assert_eq!(alias_entry.kind, EntryKind::Link);
    assert!(
        !walk
            .iter()
            .any(|entry| entry.relative_path == "alias/outside.txt"),
        "follow=false must never descend into a symlink"
    );

    // follow=true: a symlink into a same-root sibling OUTSIDE the walk sub-root
    // IS traversable (it does not escape the granted root), and the walk
    // succeeds.
    let walk = PROVIDER
        .walk(
            &grants,
            "real",
            WalkOptions {
                max_entries: 100,
                max_depth: 8,
                follow_symlinks: true,
            },
        )
        .expect("walk at follow=true into a same-root sibling succeeds");
    let inside = walk
        .iter()
        .find(|entry| entry.relative_path == "alias/outside.txt")
        .expect("follow=true descends into the same-root sibling symlink");
    assert_eq!(inside.kind, EntryKind::File);
    assert_eq!(inside.size, 1);
}

#[test]
fn walk_follow_symlink_outside_granted_root_is_escape() {
    let fixture = Fixture::new("walk-follow-out");
    let grants = fixture.grants();
    fixture.write_outside("secret.txt", b"secret");
    std::fs::create_dir_all(fixture.root.join("real")).unwrap();
    // A junction inside the granted root pointing OUTSIDE it.
    let out = fixture.root.join("real").join("out");
    assert!(make_junction(&fixture.outside, &out), "junction to outside");

    // follow=false: reported as `symlink`, no refusal.
    let walk = PROVIDER
        .walk(
            &grants,
            "real",
            WalkOptions {
                max_entries: 100,
                max_depth: 8,
                follow_symlinks: false,
            },
        )
        .expect("walk at follow=false succeeds");
    assert_eq!(
        walk.iter()
            .find(|entry| entry.relative_path == "out")
            .unwrap()
            .kind,
        EntryKind::Link
    );

    // follow=true: the walk fails closed with `escape` — never a silent skip.
    assert_code(
        PROVIDER
            .walk(
                &grants,
                "real",
                WalkOptions {
                    max_entries: 100,
                    max_depth: 8,
                    follow_symlinks: true,
                },
            )
            .map(|_| ()),
        DirError::Escape,
        "follow=true on a symlink leaving the granted root",
    );
}

#[test]
fn streaming_larger_than_8_mib_is_bounded() {
    let fixture = Fixture::new("stream");
    let grants = fixture.grants();
    let size = 9_u64 * 1024 * 1024; // 9 MiB > the 8 MiB single-buffer ceiling
    let large = vec![0xAB_u8; size as usize];
    fixture.write("large.bin", &large);

    // The buffered fs-read.read ceiling is UNCHANGED: a 9 MiB file is refused.
    // (The buffered path is out of this provider's scope; the constant is what
    // pins the ceiling.)
    assert_eq!(
        sico_runner::MAX_FS_FILE_BYTES,
        8 * 1024 * 1024,
        "the 8 MiB single-buffer ceiling is unchanged"
    );

    // Streaming open-read moves the whole file in bounded chunks: never more
    // than the M9 read clamp (64 KiB) per call, no resource-limit, and the
    // host buffer never exceeds one chunk.
    let mut reader = PROVIDER
        .open_read(&grants, "large.bin")
        .expect("open-read succeeds");
    let cancel = CancelToken::new();
    let mut total = 0_u64;
    let mut peak_chunk = 0_usize;
    let mut calls = 0_u64;
    loop {
        let chunk = PROVIDER
            .read_chunk(&mut reader, u64::MAX, &cancel)
            .expect("streaming read never raises resource-limit");
        if chunk.is_empty() {
            break; // EOF is an empty read, never an error
        }
        calls += 1;
        peak_chunk = peak_chunk.max(chunk.len());
        assert!(
            chunk.len() <= 64 * 1024,
            "a single streaming read must be bounded by the M9 clamp (64 KiB)"
        );
        total += chunk.len() as u64;
    }
    assert_eq!(total, size, "the whole 9 MiB file streams out");
    assert!(
        peak_chunk <= 64 * 1024,
        "peak host buffer must stay at one bounded chunk (got {peak_chunk} bytes)"
    );
    assert!(
        calls > 100,
        "a 9 MiB file needs many bounded reads ({calls})"
    );

    // One bounded write chunk (≤ 1 MiB) is all-or-error for the call.
    let mut writer = PROVIDER
        .open_write(&grants, "out.bin")
        .expect("open-write succeeds");
    let chunk = vec![0x11_u8; 1024 * 1024];
    PROVIDER
        .write_chunk(&mut writer, &chunk, &cancel)
        .expect("write chunk succeeds");
    drop(writer);
    assert_eq!(
        std::fs::read(fixture.root.join("out.bin")).unwrap().len(),
        chunk.len()
    );
}

#[test]
fn streaming_write_over_one_mib_is_a_typed_resource_limit() {
    let fixture = Fixture::new("write-limit");
    let grants = fixture.grants();
    let mut writer = PROVIDER
        .open_write(&grants, "out.bin")
        .expect("open-write succeeds");
    let cancel = CancelToken::new();

    // The M9 write bound is 1 MiB: one byte over is the typed `resource-limit`
    // refusal (never a silent truncation or partial write). `write_file_chunk`
    // checks `bytes.len() > MAX_STREAM_WRITE` before any OS write, so the
    // call is all-or-error and the target stays at its truncated 0 bytes.
    let outcome = PROVIDER.write_chunk(&mut writer, &vec![0x11_u8; 1024 * 1024 + 1], &cancel);
    assert_eq!(
        outcome,
        Err(DirError::ResourceLimit),
        "a 1 MiB + 1 write is the typed resource-limit refusal, not a truncation"
    );
    drop(writer);
    assert_eq!(
        std::fs::read(fixture.root.join("out.bin")).unwrap().len(),
        0,
        "the over-limit write must not land any bytes (all-or-error for the call)"
    );
}

#[test]
fn streaming_read_max_zero_is_a_typed_resource_limit() {
    let fixture = Fixture::new("read-zero");
    let grants = fixture.grants();
    fixture.write("f.bin", b"abc");
    let mut reader = PROVIDER
        .open_read(&grants, "f.bin")
        .expect("open-read succeeds");
    let cancel = CancelToken::new();

    // `read_file_chunk` clamps `max.min(MAX_STREAM_READ)` to 0 and refuses with
    // the typed `resource-limit` (mirroring the M9 read bound); a zero-byte
    // read is never a silent empty read and never a `not-found`/`io`.
    let outcome = PROVIDER.read_chunk(&mut reader, 0, &cancel);
    assert_eq!(
        outcome,
        Err(DirError::ResourceLimit),
        "a zero-byte read request is the typed resource-limit refusal"
    );
}

#[test]
fn determinism_two_runs_are_identical() {
    let fixture = Fixture::new("determinism");
    let grants = fixture.grants();
    fixture.write("a.txt", b"1");
    fixture.write("b/c.txt", b"2");
    fixture.write("b/d.txt", b"3");

    let first = PROVIDER
        .walk(
            &grants,
            ".",
            WalkOptions {
                max_entries: 100,
                max_depth: 8,
                follow_symlinks: false,
            },
        )
        .unwrap();
    let second = PROVIDER
        .walk(
            &grants,
            ".",
            WalkOptions {
                max_entries: 100,
                max_depth: 8,
                follow_symlinks: false,
            },
        )
        .unwrap();
    assert_eq!(first, second);
}

#[test]
fn entry_kind_codes_match_the_wit() {
    assert_eq!(EntryKind::File.code(), "file");
    assert_eq!(EntryKind::Directory.code(), "directory");
    assert_eq!(EntryKind::Link.code(), "symlink");
    assert_eq!(DirError::Denied.code(), "denied");
    assert_eq!(DirError::Escape.code(), "escape");
    assert_eq!(DirError::NotFound.code(), "not-found");
    assert_eq!(DirError::NotDirectory.code(), "not-directory");
    assert_eq!(DirError::Exists.code(), "exists");
    assert_eq!(DirError::InvalidInput.code(), "invalid-input");
    assert_eq!(DirError::ResourceLimit.code(), "resource-limit");
    assert_eq!(DirError::Cancelled.code(), "cancelled");
    assert_eq!(DirError::Io.code(), "io");
}

/// The ARCHIVED `resolve_write` (grants.rs before the M27 fix): normalises
/// only the PARENT directory and returns the candidate — it never canonicalizes
/// or refuses the final segment, so `std::fs::write` would follow a reparse
/// point there.
fn archived_resolve_write(root: &Path, path: &str) -> Result<PathBuf, String> {
    let clean = Path::new(path);
    let candidate = root.join(clean);
    let parent = candidate.parent().ok_or("no parent")?;
    let canonical = parent
        .canonicalize()
        .map_err(|error| format!("io: {error}"))?;
    if !canonical.starts_with(root) {
        return Err("escape".to_owned());
    }
    Ok(candidate)
}
