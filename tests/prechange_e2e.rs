//! Acceptance tests for moving from measured coupling to pre-change review.
use serde_json::Value;
use std::{fs, path::Path, process::Command};
use tempfile::{TempDir, tempdir};

fn cli(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-coupling"));
    command.current_dir(root).arg("coupling");
    command
}

fn run(root: &Path, args: &[&str]) -> String {
    let output = cli(root).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn market() -> TempDir {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("src/pricing")).unwrap();
    for (path, contents) in [
        (
            "Cargo.toml",
            "[package]\nname='shop'\nversion='0.1.0'\nedition='2024'\n",
        ),
        (
            "src/lib.rs",
            "pub mod pricing; pub mod orders; pub mod unrelated;",
        ),
        ("src/pricing/mod.rs", "pub mod policy; pub mod cart;"),
        ("src/pricing/policy.rs", "pub fn price() -> u32 { 10 }"),
        (
            "src/pricing/cart.rs",
            "pub fn quote() -> u32 { crate::pricing::policy::price() }",
        ),
        (
            "src/orders.rs",
            "pub fn charge() -> u32 {\n    crate::pricing::policy::price()\n}\n#[test] fn charges_quote() { assert_eq!(charge(), 10); }",
        ),
        ("src/unrelated.rs", "#[test] fn elsewhere() {}"),
        (
            ".coupling.toml",
            "[subdomains]\ncore = ['src/pricing/policy.rs']\n",
        ),
    ] {
        fs::write(root.join(path), contents).unwrap();
    }
    tmp
}

/// Given a provider with two consumers, when reviewing it, then the code
/// points toward the provider and the impact paths point toward its users.
#[test]
fn focus_links_each_measurement_to_its_use_site() {
    let tmp = market();
    let report = run(tmp.path(), &["--focus", "pricing::policy", "."]);
    let mut lines = report
        .lines()
        .skip_while(|line| !line.contains("orders → pricing::policy"));
    assert!(lines.next().unwrap().contains("orders.rs:2"));
    let axes = lines.next().unwrap();
    assert!(axes.contains("strength Functional (0.75)"));
    assert!(axes.contains("distance 0.50"));
    assert!(axes.contains("volatility 1.00"));
    assert!(axes.contains("balance 0.25"));
    assert!(
        lines
            .next()
            .unwrap()
            .contains("propagation high, change cost high")
    );
    assert!(report.contains("propagation high, change cost low"));
    assert!(report.contains("pricing::policy → orders"));
    let ja = run(
        tmp.path(),
        &["--focus", "pricing::policy", "--japanese", "."],
    );
    assert!(ja.contains("変更前に確認する参照"));
    assert!(ja.contains("結合強度 Functional (0.75)"));
}

#[test]
fn stable_provider_explains_compensation_for_the_same_call() {
    let tmp = market();
    fs::write(
        tmp.path().join(".coupling.toml"),
        "[subdomains]\nsupporting = ['src/pricing/policy.rs']\n",
    )
    .unwrap();
    let text = run(tmp.path(), &["--focus", "pricing::policy", "."]);
    let mut lines = text
        .lines()
        .skip_while(|line| !line.contains("orders → pricing::policy"));
    assert!(lines.next().unwrap().contains("orders.rs:2"));
    let axes = lines.next().unwrap();
    assert!(axes.contains("strength Functional (0.75)"));
    assert!(axes.contains("distance 0.50"));
    assert!(axes.contains("provider volatility 0.00"));
    assert!(axes.contains("balance 1.00"));
    assert!(
        lines
            .next()
            .unwrap()
            .contains("propagation low, change cost low")
    );
    assert!(lines.next().unwrap().contains("0.25 → 1.00"));
}

#[test]
fn scope_diff_keeps_the_requested_traversal_depth() {
    let tmp = market();
    fs::write(
        tmp.path().join("src/unrelated.rs"),
        "pub fn receipt() -> u32 { crate::orders::charge() }",
    )
    .unwrap();
    let args = [
        "--agent",
        "--focus",
        "pricing::policy",
        "--scope-diff",
        ".",
        "src/pricing",
    ];
    let limited: Value = serde_json::from_str(&run(
        tmp.path(),
        &[&args[..], &["--impact-depth", "1"]].concat(),
    ))
    .unwrap();
    let full: Value = serde_json::from_str(&run(tmp.path(), &args)).unwrap();
    assert_eq!(limited["scope_diff"]["traversal_truncated"], true);
    assert_eq!(
        limited["scope_diff"]["additional_consumers"],
        serde_json::json!(["orders"])
    );
    assert_eq!(full["scope_diff"]["traversal_truncated"], false);
    assert_eq!(
        full["scope_diff"]["additional_consumers"],
        serde_json::json!(["orders", "unrelated"])
    );
}

#[test]
fn wider_scope_separates_rules_from_lifecycle_and_limits_test_candidates() {
    let tmp = market();
    let root = tmp.path();
    fs::write(
        root.join(".coupling-context.toml"),
        r#"
version=1
[[components]]
name="release"
modules=["pricing::policy","unrelated"]
release_unit="shop"
[[rules]]
id="pricing"
description="Both quote the same amount"
modules=["pricing::policy","quote"]
"#,
    )
    .unwrap();
    fs::write(root.join("src/quote.rs"), "pub fn print() {}").unwrap();
    fs::write(
        root.join("src/lib.rs"),
        "pub mod pricing; pub mod orders; pub mod unrelated; pub mod quote;",
    )
    .unwrap();
    let mut tests = String::from("pub fn charge() -> u32 { crate::pricing::policy::price() }\n");
    for i in 0..22 {
        tests.push_str(&format!(
            "#[test] fn check_{i}() {{ assert_eq!(charge(), 10); }}\n"
        ));
    }
    fs::write(root.join("src/orders.rs"), tests).unwrap();
    let args = [
        "--focus",
        "pricing::policy",
        "--scope-diff",
        ".",
        "src/pricing",
    ];
    let json: Value =
        serde_json::from_str(&run(root, &[&args[..], &["--agent"]].concat())).unwrap();
    let diff = &json["scope_diff"];
    assert_eq!(diff["additional_consumers"], serde_json::json!(["orders"]));
    assert_eq!(
        diff["additional_rule_consumers"],
        serde_json::json!(["quote"])
    );
    assert_eq!(diff["additional_lifecycle_peers"][0]["module"], "unrelated");
    assert_eq!(diff["additional_tests"].as_array().unwrap().len(), 20);
    assert_eq!(json["omitted"]["scope_diff.additional_tests"], 2);
    let text = run(root, &args);
    assert!(text.contains("Additional shared units (1)"));
    assert!(text.contains("Additional test candidates (22)"));
}

#[test]
fn tracking_a_member_by_file_excludes_its_same_named_sibling() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers=['alpha','beta']\nresolver='3'",
    )
    .unwrap();
    for member in ["alpha", "beta"] {
        let dir = root.join(member);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname='{member}'\nversion='0.1.0'\nedition='2024'"),
        )
        .unwrap();
        fs::write(dir.join("src/shared.rs"), "pub fn value() {}").unwrap();
        fs::write(dir.join("src/lib.rs"),"pub mod shared; pub fn call() { crate::shared::value() }\n#[test] fn local() { call(); }").unwrap();
    }
    let result = run(
        root,
        &["--focus", "shared", "--scope-diff", ".", "--agent", "alpha"],
    );
    let json: Value = serde_json::from_str(&result).unwrap();
    let diff = &json["scope_diff"];
    assert_eq!(diff["wider_origin"], "alpha::shared");
    assert_eq!(diff["additional_consumers"], serde_json::json!([]));
    assert_eq!(diff["additional_tests"], serde_json::json!([]));
}

/// Given a directory and its parent, when checking the same provider in both,
/// then extra consumers and tests are reported separately from the original scope.
#[test]
fn scope_diff_preserves_the_original_measurements() {
    let tmp = market();
    let args = ["--focus", "pricing::policy", "src/pricing"];
    let before: Value =
        serde_json::from_str(&run(tmp.path(), &[&args[..], &["--json"]].concat())).unwrap();
    let mut after: Value = serde_json::from_str(&run(
        tmp.path(),
        &[&args[..], &["--json", "--scope-diff", "."]].concat(),
    ))
    .unwrap();
    let diff = after["design"]
        .as_object_mut()
        .unwrap()
        .remove("scope_diff")
        .unwrap();
    assert_eq!(before, after);
    assert_eq!(diff["additional_consumers"], serde_json::json!(["orders"]));
    assert_eq!(diff["additional_tests"][0]["name"], "charges_quote");
    assert_eq!(diff["additional_tests"].as_array().unwrap().len(), 1);
    let agent: Value = serde_json::from_str(&run(
        tmp.path(),
        &[
            &args[..],
            &["--agent", "--scope-diff", ".", "--exclude-tests"],
        ]
        .concat(),
    ))
    .unwrap();
    assert_eq!(
        agent["scope_diff"]["additional_consumers"],
        diff["additional_consumers"]
    );
    assert_eq!(
        agent["scope_diff"]["additional_tests"],
        serde_json::json!([])
    );
    assert_eq!(agent["verification_status"], "not-run");
    let text = run(tmp.path(), &[&args[..], &["--scope-diff", "."]].concat());
    assert!(text.contains("+ orders"));
    assert!(text.contains("charges_quote"));
}

#[test]
fn scope_diff_rejects_unrelated_sources_and_missing_focus() {
    let tmp = market();
    for (args, reason) in [
        (vec!["--scope-diff", ".", "src/pricing"], "--focus"),
        (
            vec![
                "--focus",
                "pricing::policy",
                "--scope-diff",
                "src/orders.rs",
                "src/pricing",
            ],
            "does not include",
        ),
    ] {
        let output = cli(tmp.path()).args(args).output().unwrap();
        assert!(!output.status.success());
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(
            message.contains("--scope-diff") && message.contains(reason),
            "{message}"
        );
    }
}

fn git(root: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .current_dir(root)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false"
            ])
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn missing_local_tests_are_distinct_from_excluded_tests() {
    let tmp = market();
    let args = ["--focus", "pricing::policy", "--agent", "."];
    let review: Value = serde_json::from_str(&run(tmp.path(), &args)).unwrap();
    assert_eq!(
        review["without_local_tests"]["pricing::policy"],
        serde_json::json!(["pricing::cart", "pricing::policy"])
    );
    let excluded: Value = serde_json::from_str(&run(
        tmp.path(),
        &[&args[..], &["--exclude-tests"]].concat(),
    ))
    .unwrap();
    assert_eq!(excluded["without_local_tests"], serde_json::json!({}));
    assert_eq!(excluded["provenance"]["tests_excluded"], true);
}

#[test]
fn declared_boundaries_and_reference_changes_are_independent_of_findings() {
    let tmp = market();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "initial"]);
    fs::write(
        root.join("src/orders.rs"),
        "pub fn charge() -> u32 { crate::pricing::cart::quote() }",
    )
    .unwrap();
    let args = ["--agent", "--baseline", "HEAD", "--focus", "orders", "."];
    let before: Value = serde_json::from_str(&run(root, &args)).unwrap();
    fs::write(
        root.join(".coupling-context.toml"),
        r#"version = 1
[[forbidden_dependencies]]
id = "cart-internals"
source = "orders"
target = "pricing::cart"
reason = "Use the public pricing contract"
[[forbidden_dependencies]]
id = "reverse"
source = "pricing::cart"
target = "orders"
reason = "Do not depend on ordering"
[[forbidden_dependencies]]
id = "unknown"
source = "orders"
target = "missing"
reason = "Other package"
"#,
    )
    .unwrap();
    let after: Value = serde_json::from_str(&run(root, &args)).unwrap();
    assert_eq!(before["baseline"], after["baseline"]);
    assert_eq!(after["decisions"][0]["status"], "review");
    assert!(
        after["decisions"][0]["triggered"][0]
            .as_str()
            .unwrap()
            .contains("orders → pricing::cart")
    );
    assert_eq!(after["decisions"][1]["status"], "retain");
    assert_eq!(after["decisions"][2]["status"], "unknown");
    let changes = after["dependency_changes"].as_array().unwrap();
    assert!(changes.iter().any(|row| row["change"] == "added"
        && row["source"] == "orders"
        && row["target"] == "pricing::cart"));
    assert!(changes.iter().any(|row| row["change"] == "removed"
        && row["source"] == "orders"
        && row["target"] == "pricing::policy"));
}

#[test]
fn backtest_uses_only_the_parent_graph_and_counts_missed_coedits() {
    let tmp = market();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "initial"]);
    fs::write(
        root.join("src/pricing/policy.rs"),
        "pub fn price() -> u32 { 15 }",
    )
    .unwrap();
    fs::write(root.join("src/orders.rs"), "pub fn receipt() {}").unwrap();
    fs::write(
        root.join("src/unrelated.rs"),
        "pub fn new_use() -> u32 { crate::pricing::policy::price() }",
    )
    .unwrap();
    git(root, &["commit", "-qam", "co-edit"]);
    fs::write(root.join("src/pricing/cart.rs"), "pub fn quote() {}").unwrap();
    let report: Value = serde_json::from_str(&run(
        root,
        &[
            "--focus",
            "pricing::policy",
            "--backtest",
            "2",
            "--json",
            ".",
        ],
    ))
    .unwrap();
    assert_eq!(report["samples"][0]["hits"], serde_json::json!(["orders"]));
    assert_eq!(
        report["samples"][0]["missed"],
        serde_json::json!(["unrelated"])
    );
    assert_eq!(
        report["samples"][0]["not_edited"],
        serde_json::json!(["pricing::cart"])
    );
    assert_eq!(report["precision"], 0.5);
    assert_eq!(report["recall"], 0.5);
    assert_eq!(report["skipped"].as_array().unwrap().len(), 1);
    let empty: Value = serde_json::from_str(&run(
        root,
        &["--focus", "pricing::cart", "--backtest", "1", "--json", "."],
    ))
    .unwrap();
    assert_eq!(empty["samples"], serde_json::json!([]));
    assert_eq!(empty["skipped"][0]["reason"], "Focus file unchanged");
    assert!(empty["precision"].is_null() && empty["recall"].is_null());
    assert_eq!(
        fs::read_to_string(root.join("src/pricing/cart.rs")).unwrap(),
        "pub fn quote() {}"
    );
}

/// Given asymmetric edit histories, when inspecting the hotspot, then both
/// denominators are visible and history alone never produces a measured edge.
#[test]
fn hotspots_distinguish_history_from_code_and_group_repeated_findings() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let git = |args: &[&str]| git(root, args);
    git(&["init", "-q"]);
    for i in 0..5 {
        for name in ["api", "billing", "shipping"] {
            if name == "api" || i < 3 {
                fs::write(
                    root.join(format!("{name}.rs")),
                    format!("pub fn version() -> u8 {{ {i} }}"),
                )
                .unwrap();
            }
        }
        git(&["add", "."]);
        git(&["commit", "-qm", "change"]);
    }
    let text = run(root, &["--hotspots=1", "--verbose", "."]);
    assert!(text.contains("#1 api"), "{text}");
    assert_eq!(text.matches("Hidden Coupling").count(), 1);
    assert!(
        text.contains("api 3/5") && text.contains("billing 3/3"),
        "{text}"
    );
    assert!(text.contains("0 reachable consumers"));
    assert!(!text.contains("strength "));
    assert!(!text.contains("A coupling-related issue was detected"));
}
