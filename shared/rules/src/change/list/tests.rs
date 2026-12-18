use super::*;
use gitdash_core::{WorkingTreeConflictKind as Conflict, WorkingTreeSideStatus as Side};

fn entry(file: &str, index: Side, worktree: Side) -> WorkingTreeStatusEntry {
    WorkingTreeStatusEntry {
        file: file.to_string(),
        from: String::new(),
        index_status: index,
        worktree_status: worktree,
        conflict_kind: Conflict::None,
    }
}

fn work(file: &str) -> WorkingTreeStatusEntry {
    entry(file, Side::None, Side::Modified)
}

fn conflict(file: &str) -> WorkingTreeStatusEntry {
    let mut change = entry(file, Side::Unmerged, Side::Unmerged);
    change.conflict_kind = Conflict::BothModified;
    change
}

fn list(sequencer: &str, conflicts: &[&str], changes: Vec<WorkingTreeStatusEntry>) -> ChangeList {
    let repo = Repo {
        path: "/code/x".into(),
        sequencer: sequencer.into(),
        conflicts: conflicts.iter().map(|file| file.to_string()).collect(),
        ..Repo::default()
    };
    let detail = RepoDetail {
        path: "/code/x".into(),
        changes,
        ..RepoDetail::default()
    };
    change_list(&repo, &detail)
}

fn titles(list: &ChangeList) -> Vec<(&str, u32, Option<&str>)> {
    list.sections
        .iter()
        .map(|s| (s.title.as_str(), s.count, s.note.as_deref()))
        .collect()
}

/// A name, the stopped operation, the changes, and the sections listed.
type Case = (
    &'static str,
    &'static str,
    Vec<WorkingTreeStatusEntry>,
    Vec<(&'static str, u32, Option<&'static str>)>,
);

const RESOLVE: &str = "Resolve each file, then stage it to mark it resolved";
const UNSTAGING: &str =
    "Unstaging here puts HEAD's side back in the index — your resolution stays only in the file";

#[test]
fn files_fall_into_the_sections_a_commit_reads() {
    let both = entry("both.ts", Side::Modified, Side::Modified);
    let cases: Vec<Case> = vec![
        ("clean", "", vec![], vec![]),
        (
            "a file changed on both sides is in both lists",
            "",
            vec![both.clone()],
            vec![("Staged", 1, None), ("Changes", 1, None)],
        ),
        (
            "a conflict is listed once, first",
            "",
            vec![conflict("c.ts"), work("w.ts")],
            vec![("Conflicts", 1, Some(RESOLVE)), ("Changes", 1, None)],
        ),
        (
            "a stopped operation warns about unstaging",
            "merge",
            vec![entry("s.ts", Side::Modified, Side::None)],
            vec![("Staged", 1, Some(UNSTAGING))],
        ),
        (
            "with nothing staged there is nothing to warn about",
            "merge",
            vec![work("w.ts")],
            vec![("Changes", 1, None)],
        ),
    ];
    for (name, sequencer, changes, expected) in cases {
        assert_eq!(titles(&list(sequencer, &[], changes)), expected, "{name}");
    }
}

#[test]
fn each_section_says_what_its_actions_do() {
    let list = list(
        "",
        &[],
        vec![
            conflict("c.ts"),
            entry("s.ts", Side::Modified, Side::None),
            work("w.ts"),
        ],
    );
    let shape: Vec<_> = list
        .sections
        .iter()
        .map(|s| (s.kind, s.verb.as_str(), s.staged, s.discardable))
        .collect();
    assert_eq!(
        shape,
        [
            (SectionKind::Conflicts, "Stage", false, false),
            (SectionKind::Staged, "Unstage", true, false),
            (SectionKind::Changes, "Stage", false, true),
        ]
    );
    let act = |at: usize| list.sections[at].files[0].act_title.as_str();
    assert_eq!(act(0), "Staging a conflicted file marks it resolved");
    assert_eq!(act(1), "Unstage s.ts");
    assert_eq!(act(2), "Stage w.ts");
    let badge = |at: usize| {
        let row = &list.sections[at].files[0];
        (
            row.badge.as_str(),
            row.label.as_str(),
            row.tone.as_str(),
            row.key.as_str(),
        )
    };
    assert_eq!(badge(0), ("U", "Conflict", "conflict", "work:c.ts"));
    assert_eq!(badge(1), ("M", "Modified", "modified", "staged:s.ts"));
}

/// Folders first, compacted, in name order; keys in the order drawn; each action names exact
/// paths, a move both of its own.
#[test]
fn the_tree_names_exact_paths_in_the_order_drawn() {
    let mut moved = entry("src/new.ts", Side::Renamed, Side::None);
    moved.from = "old.ts".into();
    let list = list(
        "",
        &[],
        vec![
            work("z.ts"),
            work("src/b.ts"),
            work("src/a.ts"),
            work("deep/er/x.ts"),
            moved,
        ],
    );
    let changes = &list.sections[1];
    let folders: Vec<_> = changes
        .folders
        .iter()
        .map(|f| {
            (
                f.path.as_str(),
                f.name.as_str(),
                f.paths.clone(),
                f.act_title.as_str(),
            )
        })
        .collect();
    assert_eq!(
        folders,
        [
            (
                "deep/er",
                "deep/er",
                vec!["deep/er/x.ts".to_string()],
                "Stage Tree for 1 explicit path under deep/er"
            ),
            (
                "src",
                "src",
                vec!["src/a.ts".to_string(), "src/b.ts".to_string()],
                "Stage Tree for 2 explicit paths under src"
            ),
        ]
    );
    assert_eq!(
        changes.paths,
        ["z.ts", "src/b.ts", "src/a.ts", "deep/er/x.ts"]
    );
    assert_eq!(
        list.keys,
        [
            "staged:src/new.ts",
            "work:deep/er/x.ts",
            "work:src/a.ts",
            "work:src/b.ts",
            "work:z.ts"
        ]
    );
    let staged = &list.sections[0].folders[0].files[0];
    assert_eq!(staged.paths, ["old.ts", "src/new.ts"]);
    assert_eq!(staged.title, "old.ts → src/new.ts");
    assert_eq!(staged.name, "new.ts");
}

#[test]
fn conflicts_count_once_by_either_account() {
    for (overview, detail, count) in [
        (vec![], vec![], 0),
        (vec!["a"], vec![], 1),
        (vec![], vec![conflict("a")], 1),
        (vec!["a"], vec![conflict("a"), conflict("b")], 2),
    ] {
        let list = list("", &overview, detail);
        assert_eq!(list.conflicted, count, "{overview:?}");
        assert_eq!(
            list.conflict_help,
            format!("Resolve the {count} conflicted file(s) first — staging one marks it resolved")
        );
    }
}
