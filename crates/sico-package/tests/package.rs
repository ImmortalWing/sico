use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use sico_codegen_wasm::{DebugBuildInput, compile_component, compile_component_with_debug};
use sico_ir::lower_core;
use sico_observability::verify_debug_artifacts;
use sico_package::{
    BuildInput, PackageError, ResourceInput, RuntimeLimits, TrustPolicy, TrustStatus, authorize,
    build_script_v1, build_unsigned, capabilities_for_imports, sign_development, verify,
    verify_trusted,
};
use sico_source::{SourceFile, SourceId};
use wasm_encoder::{
    Component, ComponentExportKind, ComponentExportSection, ComponentImportSection,
    ComponentTypeRef, ComponentValType, PrimitiveValType,
};

fn component() -> Vec<u8> {
    let source = SourceFile::from_text(
        SourceId::new(1),
        "answer.sico",
        "function main() returns Int:\n  return 42\nend function\n",
    )
    .unwrap();
    compile_component(&lower_core(&source).unwrap()).unwrap()
}

fn input() -> BuildInput {
    BuildInput {
        app_id: "dev.sico.answer".to_owned(),
        app_version: "0.1.0".to_owned(),
        component: component(),
        resources: vec![ResourceInput {
            path: "messages/hello.txt".to_owned(),
            bytes: b"hello\n".to_vec(),
        }],
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    }
}

#[test]
fn build_is_byte_identical_and_verified() {
    let first = build_unsigned(input()).unwrap();
    let second = build_unsigned(input()).unwrap();
    assert_eq!(first, second);
    let package = verify(&first).unwrap();
    assert_eq!(package.manifest.app.id, "dev.sico.answer");
    assert_eq!(package.component_imports, Vec::<String>::new());
    assert_eq!(
        package.resources["resources/messages/hello.txt"],
        b"hello\n"
    );
    assert!(package.signature.is_none());
    assert_eq!(package.unsigned_bytes(), first);
}

#[test]
fn debug_linked_component_packages_without_absorbing_sidecars() {
    let text = b"function main() returns Int:\n  return 42\nend function\n";
    let source = SourceFile::from_text(
        SourceId::new(1),
        "answer.sico",
        std::str::from_utf8(text).unwrap(),
    )
    .unwrap();
    let compiler_sha256 = "b".repeat(64);
    let artifact = compile_component_with_debug(
        &lower_core(&source).unwrap(),
        &DebugBuildInput {
            document_id: "doc.answer",
            source_bytes: text,
            display_uri: Some("workspace://answer.sico"),
            compiler_package: "sico-compiler",
            compiler_version: "0.1.0",
            compiler_executable_sha256: &compiler_sha256,
            adapter_identities: Vec::new(),
            wit_identities: Vec::new(),
        },
    )
    .unwrap();
    verify_debug_artifacts(&artifact.component, &artifact.debug_map, &artifact.identity).unwrap();
    let package = build_unsigned(BuildInput {
        app_id: "dev.sico.debug-answer".into(),
        app_version: "0.1.0".into(),
        component: artifact.component.clone(),
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .unwrap();
    let verified = verify(&package).unwrap();
    assert_eq!(verified.component, artifact.component);
    assert!(
        !package
            .windows(artifact.debug_map.len())
            .any(|window| window == artifact.debug_map)
    );
    assert!(
        !package
            .windows(artifact.identity.len())
            .any(|window| window == artifact.identity)
    );
}

#[test]
fn tamper_truncation_trailing_and_version_are_rejected() {
    let package = build_unsigned(input()).unwrap();
    let mut tampered = package.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(matches!(
        verify(&tampered),
        Err(PackageError::DigestMismatch(_))
    ));
    assert!(matches!(
        verify(&package[..package.len() - 1]),
        Err(PackageError::Truncated)
    ));
    let mut trailing = package.clone();
    trailing.push(0);
    assert_eq!(verify(&trailing).unwrap_err(), PackageError::TrailingBytes);
    let mut version = package;
    version[8..10].copy_from_slice(&2_u16.to_le_bytes());
    assert_eq!(
        verify(&version).unwrap_err(),
        PackageError::UnsupportedVersion(2)
    );
}

#[test]
fn resource_paths_and_sizes_are_bounded() {
    for path in ["../secret", "/absolute", "a\\b", "CON", "a:stream"] {
        let mut build = input();
        build.resources[0].path = path.to_owned();
        assert!(matches!(
            build_unsigned(build),
            Err(PackageError::InvalidPath(_))
        ));
    }
    let mut duplicate = input();
    duplicate.resources.push(ResourceInput {
        path: "MESSAGES/HELLO.TXT".to_owned(),
        bytes: vec![1],
    });
    assert!(matches!(
        build_unsigned(duplicate),
        Err(PackageError::DuplicatePath(_))
    ));
}

#[test]
fn unknown_manifest_field_is_rejected_before_component() {
    let package = build_unsigned(input()).unwrap();
    let manifest_length =
        usize::try_from(u64::from_le_bytes(package[16..24].try_into().unwrap())).unwrap();
    let manifest_start = 24 + "manifest.json".len();
    let manifest_end = manifest_start + manifest_length;
    let manifest = std::str::from_utf8(&package[manifest_start..manifest_end]).unwrap();
    let mutated = manifest.replacen('{', "{\"unknown\":true,", 1);
    let mut forged = package[..16].to_vec();
    forged.extend_from_slice(&(mutated.len() as u64).to_le_bytes());
    forged.extend_from_slice(b"manifest.json");
    forged.extend_from_slice(mutated.as_bytes());
    forged.extend_from_slice(&package[manifest_end..]);
    assert!(matches!(verify(&forged), Err(PackageError::Manifest(_))));
}

#[test]
fn development_signatures_are_deterministic_and_policy_checked() {
    let unsigned = build_unsigned(input()).unwrap();
    let seed = [7_u8; 32];
    let signed = sign_development(&unsigned, &seed).unwrap();
    assert_eq!(signed, sign_development(&unsigned, &seed).unwrap());

    let public_key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    let trusted = verify_trusted(
        &signed,
        &TrustPolicy::RequireDevelopment(BTreeSet::from([public_key])),
    )
    .unwrap();
    assert!(matches!(trusted.trust, TrustStatus::Development { .. }));

    let other_key = SigningKey::from_bytes(&[8_u8; 32])
        .verifying_key()
        .to_bytes();
    assert_eq!(
        verify_trusted(
            &signed,
            &TrustPolicy::RequireDevelopment(BTreeSet::from([other_key]))
        )
        .unwrap_err(),
        PackageError::UntrustedKey
    );
    assert_eq!(
        verify_trusted(
            &unsigned,
            &TrustPolicy::RequireDevelopment(BTreeSet::from([public_key]))
        )
        .unwrap_err(),
        PackageError::MissingSignature
    );
    assert_eq!(
        verify_trusted(&unsigned, &TrustPolicy::AllowUnsignedDevelopment)
            .unwrap()
            .trust,
        TrustStatus::UnsignedDevelopment
    );
}

#[test]
fn signature_replay_across_version_is_rejected() {
    let seed = [11_u8; 32];
    let first = sign_development(&build_unsigned(input()).unwrap(), &seed).unwrap();
    let mut second_input = input();
    second_input.app_version = "0.1.1".to_owned();
    let second = sign_development(&build_unsigned(second_input).unwrap(), &seed).unwrap();
    let marker = b"{\"schema\":\"sico.sapp.signature.v0\"";
    let first_start = find(&first, marker);
    let second_start = find(&second, marker);
    assert_eq!(first.len() - first_start, second.len() - second_start);
    let mut replayed = first;
    replayed[first_start..].copy_from_slice(&second[second_start..]);

    let public_key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    assert!(matches!(
        verify_trusted(
            &replayed,
            &TrustPolicy::RequireDevelopment(BTreeSet::from([public_key]))
        ),
        Err(PackageError::InvalidSignature(_))
    ));
}

fn find(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
        .unwrap()
}

#[test]
fn capability_closure_and_host_intersection_are_enforced() {
    let import = "wasi:clocks/monotonic-clock@0.2.0";
    let mut build = input();
    build.component = importing_component(import);
    build.source_effects = vec!["clock.read".to_owned()];
    build.capabilities = vec!["clock.read".to_owned()];
    let seed = [19_u8; 32];
    let public_key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    let signed = sign_development(&build_unsigned(build).unwrap(), &seed).unwrap();
    let trusted = verify_trusted(
        &signed,
        &TrustPolicy::RequireDevelopment(BTreeSet::from([public_key])),
    )
    .unwrap();
    assert_eq!(trusted.package.component_imports, vec![import]);
    assert_eq!(
        authorize(trusted.clone(), &BTreeSet::new()).unwrap_err(),
        PackageError::HostDenied(vec!["clock.read".to_owned()])
    );
    let grants = BTreeSet::from(["clock.read".to_owned(), "random.read".to_owned()]);
    let authorized = authorize(trusted, &grants).unwrap();
    assert_eq!(
        authorized.granted_capabilities,
        BTreeSet::from(["clock.read".to_owned()])
    );
}

#[test]
fn capability_mismatch_and_unknown_import_are_default_denied() {
    assert!(matches!(
        capabilities_for_imports(&["evil:ambient/root@1.0.0".to_owned()]),
        Err(PackageError::UnknownCapability(_))
    ));

    let seed = [23_u8; 32];
    let public_key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    let mut mismatch = input();
    mismatch.source_effects = vec!["clock.read".to_owned()];
    mismatch.capabilities = vec!["clock.read".to_owned()];
    let signed = sign_development(&build_unsigned(mismatch).unwrap(), &seed).unwrap();
    let trusted = verify_trusted(
        &signed,
        &TrustPolicy::RequireDevelopment(BTreeSet::from([public_key])),
    )
    .unwrap();
    assert_eq!(
        authorize(trusted, &BTreeSet::from(["clock.read".to_owned()])).unwrap_err(),
        PackageError::ImportManifestMismatch
    );
}

fn importing_component(name: &str) -> Vec<u8> {
    importing_components(&[name])
}

fn importing_components(names: &[&str]) -> Vec<u8> {
    let mut imports = ComponentImportSection::new();
    for name in names {
        imports.import(
            *name,
            ComponentTypeRef::Value(ComponentValType::Primitive(PrimitiveValType::Bool)),
        );
    }
    let mut component = Component::new();
    component.section(&imports);
    let mut exports = ComponentExportSection::new();
    for (index, _) in names.iter().enumerate() {
        exports.export(
            format!("capability-probe-{index}"),
            ComponentExportKind::Value,
            u32::try_from(index).expect("component import index fits u32"),
            None,
        );
    }
    component.section(&exports);
    component.finish()
}

#[test]
fn script_v1_package_roundtrips_exact_identities() {
    let input = script_input();
    let package = build_script_v1(input.clone()).unwrap();
    assert_eq!(package, build_script_v1(input).unwrap());
    let verified = verify(&package).unwrap();
    let manifest = &verified.manifest;
    assert_eq!(manifest.schema, "sico.sapp.manifest.v1");
    assert_eq!(manifest.app.entry, "run");
    let script = manifest.script.as_ref().unwrap();
    assert_eq!(script.profile, "script-v0");
    assert_eq!(script.world, "sico:script/program@0.1.0");
    assert_eq!(script.semantics, "sico.ir.v0");
    assert_eq!(script.wit.package, "sico:script@0.1.0");
    assert_eq!(script.wit.sha256.len(), 64);
    assert_eq!(script.adapter.id, "sico:script/adapter@0.1.0");
    assert_eq!(
        manifest.capabilities,
        vec!["script.args".to_owned(), "script.stdio".to_owned()]
    );
    assert_eq!(manifest.source_effects, manifest.capabilities);
    // The composed command's import closure derives exactly the declared
    // capabilities, so authorizing with them closes the package.
    let trusted = sico_package::TrustedPackage {
        package: verified,
        trust: sico_package::TrustStatus::UnsignedDevelopment,
    };
    let authorized = authorize(
        trusted,
        &BTreeSet::from(["script.args".to_owned(), "script.stdio".to_owned()]),
    )
    .unwrap();
    assert_eq!(
        authorized.granted_capabilities,
        BTreeSet::from(["script.args".to_owned(), "script.stdio".to_owned()])
    );
}

#[test]
fn script_v1_rejects_invalid_identities() {
    let mut bad_digest = script_input();
    bad_digest.wit_sha256 = "ABCD".to_owned();
    assert!(matches!(
        build_script_v1(bad_digest),
        Err(PackageError::Manifest(_))
    ));
    let mut uppercase = script_input();
    uppercase.adapter_sha256 = uppercase.adapter_sha256.to_uppercase();
    assert!(matches!(
        build_script_v1(uppercase),
        Err(PackageError::Manifest(_))
    ));
    let mut bad_app = script_input();
    bad_app.app_id = "not an app id".to_owned();
    assert!(build_script_v1(bad_app).is_err());
}

#[test]
fn script_v1_manifest_rejects_tampered_script_identity() {
    let package = build_script_v1(script_input()).unwrap();
    // Flip the script profile value inside the manifest JSON in place: the
    // structure stays canonical, so the strict identity check must reject.
    let needle = b"script-v0";
    let offset = package
        .windows(needle.len())
        .position(|window| window == needle)
        .expect("manifest carries the script profile");
    let mut tampered = package;
    tampered[offset..offset + needle.len()].copy_from_slice(b"script-v9");
    assert_eq!(
        verify(&tampered).unwrap_err(),
        PackageError::InvalidIdentity("script.profile")
    );
}

#[test]
fn script_import_mapping_is_exact_and_fails_closed() {
    let composed = [
        "sico:script/types@0.1.0".to_owned(),
        "wasi:cli/environment@0.2.12".to_owned(),
        "wasi:cli/exit@0.2.12".to_owned(),
        "wasi:cli/stderr@0.2.12".to_owned(),
        "wasi:cli/stdin@0.2.12".to_owned(),
        "wasi:cli/stdout@0.2.12".to_owned(),
        "wasi:io/error@0.2.12".to_owned(),
        "wasi:io/streams@0.2.12".to_owned(),
    ];
    let mapped = capabilities_for_imports(&composed).unwrap();
    assert_eq!(
        mapped,
        BTreeSet::from(["script.args".to_owned(), "script.stdio".to_owned()])
    );
    assert_eq!(
        capabilities_for_imports(&["sico:script/http@0.1.0".to_owned()]).unwrap(),
        BTreeSet::from(["network.connect".to_owned()])
    );
    for unknown in [
        "wasi:cli/environment@0.2.6".to_owned(),
        "wasi:cli/environment@0.3.0".to_owned(),
        "wasi:cli/sockets@0.2.12".to_owned(),
        "sico:script/types@0.2.0".to_owned(),
        "sico:script/ui@0.9.0".to_owned(),
        "sico:script/ui@2.0.0".to_owned(),
        "sico:script/ui".to_owned(),
    ] {
        assert_eq!(
            capabilities_for_imports(std::slice::from_ref(&unknown)).unwrap_err(),
            PackageError::UnknownCapability(unknown)
        );
    }
}

/// STEP-0731: the five `sico:script@1.2.0` arms frozen by
/// `wit/script-profile-v1/world.wit` map one exact import string to one
/// capability, with no prefix guessing.
#[test]
fn script_1_2_import_mapping_maps_each_frozen_arm_exactly_once() {
    for (import, capability) in [
        (
            "sico:script/streams@0.1.0",
            sico_package::SCRIPT_STDIO_CAPABILITY,
        ),
        ("sico:script/http@0.2.0", "network.connect"),
        (
            "sico:script/fs-dir@1.2.0",
            sico_package::SCRIPT_STORAGE_DIR_CAPABILITY,
        ),
        (
            "sico:script/process@1.2.0",
            sico_package::SCRIPT_PROCESS_SPAWN_CAPABILITY,
        ),
        (
            "sico:script/env@1.2.0",
            sico_package::SCRIPT_ENV_READ_CAPABILITY,
        ),
    ] {
        let got = capabilities_for_imports(&[import.to_owned()]).unwrap();
        assert_eq!(
            got,
            BTreeSet::from([capability.to_owned()]),
            "import {import} must derive exactly {capability}, got {got:?}"
        );
    }
    // The world's new closure merges to the five capability names, with the
    // types-only instance continuing to carry no authority.
    let composed: Vec<String> = [
        "sico:script/types@0.1.0",
        "sico:script/streams@0.1.0",
        "sico:script/http@0.2.0",
        "sico:script/fs-dir@1.2.0",
        "sico:script/process@1.2.0",
        "sico:script/env@1.2.0",
    ]
    .iter()
    .map(|import| (*import).to_owned())
    .collect();
    assert_eq!(
        capabilities_for_imports(&composed).unwrap(),
        BTreeSet::from([
            sico_package::SCRIPT_STDIO_CAPABILITY.to_owned(),
            "network.connect".to_owned(),
            sico_package::SCRIPT_STORAGE_DIR_CAPABILITY.to_owned(),
            sico_package::SCRIPT_PROCESS_SPAWN_CAPABILITY.to_owned(),
            sico_package::SCRIPT_ENV_READ_CAPABILITY.to_owned(),
        ])
    );
}

/// STEP-0731: near-miss versions of the new interfaces stay typed refusals —
/// the arms are exact strings, so a wrong version cannot inherit a grant.
#[test]
fn script_1_2_import_mapping_refuses_near_miss_versions() {
    for unknown in [
        "sico:script/streams@0.2.0".to_owned(),
        "sico:script/http@0.2.1".to_owned(),
        "sico:script/http@0.1.1".to_owned(),
        "sico:script/fs-dir@1.3.0".to_owned(),
        "sico:script/fs-dir@1.2.1".to_owned(),
        "sico:script/process@1.1.0".to_owned(),
        "sico:script/process@2.0.0".to_owned(),
        "sico:script/env@1.1.0".to_owned(),
    ] {
        assert_eq!(
            capabilities_for_imports(std::slice::from_ref(&unknown)).unwrap_err(),
            PackageError::UnknownCapability(unknown)
        );
    }
}

#[test]
fn script_v1_package_derives_the_ui_capability_from_the_component_imports() {
    let mut input = script_input();
    input.component = importing_components(&[
        "sico:script/types@0.1.0",
        "wasi:io/error@0.2.12",
        "wasi:cli/environment@0.2.12",
        "wasi:io/streams@0.2.12",
        "wasi:cli/stdin@0.2.12",
        "wasi:cli/stdout@0.2.12",
        "wasi:cli/stderr@0.2.12",
        "wasi:cli/exit@0.2.12",
        "sico:script/ui@1.0.0",
    ]);
    let package = build_script_v1(input).unwrap();
    let verified = verify(&package).unwrap();
    assert_eq!(
        verified.manifest.capabilities,
        vec![
            sico_package::SCRIPT_ARGS_CAPABILITY.to_owned(),
            sico_package::SCRIPT_STDIO_CAPABILITY.to_owned(),
            sico_package::SCRIPT_UI_CAPABILITY.to_owned(),
        ]
    );
    assert_eq!(
        verified.manifest.source_effects,
        verified.manifest.capabilities
    );
    let trusted = sico_package::TrustedPackage {
        package: verified,
        trust: sico_package::TrustStatus::UnsignedDevelopment,
    };
    let granted = BTreeSet::from([
        sico_package::SCRIPT_ARGS_CAPABILITY.to_owned(),
        sico_package::SCRIPT_STDIO_CAPABILITY.to_owned(),
        sico_package::SCRIPT_UI_CAPABILITY.to_owned(),
    ]);
    let authorized = authorize(trusted, &granted).unwrap();
    assert_eq!(authorized.granted_capabilities, granted);
}

/// STEP-0731: manifest v1 admits the three new capability names end to end.
///
/// `build_script_v1` derives the declared capabilities from the Component's own
/// import closure and stamps them into both `capabilities` and `source_effects`,
/// so a package importing the `sico:script@1.2.0` interfaces must survive
/// `verify` (which runs the v1 capability chain) and authorize with exactly
/// the granted closure. `sico:script/http@0.2.0` is deliberately absent: it
/// maps to `network.connect`, which the v1 chain still does not admit (the
/// chain allows args/stdio/ui plus the three new names, per STEP-0731 scope).
#[test]
fn script_v1_package_derives_the_script_1_2_capabilities_from_the_component_imports() {
    let mut input = script_input();
    input.component = importing_components(&[
        "sico:script/types@0.1.0",
        "wasi:io/error@0.2.12",
        "wasi:cli/environment@0.2.12",
        "wasi:io/streams@0.2.12",
        "wasi:cli/stdin@0.2.12",
        "wasi:cli/stdout@0.2.12",
        "wasi:cli/stderr@0.2.12",
        "wasi:cli/exit@0.2.12",
        "sico:script/streams@0.1.0",
        "sico:script/fs-dir@1.2.0",
        "sico:script/process@1.2.0",
        "sico:script/env@1.2.0",
    ]);
    let package = build_script_v1(input).unwrap();
    let verified = verify(&package).unwrap();
    assert_eq!(
        verified.manifest.capabilities,
        vec![
            sico_package::SCRIPT_ENV_READ_CAPABILITY.to_owned(),
            sico_package::SCRIPT_PROCESS_SPAWN_CAPABILITY.to_owned(),
            sico_package::SCRIPT_ARGS_CAPABILITY.to_owned(),
            sico_package::SCRIPT_STDIO_CAPABILITY.to_owned(),
            sico_package::SCRIPT_STORAGE_DIR_CAPABILITY.to_owned(),
        ]
    );
    assert_eq!(
        verified.manifest.source_effects,
        verified.manifest.capabilities
    );
    let trusted = sico_package::TrustedPackage {
        package: verified,
        trust: sico_package::TrustStatus::UnsignedDevelopment,
    };
    let granted = BTreeSet::from([
        sico_package::SCRIPT_ENV_READ_CAPABILITY.to_owned(),
        sico_package::SCRIPT_PROCESS_SPAWN_CAPABILITY.to_owned(),
        sico_package::SCRIPT_ARGS_CAPABILITY.to_owned(),
        sico_package::SCRIPT_STDIO_CAPABILITY.to_owned(),
        sico_package::SCRIPT_STORAGE_DIR_CAPABILITY.to_owned(),
    ]);
    let authorized = authorize(trusted, &granted).unwrap();
    assert_eq!(authorized.granted_capabilities, granted);
    // Extra host grants are never exposed: an unimported capability in the
    // grant set does not widen the closure (it is dropped from the returned
    // granted set, matching the existing ui grant test).
    let extra = {
        let mut grants = granted.clone();
        grants.insert("storage.read".to_owned());
        grants
    };
    let authorized_extra = authorize(
        sico_package::TrustedPackage {
            package: verify(&package).unwrap(),
            trust: sico_package::TrustStatus::UnsignedDevelopment,
        },
        &extra,
    )
    .unwrap();
    assert_eq!(authorized_extra.granted_capabilities, granted);
}

/// STEP-0731 boundary, now enforced at build time (STEP-0733):
/// `network.connect` is mapped by an arm and admitted as a host grant, but the
/// v1 manifest chain still admits only args/stdio/ui plus the three new names.
/// A v1 package importing `sico:script/http@0.2.0` is therefore refused
/// fail-closed by `build_script_v1` itself — never silently widened — a typed
/// refusal naming the exact capability.
#[test]
fn script_v1_chain_still_refuses_a_network_capability() {
    let mut input = script_input();
    input.component =
        importing_components(&["wasi:cli/environment@0.2.12", "sico:script/http@0.2.0"]);
    assert_eq!(
        build_script_v1(input).unwrap_err(),
        PackageError::UnknownCapability("network.connect".to_owned())
    );
}

/// STEP-0733 discriminating test: `build_script_v1` validates the manifest it
/// stamps, so build refuses exactly what `verify` refuses.
///
/// `wasi:clocks/*` ⇒ `clock.read` is the probe: the mapping arm exists, the
/// host-grant gate admits the name, but the v1 manifest chain (args/stdio/ui
/// plus `storage.dir` / `process.spawn` / `env.read`) does not. A v1 Component
/// importing it must be refused at build, with exactly the typed error
/// `verify` returns for the same manifest — the two gates agree on the error
/// identity, not merely on "both fail".
#[test]
fn script_v1_build_refuses_exactly_what_verify_refuses() {
    let import = "wasi:clocks/monotonic-clock@0.2.0";
    let component = importing_component(import);
    let mut input = script_input();
    input.component = component.clone();

    // Build refuses the package before it is ever encoded.
    let build_error = build_script_v1(input).unwrap_err();
    assert_eq!(
        build_error,
        PackageError::UnknownCapability("clock.read".to_owned())
    );

    // Verify refuses the very same manifest — the capabilities are derived the
    // way the builder derives them, so the manifest below is byte-for-byte the
    // one `build_script_v1` would have stamped.
    let derived: Vec<String> = capabilities_for_imports(&[import.to_owned()])
        .unwrap()
        .into_iter()
        .collect();
    assert_eq!(derived, vec!["clock.read".to_owned()]);
    let package = archive(&v1_manifest(&component, &derived), &component);
    let verify_error = verify(&package).unwrap_err();
    assert_eq!(verify_error, build_error);
    assert_eq!(
        verify_error,
        PackageError::UnknownCapability("clock.read".to_owned())
    );
}

/// The exact manifest `build_script_v1` stamps for `component` when its import
/// closure derives `capabilities`: the same field values, in the same order the
/// builder fills them.
fn v1_manifest(component: &[u8], capabilities: &[String]) -> sico_package::Manifest {
    sico_package::Manifest {
        schema: sico_package::MANIFEST_SCHEMA_V1.to_owned(),
        format_version: sico_package::FORMAT_VERSION,
        app: sico_package::AppIdentity {
            id: "dev.sico.script".to_owned(),
            version: "0.1.0".to_owned(),
            entry: "run".to_owned(),
        },
        component: sico_package::Artifact {
            path: "app.component.wasm".to_owned(),
            sha256: sico_package::sha256_hex(component),
            bytes: u64::try_from(component.len()).expect("usize fits u64"),
        },
        resources: Vec::new(),
        source_effects: capabilities.to_vec(),
        capabilities: capabilities.to_vec(),
        limits: sico_package::script_profile_limits(),
        script: Some(sico_package::ScriptIdentity {
            profile: sico_package::SCRIPT_PROFILE_V0.to_owned(),
            world: sico_package::SCRIPT_WORLD_V0.to_owned(),
            entry: "run".to_owned(),
            semantics: "sico.ir.v0".to_owned(),
            wit: sico_package::WitIdentity {
                package: sico_package::SCRIPT_WIT_PACKAGE_V0.to_owned(),
                sha256: "a".repeat(64),
            },
            adapter: sico_package::AdapterIdentity {
                id: sico_package::SCRIPT_ADAPTER_ID_V0.to_owned(),
                sha256: "b".repeat(64),
            },
        }),
    }
}

/// Frames a canonical manifest and its Component into a minimal `.sapp`
/// archive, with the layout `encode_archive` emits for a resource-less package.
///
/// `build_script_v1` now refuses such a manifest, so the package it would have
/// emitted has to be framed here for the `verify` half of the
/// discrimination. `verify` runs its canonical-JSON check before the manifest
/// gate, so surviving to `UnknownCapability` also proves the framed bytes are
/// a canonical manifest.
fn archive(manifest: &sico_package::Manifest, component: &[u8]) -> Vec<u8> {
    let manifest_bytes = serde_json::to_vec(manifest).expect("manifest serializes");
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"SAPP\r\n\x1a\n");
    bytes.extend_from_slice(&sico_package::FORMAT_VERSION.to_le_bytes());
    bytes.extend_from_slice(&2_u32.to_le_bytes());
    for (path, content) in [
        ("manifest.json", manifest_bytes),
        ("app.component.wasm", component.to_vec()),
    ] {
        let path = path.as_bytes();
        bytes.extend_from_slice(&(path.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&(content.len() as u64).to_le_bytes());
        bytes.extend_from_slice(path);
        bytes.extend_from_slice(&content);
    }
    bytes
}

#[test]
fn script_v1_package_derives_empty_capabilities_for_a_non_command_component() {
    // A scalar (non-command) Component derives an empty capability set; the
    // authorize-time closure gate still refuses a grant/manifest mismatch.
    let mut input = script_input();
    input.component = component();
    let verified = verify(&build_script_v1(input).unwrap()).unwrap();
    assert_eq!(verified.manifest.capabilities, Vec::<String>::new());
    assert_eq!(
        verified.manifest.source_effects,
        verified.manifest.capabilities
    );

    let mut ui_only = script_input();
    ui_only.component = importing_component("sico:script/ui@1.0.0");
    let verified = verify(&build_script_v1(ui_only).unwrap()).unwrap();
    assert_eq!(
        verified.manifest.capabilities,
        vec![sico_package::SCRIPT_UI_CAPABILITY.to_owned()]
    );
}

#[test]
fn granting_the_ui_capability_without_the_import_is_refused() {
    // `script.ui` is never auto-granted: a non-UI Script package declares no
    // UI capability, so an explicit host grant for it is not exposed — the
    // authorized set stays exactly the component's own import closure.
    let package = build_script_v1(script_input()).unwrap();
    let trusted = sico_package::TrustedPackage {
        package: verify(&package).unwrap(),
        trust: sico_package::TrustStatus::UnsignedDevelopment,
    };
    let grants = BTreeSet::from([
        "script.args".to_owned(),
        "script.stdio".to_owned(),
        sico_package::SCRIPT_UI_CAPABILITY.to_owned(),
    ]);
    let authorized = authorize(trusted, &grants).unwrap();
    assert_eq!(
        authorized.granted_capabilities,
        BTreeSet::from(["script.args".to_owned(), "script.stdio".to_owned()])
    );
    assert!(
        !authorized
            .granted_capabilities
            .contains(sico_package::SCRIPT_UI_CAPABILITY)
    );
    // Unknown capability names stay typed refusals.
    let trusted = sico_package::TrustedPackage {
        package: verify(&build_script_v1(script_input()).unwrap()).unwrap(),
        trust: sico_package::TrustStatus::UnsignedDevelopment,
    };
    assert_eq!(
        authorize(trusted, &BTreeSet::from(["script.ui-v2".to_owned()])).unwrap_err(),
        PackageError::UnknownCapability("script.ui-v2".to_owned())
    );
}

fn script_input() -> sico_package::BuildScriptInput {
    sico_package::BuildScriptInput {
        app_id: "dev.sico.script".to_owned(),
        app_version: "0.1.0".to_owned(),
        component: composed_command(),
        resources: Vec::new(),
        semantics: "sico.ir.v0".to_owned(),
        wit_sha256: "a".repeat(64),
        adapter_sha256: "b".repeat(64),
        // STEP-0497: a Script package must grant at least the guest linear
        // memory its Component declares, otherwise the launch cannot
        // instantiate the guest memory at all.
        limits: sico_package::script_profile_limits(),
    }
}

/// A minimal `run(input) -> Result[ScriptOutput, ScriptError]` program
/// Component, composed into a WASI command so the derived capability closure
/// carries the script.args / script.stdio imports.
fn composed_command() -> Vec<u8> {
    use sico_ir::{
        Block, BlockId, ConstructField, Function, FunctionId, Instruction, Module, Operation,
        Parameter, SourceRange, Terminator, Type, ValueId,
    };
    let range = SourceRange { start: 0, end: 0 };
    let script_result = || Type::Result {
        ok: Box::new(Type::Named("ScriptOutput".into())),
        error: Box::new(Type::Named("ScriptError".into())),
    };
    let mut module = Module::new("script-input.sico", 0);
    module.functions.push(Function {
        id: FunctionId(1),
        name: "run".into(),
        parameters: vec![Parameter {
            id: ValueId(0),
            name: "input".into(),
            ty: Type::Named("ScriptInput".into()),
            range,
        }],
        return_type: script_result(),
        effects: Vec::new(),
        locals: Vec::new(),
        entry: BlockId(0),
        blocks: vec![Block {
            id: BlockId(0),
            instructions: vec![
                Instruction {
                    result: ValueId(1),
                    ty: Type::Bytes,
                    operation: Operation::ConstBytes(Vec::new()),
                    range,
                },
                Instruction {
                    result: ValueId(2),
                    ty: Type::I64,
                    operation: Operation::ConstI64(0),
                    range,
                },
                Instruction {
                    result: ValueId(3),
                    ty: Type::Named("ScriptOutput".into()),
                    operation: Operation::Construct {
                        name: "ScriptOutput".into(),
                        fields: vec![
                            ConstructField {
                                name: "stdout".into(),
                                value: ValueId(1),
                            },
                            ConstructField {
                                name: "stderr".into(),
                                value: ValueId(1),
                            },
                            ConstructField {
                                name: "exit_code".into(),
                                value: ValueId(2),
                            },
                        ],
                    },
                    range,
                },
                Instruction {
                    result: ValueId(4),
                    ty: script_result(),
                    operation: Operation::Variant {
                        name: "ok".into(),
                        payload: vec![ValueId(3)],
                    },
                    range,
                },
            ],
            terminator: Terminator::Return(Some(ValueId(4))),
            range,
        }],
        range,
    });
    let program = sico_codegen_wasm::compile_script_program(&module).unwrap();
    let adapter = sico_package::compose::script_adapter_component();
    sico_package::compose::compose_script_command(&program, &adapter)
}

/// STEP-0497: a Script package whose memory limit is below the declared
/// guest memory is rejected at build time, not carried into a launch that
/// can only fail as an opaque instantiation trap.
#[test]
fn script_v1_package_rejects_a_memory_limit_below_the_declared_guest_memory() {
    let mut input = script_input();
    input.limits.memory_bytes = sico_package::SCRIPT_MEMORY_BYTES - 1;
    assert!(matches!(
        build_script_v1(input),
        Err(PackageError::Manifest(_))
    ));
    let mut too_small = script_input();
    too_small.limits.memory_bytes = 1024 * 1024;
    assert!(matches!(
        build_script_v1(too_small),
        Err(PackageError::Manifest(_))
    ));
}

/// STEP-0497 + RFC-0029 Amendment: the Script profile's package limits cover
/// the declared initial guest memory floor (`SCRIPT_MEMORY_BYTES`) while
/// preserving the 64 MiB default ceiling for on-demand growth and adapter I/O.
#[test]
fn script_profile_limits_cover_the_declared_guest_memory() {
    let limits = sico_package::script_profile_limits();
    assert!(limits.memory_bytes >= sico_package::SCRIPT_MEMORY_BYTES);
    assert_eq!(limits.memory_bytes, 64 * 1024 * 1024);
    assert_eq!(limits.body_bytes, 8 * 1024 * 1024);
}
