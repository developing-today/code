# Track E Supplement (E58-E60): Cross-Origin Isolation (COOP, COEP, CORP) & SharedArrayBuffer / Wasm Threads

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Security, Auth, Cryptography & Trust) -- `E58`, `E59`, `E60`
- **Created**: 2026-12-12T05:22:30Z

## 1. Scope & Motivation

Running multi-threaded Rust/WebAssembly workers (e.g., local SQLite/OPFS engines,
CRDT background indexing, or parallel crypto) in the browser requires
`SharedArrayBuffer` and unthrottled high-resolution timers (`Performance.now()`).
Because speculative-execution attacks (Spectre) and XS-Leaks can exploit shared memory
and precise timers to read cross-origin secrets in the same renderer process, browsers
gate these APIs strictly on **cross-origin isolation** (`window.crossOriginIsolated === true`).

## 2. Required HTTP Isolation Headers (`E58`)

| Header                                    | Required Value for Isolation                                                     | Security Role                                                                                                                           |
| ----------------------------------------- | -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| **`Cross-Origin-Opener-Policy` (COOP)**   | `same-origin`                                                                    | Isolates the document's browsing context group so cross-origin popups cannot share a process or `window.opener` reference               |
| **`Cross-Origin-Embedder-Policy` (COEP)** | `require-corp` or `credentialless`                                               | Blocks unconsented `no-cors` cross-origin subresources (`require-corp`), or fetches them without credentials/cookies (`credentialless`) |
| **`Cross-Origin-Resource-Policy` (CORP)** | `same-origin` (private APIs), `same-site`, or `cross-origin` (public CDN assets) | Allows resource providers to declare who may embed them; turns disallowed responses into network errors                                 |
| **`Permissions-Policy`**                  | Must not block `cross-origin-isolated` (default allowlist is `self`)             | Controls delegation of cross-origin isolation to embedded iframes                                                                       |

Primary references:

- MDN `Cross-Origin-Opener-Policy` (COOP): https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Cross-Origin-Opener-Policy
- MDN `Cross-Origin-Embedder-Policy` (COEP): https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Cross-Origin-Embedder-Policy
- MDN Cross-Origin Resource Policy (CORP) implementation guide: https://developer.mozilla.org/en-US/docs/Web/Security/Practical_implementation_guides/CORP
- MDN `Window.crossOriginIsolated`: https://developer.mozilla.org/en-US/docs/Web/API/Window/crossOriginIsolated
- MDN `SharedArrayBuffer` security requirements: https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer

## 3. Handling Third-Party Assets & Runtime Feature Checks (`E59`)

- **CORS / CORP Opt-In Under `require-corp`**: Any third-party image, font, or script
  loaded on a `COEP: require-corp` page must either be requested in CORS mode
  (`<img crossorigin>` + `Access-Control-Allow-Origin`) or return
  `Cross-Origin-Resource-Policy: cross-origin`; otherwise the browser blocks it and
  emits a `coep` violation report if `report-to` is configured.
- **When to Use `COEP: credentialless`**: If the app must embed public third-party
  images that do not send CORP headers, `Cross-Origin-Embedder-Policy: credentialless`
  loads them without cookies/credentials while still enabling `crossOriginIsolated`.
- **Always Guard `SharedArrayBuffer` at Runtime**: Check `self.crossOriginIsolated`
  in both window and worker contexts before constructing a `SharedArrayBuffer`, falling
  back to transferable `ArrayBuffer` messages when isolation is unavailable.

## 4. Web Security & Wasm Guidelines for ID (`E60`)

1. **Serve ID Web App Routes with `COOP: same-origin` + `COEP: require-corp` (or
   `credentialless`)**: Enable `crossOriginIsolated` on editor/workspace routes that
   host multi-threaded Wasm workers, while keeping OAuth popup callback routes on
   compatible opener policies if cross-origin popups are required.
2. **Set `Cross-Origin-Resource-Policy: same-origin` on Private API Endpoints**:
   Protect authenticated user JSON/blob endpoints against Cross-Site Script Inclusion
   (XSSI) and speculative side-channel reads.
3. **Wire `report-to` During Rollout**: Deploy COEP reporting endpoints first to catch
   any missing `crossorigin` attributes or third-party assets lacking CORP headers
   before enforcing hard blocks.
   | Header | Required Value for Isolation | Security Role |
   | --- | --- | --- |
   | **`Cross-Origin-Opener-Policy` (COOP)** | `same-origin` | Isolates the document's browsing context group so cross-origin popups cannot share a process or `window.opener` reference |
   | **`Cross-Origin-Embedder-Policy` (COEP)** | `require-corp` or `credentialless` | Blocks unconsented `no-cors` cross-origin subresources (`require-corp`), or fetches them without credentials/cookies (`credentialless`) |
   | **`Cross-Origin-Resource-Policy` (CORP)** | `same-origin` (private APIs), `same-site`, or `cross-origin` (public CDN assets) | Allows resource providers to declare who may embed them; turns disallowed responses into network errors |
   | **`Permissions-Policy`** | Must not block `cross-origin-isolated` (default allowlist is `self`) | Controls delegation of cross-origin isolation to embedded iframes |
