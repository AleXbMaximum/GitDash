//! Product-owned rename detection policy for read surfaces.

/// Bound Git's quadratic exhaustive phase while keeping its current default capacity.
///
/// Exact matches and same-basename matches run before the exhaustive phase. The remaining
/// inexact source/destination matrix is capped at one million comparisons; an unlimited
/// value can turn one fleet refresh into minutes of CPU work on adversarial repositories.
pub const LIMIT: usize = 1_000;

const LIMIT_VALUE: &str = "1000";

/// Status and diff have separate knobs and repository config may set either one. Every
/// GitDash read surface applies both so file classification and line churn cannot disagree.
pub const CONFIG: &[(&str, &str)] = &[
    ("status.renameLimit", LIMIT_VALUE),
    ("diff.renameLimit", LIMIT_VALUE),
];

const SKIPPED_WARNING: &str =
    "warning: exhaustive rename detection was skipped due to too many files.";

/// Git exits successfully when it skips inexact rename matching, so stderr is the only
/// completeness signal available to diff and numstat callers.
pub fn exhaustive_detection_was_skipped(stderr: &str) -> bool {
    stderr.lines().any(|line| line.trim() == SKIPPED_WARNING)
}

pub fn incomplete_message(side: &str) -> String {
    format!("{side} rename detection exceeded GitDash's {LIMIT}-file inexact matching limit")
}

#[cfg(test)]
mod tests {
    use super::exhaustive_detection_was_skipped;

    #[test]
    fn skipped_warning_requires_gits_complete_anchored_sentence() {
        assert!(exhaustive_detection_was_skipped(
            "warning: exhaustive rename detection was skipped due to too many files.\n\
             warning: you may want to set your diff.renameLimit variable and retry.\n"
        ));
        assert!(!exhaustive_detection_was_skipped(
            "a filename mentioned exhaustive rename detection was skipped"
        ));
    }
}
