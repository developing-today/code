# Cargo Network and Air-Gapped Build Configuration: `net.offline`, `net.retry`, `net.git-fetch-with-cli`, and `http.multiplexing`

- **Track / Matrix Cells**: Track I (`I349`-`I351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b265` (`offset-producer-seat`)
- **Primary Sources**:
  - The Cargo Book, Configuration Reference (`[net]` and `[http]`): https://doc.rust-lang.org/cargo/reference/config.html
  - The Cargo Book, Environment Variables (`CARGO_NET_*`, `CARGO_HTTP_*`): https://doc.rust-lang.org/cargo/reference/environment-variables.html

## 1. Deterministic Network Controls in `.cargo/config.toml`

CI runners, enterprise build farms, and air-gapped packaging environments frequently encounter flaky registries, TLS-inspecting proxies, SSH agent quirks in `libgit2`, or strict no-egress build policies. Cargo centralizes these behaviors under `[net]` and `[http]` in `.cargo/config.toml`, with 1-to-1 environment variable overrides (`CARGO_NET_*`, `CARGO_HTTP_*`) and CLI flags (`--offline`, `--config`).

## 2. Key `[net]` and `[http]` Settings

| Config Key               | Environment Variable           | Default          | Behavior and Operational Use Case                                                                                                                                                                                                                                |
| ------------------------ | ------------------------------ | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `net.offline`            | `CARGO_NET_OFFLINE`            | `false`          | Equivalent to `--offline`. Prevents Cargo from accessing the network; builds succeed strictly from local cache or vendored sources and fail fast if a required crate or index entry is missing.                                                                  |
| `net.retry`              | `CARGO_NET_RETRY`              | `3`              | Number of times to retry transient network/HTTP errors (such as 5xx responses or connection resets) before failing the build.                                                                                                                                    |
| `net.git-fetch-with-cli` | `CARGO_NET_GIT_FETCH_WITH_CLI` | `false`          | Delegates git dependency fetches to the system `git` executable instead of Cargo's bundled `libgit2`. Essential when using SSH hardware keys, `ssh-agent` forwarding, `.gitconfig` `insteadOf` rewrites, or corporate proxy rules that `libgit2` does not honor. |
| `http.multiplexing`      | `CARGO_HTTP_MULTIPLEXING`      | `true`           | Enables HTTP/2 multiplexing via `libcurl` for concurrent sparse-registry index and crate downloads. Disabling (`false`) works around broken corporate middleboxes or legacy HTTP/2 proxies that stall multiplexed streams.                                       |
| `http.check-revoke`      | `CARGO_HTTP_CHECK_REVOKE`      | `true` (Windows) | Controls Schannel certificate revocation checking on Windows; disabling is occasionally required behind air-gapped or non-egress TLS proxies where CRL/OCSP endpoints are unreachable.                                                                           |
| `http.cainfo`            | `CARGO_HTTP_CAINFO`            | system default   | Path to a custom PEM CA bundle for internal registries or TLS-intercepting proxies.                                                                                                                                                                              |

## 3. Recommended Patterns for CI and Air-Gapped Builds

```toml
# .cargo/config.toml for hardened CI / corporate proxy environments
[net]
retry = 5
git-fetch-with-cli = true

[http]
multiplexing = true
```

1. **Hermetic Air-Gapped Builds**: Pair `cargo vendor` (or pre-populated `CARGO_HOME` cache) with `CARGO_NET_OFFLINE=true` and `--locked` so Cargo verifies exact `Cargo.lock` fidelity with zero outbound sockets.
2. **Debugging Proxy / TLS Stalls**: When `cargo fetch` hangs on sparse `index.crates.io` requests behind a corporate proxy, test `CARGO_HTTP_MULTIPLEXING=false` and `CARGO_HTTP_DEBUG=true` to isolate HTTP/2 stream-reset bugs vs. TLS CA validation errors.
3. **Avoiding `libgit2` Authentication Mismatches**: Enabling `net.git-fetch-with-cli = true` globally in CI eliminates a common class of failures where `git clone` succeeds on the host shell while `cargo build` fails inside `libgit2` due to unsupported SSH key types or proxy environment variables.
   | Config Key | Environment Variable | Default | Behavior and Operational Use Case |
   | --- | --- | --- | --- |
   | `net.offline` | `CARGO_NET_OFFLINE` | `false` | Equivalent to `--offline`. Prevents Cargo from accessing the network; builds succeed strictly from local cache or vendored sources and fail fast if a required crate or index entry is missing. |
   | `net.retry` | `CARGO_NET_RETRY` | `3` | Number of times to retry transient network/HTTP errors (such as 5xx responses or connection resets) before failing the build. |
   | `net.git-fetch-with-cli` | `CARGO_NET_GIT_FETCH_WITH_CLI` | `false` | Delegates git dependency fetches to the system `git` executable instead of Cargo's bundled `libgit2`. Essential when using SSH hardware keys, `ssh-agent` forwarding, `.gitconfig` `insteadOf` rewrites, or corporate proxy rules that `libgit2` does not honor. |
   | `http.multiplexing` | `CARGO_HTTP_MULTIPLEXING` | `true` | Enables HTTP/2 multiplexing via `libcurl` for concurrent sparse-registry index and crate downloads. Disabling (`false`) works around broken corporate middleboxes or legacy HTTP/2 proxies that stall multiplexed streams. |
   | `http.check-revoke` | `CARGO_HTTP_CHECK_REVOKE` | `true` (Windows) | Controls Schannel certificate revocation checking on Windows; disabling is occasionally required behind air-gapped or non-egress TLS proxies where CRL/OCSP endpoints are unreachable. |
   | `http.cainfo` | `CARGO_HTTP_CAINFO` | system default | Path to a custom PEM CA bundle for internal registries or TLS-intercepting proxies. |
