//! Feature-owned boundary that keeps remote endpoints out of operation receipts.

use crate::domain::operation::OpResult;
use crate::git;
use crate::git::output::Out;

pub fn scrub_text(text: &str, endpoint: &str) -> String {
    scrub_text_for_endpoints(text, [endpoint])
}

pub fn scrub_text_for_endpoints<'a>(
    text: &str,
    endpoints: impl IntoIterator<Item = &'a str>,
) -> String {
    endpoints
        .into_iter()
        .filter(|endpoint| !endpoint.is_empty())
        .fold(text.to_string(), |scrubbed, endpoint| {
            git::redaction::scrub_remote_endpoint(&scrubbed, endpoint, "<reviewed remote URL>")
        })
}

pub fn failure_reason(out: &Out, endpoint: &str) -> String {
    failure_reason_for_endpoints(out, [endpoint], None)
}

pub fn failure_reason_within(out: &Out, endpoint: &str, timeout: u64) -> String {
    failure_reason_for_endpoints(out, [endpoint], Some(timeout))
}

pub fn failure_reason_within_endpoints<'a>(
    out: &Out,
    endpoints: impl IntoIterator<Item = &'a str>,
    timeout: u64,
) -> String {
    failure_reason_for_endpoints(out, endpoints, Some(timeout))
}

fn failure_reason_for_endpoints<'a>(
    out: &Out,
    endpoints: impl IntoIterator<Item = &'a str>,
    timeout: Option<u64>,
) -> String {
    if out.timed_out {
        return timeout
            .map(|seconds| format!("timed out (>{seconds}s)"))
            .unwrap_or_else(|| "timed out".to_string());
    }
    let diagnostic = if out.stderr.trim().is_empty() {
        &out.stdout
    } else {
        &out.stderr
    };
    // Endpoint replacement precedes the diagnostic length cap. Once a URL or decoded
    // `file://` path has been truncated, matching it to the reviewed endpoint is unsafe.
    let scrubbed = scrub_text_for_endpoints(diagnostic, endpoints);
    let reason = git::output::extract_error(&scrubbed);
    if reason.trim().is_empty() {
        "unknown error".to_string()
    } else {
        reason
    }
}

pub fn scrub_result(mut result: OpResult, endpoint: &str) -> OpResult {
    result.message = scrub_text(&result.message, endpoint);
    result.git_says = result.git_says.map(|text| scrub_text(&text, endpoint));
    result
}

#[cfg(test)]
mod tests {
    use super::failure_reason_within;
    use crate::git::output::Out;

    #[test]
    fn long_file_endpoint_is_scrubbed_before_the_error_summary_is_bounded() {
        let marker = "gitdash-remote-private-prefix-that-must-never-reach-a-receipt";
        let endpoint = format!(
            "file:///tmp/{marker}/a-very-long-directory-name-that-pushes-the-endpoint-past-the-diagnostic-limit/repo.git"
        );
        let decoded = endpoint.trim_start_matches("file://");
        let out = Out {
            code: 128,
            stdout: String::new(),
            stderr: format!("fatal: '{decoded}' does not appear to be a git repository\n"),
            timed_out: false,
        };

        let reason = failure_reason_within(&out, &endpoint, 60);

        assert!(reason.contains("<reviewed remote URL>"), "{reason}");
        assert!(!reason.contains(marker), "{reason}");
        assert!(!reason.contains(decoded), "{reason}");
    }
}
