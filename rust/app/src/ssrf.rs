//! SSRF protection, DNS IP validation, proxy header generation, and safe redirect fetching.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, REFERER, USER_AGENT as HDR_UA};
use url::Url;

use crate::state::USER_AGENT;

const DNS_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug)]
pub struct SafeFetchError {
    pub code: &'static str,
    pub status_code: u16,
    pub message: String,
}

pub fn is_private_ipv4_octets(a: u8, b: u8) -> bool {
    a == 0
        || a == 10
        || a == 127
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 100 && (64..=127).contains(&b))
        || a >= 224
}

pub fn is_private_or_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, _, _] = v4.octets();
            is_private_ipv4_octets(a, b)
        }
        IpAddr::V6(v6) => is_private_or_local_ipv6(v6),
    }
}

fn is_private_or_local_ipv6(v6: Ipv6Addr) -> bool {
    if v6.is_unspecified() || v6.is_loopback() {
        return true;
    }
    let segs = v6.segments();
    // IPv4-mapped ::ffff:0:0/96 or IPv4-compatible ::/96
    if segs[0..5] == [0, 0, 0, 0, 0] && (segs[5] == 0xffff || segs[5] == 0) {
        let a = (segs[6] >> 8) as u8;
        let b = (segs[6] & 0xff) as u8;
        return is_private_ipv4_octets(a, b);
    }
    // NAT64 64:ff9b::/96
    if segs[0] == 0x0064 && segs[1] == 0xff9b {
        return true;
    }
    // fc00::/7 (ULA), fe80::/10 (Link-Local), ff00::/8 (Multicast)
    let first = segs[0];
    (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80 || (first & 0xff00) == 0xff00
}

pub fn is_safe_public_http_url(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let raw_host = parsed.host_str().unwrap_or("");
    let host = raw_host
        .to_lowercase()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_string();
    if host.is_empty() || host.contains('%') {
        return false;
    }
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>()
        && is_private_or_local_ip(ip)
    {
        return false;
    }
    if let Ok(v4) = host.parse::<Ipv4Addr>()
        && is_private_or_local_ip(IpAddr::V4(v4))
    {
        return false;
    }
    true
}

/// Validates public HTTP URL and resolves DNS within 4s to confirm no private/local IP targets.
pub async fn is_safe_public_host_and_url(raw_url: &str) -> bool {
    if !is_safe_public_http_url(raw_url) {
        return false;
    }
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    let host = parsed
        .host_str()
        .unwrap_or("")
        .to_lowercase()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_string();
    if host.is_empty() {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return !is_private_or_local_ip(ip);
    }
    let port = parsed.port_or_known_default().unwrap_or(80);
    let Ok(Ok(addrs)) =
        tokio::time::timeout(DNS_TIMEOUT, tokio::net::lookup_host((host.as_str(), port))).await
    else {
        return false;
    };
    let mut count = 0usize;
    for addr in addrs {
        count += 1;
        if is_private_or_local_ip(addr.ip()) {
            return false;
        }
    }
    count > 0
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

pub fn cover_proxy_headers_for(cover_url: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(ua) = HeaderValue::from_str(USER_AGENT) {
        headers.insert(HDR_UA, ua);
    }
    if let Ok(u) = Url::parse(cover_url)
        && let Some(host) = u.host_str().map(str::to_lowercase)
    {
        if host_matches(&host, "nhaccuatui.com") || host_matches(&host, "nct.vn") {
            headers.insert(
                REFERER,
                HeaderValue::from_static("https://www.nhaccuatui.com/"),
            );
        } else if host_matches(&host, "soundcloud.com") || host_matches(&host, "sndcdn.com") {
            headers.insert(REFERER, HeaderValue::from_static("https://soundcloud.com/"));
        }
    }
    headers
}

pub fn audio_proxy_headers_for(audio_url: &str, range: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(ua) = HeaderValue::from_str(USER_AGENT) {
        headers.insert(HDR_UA, ua);
    }
    if let Ok(u) = Url::parse(audio_url)
        && let Some(host) = u.host_str().map(str::to_lowercase)
    {
        if host_matches(&host, "nct.vn") || host_matches(&host, "nhaccuatui.com") {
            headers.insert(
                REFERER,
                HeaderValue::from_static("https://www.nhaccuatui.com/"),
            );
        } else if host_matches(&host, "sndcdn.com") || host_matches(&host, "soundcloud.com") {
            headers.insert(REFERER, HeaderValue::from_static("https://soundcloud.com/"));
        }
    }
    if !range.is_empty()
        && let Ok(val) = HeaderValue::from_str(range)
    {
        headers.insert(reqwest::header::RANGE, val);
    }
    headers
}

pub fn audio_content_type_for_url(audio_url: &str, upstream_type: &str) -> String {
    let path = Url::parse(audio_url)
        .map(|u| u.path().to_lowercase())
        .unwrap_or_default();
    if path.ends_with(".flac") {
        return "audio/flac".to_string();
    }
    if path.ends_with(".mp3") {
        return "audio/mpeg".to_string();
    }
    if path.ends_with(".m4a") || path.ends_with(".mp4") {
        return "audio/mp4".to_string();
    }
    if path.ends_with(".webm") {
        return "audio/webm".to_string();
    }
    if path.ends_with(".ogg") || path.ends_with(".opus") {
        return "audio/ogg".to_string();
    }
    if path.ends_with(".wav") {
        return "audio/wav".to_string();
    }
    if upstream_type.is_empty() {
        "audio/mpeg".to_string()
    } else {
        upstream_type.to_string()
    }
}

pub async fn fetch_safe_redirect_url<F>(
    client: &reqwest::Client,
    target_url: &str,
    build_headers: F,
    timeout: Duration,
    max_redirects: usize,
) -> Result<(reqwest::Response, String), SafeFetchError>
where
    F: Fn(&str) -> HeaderMap,
{
    let mut current_url = target_url.to_string();
    for _ in 0..=max_redirects {
        if !is_safe_public_host_and_url(&current_url).await {
            return Err(SafeFetchError {
                code: "SSRF_BLOCKED",
                status_code: 403,
                message: "BLOCKED_UNSAFE_REDIRECT_URL".to_string(),
            });
        }
        let headers = build_headers(&current_url);
        let resp = client
            .get(&current_url)
            .headers(headers)
            .timeout(timeout)
            .send()
            .await
            .map_err(|e| SafeFetchError {
                code: if e.is_timeout() {
                    "AbortError"
                } else {
                    "FETCH_FAILED"
                },
                status_code: if e.is_timeout() { 504 } else { 502 },
                message: e.to_string(),
            })?;
        let status = resp.status().as_u16();
        if (300..400).contains(&status) {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            if let Some(location) = loc
                && !location.is_empty()
            {
                let base = Url::parse(&current_url).map_err(|e| SafeFetchError {
                    code: "INVALID_URL",
                    status_code: 400,
                    message: e.to_string(),
                })?;
                let next = base.join(&location).map_err(|e| SafeFetchError {
                    code: "INVALID_REDIRECT_URL",
                    status_code: 502,
                    message: e.to_string(),
                })?;
                current_url = next.to_string();
                continue;
            }
            return Ok((resp, current_url));
        }
        return Ok((resp, current_url));
    }
    Err(SafeFetchError {
        code: "TOO_MANY_REDIRECTS",
        status_code: 502,
        message: "TOO_MANY_REDIRECTS".to_string(),
    })
}
