//! Compare distinct internal dependencies independently of the issue thresholds.
use super::{
    context::ForbiddenDependency,
    graph::DependencyGraph,
    model::{DecisionReview, DependencyChange},
};
use std::collections::BTreeSet;

fn pairs(graph: &DependencyGraph) -> BTreeSet<(&str, &str)> {
    graph
        .outgoing
        .iter()
        .filter(|(source, _)| !graph.unresolved.contains(*source))
        .flat_map(|(source, targets)| {
            targets
                .iter()
                .filter(|target| !graph.unresolved.contains(*target))
                .map(move |target| (source.as_str(), target.as_str()))
        })
        .collect()
}

pub(super) fn changes(before: &DependencyGraph, after: &DependencyGraph) -> Vec<DependencyChange> {
    let before = pairs(before);
    let after = pairs(after);
    let mut changes = vec![];
    for (change, diff) in [
        ("added", after.difference(&before)),
        ("removed", before.difference(&after)),
    ] {
        changes.extend(diff.map(|&(source, target)| DependencyChange {
            change,
            source: source.into(),
            target: target.into(),
        }));
    }
    changes
}

pub(super) fn review(
    rules: &[ForbiddenDependency],
    graph: &DependencyGraph,
    incomplete: bool,
) -> Vec<DecisionReview> {
    if rules.is_empty() {
        return vec![];
    }
    let dependencies = pairs(graph);
    let selected = |pattern: &str| {
        graph
            .select(pattern)
            .into_iter()
            .filter(|name| !graph.unresolved.contains(name))
            .collect::<BTreeSet<_>>()
    };
    rules
        .iter()
        .map(|rule| {
            let sources = selected(&rule.source);
            let targets = selected(&rule.target);
            let mut pending_checks = vec![];
            for (selector, modules) in [(&rule.source, &sources), (&rule.target, &targets)] {
                if modules.is_empty() {
                    pending_checks.push(format!("No analyzed module matched '{selector}'."));
                }
            }
            if incomplete {
                pending_checks.push("Some sources or endpoints could not be analyzed.".into());
            }
            let triggered: Vec<_> = dependencies
                .iter()
                .filter(|(source, target)| sources.contains(*source) && targets.contains(*target))
                .map(|(source, target)| format!("{source} → {target}"))
                .collect();
            let status = if !triggered.is_empty() {
                "review"
            } else if !pending_checks.is_empty() {
                "unknown"
            } else {
                "retain"
            };
            DecisionReview {
                id: rule.id.clone(),
                reason: rule.reason.clone(),
                modules: sources.union(&targets).cloned().collect(),
                status: status.into(),
                triggered,
                pending_checks,
                evidence: vec![format!(
                    "Forbidden direct dependency: {} → {}",
                    rule.source, rule.target
                )],
                rejected_options: vec![],
            }
        })
        .collect()
}
