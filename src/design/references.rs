//! Choose the same direct observations and review prompts for CLI and Web.
use super::model::{EdgeEvidence, EndpointKind};
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct References<'a> {
    pub consumers: Group<'a>,
    pub providers: Group<'a>,
}

#[derive(Serialize)]
pub(crate) struct Group<'a> {
    pub total: usize,
    pub samples: Vec<Sample<'a>>,
}

#[derive(Serialize)]
pub(crate) struct Sample<'a> {
    pub edge: &'a EdgeEvidence,
    pub uncompensated: Option<f64>,
    pub en: &'static str,
    pub ja: &'static str,
}

pub(crate) fn references<'a>(edges: &'a [EdgeEvidence], module: &str) -> References<'a> {
    let (consumers, providers): (Vec<_>, Vec<_>) = edges
        .iter()
        .filter(|edge| {
            edge.source_kind == EndpointKind::Module
                && edge.target_kind == EndpointKind::Module
                && edge.source != edge.target
                && (edge.source == module || edge.target == module)
        })
        .partition(|edge| edge.target == module);
    References {
        consumers: group(consumers),
        providers: group(providers),
    }
}

fn group(mut observations: Vec<&EdgeEvidence>) -> Group<'_> {
    observations.sort_by(|a, b| {
        (a.observed_usage.as_deref() == Some("Import"))
            .cmp(&(b.observed_usage.as_deref() == Some("Import")))
            .then_with(|| a.balance.total_cmp(&b.balance))
            .then_with(|| b.strength.total_cmp(&a.strength))
            .then_with(|| {
                (
                    &a.source,
                    &a.target,
                    &a.file_path,
                    a.line,
                    &a.observed_usage,
                )
                    .cmp(&(
                        &b.source,
                        &b.target,
                        &b.file_path,
                        b.line,
                        &b.observed_usage,
                    ))
            })
    });
    Group {
        total: observations.len(),
        samples: observations.into_iter().take(3).map(sample).collect(),
    }
}

fn sample(edge: &EdgeEvidence) -> Sample<'_> {
    let alignment = (edge.strength - edge.distance).abs();
    let uncompensated = (edge.balance > alignment).then_some(alignment);
    let (en, ja) = if uncompensated.is_some() {
        (
            "What supports the assumption of low provider volatility?",
            "依存先が今後も安定していると判断できる根拠はありますか？",
        )
    } else if edge.profile.high_maintenance_effort {
        (
            "Does a requirement force both sides to change together?",
            "両方を一緒に変更する必要がある要件はありますか？",
        )
    } else if edge.profile.unstable {
        (
            "Can both sides change and ship together?",
            "両方を一緒に変更・リリースできますか？",
        )
    } else if edge.profile.high_change_cost {
        (
            "Can the provider preserve the contract across releases?",
            "依存先はリリースをまたいで契約を維持できますか？",
        )
    } else {
        (
            "Which changes does this nearby boundary keep local?",
            "この近い境界を設けることで、どの変更を局所化できますか？",
        )
    };
    Sample {
        edge,
        uncompensated,
        en,
        ja,
    }
}
