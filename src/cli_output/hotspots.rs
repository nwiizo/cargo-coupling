//! Refactoring priorities and their explanations.

use crate::balance::project::analyze_project_balance_with_thresholds;
use crate::design::{graph::DependencyGraph, model::Priority};
use crate::{CouplingIssue, IssueThresholds, IssueType, ProjectMetrics};
use serde::Serialize;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashSet},
    io::{self, Write},
};

/// A hotspot module that needs attention
#[derive(Debug, Clone, Serialize)]
pub struct Hotspot {
    /// Module name
    pub module: String,
    /// Hotspot score (higher = more urgent)
    pub score: u32,
    /// Issues found in this module
    pub issues: Vec<HotspotIssue>,
    /// Suggested fix action
    pub suggestion: String,
    /// File path if available
    pub file_path: Option<String>,
    /// Whether this module is in a circular dependency
    pub in_cycle: bool,
}

/// An issue contributing to a hotspot
#[derive(Debug, Clone, Serialize)]
pub struct HotspotIssue {
    pub severity: String,
    pub issue_type: String,
    pub description: String,
}

// ============================================================================
// Beginner-friendly explanations
// ============================================================================

/// Get a beginner-friendly explanation for an issue type
pub fn get_issue_explanation(issue_type: &str) -> IssueExplanation {
    match issue_type {
        "High Efferent Coupling" => IssueExplanation {
            what_it_means: "This module depends on too many other modules",
            why_its_bad: vec![
                "Changes elsewhere may break this module",
                "Testing requires many mocks/stubs",
                "Hard to understand in isolation",
            ],
            how_to_fix: "Check for unrelated responsibilities before splitting; orchestration can legitimately have high fan-out",
            example: Some("e.g., Split main.rs into cli.rs, config.rs, runner.rs"),
        },
        "High Afferent Coupling" => IssueExplanation {
            what_it_means: "Too many other modules depend on this one",
            why_its_bad: vec![
                "Changes here may break many other modules",
                "Fear of changing leads to technical debt",
                "Wide blast radius for bugs",
            ],
            how_to_fix: "Check whether consumers depend on volatile details; retain a stable shared abstraction when appropriate",
            example: Some("e.g., pub struct -> pub trait + impl for abstraction"),
        },
        "Circular Dependency" | "CircularDependency" => IssueExplanation {
            what_it_means: "Modules depend on each other in a cycle (A -> B -> A)",
            why_its_bad: vec![
                "Can't understand one without the other",
                "Unit testing is difficult (need both)",
                "May cause compilation order issues",
            ],
            how_to_fix: "Confirm whether the cycle crosses responsibilities that must evolve independently before changing its boundaries",
            example: Some("e.g., A -> B -> A becomes A -> Common <- B"),
        },
        "Global Complexity" => IssueExplanation {
            what_it_means: "Strong coupling to a distant module",
            why_its_bad: vec![
                "Hard to trace code flow",
                "Changes have unpredictable effects",
                "Module is not self-contained",
            ],
            how_to_fix: "Compare retaining a stable boundary, moving related responsibilities closer, and hiding shared knowledge",
            example: None,
        },
        "Cascading Change Risk" => IssueExplanation {
            what_it_means: "Strongly coupled to a frequently-changing module",
            why_its_bad: vec![
                "Every change there requires changes here",
                "Bugs propagate through the chain",
                "Constant rework needed",
            ],
            how_to_fix: "Confirm the shared knowledge and expected changes before introducing an integration-specific interface",
            example: None,
        },
        "Scattered External Coupling" => IssueExplanation {
            what_it_means: "A third-party crate is used directly from many modules",
            why_its_bad: vec![
                "Crate API changes have a wide edit surface",
                "Upgrade risk is spread across unrelated modules",
                "Harder to replace or mock the dependency",
            ],
            how_to_fix: "Check actual replacement needs and public API exposure before paying the maintenance cost of a wrapper",
            example: Some("e.g., reqwest calls go through http_client.rs"),
        },
        "Inappropriate Intimacy" | "InappropriateIntimacy" => IssueExplanation {
            what_it_means: "Directly accessing another module's internal details",
            why_its_bad: vec![
                "Breaks encapsulation",
                "Internal changes affect external code",
                "Unclear module boundaries",
            ],
            how_to_fix: "Check whether access exposes unintended knowledge; a getter that exposes the same representation may not help",
            example: Some("e.g., foo.internal_field -> foo.get_value()"),
        },
        _ => IssueExplanation {
            what_it_means: "A coupling-related issue was detected",
            why_its_bad: vec![
                "May reduce code maintainability",
                "May increase change impact",
            ],
            how_to_fix: "Review the module dependencies",
            example: None,
        },
    }
}

/// Beginner-friendly explanation for an issue
pub struct IssueExplanation {
    /// What this issue means in simple terms
    pub what_it_means: &'static str,
    /// Why this is problematic
    pub why_its_bad: Vec<&'static str>,
    /// How to fix it
    pub how_to_fix: &'static str,
    /// Optional example
    pub example: Option<&'static str>,
}

/// Calculate hotspots from project metrics
pub fn calculate_hotspots(
    metrics: &ProjectMetrics,
    thresholds: &IssueThresholds,
    limit: usize,
) -> Vec<Hotspot> {
    let circular_deps = metrics.detect_circular_dependencies();
    calculate_hotspots_with_cycles(metrics, thresholds, limit, &circular_deps)
}

pub(super) fn calculate_hotspots_with_cycles(
    metrics: &ProjectMetrics,
    thresholds: &IssueThresholds,
    limit: usize,
    circular_deps: &[Vec<String>],
) -> Vec<Hotspot> {
    let graph = DependencyGraph::from_metrics(metrics);
    let cycle_modules: HashSet<_> = circular_deps
        .iter()
        .flatten()
        .map(|name| graph.resolve(name).unwrap_or_else(|| name.clone()))
        .collect();
    let report = analyze_project_balance_with_thresholds(metrics, thresholds);
    ranked(&graph, &report.issues, limit).map(|(priority, related)| {
        let module = priority.module;
        let issues = related.into_iter().map(|issue| HotspotIssue {
            severity: issue.severity.to_string(),
            issue_type: issue.issue_type.to_string(),
            description: issue.description.clone(),
        }).collect();
        Hotspot {
            score: priority.priority_score as u32,
            file_path: metrics.modules.get(&module).map(|m| m.path.display().to_string()),
            in_cycle: cycle_modules.contains(&module),
            module,
            issues,
            suggestion: "Confirm the shared reason for change and expected future changes; compare retaining the boundary, hiding knowledge, and moving related responsibilities. A cycle alone does not prescribe a refactoring.".into(),
        }
    }).collect()
}

fn ranked<'a>(
    graph: &'a DependencyGraph,
    issues: &'a [CouplingIssue],
    limit: usize,
) -> impl ExactSizeIterator<Item = (Priority, Vec<&'a CouplingIssue>)> {
    crate::design::planning::priorities(graph, &Default::default(), issues, &[])
        .into_iter()
        .take(limit)
        .map(|priority| {
            let related = issues
                .iter()
                .filter(|issue| {
                    graph.resolve(&issue.source).as_ref() == Some(&priority.module)
                        || graph.resolve(&issue.target).as_ref() == Some(&priority.module)
                })
                .collect();
            (priority, related)
        })
}

/// Generate hotspots output to writer.
pub fn generate_hotspots_output<W: Write>(
    metrics: &ProjectMetrics,
    thresholds: &IssueThresholds,
    limit: usize,
    verbose: bool,
    writer: &mut W,
) -> io::Result<()> {
    let japanese = thresholds.japanese;
    let graph = DependencyGraph::from_metrics(metrics);
    let report = analyze_project_balance_with_thresholds(metrics, thresholds);
    let hotspots = ranked(&graph, &report.issues, limit);
    if japanese {
        writeln!(
            writer,
            "変更前に確認するモジュール（{} 件）",
            hotspots.len()
        )?;
    } else {
        writeln!(writer, "Top {} Refactoring Targets", hotspots.len())?;
    }
    if hotspots.len() == 0 {
        return writeln!(
            writer,
            "{}",
            if japanese {
                "該当する候補はありません。解析範囲を確認してください。"
            } else {
                "No matching hotspots in the analyzed scope. Check coverage before drawing conclusions."
            }
        );
    }
    let edges = verbose.then(|| crate::design::assessment::edge_evidence(metrics, &graph));
    for (index, (priority, related)) in hotspots.enumerate() {
        let name = &priority.module;
        let score = priority.priority_score;
        let consumers = priority.affected_modules;
        // The default ranking has no context weights, plans or frozen modules.
        let finding_weight = score - consumers as f64;
        let count = priority.issue_count;
        if japanese {
            writeln!(writer, "\n#{} {name}（優先度 {score}）", index + 1)?;
            writeln!(
                writer,
                "  指摘 {count} 件（重みの合計 {finding_weight}）＋ 影響が及びうるモジュール {consumers} 件"
            )?;
        } else {
            writeln!(writer, "\n#{} {name} (Score: {score})", index + 1)?;
            writeln!(
                writer,
                "  {count} findings (weight {finding_weight}) + {consumers} reachable consumers"
            )?;
        }
        if let Some(module) = metrics.modules.get(name) {
            writeln!(writer, "  {}", module.path.display())?;
        }
        let mut groups = BTreeMap::new();
        for issue in related {
            let kind = if japanese {
                crate::report::issue_type_japanese(issue.issue_type).to_owned()
            } else {
                issue.issue_type.to_string()
            };
            groups
                .entry((Reverse(issue.severity), kind))
                .or_insert_with(Vec::new)
                .push(issue);
        }
        for ((Reverse(severity), kind), group) in groups {
            writeln!(
                writer,
                "  {} · {kind} × {}",
                super::severity_label(severity, japanese),
                group.len()
            )?;
            if !verbose {
                continue;
            }
            if group[0].issue_type == IssueType::HiddenCoupling {
                writeln!(
                    writer,
                    "    {}",
                    if japanese {
                        "Gitの同時変更回数／各ファイルの変更回数。直接の依存は未検出です。同じ要件による変更か確認してください。"
                    } else {
                        "Joint edits / changes per file. No direct dependency observed. Check whether the edits shared a requirement."
                    }
                )?;
                for issue in &group {
                    let peer = if issue.source == *name {
                        &issue.target
                    } else {
                        &issue.source
                    };
                    if let Some((joint, own, other)) = co_changes(metrics, name, peer) {
                        writeln!(writer, "    {name} {joint}/{own} · {peer} {joint}/{other}")?;
                    } else {
                        writeln!(writer, "    {name} ↔ {peer} · {}", issue.description)?;
                    }
                }
            } else {
                for issue in group.iter().take(3) {
                    writeln!(
                        writer,
                        "    {}",
                        if japanese {
                            super::issue_instance_description_japanese(issue)
                        } else {
                            issue.description.clone()
                        }
                    )?;
                }
                if group.len() > 3 {
                    writeln!(writer, "    … +{} (--json)", group.len() - 3)?;
                }
            }
        }
        if let Some(edges) = &edges {
            crate::design::output::write_measurements(edges, name, japanese, writer)?;
        }
        writeln!(writer, "  → --focus {name}")?;
    }
    Ok(())
}

/// Use Git's own file keys for both denominators. Never infer a total from
/// the symmetric ratio, which only contains the smaller denominator.
fn co_changes(metrics: &ProjectMetrics, name: &str, peer: &str) -> Option<(usize, usize, usize)> {
    let own = &metrics.modules.get(name)?.path;
    let other = &metrics.modules.get(peer)?.path;
    let mut matches = metrics
        .temporal_couplings
        .iter()
        .filter(|pair| pair.is_strong())
        .filter_map(|pair| {
            let (a, b) = if own.ends_with(&pair.file_a) && other.ends_with(&pair.file_b) {
                (&pair.file_a, &pair.file_b)
            } else if own.ends_with(&pair.file_b) && other.ends_with(&pair.file_a) {
                (&pair.file_b, &pair.file_a)
            } else {
                return None;
            };
            Some((
                pair.co_change_count,
                *metrics.file_changes.get(a)?,
                *metrics.file_changes.get(b)?,
            ))
        });
    let result = matches.next()?;
    matches.next().is_none().then_some(result)
}
