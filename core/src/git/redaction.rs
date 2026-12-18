//! Remote-endpoint spellings that Git may echo after transport parsing.

/// Replace a reviewed endpoint and the equivalent local spelling Git reports for `file://`.
/// The caller chooses the replacement because interface receipts and diagnostic traces use
/// different stable markers.
pub fn scrub_remote_endpoint(text: &str, endpoint: &str, replacement: &str) -> String {
    let mut scrubbed = text.replace(endpoint, replacement);
    if !endpoint
        .get(.."file://".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
    {
        return scrubbed;
    }

    let file_endpoint = &endpoint["file://".len()..];
    let decoded_endpoint = percent_decode(file_endpoint);
    for spelling in [file_endpoint, decoded_endpoint.as_str()] {
        if spelling.len() > 1 {
            scrubbed = scrubbed.replace(spelling, replacement);
        }
        if spelling
            .get(.."localhost".len())
            .is_some_and(|host| host.eq_ignore_ascii_case("localhost"))
        {
            let local_spelling = &spelling["localhost".len()..];
            if local_spelling.len() > 1 && local_spelling.starts_with('/') {
                scrubbed = scrubbed.replace(local_spelling, replacement);
            }
        }
    }
    scrubbed
}

fn percent_decode(text: &str) -> String {
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }

    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                decoded.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::scrub_remote_endpoint;

    #[test]
    fn file_urls_cover_gits_decoded_local_spelling() {
        let endpoint = "FiLe:///tmp/gitdash%20review-secret/repo.git";
        let error = "fatal: '/tmp/gitdash review-secret/repo.git' is not a repository";
        let scrubbed = scrub_remote_endpoint(error, endpoint, "<redacted>");
        assert_eq!(scrubbed, "fatal: '<redacted>' is not a repository");
        assert!(!scrubbed.contains("review-secret"));

        let localhost = "file://LOCALHOST/tmp/gitdash%20review-secret/repo.git";
        let scrubbed = scrub_remote_endpoint(error, localhost, "<redacted>");
        assert_eq!(scrubbed, "fatal: '<redacted>' is not a repository");
    }
}
