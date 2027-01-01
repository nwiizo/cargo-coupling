//! Compare the coverage of one proposed change without scoring a second project.

use super::{
    changes::ChangeSet,
    context::load_context,
    graph::DependencyGraph,
    impact::change_impact,
    model::{DesignAssessment, LifecyclePeer, TestCandidate},
    organization::{add_lifecycle_peers, lifecycle},
    source::{SourceInventory, TestKind},
};
use crate::{CompiledConfig, ProjectMetrics, analyze_workspace_with_config};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
pub struct ScopeDiff {
    pub wider_scope: PathBuf,
    pub wider_origin: String,
    pub original_files: usize,
    pub wider_files: usize,
    pub additional_consumers: Vec<String>,
    pub additional_rule_consumers: Vec<String>,
    pub additional_lifecycle_peers: Vec<LifecyclePeer>,
    pub additional_tests: Vec<TestLocation>,
    pub traversal_truncated: bool,
    pub parse_failures: usize,
    pub unresolved_endpoints: usize,
    pub boundary_skipped_files: usize,
    pub skipped_crates: Vec<String>,
    pub inventory_notes: Vec<String>,
}

#[derive(Serialize)]
pub struct TestLocation {
    pub name: String,
    pub file_path: String,
    pub line: usize,
    pub test_kind: TestKind,
}

impl ScopeDiff {
    pub(super) fn limit_for_agent(&mut self, omitted: &mut BTreeMap<String, usize>) {
        fn limit<T>(items: &mut Vec<T>, omitted: &mut BTreeMap<String, usize>, key: &str) {
            omitted.insert(format!("scope_diff.{key}"), items.len().saturating_sub(20));
            items.truncate(20);
        }
        limit(
            &mut self.additional_consumers,
            omitted,
            "additional_consumers",
        );
        limit(
            &mut self.additional_rule_consumers,
            omitted,
            "additional_rule_consumers",
        );
        limit(
            &mut self.additional_lifecycle_peers,
            omitted,
            "additional_lifecycle_peers",
        );
        limit(&mut self.additional_tests, omitted, "additional_tests");
        limit(&mut self.skipped_crates, omitted, "skipped_crates");
        limit(&mut self.inventory_notes, omitted, "inventory_notes");
    }

    pub fn write_text(&self, japanese: bool, writer: &mut impl io::Write) -> io::Result<()> {
        let label = |en: &'static str, ja: &'static str| if japanese { ja } else { en };
        writeln!(
            writer,
            "## {} · {} ({} → {} {})",
            label("Wider scope", "解析範囲の比較"),
            self.wider_origin,
            self.original_files,
            self.wider_files,
            label("files", "ファイル")
        )?;
        writeln!(writer, "{}\n", self.wider_scope.display())?;
        writeln!(
            writer,
            "{}",
            label(
                "Scores refer to the original scope. Test candidates are unverified.",
                "測定値は元の解析範囲のものです。テスト候補は未実行です。"
            )
        )?;
        for (kind, modules) in [
            (
                label("Additional code consumers", "追加で見つかった利用側"),
                &self.additional_consumers,
            ),
            (
                label(
                    "Additional shared-rule paths",
                    "共有ルール経由の追加の確認先",
                ),
                &self.additional_rule_consumers,
            ),
        ] {
            writeln!(writer, "{kind} ({})", modules.len())?;
            for module in modules {
                writeln!(writer, "  + {module}")?;
            }
        }
        writeln!(
            writer,
            "{} ({})",
            label(
                "Additional shared units",
                "ビルド・テスト・リリースを共有する相手"
            ),
            self.additional_lifecycle_peers.len()
        )?;
        for peer in &self.additional_lifecycle_peers {
            writeln!(
                writer,
                "  + {} · {} / {}",
                peer.module, peer.kind, peer.unit
            )?;
        }
        writeln!(
            writer,
            "{} ({})",
            label("Additional test candidates", "追加のテスト候補"),
            self.additional_tests.len()
        )?;
        for test in &self.additional_tests {
            writeln!(
                writer,
                "  + {} · {}:{}{}",
                test.name,
                test.file_path,
                test.line,
                if test.test_kind == TestKind::Ignored {
                    " [#[ignore]]"
                } else {
                    ""
                }
            )?;
        }
        writeln!(
            writer,
            "{} {} · {} {} · {} {} · {} {}",
            label("Parse failures", "解析失敗"),
            self.parse_failures,
            label("unresolved endpoints", "未解決の参照先"),
            self.unresolved_endpoints,
            label("out-of-scope files", "境界外のファイル"),
            self.boundary_skipped_files,
            label("depth limited", "深さによる打ち切り"),
            if self.traversal_truncated {
                label("yes", "あり")
            } else {
                label("no", "なし")
            }
        )?;
        for name in &self.skipped_crates {
            writeln!(
                writer,
                "{} {name}",
                label("Skipped crate", "未解析のクレート")
            )?;
        }
        for note in &self.inventory_notes {
            writeln!(writer, "{note}")?;
        }
        writeln!(writer)
    }
}

// An extra workspace member can turn "shared" into "alpha::shared".
// Reject ambiguous identities rather than comparing by the last name segment.
fn paths(metrics: &ProjectMetrics) -> io::Result<BTreeMap<PathBuf, &str>> {
    let mut paths = BTreeMap::new();
    for (name, module) in &metrics.modules {
        let path = fs::canonicalize(&module.path)?;
        if paths.insert(path, name.as_str()).is_some() {
            return Err(io::Error::other(format!(
                "--scope-diff found multiple modules for {}",
                module.path.display()
            )));
        }
    }
    Ok(paths)
}

fn test_key(test: &TestCandidate) -> io::Result<(PathBuf, usize, &str)> {
    Ok((
        fs::canonicalize(&test.item.file_path)?,
        test.item.line,
        &test.item.name,
    ))
}

/// Keep the original configuration, context, test filter and traversal depth.
/// No Git query, scenario, or wider score is needed for reachability.
pub fn compare(
    metrics: &ProjectMetrics,
    report: &DesignAssessment,
    config: &CompiledConfig,
    context_path: Option<&Path>,
    wider_path: &Path,
) -> io::Result<ScopeDiff> {
    let [original] = report.impact.as_slice() else {
        return Err(io::Error::other(
            "--scope-diff requires a single --focus module",
        ));
    };
    let wider_scope = fs::canonicalize(wider_path)?;
    let wide = analyze_workspace_with_config(&wider_scope, config).map_err(io::Error::other)?;
    let original_paths = paths(metrics)?;
    let wider_paths = paths(&wide)?;
    let mut names = BTreeMap::new();
    for (path, name) in original_paths {
        let Some(&wide_name) = wider_paths.get(&path) else {
            return Err(io::Error::other(format!(
                "--scope-diff does not include {}",
                path.display()
            )));
        };
        names.insert(name, wide_name);
    }
    let &origin = names.get(original.origin.as_str()).ok_or_else(|| {
        io::Error::other("--scope-diff requires a focus with an analyzed source file")
    })?;
    let (context, _) = load_context(Path::new(&report.provenance.scope), context_path)
        .map_err(io::Error::other)?;
    let graph = DependencyGraph::from_metrics(&wide);
    let inventory = SourceInventory::read(&wide, config.exclude_tests);
    let (mut impacts, _) = change_impact(
        &ChangeSet::default(),
        &graph,
        &inventory,
        &wide,
        report.provenance.max_depth,
        &context,
        Some(origin),
    );
    let [impact] = impacts.as_mut_slice() else {
        return Err(io::Error::other(
            "--scope-diff could not resolve the change origin",
        ));
    };
    let review = impact.review_modules().cloned().collect();
    add_lifecycle_peers(
        std::slice::from_mut(impact),
        &lifecycle(&graph, &context),
        &review,
        &graph,
    );

    let additional_consumers = added_modules(
        &names,
        &wide,
        original.reachability.paths.iter().map(|p| &p.module),
        impact.reachability.paths.iter().map(|p| &p.module),
    );
    let additional_rule_consumers = added_modules(
        &names,
        &wide,
        original
            .contextual_reachability
            .paths
            .iter()
            .map(|p| &p.module),
        impact
            .contextual_reachability
            .paths
            .iter()
            .map(|p| &p.module),
    );
    let additional_lifecycle_peers = impact
        .lifecycle_peers
        .iter()
        .filter(|peer| {
            !original.lifecycle_peers.iter().any(|old| {
                old.unit == peer.unit
                    && old.kind == peer.kind
                    && names.get(old.module.as_str()).copied() == Some(peer.module.as_str())
            })
        })
        .cloned()
        .collect();
    let known_tests = original
        .tests
        .iter()
        .map(test_key)
        .collect::<io::Result<BTreeSet<_>>>()?;
    let mut additional_tests = Vec::new();
    for test in &impact.tests {
        if !known_tests.contains(&test_key(test)?) {
            additional_tests.push(TestLocation {
                name: test.item.name.clone(),
                file_path: test.item.file_path.clone(),
                line: test.item.line,
                test_kind: test.item.test_kind,
            });
        }
    }
    Ok(ScopeDiff {
        wider_scope,
        wider_origin: origin.to_string(),
        original_files: metrics.total_files,
        wider_files: wide.total_files,
        additional_consumers,
        additional_rule_consumers,
        additional_lifecycle_peers,
        additional_tests,
        traversal_truncated: impact.reachability.truncated
            || impact.contextual_reachability.truncated,
        parse_failures: wide.parse_failures,
        unresolved_endpoints: graph.unresolved.len(),
        boundary_skipped_files: wide.boundary_skipped_files,
        skipped_crates: wide.skipped_crates,
        inventory_notes: inventory.notes,
    })
}

fn added_modules<'a>(
    names: &BTreeMap<&str, &str>,
    wide: &ProjectMetrics,
    old: impl Iterator<Item = &'a String>,
    new: impl Iterator<Item = &'a String>,
) -> Vec<String> {
    let known: BTreeSet<_> = old
        .filter_map(|name| names.get(name.as_str()).copied())
        .collect();
    new.filter(|name| wide.modules.contains_key(*name) && !known.contains(name.as_str()))
        .cloned()
        .collect()
}
