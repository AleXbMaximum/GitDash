//! Whether a merge, rebase, cherry-pick or revert is stopped part-way through.
//!
//! It lives here rather than in a feature because two features need the same answer and
//! must not import each other: the fleet probe reports the state on every row, and the
//! history commands offer the way out of it. One definition of "in progress" also means
//! the banner and the button cannot disagree about which operation is holding a
//! repository.
//!
//! Two ways to ask. The probe already holds the work tree's git directory, so it reads the
//! markers straight off disk and pays nothing; a command that has only a repository path
//! asks git, which is worktree-safe (a linked worktree's `.git` is a file, and its markers
//! live in its own git directory rather than the shared one).

use super::command;
use std::path::Path;

/// Which sequencer, if any, is holding the repository. The wire strings are the
/// interface's vocabulary too — the banner names the operation, so the word travels
/// rather than a bool.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sequencer {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    /// `git am`, applying a mailbox of patches. Its own identity rather than a rebase,
    /// even though the two share a state directory: git refuses `rebase --continue`
    /// during an am, so calling it a rebase would offer three ways out that all fail.
    Am,
}

impl Sequencer {
    /// Also the git subcommand carrying its --continue / --skip / --abort.
    pub const fn as_str(self) -> &'static str {
        match self {
            Sequencer::Merge => "merge",
            Sequencer::Rebase => "rebase",
            Sequencer::CherryPick => "cherry-pick",
            Sequencer::Revert => "revert",
            Sequencer::Am => "am",
        }
    }

    /// Whether git offers `--skip`. A merge is a single step, so there is nothing to skip.
    pub const fn skippable(self) -> bool {
        !matches!(self, Sequencer::Merge)
    }
}

/// Every marker, in the order they must be tested.
///
/// Two orderings are load-bearing here.
///
/// Rebase before cherry-pick: a rebase stopping inside a pick step leaves
/// CHERRY_PICK_HEAD as well, and the operation the user has to finish is the rebase.
/// Reporting the inner step would advise `git cherry-pick --continue`, which is not how a
/// rebase is resumed.
///
/// `rebase-apply/applying` before `rebase-apply`: `git am` and the `--apply` rebase
/// backend share that directory, and the nested file is git's own discriminator — only am
/// writes it. Without the distinction an interrupted `git am` is called a rebase, and
/// every way out offered is one git refuses with "It looks like 'git am' is in progress".
const MARKERS: [(Sequencer, &str); 6] = [
    (Sequencer::Rebase, "rebase-merge"),
    (Sequencer::Am, "rebase-apply/applying"),
    (Sequencer::Rebase, "rebase-apply"),
    (Sequencer::Merge, "MERGE_HEAD"),
    (Sequencer::CherryPick, "CHERRY_PICK_HEAD"),
    (Sequencer::Revert, "REVERT_HEAD"),
];

/// Read the state from a work tree's own git directory. No process at all — the probe
/// already resolved that directory, and this runs for every repository of every scan.
pub fn from_git_dir(git_dir: &Path) -> Option<Sequencer> {
    MARKERS
        .iter()
        .find(|(_, name)| git_dir.join(name).exists())
        .map(|(operation, _)| *operation)
}

/// Ask git, for a caller that has only a repository path. `--git-path` resolves each name
/// inside the right git directory whether this is the main work tree or a linked one.
pub fn detect(dir: &Path) -> Option<Sequencer> {
    MARKERS.iter().find_map(|(operation, name)| {
        let out = command::run(dir, &["rev-parse", "--git-path", name]);
        if !out.ok() {
            return None;
        }
        let spelled = out.text().to_string();
        let path = Path::new(&spelled);
        let resolved = if path.is_absolute() {
            path.to_path_buf()
        } else {
            dir.join(path)
        };
        resolved.exists().then_some(*operation)
    })
}

#[cfg(test)]
mod tests {
    use super::{detect, from_git_dir, Sequencer};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ROOT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "gitdash-sequencer-{label}-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// Unchecked on purpose: the conflicting commands below exit non-zero.
    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("LC_ALL", "C")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A repository whose `main` and `side` changed the same line.
    fn conflicting(label: &str) -> PathBuf {
        let root = scratch(label);
        git(&root, &["init", "-q", "-b", "main"]);
        let config = root.join(".git/config");
        let mut text = std::fs::read_to_string(&config).unwrap();
        text.push_str("\n[user]\n\tname = GitDash Test\n\temail = test@gitdash.invalid\n");
        std::fs::write(config, text).unwrap();
        std::fs::write(root.join("f.txt"), "base\n").unwrap();
        git(&root, &["add", "--", "f.txt"]);
        git(&root, &["commit", "-qm", "seed"]);
        git(&root, &["switch", "-q", "-c", "side"]);
        std::fs::write(root.join("f.txt"), "side\n").unwrap();
        git(&root, &["commit", "-qam", "side change"]);
        git(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("f.txt"), "main\n").unwrap();
        git(&root, &["commit", "-qam", "main change"]);
        root
    }

    #[test]
    fn a_clean_repository_has_nothing_in_progress_either_way() {
        let root = conflicting("clean");
        assert_eq!(detect(&root), None);
        assert_eq!(from_git_dir(&root.join(".git")), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn both_readers_agree_on_every_stopped_operation() {
        for (label, argv, expected) in [
            ("merge", vec!["merge", "side"], Sequencer::Merge),
            ("rebase", vec!["rebase", "side"], Sequencer::Rebase),
            ("pick", vec!["cherry-pick", "side"], Sequencer::CherryPick),
            (
                "revert",
                vec!["revert", "--no-edit", "HEAD"],
                Sequencer::Revert,
            ),
        ] {
            let root = conflicting(label);
            if label == "revert" {
                // A revert of the tip conflicts with nothing, so make it conflict: the
                // working tree change it would undo is already gone another way.
                git(&root, &["revert", "--no-edit", "-n", "HEAD"]);
                std::fs::write(root.join("f.txt"), "in the way\n").unwrap();
                git(&root, &["add", "--", "f.txt"]);
            } else {
                git(&root, &argv);
            }
            assert_eq!(detect(&root), Some(expected), "{label}: rev-parse reader");
            assert_eq!(
                from_git_dir(&root.join(".git")),
                Some(expected),
                "{label}: filesystem reader"
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn a_stopped_am_is_told_apart_from_the_rebase_it_shares_a_directory_with() {
        let root = conflicting("am");
        // A patch that cannot apply: `side` changed the same line main did
        let patches = root.join("patches");
        std::fs::create_dir_all(&patches).unwrap();
        git(
            &root,
            &[
                "format-patch",
                "-1",
                "side",
                "-o",
                patches.to_str().unwrap(),
            ],
        );
        let patch = std::fs::read_dir(&patches)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "patch"))
            .expect("format-patch wrote a patch");
        git(&root, &["am", patch.to_str().unwrap()]);

        assert_eq!(
            detect(&root),
            Some(Sequencer::Am),
            "an interrupted am must not be called a rebase — git refuses rebase --abort during one"
        );
        assert_eq!(from_git_dir(&root.join(".git")), Some(Sequencer::Am));

        // …and a real --apply rebase, which uses the same directory, still reads as a rebase
        git(&root, &["am", "--abort"]);
        git(&root, &["rebase", "--apply", "side"]);
        assert_eq!(detect(&root), Some(Sequencer::Rebase));
        assert_eq!(from_git_dir(&root.join(".git")), Some(Sequencer::Rebase));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_rebase_stopped_inside_a_pick_step_is_reported_as_a_rebase() {
        let root = conflicting("rebase-inner");
        git(&root, &["rebase", "side"]);
        assert_eq!(
            detect(&root),
            Some(Sequencer::Rebase),
            "the operation to finish is the rebase, not its inner pick"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn every_word_is_the_git_subcommand_and_only_merge_cannot_skip() {
        // as_str doubles as the subcommand `resume` builds its argv from, so a wrong word
        // here would run the wrong git command rather than merely read oddly.
        assert_eq!(Sequencer::Merge.as_str(), "merge");
        assert_eq!(Sequencer::Rebase.as_str(), "rebase");
        assert_eq!(Sequencer::CherryPick.as_str(), "cherry-pick");
        assert_eq!(Sequencer::Revert.as_str(), "revert");
        assert_eq!(Sequencer::Am.as_str(), "am");
        assert!(!Sequencer::Merge.skippable());
        for op in [
            Sequencer::Rebase,
            Sequencer::CherryPick,
            Sequencer::Revert,
            Sequencer::Am,
        ] {
            assert!(op.skippable(), "{} offers --skip", op.as_str());
        }
    }
}
