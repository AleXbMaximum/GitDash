//! Typed identities shared by remote queries and commands.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteRefExpectation {
    Absent,
    Exact(String),
}

impl RemoteRefExpectation {
    pub fn describe(&self) -> String {
        match self {
            Self::Absent => "absent".to_string(),
            Self::Exact(oid) => format!("at {}", short_oid(oid)),
        }
    }

    pub fn lease(&self, destination_ref: &str) -> String {
        match self {
            Self::Absent => format!("--force-with-lease={destination_ref}:"),
            Self::Exact(oid) => format!("--force-with-lease={destination_ref}:{oid}"),
        }
    }
}

pub fn short_oid(oid: &str) -> String {
    oid.chars().take(12).collect()
}
