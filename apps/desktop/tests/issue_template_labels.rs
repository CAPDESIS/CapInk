//! Guard for GitHub issue-template labels (#133).
//!
//! GitHub silently drops labels that do not exist in the repository, so every
//! label declared by `.github/ISSUE_TEMPLATE/*.yml` must be pinned against the
//! repository's known label set. This catches regressions such as the removed
//! nonexistent `hardware` label on the performance/hardware template.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

/// Labels present in `CAPDESIS/CapInk`, captured from:
/// `gh api repos/CAPDESIS/CapInk/labels --paginate --jq '.[].name' | sort`
const REPO_LABELS: &[&str] = &[
    "P1",
    "P2",
    "P3",
    "architecture",
    "backend",
    "bug",
    "ci-cd",
    "database",
    "dependencies",
    "desktop",
    "doc-code-mismatch",
    "documentation",
    "duplicate",
    "edge-case",
    "email",
    "enhancement",
    "frontend",
    "github_actions",
    "good first issue",
    "help wanted",
    "high",
    "inconsistency",
    "invalid",
    "javascript",
    "landing",
    "low",
    "medium",
    "modularization",
    "performance",
    "question",
    "rust",
    "security",
    "storage",
    "testing",
    "ui-ux",
    "vps-infra",
    "wontfix",
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("apps/desktop lives two levels below the repository root")
        .to_path_buf()
}

fn template_dir() -> PathBuf {
    repo_root().join(".github").join("ISSUE_TEMPLATE")
}

fn template_files() -> Vec<PathBuf> {
    let dir = template_dir();
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", dir.display()))
        .map(|entry| entry.expect("read template dir entry").path())
        .filter(|path| {
            path.is_file()
                && matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("yml") | Some("yaml")
                )
        })
        .collect();
    files.sort();
    assert!(
        !files.is_empty(),
        "no issue templates found in {}",
        dir.display()
    );
    files
}

fn parse_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| {
            trimmed
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
        })
        .unwrap_or(trimmed);
    unquoted.trim().to_string()
}

/// Minimal parser for the top-level YAML `labels:` key used by GitHub issue
/// templates. Supports the inline flow sequence (`labels: ["a", "b"]`), a single
/// scalar (`labels: bug`), and a block sequence (`labels:\n  - a`).
fn parse_template_labels(content: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = content.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("labels:") else {
            continue;
        };
        let value = rest.trim();
        if value.is_empty() {
            let mut labels = Vec::new();
            for next in lines.iter().skip(index + 1) {
                let next_trimmed = next.trim();
                if next_trimmed.is_empty() || next_trimmed.starts_with('#') {
                    continue;
                }
                let Some(item) = next_trimmed.strip_prefix('-') else {
                    break;
                };
                let label = parse_scalar(item);
                if !label.is_empty() {
                    labels.push(label);
                }
            }
            return Some(labels);
        }
        if let Some(flow) = value.strip_prefix('[') {
            let flow = flow
                .strip_suffix(']')
                .unwrap_or_else(|| panic!("unterminated labels flow sequence: {line}"));
            let labels: Vec<String> = flow
                .split(',')
                .map(parse_scalar)
                .filter(|label| !label.is_empty())
                .collect();
            return Some(labels);
        }
        return Some(vec![parse_scalar(value)]);
    }
    None
}

fn known_labels() -> BTreeSet<&'static str> {
    let set: BTreeSet<&'static str> = REPO_LABELS.iter().copied().collect();
    assert_eq!(
        set.len(),
        REPO_LABELS.len(),
        "REPO_LABELS must not contain duplicate labels"
    );
    assert!(set.contains("performance"));
    assert!(
        !set.contains("hardware"),
        "hardware is not a label in CAPDESIS/CapInk"
    );
    set
}

fn template_labels(path: &std::path::Path) -> Option<Vec<String>> {
    let content = fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
    parse_template_labels(&content)
}

#[test]
fn every_template_label_exists_in_repository_label_set() {
    let known = known_labels();
    let mut checked_templates = 0usize;
    let mut checked_labels = 0usize;

    for path in template_files() {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("<unknown>");
        let Some(labels) = template_labels(&path) else {
            // config.yml intentionally has no labels key.
            assert_eq!(name, "config.yml", "{name} must declare template labels");
            continue;
        };
        checked_templates += 1;
        for label in labels {
            checked_labels += 1;
            assert!(
                known.contains(label.as_str()),
                "{name} declares label {label:?}, which does not exist in CAPDESIS/CapInk"
            );
            assert_ne!(
                label, "hardware",
                "{name} must not declare the nonexistent hardware label"
            );
        }
    }

    assert_eq!(
        checked_templates, 3,
        "expected bug, feature, and performance templates"
    );
    assert!(
        checked_labels >= 3,
        "expected at least one label per labeled template"
    );
}

#[test]
fn performance_template_uses_existing_performance_label_only() {
    let labels = template_labels(&template_dir().join("performance_or_hardware.yml"))
        .expect("performance template must declare labels");
    assert_eq!(labels, vec!["performance".to_string()]);
    assert!(!labels.iter().any(|label| label == "hardware"));
}

#[test]
fn parser_handles_supported_label_syntaxes() {
    assert_eq!(
        parse_template_labels("labels: [\"performance\", \"desktop\"]\nbody:\n"),
        Some(vec!["performance".to_string(), "desktop".to_string()])
    );
    assert_eq!(
        parse_template_labels("labels: [bug]\n"),
        Some(vec!["bug".to_string()])
    );
    assert_eq!(
        parse_template_labels("labels: enhancement\n"),
        Some(vec!["enhancement".to_string()])
    );
    assert_eq!(
        parse_template_labels("labels:\n  - performance\n  - desktop\nbody:\n"),
        Some(vec!["performance".to_string(), "desktop".to_string()])
    );
    assert_eq!(parse_template_labels("blank_issues_enabled: false\n"), None);
}
