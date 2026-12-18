//! Pure branch-cleanup facts shared by the read and command sides of the feature.

/// Branches with these names are never touched, under any circumstances.
pub const PROTECTED: [&str; 5] = ["main", "master", "develop", "trunk", "HEAD"];

pub struct Candidate {
    pub name: String,
    /// `merged` means already merged into the default branch; `gone` also has no upstream.
    pub reason: &'static str,
}

/// What may safely be deleted, plus gone-but-unmerged branches that can only be reported.
pub struct Cleanup {
    pub candidates: Vec<Candidate>,
    pub held_back: Vec<String>,
}
