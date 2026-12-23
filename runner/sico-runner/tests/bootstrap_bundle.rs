use serde::Deserialize;
use sha2::{Digest, Sha256};
use sico_runner::bootstrap::{
    MAX_SOURCE_BUNDLE_BYTES, MAX_SOURCE_BUNDLE_FILES, MAX_SOURCE_FILE_BYTES, SourceBundleEntry,
    SourceBundleError, decode_source_bundle, encode_source_bundle,
};

fn entry(path: &str, source: &[u8]) -> SourceBundleEntry {
    SourceBundleEntry {
        path: path.to_owned(),
        source: source.to_vec(),
    }
}

fn canonical_source(bytes: Vec<u8>, path: &str) -> Vec<u8> {
    let text =
        String::from_utf8(bytes).unwrap_or_else(|error| panic!("non-UTF-8 source {path}: {error}"));
    let canonical = text.replace("\r\n", "\n");
    assert!(
        !canonical.contains('\r'),
        "non-CRLF carriage return: {path}"
    );
    canonical.into_bytes()
}

#[test]
fn canonical_bundle_round_trips_byte_exact() {
    let entries = vec![
        entry("selfhost/checker.sico", b"checker\n"),
        entry("selfhost/compiler.sico", b"compiler\n"),
    ];
    let encoded = encode_source_bundle(&entries).unwrap();
    assert_eq!(decode_source_bundle(&encoded).unwrap(), entries);
    assert_eq!(
        encode_source_bundle(&decode_source_bundle(&encoded).unwrap()).unwrap(),
        encoded
    );
}

#[test]
fn malformed_bundles_fail_closed() {
    assert_eq!(encode_source_bundle(&[]), Err(SourceBundleError::Empty));
    for path in [
        "/absolute.sico",
        "C:/drive.sico",
        "a\\b.sico",
        "a//b.sico",
        "a/./b.sico",
        "a/../b.sico",
        "a/",
        "a\0b.sico",
    ] {
        assert_eq!(
            encode_source_bundle(&[entry(path, b"x")]),
            Err(SourceBundleError::InvalidPath),
            "{path:?}"
        );
    }
    assert_eq!(
        encode_source_bundle(&[entry("b.sico", b"b"), entry("a.sico", b"a")]),
        Err(SourceBundleError::UnsortedPath)
    );
    assert_eq!(
        encode_source_bundle(&[entry("a.sico", b"a"), entry("a.sico", b"b")]),
        Err(SourceBundleError::DuplicatePath)
    );

    let encoded = encode_source_bundle(&[entry("a.sico", b"source")]).unwrap();
    assert_eq!(
        decode_source_bundle(&encoded[..encoded.len() - 1]),
        Err(SourceBundleError::Truncated)
    );
    let mut trailing = encoded.clone();
    trailing.push(0);
    assert_eq!(
        decode_source_bundle(&trailing),
        Err(SourceBundleError::TrailingData)
    );
    let mut bad_magic = encoded.clone();
    bad_magic[0] ^= 1;
    assert_eq!(
        decode_source_bundle(&bad_magic),
        Err(SourceBundleError::BadMagic)
    );
    let mut bad_digest = encoded;
    *bad_digest.last_mut().unwrap() ^= 1;
    assert_eq!(
        decode_source_bundle(&bad_digest),
        Err(SourceBundleError::DigestMismatch)
    );
}

#[test]
fn every_adr_limit_and_limit_plus_one_is_exact() {
    let max_files: Vec<_> = (0..MAX_SOURCE_BUNDLE_FILES)
        .map(|index| entry(&format!("f/{index:03}.sico"), b""))
        .collect();
    assert!(encode_source_bundle(&max_files).is_ok());
    let too_many: Vec<_> = (0..=MAX_SOURCE_BUNDLE_FILES)
        .map(|index| entry(&format!("f/{index:03}.sico"), b""))
        .collect();
    assert_eq!(
        encode_source_bundle(&too_many),
        Err(SourceBundleError::TooManyFiles)
    );

    assert!(encode_source_bundle(&[entry("max.sico", &vec![0; MAX_SOURCE_FILE_BYTES])]).is_ok());
    assert_eq!(
        encode_source_bundle(&[entry("large.sico", &vec![0; MAX_SOURCE_FILE_BYTES + 1])]),
        Err(SourceBundleError::FileTooLarge)
    );

    let exact_total: Vec<_> = (0..4)
        .map(|index| {
            entry(
                &format!("total/{index}.sico"),
                &vec![0; MAX_SOURCE_BUNDLE_BYTES / 4],
            )
        })
        .collect();
    assert!(encode_source_bundle(&exact_total).is_ok());
    let mut over_total = exact_total;
    over_total.push(entry("total/4.sico", b"x"));
    assert_eq!(
        encode_source_bundle(&over_total),
        Err(SourceBundleError::BundleTooLarge)
    );
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusManifest {
    schema: String,
    roots: Vec<String>,
    entry_count: usize,
    entries: Vec<CorpusEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusEntry {
    path: String,
    bytes: usize,
    source_sha256: String,
    rust_format: String,
    formatted_sha256: Option<String>,
    format_idempotent: bool,
    rust_check: String,
    rust_check_exit: i32,
    diagnostic_ids: Vec<String>,
    diagnostic_sha256: String,
}

#[test]
fn frozen_corpus_manifest_is_complete_and_forms_a_canonical_bundle() {
    let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest_bytes = std::fs::read(repository.join("selfhost/corpus-v0.json")).unwrap();
    let manifest: CorpusManifest = serde_json::from_slice(&manifest_bytes).unwrap();
    assert_eq!(manifest.schema, "sico.m22.corpus.v0");
    assert_eq!(
        manifest.roots,
        ["semantic-cases", "syntax-candidates", "tests/end-to-end"]
    );
    assert_eq!(manifest.entry_count, 235);
    assert_eq!(manifest.entries.len(), manifest.entry_count);

    let mut discovered = Vec::new();
    for root in &manifest.roots {
        collect_sico(&repository.join(root), &repository, &mut discovered);
    }
    discovered.sort();
    let declared: Vec<_> = manifest
        .entries
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    // The record fixtures (RFC-0047) were re-frozen into the 235-entry
    // corpus by the dev-line STEP-0279-0283 batch, so `declared` already
    // names them. Every later batch is registered here explicitly, by its
    // owning STEP, so an unrelated source addition cannot silently widen
    // this frozen bundle.
    let mut expected_discovered = declared.clone();
    // M23 language v1 batch 3 (STEP-0328/0329), covered by language_batch3.rs.
    expected_discovered.extend(
        ["infix-comparisons.sico", "let-bind.sico"].map(|file| format!("tests/end-to-end/{file}")),
    );
    // Language v1 batch 4 (STEP-0630): enum payload match e2e source, paired
    // with `tests/end-to-end/enum-payload-match.test.json`.
    expected_discovered.push("tests/end-to-end/enum-payload-match.sico".to_string());
    // Native UI e2e sources (STEP-0577/0581 and WP2), exercised by `ui_source.rs`.
    expected_discovered.extend(
        [
            "script-picker-open.sico",
            "script-ui-1-1.sico",
            "script-ui-window.sico",
        ]
        .map(|file| format!("tests/end-to-end/{file}")),
    );
    // M25 bucket-C semantic oracle corpus (STEP-0679): 16 groups / 28 cases,
    // carried under the `draft_bucket_c_groups` key of
    // `semantic-cases/manifest.json` and deliberately NOT merged into the
    // frozen 235-entry bundle (merging would require 56 B/C mirrors plus
    // relaxing `validate-m2-exit.ps1`). Listed explicitly so the bundle
    // boundary stays auditable.
    expected_discovered.extend(
        POST_FREEZE_BUCKET_C_SOURCES
            .iter()
            .map(|path| path.to_string()),
    );
    // M62 env clock pair e2e source (STEP-0742, S6), exercised by
    // `env_source.rs`.
    expected_discovered.push("tests/end-to-end/script-env.sico".to_string());
    // M27 H4 slice 1 e2e source (STEP-0746), exercised by
    // `comment_discipline_parity.rs`.
    expected_discovered.push("tests/end-to-end/m27-comment-discipline.sico".to_string());
    // M27 H4 STEP-0748 doc-contract validator ports, exercised by
    // `doc_contract_parity.rs`.
    expected_discovered.extend(
        [
            "m27-step-0124-contract.sico",
            "m27-v1-version-single-source.sico",
        ]
        .map(|file| format!("tests/end-to-end/{file}")),
    );
    // M27 gate 4a RFC-0063 stdlib-packages consumer (STEP-0753), exercised by
    // `harness_stdlib_packages_consumer.rs`.
    expected_discovered.push("tests/end-to-end/m27-stdlib-packages-consumer.sico".to_string());
    // M27 H1-H2 & M28 U3 e2e sources, exercised by `env_source.rs`,
    // `fs_dir_source.rs`, `process_source.rs`, and `ui_source.rs`.
    expected_discovered.extend(
        [
            "m27-dogfood-contract-check.sico",
            "m27-env-s2-list-keys.sico",
            "m27-env-s3-get.sico",
            "m27-env-s4-platform.sico",
            "m27-fs-dir-basic.sico",
            "m27-fs-dir-stream.sico",
            "m27-harness-clock-fs-smoke.sico",
            "m27-process-basic.sico",
            "m27-process-stream.sico",
            "m27-verify-orchestrator.sico",
            "script-ui-2-0.sico",
        ]
        .map(|file| format!("tests/end-to-end/{file}")),
    );
    // Data ecosystem Phase D1/D2 (RFC-0066 accepted 2026-12-22; committed
    // b5e59bc / 1d4813a), exercised by `ndarray_package.rs` and
    // `dataframe_package.rs` in `crates/sico-cli`.
    expected_discovered.extend(
        ["data-dataframe-consumer.sico", "data-ndarray-consumer.sico"]
            .map(|file| format!("tests/end-to-end/{file}")),
    );
    expected_discovered.sort();
    assert_eq!(
        expected_discovered, discovered,
        "every source must be in the frozen manifest or the post-freeze batch corpus"
    );

    let mut bundle = Vec::with_capacity(manifest.entries.len());
    for entry in &manifest.entries {
        let source = canonical_source(
            std::fs::read(repository.join(&entry.path)).unwrap(),
            &entry.path,
        );
        assert_eq!(entry.bytes, source.len(), "{}", entry.path);
        assert_eq!(entry.source_sha256, hex(&Sha256::digest(&source)));
        assert!(matches!(entry.rust_format.as_str(), "accepted" | "refused"));
        assert!(matches!(entry.rust_check.as_str(), "accepted" | "refused"));
        assert_eq!(
            entry.rust_format == "accepted",
            entry.formatted_sha256.is_some()
        );
        assert_eq!(entry.rust_format == "accepted", entry.format_idempotent);
        assert_eq!(entry.rust_check == "accepted", entry.rust_check_exit == 0);
        assert!(!entry.diagnostic_sha256.is_empty());
        if entry.rust_check == "refused" {
            assert!(!entry.diagnostic_ids.is_empty(), "{}", entry.path);
        }
        bundle.push(SourceBundleEntry {
            path: entry.path.clone(),
            source,
        });
    }
    let encoded = encode_source_bundle(&bundle).unwrap();
    assert_eq!(decode_source_bundle(&encoded).unwrap(), bundle);
    assert_eq!(
        encode_source_bundle(&decode_source_bundle(&encoded).unwrap()).unwrap(),
        encoded
    );
}

/// Sources added after the 235-entry M22 freeze that belong to the M25
/// bucket-C oracle corpus (STEP-0679). Kept data-only so the frozen bundle
/// boundary is a single auditable list.
const POST_FREEZE_BUCKET_C_SOURCES: &[&str] = &[
    "semantic-cases/cancel-not-domain-error/valid/stream-cancel-path.sico",
    "semantic-cases/capability-denial-sanitized/valid/fs-denial-message.sico",
    "semantic-cases/collections-deterministic/invalid/non-fixed-width-map-value.sico",
    "semantic-cases/collections-deterministic/valid/map-set-traversal.sico",
    "semantic-cases/contract-violation-is-defect/invalid/invariant-violation.sico",
    "semantic-cases/contract-violation-is-defect/valid/range-invariant.sico",
    "semantic-cases/evaluation-order-deterministic/invalid/swap-form-non-atom-operand.sico",
    "semantic-cases/evaluation-order-deterministic/valid/ordered-comparison.sico",
    "semantic-cases/generic-param-preserved/invalid/element-type-confusion.sico",
    "semantic-cases/generic-param-preserved/valid/list-of-i64.sico",
    "semantic-cases/init-no-hidden-execution/invalid/top-level-statement.sico",
    "semantic-cases/init-no-hidden-execution/valid/explicit-lets.sico",
    "semantic-cases/lexical-scope/invalid/escaped-loop-name.sico",
    "semantic-cases/lexical-scope/valid/nested-binding.sico",
    "semantic-cases/loop-analyzable-exit/invalid/non-iterable-loop-subject.sico",
    "semantic-cases/loop-analyzable-exit/valid/bounded-countdown.sico",
    "semantic-cases/memory-unobservable/valid/copy-value-no-alias.sico",
    "semantic-cases/no-implicit-shared-mutation/invalid/field-mutation.sico",
    "semantic-cases/no-implicit-shared-mutation/valid/replace-record.sico",
    "semantic-cases/no-implicit-subtyping/invalid/structural-confusion.sico",
    "semantic-cases/no-implicit-subtyping/valid/distinct-nominals.sico",
    "semantic-cases/non-unit-tail-total/valid/total-return-paths.sico",
    "semantic-cases/state-machine-pure/invalid/missing-transition.sico",
    "semantic-cases/state-machine-pure/valid/enum-transition.sico",
    "semantic-cases/text-boundaries-explicit/invalid/text-as-bytes.sico",
    "semantic-cases/text-boundaries-explicit/valid/utf8-roundtrip.sico",
    "semantic-cases/value-equality-vs-identity/invalid/record-equality.sico",
    "semantic-cases/value-equality-vs-identity/valid/field-wise-equality.sico",
];

fn collect_sico(root: &std::path::Path, repository: &std::path::Path, output: &mut Vec<String>) {
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_sico(&path, repository, output);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "sico")
        {
            output.push(
                path.strip_prefix(repository)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut value, byte| {
        use std::fmt::Write as _;
        write!(value, "{byte:02x}").unwrap();
        value
    })
}
