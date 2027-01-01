//! Replay a proposed review using only each commit's parent as input.
//! Co-edits are an observable proxy, not proof that a review was required.
use super::{
    changes::{git, git_root},
    graph::DependencyGraph,
};
use crate::{CompiledConfig, IssueThresholds, analyze_ref};
use serde::Serialize;
use std::{collections::BTreeSet, io, path::Path};

#[derive(Serialize)]
pub struct Backtest {
    pub focus: String,
    pub max_depth: Option<usize>,
    pub tests_excluded: bool,
    pub samples: Vec<Sample>,
    pub skipped: Vec<Skipped>,
    pub precision: Option<f64>,
    pub recall: Option<f64>,
}

#[derive(Serialize)]
pub struct Sample {
    pub commit: String,
    pub parent: String,
    pub origin: String,
    pub hits: Vec<String>,
    pub missed: Vec<String>,
    pub not_edited: Vec<String>,
    pub unmapped_rust_files: Vec<String>,
    pub truncated: bool,
}

#[derive(Serialize)]
pub struct Skipped {
    pub commit: String,
    pub reason: String,
}

pub fn evaluate(
    path: &Path,
    config: &CompiledConfig,
    thresholds: &IssueThresholds,
    focus: &str,
    count: u32,
    depth: Option<usize>,
) -> io::Result<Backtest> {
    let path = path.canonicalize()?;
    let root = git_root(&path)
        .ok_or_else(|| io::Error::other("--backtest requires a Git repository"))?
        .canonicalize()?;
    let commits = git(
        &root,
        &[
            "rev-list",
            "--first-parent",
            "--parents",
            &format!("--max-count={count}"),
            "HEAD",
        ],
    )?;
    let mut samples = vec![];
    let mut skipped = vec![];
    let mut hits = 0;
    let mut predicted = 0;
    let mut observed = 0;
    for line in commits.lines() {
        let mut fields = line.split_whitespace();
        let Some(commit) = fields.next() else {
            continue;
        };
        let skip = |reason: &str| Skipped {
            commit: commit.into(),
            reason: reason.into(),
        };
        let Some(parent) = fields.next() else {
            skipped.push(skip("Parent unavailable"));
            continue;
        };
        if fields.next().is_some() {
            skipped.push(skip("Merge commit"));
            continue;
        }
        let diff = git(
            &root,
            &[
                "diff",
                "--no-renames",
                "--name-only",
                "-z",
                parent,
                commit,
                "--",
            ],
        )?;
        let changed: BTreeSet<_> = diff
            .split_terminator('\0')
            .filter(|file| file.ends_with(".rs"))
            .map(|file| root.join(file))
            .filter(|file| file.starts_with(&path))
            .collect();
        if changed.is_empty() {
            skipped.push(skip("No Rust edits in scope"));
            continue;
        }
        // No history-derived features or current-tree edges enter the prediction.
        let snapshot = match analyze_ref(&path, config, thresholds, parent, 0, false) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                skipped.push(skip(&error.to_string()));
                continue;
            }
        };
        let metrics = &snapshot.metrics;
        if metrics.parse_failures > 0 || !metrics.skipped_crates.is_empty() {
            skipped.push(skip("Incomplete parent analysis"));
            continue;
        }
        let graph = DependencyGraph::from_metrics(metrics);
        let Some(origin) = graph
            .resolve(focus)
            .filter(|name| metrics.modules.contains_key(name))
        else {
            skipped.push(skip("Focus missing or ambiguous in parent"));
            continue;
        };
        if !changed.contains(&metrics.modules[&origin].path) {
            skipped.push(skip("Focus file unchanged"));
            continue;
        }
        let reach = graph.impact(&origin, depth);
        let candidates: BTreeSet<_> = reach
            .paths
            .into_iter()
            .map(|p| p.module)
            .filter(|module| metrics.modules.contains_key(module))
            .collect();
        let mut unmapped = changed.clone();
        let mut peers = BTreeSet::new();
        for (name, module) in &metrics.modules {
            unmapped.remove(&module.path);
            if module.path != metrics.modules[&origin].path && changed.contains(&module.path) {
                peers.insert(name.clone());
            }
        }
        predicted += candidates.len();
        observed += peers.len();
        let matched: Vec<_> = candidates.intersection(&peers).cloned().collect();
        hits += matched.len();
        samples.push(Sample {
            commit: commit.into(),
            parent: parent.into(),
            origin,
            hits: matched,
            missed: peers.difference(&candidates).cloned().collect(),
            not_edited: candidates.difference(&peers).cloned().collect(),
            unmapped_rust_files: unmapped
                .iter()
                .map(|file| {
                    file.strip_prefix(&root)
                        .unwrap_or(file)
                        .display()
                        .to_string()
                })
                .collect(),
            truncated: reach.truncated,
        });
    }
    let ratio = |total: usize| match total {
        0 => None,
        _ => Some(hits as f64 / total as f64),
    };
    Ok(Backtest {
        focus: focus.into(),
        max_depth: depth,
        tests_excluded: config.exclude_tests,
        samples,
        skipped,
        precision: ratio(predicted),
        recall: ratio(observed),
    })
}

impl Backtest {
    pub fn write_text(&self, japanese: bool, writer: &mut impl io::Write) -> io::Result<()> {
        let label = |en: &'static str, ja: &'static str| if japanese { ja } else { en };
        let ratio = |value: Option<f64>| {
            value
                .map(|v| format!("{:.1}%", v * 100.))
                .unwrap_or_else(|| "—".into())
        };
        writeln!(
            writer,
            "{} · {} · {} {} · {} {}",
            label("Co-edit backtest", "同時変更の履歴検証"),
            self.focus,
            self.samples.len(),
            label("evaluated", "件を検証"),
            self.skipped.len(),
            label("skipped", "件を除外")
        )?;
        writeln!(
            writer,
            "{} {} · {} {}",
            label("Precision", "適合率"),
            ratio(self.precision),
            label("Recall", "再現率"),
            ratio(self.recall)
        )?;
        writeln!(
            writer,
            "{}",
            label(
                "Only mapped modules in the parent count. Co-editing does not establish causality.",
                "親コミットで特定できたモジュールのみを集計します。同時変更から因果関係は判断できません。"
            )
        )?;
        for sample in &self.samples {
            writeln!(
                writer,
                "{} · {}{}",
                sample.commit,
                sample.origin,
                if sample.truncated {
                    label(" (depth limited)", "（深さ制限あり）")
                } else {
                    ""
                }
            )?;
            for (label, modules) in [
                (label("Matched", "一致"), &sample.hits),
                (label("Missed", "見落とし"), &sample.missed),
                (label("Not edited", "変更なし"), &sample.not_edited),
                (label("Unmapped", "対応不明"), &sample.unmapped_rust_files),
            ] {
                writeln!(
                    writer,
                    "  {label} ({}) {}",
                    modules.len(),
                    modules.join(", ")
                )?;
            }
        }
        for skip in &self.skipped {
            writeln!(writer, "- {} · {}", skip.commit, skip.reason)?;
        }
        Ok(())
    }
}
