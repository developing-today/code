# Research Supplement: RFC 8620 JMAP Core Protocol (C499-C501)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b376` / `C499-C501` (Track C)
- **Primary Sources**:
  - IETF RFC 8620, _The JSON Meta Application Protocol (JMAP)_ (July 2019): https://www.rfc-editor.org/info/rfc8620/
  - IETF Datatracker History for RFC 8620: https://datatracker.ietf.org/doc/rfc8620/history/

## 1. Data Model, I-JSON Foundation, and Session Discovery

JMAP (RFC 8620) is a generic, stateless HTTP/JSON protocol for synchronizing structured data (such as mail, calendars, or contacts) between clients and servers:

- **I-JSON Encoding**: All non-binary client/server payloads MUST be valid I-JSON encoded in UTF-8 (`RFC 3629`) and are strictly case-sensitive.
- **Data Types and Records**: Each data type defines typed properties marked with constraints such as `server-set` (client MUST NOT send on creation), `immutable` (MUST NOT change after creation), or `default`. Each record has a server-assigned immutable `id` unique across all records of the same type within the same account (IDs may collide across different accounts or different types).
- **Session Object**: Advertises server `capabilities` keyed by capability URI (clients MUST ignore unknown properties), binary upload/download URL templates, event-source URL templates (requiring `types`, `closeafter`, and `ping` URI template variables), and a short `state` string that changes whenever any Session property changes.

## 2. Batched Method Calls and `ResultReference` Chaining

A JMAP API request carries an ordered list of method invocations, each represented as a 3-element JSON tuple `[name, arguments, callId]`. The server processes calls in order and returns an ordered `methodResponses` array of `[responseName, responseArgs, callId]` tuples.

- **Back-References (`#` prefix)**: Any argument name prefixed with `#` carries a `ResultReference` (`resultOf`, `name`, `path`) that extracts values from a previously executed method response in the same HTTP request using JSON Pointer (`RFC 6901`) with wildcard extensions. This allows multi-step workflows (such as `Foo/changes` followed by `Foo/get` for created/updated IDs) to complete in a single round trip.
- **Standard Method Suite**: Every JMAP data type `Foo` exposes uniform synchronization verbs: `Foo/get`, `Foo/changes` (delta sync via `sinceState`), `Foo/set` (batched `create`/`update`/`destroy`), `Foo/query`, and `Foo/queryChanges`.

## 3. Error Handling and Synchronization Guarantees

- Method-level failures return an `error` response tuple with structured error types such as `unknownMethod` or `invalidArguments`, while allowing independent sibling calls in the same batch to be reasoned about deterministically.
- Clients track per-type `state` strings and resynchronize impacted data whenever a server signals state drift or cannot calculate incremental deltas.

## 4. Architecture and Verification Notes

- Enforce `server-set` and `immutable` property validation on `Foo/set` handlers and reject unknown capability URIs declared in `using`.
- Always resolve `#` `ResultReference` pointers strictly against earlier responses in the same request to prevent circular or forward-reference ambiguity.
  - IETF RFC 8620, *The JSON Meta Application Protocol (JMAP)* (July 2019): https://www.rfc-editor.org/info/rfc8620/
