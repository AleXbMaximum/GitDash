//! Incremental framing for the engine's bulk JSON stream.
//!
//! The engine flushes one repository object at a time inside a surrounding array. This
//! scanner recognizes each complete top-level object without waiting for the array to close,
//! while keeping braces and escapes inside strings out of the structural count.

/// Slice top-level JSON objects out of a byte stream by balancing braces, correctly skipping
/// braces and escapes inside strings.
///
/// The engine's bulk output has the shape `[{…},{…},…]`, where the brackets and commas sit
/// outside the objects and the scanner naturally ignores them.
#[derive(Default)]
pub(super) struct ObjectScanner {
    /// How far objects have already been sliced. Between two complete objects the state is
    /// necessarily "depth 0, not inside a string", so restarting the scan from here is
    /// safe, at the cost of rescanning the one object still being read.
    scanned: usize,
}

impl ObjectScanner {
    pub(super) fn take_ready(&mut self, buf: &[u8]) -> Vec<String> {
        let mut found = Vec::new();
        let mut depth = 0usize;
        let mut start = None;
        let mut in_string = false;
        let mut escaped = false;

        let mut i = self.scanned;
        while i < buf.len() {
            let c = buf[i];
            if escaped {
                escaped = false;
            } else if in_string {
                match c {
                    b'\\' => escaped = true,
                    b'"' => in_string = false,
                    _ => {}
                }
            } else {
                match c {
                    b'"' => in_string = true,
                    b'{' => {
                        if depth == 0 {
                            start = Some(i);
                        }
                        depth += 1;
                    }
                    b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            if let Some(s) = start.take() {
                                found.push(String::from_utf8_lossy(&buf[s..=i]).into_owned());
                                self.scanned = i + 1;
                            }
                        }
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scanner is fed the **cumulative** buffer on every read, never just the new bytes.
    /// That is what makes restarting from `scanned` correct, and it is the invariant most
    /// likely to be broken by someone optimising the read loop, so the helper models the
    /// real caller rather than letting each test choose.
    fn feed(scanner: &mut ObjectScanner, buf: &mut Vec<u8>, chunk: &str) -> Vec<String> {
        buf.extend_from_slice(chunk.as_bytes());
        scanner.take_ready(buf)
    }

    #[test]
    fn a_complete_object_is_handed_over_as_soon_as_it_closes() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        assert_eq!(
            feed(&mut s, &mut buf, r#"[{"rel":"a"},"#),
            vec![r#"{"rel":"a"}"#],
            "the surrounding brackets and commas sit outside every object, at depth 0, so \
             they are ignored without needing a rule of their own"
        );
    }

    #[test]
    fn an_object_split_across_reads_is_held_back_until_it_is_whole() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        assert!(
            feed(&mut s, &mut buf, r#"[{"rel":"a","#).is_empty(),
            "half an object is not a result. Emitting it would put invalid JSON in front of \
             the UI, which is how a scan of sixty repositories dies on the fifth."
        );
        assert_eq!(
            feed(&mut s, &mut buf, r#""ahead":1}"#),
            vec![r#"{"rel":"a","ahead":1}"#],
            "and the same object arrives complete once the rest of it does — this is what \
             lets each repository's row appear as it finishes instead of after the batch"
        );
    }

    #[test]
    fn braces_inside_a_string_do_not_close_an_object() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        let line = r#"{"message":"fixed }{ braces"}"#;
        assert_eq!(
            feed(&mut s, &mut buf, line),
            vec![line],
            "git error text and commit messages contain braces. Counting them would cut an \
             object in half and hand the UI two pieces of invalid JSON."
        );
    }

    #[test]
    fn an_escaped_quote_does_not_end_a_string() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        let line = r#"{"message":"he said \"} {\" once"}"#;
        assert_eq!(
            feed(&mut s, &mut buf, line),
            vec![line],
            "a quoted quote leaves the scanner inside the string, so the braces after it stay \
             invisible. Windows paths reach here as \\\\ pairs for the same reason."
        );
    }

    #[test]
    fn a_trailing_backslash_inside_a_string_does_not_swallow_the_closing_quote() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        let line = r#"{"path":"C:\\code\\x"}"#;
        assert_eq!(
            feed(&mut s, &mut buf, line),
            vec![line],
            "every path this engine emits on Windows ends up looking like this. The escape \
             flag has to clear after exactly one byte, or the closing quote is eaten and the \
             object never closes."
        );
    }

    #[test]
    fn several_objects_in_one_read_all_come_back_in_order() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        assert_eq!(
            feed(&mut s, &mut buf, r#"[{"rel":"a"},{"rel":"b"},{"rel":"c"}]"#),
            vec![r#"{"rel":"a"}"#, r#"{"rel":"b"}"#, r#"{"rel":"c"}"#],
            "a fast engine can finish several repositories between two reads, and the listing \
             order is the scan order"
        );
    }

    #[test]
    fn an_object_already_handed_over_is_never_handed_over_twice() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        assert_eq!(feed(&mut s, &mut buf, r#"[{"rel":"a"}"#).len(), 1);
        assert!(
            feed(&mut s, &mut buf, "").is_empty(),
            "`scanned` advances only past a completed object, so re-reading the same \
             cumulative buffer produces nothing new. Lose this and every row in the listing \
             appears twice."
        );
        assert_eq!(
            feed(&mut s, &mut buf, r#",{"rel":"b"}]"#),
            vec![r#"{"rel":"b"}"#],
            "only what arrived since"
        );
    }

    #[test]
    fn a_nested_object_closes_with_its_parent_and_not_before() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        let line = r#"{"rel":"a","extra":{"deleted":["x"]}}"#;
        assert_eq!(
            feed(&mut s, &mut buf, line),
            vec![line],
            "OpResult carries a structured `extra` payload, so nesting is normal. Splitting \
             on the inner closing brace would deliver the outer object truncated."
        );
    }

    #[test]
    fn a_stray_closing_brace_is_swallowed_rather_than_underflowing() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        assert!(
            feed(&mut s, &mut buf, "}}").is_empty(),
            "depth uses saturating_sub. In release this would wrap to usize::MAX and the \
             scanner would never emit anything again; in debug it would panic and take the \
             window with it. Nothing the engine writes looks like this, which is exactly why \
             it is worth pinning."
        );
        assert_eq!(
            feed(&mut s, &mut buf, r#"{"rel":"a"}"#),
            vec![r#"{"rel":"a"}"#],
            "and it recovers on the next real object"
        );
    }

    #[test]
    fn multibyte_text_survives_being_scanned_as_bytes() {
        let mut s = ObjectScanner::default();
        let mut buf = Vec::new();
        let line = r#"{"rel":"日本語/プロジェクト","message":"café ☕"}"#;
        assert_eq!(
            feed(&mut s, &mut buf, line),
            vec![line],
            "UTF-8 continuation bytes are all >= 0x80 and so can never be mistaken for a \
             quote, brace or backslash. Slicing only ever happens between matched braces, so \
             a character cannot be cut in half."
        );
    }
}
