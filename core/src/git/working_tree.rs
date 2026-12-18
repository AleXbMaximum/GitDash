//! Read-only working-tree facts shared by fleet summaries and change details.

use super::command;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

/// Hash the exact staged delta without writing objects or refreshing the index.
/// Raw records include modes, object IDs and NUL-delimited paths, including non-UTF8 names.
pub(crate) fn index_identity(dir: &Path) -> Option<String> {
    staged_delta(dir).and_then(|delta| staged_identity(dir, &delta))
}

pub(crate) fn staged_delta(dir: &Path) -> Option<Vec<u8>> {
    let staged = command::run_raw(
        dir,
        &[
            "diff",
            "--cached",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "--no-ext-diff",
            "--ignore-submodules=none",
            "-z",
            "--",
        ],
    );
    staged.ok().then_some(staged.stdout)
}

pub(crate) fn staged_identity(dir: &Path, delta: &[u8]) -> Option<String> {
    let digest = command::run_raw_with_stdin(dir, &["hash-object", "--stdin"], delta);
    if !digest.ok() {
        return None;
    }
    let value = std::str::from_utf8(&digest.stdout).ok()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

const BINARY_PROBE_BYTES: usize = 8_000;
const DEFAULT_BIG_FILE_THRESHOLD: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextStats {
    pub lines: u64,
    pub binary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UntrackedText {
    pub path: Vec<u8>,
    pub stats: TextStats,
}

/// One untracked text analysis plus a bounded raw prefix for an empty-baseline diff.
///
/// The feature layer owns patch syntax. This layer keeps the filesystem read, Git attribute
/// policy and binary decision together so a content preview never disagrees with line churn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UntrackedTextPreview {
    pub path: Vec<u8>,
    pub stats: TextStats,
    pub prefix: Vec<u8>,
    pub prefix_truncated: bool,
    pub ends_with_lf: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TextAnalysis {
    stats: TextStats,
    prefix: Vec<u8>,
    prefix_truncated: bool,
    ends_with_lf: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiffAttribute {
    Auto,
    Text,
    Binary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RawDiffAttribute {
    Auto,
    Text,
    Binary,
    Driver(Vec<u8>),
}

/// Enumerate every Git-reported untracked path independently of `status.showUntrackedFiles`.
/// Ordinary directories expand to files; a nested repository remains one Git path atom.
pub fn untracked_paths(dir: &Path, pathspecs: &[String]) -> Result<Vec<Vec<u8>>, String> {
    let args = [
        "--literal-pathspecs",
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
        "--",
    ];
    let out = if pathspecs.is_empty() {
        command::run_raw(dir, &args)
    } else {
        let paths: Vec<PathBuf> = pathspecs.iter().map(PathBuf::from).collect();
        command::run_raw_with_paths(dir, &args, &paths)
    };
    if !out.ok() {
        return Err(reason("couldn't enumerate New files", &out.err_reason()));
    }
    parse_nul_paths(&out.stdout)
}

/// Every path Git reports as unmerged, optionally narrowed by literal caller paths.
///
/// The paths go to Git rather than being matched here, and that is the point of the
/// parameter: a caller asking "is anything I am about to touch conflicted?" hands over the
/// very arguments it would pass to the write. Global `--literal-pathspecs` keeps magic-looking
/// filenames exact while Git still applies its ordinary directory-prefix semantics.
///
/// NUL-delimited, like its siblings: the line form C-quotes any path holding a quote, a
/// newline or a non-ASCII byte, so a caller comparing the result against its own spelling
/// would miss exactly the paths hardest to notice.
pub fn conflicted_paths<D: command::GitCommandDirectory + ?Sized>(
    dir: &D,
    pathspecs: &[String],
) -> Result<Vec<String>, String> {
    let args = [
        "--literal-pathspecs",
        "diff",
        "-z",
        "--name-only",
        "--diff-filter=U",
        "--",
    ];
    let out = if pathspecs.is_empty() {
        command::run_raw(dir, &args)
    } else {
        let paths: Vec<PathBuf> = pathspecs.iter().map(PathBuf::from).collect();
        command::run_raw_with_paths(dir, &args, &paths)
    };
    if !out.ok() {
        return Err(reason(
            "couldn't ask Git which files are conflicted",
            &out.err_reason(),
        ));
    }
    parse_nul_paths(&out.stdout)?
        .into_iter()
        .map(|path| {
            String::from_utf8(path)
                .map_err(|_| "Git named a conflicted file this build cannot read".to_string())
        })
        .collect()
}

/// Count untracked text exactly once from an empty baseline.
///
/// `.gitattributes` and `diff.<driver>.binary` can force a path to text or binary. Automatic
/// paths use `core.bigFileThreshold` and Git's NUL-in-the-first-8000-bytes heuristic. Regular
/// text files are streamed, symlinks count their link text without following the target, and
/// directories or other special entries carry no text lines.
pub fn untracked_text(dir: &Path, paths: &[Vec<u8>]) -> Result<Vec<UntrackedText>, String> {
    Ok(analyze_untracked(dir, paths, None)?
        .into_iter()
        .map(|(path, analysis)| UntrackedText {
            path,
            stats: analysis.stats,
        })
        .collect())
}

/// Read untracked text once while retaining only what a bounded patch can possibly display.
///
/// Three extra raw bytes allow a UTF-8 scalar that begins at the cap to finish before the
/// feature layer applies the exact JSON-body ceiling at a character boundary.
pub fn untracked_text_previews(
    dir: &Path,
    paths: &[Vec<u8>],
    max_bytes: usize,
) -> Result<Vec<UntrackedTextPreview>, String> {
    let prefix_limit = max_bytes.saturating_add(3);
    Ok(analyze_untracked(dir, paths, Some(prefix_limit))?
        .into_iter()
        .map(|(path, analysis)| UntrackedTextPreview {
            path,
            stats: analysis.stats,
            prefix: analysis.prefix,
            prefix_truncated: analysis.prefix_truncated,
            ends_with_lf: analysis.ends_with_lf,
        })
        .collect())
}

fn analyze_untracked(
    dir: &Path,
    paths: &[Vec<u8>],
    prefix_limit: Option<usize>,
) -> Result<Vec<(Vec<u8>, TextAnalysis)>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let attributes = diff_attributes(dir, paths)?;
    let has_driver = attributes
        .iter()
        .any(|attribute| matches!(attribute, RawDiffAttribute::Driver(_)));
    let config = diff_config(dir, has_driver)?;
    paths
        .iter()
        .zip(attributes)
        .map(|(path, attribute)| {
            validate_relative(path)?;
            let relative = path_from_bytes(path);
            let attribute = config.resolve(attribute);
            let analysis = analyze_path(
                &dir.join(relative),
                attribute,
                config.big_file_threshold,
                prefix_limit,
            )
            .map_err(|error| format!("couldn't read New file {}: {error}", display_path(path)))?;
            Ok((path.clone(), analysis))
        })
        .collect()
}

pub fn display_path(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

fn reason(prefix: &str, detail: &str) -> String {
    if detail.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}: {detail}")
    }
}

fn parse_nul_paths(output: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if output.is_empty() {
        return Ok(Vec::new());
    }
    if output.last() != Some(&0) {
        return Err("git returned a truncated NUL-delimited path list".into());
    }
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for path in output[..output.len() - 1].split(|byte| *byte == 0) {
        if path.is_empty() {
            return Err("git returned an empty path record".into());
        }
        validate_relative(path)?;
        if seen.insert(path.to_vec()) {
            paths.push(path.to_vec());
        }
    }
    Ok(paths)
}

fn diff_attributes(dir: &Path, paths: &[Vec<u8>]) -> Result<Vec<RawDiffAttribute>, String> {
    let mut input = Vec::new();
    for path in paths {
        validate_relative(path)?;
        input.extend_from_slice(path);
        input.push(0);
    }
    let out = command::run_raw_with_stdin(dir, &["check-attr", "-z", "--stdin", "diff"], &input);
    if !out.ok() || !out.stderr.trim().is_empty() {
        return Err(reason(
            "couldn't read diff attributes for New files",
            &out.err_reason(),
        ));
    }
    parse_diff_attributes(&out.stdout, paths)
}

fn parse_diff_attributes(
    output: &[u8],
    paths: &[Vec<u8>],
) -> Result<Vec<RawDiffAttribute>, String> {
    if output.is_empty() || output.last() != Some(&0) {
        return Err("git returned malformed diff attributes".into());
    }
    let cells: Vec<&[u8]> = output[..output.len() - 1]
        .split(|byte| *byte == 0)
        .collect();
    let expected_cells = paths
        .len()
        .checked_mul(3)
        .ok_or_else(|| "diff attribute record count overflow".to_string())?;
    if cells.len() != expected_cells {
        return Err("git returned malformed diff attributes".into());
    }
    cells
        .chunks_exact(3)
        .zip(paths)
        .map(|(triple, expected_path)| {
            if triple[0] != expected_path || triple[1] != b"diff" {
                return Err("git returned malformed diff attributes".into());
            }
            Ok(match triple[2] {
                b"unspecified" => RawDiffAttribute::Auto,
                b"unset" => RawDiffAttribute::Binary,
                b"set" => RawDiffAttribute::Text,
                driver => RawDiffAttribute::Driver(driver.to_vec()),
            })
        })
        .collect()
}

struct DiffConfig {
    big_file_threshold: u64,
    driver_binary: HashMap<Vec<u8>, bool>,
}

impl DiffConfig {
    fn resolve(&self, attribute: RawDiffAttribute) -> DiffAttribute {
        match attribute {
            RawDiffAttribute::Auto => DiffAttribute::Auto,
            RawDiffAttribute::Text => DiffAttribute::Text,
            RawDiffAttribute::Binary => DiffAttribute::Binary,
            RawDiffAttribute::Driver(driver) => match self.driver_binary.get(&driver) {
                Some(true) => DiffAttribute::Binary,
                Some(false) => DiffAttribute::Text,
                None => DiffAttribute::Auto,
            },
        }
    }
}

fn diff_config(dir: &Path, has_driver: bool) -> Result<DiffConfig, String> {
    Ok(DiffConfig {
        big_file_threshold: big_file_threshold(dir)?,
        driver_binary: if has_driver {
            driver_binary_config(dir)?
        } else {
            HashMap::new()
        },
    })
}

fn big_file_threshold(dir: &Path) -> Result<u64, String> {
    let out = command::run_raw(dir, &["config", "--null", "--get", "core.bigFileThreshold"]);
    if out.code == 1 && out.stdout.is_empty() && out.stderr.trim().is_empty() {
        return Ok(DEFAULT_BIG_FILE_THRESHOLD);
    }
    if !out.ok() || !out.stderr.trim().is_empty() {
        return Err(reason(
            "couldn't read core.bigFileThreshold",
            &out.err_reason(),
        ));
    }
    if out.stdout.last() != Some(&0) || out.stdout[..out.stdout.len() - 1].contains(&0) {
        return Err("git returned malformed core.bigFileThreshold".into());
    }
    parse_git_unsigned(&out.stdout[..out.stdout.len() - 1])
        .ok_or_else(|| "git returned malformed core.bigFileThreshold".to_string())
}

/// Match Git's unsigned config-number syntax: C-style decimal/octal/hex input with an
/// optional k/m/g binary multiplier. Git permits leading whitespace and `+`, but neither a
/// negative sign nor trailing whitespace.
fn parse_git_unsigned(value: &[u8]) -> Option<u64> {
    let mut index = 0;
    while value.get(index).is_some_and(u8::is_ascii_whitespace) {
        index += 1;
    }
    match value.get(index) {
        Some(b'+') => index += 1,
        Some(b'-') | None => return None,
        _ => {}
    }

    let (base, digits_start) = if value.get(index) == Some(&b'0') {
        if matches!(value.get(index + 1), Some(b'x' | b'X'))
            && value
                .get(index + 2)
                .and_then(|byte| hex_digit(*byte))
                .is_some()
        {
            (16, index + 2)
        } else {
            (8, index)
        }
    } else {
        (10, index)
    };

    index = digits_start;
    let mut parsed = 0_u64;
    let mut saw_digit = false;
    while let Some(digit) = value.get(index).and_then(|byte| hex_digit(*byte)) {
        if digit >= base {
            break;
        }
        parsed = parsed
            .checked_mul(u64::from(base))?
            .checked_add(u64::from(digit))?;
        saw_digit = true;
        index += 1;
    }
    if !saw_digit {
        return None;
    }

    let multiplier = match &value[index..] {
        b"" => 1,
        b"k" | b"K" => 1024,
        b"m" | b"M" => 1024 * 1024,
        b"g" | b"G" => 1024 * 1024 * 1024,
        _ => return None,
    };
    parsed.checked_mul(multiplier)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn driver_binary_config(dir: &Path) -> Result<HashMap<Vec<u8>, bool>, String> {
    let out = command::run_raw(
        dir,
        &[
            "config",
            "--null",
            "--type=bool",
            "--get-regexp",
            r"^diff\..*\.binary$",
        ],
    );
    if out.code == 1 && out.stdout.is_empty() && out.stderr.trim().is_empty() {
        return Ok(HashMap::new());
    }
    if !out.ok() || !out.stderr.trim().is_empty() {
        return Err(reason(
            "couldn't read diff driver binary configuration",
            &out.err_reason(),
        ));
    }
    if out.stdout.is_empty() || out.stdout.last() != Some(&0) {
        return Err("git returned malformed diff driver binary configuration".into());
    }

    let mut drivers = HashMap::new();
    for record in out.stdout[..out.stdout.len() - 1].split(|byte| *byte == 0) {
        let separator = record
            .iter()
            .rposition(|byte| *byte == b'\n')
            .ok_or_else(|| "git returned malformed diff driver configuration".to_string())?;
        let key = &record[..separator];
        let value = &record[separator + 1..];
        let driver = key
            .strip_prefix(b"diff.")
            .and_then(|key| key.strip_suffix(b".binary"))
            .ok_or_else(|| "git returned malformed diff driver configuration".to_string())?;
        let binary = match value {
            b"true" => true,
            b"false" => false,
            _ => return Err("git returned malformed diff driver configuration".into()),
        };
        drivers.insert(driver.to_vec(), binary);
    }
    Ok(drivers)
}

fn analyze_path(
    path: &Path,
    attribute: DiffAttribute,
    big_file_threshold: u64,
    prefix_limit: Option<usize>,
) -> io::Result<TextAnalysis> {
    let metadata = fs::symlink_metadata(path)?;
    let file_type = metadata.file_type();
    if !file_type.is_file() && !file_type.is_symlink() {
        return Ok(TextAnalysis::default());
    }
    if file_type.is_symlink() {
        let target = fs::read_link(path)?;
        let bytes = os_bytes(target.as_os_str());
        return analyze_reader(&bytes[..], DiffAttribute::Text, prefix_limit);
    }
    if attribute == DiffAttribute::Binary {
        return Ok(TextAnalysis {
            stats: TextStats {
                lines: 0,
                binary: true,
            },
            ..TextAnalysis::default()
        });
    }
    let file = File::open(path)?;
    if attribute == DiffAttribute::Auto && file.metadata()?.len() > big_file_threshold {
        return Ok(TextAnalysis {
            stats: TextStats {
                lines: 0,
                binary: true,
            },
            ..TextAnalysis::default()
        });
    }
    analyze_reader(file, attribute, prefix_limit)
}

#[cfg(test)]
fn count_reader(reader: impl Read, attribute: DiffAttribute) -> io::Result<TextStats> {
    Ok(analyze_reader(reader, attribute, None)?.stats)
}

fn analyze_reader(
    mut reader: impl Read,
    attribute: DiffAttribute,
    prefix_limit: Option<usize>,
) -> io::Result<TextAnalysis> {
    let mut buffer = [0_u8; 64 * 1024];
    let mut inspected = 0_usize;
    let mut lines = 0_u64;
    let mut saw_byte = false;
    let mut last = 0_u8;
    let mut prefix = Vec::new();
    let mut prefix_truncated = false;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        if let Some(limit) = prefix_limit {
            let kept = limit.saturating_sub(prefix.len()).min(read);
            prefix.extend_from_slice(&buffer[..kept]);
            prefix_truncated |= kept < read;
        }
        for &byte in &buffer[..read] {
            if attribute == DiffAttribute::Auto && inspected < BINARY_PROBE_BYTES && byte == 0 {
                return Ok(TextAnalysis {
                    stats: TextStats {
                        lines: 0,
                        binary: true,
                    },
                    ..TextAnalysis::default()
                });
            }
            inspected = inspected.saturating_add(1);
            if byte == b'\n' {
                lines = lines.checked_add(1).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "text line count overflow")
                })?;
            }
            saw_byte = true;
            last = byte;
        }
    }
    if saw_byte && last != b'\n' {
        lines = lines.checked_add(1).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "text line count overflow")
        })?;
    }
    Ok(TextAnalysis {
        stats: TextStats {
            lines,
            binary: false,
        },
        prefix,
        prefix_truncated,
        ends_with_lf: saw_byte && last == b'\n',
    })
}

fn validate_relative(path: &[u8]) -> Result<(), String> {
    if path.is_empty() || path.contains(&0) {
        return Err("git returned an invalid working-tree path".into());
    }
    let path = path_from_bytes(path);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("git returned a path outside the working tree".into());
    }
    Ok(())
}

#[cfg(unix)]
fn path_from_bytes(path: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(OsStr::from_bytes(path))
}

#[cfg(not(unix))]
fn path_from_bytes(path: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(path).into_owned())
}

#[cfg(unix)]
fn os_bytes(value: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    value.as_bytes().to_vec()
}

#[cfg(not(unix))]
fn os_bytes(value: &OsStr) -> Vec<u8> {
    value.to_string_lossy().as_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::{
        count_reader, parse_diff_attributes, parse_git_unsigned, parse_nul_paths, untracked_paths,
        untracked_text, DiffAttribute, RawDiffAttribute, TextStats,
    };
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "gitdash-working-tree-{name}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&root).unwrap();
            let fixture = Self { root };
            fixture.git(&["init", "-b", "main"]);
            fixture.git(&["config", "user.email", "gitdash@example.invalid"]);
            fixture.git(&["config", "user.name", "GitDash Tests"]);
            std::fs::write(fixture.root.join("README.md"), "seed\n").unwrap();
            fixture.git(&["add", "README.md"]);
            fixture.git(&["commit", "-m", "seed"]);
            fixture
        }

        fn git(&self, args: &[&str]) {
            let output = Command::new("git")
                .arg("-C")
                .arg(&self.root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        fn git_in(&self, relative: &str, args: &[&str]) {
            let output = Command::new("git")
                .arg("-C")
                .arg(self.root.join(relative))
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git -C {relative} {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        fn write(&self, path: &str, contents: &[u8]) {
            let path = self.root.join(path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, contents).unwrap();
        }

        fn path(&self) -> &Path {
            &self.root
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn text_lines_cover_empty_terminated_unterminated_and_crlf_content() {
        for (bytes, lines) in [
            (b"".as_slice(), 0),
            (b"one\n".as_slice(), 1),
            (b"one".as_slice(), 1),
            (b"one\r\ntwo\r\n".as_slice(), 2),
            (b"one\r\ntwo".as_slice(), 2),
        ] {
            assert_eq!(
                count_reader(bytes, DiffAttribute::Auto).unwrap(),
                TextStats {
                    lines,
                    binary: false
                }
            );
        }
    }

    #[test]
    fn automatic_binary_detection_and_attribute_overrides_match_git_semantics() {
        assert_eq!(
            count_reader(b"text\0tail\n".as_slice(), DiffAttribute::Auto).unwrap(),
            TextStats {
                lines: 0,
                binary: true
            }
        );
        assert_eq!(
            count_reader(b"text\0tail\n".as_slice(), DiffAttribute::Text).unwrap(),
            TextStats {
                lines: 1,
                binary: false
            }
        );
    }

    #[test]
    fn unsigned_size_parser_matches_git_number_syntax_and_range() {
        for (value, expected) in [
            (b"0".as_slice(), 0),
            (b"+8".as_slice(), 8),
            (b" 8".as_slice(), 8),
            (b"010".as_slice(), 8),
            (b"0x10".as_slice(), 16),
            (b"8K".as_slice(), 8 * 1024),
            (b"8m".as_slice(), 8 * 1024 * 1024),
            (b"8G".as_slice(), 8 * 1024 * 1024 * 1024),
            (b"18446744073709551615".as_slice(), u64::MAX),
            (b"18014398509481983k".as_slice(), u64::MAX - 1023),
        ] {
            assert_eq!(parse_git_unsigned(value), Some(expected), "{value:?}");
        }
        for value in [
            b"".as_slice(),
            b"-0".as_slice(),
            b"08".as_slice(),
            b"8 ".as_slice(),
            b"8kb".as_slice(),
            b"1.5k".as_slice(),
            b"18446744073709551616".as_slice(),
            b"18014398509481984k".as_slice(),
        ] {
            assert_eq!(parse_git_unsigned(value), None, "{value:?}");
        }
    }

    #[test]
    fn nul_path_lists_preserve_control_and_non_utf8_bytes() {
        let paths = parse_nul_paths(b"new/a\n.txt\0new/\xff.bin\0").unwrap();
        assert_eq!(paths, [b"new/a\n.txt".to_vec(), b"new/\xff.bin".to_vec()]);
        assert!(parse_nul_paths(b"missing-final-nul").is_err());
    }

    #[test]
    fn diff_attribute_protocol_is_ordered_and_fail_closed() {
        let paths = [b"a".to_vec(), b"b".to_vec()];
        assert_eq!(
            parse_diff_attributes(b"a\0diff\0custom\0b\0diff\0unset\0", &paths).unwrap(),
            [
                RawDiffAttribute::Driver(b"custom".to_vec()),
                RawDiffAttribute::Binary,
            ]
        );
        assert!(parse_diff_attributes(b"b\0diff\0set\0a\0diff\0set\0", &paths).is_err());
        assert!(parse_diff_attributes(b"a\0diff\0set", &[b"a".to_vec()]).is_err());
        assert!(parse_diff_attributes(b"a\0other\0set\0", &[b"a".to_vec()]).is_err());
    }

    #[test]
    fn path_listing_expands_nested_files_despite_user_config() {
        let fixture = Fixture::new("nested");
        fixture.write("new/a.txt", b"one\n");
        fixture.write("new/deep/b.txt", b"two\n");
        fixture.git(&["config", "status.showUntrackedFiles", "no"]);

        let all = untracked_paths(fixture.path(), &[]).unwrap();
        assert!(all.contains(&b"new/a.txt".to_vec()), "{all:?}");
        assert!(all.contains(&b"new/deep/b.txt".to_vec()), "{all:?}");
        let scoped = untracked_paths(fixture.path(), &["new".into()]).unwrap();
        assert_eq!(scoped, all);
    }

    #[test]
    fn scoped_untracked_paths_treat_metacharacters_as_a_literal_filename() {
        let fixture = Fixture::new("literal-untracked");
        fixture.write("a[1].txt", b"literal\n");
        fixture.write("a1.txt", b"pattern match\n");

        let scoped = untracked_paths(fixture.path(), &["a[1].txt".into()]).unwrap();
        assert_eq!(scoped, [b"a[1].txt".to_vec()]);
    }

    #[test]
    fn nested_untracked_repository_remains_one_git_path_atom() {
        let fixture = Fixture::new("nested-repository");
        fixture.write("nested/inside.txt", b"inside\n");
        fixture.git_in("nested", &["init", "-b", "main"]);

        let paths = untracked_paths(fixture.path(), &[]).unwrap();
        assert_eq!(paths, [b"nested/".to_vec()]);
        let text = untracked_text(fixture.path(), &paths).unwrap();
        assert_eq!(text[0].stats, TextStats::default());
    }

    #[test]
    fn real_untracked_analysis_honors_attributes_and_text_edges() {
        let fixture = Fixture::new("text");
        fixture.write(
            ".gitattributes",
            b"forced-text.dat diff\nforced-binary.txt -diff\nauto-driver.dat diff=auto-driver\ndriver-binary.txt diff=binary-driver\ndriver-text.dat diff=text-driver\ncase-driver.dat diff=CaseDriver\n",
        );
        fixture.git(&["config", "diff.binary-driver.binary", "true"]);
        fixture.git(&["config", "diff.text-driver.binary", "false"]);
        fixture.git(&["config", "diff.CaseDriver.binary", "false"]);
        fixture.write("empty.txt", b"");
        fixture.write("unterminated.txt", b"one");
        fixture.write("crlf.txt", b"one\r\ntwo\r\n");
        fixture.write("auto-binary.dat", b"zero\0tail\n");
        fixture.write("forced-text.dat", b"zero\0tail\n");
        fixture.write("forced-binary.txt", b"plain\ntext\n");
        fixture.write("auto-driver.dat", b"zero\0tail\n");
        fixture.write("driver-binary.txt", b"plain\ntext\n");
        fixture.write("driver-text.dat", b"zero\0tail\n");
        fixture.write("case-driver.dat", b"zero\0tail\n");
        let paths = [
            b"empty.txt".to_vec(),
            b"unterminated.txt".to_vec(),
            b"crlf.txt".to_vec(),
            b"auto-binary.dat".to_vec(),
            b"forced-text.dat".to_vec(),
            b"forced-binary.txt".to_vec(),
            b"auto-driver.dat".to_vec(),
            b"driver-binary.txt".to_vec(),
            b"driver-text.dat".to_vec(),
            b"case-driver.dat".to_vec(),
        ];

        let files = untracked_text(fixture.path(), &paths).unwrap();
        let stats: Vec<TextStats> = files.into_iter().map(|file| file.stats).collect();
        assert_eq!(
            stats,
            [
                TextStats {
                    lines: 0,
                    binary: false
                },
                TextStats {
                    lines: 1,
                    binary: false
                },
                TextStats {
                    lines: 2,
                    binary: false
                },
                TextStats {
                    lines: 0,
                    binary: true
                },
                TextStats {
                    lines: 1,
                    binary: false
                },
                TextStats {
                    lines: 0,
                    binary: true
                },
                TextStats {
                    lines: 0,
                    binary: true
                },
                TextStats {
                    lines: 0,
                    binary: true
                },
                TextStats {
                    lines: 1,
                    binary: false
                },
                TextStats {
                    lines: 1,
                    binary: false
                },
            ]
        );
        assert!(
            untracked_text(fixture.path(), &[b"vanished.txt".to_vec()]).is_err(),
            "a missing file must invalidate an aggregate instead of becoming a known zero"
        );
    }

    #[test]
    fn automatic_classification_honors_git_big_file_threshold() {
        let fixture = Fixture::new("threshold");
        fixture.git(&["config", "core.bigFileThreshold", "8"]);
        fixture.write(
            ".gitattributes",
            b"forced.txt diff\ndriver.txt diff=text-driver\n",
        );
        fixture.git(&["config", "diff.text-driver.binary", "false"]);
        fixture.write("edge.txt", b"1234567\n");
        fixture.write("above.txt", b"12345678\n");
        fixture.write("forced.txt", b"12345678\n");
        fixture.write("driver.txt", b"12345678\n");

        let files = untracked_text(
            fixture.path(),
            &[
                b"edge.txt".to_vec(),
                b"above.txt".to_vec(),
                b"forced.txt".to_vec(),
                b"driver.txt".to_vec(),
            ],
        )
        .unwrap();
        assert_eq!(
            files.into_iter().map(|file| file.stats).collect::<Vec<_>>(),
            [
                TextStats {
                    lines: 1,
                    binary: false
                },
                TextStats {
                    lines: 0,
                    binary: true
                },
                TextStats {
                    lines: 1,
                    binary: false
                },
                TextStats {
                    lines: 1,
                    binary: false
                },
            ]
        );
    }

    #[test]
    fn malformed_attributes_and_binary_configuration_fail_closed() {
        let fixture = Fixture::new("malformed");
        fixture.write("bad.txt", b"one\n");
        fixture.write(".gitattributes", b"!bad.txt diff\n");
        assert!(untracked_text(fixture.path(), &[b"bad.txt".to_vec()]).is_err());

        fixture.write(".gitattributes", b"bad.txt diff=bad-driver\n");
        fixture.git(&["config", "diff.bad-driver.binary", "not-a-bool"]);
        assert!(untracked_text(fixture.path(), &[b"bad.txt".to_vec()]).is_err());

        fixture.git(&["config", "--unset", "diff.bad-driver.binary"]);
        fixture.git(&["config", "core.bigFileThreshold", "not-a-size"]);
        assert!(untracked_text(fixture.path(), &[b"bad.txt".to_vec()]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn attribute_stdin_preserves_raw_path_bytes() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let fixture = Fixture::new("raw-path");
        // macOS rejects ill-formed UTF-8 filenames at the filesystem boundary; the parser
        // test above still covers those bytes, while every Unix exercises an embedded LF.
        #[cfg(target_os = "macos")]
        let raw: &[u8] = b"odd-\nname.txt";
        #[cfg(not(target_os = "macos"))]
        let raw: &[u8] = b"odd-\xff\nname.txt";
        std::fs::write(fixture.path().join(OsStr::from_bytes(raw)), b"one\ntwo").unwrap();

        let files = untracked_text(fixture.path(), &[raw.to_vec()]).unwrap();
        assert_eq!(files[0].path, raw);
        assert_eq!(
            files[0].stats,
            TextStats {
                lines: 2,
                binary: false
            }
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_untracked_symlink_counts_its_link_text_without_following_the_target() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new("symlink");
        fixture.write(".gitattributes", b"link.txt -diff\n");
        fixture.git(&["config", "core.bigFileThreshold", "1"]);
        fixture.write("target.txt", b"one\ntwo\nthree\n");
        symlink("target.txt", fixture.path().join("link.txt")).unwrap();
        let files = untracked_text(fixture.path(), &[b"link.txt".to_vec()]).unwrap();
        assert_eq!(
            files[0].stats,
            TextStats {
                lines: 1,
                binary: false
            }
        );
    }
}
