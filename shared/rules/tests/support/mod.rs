//! Reading the cases recorded from the TypeScript rules.

#![allow(dead_code, reason = "each test file uses some of it")]

use serde::de::DeserializeOwned;
use serde_json::Value;

pub struct Case(pub Value);

impl Case {
    pub fn label(&self) -> String {
        format!("{} — {}", self.0["fn"], self.0["name"])
    }

    pub fn arg<T: DeserializeOwned>(&self, at: usize) -> T {
        let value = self.0["args"][at].clone();
        serde_json::from_value(value).unwrap_or_else(|error| panic!("{}: {error}", self.label()))
    }

    pub fn now_millis(&self) -> i64 {
        self.0["context"]["now"].as_i64().expect("a clock") * 1_000
    }
}

/// Check every case of one file. `answer` gives `None` for a function that lives elsewhere, and
/// names it in `elsewhere`, so that nothing is skipped by accident.
pub fn check(topic: &str, elsewhere: &[&str], answer: impl Fn(&str, &Case) -> Option<Value>) {
    let path = format!("{}/tests/recorded/{topic}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).expect("the recorded cases");
    let file: Value = serde_json::from_str(&text).expect("valid JSON");
    let mut wrong = Vec::new();
    for case in file["cases"].as_array().expect("cases") {
        let case = Case(case.clone());
        let function = case.0["fn"].as_str().expect("a function name");
        match answer(function, &case) {
            Some(given) if given == case.0["result"] => {}
            Some(given) => wrong.push(format!(
                "{}\n  recorded {}\n  answered {given}",
                case.label(),
                case.0["result"]
            )),
            None => assert!(
                elsewhere.contains(&function),
                "{} is not checked",
                case.label()
            ),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
