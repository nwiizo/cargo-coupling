//! Decision outcomes for the model: repeatable evidence, unknowns, and change intent.

use std::{fs, path::Path, process::Command};

use cargo_coupling::{
    BalanceClassification, CouplingMetrics, Distance, IntegrationStrength, ModuleMetrics,
    ProjectMetrics, Subdomain, Volatility,
};

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("provider.rs"),
        "pub fn value() -> u32 { 1 }\n",
    )
    .unwrap();
    fs::write(dir.path().join("consumer.rs"), "pub fn read() -> u32 { crate::provider::value() }\n#[test] fn reads_value() { assert_eq!(read(), 1); }\n").unwrap();
    fs::write(dir.path().join("unrelated.rs"), "pub fn other() {}\n").unwrap();
    fs::write(
        dir.path().join(".coupling.toml"),
        "[subdomains]\ngeneric=['provider.rs']\ncore=['consumer.rs']\n",
    )
    .unwrap();
    fs::write(dir.path().join("empty-git-config"), "").unwrap();
    dir
}

fn review(root: &Path, args: &[&str], threads: &str) -> Vec<u8> {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-coupling"))
        .args(["coupling"])
        .args(args)
        .arg(root)
        .env("RAYON_NUM_THREADS", threads)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", root.join("empty-git-config"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn excluded_tests_cannot_introduce_scenario_observations() {
    let dir = fixture();
    fs::write(
        dir.path().join("consumer.rs"),
        r#"#[cfg(test)] mod helpers { fn check() { crate::provider::value(); } }
#[test] fn check() { crate::provider::value(); }
mod tests { fn check() { crate::provider::value(); } }
#[cfg(test)] use crate::provider::value;
#[cfg(not(test))] pub fn read() { crate::provider::value(); }
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join(".coupling-context.toml"),
        r#"
version = 1
[[scenarios]]
name = "provider"
description = "Review the production reference"
[[scenarios.changes]]
source = "consumer"
target = "provider"
volatility = 1.0
"#,
    )
    .unwrap();
    let scenario = |args: &[&str]| {
        let result: serde_json::Value =
            serde_json::from_slice(&review(dir.path(), args, "1")).unwrap();
        result["design"]["scenarios"][0]["observations"].clone()
    };
    let all = scenario(&["--design", "--json"]);
    assert!(all.as_array().unwrap().iter().any(|row| row["line"] == 1));
    let production = scenario(&["--design", "--json", "--exclude-tests"]);
    let rows = production.as_array().unwrap();
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|row| row["line"] == 5), "{rows:?}");
}

#[test]
fn shared_lifecycle_surfaces_extra_work_without_extending_dependency_paths() {
    let dir = fixture();
    fs::write(dir.path().join("outside.rs"), "pub fn separate() {}\n").unwrap();
    fs::write(
        dir.path().join(".coupling-context.toml"),
        r#"
version = 1
[[components]]
name = "orders"
modules = ["provider", "consumer"]
build_unit = "backend"
test_unit = "suite"
release_unit = "shop"
[[components]]
name = "catalog"
modules = ["unrelated"]
build_unit = "backend"
test_unit = "suite"
release_unit = "shop"
[[components]]
name = "dashboard"
modules = ["outside"]
test_unit = "shop"
"#,
    )
    .unwrap();
    let args = ["--agent", "--focus", "provider"];
    let report: serde_json::Value =
        serde_json::from_slice(&review(dir.path(), &args, "1")).unwrap();
    assert_eq!(report["focus"], serde_json::json!(["consumer", "provider"]));
    let impact = &report["impact"][0];
    assert_eq!(impact["reachability"]["paths"].as_array().unwrap().len(), 1);
    assert_eq!(
        impact["contextual_reachability"]["paths"],
        serde_json::json!([])
    );
    assert_eq!(
        impact["lifecycle_peers"],
        serde_json::json!([
            {"kind": "build", "unit": "backend", "module": "unrelated"},
            {"kind": "release", "unit": "shop", "module": "unrelated"},
            {"kind": "test", "unit": "suite", "module": "unrelated"}
        ])
    );
    assert_eq!(report["omitted"]["impact[0].lifecycle_peers"], 0);
    let full: serde_json::Value = serde_json::from_slice(&review(
        dir.path(),
        &["--design", "--json", "--focus", "provider"],
        "4",
    ))
    .unwrap();
    assert_eq!(
        impact["lifecycle_peers"],
        full["design"]["impact"][0]["lifecycle_peers"]
    );
}

#[test]
fn stable_local_contract_is_acceptable_even_after_a_burst_of_churn() {
    let mut metrics = ProjectMetrics::new();
    let mut provider = ModuleMetrics::new("provider.rs".into(), "provider".into());
    provider.subdomain = Some(Subdomain::Supporting);
    metrics.add_module(provider);
    metrics.add_coupling(CouplingMetrics::new(
        "consumer".into(),
        "provider".into(),
        IntegrationStrength::Contract,
        Distance::SameModule,
        Volatility::High,
    ));
    let stats = metrics.calculate_dimension_stats();
    assert_eq!(stats.volatility_counts.low, 1);
    assert_eq!(stats.balance_counts.acceptable, 1);
    assert_eq!(stats.problematic_count(), 0);
    assert_eq!(metrics.couplings[0].volatility, Volatility::High);
    assert_eq!(
        BalanceClassification::classify(
            IntegrationStrength::Contract,
            Distance::SameModule,
            Volatility::Low,
        ),
        BalanceClassification::Acceptable
    );
    let mut summary = vec![];
    cargo_coupling::generate_summary(&metrics, &mut summary).unwrap();
    let text = String::from_utf8(summary).unwrap();
    assert!(text.contains("Acceptable"));
    assert!(!text.contains("Local Complexity"));
}

#[test]
fn scenario_shows_which_dependencies_worsen_and_which_improve() {
    let dir = fixture();
    fs::write(
        dir.path().join("unrelated.rs"),
        "pub fn other() -> u32 { crate::consumer::read() }\n",
    )
    .unwrap();
    fs::write(
        dir.path().join(".coupling-context.toml"),
        r#"
version = 1
[[scenarios]]
name = "transfer"
description = "Move the volatile responsibility to a distant provider"
[[scenarios.changes]]
source = "consumer"
target = "provider"
strength = 1.0
distance = 1.0
volatility = 0.0
[[scenarios.changes]]
source = "consumer"
target = "provider"
volatility = 1.0
[[scenarios.changes]]
source = "unrelated"
target = "consumer"
volatility = 0.0
"#,
    )
    .unwrap();
    let args = ["--design", "--json"];
    let result = review(dir.path(), &args, "1");
    let report: serde_json::Value = serde_json::from_slice(&result).unwrap();
    let design = &report["design"];
    let scenario = &design["scenarios"][0];
    assert!(scenario["affected_edges"].as_u64().unwrap() >= 2);
    let observations = scenario["observations"]
        .as_array()
        .expect("individual comparisons");
    assert_eq!(observations.len() as u64, scenario["affected_edges"]);
    let worst = &observations[0];
    assert_eq!(worst["source"], "consumer");
    assert_eq!(worst["target"], "provider");
    assert_eq!(worst["line"], 1);
    assert_eq!(worst["current"]["balance"], 1.0);
    assert_eq!(worst["current"]["volatility"], 0.0);
    assert_eq!(worst["hypothetical"]["balance"], 0.0);
    assert_eq!(
        worst["hypothetical"]["profile"]["classification"],
        "global-complexity"
    );
    assert_eq!(
        worst["hypothetical"]["profile"]["high_maintenance_effort"],
        true
    );
    assert!(observations.iter().any(|row| row["source"] == "unrelated"
        && row["current"]["balance"].as_f64().unwrap() < 1.0
        && row["hypothetical"]["balance"] == 1.0));
    let agent: serde_json::Value =
        serde_json::from_slice(&review(dir.path(), &["--agent"], "4")).unwrap();
    let edge = agent["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["source"] == "consumer" && row["target"] == "provider")
        .unwrap();
    assert_eq!(edge["profile"]["unstable"], false);
    assert_eq!(edge["volatility"], 0.0);
    assert_eq!(edge["profile"], worst["current"]["profile"]);
    let text = String::from_utf8(review(dir.path(), &["--design", "--jp"], "1")).unwrap();
    assert!(text.contains("悪化"));
    assert!(text.contains("改善"));
}

#[test]
fn generic_provider_changes_and_unknown_owners_remain_review_questions() {
    let dir = fixture();
    let report: serde_json::Value = serde_json::from_slice(&review(
        dir.path(),
        &["--agent", "--focus", "provider", "--no-git"],
        "1",
    ))
    .unwrap();
    let questions = report["questions"].as_array().unwrap();
    assert!(questions.iter().any(|q| q["id"] == "future-change:provider"
        && q["reason"].as_str().unwrap().contains("implementation")));
    assert!(questions.iter().any(|q| q["id"] == "ownership:provider"));
    assert_eq!(report["focus"], serde_json::json!(["consumer", "provider"]));
    assert!(
        report["impact"][0]["tests"]
            .as_array()
            .unwrap()
            .iter()
            .any(|test| test["item"]["name"] == "reads_value")
    );
    assert_eq!(report["verification_status"], "not-run");

    fs::write(
        dir.path().join(".coupling-context.toml"),
        r#"
version=1
[[components]]
name='gateway'
modules=['provider','consumer']
owners=['@team']
planned_changes='Replace the provider while retaining the accepted response'
[[scenarios]]
name='provider-replacement'
description='Review an implementation change without reclassifying the generic function'
[[scenarios.changes]]
source='consumer'
target='provider'
volatility=1.0
"#,
    )
    .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&review(
        dir.path(),
        &["--design", "--json", "--focus", "provider", "--no-git"],
        "1",
    ))
    .unwrap();
    let design = &report["design"];
    assert!(design["questions"].as_array().unwrap().is_empty());
    let scenario = &design["scenarios"][0];
    assert!(scenario["affected_edges"].as_u64().unwrap() > 0);
    assert_eq!(scenario["current_balance"], 1.0);
    assert!(scenario["hypothetical_balance"].as_f64().unwrap() < 1.0);
    assert!(
        design["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|edge| edge["target"] == "provider")
            .all(|edge| edge["volatility"] == 0.0)
    );
}

#[test]
fn review_is_repeatable_and_focus_does_not_fabricate_a_git_change() {
    let dir = fixture();
    fs::write(dir.path().join(".coupling-context.toml"), "version=1\n[[decisions]]\nid='keep'\nmodules=['provider']\nreason='Preserve the interface'\nreview_on=['changed']\n").unwrap();
    for args in [
        vec!["init", "-q"],
        vec!["add", "."],
        vec![
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-qm",
            "baseline",
        ],
    ] {
        assert!(
            Command::new("git")
                .current_dir(dir.path())
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", dir.path().join("empty-git-config"))
                .status()
                .unwrap()
                .success()
        );
    }
    let args = ["--agent", "--focus", "provider", "--changed-since", "HEAD"];
    let unchanged: serde_json::Value =
        serde_json::from_slice(&review(dir.path(), &args, "1")).unwrap();
    assert_eq!(unchanged["decisions"][0]["status"], "retain");
    assert!(
        unchanged["decisions"][0]["triggered"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    fs::write(
        dir.path().join("provider.rs"),
        "pub fn value() -> u32 { 2 }\n",
    )
    .unwrap();
    let single_thread = review(dir.path(), &args, "1");
    for threads in ["4", "1", "4"] {
        assert_eq!(
            single_thread,
            review(dir.path(), &args, threads),
            "identical source, context and Git observations must produce identical agent JSON"
        );
    }
    let changed: serde_json::Value = serde_json::from_slice(&single_thread).unwrap();
    assert_eq!(changed["decisions"][0]["status"], "review");
    assert_eq!(
        changed["decisions"][0]["triggered"],
        serde_json::json!(["Changed"])
    );
    assert_eq!(
        changed["focus"],
        serde_json::json!(["consumer", "provider"])
    );
}
