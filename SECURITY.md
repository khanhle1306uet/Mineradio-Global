# Security Policy

## Supported Versions

Only the latest public release of **Mineradio Global** is actively supported with security updates.

| Version | Supported | Notes |
| --- | --- | --- |
| `v3.0.x` (Global Edition) | :white_check_mark: Yes | Active security & provider maintenance |
| `v2.2.x` | :warning: Upstream legacy | Upgrade to `v3.0.0+` |
| `v1.0.10` and earlier | :x: No | **Legacy installer advisory** — do not install or redistribute old `.exe` packages; perform a clean install from `v3.0.0+` |

## Security Architecture Highlights (v3.0.0)

Mineradio Global enforces defense-in-depth across its local Node.js server, provider adapters, and Electron desktop shell:

- **SSRF & DNS-Rebinding Protection**: Outgoing media and HLS proxy routes validate `http`/`https` schemes and resolve DNS (`dns.lookup(..., { all: true })`) before initiating upstream requests, blocking private RFC 1918, loopback, link-local, and multicast IP ranges.
- **Fail-Closed `yt-dlp` Verification**: When `yt-dlp` is downloaded on demand, its binary is checked against official `SHA2-256SUMS` digests and executable magic-byte headers; verification failures abort execution.
- **Electron Isolation & Trust Boundaries**: Browser windows run with `contextIsolation: true` and validate IPC senders before executing privileged desktop/DWM or file-system operations.

## Reporting a Vulnerability

If you discover a security vulnerability in Mineradio Global:

1. **Do NOT open a public GitHub Issue** with exploit details, private tokens, or reproducible sensitive payloads.
2. Report privately via **GitHub Security Advisories** (`Security` tab -> `Report a vulnerability`) at:
   `https://github.com/khanhle1306uet/Mineradio-Global/security/advisories/new`
3. Include:
   - Affected component (`desktop/main.js`, `server.js`, `*-api.js`, `public/**`, or installer)
   - Reproduction steps or proof-of-concept
   - Impact assessment and suggested remediation (if available)

We aim to acknowledge vulnerability reports within **72 hours** and coordinate a fix before public disclosure.

## Sensitive Data Hygiene

Mineradio Global stores optional local session data only on your machine. **Never** attach or commit any of the following to issues, pull requests, or logs:

- `.cookie`, `.qq-cookie`, `.kugou-cookie`, `.qishui-*`
- `.spotify-credentials.json`, `.spotify-token.json`
- Personal music files or local filesystem paths containing private usernames
- Unredacted crash logs containing OAuth tokens, cookies, or auth headers

See [PRIVACY.md](./PRIVACY.md) for local data handling details.
