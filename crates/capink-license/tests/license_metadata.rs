//! Repository metadata guard for the `MIT OR Apache-2.0` dual-license declaration (#134).
//!
//! GitHub's license detector may report `Other` / `NOASSERTION` while the repository
//! keeps the two full license texts in `LICENSE-MIT` and `LICENSE-APACHE` without
//! collapsing them into a single `LICENSE` file. This test pins the declared SPDX
//! expression, the license texts, and the README documentation that explains the
//! unresolved GitHub metadata.

use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/<crate> lives two levels below the repository root")
        .to_path_buf()
}

fn read_repo_file(relative: &str) -> String {
    let path = repo_root().join(relative);
    fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
}

fn license_expression_from_cargo_toml(manifest: &str) -> Option<String> {
    let mut in_workspace_package = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_workspace_package = trimmed == "[workspace.package]";
            continue;
        }
        if !in_workspace_package {
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("license") {
            let rest = value.trim_start();
            let rest = rest.strip_prefix('=')?;
            let raw = rest.trim();
            let expression = raw.trim_matches('"');
            if !expression.is_empty() {
                return Some(expression.to_string());
            }
        }
    }
    None
}

#[test]
fn workspace_declares_dual_spdx_license() {
    let manifest = read_repo_file("Cargo.toml");
    assert_eq!(
        license_expression_from_cargo_toml(&manifest).as_deref(),
        Some("MIT OR Apache-2.0"),
        "Cargo.toml [workspace.package].license must stay the dual SPDX expression"
    );

    // Workspace members inherit the expression instead of overriding it with a
    // different single license.
    for member in [
        "crates/capink-core/Cargo.toml",
        "crates/capink-license/Cargo.toml",
        "crates/capink-protocol/Cargo.toml",
        "crates/capink-diag/Cargo.toml",
        "crates/capink-render/Cargo.toml",
        "crates/capink-platform/Cargo.toml",
        "crates/capink-ffi/Cargo.toml",
        "apps/desktop/Cargo.toml",
    ] {
        let member_manifest = read_repo_file(member);
        assert!(
            member_manifest.contains("license.workspace = true"),
            "{member} must inherit the workspace license instead of hardcoding another one"
        );
    }
}

#[test]
fn both_license_texts_exist_and_are_non_empty() {
    let mit = read_repo_file("LICENSE-MIT");
    assert!(
        mit.contains("MIT License"),
        "LICENSE-MIT must be the MIT license text"
    );
    assert!(
        mit.contains("Permission is hereby granted, free of charge"),
        "LICENSE-MIT must contain the MIT permission grant"
    );
    assert!(
        mit.contains("CAPDESIS S.A. de C.V."),
        "LICENSE-MIT must retain the copyright holder"
    );

    let apache = read_repo_file("LICENSE-APACHE");
    assert!(
        apache.contains("Apache License") && apache.contains("Version 2.0"),
        "LICENSE-APACHE must be the Apache License 2.0 text"
    );
    assert!(
        apache.contains("TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION"),
        "LICENSE-APACHE must contain the Apache 2.0 terms"
    );
    assert!(
        apache.contains("END OF TERMS AND CONDITIONS"),
        "LICENSE-APACHE must contain the complete Apache 2.0 terms"
    );
    assert!(
        apache.contains("Copyright 2026 CAPDESIS S.A. de C.V."),
        "LICENSE-APACHE must retain the copyright holder"
    );
}

#[test]
fn readme_badge_and_license_section_document_dual_license_and_metadata_caveat() {
    let readme = read_repo_file("README.md");

    assert!(
        readme.contains("license-MIT%20OR%20Apache--2.0-blue.svg")
            && readme.contains("alt=\"License: MIT OR Apache-2.0\""),
        "README badge must advertise the dual MIT OR Apache-2.0 license"
    );

    let section = readme
        .split("## License")
        .nth(1)
        .expect("README must have a ## License section");
    assert!(
        section.contains("Dual-licensed under either:"),
        "README must state dual licensing"
    );
    assert!(
        section.contains("[LICENSE-MIT](LICENSE-MIT)"),
        "README must link LICENSE-MIT"
    );
    assert!(
        section.contains("[LICENSE-APACHE](LICENSE-APACHE)"),
        "README must link LICENSE-APACHE"
    );
    assert!(
        section.contains("at your option"),
        "README must state the choice of either license"
    );

    // Documenting the unresolved GitHub detection gap is part of the acceptance
    // criterion: dropping this note must fail the guard even though the links remain.
    assert!(
        section.contains("GitHub license metadata note"),
        "README License section must keep the GitHub metadata note"
    );
    assert!(
        section.contains("`Other`") && section.contains("`NOASSERTION`"),
        "README note must explain that GitHub reports Other / NOASSERTION"
    );
    assert!(
        section.contains("`MIT OR Apache-2.0`") && section.contains("`Cargo.toml`"),
        "README note must tie the dual SPDX expression to Cargo.toml"
    );
    assert!(
        section.contains("gh api repos/CAPDESIS/CapInk/license --jq '.license.spdx_id'"),
        "README note must include the exact license-metadata verification command"
    );
    assert!(
        section.contains("does not change the license")
            || section.contains("does not change the license terms"),
        "README note must clarify metadata does not alter the license terms"
    );
}
