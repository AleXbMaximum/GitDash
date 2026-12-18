//! Small phrases many sentences are built from.

/// An English count. An irregular plural is written out where it is needed.
pub fn counted(count: i64, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

pub fn commits(count: i64) -> String {
    counted(count, "commit")
}

pub fn repositories(count: i64) -> String {
    match count {
        1 => "1 repository".to_string(),
        _ => format!("{count} repositories"),
    }
}

/// The eight-character commit name that push, pull and sync use.
pub fn short_oid(oid: &str) -> &str {
    match oid.char_indices().nth(8) {
        Some((end, _)) => &oid[..end],
        None => oid,
    }
}

pub fn added(lines: i64) -> String {
    format!("+{lines}")
}

/// The minus sign is U+2212, as wide as `+`.
pub fn removed(lines: i64) -> String {
    format!("\u{2212}{lines}")
}

/// Lines added and removed, empty when there are none.
pub fn churn(insertions: i64, deletions: i64) -> String {
    let insertions = (insertions > 0).then(|| added(insertions));
    let deletions = (deletions > 0).then(|| removed(deletions));
    let parts: Vec<String> = insertions.into_iter().chain(deletions).collect();
    parts.join(" ")
}

/// A count for a narrow button: `1234` is `1.2K`.
pub fn compact_count(count: i64) -> String {
    for (size, letter) in [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")] {
        // 999.95 thousand is already "1M" once it is rounded.
        if count >= size || (size > 1_000 && count * 20 >= size * 20 - size / 1_000) {
            let tenths = (count * 10 + size / 2) / size;
            return match tenths % 10 {
                0 => format!("{}{letter}", tenths / 10),
                tenth => format!("{}.{tenth}{letter}", tenths / 10),
            };
        }
    }
    count.to_string()
}
