//! STEP-0147/0149 fixture generator: builds the two signed internal
//! packages consumed by `pilots/log-analyzer` and refreshes the pilot's
//! `sico-lock.json` digest entries. Run explicitly:
//!
//! ```text
//! cargo test -p sico-cli --offline --test generate_pilot_packages -- --ignored --nocapture
//! ```

use std::{fs, path::PathBuf};

use sha2::{Digest, Sha256};
use sico_codegen_wasm::package_builder::{csv_package, table_stats_package};
use sico_package::{BuildInput, RuntimeLimits, build_unsigned, sign_development};

/// The converter reference app moved to the sibling `Sico_Prism` repository
/// (STEP-0718). `SICO_PRISM_APP_DIR` overrides the location; otherwise
/// `../Sico_Prism/apps/converter` (or legacy `../Sico Prism/apps/converter`)
/// next to the repository root is used; a missing directory fails loudly.
fn converter_app_dir() -> PathBuf {
    let dir = match std::env::var_os("SICO_PRISM_APP_DIR") {
        Some(value) => PathBuf::from(value),
        None => {
            let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            let preferred = manifest.join("../../../Sico_Prism/apps/converter");
            let legacy = manifest.join("../../../Sico Prism/apps/converter");
            if preferred.is_dir() {
                preferred
            } else if legacy.is_dir() {
                legacy
            } else {
                preferred
            }
        }
    };
    let canonical = dir.canonicalize().unwrap_or_else(|_| {
        panic!(
            "converter fixture generator needs the Sico_Prism repo: app directory not found at '{}' \
             (set SICO_PRISM_APP_DIR to the Prism apps/converter path, or check out the \
             sibling 'Sico_Prism' repo next to the sico repository root)",
            dir.display()
        )
    });
    assert!(
        canonical.is_dir(),
        "converter app path '{}' is not a directory",
        canonical.display()
    );
    canonical
}

#[test]
#[ignore = "explicit fixture generator: refreshes pilots/log-analyzer artifacts"]
fn generate_pilot_packages() {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let packages_dir = repository.join("pilots/log-analyzer/pkgs");
    fs::create_dir_all(&packages_dir).unwrap();

    let mut lock_entries = Vec::new();
    for (name, app_id, component) in [
        ("csv", "pkg.csv", csv_package()),
        ("table_stats", "pkg.table-stats", table_stats_package()),
    ] {
        let unsigned = build_unsigned(BuildInput {
            app_id: app_id.to_owned(),
            app_version: "1.0.0".to_owned(),
            component,
            resources: Vec::new(),
            source_effects: Vec::new(),
            capabilities: Vec::new(),
            limits: RuntimeLimits::default(),
        })
        .expect("package builds");
        let signed = sign_development(&unsigned, &[7_u8; 32]).expect("signs");
        let digest = format!("{:x}", Sha256::digest(signed.as_slice()));
        fs::write(packages_dir.join(format!("{name}.sapp")), &signed).unwrap();
        lock_entries.push(format!(
            "{{\"name\":\"{name}\",\"version\":1,\"path\":\"pkgs/{name}.sapp\",\"sha256\":\"{digest}\"}}"
        ));
        println!("{name}: {} bytes sha256={digest}", signed.len());
    }

    let lock = format!(
        "{{\n  \"schema\": \"sico:source-lock:v0\",\n  \"packages\": [\n    {}\n  ]\n}}\n",
        lock_entries.join(",\n    ")
    );
    fs::write(repository.join("pilots/log-analyzer/sico-lock.json"), lock).unwrap();
}

#[test]
#[ignore = "explicit fixture generator: refreshes pilots/tetris-vision artifacts"]
fn generate_tetris_vision_package() {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let packages_dir = repository.join("pilots/tetris-vision/pkgs");
    fs::create_dir_all(&packages_dir).unwrap();
    let component = sico_codegen_wasm::package_builder::image_vision_package();
    let unsigned = build_unsigned(BuildInput {
        app_id: "pkg.image-vision".to_owned(),
        app_version: "1.0.0".to_owned(),
        component,
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("vision package builds");
    let signed = sign_development(&unsigned, &[7_u8; 32]).expect("signs");
    let digest = format!("{:x}", Sha256::digest(signed.as_slice()));
    fs::write(packages_dir.join("image_vision.sapp"), &signed).unwrap();
    let lock = format!(
        "{{\n  \"schema\": \"sico:source-lock:v0\",\n  \"packages\": [\n    {{\"name\":\"image_vision\",\"version\":1,\"path\":\"pkgs/image_vision.sapp\",\"sha256\":\"{digest}\"}}\n  ]\n}}\n"
    );
    fs::write(repository.join("pilots/tetris-vision/sico-lock.json"), lock).unwrap();
    println!("image_vision: {} bytes sha256={digest}", signed.len());
}

#[test]
#[ignore = "explicit fixture generator: refreshes Sico Prism apps/converter artifacts"]
fn generate_image_codec_package() {
    let packages_dir = converter_app_dir().join("pkgs");
    fs::create_dir_all(&packages_dir).unwrap();
    let component = sico_codegen_wasm::package_builder::image_codec_package();
    let unsigned = build_unsigned(BuildInput {
        app_id: "pkg.image-codec".to_owned(),
        app_version: "1.0.0".to_owned(),
        component,
        resources: Vec::new(),
        source_effects: Vec::new(),
        capabilities: Vec::new(),
        limits: RuntimeLimits::default(),
    })
    .expect("image-codec package builds");
    let signed = sign_development(&unsigned, &[7_u8; 32]).expect("signs");
    let digest = format!("{:x}", Sha256::digest(signed.as_slice()));
    fs::write(packages_dir.join("image_codec.sapp"), &signed).unwrap();
    let lock = format!(
        "{{\n  \"schema\": \"sico:source-lock:v0\",\n  \"packages\": [\n    {{\"name\":\"image_codec\",\"version\":1,\"path\":\"pkgs/image_codec.sapp\",\"sha256\":\"{digest}\"}}\n  ]\n}}\n"
    );
    fs::write(converter_app_dir().join("sico-lock.json"), lock).unwrap();
    println!("image_codec: {} bytes sha256={digest}", signed.len());
}
