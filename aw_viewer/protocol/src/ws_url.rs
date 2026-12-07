use url::Url;

use crate::wire::ProtocolError;

pub fn resolve_ws_url(configured: Option<&str>, page_href: &str) -> Result<String, ProtocolError> {
    let base = Url::parse(page_href).map_err(|e| ProtocolError::InvalidWsUrl(e.to_string()))?;
    let target = configured
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("/ws");

    let mut url = base
        .join(target)
        .map_err(|e| ProtocolError::InvalidWsUrl(e.to_string()))?;

    match url.scheme() {
        "http" => {
            url.set_scheme("ws")
                .map_err(|_| ProtocolError::InvalidWsUrl("failed to set ws scheme".to_string()))?;
        }
        "https" => {
            url.set_scheme("wss")
                .map_err(|_| ProtocolError::InvalidWsUrl("failed to set wss scheme".to_string()))?;
        }
        "ws" | "wss" => {}
        other => {
            return Err(ProtocolError::InvalidWsUrl(format!(
                "unsupported WebSocket protocol: {other}:"
            )));
        }
    }

    Ok(url.into())
}

pub fn resolve_viewer_ws_url(
    configured: Option<&str>,
    page_href: &str,
) -> Result<String, ProtocolError> {
    let page_url = Url::parse(page_href).map_err(|e| ProtocolError::InvalidWsUrl(e.to_string()))?;
    let query_override = page_url
        .query_pairs()
        .find(|(key, _)| key == "ws")
        .map(|(_, value)| value.into_owned());

    let effective_target = configured
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            query_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });

    let resolved = resolve_ws_url(effective_target, page_href)?;
    let mut ws_url =
        Url::parse(&resolved).map_err(|e| ProtocolError::InvalidWsUrl(e.to_string()))?;

    let has_role = ws_url.query_pairs().any(|(key, _)| key == "role");
    if !has_role {
        ws_url.query_pairs_mut().append_pair("role", "viewer");
    }

    Ok(ws_url.into())
}
