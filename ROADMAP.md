# Decide which dependency deserves review

When preparing a refactor, a developer needs a short list of changes worth
investigating and a way to tell whether the analysis covered the affected code.

## v0.5.0

Expose the analyzer version through `cargo coupling --version`. Use the
subcommand help to move from a summary to hotspots and blind spots on the
same source tree. The version query must work outside a Cargo project.

## Next

Link a hotspot to the concrete call sites and unobserved paths that could
change the recommendation. Compare a small package with the full workspace
and verify that unrelated files do not enter the package report. Keep score
changes separate from changes to the analyzed scope.
