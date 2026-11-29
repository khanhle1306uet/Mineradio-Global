# Port rules

Behavior the port must keep exactly, learned from corrections. Every agent prompt rust-anything writes includes these rules. Edit them by hand, or add one with `rust-anything rules --add`.

- Use indexmap::IndexMap whenever object key insertion order reaches serialized JSON or output.
- Match JS Math.round(x) half-toward-+infinity semantics (Math.round(-2.5) == -2), never Rust f64::round().
- Match JS UTF-16 code-unit string offsets and lengths when indices or slicing affect behavior.
- Use (?i-u) or ASCII classes for non-u JS regexes and fancy-regex for lookarounds/backreferences.
- Never call unwrap(), expect(), or panic! in fallible functions; return Err(...) or matching HTTP error responses.
- Use reqwest with default-features = false and rustls-tls (no native OpenSSL dependency).
- Preserve exact HTTP routes, status codes, env vars (PORT, HOST, MINERADIO_*, CUEFIELD_*), and on-disk JSON/JSONL schemas.
