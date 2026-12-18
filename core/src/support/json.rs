//! Minimal JSON output for the dependency-free engine.
//!
//! The engine writes but never reads JSON. Control characters are escaped rather than
//! deleted so Git's original messages survive the wire format.

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 10);
    out.push('"');
    out.push_str(&escape(s));
    out.push('"');
    out
}

pub fn array<S: AsRef<str>>(items: &[S]) -> String {
    let mut out = String::from("[");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&string(item.as_ref()));
    }
    out.push(']');
    out
}

pub fn raw_array<S: AsRef<str>>(items: &[S]) -> String {
    let mut out = String::from("[");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(item.as_ref());
    }
    out.push(']');
    out
}

/// Chain fields into a JSON object without an intermediate model.
pub struct Obj {
    buf: String,
    first: bool,
}

impl Obj {
    pub fn new() -> Self {
        Obj {
            buf: String::from("{"),
            first: true,
        }
    }

    fn key(&mut self, k: &str) {
        if !self.first {
            self.buf.push(',');
        }
        self.first = false;
        self.buf.push_str(&string(k));
        self.buf.push(':');
    }

    pub fn s(mut self, k: &str, v: &str) -> Self {
        self.key(k);
        self.buf.push_str(&string(v));
        self
    }

    pub fn n(mut self, k: &str, v: i64) -> Self {
        self.key(k);
        self.buf.push_str(&v.to_string());
        self
    }

    pub fn b(mut self, k: &str, v: bool) -> Self {
        self.key(k);
        self.buf.push_str(if v { "true" } else { "false" });
        self
    }

    pub fn arr<S: AsRef<str>>(mut self, k: &str, v: &[S]) -> Self {
        self.key(k);
        self.buf.push_str(&array(v));
        self
    }

    /// Insert a fragment the caller already guarantees is valid JSON.
    pub fn raw(mut self, k: &str, v: &str) -> Self {
        self.key(k);
        self.buf.push_str(v);
        self
    }

    pub fn done(mut self) -> String {
        self.buf.push('}');
        self.buf
    }
}

impl Default for Obj {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_json_string_contents() {
        let cases = [
            (r"C:\Users\x\Code", r"C:\\Users\\x\\Code"),
            ("say \"hi\"", r#"say \"hi\""#),
            ("a\nb", r"a\nb"),
            ("a\rb", r"a\rb"),
            ("a\tb", r"a\tb"),
            (r"a\b", r"a\\b"),
            ("fatal: one\nfatal: two", r"fatal: one\nfatal: two"),
            ("a\u{1}b", r"a\u0001b"),
            ("\u{1f}", r"\u001f"),
            ("日本語のファイル", "日本語のファイル"),
            ("café ☕", "café ☕"),
            ("a\u{7f}b", "a\u{7f}b"),
        ];
        for (input, expected) in cases {
            assert_eq!(escape(input), expected, "{input:?}");
        }
    }

    #[test]
    fn wraps_complete_strings() {
        assert_eq!(string("a\"b"), r#""a\"b""#);
        assert_eq!(string(""), r#""""#);
    }

    #[test]
    fn builds_string_and_raw_arrays() {
        assert_eq!(array::<&str>(&[]), "[]");
        assert_eq!(raw_array::<&str>(&[]), "[]");
        assert_eq!(
            array(&["main", "feature/a\"b"]),
            r#"["main","feature/a\"b"]"#
        );
        assert_eq!(
            raw_array(&["{\"a\":1}", "{\"b\":2}"]),
            "[{\"a\":1},{\"b\":2}]"
        );
    }

    #[test]
    fn builds_object_fields_and_raw_payloads() {
        assert_eq!(Obj::new().done(), "{}");
        assert_eq!(
            Obj::new()
                .s("path", "/tmp/x")
                .n("ahead", 3)
                .b("dirty", true)
                .done(),
            r#"{"path":"/tmp/x","ahead":3,"dirty":true}"#
        );
        assert_eq!(Obj::new().s("a\"b", "v").done(), r#"{"a\"b":"v"}"#);
        assert_eq!(Obj::new().n("behind", -1).done(), r#"{"behind":-1}"#);
        assert_eq!(
            Obj::new()
                .s("rel", "x")
                .raw("extra", r#"{"deleted":["a"]}"#)
                .done(),
            r#"{"rel":"x","extra":{"deleted":["a"]}}"#
        );
    }
}
