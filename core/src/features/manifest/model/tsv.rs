//! Dependency-free TSV repository manifests.
//!
//! Work trees use a `#worktree` row rather than a fourth repository column. Older GitDash
//! versions therefore skip them as comments instead of cloning the same remote twice.

use crate::domain::manifest::{Entry, Manifest, Worktree};

const WORKTREE: &str = "#worktree";

pub fn render(m: &Manifest, root: &str) -> String {
    let mut out = format!(
        "# gitdash manifest — {} repositories under {root}\n# rel<TAB>url<TAB>branch\n",
        m.repos.len()
    );
    for e in &m.repos {
        out.push_str(&format!("{}\t{}\t{}\n", e.rel, e.url, e.branch));
    }
    if !m.worktrees.is_empty() {
        out.push_str("# work trees: rel<TAB>mainRel<TAB>branch\n");
        for w in &m.worktrees {
            out.push_str(&format!(
                "{WORKTREE}\t{}\t{}\t{}\n",
                w.rel, w.main_rel, w.branch
            ));
        }
    }
    out
}

/// Blank/comment lines and records without a clone URL are ignored. `#worktree` is parsed
/// before the general comment rule. Tabs in paths are unsupported.
pub fn parse(text: &str) -> Manifest {
    let mut m = Manifest::default();
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix(WORKTREE) {
            let mut cols = rest.split('\t').map(str::trim).filter(|c| !c.is_empty());
            let (Some(rel), Some(main_rel)) = (cols.next(), cols.next()) else {
                continue;
            };
            m.worktrees.push(Worktree {
                rel: rel.to_string(),
                main_rel: main_rel.to_string(),
                branch: cols.next().unwrap_or("").to_string(),
            });
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let Some(rel) = cols.next().map(str::trim) else {
            continue;
        };
        let url = cols.next().unwrap_or("").trim();
        if rel.is_empty() || url.is_empty() {
            continue;
        }
        m.repos.push(Entry {
            rel: rel.to_string(),
            url: url.to_string(),
            branch: cols.next().unwrap_or("").trim().to_string(),
        });
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest {
            repos: vec![Entry {
                rel: "Utilities/GitDash".into(),
                url: "git@github.com:ExampleOrg/GitDash.git".into(),
                branch: "main".into(),
            }],
            worktrees: vec![Worktree {
                rel: "Utilities/GitDash-release".into(),
                main_rel: "Utilities/GitDash".into(),
                branch: "release".into(),
            }],
        }
    }

    #[test]
    fn a_work_tree_line_round_trips() {
        let back = parse(&render(&manifest(), "/Code"));
        assert_eq!(back.repos.len(), 1);
        assert_eq!(back.worktrees.len(), 1);
        assert_eq!(back.worktrees[0].rel, "Utilities/GitDash-release");
        assert_eq!(back.worktrees[0].main_rel, "Utilities/GitDash");
        assert_eq!(back.worktrees[0].branch, "release");
    }

    #[test]
    fn a_work_tree_line_is_a_comment_to_a_parser_that_does_not_know_it() {
        let text = render(&manifest(), "/Code");
        let old: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        assert_eq!(old.len(), 1);
        assert!(old[0].starts_with("Utilities/GitDash\t"));
    }

    #[test]
    fn the_header_counts_repositories_and_not_work_trees() {
        let text = render(&manifest(), "/Code");
        assert!(text.starts_with("# gitdash manifest — 1 repositories under /Code"));
    }

    #[test]
    fn a_detached_work_tree_keeps_its_line_without_a_branch() {
        let m = Manifest {
            repos: Vec::new(),
            worktrees: vec![Worktree {
                rel: "x-spike".into(),
                main_rel: "x".into(),
                branch: String::new(),
            }],
        };
        let back = parse(&render(&m, "/Code"));
        assert_eq!(back.worktrees.len(), 1);
        assert_eq!(back.worktrees[0].branch, "");
    }

    #[test]
    fn a_work_tree_line_missing_its_repository_is_dropped() {
        let back = parse("#worktree\tx-spike\n");
        assert!(back.worktrees.is_empty());
    }

    #[test]
    fn prose_that_merely_begins_with_the_token_is_not_a_record() {
        let back = parse("# written by hand\n#worktrees are great\na\tgit@h:o/a.git\tmain\n");
        assert_eq!(back.repos.len(), 1);
        assert!(back.worktrees.is_empty());
    }

    #[test]
    fn a_manifest_with_no_work_trees_is_byte_for_byte_what_it_always_was() {
        let m = Manifest {
            repos: vec![Entry {
                rel: "a".into(),
                url: "git@h:o/a.git".into(),
                branch: "main".into(),
            }],
            worktrees: Vec::new(),
        };
        assert_eq!(
            render(&m, "/Code"),
            "# gitdash manifest — 1 repositories under /Code\n# rel<TAB>url<TAB>branch\na\tgit@h:o/a.git\tmain\n"
        );
    }
}
