pub const DEFAULT_HOST_PREFIX: &str = "awakelion";

pub fn normalize_host_prefix(raw: &str) -> String {
    raw.trim()
        .trim_matches('/')
        .split('/')
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn default_zenoh_key_for_prefix(host_prefix: &str) -> String {
    let prefix = normalize_host_prefix(host_prefix);
    if prefix.is_empty() {
        "**".to_string()
    } else {
        format!("{prefix}/**")
    }
}

fn is_reserved_leaf(segment: &str) -> bool {
    matches!(
        segment.to_ascii_lowercase().as_str(),
        "log" | "logs" | "control"
    )
}

pub fn strip_host_prefix<'a>(raw: &'a str, host_prefix: &str) -> Option<&'a str> {
    let candidate = raw.trim().trim_matches('/');
    if candidate.is_empty() {
        return None;
    }
    let prefix = normalize_host_prefix(host_prefix);
    if prefix.is_empty() {
        return None;
    }
    let rest = candidate.strip_prefix(&prefix)?.strip_prefix('/')?;
    let host = rest.split('/').next()?.trim();
    if host.is_empty() || is_reserved_leaf(host) {
        None
    } else {
        Some(host)
    }
}

pub fn resolve_host_candidate(raw: &str, host_prefix: &str) -> String {
    strip_host_prefix(raw, host_prefix)
        .unwrap_or_else(|| raw.trim())
        .to_string()
}

pub fn extract_hostname_with_prefix(topic_or_key: &str, host_prefix: &str) -> Option<String> {
    let segments: Vec<&str> = topic_or_key
        .trim()
        .trim_matches('/')
        .split('/')
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.is_empty() {
        return None;
    }

    let prefix = normalize_host_prefix(host_prefix);
    if !prefix.is_empty() {
        let prefix_segments: Vec<&str> = prefix.split('/').collect();
        if segments.len() <= prefix_segments.len() {
            return None;
        }
        if segments[..prefix_segments.len()] != prefix_segments[..] {
            return None;
        }
        let host = segments[prefix_segments.len()];
        if segments.len() == prefix_segments.len() + 1 && is_reserved_leaf(host) {
            return None;
        }
        return Some(host.to_string());
    }

    if segments.len() >= 2 && !is_reserved_leaf(segments[0]) {
        return Some(segments[0].to_string());
    }
    None
}
