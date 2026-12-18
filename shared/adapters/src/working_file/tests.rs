use super::*;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEST_REPOSITORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct TestRepository {
    root: PathBuf,
}

impl TestRepository {
    fn new() -> Self {
        let repository = Self::without_marker();
        fs::create_dir(repository.root.join(".git")).unwrap();
        repository
    }

    fn without_marker() -> Self {
        let sequence = NEXT_TEST_REPOSITORY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "gitdash-working-file-test-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        Self { root }
    }

    fn root(&self) -> &str {
        self.root.to_str().unwrap()
    }

    fn write(&self, relative: &str, content: &[u8]) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for TestRepository {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn reads_bom_and_crlf_without_normalizing_bytes() {
    let repository = TestRepository::new();
    repository.write("notes.txt", b"\xef\xbb\xbfalpha\r\nbeta\r\n");

    let snapshot = FilesystemWorkingFile::default()
        .read(repository.root(), "notes.txt")
        .unwrap();

    assert_eq!(snapshot.content, "\u{feff}alpha\r\nbeta\r\n");
    assert_eq!(snapshot.byte_len, 16);
    assert!(snapshot.utf8_bom);
    assert_eq!(snapshot.line_ending, WorkingFileLineEnding::Crlf);
}

#[test]
fn classifies_mixed_line_endings_and_a_missing_final_newline() {
    let repository = TestRepository::new();
    repository.write("mixed.txt", b"alpha\r\nbeta\ngamma");

    let snapshot = FilesystemWorkingFile::default()
        .read(repository.root(), "mixed.txt")
        .unwrap();

    assert_eq!(snapshot.content, "alpha\r\nbeta\ngamma");
    assert_eq!(snapshot.line_ending, WorkingFileLineEnding::Mixed);
}

#[test]
fn rejects_absolute_traversal_and_git_metadata_paths() {
    let repository = TestRepository::new();
    repository.write("file.txt", b"safe");
    fs::write(repository.root.join(".git/config"), b"metadata").unwrap();
    let adapter = FilesystemWorkingFile::default();

    let absolute = repository
        .root
        .join("file.txt")
        .to_string_lossy()
        .into_owned();
    assert!(adapter.read("relative-repository", "file.txt").is_err());
    assert!(adapter.read(repository.root(), &absolute).is_err());
    assert!(adapter.read(repository.root(), "../file.txt").is_err());
    assert!(adapter.read(repository.root(), ".git/config").is_err());
    assert!(adapter.read(repository.root(), ".GIT/config").is_err());
}

#[test]
fn accepts_linked_worktree_gitdir_file_without_following_its_target() {
    let repository = TestRepository::without_marker();
    repository.write(".git", b"gitdir: ../metadata/worktrees/example\n");
    repository.write("file.txt", b"safe");

    let snapshot = FilesystemWorkingFile::default()
        .read(repository.root(), "file.txt")
        .unwrap();

    assert_eq!(snapshot.content, "safe");
}

#[test]
fn rejects_arbitrary_directories_bare_repositories_and_invalid_gitdir_files() {
    let arbitrary = TestRepository::without_marker();
    arbitrary.write("file.txt", b"safe");
    let arbitrary_error = FilesystemWorkingFile::default()
        .read(arbitrary.root(), "file.txt")
        .unwrap_err();
    assert!(arbitrary_error.contains("Git working-tree top-level"));

    let bare = TestRepository::without_marker();
    bare.write("HEAD", b"ref: refs/heads/main\n");
    fs::create_dir(bare.root.join("objects")).unwrap();
    bare.write("file.txt", b"safe");
    assert!(FilesystemWorkingFile::default()
        .read(bare.root(), "file.txt")
        .is_err());

    for marker in [
        b"not a marker\n".as_slice(),
        b"gitdir: \n",
        b"gitdir: one\ntwo\n",
    ] {
        let invalid = TestRepository::without_marker();
        invalid.write(".git", marker);
        invalid.write("file.txt", b"safe");
        assert!(FilesystemWorkingFile::default()
            .read(invalid.root(), "file.txt")
            .is_err());
    }
}

#[cfg(unix)]
#[test]
fn rejects_symbolic_link_git_markers() {
    use std::os::unix::fs::symlink;

    let repository = TestRepository::without_marker();
    fs::create_dir(repository.root.join("real-git-marker")).unwrap();
    symlink(
        repository.root.join("real-git-marker"),
        repository.root.join(".git"),
    )
    .unwrap();
    repository.write("file.txt", b"safe");

    assert!(FilesystemWorkingFile::default()
        .read(repository.root(), "file.txt")
        .is_err());
}

#[cfg(unix)]
#[test]
fn rejects_final_ancestor_and_repository_root_symbolic_links() {
    use std::os::unix::fs::symlink;

    let repository = TestRepository::new();
    repository.write("real/file.txt", b"safe");
    symlink(
        repository.root.join("real"),
        repository.root.join("linked-dir"),
    )
    .unwrap();
    symlink(
        repository.root.join("real/file.txt"),
        repository.root.join("linked-file.txt"),
    )
    .unwrap();
    let adapter = FilesystemWorkingFile::default();

    assert!(adapter
        .read(repository.root(), "linked-dir/file.txt")
        .is_err());
    assert!(adapter.read(repository.root(), "linked-file.txt").is_err());

    let linked_root = repository.root.with_extension("linked-root");
    symlink(&repository.root, &linked_root).unwrap();
    let result = adapter.read(linked_root.to_str().unwrap(), "real/file.txt");
    fs::remove_file(linked_root).unwrap();
    assert!(result.is_err());
}

#[test]
fn rejects_directories_binary_non_utf8_and_oversize_files() {
    let repository = TestRepository::new();
    fs::create_dir(repository.root.join("directory")).unwrap();
    repository.write("binary.dat", b"text\0bytes");
    repository.write("invalid.txt", &[0xff, 0xfe]);
    repository.write("large.txt", &vec![b'x'; MAX_WORKING_FILE_BYTES + 1]);
    let adapter = FilesystemWorkingFile::default();

    assert!(adapter.read(repository.root(), "directory").is_err());
    assert!(adapter.read(repository.root(), "binary.dat").is_err());
    assert!(adapter.read(repository.root(), "invalid.txt").is_err());
    assert!(adapter.read(repository.root(), "large.txt").is_err());
}

#[cfg(unix)]
#[test]
fn rejects_special_files() {
    use std::os::unix::net::UnixListener;

    let repository = TestRepository::new();
    let socket = repository.root.join("working-file.socket");
    let _listener = UnixListener::bind(&socket).unwrap();

    assert!(FilesystemWorkingFile::default()
        .read(repository.root(), "working-file.socket")
        .is_err());
}

#[cfg(unix)]
#[test]
fn unix_snapshots_advertise_guarded_atomic_saves() {
    let repository = TestRepository::new();
    repository.write("notes.txt", b"safe");

    let snapshot = FilesystemWorkingFile::default()
        .read(repository.root(), "notes.txt")
        .unwrap();

    assert_eq!(
        snapshot.save_capability,
        WorkingFileSaveCapability::GuardedAtomic
    );
}

#[cfg(windows)]
#[test]
fn windows_snapshots_are_read_only_and_save_fails_before_writing() {
    let repository = TestRepository::new();
    let path = repository.write("notes.txt", b"original");
    let adapter = FilesystemWorkingFile::default();
    let snapshot = adapter.read(repository.root(), "notes.txt").unwrap();

    assert!(matches!(
        snapshot.save_capability,
        WorkingFileSaveCapability::Unavailable { ref reason }
            if reason.contains("repository-bounded path handling")
    ));
    let error = adapter
        .save(repository.root(), "notes.txt", "original", "changed")
        .unwrap_err();

    assert_eq!(error, SAVE_UNAVAILABLE_REASON);
    assert_eq!(fs::read(path).unwrap(), b"original");
}

#[cfg(unix)]
#[test]
fn refuses_to_overwrite_an_external_change() {
    let repository = TestRepository::new();
    let path = repository.write("notes.txt", b"original\r\n");
    let adapter = FilesystemWorkingFile::default();
    let snapshot = adapter.read(repository.root(), "notes.txt").unwrap();
    fs::write(&path, b"external\r\n").unwrap();

    let error = adapter
        .save(
            repository.root(),
            "notes.txt",
            &snapshot.content,
            "editor\r\n",
        )
        .unwrap_err();

    assert!(error.contains("changed outside GitDash"));
    assert_eq!(fs::read(path).unwrap(), b"external\r\n");
}

#[cfg(unix)]
#[test]
fn ancestor_symlink_swap_cannot_redirect_a_save() {
    use std::os::unix::fs::symlink;

    let repository = TestRepository::new();
    repository.write("nested/notes.txt", b"original");
    let outside = TestRepository::new();
    let outside_path = outside.write("notes.txt", b"outside");
    let original_parent = repository.root.join("nested");
    let moved_parent = repository.root.join("opened-parent");

    let receipt = FilesystemWorkingFile::default()
        .save_guarded_with_commit_hook(
            repository.root(),
            "nested/notes.txt",
            "original",
            "saved",
            || {
                fs::rename(&original_parent, &moved_parent).map_err(|error| error.to_string())?;
                symlink(&outside.root, &original_parent).map_err(|error| error.to_string())?;
                Ok(())
            },
        )
        .unwrap();

    assert_eq!(receipt.snapshot.content, "saved");
    assert_eq!(fs::read(moved_parent.join("notes.txt")).unwrap(), b"saved");
    assert_eq!(fs::read(outside_path).unwrap(), b"outside");
}

#[cfg(unix)]
#[test]
fn repository_root_rename_cannot_redirect_an_open_save_capability() {
    use std::os::unix::fs::symlink;

    let repository = TestRepository::new();
    repository.write("notes.txt", b"original");
    let outside = TestRepository::new();
    let outside_path = outside.write("notes.txt", b"outside");
    let original_root = repository.root.clone();
    let moved_root = original_root.with_extension("opened-root");

    let receipt = FilesystemWorkingFile::default()
        .save_guarded_with_commit_hook(repository.root(), "notes.txt", "original", "saved", || {
            fs::rename(&original_root, &moved_root).map_err(|error| error.to_string())?;
            symlink(&outside.root, &original_root).map_err(|error| error.to_string())?;
            Ok(())
        })
        .unwrap();

    assert_eq!(receipt.snapshot.content, "saved");
    assert_eq!(fs::read(moved_root.join("notes.txt")).unwrap(), b"saved");
    assert_eq!(fs::read(outside_path).unwrap(), b"outside");

    fs::remove_file(&original_root).unwrap();
    fs::rename(&moved_root, &original_root).unwrap();
}

#[cfg(unix)]
#[test]
fn final_symlink_swap_is_replaced_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let repository = TestRepository::new();
    let target = repository.write("notes.txt", b"original");
    let displaced = repository.root.join("displaced-notes.txt");
    let outside = TestRepository::new();
    let outside_path = outside.write("outside.txt", b"outside");

    let receipt = FilesystemWorkingFile::default()
        .save_guarded_with_commit_hook(repository.root(), "notes.txt", "original", "saved", || {
            fs::rename(&target, &displaced).map_err(|error| error.to_string())?;
            symlink(&outside_path, &target).map_err(|error| error.to_string())?;
            Ok(())
        })
        .unwrap();

    assert_eq!(receipt.snapshot.content, "saved");
    assert_eq!(fs::read(&target).unwrap(), b"saved");
    assert!(!fs::symlink_metadata(&target)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read(displaced).unwrap(), b"original");
    assert_eq!(fs::read(outside_path).unwrap(), b"outside");
}

#[cfg(unix)]
#[test]
fn temporary_name_swap_is_rejected_without_following_the_substitute() {
    use std::os::unix::fs::symlink;

    let repository = TestRepository::new();
    let target = repository.write("notes.txt", b"original");
    let outside = TestRepository::new();
    let outside_path = outside.write("outside.txt", b"outside");
    let displaced_temporary = repository.root.join("displaced-temporary");

    let error = FilesystemWorkingFile::default()
        .save_guarded_with_commit_hook(repository.root(), "notes.txt", "original", "saved", || {
            let temporary = fs::read_dir(&repository.root)
                .map_err(|error| error.to_string())?
                .filter_map(Result::ok)
                .find(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".gitdash-working-file-")
                })
                .ok_or_else(|| "temporary working file was not found".to_owned())?
                .path();
            fs::rename(&temporary, &displaced_temporary).map_err(|error| error.to_string())?;
            symlink(&outside_path, temporary).map_err(|error| error.to_string())?;
            Ok(())
        })
        .unwrap_err();

    assert!(error.contains("directory entry changed before replacement"));
    assert_eq!(fs::read(target).unwrap(), b"original");
    assert_eq!(fs::read(displaced_temporary).unwrap(), b"saved");
    assert_eq!(fs::read(outside_path).unwrap(), b"outside");
}

#[cfg(unix)]
#[test]
fn save_preserves_mode_bits_and_exact_bom_crlf_bytes() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let repository = TestRepository::new();
    let path = repository.write("script.txt", b"\xef\xbb\xbfold\r\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o754)).unwrap();
    let adapter = FilesystemWorkingFile::default();
    let before = adapter.read(repository.root(), "script.txt").unwrap();

    let saved = adapter
        .save(
            repository.root(),
            "script.txt",
            &before.content,
            "\u{feff}new\r\nline\r\n",
        )
        .unwrap();

    let expected = b"\xef\xbb\xbfnew\r\nline\r\n";
    assert_eq!(fs::read(&path).unwrap(), expected);
    assert_eq!(saved.snapshot.content.as_bytes(), expected);
    assert_eq!(saved.snapshot.line_ending, WorkingFileLineEnding::Crlf);
    assert!(saved.snapshot.utf8_bom);
    assert!(saved.warnings.is_empty());
    assert_eq!(fs::metadata(path).unwrap().mode() & 0o777, 0o754);
}

#[cfg(unix)]
#[test]
fn save_preserves_read_only_mode_after_opening_the_temporary_file() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let repository = TestRepository::new();
    let path = repository.write("readonly.txt", b"original");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();

    let saved = FilesystemWorkingFile::default()
        .save(repository.root(), "readonly.txt", "original", "saved")
        .unwrap();

    assert_eq!(saved.snapshot.content, "saved");
    assert!(saved.warnings.is_empty());
    assert_eq!(fs::read(&path).unwrap(), b"saved");
    assert_eq!(fs::metadata(path).unwrap().mode() & 0o777, 0o444);
}

#[cfg(unix)]
#[test]
fn guarded_save_rejects_normalized_expected_bom_and_crlf() {
    let repository = TestRepository::new();
    let path = repository.write("notes.txt", b"\xef\xbb\xbforiginal\r\n");
    let adapter = FilesystemWorkingFile::default();

    let error = adapter
        .save(repository.root(), "notes.txt", "original\n", "editor\n")
        .unwrap_err();

    assert!(error.contains("changed outside GitDash"));
    assert_eq!(fs::read(path).unwrap(), b"\xef\xbb\xbforiginal\r\n");
}

#[cfg(unix)]
#[test]
fn save_rejects_oversize_new_content() {
    let repository = TestRepository::new();
    let path = repository.write("notes.txt", b"original");
    let adapter = FilesystemWorkingFile::default();

    assert!(adapter
        .save(
            repository.root(),
            "notes.txt",
            "original",
            &"x".repeat(MAX_WORKING_FILE_BYTES + 1),
        )
        .is_err());
    assert_eq!(fs::read(path).unwrap(), b"original");
}

#[cfg(unix)]
#[test]
fn successful_save_leaves_no_same_directory_temporary_file() {
    let repository = TestRepository::new();
    let path = repository.write("notes.txt", b"original");
    let adapter = FilesystemWorkingFile::default();

    adapter
        .save(repository.root(), "notes.txt", "original", "editor")
        .unwrap();

    let names: Vec<_> = fs::read_dir(&repository.root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(names
        .iter()
        .all(|name| !name.to_string_lossy().starts_with(".gitdash-working-file-")));
    assert_eq!(fs::read(path).unwrap(), b"editor");
}

#[test]
fn post_replace_failures_return_the_known_saved_receipt_and_still_try_readback() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let known = snapshot("notes.txt", b"saved".to_vec()).unwrap();
    let read_attempted = AtomicBool::new(false);

    let receipt = receipt_after_replace(
        known.clone(),
        || Err(io::Error::other("directory sync failed")),
        || {
            read_attempted.store(true, Ordering::Relaxed);
            Err("readback failed".to_owned())
        },
    );

    assert!(read_attempted.load(Ordering::Relaxed));
    assert_eq!(receipt.snapshot, known);
    assert_eq!(receipt.warnings.len(), 2);
    assert!(matches!(
        &receipt.warnings[0],
        WorkingFileSaveWarning::DirectoryDurabilityUnconfirmed { message }
            if message.contains("directory sync failed")
    ));
    assert!(matches!(
        &receipt.warnings[1],
        WorkingFileSaveWarning::ReadBackFailed { message }
            if message.contains("readback failed")
    ));
}

#[test]
fn post_replace_receipt_prefers_a_successful_readback() {
    let known = snapshot("notes.txt", b"saved".to_vec()).unwrap();
    let observed = snapshot("notes.txt", b"external-follow-up".to_vec()).unwrap();

    let receipt = receipt_after_replace(known, || Ok(()), || Ok(observed.clone()));

    assert_eq!(receipt.snapshot, observed);
    assert_eq!(
        receipt.warnings,
        vec![WorkingFileSaveWarning::ChangedAfterSave]
    );
}
