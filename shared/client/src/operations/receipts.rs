//! What the last operation said about each repository.

use crate::api::patch::Change;
use gitdash_rules::operation::receipt::{Receipt, Tone};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::Duration;

/// How long good news stays. A warning or a failure stays until something replaces it.
pub(super) const KEPT: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct Receipts {
    by_path: BTreeMap<String, Entry>,
    touched: BTreeSet<String>,
    /// Where the last operation did not go well.
    problems: HashSet<String>,
    problems_changed: bool,
}

struct Entry {
    receipt: Receipt,
    expires: Option<Duration>,
}

impl Receipts {
    /// Its time starts with [`Receipts::settle`], so a receipt from early in a long batch is still
    /// there when the batch ends.
    pub(crate) fn record(&mut self, receipt: Receipt) {
        self.put(receipt, None);
    }

    /// Swap the words of a receipt without giving it more time.
    pub(crate) fn replace(&mut self, receipt: Receipt) {
        let expires = self
            .by_path
            .get(&receipt.path)
            .and_then(|entry| entry.expires);
        self.put(receipt, expires);
    }

    pub(crate) fn clear(&mut self, paths: &[String]) {
        for path in paths {
            self.remove(path);
        }
    }

    /// Start the clock on finished receipts that can expire. True when there are any, and the
    /// caller then has to call [`Receipts::expire`] after [`KEPT`].
    pub(super) fn settle(&mut self, now: Duration) -> bool {
        let mut any = false;
        for entry in self.by_path.values_mut() {
            let passes = matches!(entry.receipt.tone, Tone::Ok | Tone::Neutral);
            if passes && entry.expires.is_none() {
                entry.expires = Some(now + KEPT);
                any = true;
            }
        }
        any
    }

    pub(super) fn expire(&mut self, now: Duration) {
        let over: Vec<String> = self
            .by_path
            .iter()
            .filter(|(_, entry)| entry.expires.is_some_and(|expires| expires <= now))
            .map(|(path, _)| path.clone())
            .collect();
        self.clear(&over);
    }

    pub(super) fn take_change(&mut self) -> Option<Change> {
        if self.touched.is_empty() {
            return None;
        }
        let (kept, removed): (Vec<_>, Vec<_>) = std::mem::take(&mut self.touched)
            .into_iter()
            .partition(|path| self.by_path.contains_key(path));
        Some(Change::Receipts {
            changed: kept
                .iter()
                .filter_map(|path| self.by_path.get(path))
                .map(|entry| entry.receipt.clone())
                .collect(),
            removed,
        })
    }

    pub(crate) fn problems(&self) -> &HashSet<String> {
        &self.problems
    }

    /// Whether a problem came or went since this was last asked. The list depends on those alone,
    /// so it is not made again for every repository of a batch that went well.
    pub(crate) fn take_problems_changed(&mut self) -> bool {
        std::mem::take(&mut self.problems_changed)
    }

    pub(super) fn touch_all(&mut self) {
        self.touched.extend(self.by_path.keys().cloned());
    }

    fn put(&mut self, receipt: Receipt, expires: Option<Duration>) {
        let path = receipt.path.clone();
        self.touched.insert(path.clone());
        self.problems_changed |= match receipt.tone {
            Tone::Warning | Tone::Failed => self.problems.insert(path.clone()),
            Tone::Ok | Tone::Neutral => self.problems.remove(&path),
        };
        self.by_path.insert(path, Entry { receipt, expires });
    }

    fn remove(&mut self, path: &str) {
        if self.by_path.remove(path).is_some() {
            self.touched.insert(path.to_string());
            self.problems_changed |= self.problems.remove(path);
        }
    }
}
