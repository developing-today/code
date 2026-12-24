# Revision conflicts and spec-internal contradictions

WP6 output 1b. Everything where a message or behaviour legal in one revision is forbidden or required differently in another, plus places where one revision contradicts itself (page vs page, prose vs schema, changelog vs page). Per-area sections are the sweeps' own lists, lightly re-headed; ids refer to `requirements.md`.

## How mcpx chooses (#307)

Where a conflict below is not settled by the peer's stated revision, mcpx is
meant to decide it by `spec.precedence` (revisions in the order their rules
win; default newest first, `--mcp-spec <rev>` moves one to the front) and
`spec.lenient` (revisions not held strictly; default none), through
`internal/spec`. See [`../protocol.md`](../protocol.md) §1.1.

Decided by those settings today:

- **Progress `message` to a 2024-11-05 client** (2024-11-05's schema has no
  `message`; every later revision does). Sent by default; stripped only when
  2024-11-05 is first and strict. `internal/mcpserver/relay.go`.
- **Headline 2, server-initiated requests from a 2026-07-28 server.** Dropped
  while 2026-07-28 is strict (default); answered when it is in `spec.lenient`.
  `internal/mcpclient/client.go`.

Every headline item now carries a disposition in the index below
(Phase 1 of #2209): **peer-settled** (the peer's stated revision decides it,
in code), **precedence-governed** (decided by the settings above), a
**recorded reading** (mcpx follows one named reading of contradictory spec
texts), or **undisposed** (an open question is named instead of a silent
choice). Per-area items in sections A-E are dispositioned in place (Phase 1 of
#2209, complete): every item carries a disposition line of one of the
four kinds above, and undisposed items name the specific open question
instead of a silent choice.

## Disposition index — headline items

1. **Recorded reading** — on stdio send the cancel (MUST) and, for a graceful end, the result; on HTTP answer the listen request and close the stream. Reading recorded in the item and in the comment block at internal/mcpserver/listen.go.
2. **Precedence-governed** — `spec.Current().Governs("2026-07-28")` at internal/mcpclient/client.go (server-initiated requests dropped while 2026-07-28 is strict; MRTR carriage in section E). Also in the "Decided" list above.
3. **Peer-settled** — disconnect split by era at internal/mcpserver/server.go (disconnect SHOULD NOT cancel on legacy, MUST in 2026).
4. **Recorded reading** — the legacy MUST governs legacy `initialize`: `negotiate()` counter-offers a supported version; `-32022` applies to modern `_meta`-versioned requests only. See A/C5.
5. **Undisposed** — open question (#1481 decision): the client choke keeps `-32602` (internal/mcpclient/schemacheck.go, internal/daemon/callerr.go); should the serve seam era-split `isError` for >=2025-11-25 hosts while /v1 and the client API keep `-32602`?
6. **Peer-settled** — era-split codes in code: legacy `-32002` (internal/mcpserver/server.go, `codeResourceNotFoundLegacy`), 2026 `-32602`.
7. **Peer-settled (implemented)** — the conformance rows decided it (tools-structured-object-only: "downgrade must wrap/strip non-object values"; tools-structured-any-json: "must NOT send non-object structuredContent to 2025-06-18/2025-11-25 clients"), and `downgrade()` (internal/mcpserver/revisions.go) now does it in the established style of the pre-2025-06-18 case: a non-object `structuredContent` spelled for a 2025-06-18..2025-11-25 host is rendered into `content` as a text block and the field is removed — data preserved, forbidden shape never sent. Covered by `TestNonObjectStructuredContentIsRenderedForObjectOnlyHosts`.
8. **Peer-settled** — `nextPage` (internal/mcpclient/client.go): a missing cursor ends results in every revision; in 2026 an empty string is a valid cursor, not the end.
9. **Moot (relay direction)** — closed as the item itself proposed: no path relays upstream logs to a host that requested no level. `relayNotification` (internal/mcpclient/relay.go) delivers `notifications/message` only to relays with `LogLevel != ""` at or above the requested level, and the Relay contract records empty = "it asked for none, and OnMessage is never called"; upstream is not asked either — `beginRelay` stamps the `_meta` log level only when the host named one. One caveat recorded at section B item C3: relays are per upstream client, so among hosts that DID request a level, delivery fans out across concurrent calls sharing that client. See section C item C8.
10. **Peer-settled** — legacy session-404 re-initialisation is era-keyed in internal/mcpclient's legacy session recovery (internal/mcpclient/client.go:1138-1145): a session-carrying 404 re-initialises on the legacy path, a modern-era 404 surfaces; on the server side an unknown method on the modern path is answered 404 with `-32601` (internal/mcpserver/server.go:879). See section B item C7.
11. **Peer-settled** — `batchRefused` (internal/mcpserver/transport.go): batches are refused outside 2025-03-26, the one revision that mandates receiving them.
12. **Recorded reading** — the schema and caching page govern over the changelog's list: `server/discover` results are `CacheableResult`s, and mcpx implements it that way — the discover result (internal/mcpserver/server.go) emits `supportedVersions`, and the modern envelope adds `ttlMs`/`cacheScope` to it as to every cacheable result (server.go:762-763; covered by `TestModernEnvelope`).
13. **Peer-settled** — both halves now era-split in code. Cancelled-task finality: the legacy path cancels sticky (`Store.CancelImmediate`, section C item C11) while the extension path cancels cooperatively (`CancelWithReason`). Missing-required-task: a non-augmented call from a 2025-11-25 peer to a `taskSupport: "required"` tool is now refused `-32601` in `maybeTask` (internal/mcpserver/tasks.go) — the tool-level MUST over the error list's `-32600` (section C item C10).

## Headline items

1. **Subscription teardown, 2026-07-28 (three sources disagree).** `basic/patterns/cancellation`: a server MUST send `notifications/cancelled` referencing the `subscriptions/listen` id when it tears the stream down, and MUST NOT send `notifications/cancelled` for any other purpose. `basic/patterns/subscriptions`: the server SHOULD send a successful `subscriptions/listen` response to signal a graceful end, and never mentions a cancel. `schema.ts` `CancelledNotification`: _on stdio_ the server sends it, solely to end a listen stream; the Streamable HTTP page says `notifications/cancelled` is used only on stdio. Reading that satisfies all three: on stdio, send the cancel (MUST) and, for a graceful end, the result; on HTTP, answer the listen request and close the stream. That is the recorded reading, not current mcpx behaviour: `closeListen`/`announceEnd` (internal/mcpserver/listen.go:354-377) send both frames on every transport, including modern HTTP, so the HTTP side is an implementation gap against this reading, not settled behaviour. See C1 in section C.
2. **Server-initiated requests.** Legal on every legacy revision (sampling, roots, elicitation, ping); forbidden in 2026-07-28, where they travel as MRTR `inputRequests` in a result.
3. **Disconnect as cancellation (Streamable HTTP).** 2025-03-26..2025-11-25: a disconnect SHOULD NOT be treated as cancellation. 2026-07-28: MUST be.
4. **Legacy `initialize` with an unsupported version.** Every legacy revision: the server MUST answer with a version it supports. `-32022` exists only in 2026-07-28 and applies to `_meta`-versioned requests.
5. **Tool input validation errors.** Protocol error up to 2025-06-18; `isError` tool result from 2025-11-25.
6. **Resource not found.** `-32002` (SHOULD) up to 2025-11-25; `-32602` (MUST) in 2026-07-28.
7. **`structuredContent` / `outputSchema`.** Object-only in 2025-06-18..2025-11-25; any JSON value / any 2020-12 schema in 2026-07-28.
8. **Empty-string cursor.** Unspecified before; in 2026-07-28 MUST NOT be treated as end of results.
9. **Logging without a requested level.** MAY send before 2026-07-28; MUST NOT after. `logging/setLevel` is removed in 2026-07-28 while logging is only deprecated.
10. **HTTP 404.** Session ended (client MUST re-initialize) in 2025-03-26..2025-11-25; method not found in 2026-07-28.
11. **Batches.** Receiving JSON-RPC batches MUST be supported in 2025-03-26 only; removed in 2025-06-18.
12. **`server/discover` cache hints.** The 2026-07-28 changelog's list of results needing `ttlMs`/`cacheScope` omits `server/discover`; the caching page and the schema require them on `DiscoverResult`.
13. **Tasks.** 2025-11-25 core: a cancelled task stays `cancelled`; extension: may still end in another terminal status. Missing-required-task error code: `-32601` on the tool-level rule vs `-32600` in the error list. The changelog calls extension tasks unsolicited; the extension page forbids returning a task to a client that did not declare support.

## A. Lifecycle, versioning, messages, errors, _meta, ping

#### Across revisions (legal in one, forbidden or different in another)

**C1. JSON-RPC batches: silent → MUST receive → removed.**

- **Disposition:** Peer-settled — batches are answered only for a 2025-03-26 peer and refused for every other revision (`batchRefused` / `runBatch`, internal/mcpserver/transport.go:106-116); see headline 11. The `-32700` behaviour recorded below predates that split.
- 2024-11-05: messages must "follow the JSON-RPC 2.0 specification" (which defines batches) but the schema's `JSONRPCMessage` has no array form. https://modelcontextprotocol.io/specification/2024-11-05/basic/messages
- 2025-03-26: "MCP implementations **MAY** support sending JSON-RPC batches, but **MUST** support receiving JSON-RPC batches." https://modelcontextprotocol.io/specification/2025-03-26/basic/index#batching — and "The initialize request **MUST NOT** be part of a JSON-RPC batch … This also permits backwards compatibility with prior protocol versions that do not explicitly support JSON-RPC batches." https://modelcontextprotocol.io/specification/2025-03-26/basic/lifecycle#initialization
- 2025-06-18: changelog "Remove support for JSON-RPC **batching**" https://modelcontextprotocol.io/specification/2025-06-18/changelog#major-changes ; Batching section and `JSONRPCBatchRequest` deleted. Every later revision still says "**MUST** follow the JSON-RPC 2.0 specification" without excluding batches.
- Effect: a batch is mandatory-to-accept only for 2025-03-26. A server serving 2025-03-26 and 2025-06-18 cannot know the version before parsing, so it has to accept arrays on the wire anyway (the version is inside the elements). mcpx rejects arrays (-32700).

**C2. Request-ID uniqueness scope.**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep): mcpx's client never reuses request IDs. Every allocation is `nextID.Add(1)` on a monotonic `atomic.Int64` (internal/mcpclient/client.go:79, :1328; listen.go:145; probe.go:74), so the stricter legacy rule (never reuse within a session) holds on every era and the 2026 relaxation is simply not exercised; a stale listen notification cannot collide with a later listen, whose ID is always fresh.
- 2024-11-05..2025-11-25: "The request ID **MUST NOT** have been previously used by the requestor within the same session." https://modelcontextprotocol.io/specification/2025-11-25/basic/index#requests
- 2026-07-28: "The request ID **MUST NOT** match the ID of any other request the sender has issued and not yet received a response for." https://modelcontextprotocol.io/specification/2026-07-28/basic/index#requests
- Reuse after completion is legal in 2026, illegal in legacy. Internal tension in 2026: changelog item 9 says a broken stream's request must be re-issued "as a new request with a new request ID" (https://modelcontextprotocol.io/specification/2026-07-28/changelog#major-changes), and `subscriptionId` is "the JSON-RPC ID of the `subscriptions/listen` request" (schema NotificationMetaObject) — with reuse legal once a listen ends, a stale notification can carry an ID now used by a different listen.

**C3. Server-initiated requests, including `ping`.**

- **Disposition:** Peer-settled — the peer's era decides: legacy peers receive wire requests; a modern connection never does (server-initiated requests are governed/dropped per headline 2, internal/mcpclient/client.go), and methods a revision removed are answered `-32601` (internal/mcpserver/revisions.go:139).
- 2024-11-05..2025-11-25: requests go "from the client to the server or vice versa"; ping: "Either the client or server can initiate a ping" and "The receiver **MUST** respond promptly with an empty response". https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/ping#behavior-requirements
- 2026-07-28: "Servers **MUST NOT** initiate JSON-RPC requests" https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/index ; changelog "Remove `ping`, `logging/setLevel`, and `notifications/roots/list_changed`." https://modelcontextprotocol.io/specification/2026-07-28/changelog#major-changes
- A 2026 client receiving `ping` has no defined behaviour; a 2026 server receiving `ping` would answer -32601 (unknown method), which a legacy client reads as a dead peer (the very bug mcpx fixed in its client).

**C4. Error-response `id` when the request could not be read.**

- **Disposition:** Recorded reading — mcpx omits `id` on a parse-error response, following the 2025-11-25+ schema reading over JSON-RPC's `null` and the legacy schema's required non-null `id`; the legacy-schema invalidity is accepted and recorded here.
- JSON-RPC 2.0 (imported by "MUST follow"): id "MUST be Null" when it could not be detected.
- 2024-11-05..2025-06-18 schema: `JSONRPCError { id: RequestId }` (required, non-null); prose: "Responses **MUST** include the same ID as the request they correspond to." GH(2025-06-18) / https://modelcontextprotocol.io/specification/2025-06-18/basic/index#responses — and "the ID **MUST NOT** be `null`" is stated for requests only.
- 2025-11-25..2026-07-28: `JSONRPCErrorResponse { id?: RequestId }`, "(except in error cases where the ID could not be read due a malformed request)" https://modelcontextprotocol.io/specification/2026-07-28/basic/index#error-responses
- So a parse-error response is unrepresentable in the legacy schema (neither `null` nor absent allowed), `null` per JSON-RPC, and _absent_ per 2025-11-25+ schema (which still admits no `null`). mcpx omits `id` — right for 2025-11-25+, schema-invalid for 2025-03-26/2025-06-18.

**C5. Version negotiation: MUST counter-offer vs example error (lifecycle page, all legacy revisions).**

- **Disposition:** Recorded reading — the legacy MUST governs: `negotiate()` (internal/mcpserver/server.go) counter-offers a supported version; `-32022` applies to modern `_meta`-versioned requests only. See headline 4.
- Prose: "Otherwise, the server **MUST** respond with another protocol version it supports." https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#version-negotiation
- Same page, "Example initialization error": `"code": -32602, "message": "Unsupported protocol version", "data": {"supported": [...], "requested": "1.0.0"}` https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#error-handling
- The example is a server doing what the MUST forbids. 2026 then standardises that example's shape under -32022 for modern requests only. mcpx now follows the legacy MUST: `negotiate()` (internal/mcpserver/server.go) counter-offers a supported version (its latest when the request is unknown or modern); `-32022` is used only for modern `_meta`-versioned requests, as 2026 specifies. (When this item was recorded, mcpx returned -32022 on legacy `initialize` too.)

**C6. Client on an unsupported negotiated version: SHOULD vs MUST (prose vs schema, 2024-11-05..2025-11-25).**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep): the schema's MUST is what the code does. `finishLegacy` (internal/mcpclient/client.go) returns `UnsupportedVersionError` when the answered version is not in `LegacyVersions` — the handshake aborts, no `notifications/initialized` is sent, and the connection is not used; the code comment cites the prose SHOULD and follows the stricter reading ("Carrying on would mean speaking a revision nobody agreed to"). The modern path agrees: `probe` errors out when `newestMutual` finds no shared version (internal/mcpclient/probe.go).
- Prose: "If the client does not support the version in the server's response, it **SHOULD** disconnect." https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#version-negotiation
- Schema `InitializeResult.protocolVersion`: "If the client cannot support this version, it MUST disconnect." https://modelcontextprotocol.io/specification/2025-11-25/schema#initializeresult
- Unchanged in all four legacy revisions.

**C7. Using un-negotiated capabilities: SHOULD → MUST (2025-06-18).**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep): the advertised-capability gate (#2436, Phase 2 of #2434; internal/mcpserver/server.go) refuses a gated method with `-32601` (method-not-found) when its gating capability was not in the advertisement governing that peer and era — the snapshot taken at initialize for a legacy peer, `capabilities()` computed per request for a modern one. The gated set is deliberately the two proven advertisement/dispatch disagreements (completion/complete, resources/subscribe|unsubscribe); widening needs its own evidence per #2434. Outside the gated set the accept-liberally rule still applies, so the 2026 comment's reading holds exactly where a disagreement was proven.
- 2024-11-05, 2025-03-26: "Both parties **SHOULD**: … Only use capabilities that were successfully negotiated" https://modelcontextprotocol.io/specification/2025-03-26/basic/lifecycle#operation
- 2025-06-18, 2025-11-25: "Both parties **MUST**: …" https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#operation ; changelog "Change **SHOULD** to **MUST** in Lifecycle Operation".
- A server _accepting_ an un-negotiated method (mcpx's accept-liberally rule) is not clearly "using" a capability; a _client_ calling one clearly is. The 2026 MethodNotFoundError comment ("or one gated behind a server capability the server did not advertise") says the server should refuse such calls — https://modelcontextprotocol.io/specification/2026-07-28/schema#methodnotfounderror — contradicting accept-liberally for 2026.

**C9. Reserved `_meta` prefixes changed incompatibly (2025-06-18 → 2025-11-25).**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep): mcpx neither validates `_meta` prefixes per era nor varies the prefixes it generates by era. It reads and writes the fixed named 2026 protocol keys (`io.modelcontextprotocol/protocolVersion`, `/clientCapabilities`, `/clientInfo`, `/serverInfo`, `/subscriptionId`, `/logLevel`, `/related-task`; internal/mcpserver/conn.go, listen.go) and takes them at face value wherever they appear — `requestVersion` (internal/mcpserver/server.go) trusts the protocolVersion key on any request. A 2025-06-18 peer's own data under those exact keys would be read as protocol data, but a legacy peer declares its version at initialize, not in `_meta`; stamping the protocol keys is itself the modern declaration, so the face-value reading is the recorded choice.
- 2025-06-18: "Any prefix beginning with zero or more valid labels, followed by `modelcontextprotocol` or `mcp`, followed by any valid label, is **reserved** … `modelcontextprotocol.io/`, `mcp.dev/`, `api.modelcontextprotocol.org/`, and `tools.mcp.com/` are all reserved." https://modelcontextprotocol.io/specification/2025-06-18/basic/index#meta
- 2025-11-25+: "Any prefix where the second label is `modelcontextprotocol` or `mcp` is **reserved** … `io.modelcontextprotocol/` … However, `com.example.mcp/` is NOT reserved" https://modelcontextprotocol.io/specification/2026-07-28/basic/index#meta
- `io.modelcontextprotocol/` — the prefix of every 2026 protocol key — is **not** reserved under the 2025-06-18 rule (nothing follows `modelcontextprotocol`), so a 2025-06-18 implementation could legally have used it for its own data. Conversely `modelcontextprotocol.io/` and `tools.mcp.com/` are reserved in 2025-06-18 and free in 2025-11-25.

**C11. Error codes -32002 and -32042.**

- **Disposition:** Peer-settled — dual-era code choice is in code: legacy `-32002` (`codeResourceNotFoundLegacy`, internal/mcpserver/server.go) vs 2026 `-32602` (headline 6), and `-32042` belongs to the 2025-11-25 era only — the client propagates it untouched (internal/mcpclient/client.go:630); the server-side return gap is recorded at section E, spec-internal item 2.
- 2025-11-25 (and earlier for -32002): resource-not-found is -32002; `URL_ELICITATION_REQUIRED = -32042` under "Implementation-specific JSON-RPC error codes [-32000, -32099]". https://modelcontextprotocol.io/specification/2025-11-25/schema#urlelicitationrequirederror
- 2026-07-28: "Implementations of this protocol version **MUST NOT** emit these codes: `-32002` … `-32042`" https://modelcontextprotocol.io/specification/2026-07-28/basic/index#error-codes
- 2025-11-25 called -32000..-32099 wholly implementation-specific; 2026 carves -32020..-32099 out as spec-only. Any legacy SDK code in -32020..-32099 other than -32042 becomes forbidden to emit under 2026. A dual-era server must choose the code by the era of the request.

**C15. Lifecycle requirement itself.**

- **Disposition:** Peer-settled — the dual-era server keys lifecycle off the request's era: legacy `initialize` is served on the legacy path, while the modern path takes `_meta`-versioned requests and answers unknown/removed methods `-32601` (internal/mcpserver/server.go:879, :916).
- 2024-11-05..2025-11-25: "All implementations **MUST** support the base protocol and lifecycle management components." https://modelcontextprotocol.io/specification/2025-11-25/basic/index
- 2026-07-28: "All implementations **MUST** support the base protocol, versioning, and the message patterns." — and `initialize` is an unknown method to a modern-only server. https://modelcontextprotocol.io/specification/2026-07-28/basic/index

**C16. Where capabilities live, and whether they persist.**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep): no modern-path handler reads stored capabilities. `peerFor` (internal/mcpserver/conn.go) builds the governing `Peer` per request: a request carrying an `_meta` version gets its capabilities from that request's own `clientCapabilities` (`requestCapabilities(params)`); connection-stored caps (`SetCapabilities`, from the legacy handshake) are consulted only when the request declares no `_meta` version — the legacy path, where remembering is required. The `Peer` type comment records the rule: modern "forbids a server from remembering the last one".
- Legacy: capabilities "establish which optional protocol features will be available during the session" https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#capability-negotiation
- 2026: "Servers **MUST NOT** rely on prior requests … (e.g., capabilities, protocol version, client identity)" and schema "Servers MUST NOT infer capabilities from prior requests." https://modelcontextprotocol.io/specification/2026-07-28/basic/index#statelessness
- Remembering caps is required in one era and forbidden in the other; a dual-era server must key the rule off the request, not the connection.

**C17. `serverInfo` placement and `instructions`.**

- **Disposition:** Recorded reading — mcpx follows the 2026 placement (see the item text): `supportedVersions` in the discover result, `serverInfo` in `_meta`, and `ttlMs`/`cacheScope` from the modern envelope.
- Legacy: `InitializeResult.serverInfo` (required), `instructions?` top-level.
- 2026: `serverInfo` only in `_meta["io.modelcontextprotocol/serverInfo"]` (SHOULD, every result); `DiscoverResult.instructions` top-level. https://modelcontextprotocol.io/specification/2026-07-28/server/discover#discoverresult
- mcpx's discover answer now uses the 2026 placement: `supportedVersions` in the result and `serverInfo` in `_meta` (added by the envelope to every modern result). The discover result also carries `ttlMs`/`cacheScope`, added by the modern envelope as for every cacheable result (headline 12).

**C18. Timeouts relocated and reworded.**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep): yes — the era split is implemented in `Client.cancelled` (internal/mcpclient/modern.go). Over modern Streamable HTTP the client sends no `notifications/cancelled` at all (closing the response stream is the cancellation, and the caller's context has already closed it); on legacy transports and modern stdio (where it is a MUST) the notification is sent. Timeouts take the same path, with the reason preserved (`cancelReason`: a deadline reports "timeout", PC-08/#1924).
- 2025-03-26..2025-11-25 lifecycle: "the sender **SHOULD** issue a cancellation notification for that request" https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#timeouts
- 2026-07-28 cancellation page: "the sender **SHOULD** cancel the request and stop …" https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation#timeouts (cancellation owner has the details; the change matters because on HTTP 2026 cancellation is closing the stream, not a notification).

#### Within one revision

**C8. "requests other than pings and logging" (2024-11-05..2025-11-25).** "The server **SHOULD NOT** send requests other than pings and logging before receiving the `initialized` notification." https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#initialization — logging is `notifications/message`, a notification, so the exception is to a rule about requests. Read literally, notifications are unrestricted before `initialized`; read as intended, "messages" was meant and progress/list_changed notifications are discouraged.

- **Disposition:** Recorded reading — the literal reading is recorded: the sentence restricts requests, so notifications before `initialized` are not restricted by it, whatever the drafters intended by "logging".

**C10. -32000..-32019: "legacy" (prose) vs "implementation-defined" (schema), 2026-07-28.**

- **Disposition:** Recorded reading — audited 2026-11-11 (#1974 sweep; qualified on PR #8652 review): mcpx's server _generates_ no code in `-32000..-32019` on any era. The server's own `-320xx` emissions are `-32002` (legacy resource-not-found, era-keyed — item C11), `-32020`/`-32021`/`-32022` (2026 spec-defined), and `-32042` (2025-11-25 era; see section E spec-internal item 2 for its server-side gap). One relayed exception: the client's synthesized `-32000` (`codeStreamLost`, internal/mcpclient/http.go — a transport that closed before answering) is recognised as an upstream fault (`upstreamFault`, internal/daemon/callerr.go), converted to `mcpserver.UpstreamError` (`relayedFault`, internal/cli/serve.go) and relayed by the ask path to the downstream peer unfiltered — so a closed upstream connection can put -32000 in an answer a peer receives. The audit's conclusion is therefore split: directly generated server errors honour the prose SHOULD NOT with no grandfathering needed; relayed errors pass the upstream's (or the client's synthesized) code through by design, as everywhere else in the relay.
- Prose: "**`-32000` to `-32019` — legacy.** … new implementations **SHOULD NOT** use codes from this sub-range at all." https://modelcontextprotocol.io/specification/2026-07-28/basic/index#error-codes
- Schema comment: "`-32000` to `-32019`: implementation-defined. Existing SDKs and implementations use codes here for their own purposes; the specification will never define codes in this sub-range" — no SHOULD NOT. Changelog item 12: "`-32000` to `-32019` remains implementation-defined (existing SDK usage is grandfathered)". https://modelcontextprotocol.io/specification/2026-07-28/changelog#minor-changes
- Also prose "Apart from `-32002` … receivers **MUST NOT** assume any specific meaning" — but -32002 is in the legacy sub-range, and the same page tells clients to accept it as resource-not-found: a single spec-assigned meaning inside a range the schema says "the specification will never define codes in".

**C12. Request `params` optional (prose/type) vs required `_meta` (schema), 2026-07-28.**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep): both halves hold in code. The modern client always sends params carrying the required `_meta`: `withMeta` (internal/mcpclient/modern.go) builds the params object (from empty/null if needed) and sets `protocolVersion`, `clientCapabilities`, and `clientInfo` on every modern request. The server rejects the mirror case: a modern request missing a required `_meta` field gets the `missingMeta` answer (internal/mcpserver/transport.go), and `-32602` maps to HTTP 400.
- basic/index shows `params?: { [key: string]: unknown }` for requests. https://modelcontextprotocol.io/specification/2026-07-28/basic/index#requests
- Schema `RequestParams { _meta: RequestMetaObject }` with required `protocolVersion`/`clientCapabilities`; "fields marked as required **MUST** be included on every request". So every 2026 request has `params`, including ones legacy defined without params. The generic `Request.params?` is kept "to allow unofficial extensions".

**C13. Error for a legacy `initialize` at a modern-only server, 2026-07-28.**

- **Disposition:** Recorded reading — mcpx answers an unknown method on the modern path with `-32601` (internal/mcpserver/server.go:879), i.e. the versioning matrix's unknown-method reading, not the `-32602` the malformed-request MUST picks.
- basic/index: "A request missing any required field is malformed; the server **MUST** reject it with JSON-RPC error code `-32602` (Invalid params). On HTTP, the response status **MUST** be `400 Bad Request`." https://modelcontextprotocol.io/specification/2026-07-28/basic/index#meta
- versioning matrix (Legacy/Modern): "the server rejects `initialize` with a JSON-RPC error; the exact code is implementation-defined (`initialize` is an unknown method and the request also lacks the required `_meta` fields)." https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning#compatibility-matrix
- stdio page: legacy servers answer pre-initialize probes "commonly `-32601` or `-32602`". Unknown-method (-32601) and malformed (-32602) are both reachable; the MUST picks one, the matrix says either.

**C14. HTTP era detection: `400` vs `4xx`, 2026-07-28.**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep): the matrix governs. In `judge` (internal/mcpclient/probe.go), a reply to `server/discover` carrying a recognised modern error is judged modern whatever the status; any other 4xx (400–499) is `isLegacy` — "A 4xx that is not a recognised modern error is how a legacy Streamable HTTP server rejects a request it does not understand" — while a 5xx concludes nothing about the era (`isFatal`, nothing cached). See also section B item C9.
- Streamable HTTP: "On `400 Bad Request`, the client **SHOULD** inspect the response body before falling back" https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http#backward-compatibility
- Versioning matrix (Dual-era/Legacy): "the modern request returns a `4xx` without a recognized modern error body, and the client falls back" https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning#compatibility-matrix
- A legacy 2025-03-26..2025-11-25 server answering a session-less non-initialize POST commonly returns 400 or 404 (session required / unknown session); the binding page only covers 400.

**C19. "Extensions … negotiated during initialization" in a revision with no initialization, 2026-07-28.**

- **Disposition:** Recorded reading — the versioning page governs over the index page's sentence: extensions are negotiated per request via capabilities and `server/discover`, there being no initialization in 2026-07-28.
- index.mdx: "Extensions are always opt-in and require explicit support from both client and server, negotiated during initialization." https://modelcontextprotocol.io/specification/2026-07-28/index#extensions
- versioning: extensions are advertised in capabilities, i.e. per request (`clientCapabilities.extensions`) and via `server/discover`. https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning#extension-negotiation

**C20. Architecture page vs statelessness, 2026-07-28.**

- **Disposition:** Recorded reading — the architecture page does not govern: servers declare features on `server/discover`, per-request declaration is the client's, and sampling's deprecation status is as in deprecated.mdx.
- architecture: "servers declare their supported features on each request" https://modelcontextprotocol.io/specification/2026-07-28/architecture/index#capability-negotiation — servers declare on `server/discover` only; per-request declaration is the client's.
- architecture keeps "Built on JSON-RPC, MCP provides a protocol focused on context exchange and sampling coordination" while Sampling is Deprecated (deprecated.mdx).
- architecture: "Receiving resource update notifications requires opening a `subscriptions/listen` stream" vs changelog: the server "acknowledges" — no server capability gate stated for update notifications, while `ServerCapabilities.resources.subscribe` still exists in schema.

**C21. Notifications direction vs server-initiated cancellation, 2026-07-28.**

- **Disposition:** Recorded reading — covered by the headline 1 reading: the server-sent `notifications/cancelled` that terminates a `subscriptions/listen` stream is the one exception to the patterns page's direction rule.
- patterns/index: "The **client** sends JSON-RPC _requests_ and _notifications_. The **server** answers each request with a JSON-RPC _response_ … optionally preceded by _notifications_ scoped to that request." https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/index
- schema CancelledNotification: "On stdio, the server also sends this notification, solely to terminate a `subscriptions/listen` stream" and CancelledNotificationParams.requestId "MUST correspond to the ID of a request the client previously issued" — a server-sent cancel that refers to the client's request, i.e. not "scoped to" a request it is answering but terminating it. (Cancellation/subscriptions owners hold the full version of this.)

**C22. `resultType` unknown-value rule vs open type, 2026-07-28.**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep; corrected the same day on Codex review of PR #8652, which caught that the first verification stopped at the schema validator): end-to-end, mcpx follows the basic page's MUST, not the schema's open type. In response validation (internal/mcpspec/message.go), `resultType` is a discriminator only for the two shapes mcpx must tell apart — `input_required` validates as InputRequiredResult and `task` is an extension error; any other value, recognised or not, falls through to validation against the method's own result definition. But the validator is not the final acceptance decision: on the modern client path, `Client.callReissue` (internal/mcpclient/client.go, the resultType switch) returns `InvalidResultError` for any unrecognised `resultType` — covered by `TestResultType`'s `resulttype-unknown-invalid` subtest (internal/mcpclient/conformance_client_test.go), which expects `"partial"` to be rejected. An absent `resultType` still behaves as `complete` at both layers. So the conflict resolves in favour of the basic page at the client layer; the schema's open type survives only as the validator's shape rule.
- basic/index: "A `resultType` of any value unrecognized by the client **MUST** be considered invalid." https://modelcontextprotocol.io/specification/2026-07-28/basic/index#resulttype
- schema: `type ResultType = "complete" | "input_required" | string;` and "Servers implementing this protocol version MUST include this field. For backward compatibility, when a client receives a result from a server implementing an earlier protocol version … the client MUST treat the absent field as `\"complete\"`." A client cannot tell a pre-2026 server from a 2026 server that forgot the field, and on a response to a request that carried `protocolVersion: 2026-07-28` the server by definition is not "implementing an earlier protocol version" — yet the only rule given is absent ⇒ complete.

**C23. `server/discover` field names: versioning page vs mcpx (not a spec-internal conflict; recorded because it breaks interop).** Spec: `supportedVersions` (schema DiscoverResult, discover.mdx, versioning page text "learn the server's supported versions"). When recorded, mcpx server and client both used `protocolVersions` and top-level `serverInfo`. Fixed: the server emits `supportedVersions` (internal/mcpserver/server.go, `server/discover` case) with `serverInfo` in `_meta`, and the client parses `supportedVersions` (internal/mcpclient/probe.go). No longer an interop break; kept as the record of one.

- **Disposition:** Recorded reading — resolved by fixing mcpx to the spec's names (see the item text): the server emits `supportedVersions` (internal/mcpserver/server.go) and the client parses it (internal/mcpclient/probe.go). Kept as the record of the break.

**C24. Method-not-found for unadvertised-capability methods: the 2026-07-28 schema guidance vs liberal acceptance in every earlier era (#7844).**

- **Disposition:** Peer-settled — the advertised-capability gate in `handle` (internal/mcpserver/server.go) refuses `-32601` for a method whose gating capability was not advertised to the peer, and the gate is era-split by expressibility (`gateEraApplies`): it judges a peer only where the peer's revision defines the feature that makes the advertisement expressible. Per family: **2026-07-28 gets `-32601`** for the skills extension methods (`skills/list`, `skills/get`, `resources/directory/read`) whenever the skills extension was not in the peer's advertisement — i.e. whenever no skills are served; **pre-2026 peers keep liberal acceptance** of those same methods, because no revision before 2026-07-28 has an `extensions` field in `ServerCapabilities`, so there is no advertisement they could have received to gate on (the same rule as the completions exemption, #2716: 2024-11-05 cannot be refused `completion/complete` for lacking a capability it cannot be advertised). The two original gated families are unchanged: `completion/complete` gated on `completions` only from the revisions that define it, `resources/subscribe|unsubscribe` gated on the `resources.subscribe` boolean in every era (that advertisement exists since 2024-11-05). `tools/*`, `resources/list|read` and `prompts/*` are not gated and not liberal-accepted either: `capabilities()` advertises their capabilities unconditionally, so no peer is ever unadvertised for them. The tasks methods are not double-gated: `handleTask` already carries the era-exact rules (core tasks are 2025-11-25 only; extension tasks refuse `-32601` unless the peer declared the tasks extension), which are stricter than an advertisement gate and compose with it. An unknown method on the modern path remains `404` + `-32601` (transport), independent of this gate. Covered by the `TestCapabilityGate*` tests (internal/mcpserver/capability_gate_test.go), which the conformance matrix row `errors-method-not-found-for-unadvertised-capability` now cites instead of gap #257.
- 2026-07-28 schema, `MethodNotFoundError`: the error a server returns for a method whose capability it did not advertise. https://modelcontextprotocol.io/specification/2026-07-28/schema#methodnotfounderror
- Every earlier revision: no `MethodNotFoundError` advertisement rule and no `extensions` field in `ServerCapabilities`; mcpx's own record of the older posture is `Defines` (internal/mcpserver/revisions.go): "mcpx accepts every method it implements from any revision — a server offering more than its revision requires withholds nothing."

## B. Transports and authorization

C1. **Server-to-client requests / client-to-server responses: legal ≤2025-11-25, forbidden 2026-07-28.**

- **Disposition:** Peer-settled — frame legality is keyed to the connection's era in code: a modern connection carries no server-initiated wire requests (see section A item C3), so the forbidden frames cannot arise on it; legacy connections permit them.
- 2025-11-25: "The server **MAY** send JSON-RPC _requests_ and _notifications_ before sending the JSON-RPC _response_." — https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#sending-messages-to-the-server ; POST body "**MUST** be a single JSON-RPC _request_, _notification_, or _response_" (same anchor).
- 2026-07-28: "The server **MUST NOT** send independent JSON-RPC _requests_ on this stream." — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http#receiving-messages ; "The client **MUST NOT** send JSON-RPC _responses_." — #sending-messages ; stdio: "The server **MUST NOT** write JSON-RPC _requests_ to `stdout`." / "The client **MUST NOT** write JSON-RPC _responses_." — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio#receiving-messages
- Consequence: on one mcpx endpoint/process, whether a frame is legal depends on the connection's era, not the endpoint.

C2. **JSON-RPC batching: required-to-accept in 2025-03-26, removed 2025-06-18.**

- **Disposition:** Peer-settled — same site as section A item C1: `batchRefused` / `runBatch` (internal/mcpserver/transport.go:106-116); batches are received for 2025-03-26 only.
- 2025-03-26 stdio: "Messages may be ... a JSON-RPC batch" — https://modelcontextprotocol.io/specification/2025-03-26/basic/transports#stdio ; HTTP: "An array batching one or more _requests and/or notifications_" — #sending-messages-to-the-server
- 2025-06-18: "Messages are individual JSON-RPC requests, notifications, or responses." ; "**MUST** be a single JSON-RPC _request_, _notification_, or _response_." — https://modelcontextprotocol.io/specification/2025-06-18/basic/transports#stdio . Changelog: "Remove support for JSON-RPC batching (PR #416)".
- 2024-11-05 transports page is silent on batching (JSON-RPC 2.0 allows it).

C3. **Relatedness of messages on a POST's SSE stream: SHOULD → MUST.**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep, section B; qualified on PR #8652 review): mcpx's own notifications are related by construction — request handling is bound to that POST's exchange sender (`withSender(ctx, ex.send)`, internal/mcpserver/server.go), and session-level notifications take the GET stream via `streamPush` (internal/mcpserver/transport.go), dropped when none is open, never rerouted onto a POST stream. One recorded gap, for _relayed upstream_ log messages: relays are registered per upstream client, not per call, and `relayNotification` (internal/mcpclient/relay.go) fans a `notifications/message` out to every active relay on that client whose level matches — so when two concurrent downstream calls share an upstream instance and both requested logs, one call's log can be written to the other call's POST stream by its `CallRelay`. The sender binding therefore does not by itself establish relatedness for relayed logs; closing that needs per-call relay scoping in the client, not yet implemented.
- 2025-11-25: "These messages **SHOULD** relate to the originating client _request_." (#sending-messages-to-the-server)
- 2026-07-28: "These notifications **MUST** relate to the originating client request." (#receiving-messages). Unrelated server messages have no home except `subscriptions/listen`.

C4. **Closing a POST SSE stream before the response.**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep, section B): mcpx's server never closes a POST SSE stream before the response, in any era, and the 2025-11-25 connection/stream distinction is not implemented — its precondition (resumability) is absent server-side: SSE frames are written with no event IDs (`eventStream.write`, internal/mcpserver/transport.go, `data:` only) and there is no replay buffer. `finish` (internal/mcpserver/server.go) ends a streaming exchange only by sending the response on it ("The stream carried the questions; it carries the answer too, and then ends"). So early close happens only when the client goes away, which is the cancellation/lost-request case of item C6 — on 2026 exactly the prescribed semantics; on legacy a client may resume against other servers, but an mcpx POST stream carries no ID to resume from.
- 2025-03-26..2025-06-18: "The server **SHOULD NOT** close the SSE stream before sending the JSON-RPC _response_ ... unless the session expires." — https://modelcontextprotocol.io/specification/2025-06-18/basic/transports#sending-messages-to-the-server
- 2025-11-25: "the server **MAY** close the _connection_ (without terminating the _SSE stream_) at any time" (after an event id) — https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#sending-messages-to-the-server . Legal only via the connection/stream distinction, which requires resumability.
- 2026-07-28: no resumability, and closing the stream **is** cancellation (C6), so a server can no longer close early without losing the request.

C5. **Resumability / `Last-Event-ID` / event IDs: optional 2025-03-26..2025-11-25 (with priming SHOULD in 2025-11-25), removed 2026.**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section B): the modern path never resumes and never sends `Last-Event-ID`. In the HTTP transport's SSE loop (internal/mcpclient/http.go), a broken modern stream goes straight to `lost(reqID)` ("2026-07-28 has no resumption: a broken response stream loses the in-flight request"); `resume()` with its GET + `Last-Event-ID` (internal/mcpclient/http.go, `get`) is reachable only for legacy frames. The conformance suite asserts the negative: no request of a modern session carries a `Last-Event-ID` header (internal/conformance/transport_test.go, `streamable-http-no-resumability`). Server-side, GET is a legacy session's notification stream only; a modern-versioned GET is refused 405 (internal/mcpserver/transport.go, serveGET).
- 2025-11-25: "The server **SHOULD** immediately send an SSE event consisting of an event ID and an empty `data` field" ; "Resumption is always via HTTP GET with `Last-Event-ID`." — #resumability-and-redelivery
- 2026-07-28: "Resumable SSE streams via `Last-Event-ID` are not supported." (#receiving-messages); modern-only server "SHOULD" ignore `Last-Event-ID` (#earlier-streamable-http-revisions).

C6. **Disconnect semantics inverted.**

- **Disposition:** Peer-settled — the era split is in code (headline 3): in a session a dropped connection is not a cancellation (legacy SHOULD NOT; the client cancels explicitly), while a sessionless disconnect is treated as the cancellation signal (internal/mcpserver/server.go, session disconnect block).
- 2025-03-26..2025-11-25: "Disconnection **SHOULD NOT** be interpreted as the client cancelling its request. To cancel, the client **SHOULD** explicitly send an MCP `CancelledNotification`." — https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#sending-messages-to-the-server
- 2026-07-28: "Closing the SSE response stream **MUST** be treated by the server as cancellation of that request." — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http#cancellation ; "on Streamable HTTP, closing the SSE response stream is itself the cancellation signal and no `notifications/cancelled` message is expected" (#sending-messages Note); cancellation page: "The server **MUST** treat a client disconnect as cancellation of that request." — https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation#transport-specific-cancellation
- Spec-internal (2026): the streamable-http page ties cancellation to "Closing the SSE response stream"; the cancellation page to "a client disconnect" — the latter also covers `application/json` responses, which have no SSE stream. A dual-era server must key the disconnect rule to the request's era.

C7. **HTTP 404 meaning.**

- **Disposition:** Peer-settled — era-keyed on both sides: the client recovers a session-carrying 404 by re-initialising only on the legacy path, and surfaces a modern-era 404 (internal/mcpclient/client.go:1138-1145); the server answers an unknown method on the modern path with 404 + `-32601` (internal/mcpserver/server.go:879). See headline 10.
- 2025-03-26..2025-11-25: 404 = session terminated; "When a client receives HTTP 404 in response to a request containing an `Mcp-Session-Id`, it **MUST** start a new session" — https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#session-management ; backcompat: 404 on POST ⇒ try HTTP+SSE GET (#backwards-compatibility).
- 2026-07-28: 404 = unknown method: "it **MUST** respond with `404 Not Found` and a JSON-RPC error with code `-32601`" — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http#protocol-version-header . A 2025-11-25 client that still holds a session id and gets this 404 is required to re-initialize; a 2025-11-25-rule client probing with POST falls to HTTP+SSE. Only the 2026 rule ("and the response body is not a recognized modern JSON-RPC error") disambiguates.
- Also a change against JSON-RPC-over-HTTP practice in 2025-*, where a method-not-found error was an ordinary response (status not specified; in practice 200).

C8. **Missing `MCP-Protocol-Version` header.**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section B): both halves, exactly as the texts prescribe. Era routing (internal/mcpserver/server.go, the POST handler) sends a request to the modern path only when its body `_meta` names a protocol version or its header names a modern one; everything else is legacy, where serveLegacy records "Absent means 2025-03-26, or whatever the session negotiated". A request that lands on the modern path without the header is rejected by `checkModernHeaders` (internal/mcpserver/transport.go) with `headerMismatch` — code `-32020`, "MCP-Protocol-Version header is required".
- 2025-06-18..2025-11-25: server "**SHOULD** assume protocol version `2025-03-26`" — https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#protocol-version-header
- 2026-07-28: "**MAY** treat a request that omits the header as protocol version `2025-03-26`. A server that does not support such clients **MUST** reject a request without the header" (#protocol-version-header); Server Validation lists a missing `MCP-Protocol-Version` as a HeaderMismatch failure (#server-validation) → 400/-32020. Also 2025-11-25: "invalid or unsupported" header → 400 with no body format; 2026: unsupported → 400 + `UnsupportedProtocolVersionError`, mismatch → 400 + `HeaderMismatch`.
- 2025-06-18 header rule applies to "all subsequent requests" (after initialize); 2026: "Every POST request".

C9. **HTTP+SSE fallback trigger narrowed twice.**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section B): the fallback trigger is `legacyHTTPRefusal` (internal/mcpclient/probe.go): a legacy `initialize` failure converts to `LegacyHTTPRefusedError` — the signal to try the deprecated HTTP+SSE transport next (internal/pool/pool.go constructs `LegacySSETransport` on it) — only when the status is 400, 404, or 405 (the 2025-11-25 list) AND the body carries no JSON-RPC error at all (`he.rpc != nil` disqualifies). A recognised modern error body therefore never triggers the fallback, which is the 2026 condition; a 2025-03-26-era bare 4xx refusal still does. Era judging proper is the separate probe `judge` (see section A item C14).
- 2025-03-26..2025-06-18: "If it fails with an HTTP 4xx status code (e.g., 405 Method Not Allowed or 404 Not Found)" — https://modelcontextprotocol.io/specification/2025-06-18/basic/transports#backwards-compatibility
- 2025-11-25: "\"400 Bad Request\", \"404 Not Found\" or \"405 Method Not Allowed\"" — https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#backwards-compatibility (401/403 no longer trigger it — matters for OAuth-protected servers).
- 2026-07-28: those codes "**and** the response body is not a recognized modern JSON-RPC error" — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http#httpsse-transport-2024-11-05 . A 2025-11-25-rule client probing a modern-only 2026 server gets 400 (missing headers → HeaderMismatch) and then GETs, gets 405, and fails with a misleading diagnosis.

C10. **Re-issue-after-broken-stream MUST lives only in the changelog.**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section B): yes to both, and the changelog's MUST is implemented even though the transport page never states it. `roundTrip` (internal/mcpclient/client.go) re-issues a modern-era request exactly once, with a fresh ID, when its response stream broke unanswered (`isStreamLost` — the transport's own marked `-32000`, never a server-sent one); a second stream-lost surfaces, and a caller cancellation is never re-issued. `tools/call` is guarded: re-issue is allowed only when the tool's retained list-time annotations declare `readOnlyHint` or `idempotentHint` (`toolCallReissueAllowed`); an unknown or unannotated tool closes the gate, because re-issuing could execute it twice. Every other method re-issues automatically.
- Changelog major 9: "clients **MUST** re-issue it as a new request with a new request ID" — https://modelcontextprotocol.io/specification/2026-07-28/changelog
- Transport page only: "Resumable SSE streams via `Last-Event-ID` are not supported." — no MUST; stdio page: "in-flight requests are simply lost and the client can retry them" (no keyword) — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio#unexpected-termination . Also re-issuing a non-idempotent `tools/call` is not qualified anywhere.

C11. **Notification POSTs in 2026 have no defined header requirements, yet all POSTs need them.**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep, section B): mcpx takes the MUST side of the contradiction. `checkModernHeaders` (internal/mcpserver/transport.go) requires `MCP-Protocol-Version` on every modern POST, notifications included — its own comment records the split: "Notification POSTs have no header requirements in 2026-07-28; what a client did send must still agree." So `Mcp-Method`/`Mcp-Name` are required only of requests, but any header a notification does carry must mirror its body, and a modern notification (one whose body `_meta` names the version, which is what routes it to the modern path) without the version header is a `-32020` mismatch. As a client, mcpx mirrors headers on every modern frame it sends, notifications included (`setHeadersFor`, internal/mcpclient/http.go).
- "The client **MUST** include the request metadata headers on each POST request." / "Every POST request to the MCP endpoint **MUST** include an `MCP-Protocol-Version` header." vs Note: "header requirements for notification POSTs are not defined by this revision." and `Mcp-Method` "Required For: All requests" — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http#sending-messages . The same Note says no client→server notifications exist on HTTP in 2026 at all, while the rules for accepting them (202) remain.

C12. **Server-sent `notifications/cancelled` for subscription teardown: scope disagreement (2026-07-28).**

- **Disposition:** Recorded reading — the headline 1 reading governs: on stdio the server sends `notifications/cancelled` and, for a graceful end, the listen result; on HTTP it answers the listen request and closes the stream. See section C item C1. Implementation gap: mcpx does not follow that transport split — `announceEnd` (internal/mcpserver/listen.go:365-377) sends `notifications/cancelled` and then the listen result unconditionally, whatever the transport (for a modern HTTP stream the listen stream's `send` is the HTTP SSE sender, listen.go:183).
- schema.ts `CancelledNotification`: "On stdio, the server also sends this notification, solely to terminate a subscriptions/listen stream" — https://modelcontextprotocol.io/specification/2026-07-28/schema#cancellednotification
- cancellation page: "A server **MUST** send `notifications/cancelled` referencing a `subscriptions/listen` request ID when it tears down that subscription stream" (no transport qualifier) — https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation
- schema.ts `SubscriptionsListenResult`: "signalling that the subscription has ended gracefully ... this result is sent only when the server tears the subscription down" — so graceful teardown has two mandated signals (a result response and a cancelled notification), and on stdio the notification is also the only server→client message the 2026 index's "server-sent _responses_ and _notifications_" permits beyond responses. The stdio page's list of "three kinds of messages" the server writes does not include a server-sent `notifications/cancelled`. (Detail belongs to the subscriptions/cancellation owner; recorded here because it is transport-scoped.)

C13. **`MCP-Protocol-Version` header in 2025-03-26 authorization before the transport defines it.**

- **Disposition:** Moot — verified 2026-11-11 (#1974 sweep, section B): mcpx sends no authorization discovery requests at all (no well-known or metadata fetch exists in the client; see item C15), so the discovery half of the question never arises. The MCP-request half matches the era's implication by construction: the client sends `MCP-Protocol-Version` only from the 2025-06-18 floor up (`headerVersionFloor`, internal/mcpclient/http.go) — a frame negotiated to 2025-03-26 carries no version header.
- 2025-03-26 authorization: "MCP clients _SHOULD_ include the header `MCP-Protocol-Version: <protocol-version>` during Server Metadata Discovery" with example `MCP-Protocol-Version: 2024-11-05` — https://modelcontextprotocol.io/specification/2025-03-26/basic/authorization#server-metadata-discovery-headers
- 2025-03-26 transports page defines no such header; it arrives in 2025-06-18 (#protocol-version-header), whose backcompat rule assumes a header-less request is 2025-03-26 — i.e. a 2025-03-26 client following its own auth page sends a header on discovery but not on MCP requests.

C14. **Dynamic Client Registration: SHOULD → MAY → deprecated.**

- **Disposition:** Moot — verified 2026-11-11 (#1974 sweep, section B): mcpx implements no Dynamic Client Registration under any era's strength — there is no registration-endpoint code anywhere in the client — because it implements no OAuth flow at all: the `OAuth` config type (internal/mcpauth/mcpauth.go) exists so a configuration can express the flow and `mcpx doctor` can report what is missing, and its own comment records "The flow itself needs a browser and a callback listener and is not yet implemented" (`NeedsOAuth` is how a server requiring it is reported). A deprecated mechanism inside an unimplemented flow has no mcpx behaviour to disposition.
- 2025-03-26..2025-06-18: "**SHOULD** support the OAuth 2.0 Dynamic Client Registration Protocol" — https://modelcontextprotocol.io/specification/2025-06-18/basic/authorization#dynamic-client-registration
- 2025-11-25: "**MAY** support" — https://modelcontextprotocol.io/specification/2025-11-25/basic/authorization#dynamic-client-registration
- 2026-07-28: "Dynamic Client Registration is deprecated." — https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/client-registration#dynamic-client-registration . Yet 2026 adds a new MUST inside it (`application_type`).
- 2026 security-considerations still links the proxy-consent MUST to "dynamically registered client" — a MUST scoped to a deprecated mechanism.

C15. **Where the authorization server lives / discovery.**

- **Disposition:** Moot — verified 2026-11-11 (#1974 sweep, section B): neither. mcpx's client performs no authorization-server discovery in any era: no Protected Resource Metadata fetch, no well-known URI construction, and no 2025-03-26 default-path fallback exists in the code (the only well-known handling in mcpx is the daemon's own unrelated surfaces). Authorization is configuration, not discovery: static bearer headers from `internal/mcpauth`, or a declared `OAuth` config that resolves to `NeedsOAuth` because the flow is unimplemented (item C14).
- 2025-03-26: MCP server is (or fronts) the AS; "authorization base URL **MUST** be determined ... by discarding any existing `path` component"; default `/authorize`, `/token`, `/register` fallbacks **MUST** be used — https://modelcontextprotocol.io/specification/2025-03-26/basic/authorization#authorization-base-url
- 2025-06-18+: MCP server is a resource server only; clients "**MUST** use OAuth 2.0 Protected Resource Metadata for authorization server discovery" and no default-path fallback exists — https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization#overview . 2025-11-25+ uses path-inserted well-known URIs (keeps the path the 2025-03-26 rule discarded).

C16. **Token acceptance subject.**

- **Disposition:** Moot — verified 2026-11-11 (#1974 sweep, section B): nowhere, in any era — mcpx has no token-audience validation because it has no audience-bearing tokens. What it accepts is an opaque configured bearer: the daemon's `requireBearer` (internal/daemon/bearer.go) constant-time-compares the presented token against the configured one, and what it sends is the configured header from `internal/mcpauth` (whose `OAuth.Resource` is the RFC 8707 resource indicator a future flow would send, not a validation). With no JWT and no authorization server, there is no `aud` claim for either subject to check; the 2025-11-25 move of the MUST from AS to server changes nothing here.
- 2025-06-18: "Authorization servers **MUST** only accept tokens that are valid for use with their own resources." — https://modelcontextprotocol.io/specification/2025-06-18/basic/authorization#token-handling
- 2025-11-25+: "MCP servers **MUST** only accept tokens that are valid for use with their own resources." — https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization#token-handling

C17. **`WWW-Authenticate` on 401.**

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep, section B; corrected on PR #8652 review): a static-token challenge, with OAuth discovery unimplemented. When a bearer token is configured, the daemon's `requireBearer` middleware (internal/daemon/bearer.go) — which guards every /v1 and /mcp route — answers an unauthenticated request 401 with a bare `WWW-Authenticate: Bearer`. That meets the 2025-06-18 MUST (use the header on a 401). It does NOT implement either 2025-11-25+ discovery branch: the header branch requires the header to indicate the resource-metadata URL (`resource_metadata=…`), and there is no well-known metadata document either — mcpx publishes no Protected Resource Metadata anywhere. Recorded as the conformance registry does (`authz-401-www-authenticate`, internal/conformance/requirements.json): the challenge is a static-token 401, and authorization discovery is not implemented, consistent with items C13–C15.
- 2025-06-18: "MCP servers **MUST** use the HTTP header `WWW-Authenticate` when returning a _401 Unauthorized_" — https://modelcontextprotocol.io/specification/2025-06-18/basic/authorization#authorization-server-location
- 2025-11-25+: "MCP servers **MUST** implement one of the following discovery mechanisms" (header or well-known) — https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/authorization-server-discovery#protected-resource-metadata-discovery-requirements . A 2025-06-18 client that only parses the header fails against a well-known-only 2025-11-25 server.

C18. **Who accumulates scopes on step-up.**

- **Disposition:** Moot — verified 2026-11-11 (#1974 sweep, section B): mcpx's client has no step-up handling to accumulate with: no `insufficient_scope` processing exists anywhere in the client, because the OAuth flow it would belong to is unimplemented (item C14). What exists is up-front configuration only — `OAuth.Scopes` are "requested up front" and the server's `WWW-Authenticate` challenge is recorded in `internal/mcpauth` as "authoritative at runtime", which is as far as the code goes. Neither era's accumulation rule is implemented or violated.
- 2025-11-25 (server side): "**Recommended approach**: Include both existing relevant scopes and newly required scopes to prevent clients from losing previously granted permissions" ; client step 2 uses the Scope Selection Strategy — https://modelcontextprotocol.io/specification/2025-11-25/basic/authorization#runtime-insufficient-scope-errors
- 2026-07-28: "servers are not required to include the client's previously granted scopes" ; "Scope accumulation across operations is a client-side responsibility" ; client step 2: "computing the union of the client's previously requested scope set and the scopes from the current challenge" — https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization#runtime-insufficient-scope-errors . A 2025-11-25 client against a 2026 server that emits per-operation scopes drops earlier grants.

C19. **Sessions: mintable 2025-03-26..2025-11-25, removed 2026 — while 2026 still scopes legacy state "to the session (HTTP)".**

- **Disposition:** Peer-settled — sessions exist only on the legacy path in code (session minting, session-scoped state, and the session disconnect rule, internal/mcpserver/server.go); the modern path is per-request and stateless.
- 2026 changelog: "Remove protocol-level sessions and the `Mcp-Session-Id` header" ; streamable-http: modern-only server "ignore it, and do not mint or echo session IDs" (#earlier-streamable-http-revisions).
- 2026 versioning: "An `initialize` request selects legacy semantics, scoped to the stdio process (stdio) or the session (HTTP)" — https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning#backward-compatibility-with-initialization-based-versions . Not a contradiction for dual-era servers (they implement the legacy page too), but the 2026 transport page defines no session, so "the session (HTTP)" is defined only by the 2025-11-25 page it links.

C20. **"Supports both POST and GET" satisfied by 405.** 2025-* says the endpoint "**MUST** ... support both POST and GET" (#streamable-http) and, two sections later, that the server may "return HTTP 405 Method Not Allowed, indicating that the server does not offer an SSE stream" (#listening-for-messages-from-the-server). Spec-internal; the practical reading is that 405 is a conforming answer to GET.

- **Disposition:** Recorded reading — as the item states, the practical reading is that 405 is a conforming answer to GET; "support both" is read through the listening section, not against it.

C21. **Header name casing drift.** 2025-03-26..2025-06-18 `Mcp-Session-Id`; 2025-11-25 `MCP-Session-Id`; 2026 backcompat text back to `Mcp-Session-Id`. Harmless (2026: header names "**MUST** use case-insensitive comparisons") but any implementation that string-compares header names breaks.

- **Disposition:** Recorded reading — header names are compared case-insensitively (the 2026 rule, and Go `net/http` header handling throughout mcpx), so the casing drift is harmless here.

## C. Cancellation, progress, pagination, logging, completion, tasks, caching, MRTR, subscriptions

**C1 — 2026-07-28 server-initiated subscription teardown: three texts, three answers (spec-internal).**

- **Disposition:** Recorded reading — headline 1: on stdio send `notifications/cancelled` (the MUST), then the listen result for a graceful end (the SHOULD); on HTTP send the listen result and close the stream. Implementation gap (not settled behaviour): mcpx does not implement that transport split — the comment block at internal/mcpserver/listen.go (`closeListen`, :354) records honouring the MUST first and the result second with no transport qualifier, and `announceEnd` (:365-377) sends both frames unconditionally; for a modern HTTP stream the listen stream's `send` is the HTTP SSE sender (listen.go:183), so mcpx sends `notifications/cancelled` on HTTP too, following the cancellation page's unqualified MUST over the schema's stdio scoping.
- Cancellation page, intro (no heading): "A server **MUST** send `notifications/cancelled` referencing a `subscriptions/listen` request ID when it tears down that subscription stream (see [Subscriptions][subscriptions]). Servers **MUST NOT** send `notifications/cancelled` for any other purpose." and Behavior Requirements: "Server-sent cancellation notifications **MUST** reference a `subscriptions/listen` request, to terminate that subscription stream" — https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation , …#behavior-requirements
- Subscriptions page, Cancellation: "The **server** tears it down (e.g., during shutdown) — it **SHOULD** send a successful `subscriptions/listen` response to signal a graceful end (see Graceful Closure), then close the stream." and Graceful Closure: "When the server ends a subscription on its own initiative (for example, during shutdown), it **SHOULD** respond to the original `subscriptions/listen` request with a completion result before closing the stream." It never mentions a server-sent `notifications/cancelled`, and ends "See [Cancellation][cancellation] for the full rules." — https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/subscriptions#cancellation , #graceful-closure
- Schema `CancelledNotification`: "On stdio, the server also sends this notification, solely to terminate a subscriptions/listen stream … Servers MUST NOT use this notification to cancel any other request." — scopes the server-sent cancel to **stdio**; the prose MUST has no transport qualifier. https://modelcontextprotocol.io/specification/2026-07-28/schema#cancellednotification
- Streamable HTTP note: "The only client-sent notification in the core protocol, `notifications/cancelled`, is used only on the stdio transport" — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http#sending-messages-to-the-server (heading before "Receiving Messages"; anchor unverified).
- Unresolved questions: (a) MUST cancel, SHOULD respond, or both? Doing both means sending `notifications/cancelled` for request id N _and_ a result for id N, while the same cancellation page tells a _receiver_ of a cancellation that the canceller "SHOULD ignore any response … that arrives afterward" — here the canceller and responder are the same party. (b) On HTTP, is the server-sent cancel required (prose) or not sent at all (schema "On stdio")? (c) The `SubscriptionsListenResult` doc says it is "sent only when the server tears the subscription down", consistent with the subscriptions page, not with the cancellation page. Safest reading for an implementer: on stdio send `notifications/cancelled` (satisfies the MUST) **then** the listen result (satisfies the SHOULD, and the client can tell graceful from abrupt); on HTTP send the listen result and close the SSE stream. mcpx today does the stdio behaviour on every transport (see the disposition above) — recorded as an implementation gap against this reading, not as the reading being implemented.

**C2 — server-sent requests and server-sent cancellation: legal ≤2025-11-25 → forbidden 2026-07-28.**

- **Disposition:** Peer-settled — the server's own `notifications/cancelled` for a timed-out `elicitation/create` (internal/mcpserver/conn.go:396) can only fire on a legacy-era connection, because a modern connection never carries the wire request it would cancel (see the item text).
- ≤2025-11-25: "Either side can send a cancellation notification to indicate that a previously-issued request should be terminated." https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/cancellation
- 2026: "Servers **MUST NOT** send `notifications/cancelled` for any other purpose." (above), and "Servers **MUST NOT** initiate JSON-RPC requests" https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns ; "The previous pattern of server-initiated requests is no longer supported. This is a breaking change." https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/mrtr
- Consequence for a dual-era server (mcpx): `conn.go:265` (cancel own timed-out `elicitation/create`) must stay reachable only on legacy-era connections. It is today, because a modern connection never gets a wire request.

**C3 — 2026-07-28 client cancellation on HTTP (spec-internal).**

- **Disposition:** Recorded reading — era-split in code: as a client mcpx POSTs `notifications/cancelled` on stdio and legacy-era HTTP, but for a 2026-07-28 HTTP upstream it sends no notification — `cancelled()` returns early when the transport is an HTTPTransport with a meta version set (internal/mcpclient/modern.go:582), so closing the response stream is the cancellation signal there, as the transport section describes; notification cancellation remains for the other transports and eras. `TestModernHTTPCancellationClosesTheStream` (internal/mcpclient/http_conformance_test.go) verifies no cancellation notification is POSTed for a modern HTTP upstream.
- "A client **SHOULD** send a cancellation notification to indicate that a request it previously issued should be terminated." https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation
- vs "**Streamable HTTP**: Closing the SSE response stream is the cancellation signal. … No `notifications/cancelled` message is required or expected." …#transport-specific-cancellation, and the streamable-http note that notification POST header requirements "are not defined by this revision".
- The intro SHOULD is unqualified; the transport section contradicts it on HTTP. mcpx's code splits by era: no notification on a 2026-07-28 HTTP upstream (stream close carries the cancellation, internal/mcpclient/modern.go:582); the notification POST remains for stdio and legacy-era HTTP.

**C4 — HTTP disconnect meaning: "not cancellation" (SHOULD NOT) 2025-03-26..2025-11-25 → "is cancellation" (MUST) 2026-07-28.**

- **Disposition:** Peer-settled — same era split as section B item C6 / headline 3 (internal/mcpserver/server.go, session disconnect block).
- 2025-11-25: "Disconnection **SHOULD NOT** be interpreted as the client cancelling its request." / "To cancel, the client **SHOULD** explicitly send an MCP `CancelledNotification`." https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#sending-messages-to-the-server (same text 2025-03-26, 2025-06-18).
- 2026: "The server **MUST** treat a client disconnect as cancellation of that request." https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation#transport-specific-cancellation ; "Closing the SSE response stream **MUST** be treated by the server as cancellation" https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http#cancellation
- A dual-era HTTP server must pick behaviour by the request's era.

**C5 — empty cursor: allowed to mean "end" ≤2025-11-25 → forbidden 2026-07-28.**

- **Disposition:** Peer-settled — headline 8: `nextPage` (internal/mcpclient/client.go) treats a missing cursor as the end in every revision and an empty-string cursor as a valid cursor in 2026-07-28.
- ≤2025-11-25 only says "Treat a missing `nextCursor` as the end of results" (an empty-string cursor was unaddressed; common SDK practice treats `""` as end).
- 2026: "an empty string is a valid cursor and thus **MUST NOT** be treated as the end of results" https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/pagination#implementation-guidelines . Also 2026 drops "Don't persist cursors across sessions" (no sessions).

**C6 — who may send progress: either side ≤2025-11-25 → server only 2026-07-28.**

- **Disposition:** Peer-settled — follows section C item C2: a client has incoming requests to report progress on only in the legacy era; in 2026 progress is server-sent only.
- ≤2025-11-25: "Either side can send progress notifications" https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/progress
- 2026: "The server **MAY** send progress notifications to report the status of requests the client has issued." https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/progress . Follows from C2 (a client has no incoming requests to report on).

**C7 — progress monotonicity strength (prose vs schema, all revisions).**

- **Disposition:** Recorded reading — as the item states, the prose MUST governs over the schema's lowercase "should".
- Prose: "The `progress` value **MUST** increase with each notification" https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/progress#progress-flow
- Schema: "The progress thus far. This should increase every time progress is made, even if the total is unknown." https://modelcontextprotocol.io/specification/2026-07-28/schema#progressnotificationparams . Lowercase, not RFC — treat prose as governing.

**C8 — log messages without a requested level: MAY ≤2025-11-25 → MUST NOT 2026-07-28.**

- **Disposition:** Moot in the relay direction — verified 2026-11-11 (#1974 sweep): no path relays upstream logs to a host that requested no level. (Among hosts that did request one, delivery is per-client fan-out across concurrent calls — the relatedness gap recorded at section B item C3.) In `relayNotification` (internal/mcpclient/relay.go) a `notifications/message` is delivered only to relays whose `LogLevel` is non-empty and whose requested level the message meets (`LogAtLeast`); the Relay contract states it outright — LogLevel empty "means it asked for none, and OnMessage is never called". Nor is upstream asked on such a host's behalf: `beginRelay` stamps the `_meta` log level (the more verbose of the host's and the client's own, `moreVerbose`) only when the host named a level. The server direction is per-request by construction in 2026: the level rides the request's `_meta` and is validated there (internal/mcpserver/server.go), and a modern server with no level named sends its host nothing through mcpx's relay. Headline 9 closed on this site.
- ≤2025-11-25 schema: "If no logging/setLevel request has been sent from the client, the server MAY decide which messages to send automatically." https://modelcontextprotocol.io/specification/2025-11-25/schema#loggingmessagenotification
- 2026: "The server **MUST NOT** emit `notifications/message` for a request that does not include this field." https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/logging#per-request-log-level . Also session-wide → per-request, and `logging/setLevel` removed (changelog 5). Invalid level: ≤2025-11-25 rejects the `setLevel` call; 2026 "SHOULD reject that request" — i.e. the `tools/call` (or whatever) carrying the bad `_meta`.
- mcpx `docs/protocol.md` §2.2 says logging is "removed in 2026-07-28"; the spec _deprecates_ it (still in schema `ServerCapabilities.logging`, still has a MUST-declare rule). Only `logging/setLevel` is removed.

**C9 — `completions` capability: absent 2024-11-05 → MUST declare 2025-03-26+.** A 2024-11-05 server could answer `completion/complete` with no capability; from 2025-03-26 "Servers that support completions **MUST** declare the `completions` capability". A client gating on the capability will never ask a 2024-11-05 server unless it implements the era exception mcpx implements (see the disposition below). mcpx's server serves from 2024-11-05, so the un-gated case is live on its server side too.

- **Disposition:** Peer-settled — the client gates `completion/complete` on the declared `completions` capability, with the era exception implemented: a 2024-11-05 upstream (which had no capability to declare) is asked anyway, and its `-32601` is read as the same absence a later server signals by not declaring (internal/mcpclient/request.go:52-65, covered by request_test.go). The server side is not moot: mcpx serves from 2024-11-05 (`Oldest`, internal/mcpserver/revisions.go:14).

**C10 — "task required but not used" error code (2025-11-25, spec-internal).**

- **Disposition:** Peer-settled (implemented) — verified 2026-11-11 (#1974 sweep): the tool-level MUST wins for `tools/call`, as the item text argues. `maybeTask()` (internal/mcpserver/tasks.go) now refuses a non-task-augmented call to a tool whose `execution.taskSupport` is `"required"` with `-32601` (`codeMethodNotFound`, "this tool requires task-augmented execution"), before anything runs; the `-32600` of the protocol-errors list remains for request types with no tool-level rule. Previously the call executed ordinarily — `maybeTask` returned nil before any task-support check when no task was requested — which followed neither text. The refusal binds only a peer whose revision defines tasks (2025-11-25): an earlier legacy peer never saw the requirement (`execution` is stripped from its listings) and its plain call still runs (PR #8652 review). Covered by `TestLegacyNonAugmentedCallToRequiredToolIsRefused` (an "optional" tool called plainly still runs plainly) and `TestPreTaskEraCallToRequiredToolStillRuns` (2025-06-18). See headline 13.
- Tool-level: "If `execution.taskSupport` is `"required"` … Servers **MUST** return a `-32601` (Method not found) error if a client does not attempt to do so." https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks#tool-level-negotiation
- Protocol errors: "receivers **MAY** return …: Non-task-augmented request when receiver requires task augmentation for that request type: `-32600` (Invalid request)" …#protocol-errors (and the "Task augmentation required" example there uses -32600). For `tools/call` the MUST (-32601) should win; for other request types -32600.

**C11 — cancelled task finality: MUST stay cancelled (2025-11-25) → may end non-cancelled (2026 extension).**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep): the era split is implemented in the task store, keyed by which cancel entry point the path uses. The legacy path (internal/mcpserver/tasks.go, `tasks/cancel`) calls `Store.CancelImmediate` (internal/tasks/tasks.go): `cancelled` is recorded at once, before the reply, and stands whatever the work does afterwards — `finish` lets the first terminal recording under the lock win (conformance: tasks-cancelled-sticky). The modern extension path uses `Store.CancelWithReason`: a cooperative grace window in which the work may still reach a non-`cancelled` terminal status (`finish` records "completed during cancellation"). Each era gets its own text's behaviour from the same store. See headline 13.
- 2025-11-25: "…**MUST** transition the task to `cancelled` status before sending the response." "Once a task is cancelled, it **MUST** remain in `cancelled` status even if execution continues to completion or fails." …#task-cancellation ; and the `tasks/cancel` response is the Task.
- Extension: "Acknowledge cancellation requests with an empty result. Honor them when possible, but cancellation is cooperative — the task may still reach a non-`cancelled` terminal status." docs/extensions/tasks/overview.mdx#for-mcp-servers ; lifecycle table: "`cancelled` | The operation was cancelled (not always honored)."
- Also 2025-11-25 "Receivers **MUST** reject cancellation requests for tasks already in a terminal status … `-32602`" has no counterpart in the overview.

**C12 — `related-task` on task-operation messages (2025-11-25, spec-internal).**

- **Disposition:** Recorded reading — the carve-out reading in the item text: the MUST covers messages of the underlying work and the `tasks/result` response; task-management messages follow their SHOULD NOTs.
- "All requests, notifications, and responses related to a task **MUST** include the `io.modelcontextprotocol/related-task` key" …#associating-task-related-messages ; "All requests, responses, and notifications associated with a task **MUST** include…" …#related-task-metadata
- vs "Requestors **SHOULD NOT** include `io.modelcontextprotocol/related-task` metadata in these requests" (tasks/get, /result, /cancel), "receivers **SHOULD NOT** include … in the result messages" (tasks/get, /list, /cancel), and "the `notifications/tasks/status` notification **SHOULD NOT** include the `io.modelcontextprotocol/related-task` metadata". Read as: the MUST covers messages of the _underlying_ work (e.g. the elicitation a task raises and its response), plus the `tasks/result` response (explicit MUST); task-management messages are carved out. The text does not say so.

**C13 — extension opt-in wording (changelog vs extension page).**

- **Disposition:** Recorded reading — "unsolicited" is read as "without a `task` param", not "without declaring the extension": a task is never returned to a client that did not declare support (see the item text).
- Changelog 2026-07-28 item 6: the extension "allows servers to return task handles unsolicited without per-request opt-in" https://modelcontextprotocol.io/specification/2026-07-28/changelog
- Overview: "Never return a task to a client that did not declare support." and "Clients opt in once via the extension capability … No per-tool warmup or per-request flag." — but the capability itself is sent in per-request `_meta` ("Include the extension in its per-request capabilities"). "Unsolicited" means "without a `task` param", not "without declaring the extension". Model change vs 2025-11-25: requestor-driven (`task` param + tool `taskSupport`) → server-driven.
- Also 2025-11-25 `tasks/result`, `tasks/list` and client-side tasks (task-augmented sampling/elicitation) do not exist in the extension; `notifications/tasks/status` → `notifications/tasks` via `subscriptions/listen`, yet core `SubscriptionFilter` has no field for it (presumably extension-defined; not verifiable without ext-tasks).

**C14 — which results must carry cache hints (changelog vs caching page).**

- **Disposition:** Recorded reading — headline 12: the caching page and the schema govern over the changelog's list; `server/discover` results are `CacheableResult`s, and mcpx's modern envelope emits `ttlMs`/`cacheScope` on them (headline 12).
- Caching page includes `server/discover` in the MUST list; changelog item 5 lists "`tools/list`, `prompts/list`, `resources/list`, `resources/read`, and `resources/templates/list`" only. Page governs. Also the page says `ttlMs` absent "should only occur in older server versions" while schema makes `ttlMs`/`cacheScope` required — consistent (absence ⇒ legacy server). And `CacheableResult` doc: "how long … the client MAY cache this response before re-fetching" vs page "how long … the client MAY consider the result fresh" — wording only.

**C15 — 2026-07-28 "stream stays open … until the client cancels it" vs server teardown.** Subscriptions intro: "the stream stays open and delivers notifications until the client cancels it", then lists server teardown and transport close as other endings. Descriptive inconsistency only.

- **Disposition:** Recorded reading — descriptive inconsistency only, as the item states; the enumerated endings (client cancel, server teardown, transport close) govern over the intro's shorthand.

## D. Tools, resources, prompts, discover

**C1 — tool input-validation errors: protocol error → execution error (cross-revision).**

- **Disposition:** Settled in code — headline 5: the serve seam splits by the host's revision (`argumentErrorsAreResults`, internal/mcpserver/conn.go; #28540). A 2025-11-25 or later host gets an `isError` result, an older one gets `-32602`. The client choke still raises `-32602` internally (internal/mcpclient/schemacheck.go, internal/daemon/callerr.go), and /v1 is unchanged. The 2026-07-28 schema now says this outright under `InvalidParamsError`: invalid tool arguments are reported as tool execution errors.
  2024-11-05…2025-06-18: "Protocol Errors: Standard JSON-RPC errors for issues like: … Invalid arguments" and execution errors are "Invalid input data" — https://modelcontextprotocol.io/specification/2025-06-18/server/tools#error-handling.
  2025-11-25+: "Tool Execution Errors … Input validation errors (e.g., date in wrong format, value out of range)"; protocol errors are only "Malformed requests (requests that fail to satisfy CallToolRequest schema)" — https://modelcontextprotocol.io/specification/2025-11-25/server/tools#error-handling. Changelog: "Clarify that input validation errors should be returned as Tool Execution Errors rather than Protocol Errors" (SEP-1303). A server emitting `-32602` for a bad date is following 2025-06-18 and deviating from 2025-11-25. `isError:true` is legal in both, so the conservative choice is isError.

**C2 — resource-not-found code: `-32002` SHOULD → `-32602` MUST (cross-revision).**

- **Disposition:** Peer-settled — headline 6: the code is picked per request revision in code (legacy `-32002`, `codeResourceNotFoundLegacy`, internal/mcpserver/server.go; 2026 `-32602`).
  ≤2025-11-25: "Resource not found: `-32002`" (SHOULD) — https://modelcontextprotocol.io/specification/2025-11-25/server/resources#error-handling.
  2026-07-28: "servers **MUST** return a JSON-RPC error with code `-32602`"; "clients **SHOULD** also accept `-32002`" — https://modelcontextprotocol.io/specification/2026-07-28/server/resources#error-handling. Note 2026 also forbids new use of `-32000..-32019` codes except grandfathered (basic/index#error-codes), and `-32002` is in that range. A dual-era server must pick the code per request revision.

**C3 — resources list_changed delivery: 2026 resources page vs 2026 subscriptions rules (spec-internal).**

- **Disposition:** Recorded reading — follow the schema, as the item states: `resources/list_changed` is sent only on a listen stream whose filter requested it; the resources page's unqualified SHOULD does not govern.
  2026 resources: "servers that declared the `listChanged` capability **SHOULD** send a notification" (no stream qualifier) — https://modelcontextprotocol.io/specification/2026-07-28/server/resources#list-changed-notification.
  2026 tools/prompts say "to clients that have opened a `subscriptions/listen` stream with `toolsListChanged: true`", and SubscriptionFilter says "the server **MUST NOT** send notification types the client has not explicitly requested here" — https://modelcontextprotocol.io/specification/2026-07-28/schema#subscriptionfilter. Read literally, the resources page permits an unsolicited push that the schema forbids; the resources page was not updated. Follow the schema: only on a listen stream with `resourcesListChanged: true`.

**C4 — `resources.subscribe` capability meaning (cross-revision).**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section D): both halves. The RPC is legacy-only: `resources/subscribe`/`unsubscribe` map to `FeatResourceSubscribe` (internal/mcpserver/revisions.go method-features), which 2026-07-28 no longer defines, so a modern peer's call is answered method-not-found by the dispatch `Removed` check (internal/mcpserver/server.go) before it can run; on legacy connections the handler records the per-connection URI set and feeds the same notifier. The modern meaning of the flag is the listen filter: a legacy subscribe is itself re-expressed as `restartListen` with `ListenFilter{ResourceSubscriptions: uris}` (server.go), and a modern client's `resourceSubscriptions` filter on `subscriptions/listen` (internal/mcpserver/listen.go) drives the same delivery. The one capability bit — `resources.subscribe` in `capabilities()` (server.go) — gates the legacy RPC through the advertised-capability gate (`gatedCapability`) and describes listen-filter support on modern connections, exactly the flag's two lives.
  Legacy: client may call `resources/subscribe` (https://modelcontextprotocol.io/specification/2025-11-25/server/resources#capabilities). 2026: "whether the server supports resource-specific update notifications for resources requested through subscriptions/listen using the resourceSubscriptions filter" (https://modelcontextprotocol.io/specification/2026-07-28/server/resources#capabilities). `resources/subscribe`/`unsubscribe` are removed ("Replaces the former `resources/subscribe` RPC", schema#subscriptionfilter; changelog item 4). Same flag, different method behind it.

**C5 — `structuredContent` / `outputSchema` shape (cross-revision; prose vs schema in 2025-06-18/11-25).**

- **Disposition:** Peer-settled (implemented) — headline 7, dispositioned there: `downgrade()` (internal/mcpserver/revisions.go) now renders a non-object `structuredContent` into `content` for a 2025-06-18..2025-11-25 host and removes the field, per the conformance rows; see the headline index item 7 and `TestNonObjectStructuredContentIsRenderedForObjectOnlyHosts`.
  2025-06-18/2025-11-25 schema: `structuredContent?: { [key: string]: unknown }`; outputSchema "Currently restricted to type: \"object\" at the root level." — https://modelcontextprotocol.io/specification/2025-11-25/schema#calltoolresult.
  2026-07-28: "This can be any JSON value (object, array, string, number, boolean, or null)"; outputSchema "can be any valid JSON Schema 2020-12" — https://modelcontextprotocol.io/specification/2026-07-28/server/tools#structured-content. A 2026 upstream's array result is illegal to send to a 2025-11-25 client verbatim. (The 2025-06-18/11-25 prose says "a JSON object"; consistent with its schema.)

**C6 — list/changed delivery and per-connection variance (cross-revision).**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section D): delivery is era-split. Legacy: `NotifyToolsListChanged` (internal/mcpserver/reactive.go) broadcasts to the default connection and every session, unsolicited, as the legacy revisions allow. Modern: a connection is reached only through its `subscriptions/listen` stream, and `ListenFilter.allows` (internal/mcpserver/listen.go) is checked on the way out as well as at the notifier — a type the client's filter did not request is not sent, per the schema's MUST NOT (see item C3). Per-connection variance: no — for a given server mode every peer's `tools/list` is built from the same `surface(ctx)` (internal/mcpserver/passthrough.go): the merged pass-through list plus the gateway's own tools, or the reactive working set, which is server-wide state, not per-connection state. What differs per peer is only revision shaping (`downgrade`), never membership.
  Legacy list_changed is sent on the session to any client; 2026 only to opted-in listen streams (tools/prompts pages). 2026 adds "**MUST NOT** vary per-connection" for tools/prompts/resources lists — https://modelcontextprotocol.io/specification/2026-07-28/server/tools#capabilities; legacy imposes nothing, so session-scoped tool sets were legal before.

**C7 — where capabilities are declared (page vs page, 2026).**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section D): yes, all three, in the result itself. The `server/discover` handler (internal/mcpserver/server.go) returns `capabilities` computed by the same `capabilities()` that answers `initialize`, whose map always carries `tools`, `resources` (with `subscribe`), and `prompts` (each with its `listChanged` bit) — so the prompts page's MUST is met in the DiscoverResult, and tools/resources are observable in exactly the same place. (serverInfo is deliberately absent from the result body: 2026 moved it to `_meta`, which the modern envelope adds — item C12.)
  2026 prompts: "**MUST** declare the `prompts` capability in their `DiscoverResult`" — https://modelcontextprotocol.io/specification/2026-07-28/server/prompts#capabilities. 2026 tools/resources: "**MUST** declare the `tools` capability" with no location — https://modelcontextprotocol.io/specification/2026-07-28/server/tools#capabilities. Meanwhile discover prose makes calling discover optional ("a client may invoke any RPC inline"). So a client that never calls discover never sees server capabilities, yet tools/resources/prompts listChanged/subscribe semantics depend on them. Not a contradiction, but the capability is only observable via discover (or the listen ack's echoed filter).

**C8 — embedded resource "MUST include … MIME type" vs schema (prose vs schema, all revs).**

- **Disposition:** Recorded reading — as the item states: senders include the MIME type; receivers accept its absence, the schema's optional field governing interop.
  Prompts prose: "**MUST** include: A valid resource URI; The appropriate MIME type; …" — https://modelcontextprotocol.io/specification/2026-07-28/server/prompts#embedded-resources. Schema `ResourceContents.mimeType?` is optional in every revision. Senders should include it; receivers must accept its absence.

**C9 — resource_link in prompts (prose vs schema, 2025-06-18/2025-11-25).**

- **Disposition:** Recorded reading — the schema governs: `ResourceLink` is a legal `PromptMessage` content block from 2025-06-18, whether or not that era's page documents it (verified in the item text).
  `PromptMessage.content: ContentBlock` includes `ResourceLink` in the 2025-06-18 and 2025-11-25 schemas, but only the 2026 prompts page documents "Prompt messages **MAY** include links to Resources" — https://modelcontextprotocol.io/specification/2026-07-28/server/prompts#resource-links. (Verified: 2025-06-18 schema `PromptMessage.content: ContentBlock`, and `ContentBlock` includes `ResourceLink`.)

**C10 — discover call: MAY vs SHOULD (page-internal, conditional).**

- **Disposition:** Recorded reading — MAY in general, SHOULD for dual-era clients, and mcpx follows the SHOULD by default: an uncached connection under the default preference (`PreferModern`, internal/mcpclient/client.go:321-325) probes `server/discover` first (internal/mcpclient/probe.go:296). `initialize` goes first only under a legacy preference or a cached legacy era.
  "Calling `server/discover` is optional for clients" / schema "Clients **MAY** call it" vs "A client that supports both modern… and legacy… servers **SHOULD** send `server/discover` first" — https://modelcontextprotocol.io/specification/2026-07-28/server/discover#when-to-call. Reconciles as: MAY in general, SHOULD for dual-era clients on stdio. mcpx (dual-era client) probes `initialize` first by design.

**C11 — CacheableResult coverage: changelog vs schema.**

- **Disposition:** Recorded reading — headline 12: the schema governs over the changelog; `server/discover` also requires `ttlMs`/`cacheScope`, and mcpx's modern envelope emits both on the discover result.
  Changelog: "Require `ttlMs` and `cacheScope` fields on results returned by `tools/list`, `prompts/list`, `resources/list`, `resources/read`, and `resources/templates/list`" — https://modelcontextprotocol.io/specification/2026-07-28/changelog. Schema: `DiscoverResult extends CacheableResult`, and discover.mdx "This operation supports caching." Changelog omits discover (and prompts/get). Schema governs: discover also requires both fields.

**C12 — serverInfo placement (cross-revision) and required-ness.**

- **Disposition:** Recorded reading — same disposition as section A item C17: mcpx follows the 2026 placement on the modern path and the required top-level field on the legacy path.
  InitializeResult.serverInfo is a required top-level field in legacy; in 2026 it moves to `_meta['io.modelcontextprotocol/serverInfo']` and is optional SHOULD (https://modelcontextprotocol.io/specification/2026-07-28/server/discover#discoverresult). Same for `protocolVersion` (single) → `supportedVersions` (list).

**C13 — tool name guidance vs aggregator reality.**

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section D; corrected on PR #8652 review): the two surfaces differ. The pass-through surface never prefixes: names are served verbatim from the merged surface (`lookupPass`, internal/mcpserver/passthrough.go) and a collision is refused with an error naming both upstreams. The raw surface (`/mcp?codemode=false`) DOES prefix, exactly the 2026 note's strategy: `lookupRaw` (internal/mcpserver/codemode.go) exposes each tool as `<namespace>_<name>` (`TestCodemodeFalseListsRawToolsInsteadOfTheGatewaySurface` expects `db_greet`, `db_query`, `up_greet`), with collisions on the projected name refused the same way. On that surface the squeeze is real and currently unhandled: nothing truncates or re-checks the projected name, so an upstream name near the 128-char limit is served over it once prefixed. Recorded as the behaviour, with the missing length handling named rather than papered over.
  "Tool names **SHOULD** be unique within a server" + charset `[A-Za-z0-9_.-]` + ≤128 chars (2025-11-25+) vs the 2026 note that proxies "**SHOULD** implement a disambiguation strategy such as prefixing tool names with a server identifier" — prefixing makes the 128 limit and charset binding on the proxy's separator and on upstream names that are already long or non-conforming. Not contradictory; a squeeze.

**C14 — isError vs "tool not found" (schema vs mcpx, not spec-internal).** Recorded here because it is easy to misread: the CallToolResult comment keeps "errors in _finding_ the tool … should be reported as an MCP error response" in every revision; only _argument_ validation moved (C1).

- **Disposition:** Recorded reading — as the item states: errors in finding the tool are MCP error responses in every revision; only argument validation moved (section D item C1).

## E. Roots, sampling, elicitation

#### Cross-revision changes (a message legal in one revision is illegal or meaningless in another)

1. **Carriage of all three requests.** 2024-11-05–2025-11-25: server sends a JSON-RPC request

- **Disposition:** Peer-settled — mcpx bridges the eras by translation: wire requests on legacy connections, `inputRequests`/`inputResponses` entries on modern ones (internal/mcpserver/ask.go, internal/mcpserver/conn.go).
  (`"To request information from a user, servers send an \`elicitation/create\` request."`,
 https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation#elicitation-requests).
 2026-07-28: `"The previous pattern of server-initiated requests is no longer supported. This is a breaking change."` (https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/mrtr).`ClientResult`in the 2026 schema is
`EmptyResult`only — there is no client→server response message type at all. A proxy bridging eras must translate
 wire request ⇄`inputRequests`entry, and wire response ⇄`inputResponses` entry.

2. **Capability declaration.** "during initialization" (≤2025-11-25) → "in `_meta.io.modelcontextprotocol/clientCapabilities`

- **Disposition:** Peer-settled — era-keyed in code: declared at `initialize` on legacy connections and in per-request `_meta` client capabilities on modern ones, for roots, sampling and elicitation alike.
  on each request" (2026-07-28), for roots, sampling and elicitation. Same URLs as rows `*-declare-capability-*`.

3. **`roots.listChanged` and `notifications/roots/list_changed`.** ≤2025-11-25: "When roots change, clients that support

- **Disposition:** Peer-settled — the notification exists only in the legacy era; methods a revision removed are answered `-32601` on the modern path (internal/mcpserver/revisions.go:139; internal/mcpserver/server.go:916).
  `listChanged` **MUST** send a notification" (https://modelcontextprotocol.io/specification/2025-11-25/client/roots#root-list-changes).
  2026-07-28: capability is `roots?: {}`; changelog item 5: "Remove `ping`, `logging/setLevel`, and
  `notifications/roots/list_changed`" (https://modelcontextprotocol.io/specification/2026-07-28/changelog).

4. **Roots semantics.** ≤2025-11-25: "Roots define the boundaries of where servers can operate within the filesystem".

- **Disposition:** Recorded reading — for modern peers mcpx follows the 2026 reading (roots are informational guidance, not an access-control boundary); the legacy boundary wording governs legacy peers only.
  2026-07-28: "They are informational guidance rather than an access-control mechanism. The protocol does not enforce
  that servers stay within roots." (https://modelcontextprotocol.io/specification/2026-07-28/client/roots).

5. **Roots, Sampling deprecated** (SEP-2577) in 2026-07-28: "New implementations **SHOULD NOT** adopt it"

- **Disposition:** Recorded reading — deprecation is read as "should not adopt anew": mcpx continues to implement roots and sampling because its legacy peers require them; it does not treat the features as removed.
  (https://modelcontextprotocol.io/specification/2026-07-28/deprecated). Elicitation is not deprecated.

6. **Sampling error path.** ≤2025-11-25: "Clients **SHOULD** return errors for common failure cases" with `-1` for a

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): client-side failure, the second of the two expressible options. On the legacy wire an answer error keeps its typed code (`UserRejectedError` is -1, tool-shape -32602; internal/mcpclient `answer`, internal/mcpclient/modern.go). Under MRTR the same error makes `resolveInput` (internal/mcpclient/modern.go) return the error instead of a retry: the original call fails on the client and is never replayed — mcpx never omits the key silently and never fabricates an answer (the rate-limit design states the principle: a fabricated result "would claim a person decided, and nobody did"). The server observes exactly what the 2026 text prescribes: no replay.
  rejected request (https://modelcontextprotocol.io/specification/2025-11-25/client/sampling#error-handling). 2026-07-28:
  "If an error occurs or the user declines the sampling request, the client does not need to replay the initial call with
  an error message" (https://modelcontextprotocol.io/specification/2026-07-28/client/sampling#error-handling). Roots has
  the same change (`-32601`/`-32603` → no error path).

7. **Tools in sampling** exist only from 2025-11-25 (`tools`, `toolChoice`, `tool_use`/`tool_result` content, content

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): yes, at the relay's validator. `Client.answer` stamps the sampling era (`WithSamplingEra`, internal/mcpclient/modern.go) for the relay that answers, and internal/elicit/sampling.go validates against it: `content` is a single block before 2025-11-25 and a block or array from 2025-11-25 (`decodeSampleContent` with the era's `arrayOK`), tool_use/tool_result linkage and the user-message only-tool-results rule are checked per era, and a shape the peer's era cannot represent is answered -32602 (`ToolShapeError`) rather than relayed.
  arrays, `stopReason: "toolUse"`). 2024-11-05 `SamplingMessage.content` is `TextContent | ImageContent` (single block);
  2025-03-26 adds audio; arrays only from 2025-11-25. A 2025-11-25+ result with array `content` is unparseable by an
  older peer.

8. **`includeContext` values.** Plain in ≤2025-06-18; "soft-deprecated. Servers **SHOULD** avoid using these values ..."

- **Disposition:** Recorded reading — as the item states, the two texts are consistent in substance; the soft-deprecation date (2025-11-25) is the operative one.
  (https://modelcontextprotocol.io/specification/2025-11-25/client/sampling#capabilities); "deprecated under the feature
  lifecycle policy (SEP-2596)" in 2026-07-28. Schema 2026 `@deprecated` says "as of protocol version 2025-11-25" while the
  2026 changelog says "Reclassify ... (soft-deprecated since protocol version `2025-11-25`) as Deprecated" — consistent
  in substance, differing in which date is "deprecated".

9. **Elicitation sensitive information.** 2025-06-18: "Servers **MUST NOT** use elicitation to request sensitive

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep, section E): the ban binds the server that _originates_ an elicitation, and in this path that server is the upstream, not mcpx: mcpx relays questions and originates none, so there is no era-scoped sensitive-mode gate in the relay to find. What mcpx does control, it controls era-independently: mode gating is by declared capability (`Question.Sendable`/`Peer.CanElicit(mode)`, internal/mcpserver/conn.go; an undeclared mode is answered -32602 by the client, internal/mcpclient/modern.go), and credential-shaped form fields are routed to a human, never the agent, and masked in the answer review (`Route`/`IsSensitiveField`, internal/elicit/elicit.go) in every era.
  information." (all modes; https://modelcontextprotocol.io/specification/2025-06-18/client/elicitation#user-interaction-model).
  2025-11-25+: only form mode is forbidden, and URL mode is **required** for it.

10. **Client UI obligations promoted SHOULD → MUST** in 2025-11-25: which-server indication, review/modify (form),

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): which-server indication is done by the relay itself: `shapeQuestion` (internal/mcpserver/conn.go) prefixes the message with the originator ("&lt;server&gt; (via mcpx) asks: …") when the upstream is not already named, so the surface cannot present an anonymous question. Decline/cancel are distinct end-to-end: an unanswered-because-nobody-was-asked question returns `action: "cancel"`, never "decline" (internal/mcpclient/modern.go `answer`), and a person's decline travels as their own ElicitResult action. Review/modify is the broker surface's shape: schema defaults are pre-populated (`applyDefaults`) and the answerer sets or omits each field before the answer is validated (`checkElicitationAnswer`) and sent.
  decline/cancel options. 2025-06-18 "Applications **SHOULD**: ..." vs 2025-11-25 "MCP clients **MUST**: ..."
  (https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation#user-interaction-model).

11. **Elicitation request shape.** 2025-06-18 `params: {message, requestedSchema}` — no `mode`, no `default`, enum is

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): yes, in `shapeQuestion` (internal/mcpserver/conn.go). Before 2025-11-25: `mode` and `elicitationId` are deleted and the requested schema's enums are downgraded (`downgradeEnumSchemaForOldHost`); a url-mode question never reaches such a peer at all (`Question.Sendable` refuses it, so it stays with the broker). 2026-07-28: `elicitationId` is deleted. 2025-11-25 url mode: `elicitationId` is REQUIRED, and when the upstream omitted one mcpx mints it from the question's own id ("mcpx-&lt;id&gt;") rather than relay a request the client's schema rejects.
  `{enum, enumNames}`. 2025-11-25 adds `mode`, url mode, `elicitationId`, defaults, `oneOf`/array enums,
  `LegacyTitledEnumSchema`. 2026-07-28 removes `elicitationId`. Sending `mode`/`elicitationId` to a 2025-06-18 peer is
  sending fields its schema lacks; sending url mode to it is sending a request it cannot represent.

12. **`elicitationId`, `notifications/elicitation/complete`, `URLElicitationRequiredError` (-32042)** exist only in

- **Disposition:** Peer-settled — the trio exists in the 2025-11-25 era only, and 2026-07-28 forbids emitting `-32042`; mcpx's client handles and propagates `-32042` on that era's path (internal/mcpclient/client.go:1549-1586), while the server-side return gap is recorded at the spec-internal item 2 below.
  2025-11-25. 2026-07-28 changelog item 11 removes the first two; basic/index: "Implementations of this protocol version
  **MUST NOT** emit these codes: ... `-32042`" (https://modelcontextprotocol.io/specification/2026-07-28/basic/index#error-codes).

13. **Elicitation statefulness.** 2025-11-25: "Most practical uses of elicitation require that the server maintain state"

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): no session keying anywhere. The modern round-trip state is a self-contained signed token (`stateSigner`, internal/mcpserver/state.go): HMAC-signed, expiring, carrying the call id, the round count, and a binding that is a hash of the exact request (method + canonical params, `requestBinding`, internal/mcpserver/ask.go) — the server stores nothing for the retry to find, and an unbound token cannot be minted ("a requestState must be bound to something"). The pending call itself lives in the daemon's task store under its call id, which is call state, not elicitation state keyed by session. The 2025-11-25 URL flow rides the same machinery plus its era's `elicitationId` (item 11).
  - "State **MUST NOT** be associated with session IDs alone"
    (https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation#statefulness). 2026-07-28: "Elicitations
    do not require that the server maintain state ... However, if state is stored ..." and the session-ID rule is gone
    (sessions no longer exist) (https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#statefulness).

14. **Elicitation error handling.** 2025-11-25 prescribes `-32042` (server) and `-32602` for an undeclared mode (client).

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): era-split as the texts prescribe. 2025-11-25: -32602 for an undeclared mode (client `answer`, internal/mcpclient/modern.go) and for tool-shape violations; -32042 returned by the server for an undeliverable URL question and handled by the client (item 12; the server-side return gap for the broker-held case is the recorded gap at spec-internal item 2, unchanged). 2026-07-28: no codes exist to send — a decline or failure surfaces as the ElicitResult action (accept/decline/cancel) or as no retry at all (cross-revision item 6), which is the handling the 2026 text requires. (This item is the error surface only; headline 5's serve-seam isError question is separate and remains gated on #1481.)
  2026-07-28 replaces both with "Servers **SHOULD NOT** assume ... and **MUST** handle cases where the user declines or
  cancels ..." (https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#error-handling).

15. **Client rate limiting** for elicitation: SHOULD in 2025-06-18 and 2025-11-25, dropped in 2026-07-28 (sampling keeps it).

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): yes, and deliberately not era-scoped. internal/mcpclient/ratelimit.go enforces per-server and per-session per-minute limits on sampling and elicitation at the entry of `Client.answer` — the one function both eras converge on (wire request or MRTR input request) — so an over-limit question reaches no handler on either path; refusal is a -32603 naming the setting that set the limit, never a fabricated answer. 2026 dropping the SHOULD changes nothing: the limit is mcpx's own cost/attention control (#2192, design #2333), not an era behaviour.

16. **New 2026-only sampling MUSTs**: "Sampling messages **MUST** contain a `role` ... and a `content` field", "The client

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): yes. Presence: the relay validator (internal/elicit/sampling.go) decodes every message and fails a missing `content` ("content is missing") or an undecodable role/content shape as -32602 before the question reaches a handler, on MRTR-carried requests exactly as on wire ones (both converge on `Client.answer`). `maxTokens`: the local sampler treats the request's `maxTokens` as a bound, capped by the model budget (internal/daemon/sampling_local.go), and a relayed answer is the answering client's own result. Retention: mcpx keeps no sampling state between requests — each answer is produced per call and nothing is carried into the next request.
  **MUST** respect the `maxTokens` parameter", "SHOULD NOT be retained between separate requests"
  (https://modelcontextprotocol.io/specification/2026-07-28/client/sampling#messages,
  https://modelcontextprotocol.io/specification/2026-07-28/client/sampling#sampling-parameters).

17. **Task-augmented sampling/elicitation** (`params.task`, `tasks.requests.sampling.createMessage`,

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): a `task` param is never constructed toward a 2026-07-28 peer. The client builds a task-augmented `tools/call` only on the legacy task path (`callToolAsLegacyTask`, internal/mcpclient/tasks.go) for a legacy peer whose tool requires it; the modern path's task surface is the tasks extension (separate methods and the flat `resultType: "task"` answer), whose params have no `task` field. Server side, `withoutTask` (internal/mcpserver/server.go) strips any `task` param before a request runs in the background, so an augmentation cannot recurse or leak into a re-issued call.
  `tasks.requests.elicitation.create`) exist in 2025-11-25 core
  (https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks). The 2026-07-28 `CreateMessageRequestParams`
  and `ElicitRequest*Params` have no `task` field, and 2026 `ClientCapabilities` has no `tasks`.

#### Spec-internal contradictions

1. **`mode` "MUST include" yet optional** (2025-11-25, 2026-07-28): "All elicitation requests **MUST** include the following

- **Disposition:** Recorded reading — as the item states: only `message` is unconditionally required; `mode` defaults to `"form"` and may be omitted for form mode.
  parameters: ... `mode` ... Optional for form mode (defaults to `\"form\"` if omitted)." followed by "servers **MAY**
  omit the `mode` field" (https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#elicitation-requests).
  Resolution by reading: only `message` is unconditionally required.

2. **`-32042`: MAY vs MUST** (2025-11-25). "the server **MAY** return a `URLElicitationRequiredError`"

- **Disposition:** Recorded reading (reading chosen; implementation gap recorded) — mcpx's reading is the MUST: a request that cannot be processed until an elicitation completes should return `-32042`. The server does not yet do it: a URL question the legacy client cannot answer stays with the broker while the server waits (internal/mcpserver/ask.go:192-207), and the gap is recorded in the conformance registry (`elicitation-server-must-return-32042`, internal/conformance/coverage_clientfeatures.go, #214). The client side does handle receiving `-32042` (internal/mcpclient/client.go:1549-1586).
  (https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation#url-elicitation-required-error) vs
  "Servers **MUST** return standard JSON-RPC errors for common failure cases: - When a request cannot be processed until
  an elicitation is completed: `-32042`" (https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation#error-handling).
  Also the schema marks `URL_ELICITATION_REQUIRED` and `URLElicitationRequiredError` `@internal`, and the 2025-11-25
  changelog links `#url-elicitation-requests`, an anchor that does not exist (heading is "URL Mode Elicitation Requests").

3. **Roots: guidance vs access control** (2026-07-28). "They are informational guidance rather than an access-control

- **Disposition:** Recorded reading — the roots page's main text governs (informational guidance) over the security-considerations boilerplate; see the cross-revision item 4 above.
  mechanism" (https://modelcontextprotocol.io/specification/2026-07-28/client/roots) vs "Clients **MUST**: ... Implement
  proper access controls" and servers "**SHOULD** ... Validate all paths against provided roots"
  (https://modelcontextprotocol.io/specification/2026-07-28/client/roots#security-considerations).

4. **Roots: change monitoring without a change signal** (2026-07-28). "Clients **SHOULD**: ... Monitor for root changes"

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): there is no cache to invalidate. mcpx's client answers each `roots/list` — wire or MRTR input request — from its current root set at the moment of answering (`Client.answer` reads `c.roots` fresh, or relays the question to the client it serves, internal/mcpclient/modern.go), so a server that asks again after any change gets the new list; in 2026 that re-asking is the only mechanism the revision leaves, and it is the one that works here because nothing was cached.
  (https://modelcontextprotocol.io/specification/2026-07-28/client/roots#implementation-guidelines) survives, but there is
  no longer any way to tell the server; and "Cache root information appropriately" has no invalidation signal.

5. **Deprecated but MUST declare** (2026-07-28): roots and sampling pages say new implementations "**SHOULD NOT** adopt it"

- **Disposition:** Recorded reading — as the item states, the texts are consistent read as "if you implement it anyway": support entails the per-request declaration MUST; non-adoption is the SHOULD NOT's subject.
  while still "Clients that support roots **MUST** declare ... on each request" — consistent only if read as
  "if you implement it anyway".

6. **Tools-without-capability: client MUST error, but 2026 has no error channel.** Schema 2026: "The client MUST return an

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): client-side failure, by the same mechanism as cross-revision item 6. `samplingShape` (internal/mcpclient/modern.go) rejects a request carrying `tools`/`toolChoice` when `sampling.tools` was not declared, with -32602 and a message saying so. On the legacy wire that error is the answer; under MRTR it is raised inside `resolveInput`, so the retry is never sent and the call fails on the client — the MUST's "return an error" discharged in the only form MRTR carries.
  error if this field is provided but ClientCapabilities.sampling.tools is not declared."
  (https://modelcontextprotocol.io/specification/2026-07-28/schema#createmessagerequestparams). In 2026 the request
  arrives inside `InputRequiredResult.inputRequests`; `InputResponse` is `CreateMessageResult | ListRootsResult | ElicitResult`
  — no error member — and the sampling page says "the client does not need to replay the initial call with an error
  message". The only expressible "error" is not retrying, or a client-side failure.

7. **Elicitation "client fails to process" in 2026.** "**MUST** handle cases where ... the client fails to process the

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): it re-requests. The ask loop (internal/mcpserver/ask.go) matches a retry's upfront answers against the pending questions; what is still unanswered stays pending and is returned in a fresh `InputRequiredResult` with a newly minted state token (round count carried in the signed state, so the client cannot reset it), exactly the mrtr SHOULD. Only when the rounds bound (`Timing.AskRounds`) is exhausted does the server abandon the call and fail the original request (-32603, "still asking for input after N rounds").
  request" (https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#error-handling) — under MRTR the
  server cannot observe that; it sees only absence of a retry, or a retry missing that key (mrtr: "SHOULD respond with a
  new `InputRequiredResult` requesting the missing information again").

8. **Missing capability: error vs. omit** (2026-07-28). basic/index: "the server **MUST** return a

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): both, each where its text puts it. Where the capability is a hard requirement of the request itself, the answer is -32021 with `requiredCapabilities` data: task notifications requested on `subscriptions/listen` without the tasks extension declared (internal/mcpserver/listen.go), and the task paths' missing-capability result (internal/mcpserver/tasks.go). Elicitation is never a hard requirement in mcpx's server — a question is optional to the call — so an undeclared client is never sent one and never errored: `canAsk` (internal/mcpserver/ask.go) routes the call down the direct path and the broker's ordinary routing, which is the silent degrade. mcpx never sends an `inputRequests` entry the client has not declared support for (the mrtr MUST NOT). Applied to the matrix 2026-11-17 (#7845): the conformance row `mrtr-missing-capability-error-32021` is marked tested on this disposition — gateway behaviour for a call needing input from a client that declared no capability is: broker the question when an answerer exists, fail `-32021` when none can answer (the ask seam in internal/daemon/hooks.go) — with the daemon audience tests as the gateway-path oracle and pass-through relay unchanged. The #2438 phase-3 no-audience check is the boundary: an absent answerer is observed from answerer presence, while a present answerer keeps the brokered question open; a store error is not treated as absence.
  `MissingRequiredClientCapabilityError` (`-32021`)" (https://modelcontextprotocol.io/specification/2026-07-28/basic/index#meta)
  vs mrtr: "Servers **MUST NOT** send an `inputRequests` that the client has not declared support for" and elicitation:
  "Servers **SHOULD NOT** assume that elicitation requests will always succeed". Together they force: a server that
  _requires_ elicitation errors `-32021`; one that can degrade must degrade silently. Neither says which a server that
  _could_ use elicitation but has a fallback must pick.

9. **Elicitation page vs mrtr on where elicitation may occur.** "Servers **MAY** request information from a user during the

- **Disposition:** Peer-settled — verified 2026-11-11 (#1974 sweep, section E): the mrtr list. The ask path is entered only from the `tools/call`, `prompts/get` and `resources/read` handlers (the `canAsk` call sites in internal/mcpserver/server.go, and the task-augmented variants of the same three), and the `Asker` contract itself documents kind as exactly those three methods (internal/mcpserver/ask.go). No other client request can be answered with an `InputRequiredResult`.
  processing of a client request" (any request) vs mrtr "Servers **MUST NOT** send `InputRequiredResult` responses on any
  other client requests" than `prompts/get`, `resources/read`, `tools/call`
  (https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/mrtr#supported-requests).

10. **`_meta` preservation addressed to the wrong side.** Schema `ToolUseContent._meta` / `ToolResultContent._meta`:

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep, section E): preserved by non-interference. mcpx does not construct sampling content blocks; it relays the server's params, and its only edits are the era shapings recorded elsewhere in this section (undeclared-`tools` rejection, `includeContext` handling in `samplingShape`, internal/mcpclient/modern.go). The validator (internal/elicit/sampling.go) decodes only `type`/`id`/`toolUseId` and rewrites nothing, so a `_meta` a server put on a tool_use or tool_result block reaches the client byte-for-byte, and the client's blocks travel back the same way — the SHOULD's intent, met by a relay that does not strip what it does not own.
  "Clients SHOULD preserve this field when including tool uses in subsequent sampling requests"
  (https://modelcontextprotocol.io/specification/2026-07-28/schema#toolusecontent) — subsequent sampling requests are
  constructed by the _server_.

11. **`maxTokens`: MUST respect vs MAY sample fewer** (2026-07-28). Compatible (a ceiling), but "respect" is undefined

- **Disposition:** Recorded reading — as the item states, the texts are compatible: `maxTokens` is a ceiling; sampling fewer is respecting it.
  beyond not exceeding it (https://modelcontextprotocol.io/specification/2026-07-28/client/sampling#sampling-parameters vs
  schema `CreateMessageRequestParams.maxTokens`).

12. **2025-11-25 StringSchema example uses `pattern`** (`"pattern": "^[A-Za-z]+$"`,

- **Disposition:** Recorded reading — the type governs over the example: `pattern` is not a 2025-11-25 `StringSchema` keyword, whatever the example shows; the 2026 example's removal confirms the reading.
  https://modelcontextprotocol.io/specification/2025-11-25/client/elicitation#requested-schema), a keyword the 2025-11-25
  `StringSchema` type does not define. Removed from the 2026 example.

13. **Unconditional user binding** (2025-11-25, 2026-07-28): "Servers **MUST** bind elicitation requests to the

- **Disposition:** Recorded reading — verified 2026-11-11 (#1974 sweep, section E): where no user identity exists, mcpx binds to what does exist and says so in its identity model (internal/mcpserver/identity.go, docs/spec/identity.md): on stdio the process is the client (`IdentityProcess` — one process serves exactly one client); a client may name itself (`IdentityClient`); where the transport names nothing (`IdentityNone`) "the only honest scope is the request itself", which is what the state binding uses — the signed token binds the elicitation round to the call and to a hash of the exact request (`requestBinding`), and minting an unbound token is refused. The MUST's "when possible" is read as governing exactly this: bind to user identity where the transport carries one, and never pretend one exists where it does not.
  client and user identity" while there is no user identity on stdio / without authorization; "when possible" appears
  only in the Statefulness bullet (https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#security-considerations).

14. **Sampling "Result Fields" vs tool-result constraint** (2026-07-28): result `content` may be "multiple tool uses or

- **Disposition:** Recorded reading — as the item states: the user-message ONLY-tool-results rule is not applied to result content; a proxy must not apply it there.
  mixed content" (assistant side) — not a contradiction with "user message ... **MUST** contain ONLY tool results", but a
  proxy must not apply the user-message rule to results.

15. **URL-mode requestState and "stateless" claim** (2026-07-28): Statefulness says elicitation does not require server

- **Disposition:** Peer-settled — it does not: the `requestState` is a self-contained HMAC-signed token the client carries and returns (cross-revision item 13); verification needs only the signing key and the retried request itself, so no per-elicitation state is stored server-side. mcpx holds no OAuth tokens in this flow (no OAuth flow is implemented — section B items C13–C15), so the statefulness the OAuth text describes does not arise here either.
  state, while the OAuth section still requires "The MCP server is responsible for tokens ... (in other words, the MCP
  server must be stateful)" (https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation#understanding-the-distinction).
