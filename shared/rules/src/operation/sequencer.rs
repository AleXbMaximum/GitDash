//! A merge, rebase or similar that Git stopped part-way through.

/// `a rebase`, as it reads in the middle of a sentence.
pub fn phrase(operation: &str) -> String {
    match operation {
        "am" => "an am (applying patches)".to_string(),
        operation => format!("a {operation}"),
    }
}
