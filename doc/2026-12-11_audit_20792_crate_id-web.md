# Behavioural Drift Audit: `id-web`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `9516b6a85e28984cdfbb9231431f9ccb57b84031`
- **Crate scope**: `pkgs/id/crates/id-web/src/{lib,security,problem,wss_https}.rs`
- **Summary**: **8 holds**, **0 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | Optional web auth token is carried in the `id_token` cookie. | `pkgs/id/crates/id-web/src/security.rs:23-25, 41` | `pkgs/id/crates/id-web/src/security.rs:42` | `holds` | `pub const TOKEN_COOKIE: &str = "id_token";` (`42`). |
| 2 | `WebSecurity::cookie_secure` marks the session cookie `; Secure` when HTTPS is terminated in front of the plain-HTTP listener. | `pkgs/id/crates/id-web/src/security.rs:18-21, 52-56, 60` | `pkgs/id/crates/id-web/src/security.rs:57, 61-63` | `holds` | `secure_attribute(secure)` returns `"; Secure"` when `true` and `""` otherwise (`61-63`). |
| 3 | `WebSecurity::allowed_hosts` holds lower-case host names without ports, with `WebSecurity::for_bind` applying loopback defaults. | `pkgs/id/crates/id-web/src/security.rs:8-11, 49-50, 66-69` | `pkgs/id/crates/id-web/src/security.rs:51, 70` | `holds` | `allowed_hosts: Vec<String>` (`51`) and `WebSecurity::for_bind` (`70`) match the documented API. |
| 4 | RFC 9457 Problem Details uses media type `application/problem+json` and default type URI `about:blank`. | `pkgs/id/crates/id-web/src/problem.rs:3-6, 22-27` | `pkgs/id/crates/id-web/src/problem.rs:23, 28` | `holds` | `PROBLEM_CONTENT_TYPE = "application/problem+json"` (`23`) and `ABOUT_BLANK = "about:blank"` (`28`). |
| 5 | `Problem` serializes `type`, `title`, `status`, optional `detail`/`instance` (omitted when unset), and flattened `extensions`. | `pkgs/id/crates/id-web/src/problem.rs:30-35` | `pkgs/id/crates/id-web/src/problem.rs:36-54` | `holds` | Struct field order, `#[serde(rename = "type")]`, `skip_serializing_if = "Option::is_none"`, and `#[serde(flatten)]` match (`37-54`). |
| 6 | WebSocket binary message ceiling is `MAX_WS_MESSAGE_BYTES = MAX_FRAME_BYTES + 4` to fit the 4-byte big-endian length prefix. | `pkgs/id/crates/id-web/src/wss_https.rs:7-11, 63-66` | `pkgs/id/crates/id-web/src/wss_https.rs:67` | `holds` | `pub const MAX_WS_MESSAGE_BYTES: usize = MAX_FRAME_BYTES + 4;` (`67`). |
| 7 | WSS carrier negotiates subprotocol `"id.v1"` and postcard carrier negotiates `"id.postcard.v1"`. | `pkgs/id/crates/id-web/src/wss_https.rs:53-60` | `pkgs/id/crates/id-web/src/wss_https.rs:55, 61` | `holds` | `WSS_SUBPROTOCOL = "id.v1"` (`55`) and `POSTCARD_SUBPROTOCOL = "id.postcard.v1"` (`61`). |
| 8 | `id-web` exports its documented public HTTP/WS/problem/presentation modules (`admission`, `default_home`, `gallery`, `presentation`, `problem`, `registry`, `runs`, `sessions`, `world_ws`, `wss_https`). | `pkgs/id/crates/id-web/src/lib.rs:1-45` | `pkgs/id/crates/id-web/src/lib.rs:47-74` | `holds` | All ten public modules are declared at crate root (`47-74`). |
| 9 | WSS and HTTPS fallback modes pass the iroh conformance and interop suite, and `rust-embed` assets bundle TailwindCSS v4 + Bun JS cleanly. | `pkgs/id/crates/id-web/src/wss_https.rs:36-37`, `lib.rs:25-27` | Runtime conformance tests & asset build (outside static doc audit) | `unverifiable` | Requires runtime `cargo test --features web` and frontend asset build in CI/integrator environment. |

## Follow-Up Findings

No behavioural drift was found in the audited `id-web` modules (`lib`, `security`, `problem`, `wss_https`). All 8 statically checkable claims match the implementation at `9516b6a85e28`.
