use indexmap::IndexMap;
use reqwest::{Client, Method, Response};
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;
use url::Url;

pub const DEFAULT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
pub const DNS_LOOKUP_TIMEOUT_MS: u64 = 4000;
pub const FETCH_CONNECT_TIMEOUT_MS: u64 = 15000;

/// Checks if an IPv4 address's first two octets fall into private, loopback, CGNAT, or reserved ranges.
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

/// Checks if a host string is a private, loopback, link-local, or multicast IP address.
pub fn is_private_or_local_ip(host: &str) -> bool {
    let clean_host = host.split('%').next().unwrap_or("");
    if let Ok(v4) = clean_host.parse::<Ipv4Addr>() {
        let oct = v4.octets();
        return is_private_ipv4_octets(oct[0], oct[1]);
    }
    if let Ok(v6) = clean_host.parse::<Ipv6Addr>() {
        let norm = clean_host.to_ascii_lowercase();
        if v6.is_unspecified() || v6.is_loopback() || norm == "::" || norm == "::1" {
            return true;
        }
        if norm.starts_with("::ffff:") {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                let oct = mapped.octets();
                return is_private_ipv4_octets(oct[0], oct[1]);
            }
            return true;
        }
        let first_seg = v6.segments()[0];
        if (first_seg & 0xfe00) == 0xfc00 {
            return true;
        }
        if (first_seg & 0xffc0) == 0xfe80 {
            return true;
        }
        if (first_seg & 0xff00) == 0xff00 {
            return true;
        }
        return false;
    }
    false
}

fn normalized_host(parsed: &Url) -> String {
    parsed
        .host_str()
        .unwrap_or("")
        .to_ascii_lowercase()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_string()
}

/// Validates that a URL is a safe public HTTP(S) URL without credentials or local/private IP literals.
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
    if !parsed.username().is_empty() || parsed.password().is_some_and(|p| !p.is_empty()) {
        return false;
    }
    let host = normalized_host(&parsed);
    if host.is_empty() || host.contains('%') {
        return false;
    }
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return false;
    }
    if host.parse::<IpAddr>().is_ok() && is_private_or_local_ip(&host) {
        return false;
    }
    true
}

/// Validates a URL's syntax and resolves DNS to ensure every returned address is public.
pub async fn is_safe_public_host_and_url(raw_url: &str) -> bool {
    if !is_safe_public_http_url(raw_url) {
        return false;
    }
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    let host = normalized_host(&parsed);
    if host.is_empty() {
        return false;
    }
    if host.parse::<IpAddr>().is_ok() {
        return !is_private_or_local_ip(&host);
    }
    let lookup = tokio::net::lookup_host((host.as_str(), 0));
    let Ok(Ok(addrs)) =
        tokio::time::timeout(Duration::from_millis(DNS_LOOKUP_TIMEOUT_MS), lookup).await
    else {
        return false;
    };
    let mut any = false;
    for addr in addrs {
        any = true;
        let ip_str = addr.ip().to_string();
        if is_private_or_local_ip(&ip_str) {
            return false;
        }
    }
    any
}

/// Validates a JSON value as a safe public HTTP(S) URL.
pub async fn is_safe_public_host_and_url_value(raw_url: &Value) -> bool {
    let Some(s) = raw_url.as_str() else {
        return false;
    };
    is_safe_public_host_and_url(s).await
}

/// Builds request headers (User-Agent, host-specific Referer, optional Range) for audio fetching.
pub fn audio_fetch_headers_for(
    audio_url: &str,
    user_agent: Option<&str>,
    range: Option<&str>,
) -> IndexMap<String, String> {
    let mut headers = IndexMap::new();
    let ua = user_agent.filter(|s| !s.is_empty()).unwrap_or(DEFAULT_UA);
    headers.insert("User-Agent".to_string(), ua.to_string());
    if let Ok(parsed) = Url::parse(audio_url) {
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        if host == "nct.vn"
            || host.ends_with(".nct.vn")
            || host == "nhaccuatui.com"
            || host.ends_with(".nhaccuatui.com")
        {
            headers.insert(
                "Referer".to_string(),
                "https://www.nhaccuatui.com/".to_string(),
            );
        } else if host == "sndcdn.com"
            || host.ends_with(".sndcdn.com")
            || host == "soundcloud.com"
            || host.ends_with(".soundcloud.com")
        {
            headers.insert("Referer".to_string(), "https://soundcloud.com/".to_string());
        }
    }
    if let Some(r) = range.filter(|s| !s.is_empty()) {
        headers.insert("Range".to_string(), r.to_string());
    }
    headers
}

/// Builds a rustls-backed reqwest client with manual redirect handling.
pub fn build_http_client(timeout_ms: u64) -> Result<Client, String> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_millis(timeout_ms.max(1)))
        .build()
        .map_err(|e| format!("HTTP client init failed: {e}"))
}

/// Fetches a URL while validating each redirect hop against SSRF rules.
pub async fn fetch_safe_redirect_url(
    client: &Client,
    target_url: &str,
    user_agent: Option<&str>,
    range: Option<&str>,
    timeout_ms: u64,
    max_redirects: usize,
    method: Method,
) -> Result<(Response, String), String> {
    let mut current_url = target_url.to_string();
    let timeout = Duration::from_millis(if timeout_ms == 0 {
        FETCH_CONNECT_TIMEOUT_MS
    } else {
        timeout_ms
    });

    for _ in 0..=max_redirects {
        if !is_safe_public_host_and_url(&current_url).await {
            return Err("BLOCKED_UNSAFE_REDIRECT_URL".to_string());
        }
        let header_map = audio_fetch_headers_for(&current_url, user_agent, range);
        let mut req = client.request(method.clone(), &current_url);
        for (k, v) in header_map {
            req = req.header(&k, &v);
        }
        let resp = tokio::time::timeout(timeout, req.send())
            .await
            .map_err(|_| "Audio fetch connect timeout".to_string())?
            .map_err(|e| format!("Audio fetch error: {e}"))?;

        let status = resp.status().as_u16();
        if (300..400).contains(&status) {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            drop(resp);
            if loc.is_empty() {
                return Err(format!("Audio fetch failed: {status}"));
            }
            let base =
                Url::parse(&current_url).map_err(|e| format!("Invalid redirect base: {e}"))?;
            let next = base
                .join(&loc)
                .map_err(|e| format!("Invalid redirect location: {e}"))?;
            current_url = next.to_string();
            continue;
        }
        return Ok((resp, current_url));
    }
    Err("TOO_MANY_REDIRECTS".to_string())
}
