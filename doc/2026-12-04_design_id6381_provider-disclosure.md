# Design: provider and disclosure contract for ID tag suggestions (#19585)

- **Date:** 2026-12-05
- **Status:** Design decision only. No model call, file read, provider process, or production code change was made for this record.
- **Parent:** [#6381](https://github.com/developing-today/code/issues/6381)
- **Predecessor:** [#14478](https://github.com/developing-today/code/issues/14478), landed as [PR #14614](https://github.com/developing-today/code/pull/14614)
- **Scope:** This note settles the provider and per-use disclosure contract for one-file tag suggestions. Natural-language search, metadata extraction, a provider/plugin framework, and production behavior changes remain out of scope.

## Decision

**Decision: GO: future inference uses the ID-managed, local-only Ollama route. NO-GO for remote model providers in this contract.** The request path is an ID-managed Ollama server process with cloud features disabled, bound to loopback, using a model already installed on the user's device. ID must not call `https://ollama.com`, another provider, or a remote server for this feature. This decision does not enable inference in the currently shipped v1; inference remains absent until the separate implementation slice lands and is reviewed.

The concrete API is `POST http://127.0.0.1:<ID-owned-port>/api/chat` with `stream: false` and a bounded JSON Schema `format`. The ID process starts Ollama with `OLLAMA_NO_CLOUD=1` and `OLLAMA_HOST=127.0.0.1:<port>`, then calls only that loopback address. The user chooses a model already installed locally; ID never downloads model weights. If ID cannot start the cloud-disabled local process, enumerate a locally installed model, and keep the endpoint on loopback, it refuses the request. No remote fallback exists.

The local Ollama API fits because it accepts chat messages at `/api/chat`, accepts a JSON schema as the output format, and can run from a local server at `localhost:11434` without an API key. Ollama documents the cloud API separately and provides `OLLAMA_NO_CLOUD=1` to disable cloud features. The implementation will own the local process configuration rather than trust an arbitrary configured endpoint. [Ollama API introduction](https://docs.ollama.com/api/introduction), [chat API](https://docs.ollama.com/api/chat), [local FAQ](https://docs.ollama.com/faq)

The alternative remote OpenAI Responses API is not selected. It can constrain output with JSON Schema, but OpenAI documents up to 30 days of default abuse-monitoring retention for API prompts and responses; Zero Data Retention requires prior approval. Its API-key guidance also says to keep keys out of client applications. Those terms and credential requirements do not fit this feature's local-only data boundary. [OpenAI data controls](https://developers.openai.com/api/docs/guides/your-data), [OpenAI API keys](https://developers.openai.com/api/docs/guides/api-keys), [OpenAI structured outputs](https://developers.openai.com/api/docs/guides/structured-outputs)

## Current ID boundary

The existing `world_caps` provider registry is a static catalogue of world capabilities; it is not an inference API or model catalog ([`world_caps.rs`](../pkgs/id/crates/id-caps/src/world_caps.rs#L395-L420)). The current native-shell `client.file.read` provider is read-only and capped at 32 KiB, but its returned bytes enter the world program and durable journal. Its existing disclosure acknowledgement does not authorize model processing ([`providers.rs`](../pkgs/id/crates/id-native-shell/src/providers.rs#L87-L123), [`providers.rs`](../pkgs/id/crates/id-native-shell/src/providers.rs#L338-L362), [`providers.rs`](../pkgs/id/crates/id-native-shell/src/providers.rs#L569-L576), [safe-v1 design](2026-11-24_design_id14478_ai-tag-suggestions-v1.md)).

Therefore, tag suggestions must use a separate, internal FileOps path. They must not send content through `client.file.read`, the world capability registry, or the world journal. No new general provider registry is introduced. The current v1 remains inference-free.

## Request boundary and consent

- One explicitly selected file per request. No directory scan, crawl, batch request, background task, or automatic retry on a different provider.
- Accept UTF-8 text only, up to 32 KiB. Refuse larger files whole; do not silently truncate. The cap follows the existing native-shell file-read budget but does not reuse its journaled response path.
- Send only the selected file's display name, current tags, and bounded text to the loopback Ollama process. Do not send an absolute path, blob hash, peer identity, neighboring files, or unrelated metadata.
- Before reading or sending, present the model name, display name, byte count, and the fact that a local Ollama process on this device receives the selected content. Require a fresh per-use confirmation for this file and this request. A previous provider or file-read grant does not count as consent.
- The app sends directly to `127.0.0.1`; it ignores HTTP proxy environment variables for this loopback request. Cloud features are disabled in the ID-owned Ollama process. Model installation and updates are user-controlled and are never performed by the suggestion feature.
- Local processing is not a promise that the operating system or Ollama keeps no local traces. ID itself must not log the file name/path, text, prompt, or response. Any audit record contains only request time, local model identifier, byte count, and success/refusal category.

## Output, review, and failure behavior

Ask Ollama for a strict JSON Schema response with at most 12 `{key, value}` suggestions and no explanation or copied excerpts. Validate the whole response locally: key and value must be valid UTF-8, non-empty, within 64 and 128 bytes respectively, free of control characters, and unique within the response. Reject the response if any field or item is invalid.

Suggestions stay ephemeral until the user reviews and accepts each item. Acceptance uses the existing [`TagStore::set_if_absent`](../pkgs/id/crates/id-store/src/tags.rs#L1002-L1017) operation; existing tags are never overwritten. There is no autonomous mutation of tags, file names, paths, blob contents, or other files.

If Ollama is absent, cloud-disabled mode cannot be enforced, no local model is installed, the endpoint is not loopback, the user declines, the file is too large or not UTF-8, the request times out, the model refuses, or output validation fails, ID shows no suggestions and performs no TagStore write. There is no remote fallback. A later GO can be reversed by removing the opt-in command; the default remains no inference.

## Risks and follow-up

- **Model quality:** local models can return irrelevant or unsafe tags. The user approves every tag, and local validation rejects malformed output.
- **Local process trust:** the user-selected Ollama installation can read the prompt. The app discloses the exact local recipient and refuses cloud or non-loopback routes.
- **Model availability and resource use:** the user must install a suitable model and have enough local compute. The feature does not download models or silently use a remote service.
- **Scope drift:** this decision is only for suggestions on one selected file. It does not settle natural-language search, automatic metadata extraction, or provider frameworks.

**Implementation follow-up:** [issue #20152](https://github.com/developing-today/code/issues/20152) is filed and enqueued in the same pass, with a native dependency on this design issue. It covers the ID-owned, cloud-disabled loopback adapter, one-file consent flow, strict response validation, fake-local-server tests, and disabled-by-default integration. It does not authorize production model calls in this design PR.

## Change log

- 2026-12-05: chose the local-only Ollama route, rejected remote model calls for this contract, and defined per-use content and mutation boundaries.
