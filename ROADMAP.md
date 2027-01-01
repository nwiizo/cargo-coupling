# Decide which dependency deserves review

When preparing a refactor, a developer needs a short list of changes worth
investigating and a way to tell whether the analysis covered the affected code.

## v0.5.0

Expose the analyzer version through `cargo coupling --version`. Use the
subcommand help to move from a summary to hotspots and blind spots on the
same source tree. The version query must work outside a Cargo project.

## v0.5.1

Use the coupling measurements to decide what to check before editing a module.
This release combines the four planned steps into one review workflow.

| Question | Where to look |
| --- | --- |
| Which call sites explain the priority? | Follow a hotspot to the consumer and provider references in the CLI or **Plan a change**. Inspect strength, distance, provider volatility and balance at the same line. |
| What might this scope miss? | Use `--scope-diff` to find additional consumers, shared work and test candidates. Check files without a local test function. |
| Which design assumptions need review? | Compare directed dependencies against a Git reference and review declared `forbidden_dependencies` alongside retained decisions. |
| How often did these checks match past edits? | Use `--focus MODULE --backtest N` to compare the parent's consumers with the actual co-edits. Inspect misses and skips. |

The original analysis scope determines the grade. Wider paths, declarations
and replay results supply evidence for review. See the
[design guide](docs/design-analysis.md) for the assumptions behind each check.
