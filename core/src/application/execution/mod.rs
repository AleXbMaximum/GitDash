//! How a request becomes work: the two schedulers, and the one way a result is recorded.

pub(crate) mod batch;
pub(crate) mod transfer;

use crate::domain::operation::OpResult;
use crate::support::log::Log;

/// Write one finished operation to the run log.
///
/// One function because there are two schedulers and the log has one format. They drifted
/// once already: the batch executor learned to record git's own words under the result,
/// and the transfer executor — which runs pull, push, sync and fetch, so almost every
/// transcript there is — kept writing the summary alone, while three documents said the
/// log holds what git said.
pub(crate) fn record(log: &Log, tag: &str, result: &OpResult) {
    log.write(&format!(
        "  [{tag}] {} — {}: {}",
        result.rel, result.status, result.message
    ));
    if let Some(said) = &result.git_says {
        for line in said.lines() {
            log.write_continuation(line);
        }
    }
}
