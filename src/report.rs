//! Text and Markdown report rendering for coupling analysis.
//!
//! This module translates balance scores, issue lists, volatility signals, and
//! blind-spot manifests into CLI-facing summaries and full reports.

use std::io::{self, Write};

use crate::balance::action::RefactoringAction;
use crate::balance::coupling::is_crate_root_facade;
use crate::balance::grade::{HealthGrade, ProjectBalanceReport};
use crate::balance::issue::CouplingIssue;
use crate::balance::issue_type::IssueType;
use crate::balance::project::analyze_project_balance_with_thresholds;
use crate::balance::score::{BalanceInterpretation, BalanceScore, IssueThresholds};
use crate::balance::severity::Severity;
use crate::manifest::AnalysisManifest;
use crate::metrics::dimensions::{Distance, IntegrationStrength};
use crate::metrics::project::ProjectMetrics;
use crate::volatility::TemporalCoupling;

const DEFAULT_STRONG_TEMPORAL_LIMIT: usize = 5;

// ===== Report Options =====

/// Options for the default human-readable text report.
#[derive(Debug, Clone, Copy, Default)]
pub struct TextReportOptions {
    /// Include the full structural blind-spot descriptions instead of a pointer.
    pub show_structural_blind_spots: bool,
    /// Include all temporal-coupling pairs instead of the concise default.
    pub show_all_temporal_couplings: bool,
}

// ===== Summary Report =====

/// Generate a summary report to the given writer
pub fn generate_summary<W: Write>(metrics: &ProjectMetrics, writer: &mut W) -> io::Result<()> {
    let manifest = default_manifest(metrics);
    generate_summary_with_thresholds(metrics, &IssueThresholds::default(), &manifest, writer)
}

/// Generate a summary report with custom thresholds
pub fn generate_summary_with_thresholds<W: Write>(
    metrics: &ProjectMetrics,
    thresholds: &IssueThresholds,
    manifest: &AnalysisManifest,
    writer: &mut W,
) -> io::Result<()> {
    generate_summary_with_options(metrics, thresholds, manifest, false, writer)
}

/// Generate a summary report with custom thresholds and blind-spot detail.
pub fn generate_summary_with_options<W: Write>(
    metrics: &ProjectMetrics,
    thresholds: &IssueThresholds,
    manifest: &AnalysisManifest,
    show_structural_blind_spots: bool,
    writer: &mut W,
) -> io::Result<()> {
    let report = analyze_project_balance_with_thresholds(metrics, thresholds);
    let dimension_stats = metrics.calculate_dimension_stats();
    let jp = thresholds.japanese;

    let project_name = metrics.workspace_name.as_deref().unwrap_or("project");

    if jp {
        writeln!(writer, "カップリング分析: {}", project_name)?;
        writeln!(writer, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━")?;
        writeln!(writer)?;
        writeln!(
            writer,
            "評価: {} | スコア: {:.2}/1.00 | モジュール数: {}",
            report.health_grade,
            report.average_score,
            metrics.module_count()
        )?;
        writeln!(writer, "理由: {}", report.grade_rationale.summary)?;
    } else {
        writeln!(writer, "Balanced Coupling Analysis: {}", project_name)?;
        writeln!(writer, "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━")?;
        writeln!(writer)?;
        writeln!(
            writer,
            "Grade: {} | Score: {:.2}/1.00 | Modules: {}",
            report.health_grade,
            report.average_score,
            metrics.module_count()
        )?;
        writeln!(writer, "Why this grade: {}", report.grade_rationale.summary)?;
    }
    writeln!(writer)?;

    // 3-Dimensional Analysis
    if !metrics.couplings.is_empty() {
        // Strength distribution
        let (intr_pct, func_pct, model_pct, contract_pct) = dimension_stats.strength_percentages();
        // Distance distribution
        let (same_pct, diff_pct, ext_pct) = dimension_stats.distance_percentages();
        // Volatility distribution
        let (low_pct, med_pct, high_pct) = dimension_stats.volatility_percentages();

        if jp {
            writeln!(writer, "3次元分析:")?;
            writeln!(
                writer,
                "  結合強度: Contract {:.0}% / Model {:.0}% / Functional {:.0}% / Intrusive {:.0}%",
                contract_pct, model_pct, func_pct, intr_pct
            )?;
            writeln!(
                writer,
                "           (トレイト)   (型)      (関数)        (内部アクセス)"
            )?;
            writeln!(
                writer,
                "  距離:     同一モジュール {:.0}% / 別モジュール {:.0}% / 外部 {:.0}%",
                same_pct, diff_pct, ext_pct
            )?;
            writeln!(
                writer,
                "  変更頻度: 低 {:.0}% / 中 {:.0}% / 高 {:.0}%",
                low_pct, med_pct, high_pct
            )?;
        } else {
            writeln!(writer, "3-Dimensional Analysis:")?;
            writeln!(
                writer,
                "  Strength:   Contract {:.0}% / Model {:.0}% / Functional {:.0}% / Intrusive {:.0}%",
                contract_pct, model_pct, func_pct, intr_pct
            )?;
            writeln!(
                writer,
                "  Distance:   Same {:.0}% / Different {:.0}% / External {:.0}%",
                same_pct, diff_pct, ext_pct
            )?;
            writeln!(
                writer,
                "  Volatility: Low {:.0}% / Medium {:.0}% / High {:.0}%",
                low_pct, med_pct, high_pct
            )?;
        }
        writeln!(writer)?;

        // Balance Classification
        if jp {
            writeln!(writer, "バランス状態:")?;
        } else {
            writeln!(writer, "Balance State:")?;
        }
        let bc = &dimension_stats.balance_counts;
        let total = dimension_stats.total();
        if bc.high_cohesion > 0 {
            if jp {
                writeln!(
                    writer,
                    "  ✅ 高凝集 (強い結合 + 近い距離): {} ({:.0}%) ← 理想的",
                    bc.high_cohesion,
                    bc.high_cohesion as f64 / total as f64 * 100.0
                )?;
            } else {
                writeln!(
                    writer,
                    "  ✅ High Cohesion (strong+close): {} ({:.0}%)",
                    bc.high_cohesion,
                    bc.high_cohesion as f64 / total as f64 * 100.0
                )?;
            }
        }
        if bc.loose_coupling > 0 {
            if jp {
                writeln!(
                    writer,
                    "  ✅ 疎結合 (弱い結合 + 遠い距離): {} ({:.0}%) ← 理想的",
                    bc.loose_coupling,
                    bc.loose_coupling as f64 / total as f64 * 100.0
                )?;
            } else {
                writeln!(
                    writer,
                    "  ✅ Loose Coupling (weak+far): {} ({:.0}%)",
                    bc.loose_coupling,
                    bc.loose_coupling as f64 / total as f64 * 100.0
                )?;
            }
        }
        if bc.acceptable > 0 {
            if jp {
                writeln!(
                    writer,
                    "  🤔 許容可能 (強く遠い、または弱く近い結合で変動性が低〜中): {} ({:.0}%)",
                    bc.acceptable,
                    bc.acceptable as f64 / total as f64 * 100.0
                )?;
            } else {
                writeln!(
                    writer,
                    "  🤔 Acceptable (strong+far or weak+close, low/medium volatility): {} ({:.0}%)",
                    bc.acceptable,
                    bc.acceptable as f64 / total as f64 * 100.0
                )?;
            }
        }
        if bc.pain > 0 {
            if jp {
                writeln!(
                    writer,
                    "  ❌ ペインゾーン (強い結合 + 遠い距離 + 頻繁に変更): {} ({:.0}%)",
                    bc.pain,
                    bc.pain as f64 / total as f64 * 100.0
                )?;
            } else {
                writeln!(
                    writer,
                    "  ❌ Pain Zone (strong+far+volatile): {} ({:.0}%)",
                    bc.pain,
                    bc.pain as f64 / total as f64 * 100.0
                )?;
            }
        }
        if bc.local_complexity > 0 {
            if jp {
                writeln!(
                    writer,
                    "  🔍 局所的複雑性 (弱い結合 + 近い距離 + 頻繁に変更): {} ({:.0}%)",
                    bc.local_complexity,
                    bc.local_complexity as f64 / total as f64 * 100.0
                )?;
            } else {
                writeln!(
                    writer,
                    "  🔍 Local Complexity (weak+close+volatile): {} ({:.0}%)",
                    bc.local_complexity,
                    bc.local_complexity as f64 / total as f64 * 100.0
                )?;
            }
        }
        writeln!(writer)?;
    }

    // Issue breakdown
    let critical = *report
        .issues_by_severity
        .get(&Severity::Critical)
        .unwrap_or(&0);
    let high = *report.issues_by_severity.get(&Severity::High).unwrap_or(&0);
    let medium = *report
        .issues_by_severity
        .get(&Severity::Medium)
        .unwrap_or(&0);
    let low = *report.issues_by_severity.get(&Severity::Low).unwrap_or(&0);

    if critical > 0 || high > 0 || medium > 0 || low > 0 {
        if jp {
            writeln!(writer, "検出された問題:")?;
            if critical > 0 {
                writeln!(writer, "  🔴 緊急: {} 件 (すぐに修正が必要)", critical)?;
            }
            if high > 0 {
                writeln!(writer, "  🟠 高: {} 件 (早めに対処)", high)?;
            }
            if medium > 0 {
                writeln!(writer, "  🟡 中: {} 件", medium)?;
            }
            if low > 0 {
                writeln!(writer, "  ⚪ 低: {} 件", low)?;
            }
        } else {
            writeln!(writer, "Detected Issues:")?;
            if critical > 0 {
                writeln!(writer, "  🔴 Critical: {} (must fix)", critical)?;
            }
            if high > 0 {
                writeln!(writer, "  🟠 High: {} (should fix)", high)?;
            }
            if medium > 0 {
                writeln!(writer, "  🟡 Medium: {}", medium)?;
            }
            if low > 0 {
                writeln!(writer, "  ⚪ Low: {}", low)?;
            }
        }
        writeln!(writer)?;
    } else if thresholds.strict_mode {
        if jp {
            writeln!(writer, "検出された問題: なし (--all で低優先度も表示)\n")?;
        } else {
            writeln!(
                writer,
                "Detected Issues: None (use --all to see Low severity)\n"
            )?;
        }
    }

    // Top priority if any
    if !report.top_priorities.is_empty() {
        if jp {
            writeln!(writer, "優先的に対処すべき問題:")?;
            for issue in report.top_priorities.iter().take(3) {
                let issue_jp = issue_type_japanese(issue.issue_type);
                writeln!(writer, "  - {} | {}", issue_jp, issue.source)?;
                writeln!(
                    writer,
                    "    → {}",
                    refactoring_action_japanese(&issue.refactoring)
                )?;
            }
        } else {
            writeln!(writer, "Top Priorities:")?;
            for issue in report.top_priorities.iter().take(3) {
                writeln!(
                    writer,
                    "  - [{}] {} → {}",
                    issue.severity, issue.source, issue.target
                )?;
            }
        }
        writeln!(writer)?;
    }

    // Rust Design Quality (newtype usage)
    let newtype_count = metrics.total_newtype_count();
    let type_count = metrics.total_type_count();
    if type_count > 0 {
        let newtype_ratio = metrics.newtype_ratio() * 100.0;
        if jp {
            let quality = if newtype_ratio >= 20.0 {
                "✅ 良好"
            } else if newtype_ratio >= 10.0 {
                "🤔 増やすことを検討"
            } else {
                "⚠️ 少ない"
            };
            writeln!(
                writer,
                "Rustパターン: newtype使用率 {}/{} ({:.0}%) - {}",
                newtype_count, type_count, newtype_ratio, quality
            )?;
        } else {
            let quality = if newtype_ratio >= 20.0 {
                "✅ Good"
            } else if newtype_ratio >= 10.0 {
                "🤔 Consider more"
            } else {
                "⚠️ Low usage"
            };
            writeln!(
                writer,
                "Rust Patterns: Newtype usage: {}/{} ({:.0}%) - {}",
                newtype_count, type_count, newtype_ratio, quality
            )?;
        }
        writeln!(writer)?;
    }

    // Circular dependencies
    let circular = metrics.circular_dependency_summary();
    if circular.total_cycles > 0 {
        if jp {
            writeln!(
                writer,
                "⚠️ 循環依存: {} 個の代表経路 ({} モジュール)",
                circular.total_cycles, circular.affected_modules
            )?;
        } else {
            writeln!(
                writer,
                "⚠️ Circular Dependencies: {} representative paths ({} modules)",
                circular.total_cycles, circular.affected_modules
            )?;
        }
    }

    // Design decision guide (Japanese only, for educational purposes)
    if jp {
        writeln!(writer)?;
        writeln!(writer, "設計判断ガイド (Khononov):")?;
        writeln!(writer, "  ✅ 強い結合 + 近い距離 → 高凝集 (理想的)")?;
        writeln!(writer, "  ✅ 弱い結合 + 遠い距離 → 疎結合 (理想的)")?;
        writeln!(
            writer,
            "  🤔 強く遠い、または弱く近い結合 + 変動性が低〜中 → 許容可能"
        )?;
        writeln!(
            writer,
            "  🔍 弱い結合 + 近い距離 + 頻繁に変更 → 責務を分ける余地を確認"
        )?;
        writeln!(
            writer,
            "  ❌ 強い結合 + 遠い距離 + 頻繁に変更 → 変更の波及範囲を確認"
        )?;
    }

    write_manifest_summary(manifest, jp, show_structural_blind_spots, writer)?;

    Ok(())
}

// ===== Localization Helpers =====

/// Get Japanese translation for issue type
pub(crate) fn issue_type_japanese(issue_type: IssueType) -> &'static str {
    use IssueType;
    match issue_type {
        IssueType::GlobalComplexity => "グローバル複雑性 (遠距離への強い依存)",
        IssueType::CascadingChangeRisk => "変更波及リスク (頻繁に変わるものへの依存)",
        IssueType::InappropriateIntimacy => "不適切な親密さ (内部実装への依存)",
        IssueType::HighEfferentCoupling => "出力依存過多 (多くのモジュールに依存)",
        IssueType::HighAfferentCoupling => "入力依存過多 (多くのモジュールから依存される)",
        IssueType::UnnecessaryAbstraction => "過剰な抽象化",
        IssueType::CircularDependency => "循環依存",
        IssueType::HiddenCoupling => "隠れた結合 (共変更のみで発見)",
        IssueType::AccidentalVolatility => "偶発的な変更頻度",
        IssueType::ScatteredExternalCoupling => "外部クレート結合の分散",
        IssueType::ShallowModule => "浅いモジュール",
        IssueType::PassThroughMethod => "パススルーメソッド",
        IssueType::HighCognitiveLoad => "高認知負荷",
        IssueType::GodModule => "神モジュール (責務が多すぎる)",
        IssueType::PublicFieldExposure => "公開フィールド (getterを検討)",
        IssueType::PrimitiveObsession => "プリミティブ過多 (newtypeを検討)",
    }
}

/// Get Japanese translation for refactoring action
fn refactoring_action_japanese(action: &RefactoringAction) -> String {
    use RefactoringAction;
    match action {
        RefactoringAction::IntroduceTrait { suggested_name, .. } => {
            format!(
                "変わりやすい内部知識を隠せるなら、トレイト `{}` を検討する",
                suggested_name
            )
        }
        RefactoringAction::MoveCloser { target_location } => {
            format!(
                "同じ理由で変更する責務なら、`{}` への移動を検討する",
                target_location
            )
        }
        RefactoringAction::ExtractAdapter { adapter_name, .. } => {
            format!(
                "内部知識の伝播を抑えられるなら、アダプタ `{}` を検討する",
                adapter_name
            )
        }
        RefactoringAction::SplitModule { suggested_modules } => {
            format!(
                "独立して変更する責務なら分割を検討する: {}",
                suggested_modules.join(", ")
            )
        }
        RefactoringAction::SimplifyAbstraction { .. } => {
            "境界が守る必要のある動作を確認してから簡素化を検討する".to_string()
        }
        RefactoringAction::BreakCycle {
            suggested_direction,
        } => {
            format!(
                "循環が独立した変更を妨げるなら検討する: {}",
                suggested_direction
            )
        }
        RefactoringAction::StabilizeInterface { interface_name } => {
            format!(
                "不安定な内部詳細を隠せるなら、インターフェース `{}` を検討する",
                interface_name
            )
        }
        RefactoringAction::General { action } => {
            if action.starts_with("Introduce a `") && action.contains("` facade/wrapper module") {
                let facade = action.split('`').nth(1).unwrap_or("facade");
                format!("`{}` モジュールを導入し、直接利用をそこに集約する", facade)
            } else if action
                == "Confirm a shared change requirement before choosing a shared abstraction or retaining separate implementations"
            {
                "同じ要件で変更する必要があるか確認し、共通化と別実装の維持を比較する".to_string()
            } else {
                action.clone()
            }
        }
        RefactoringAction::AddGetters { .. } => {
            "公開フィールドが意図しない内部知識を伝えていないか確認する".to_string()
        }
        RefactoringAction::IntroduceNewtype {
            suggested_name,
            wrapped_type,
        } => {
            format!(
                "不変条件を型で守れるなら、newtype `struct {}({})` を検討する",
                suggested_name, wrapped_type
            )
        }
    }
}

fn issue_instance_description_japanese(issue: &CouplingIssue) -> String {
    use IssueType;
    match issue.issue_type {
        IssueType::HiddenCoupling => {
            "明示的なコード依存はありませんが、ファイルが頻繁に一緒に変更されています。暗黙の知識や不足した抽象化を示している可能性があります。"
                .to_string()
        }
        IssueType::AccidentalVolatility => {
            "安定しているはずのサブドメインが頻繁に変更されています。本質的な業務変化ではなく、設計や所有権の問題によるチャーンの可能性があります。"
                .to_string()
        }
        IssueType::ScatteredExternalCoupling => {
            format!(
                "{} は複数の内部モジュールから直接使われています。サードパーティ更新時のリスクがコードベース全体に広がっています。",
                issue.target
            )
        }
        _ => issue.description.clone(),
    }
}

// ===== Full Markdown Report =====

/// Generate a full Markdown report with refactoring suggestions
pub fn generate_report<W: Write>(metrics: &ProjectMetrics, writer: &mut W) -> io::Result<()> {
    let manifest = default_manifest(metrics);
    generate_report_with_thresholds(metrics, &IssueThresholds::default(), &manifest, writer)
}

/// Generate a full Markdown report with custom thresholds
pub fn generate_report_with_thresholds<W: Write>(
    metrics: &ProjectMetrics,
    thresholds: &IssueThresholds,
    manifest: &AnalysisManifest,
    writer: &mut W,
) -> io::Result<()> {
    generate_report_with_options(
        metrics,
        thresholds,
        manifest,
        TextReportOptions::default(),
        writer,
    )
}

/// Generate a full Markdown report with custom thresholds and text options.
pub fn generate_report_with_options<W: Write>(
    metrics: &ProjectMetrics,
    thresholds: &IssueThresholds,
    manifest: &AnalysisManifest,
    options: TextReportOptions,
    writer: &mut W,
) -> io::Result<()> {
    let report = analyze_project_balance_with_thresholds(metrics, thresholds);

    writeln!(writer, "# Coupling Analysis Report\n")?;

    // Executive Summary
    let jp = thresholds.japanese;
    write_executive_summary(metrics, &report, jp, writer)?;

    // Refactoring Priorities (if any issues)
    if !report.issues.is_empty() {
        write_refactoring_priorities(&report, jp, writer)?;
    }

    // Detailed Issues by Type
    write_issues_by_type(&report, jp, writer)?;

    // Coupling details
    write_coupling_section(metrics, writer)?;

    // Module analysis
    write_module_section(metrics, writer)?;

    // Volatility section
    write_volatility_section(metrics, writer)?;

    // Temporal coupling section
    write_temporal_coupling_section(metrics, options.show_all_temporal_couplings, writer)?;

    // Circular dependency section
    write_circular_dependencies_section(metrics, writer)?;

    // Best practices
    write_best_practices(writer)?;

    // Declared analysis blind spots
    write_manifest_section(
        manifest,
        jp,
        options.show_structural_blind_spots,
        ManifestFormat::Markdown,
        writer,
    )?;

    Ok(())
}

fn write_executive_summary<W: Write>(
    metrics: &ProjectMetrics,
    report: &ProjectBalanceReport,
    japanese: bool,
    writer: &mut W,
) -> io::Result<()> {
    writeln!(writer, "## Executive Summary\n")?;

    // Health Grade with emoji
    let grade_emoji = match report.health_grade {
        HealthGrade::S => "⚠️",
        HealthGrade::A => "🟢",
        HealthGrade::B => "🟢",
        HealthGrade::C => "🟡",
        HealthGrade::D => "🟠",
        HealthGrade::F => "🔴",
    };

    writeln!(
        writer,
        "**Health Grade**: {} {}\n",
        grade_emoji, report.health_grade
    )?;
    if japanese {
        writeln!(
            writer,
            "**このグレードの理由**: {}\n",
            report.grade_rationale.summary
        )?;
    } else {
        writeln!(
            writer,
            "**Why this grade**: {}\n",
            report.grade_rationale.summary
        )?;
    }

    writeln!(writer, "| Metric | Value |")?;
    writeln!(writer, "|--------|-------|")?;
    writeln!(writer, "| Files Analyzed | {} |", metrics.total_files)?;
    writeln!(writer, "| Total Modules | {} |", metrics.module_count())?;
    writeln!(writer, "| Total Couplings | {} |", report.total_couplings)?;
    writeln!(
        writer,
        "| Balance Score | {:.2}/1.00 |",
        report.average_score
    )?;
    writeln!(
        writer,
        "| Balanced | {} ({:.0}%) |",
        report.balanced_count,
        if report.total_couplings > 0 {
            (report.balanced_count as f64 / report.total_couplings as f64) * 100.0
        } else {
            100.0
        }
    )?;
    // This headline count mirrors `report.issues`/JSON `issues`; balance buckets
    // such as Pain Zone are separate coupling classifications, not surfaced issues.
    writeln!(writer, "| Issues Surfaced | {} |", report.issues.len())?;
    writeln!(writer)?;

    // Issue counts
    let critical = *report
        .issues_by_severity
        .get(&Severity::Critical)
        .unwrap_or(&0);
    let high = *report.issues_by_severity.get(&Severity::High).unwrap_or(&0);
    let medium = *report
        .issues_by_severity
        .get(&Severity::Medium)
        .unwrap_or(&0);
    let low = *report.issues_by_severity.get(&Severity::Low).unwrap_or(&0);

    if critical > 0 || high > 0 {
        writeln!(writer, "**⚠️ Action Required**\n")?;
        if critical > 0 {
            writeln!(
                writer,
                "- 🔴 **{} Critical** issues must be fixed immediately",
                critical
            )?;
        }
        if high > 0 {
            writeln!(
                writer,
                "- 🟠 **{} High** priority issues should be addressed soon",
                high
            )?;
        }
        if medium > 0 {
            writeln!(writer, "- 🟡 {} Medium priority issues to review", medium)?;
        }
        if low > 0 {
            writeln!(writer, "- {} Low priority suggestions", low)?;
        }
        writeln!(writer)?;
    } else if medium > 0 {
        writeln!(
            writer,
            "**ℹ️ Review Suggested**: {} issues to consider.\n",
            medium + low
        )?;
    } else {
        writeln!(
            writer,
            "**✅ Good Health**: No significant coupling issues detected.\n"
        )?;
    }

    Ok(())
}

fn write_refactoring_priorities<W: Write>(
    report: &ProjectBalanceReport,
    japanese: bool,
    writer: &mut W,
) -> io::Result<()> {
    writeln!(writer, "## 🔧 Refactoring Priorities\n")?;

    // Show top 5 priority issues with concrete actions
    writeln!(writer, "### Immediate Actions\n")?;

    // Deduplicate by (type, source, target): several couplings between the same
    // module pair otherwise fill the list with identical "Immediate Actions".
    let mut seen_priorities = std::collections::HashSet::new();
    let priority_issues: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.severity >= Severity::Medium)
        .filter(|i| seen_priorities.insert((i.issue_type, i.source.clone(), i.target.clone())))
        .take(5)
        .collect();

    if priority_issues.is_empty() {
        writeln!(writer, "No immediate refactoring actions required.\n")?;
        return Ok(());
    }

    for (i, issue) in priority_issues.iter().enumerate() {
        let severity_icon = match issue.severity {
            Severity::Critical => "🔴",
            Severity::High => "🟠",
            Severity::Medium => "🟡",
            Severity::Low => "⚪",
        };

        writeln!(
            writer,
            "**{}. {} `{}` → `{}`**\n",
            i + 1,
            severity_icon,
            issue.source,
            issue.target
        )?;

        let issue_label = if japanese {
            issue_type_japanese(issue.issue_type).to_string()
        } else {
            issue.issue_type.to_string()
        };
        let issue_description = if japanese {
            issue_instance_description_japanese(issue)
        } else {
            issue.description.clone()
        };
        writeln!(
            writer,
            "- **Issue**: {} - {}",
            issue_label, issue_description
        )?;
        if japanese {
            writeln!(
                writer,
                "- **Why**: {}",
                issue.issue_type.description_japanese()
            )?;
            writeln!(
                writer,
                "- **Action**: {}",
                refactoring_action_japanese(&issue.refactoring)
            )?;
        } else {
            writeln!(writer, "- **Why**: {}", issue.issue_type.description())?;
            writeln!(writer, "- **Action**: {}", issue.refactoring)?;
        }
        writeln!(writer, "- **Balance Score**: {:.2}\n", issue.balance_score)?;
    }

    Ok(())
}

/// Whether an issue is driven by volatility/churn (may settle) rather than structure.
fn issue_is_volatility_driven(issue: &CouplingIssue) -> bool {
    match issue.issue_type {
        IssueType::AccidentalVolatility => true,
        IssueType::CascadingChangeRisk => issue.description.contains("accidental volatility"),
        _ => false,
    }
}

/// Triage surfaced issues by nature: structural (act now) vs volatility-driven
/// (may settle). Expected-by-design patterns are downgraded elsewhere and omitted.
fn write_issue_triage<W: Write>(
    report: &ProjectBalanceReport,
    japanese: bool,
    writer: &mut W,
) -> io::Result<()> {
    let (volatility, structural): (Vec<_>, Vec<_>) = report
        .issues
        .iter()
        .partition(|i| issue_is_volatility_driven(i));

    let label = |i: &CouplingIssue| -> String {
        let name = if japanese {
            issue_type_japanese(i.issue_type)
        } else {
            // IssueType Display is English.
            return format!("**{}** `{}` → `{}`", i.issue_type, i.source, i.target);
        };
        format!("**{}** `{}` → `{}`", name, i.source, i.target)
    };

    if japanese {
        writeln!(writer, "## 課題のトリアージ\n")?;
        writeln!(
            writer,
            "### 構造的な課題 — 今すぐ対応 ({} 件)\n",
            structural.len()
        )?;
        for i in &structural {
            writeln!(writer, "- {}", label(i))?;
        }
        writeln!(
            writer,
            "\n### 変更頻度由来 — 落ち着く可能性あり ({} 件)\n",
            volatility.len()
        )?;
        for i in &volatility {
            writeln!(writer, "- {}", label(i))?;
        }
        writeln!(
            writer,
            "\n> エントリポイントの広い依存や安定した中心モジュールなど、設計上想定される項目は重大度を下げて一覧から除外しています。\n"
        )?;
    } else {
        writeln!(writer, "## Issue Triage\n")?;
        writeln!(writer, "### Structural — act now ({})\n", structural.len())?;
        for i in &structural {
            writeln!(writer, "- {}", label(i))?;
        }
        writeln!(
            writer,
            "\n### Volatility-driven — may settle ({})\n",
            volatility.len()
        )?;
        for i in &volatility {
            writeln!(writer, "- {}", label(i))?;
        }
        writeln!(
            writer,
            "\n> Expected-by-design patterns (entrypoint fan-out, stable central abstractions) are downgraded and omitted here.\n"
        )?;
    }

    Ok(())
}

fn write_issues_by_type<W: Write>(
    report: &ProjectBalanceReport,
    japanese: bool,
    writer: &mut W,
) -> io::Result<()> {
    if report.issues.is_empty() {
        return Ok(());
    }

    write_issue_triage(report, japanese, writer)?;

    writeln!(writer, "## Issues by Category\n")?;

    let grouped = report.issues_grouped_by_type();

    // Order by severity of issues in each group
    let mut issue_types: Vec<_> = grouped.keys().collect();
    issue_types.sort_by(|a, b| {
        let a_max = grouped
            .get(a)
            .and_then(|v| v.iter().map(|i| i.severity).max());
        let b_max = grouped
            .get(b)
            .and_then(|v| v.iter().map(|i| i.severity).max());
        b_max
            .cmp(&a_max)
            .then_with(|| a.to_string().cmp(&b.to_string()))
    });

    for issue_type in issue_types {
        if let Some(issues) = grouped.get(issue_type) {
            let count = issues.len();

            let issue_label = if japanese {
                issue_type_japanese(*issue_type)
            } else {
                ""
            };
            if japanese {
                writeln!(writer, "### {} ({} 件)\n", issue_label, count)?;
                writeln!(writer, "> {}\n", issue_type.description_japanese())?;
            } else {
                writeln!(writer, "### {} ({} instances)\n", issue_type, count)?;
                writeln!(writer, "> {}\n", issue_type.description())?;
            }

            // Show up to 5 examples
            writeln!(writer, "| Severity | Source | Target | Action |")?;
            writeln!(writer, "|----------|--------|--------|--------|")?;

            for issue in issues.iter().take(5) {
                let action_short = if japanese {
                    refactoring_action_japanese(&issue.refactoring)
                } else {
                    issue.refactoring.to_string()
                };
                let action_truncated = truncate_chars(&action_short, 40);
                writeln!(
                    writer,
                    "| {} | `{}` | `{}` | {} |",
                    issue.severity,
                    truncate_path(&issue.source, 25),
                    truncate_path(&issue.target, 25),
                    action_truncated
                )?;
            }

            if count > 5 {
                writeln!(writer, "\n*...and {} more instances*", count - 5)?;
            }
            writeln!(writer)?;
        }
    }

    Ok(())
}

fn write_coupling_section<W: Write>(metrics: &ProjectMetrics, writer: &mut W) -> io::Result<()> {
    if metrics.couplings.is_empty() {
        return Ok(());
    }

    writeln!(writer, "## Coupling Distribution\n")?;

    // Strength distribution
    writeln!(writer, "### By Integration Strength\n")?;
    writeln!(writer, "| Strength | Count | % | Description |")?;
    writeln!(writer, "|----------|-------|---|-------------|")?;

    let total = metrics.couplings.len() as f64;
    for (strength, label, desc) in [
        (
            IntegrationStrength::Contract,
            "Contract",
            "Depends on traits/interfaces only",
        ),
        (
            IntegrationStrength::Model,
            "Model",
            "Uses data types/structs",
        ),
        (
            IntegrationStrength::Functional,
            "Functional",
            "Calls specific functions",
        ),
        (
            IntegrationStrength::Intrusive,
            "Intrusive",
            "Accesses internal details",
        ),
    ] {
        let count = metrics
            .couplings
            .iter()
            .filter(|c| c.strength == strength)
            .count();
        let pct = (count as f64 / total) * 100.0;
        writeln!(writer, "| {} | {} | {:.0}% | {} |", label, count, pct, desc)?;
    }
    writeln!(writer)?;

    // Distance distribution
    writeln!(writer, "### By Distance\n")?;
    writeln!(writer, "| Distance | Count | % |")?;
    writeln!(writer, "|----------|-------|---|")?;

    for (distance, label) in [
        (Distance::SameModule, "Same Module (close)"),
        (Distance::DifferentModule, "Different Module"),
        (Distance::DifferentCrate, "External Crate (far)"),
    ] {
        let count = metrics
            .couplings
            .iter()
            .filter(|c| c.distance == distance)
            .count();
        let pct = (count as f64 / total) * 100.0;
        writeln!(writer, "| {} | {} | {:.0}% |", label, count, pct)?;
    }
    writeln!(writer)?;

    // Use the same provider volatility as the project score and Web graph.
    let module_index =
        crate::metrics::target::ModuleIndex::new(&metrics.modules, &metrics.workspace_members);
    let internal_couplings: Vec<_> = metrics
        .couplings
        .iter()
        .filter(|c| c.distance != Distance::DifferentCrate)
        .map(|edge| module_index.effective_coupling(edge))
        .collect();

    if !internal_couplings.is_empty() {
        let internal_total = internal_couplings.len() as f64;
        writeln!(writer, "### By Volatility (Internal Couplings)\n")?;
        writeln!(writer, "| Volatility | Count | % | Impact on Balance |")?;
        writeln!(writer, "|------------|-------|---|-------------------|")?;

        for (volatility, label, impact) in [
            (
                crate::volatility::Volatility::Low,
                "Low (rarely changes)",
                "No penalty",
            ),
            (
                crate::volatility::Volatility::Medium,
                "Medium (sometimes changes)",
                "Moderate penalty",
            ),
            (
                crate::volatility::Volatility::High,
                "High (frequently changes)",
                "Significant penalty",
            ),
        ] {
            let count = internal_couplings
                .iter()
                .filter(|c| c.volatility == volatility)
                .count();
            let pct = (count as f64 / internal_total) * 100.0;
            writeln!(
                writer,
                "| {} | {} | {:.0}% | {} |",
                label, count, pct, impact
            )?;
        }
        writeln!(writer)?;
    }

    // Worst balanced couplings
    writeln!(writer, "### Worst Balanced Couplings\n")?;

    // External (DifferentCrate) couplings are outside our control and are excluded
    // from issue detection everywhere else; the crate-root re-export facade is a
    // stable Contract. Exclude both, and keep the worst record for each
    // (source, target) pair, so repeated use sites cannot hide a more severe
    // coupling merely because they were encountered later.
    let mut worst_by_pair = std::collections::BTreeMap::new();
    for coupling in internal_couplings
        .iter()
        .filter(|c| !is_crate_root_facade(&c.target))
    {
        let score = BalanceScore::calculate(coupling);
        let key = (coupling.source.as_str(), coupling.target.as_str());
        match worst_by_pair.entry(key) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert((coupling, score));
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let (selected, selected_score) = entry.get();
                if score.score.total_cmp(&selected_score.score).is_lt()
                    || (score.score.total_cmp(&selected_score.score).is_eq()
                        && coupling_dimension_tie_order(coupling)
                            < coupling_dimension_tie_order(selected))
                {
                    entry.insert((coupling, score));
                }
            }
        }
    }
    let mut couplings_with_scores: Vec<_> = worst_by_pair.into_values().collect();

    couplings_with_scores.sort_by(|a, b| {
        a.1.score
            .partial_cmp(&b.1.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.source.cmp(&b.0.source))
            .then_with(|| a.0.target.cmp(&b.0.target))
    });

    writeln!(
        writer,
        "| Source | Target | Strength | Distance | Volatility | Score | Status |"
    )?;
    writeln!(
        writer,
        "|--------|--------|----------|----------|------------|-------|--------|"
    )?;

    for (coupling, score) in couplings_with_scores.iter().take(15) {
        let strength_str = match coupling.strength {
            IntegrationStrength::Contract => "Contract",
            IntegrationStrength::Model => "Model",
            IntegrationStrength::Functional => "Functional",
            IntegrationStrength::Intrusive => "Intrusive",
        };
        let distance_str = match coupling.distance {
            Distance::SameFunction => "Same Fn",
            Distance::SameModule => "Same Mod",
            Distance::DifferentModule => "Diff Mod",
            Distance::DifferentCrate => "External",
        };
        let volatility_str = match coupling.volatility {
            crate::volatility::Volatility::Low => "Low",
            crate::volatility::Volatility::Medium => "Med",
            crate::volatility::Volatility::High => "High",
        };
        let status = match score.interpretation {
            BalanceInterpretation::Balanced => "✅ Balanced",
            BalanceInterpretation::Acceptable => "✅ OK",
            BalanceInterpretation::NeedsReview => "🟡 Review",
            BalanceInterpretation::NeedsRefactoring => "🟠 Refactor",
            BalanceInterpretation::Critical => "🔴 Critical",
        };

        writeln!(
            writer,
            "| `{}` | `{}` | {} | {} | {} | {:.2} | {} |",
            truncate_path(&coupling.source, 20),
            truncate_path(&coupling.target, 20),
            strength_str,
            distance_str,
            volatility_str,
            score.score,
            status
        )?;
    }

    if couplings_with_scores.len() > 15 {
        writeln!(
            writer,
            "\n*Showing 15 of {} couplings*",
            couplings_with_scores.len()
        )?;
    }
    writeln!(writer)?;

    Ok(())
}

fn coupling_dimension_tie_order(
    coupling: &crate::metrics::coupling::CouplingMetrics,
) -> (u8, u8, u8) {
    let strength = match coupling.strength {
        IntegrationStrength::Intrusive => 0,
        IntegrationStrength::Functional => 1,
        IntegrationStrength::Model => 2,
        IntegrationStrength::Contract => 3,
    };
    let distance = match coupling.distance {
        Distance::DifferentCrate => 0,
        Distance::DifferentModule => 1,
        Distance::SameModule => 2,
        Distance::SameFunction => 3,
    };
    let volatility = match coupling.volatility {
        crate::volatility::Volatility::High => 0,
        crate::volatility::Volatility::Medium => 1,
        crate::volatility::Volatility::Low => 2,
    };
    (strength, distance, volatility)
}

fn write_module_section<W: Write>(metrics: &ProjectMetrics, writer: &mut W) -> io::Result<()> {
    if metrics.modules.is_empty() {
        return Ok(());
    }

    writeln!(writer, "## Module Statistics\n")?;

    let show_subdomain = metrics
        .modules
        .values()
        .any(|module| module.subdomain.is_some());
    if show_subdomain {
        writeln!(
            writer,
            "| Module | Subdomain | Trait Impl | Inherent Impl | Internal Deps | External Deps |"
        )?;
        writeln!(
            writer,
            "|--------|-----------|------------|---------------|---------------|---------------|"
        )?;
    } else {
        writeln!(
            writer,
            "| Module | Trait Impl | Inherent Impl | Internal Deps | External Deps |"
        )?;
        writeln!(
            writer,
            "|--------|------------|---------------|---------------|---------------|"
        )?;
    }

    let mut modules: Vec<_> = metrics.modules.iter().collect();
    modules.sort_by(|a, b| {
        let a_deps = a.1.internal_deps.len() + a.1.external_deps.len();
        let b_deps = b.1.internal_deps.len() + b.1.external_deps.len();
        b_deps.cmp(&a_deps).then_with(|| a.0.cmp(b.0))
    });

    for (name, module) in modules.iter().take(20) {
        if show_subdomain {
            writeln!(
                writer,
                "| `{}` | {} | {} | {} | {} | {} |",
                truncate_path(name, 30),
                module
                    .subdomain
                    .map(|subdomain| subdomain.to_string())
                    .unwrap_or_else(|| "-".to_string()),
                module.trait_impl_count,
                module.inherent_impl_count,
                module.internal_deps.len(),
                module.external_deps.len()
            )?;
        } else {
            writeln!(
                writer,
                "| `{}` | {} | {} | {} | {} |",
                truncate_path(name, 30),
                module.trait_impl_count,
                module.inherent_impl_count,
                module.internal_deps.len(),
                module.external_deps.len()
            )?;
        }
    }

    if modules.len() > 20 {
        writeln!(writer, "\n*Showing top 20 of {} modules*", modules.len())?;
    }
    writeln!(writer)?;

    Ok(())
}

fn write_volatility_section<W: Write>(metrics: &ProjectMetrics, writer: &mut W) -> io::Result<()> {
    writeln!(writer, "## Volatility Analysis\n")?;

    if metrics.file_changes.is_empty() {
        writeln!(
            writer,
            "*No file-change counts are available for this analysis window. See the analysis manifest for Git coverage.*\n"
        )?;
        return Ok(());
    }

    let mut high_vol: Vec<_> = metrics
        .file_changes
        .iter()
        .filter(|&(_, count)| *count > 10)
        .collect();

    high_vol.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));

    if high_vol.is_empty() {
        writeln!(
            writer,
            "No high volatility files detected (threshold: >10 changes).\n"
        )?;
    } else {
        writeln!(writer, "### High Volatility Files\n")?;
        writeln!(
            writer,
            "⚠️ Strong coupling to these files increases cascading change risk.\n"
        )?;
        writeln!(writer, "| File | Changes |")?;
        writeln!(writer, "|------|---------|")?;
        for (file, count) in high_vol.iter().take(10) {
            writeln!(writer, "| `{}` | {} |", file, count)?;
        }
        writeln!(writer)?;
    }

    Ok(())
}

fn write_temporal_coupling_section<W: Write>(
    metrics: &ProjectMetrics,
    show_all: bool,
    writer: &mut W,
) -> io::Result<()> {
    if metrics.temporal_couplings.is_empty() {
        return Ok(());
    }

    let mut strong: Vec<_> = metrics
        .temporal_couplings
        .iter()
        .filter(|tc| tc.is_strong())
        .collect();
    strong.sort_by(|a, b| compare_temporal_couplings(a, b));

    if !show_all && strong.is_empty() {
        return Ok(());
    }

    writeln!(writer, "## Temporal Coupling (Co-Change Analysis)\n")?;
    writeln!(
        writer,
        "Files that frequently change together in git commits, indicating implicit coupling"
    )?;
    writeln!(writer, "beyond what code structure reveals.\n")?;

    if !strong.is_empty() {
        writeln!(
            writer,
            "### Strong Temporal Coupling (>50% co-change ratio)\n"
        )?;
        writeln!(
            writer,
            "⚠️ These pairs may share implicit knowledge (business logic, assumptions, data formats).\n"
        )?;
        writeln!(writer, "| File A | File B | Co-changes | Ratio |")?;
        writeln!(writer, "|--------|--------|------------|-------|")?;
        let strong_limit = if show_all {
            strong.len()
        } else {
            DEFAULT_STRONG_TEMPORAL_LIMIT
        };
        for tc in strong.iter().take(strong_limit) {
            writeln!(
                writer,
                "| `{}` | `{}` | {} | {:.0}% |",
                tc.file_a,
                tc.file_b,
                tc.co_change_count,
                tc.coupling_ratio * 100.0
            )?;
        }
        if !show_all && strong.len() > strong_limit {
            writeln!(
                writer,
                "\n*... and {} more (use --all)*",
                strong.len() - strong_limit
            )?;
        }
        writeln!(writer)?;
    }

    if !show_all {
        return Ok(());
    }

    let mut moderate: Vec<_> = metrics
        .temporal_couplings
        .iter()
        .filter(|tc| !tc.is_strong())
        .collect();
    moderate.sort_by(|a, b| compare_temporal_couplings(a, b));

    if !moderate.is_empty() {
        writeln!(writer, "### Moderate Temporal Coupling\n")?;
        writeln!(writer, "| File A | File B | Co-changes | Ratio |")?;
        writeln!(writer, "|--------|--------|------------|-------|")?;
        for tc in moderate {
            writeln!(
                writer,
                "| `{}` | `{}` | {} | {:.0}% |",
                tc.file_a,
                tc.file_b,
                tc.co_change_count,
                tc.coupling_ratio * 100.0
            )?;
        }
        writeln!(writer)?;
    }

    Ok(())
}

fn compare_temporal_couplings(a: &TemporalCoupling, b: &TemporalCoupling) -> std::cmp::Ordering {
    b.coupling_ratio
        .partial_cmp(&a.coupling_ratio)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| b.co_change_count.cmp(&a.co_change_count))
        .then_with(|| a.file_a.cmp(&b.file_a))
        .then_with(|| a.file_b.cmp(&b.file_b))
}

fn write_circular_dependencies_section<W: Write>(
    metrics: &ProjectMetrics,
    writer: &mut W,
) -> io::Result<()> {
    let summary = metrics.circular_dependency_summary();

    if summary.total_cycles == 0 {
        writeln!(writer, "## Circular Dependencies\n")?;
        writeln!(writer, "✅ No circular dependencies detected.\n")?;
        return Ok(());
    }

    writeln!(writer, "## ⚠️ Circular Dependencies\n")?;
    writeln!(
        writer,
        "Found circular dependencies involving **{} modules**. Showing **{} representative cycle path(s)** that cover every multi-module cyclic edge.\n",
        summary.affected_modules, summary.total_cycles
    )?;

    writeln!(
        writer,
        "Circular dependencies make code harder to understand, test, and maintain."
    )?;
    writeln!(writer, "Consider breaking cycles by:\n")?;
    writeln!(writer, "1. Extracting shared types into a separate module")?;
    writeln!(writer, "2. Inverting dependencies using traits/interfaces")?;
    writeln!(writer, "3. Moving functionality to reduce coupling\n")?;

    writeln!(writer, "### Representative Cycle Paths\n")?;

    for (i, cycle) in summary.cycles.iter().take(10).enumerate() {
        let cycle_str = cycle.join(" → ");
        writeln!(
            writer,
            "{}. `{}` → `{}`",
            i + 1,
            cycle_str,
            cycle.first().unwrap_or(&"?".to_string())
        )?;
    }

    if summary.cycles.len() > 10 {
        writeln!(
            writer,
            "\n*...and {} more representative paths*",
            summary.cycles.len() - 10
        )?;
    }
    writeln!(writer)?;

    Ok(())
}

fn write_best_practices<W: Write>(writer: &mut W) -> io::Result<()> {
    writeln!(writer, "## Balance Guidelines\n")?;

    writeln!(
        writer,
        "The goal is **balanced coupling**, not zero coupling.\n"
    )?;

    writeln!(writer, "### Ideal Patterns ✅\n")?;
    writeln!(writer, "| Pattern | Example | Why It Works |")?;
    writeln!(writer, "|---------|---------|--------------|")?;
    writeln!(
        writer,
        "| Strong + Close | `impl` blocks in same module | Cohesion within boundaries |"
    )?;
    writeln!(
        writer,
        "| Weak + Far | Trait impl for external crate | Loose coupling across boundaries |"
    )?;
    writeln!(writer)?;

    writeln!(writer, "### Patterns to review\n")?;
    writeln!(writer, "| Pattern | Effect | Review question |")?;
    writeln!(writer, "|---------|---------|----------|")?;
    writeln!(
        writer,
        "| Strong + far + volatile | Global complexity | Can a narrower contract or a closer boundary contain changes? |"
    )?;
    writeln!(
        writer,
        "| Weak + close + volatile | Local complexity | Can unrelated responsibilities evolve separately? |"
    )?;
    writeln!(
        writer,
        "| Strong + far or weak + close, low/medium volatility | Less pressure to change | What would make the provider more volatile? |"
    )?;
    writeln!(writer)?;

    Ok(())
}

fn truncate_path(path: &str, max_len: usize) -> String {
    let length = path.chars().count();
    if length <= max_len {
        return path.to_owned();
    }
    let suffix = path.chars().skip(length - max_len.saturating_sub(3));
    format!(
        "{}{}",
        ".".repeat(max_len.min(3)),
        suffix.collect::<String>()
    )
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let prefix: String = text.chars().take(max_chars).collect();
        format!("{}...", prefix)
    }
}

// ===== AI-Oriented Report =====

/// Generate AI-friendly output format for coding agents
///
/// This format is designed to be:
/// 1. Concise and structured for LLM consumption
/// 2. Actionable with specific file/module references
/// 3. Copy-paste ready for AI refactoring prompts
pub fn generate_ai_output<W: Write>(metrics: &ProjectMetrics, writer: &mut W) -> io::Result<()> {
    let manifest = default_manifest(metrics);
    generate_ai_output_with_thresholds(metrics, &IssueThresholds::default(), &manifest, writer)
}

/// Generate AI-friendly output with custom thresholds
pub fn generate_ai_output_with_thresholds<W: Write>(
    metrics: &ProjectMetrics,
    thresholds: &IssueThresholds,
    manifest: &AnalysisManifest,
    writer: &mut W,
) -> io::Result<()> {
    let report = analyze_project_balance_with_thresholds(metrics, thresholds);

    let project_name = metrics.workspace_name.as_deref().unwrap_or("project");
    writeln!(writer, "Coupling Issues in {}:", project_name)?;
    writeln!(
        writer,
        "────────────────────────────────────────────────────────────"
    )?;
    writeln!(writer)?;

    // Summary line
    writeln!(
        writer,
        "Grade: {} | Score: {:.2} | Issues: {} High, {} Medium",
        report.health_grade,
        report.average_score,
        report.issues_by_severity.get(&Severity::High).unwrap_or(&0),
        report
            .issues_by_severity
            .get(&Severity::Medium)
            .unwrap_or(&0)
    )?;
    writeln!(writer, "Why this grade: {}", report.grade_rationale.summary)?;
    writeln!(writer)?;

    // List issues in a structured format
    if report.issues.is_empty() {
        writeln!(writer, "✅ No coupling issues detected.")?;
        writeln!(writer)?;
    } else {
        writeln!(writer, "Issues:")?;
        writeln!(writer)?;

        for (i, issue) in report.issues.iter().take(10).enumerate() {
            let severity_marker = match issue.severity {
                Severity::Critical => "🔴",
                Severity::High => "🟠",
                Severity::Medium => "🟡",
                Severity::Low => "⚪",
            };

            writeln!(
                writer,
                "{}. {} {} → {}",
                i + 1,
                severity_marker,
                issue.source,
                issue.target
            )?;
            writeln!(writer, "   Type: {}", issue.issue_type)?;
            writeln!(writer, "   Problem: {}", issue.description)?;
            writeln!(writer, "   Fix: {}", issue.refactoring)?;
            writeln!(writer)?;
        }

        if report.issues.len() > 10 {
            writeln!(writer, "... and {} more issues", report.issues.len() - 10)?;
            writeln!(writer)?;
        }
    }

    // Circular dependencies (critical for AI to understand)
    let circular = metrics.circular_dependency_summary();
    if circular.total_cycles > 0 {
        writeln!(
            writer,
            "Circular Dependencies ({} representative paths):",
            circular.total_cycles
        )?;
        for cycle in circular.cycles.iter().take(5) {
            writeln!(
                writer,
                "  {} → {}",
                cycle.join(" → "),
                cycle.first().unwrap_or(&"?".to_string())
            )?;
        }
        writeln!(writer)?;
    }

    // Temporal coupling (important for AI to understand implicit dependencies)
    let mut strong_temporal: Vec<_> = metrics
        .temporal_couplings
        .iter()
        .filter(|tc| tc.is_strong())
        .collect();
    strong_temporal.sort_by(|a, b| compare_temporal_couplings(a, b));
    if !strong_temporal.is_empty() {
        writeln!(writer, "Temporal Coupling (implicit dependencies):")?;
        for tc in strong_temporal.iter().take(5) {
            writeln!(
                writer,
                "  {} ↔ {} ({} co-changes, {:.0}% ratio)",
                tc.file_a,
                tc.file_b,
                tc.co_change_count,
                tc.coupling_ratio * 100.0
            )?;
        }
        writeln!(writer)?;
    }

    // only show ai refactor advice if there is something to refactor
    if !report.issues.is_empty() || circular.total_cycles > 0 {
        writeln!(
            writer,
            "────────────────────────────────────────────────────────────"
        )?;
        writeln!(writer)?;

        // AI prompt suggestion
        writeln!(
            writer,
            "💡 To refactor with AI, copy this output and use this prompt:"
        )?;
        writeln!(writer)?;
        writeln!(writer, "```")?;
        writeln!(
            writer,
            "Analyze the coupling issues above from `cargo coupling --ai`. "
        )?;
        writeln!(
            writer,
            "For each finding, verify the shared knowledge, structural distance, and expected changes."
        )?;
        writeln!(
            writer,
            "Compare retaining the boundary with concrete alternatives. Preserve runtime and release constraints, and identify behavioral checks; syntax and co-change alone do not justify a refactor."
        )?;
        writeln!(writer, "```")?;
    }

    write_manifest_section(manifest, false, true, ManifestFormat::Summary, writer)?;

    Ok(())
}

fn default_manifest(metrics: &ProjectMetrics) -> AnalysisManifest {
    AnalysisManifest::from_metrics(metrics, metrics.has_git_observations(), false)
}

enum ManifestFormat {
    Markdown,
    Summary,
}

/// Render coverage for CLI views that do not include the project summary.
pub fn write_manifest_summary(
    manifest: &AnalysisManifest,
    japanese: bool,
    expanded: bool,
    writer: &mut impl Write,
) -> io::Result<()> {
    write_manifest_section(
        manifest,
        japanese,
        expanded,
        ManifestFormat::Summary,
        writer,
    )
}

fn write_manifest_section<W: Write>(
    manifest: &AnalysisManifest,
    japanese: bool,
    show_structural_blind_spots: bool,
    format: ManifestFormat,
    writer: &mut W,
) -> io::Result<()> {
    let heading = if japanese {
        "未分析範囲"
    } else {
        "Not Analyzed (blind spots)"
    };
    let markdown = matches!(format, ManifestFormat::Markdown);
    let (bullet, emphasis) = if markdown {
        writeln!(writer, "## {heading}\n")?;
        ("- ", "**")
    } else {
        writeln!(writer, "{heading}:")?;
        ("  - ", "")
    };

    if show_structural_blind_spots {
        for blind_spot in &manifest.blind_spots {
            let description = if japanese {
                blind_spot.description_ja
            } else {
                blind_spot.description
            };
            writeln!(
                writer,
                "{bullet}{emphasis}{}{emphasis}: {description}",
                blind_spot.area
            )?;
        }
    }

    let notes = manifest.localized_notes(japanese);
    if !notes.is_empty() {
        if markdown && show_structural_blind_spots {
            writeln!(writer)?;
        }
        if japanese {
            writeln!(writer, "実行時の注意:")?;
        } else {
            writeln!(writer, "Run-specific notes:")?;
        }
        for note in notes {
            writeln!(writer, "{bullet}{note}")?;
        }
    }

    if !show_structural_blind_spots {
        if markdown && !notes.is_empty() {
            writeln!(writer)?;
        }
        if japanese {
            writeln!(
                writer,
                "ℹ {} 件の構造的な未分析範囲があります。詳細は --blind-spots (または --json) で確認できます。",
                manifest.blind_spots.len()
            )?;
        } else {
            writeln!(
                writer,
                "ℹ {} structural blind spots not analyzed — see --blind-spots (or --json).",
                manifest.blind_spots.len()
            )?;
        }
    }

    writeln!(writer)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{ManifestContext, build_manifest};
    use std::path::PathBuf;

    #[test]
    fn test_manifest_section_localization_and_formatting() {
        let manifest = AnalysisManifest {
            blind_spots: vec![crate::manifest::BlindSpot {
                area: "example",
                description: "Not observed.",
                description_ja: "未分析です。",
            }],
            notes: vec!["Run note.".into()],
            notes_ja: vec!["実行時の注意事項。".into()],
        };
        let cases = [
            (
                false,
                false,
                concat!(
                    "## Not Analyzed (blind spots)\n\n",
                    "Run-specific notes:\n- Run note.\n\n",
                    "ℹ 1 structural blind spots not analyzed — see --blind-spots (or --json).\n\n",
                ),
                concat!(
                    "Not Analyzed (blind spots):\n",
                    "Run-specific notes:\n  - Run note.\n",
                    "ℹ 1 structural blind spots not analyzed — see --blind-spots (or --json).\n\n",
                ),
            ),
            (
                false,
                true,
                concat!(
                    "## Not Analyzed (blind spots)\n\n",
                    "- **example**: Not observed.\n\n",
                    "Run-specific notes:\n- Run note.\n\n",
                ),
                concat!(
                    "Not Analyzed (blind spots):\n",
                    "  - example: Not observed.\n",
                    "Run-specific notes:\n  - Run note.\n\n",
                ),
            ),
            (
                true,
                false,
                concat!(
                    "## 未分析範囲\n\n",
                    "実行時の注意:\n- 実行時の注意事項。\n\n",
                    "ℹ 1 件の構造的な未分析範囲があります。詳細は --blind-spots (または --json) で確認できます。\n\n",
                ),
                concat!(
                    "未分析範囲:\n",
                    "実行時の注意:\n  - 実行時の注意事項。\n",
                    "ℹ 1 件の構造的な未分析範囲があります。詳細は --blind-spots (または --json) で確認できます。\n\n",
                ),
            ),
            (
                true,
                true,
                concat!(
                    "## 未分析範囲\n\n",
                    "- **example**: 未分析です。\n\n",
                    "実行時の注意:\n- 実行時の注意事項。\n\n",
                ),
                concat!(
                    "未分析範囲:\n",
                    "  - example: 未分析です。\n",
                    "実行時の注意:\n  - 実行時の注意事項。\n\n",
                ),
            ),
        ];

        for (japanese, detailed, expected_markdown, expected_summary) in cases {
            let mut markdown = Vec::new();
            write_manifest_section(
                &manifest,
                japanese,
                detailed,
                ManifestFormat::Markdown,
                &mut markdown,
            )
            .unwrap();
            assert_eq!(String::from_utf8(markdown).unwrap(), expected_markdown);

            let mut summary = Vec::new();
            write_manifest_section(
                &manifest,
                japanese,
                detailed,
                ManifestFormat::Summary,
                &mut summary,
            )
            .unwrap();
            assert_eq!(String::from_utf8(summary).unwrap(), expected_summary);
        }
    }

    #[test]
    fn test_generate_summary() {
        let metrics = ProjectMetrics::new();
        let mut output = Vec::new();

        let result = generate_summary(&metrics, &mut output);
        assert!(result.is_ok());

        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("Balanced Coupling Analysis"));
        assert!(output_str.contains("Grade:"));
        assert!(output_str.contains("Why this grade:"));
    }

    #[test]
    fn test_generate_report() {
        let metrics = ProjectMetrics::new();
        let mut output = Vec::new();

        let result = generate_report(&metrics, &mut output);
        assert!(result.is_ok());

        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("# Coupling Analysis Report"));
        assert!(output_str.contains("Executive Summary"));
        assert!(output_str.contains("**Why this grade**:"));
        assert!(output_str.contains("## Not Analyzed (blind spots)"));
        assert!(output_str.contains("4 structural blind spots not analyzed"));
        assert!(!output_str.contains("Dynamic connascence (Execution"));
    }

    #[test]
    fn test_generate_summary_includes_manifest_notes_and_pointer() {
        let metrics = ProjectMetrics::new();
        let thresholds = IssueThresholds::default();
        let manifest = build_manifest(&ManifestContext {
            git_used: false,
            tests_excluded: true,
            parse_failures: 0,
            skipped_crates: Vec::new(),
            boundary_skipped_files: 0,
            dead_config_patterns: Vec::new(),
        });
        let mut output = Vec::new();

        let result =
            generate_summary_with_thresholds(&metrics, &thresholds, &manifest, &mut output);
        assert!(result.is_ok());

        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("Not Analyzed (blind spots):"));
        assert!(output_str.contains("4 structural blind spots not analyzed"));
        assert!(!output_str.contains("Dynamic connascence (Execution"));
        assert!(output_str.contains("Git history was not analyzed"));
        assert!(output_str.contains("Test code was excluded"));
    }

    #[test]
    fn test_text_report_blind_spots_are_opt_in() {
        let metrics = ProjectMetrics::new();
        let thresholds = IssueThresholds::default();
        let manifest = build_manifest(&ManifestContext {
            git_used: false,
            tests_excluded: true,
            parse_failures: 1,
            skipped_crates: Vec::new(),
            boundary_skipped_files: 0,
            dead_config_patterns: Vec::new(),
        });

        let mut default_output = Vec::new();
        generate_report_with_options(
            &metrics,
            &thresholds,
            &manifest,
            TextReportOptions::default(),
            &mut default_output,
        )
        .unwrap();
        let default_text = String::from_utf8(default_output).unwrap();
        assert!(default_text.contains("4 structural blind spots not analyzed"));
        assert!(default_text.contains("Git history was not analyzed"));
        assert!(default_text.contains("Test code was excluded"));
        assert!(default_text.contains("1 source file(s) failed to parse"));
        assert!(!default_text.contains("Dynamic connascence (Execution"));

        for options in [
            TextReportOptions {
                show_structural_blind_spots: true,
                show_all_temporal_couplings: false,
            },
            TextReportOptions {
                show_structural_blind_spots: true,
                show_all_temporal_couplings: true,
            },
        ] {
            let mut output = Vec::new();
            generate_report_with_options(&metrics, &thresholds, &manifest, options, &mut output)
                .unwrap();
            let text = String::from_utf8(output).unwrap();
            assert!(text.contains("dynamic-connascence"));
            assert!(text.contains("Dynamic connascence (Execution"));
        }
    }

    #[test]
    fn test_text_report_temporal_coupling_default_truncates_strong_pairs() {
        use crate::volatility::TemporalCoupling;

        let mut metrics = ProjectMetrics::new();
        metrics.temporal_couplings = (0..7)
            .map(|i| TemporalCoupling {
                file_a: format!("src/a{}.rs", i),
                file_b: format!("src/b{}.rs", i),
                co_change_count: i + 1,
                coupling_ratio: 0.95 - (i as f64 * 0.05),
            })
            .collect();
        metrics.temporal_couplings.push(TemporalCoupling {
            file_a: "src/moderate_a.rs".to_string(),
            file_b: "src/moderate_b.rs".to_string(),
            co_change_count: 2,
            coupling_ratio: 0.4,
        });

        let manifest = default_manifest(&metrics);
        let thresholds = IssueThresholds::default();
        let mut output = Vec::new();
        generate_report_with_options(
            &metrics,
            &thresholds,
            &manifest,
            TextReportOptions::default(),
            &mut output,
        )
        .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains("src/a0.rs"));
        assert!(text.contains("src/a4.rs"));
        assert!(!text.contains("src/a5.rs"));
        assert!(!text.contains("src/moderate_a.rs"));
        assert!(text.contains("... and 2 more (use --all)"));

        let mut all_output = Vec::new();
        generate_report_with_options(
            &metrics,
            &thresholds,
            &manifest,
            TextReportOptions {
                show_structural_blind_spots: false,
                show_all_temporal_couplings: true,
            },
            &mut all_output,
        )
        .unwrap();
        let all_text = String::from_utf8(all_output).unwrap();
        assert!(all_text.contains("src/a6.rs"));
        assert!(all_text.contains("src/moderate_a.rs"));
    }

    #[test]
    fn test_report_issues_surfaced_count_matches_issue_list() {
        use crate::balance::project::analyze_project_balance_with_thresholds;
        use crate::metrics::coupling::CouplingMetrics;
        use crate::metrics::dimensions::{Distance, IntegrationStrength};
        use crate::volatility::Volatility;

        let mut metrics = ProjectMetrics::new();
        metrics.add_coupling(CouplingMetrics::new(
            "source".to_string(),
            "target".to_string(),
            IntegrationStrength::Intrusive,
            Distance::DifferentModule,
            Volatility::High,
        ));

        let thresholds = IssueThresholds::default();
        let report = analyze_project_balance_with_thresholds(&metrics, &thresholds);
        let mut output = Vec::new();
        generate_report_with_options(
            &metrics,
            &thresholds,
            &default_manifest(&metrics),
            TextReportOptions::default(),
            &mut output,
        )
        .unwrap();
        let text = String::from_utf8(output).unwrap();
        assert!(text.contains(&format!("| Issues Surfaced | {} |", report.issues.len())));
    }

    #[test]
    fn test_generate_ai_output_includes_manifest() {
        let metrics = ProjectMetrics::new();
        let manifest = build_manifest(&ManifestContext {
            git_used: false,
            tests_excluded: false,
            parse_failures: 0,
            skipped_crates: Vec::new(),
            boundary_skipped_files: 0,
            dead_config_patterns: Vec::new(),
        });
        let mut output = Vec::new();

        let result = generate_ai_output_with_thresholds(
            &metrics,
            &IssueThresholds::default(),
            &manifest,
            &mut output,
        );
        assert!(result.is_ok());

        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("Not Analyzed (blind spots):"));
        assert!(output_str.contains("macro-and-cfg"));
        assert!(output_str.contains("Git history was not analyzed"));
    }

    #[test]
    fn test_generate_report_with_modules() {
        use crate::metrics::module::ModuleMetrics;

        let mut metrics = ProjectMetrics::new();
        let mut module = ModuleMetrics::new(PathBuf::from("lib.rs"), "lib".to_string());
        module.trait_impl_count = 3;
        module.inherent_impl_count = 2;
        metrics.add_module(module);

        let mut output = Vec::new();
        let result = generate_report(&metrics, &mut output);
        assert!(result.is_ok());

        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("Module Statistics"));
    }

    #[test]
    fn test_generate_report_surfaces_subdomain_when_present() {
        use crate::config::Subdomain;
        use crate::metrics::module::ModuleMetrics;

        let mut metrics = ProjectMetrics::new();
        let mut module = ModuleMetrics::new(PathBuf::from("src/report.rs"), "report".to_string());
        module.subdomain = Some(Subdomain::Supporting);
        metrics.add_module(module);
        metrics.add_coupling(crate::CouplingMetrics::new(
            "consumer".into(),
            "report".into(),
            IntegrationStrength::Model,
            Distance::DifferentModule,
            crate::Volatility::High,
        ));

        let mut output = Vec::new();
        generate_report(&metrics, &mut output).unwrap();

        let output_str = String::from_utf8(output).unwrap();
        assert!(output_str.contains("| Module | Subdomain |"));
        assert!(output_str.contains("| `report` | Supporting |"));
        assert!(output_str.contains("| `consumer` | `report` | Model | Diff Mod | Low |"));
    }

    #[test]
    fn test_report_uses_deterministic_tie_breakers_for_ranked_sections() {
        use crate::metrics::module::ModuleMetrics;
        use crate::volatility::TemporalCoupling;

        let mut metrics = ProjectMetrics::new();
        for index in (0..=20).rev() {
            let name = format!("module_{index:02}");
            let mut module =
                ModuleMetrics::new(PathBuf::from(format!("src/{name}.rs")), name.clone());
            module.internal_deps.push("shared".to_string());
            metrics.add_module(module);
        }
        for index in (0..=10).rev() {
            metrics
                .file_changes
                .insert(format!("src/file_{index:02}.rs"), 11);
        }
        metrics.temporal_couplings = (0..=5)
            .rev()
            .map(|index| TemporalCoupling {
                file_a: format!("src/temporal_{index:02}.rs"),
                file_b: "src/shared.rs".to_string(),
                co_change_count: 8,
                coupling_ratio: 0.8,
            })
            .collect();

        let mut output = Vec::new();
        generate_report(&metrics, &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();

        assert!(text.find("`module_00`").unwrap() < text.find("`module_19`").unwrap());
        assert!(!text.contains("`module_20`"));
        assert!(text.find("`src/file_00.rs`").unwrap() < text.find("`src/file_09.rs`").unwrap());
        assert!(!text.contains("`src/file_10.rs`"));
        assert!(
            text.find("`src/temporal_00.rs`").unwrap() < text.find("`src/temporal_04.rs`").unwrap()
        );
        assert!(!text.contains("`src/temporal_05.rs`"));
    }

    #[test]
    fn test_issue_categories_use_name_as_severity_tie_breaker() {
        use crate::balance::rationale::GradeRationale;
        use std::collections::HashMap;

        let make_issue = |issue_type| CouplingIssue {
            issue_type,
            severity: Severity::Medium,
            source: "source".to_string(),
            target: "target".to_string(),
            description: "description".to_string(),
            refactoring: RefactoringAction::General {
                action: "action".to_string(),
            },
            balance_score: 0.5,
        };
        let issues = vec![
            make_issue(IssueType::GlobalComplexity),
            make_issue(IssueType::CircularDependency),
        ];
        let report = ProjectBalanceReport {
            total_couplings: 2,
            balanced_count: 0,
            needs_review: 2,
            needs_refactoring: 0,
            average_score: 0.5,
            health_grade: HealthGrade::B,
            issues_by_severity: HashMap::from([(Severity::Medium, 2)]),
            issues_by_type: HashMap::from([
                (IssueType::GlobalComplexity, 1),
                (IssueType::CircularDependency, 1),
            ]),
            top_priorities: issues.clone(),
            issues,
            grade_rationale: GradeRationale::empty(),
        };

        let mut output = Vec::new();
        write_issues_by_type(&report, false, &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();

        assert!(
            text.find("### Circular Dependency").unwrap()
                < text.find("### Global Complexity").unwrap()
        );
    }

    #[test]
    fn test_worst_couplings_keep_worst_record_for_duplicate_pair() {
        use crate::metrics::coupling::CouplingMetrics;
        use crate::volatility::Volatility;

        let mut metrics = ProjectMetrics::new();
        metrics.add_coupling(CouplingMetrics::new(
            "source".to_string(),
            "target".to_string(),
            IntegrationStrength::Contract,
            Distance::SameModule,
            Volatility::Low,
        ));
        metrics.add_coupling(CouplingMetrics::new(
            "source".to_string(),
            "target".to_string(),
            IntegrationStrength::Intrusive,
            Distance::DifferentModule,
            Volatility::High,
        ));

        let mut output = Vec::new();
        write_coupling_section(&metrics, &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();

        assert!(text.contains("| `source` | `target` | Intrusive | Diff Mod | High |"));
        assert!(!text.contains("| `source` | `target` | Contract |"));
    }

    #[test]
    fn test_truncate_path() {
        assert_eq!(
            truncate_path("あいうえおかきくけこさ", 10),
            "...おかきくけこさ"
        );
        assert_eq!(truncate_path("short", 10), "short");
        assert_eq!(
            truncate_path("this_is_a_very_long_path", 15),
            "...ry_long_path"
        );
    }
}
