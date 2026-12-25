# Local-only tag suggestions through Ollama

## Request and intent

Issue [#20152](https://github.com/developing-today/code/issues/20152) implements the GO decision in [#19585](https://github.com/developing-today/code/issues/19585): an explicit, disabled-by-default path may ask an already installed local Ollama model to suggest tags for one selected file. Processing stays on the device, and no tag changes without the user accepting each suggestion.

## Initial approach

Keep the inference adapter internal to `id-native-shell`; do not route file bytes through `client.file.read`, the world capability catalogue, or the world journal. On explicit invocation, start an ID-owned Ollama process with cloud disabled and a loopback-only listener, require a per-use disclosure and consent before reading one UTF-8 file (maximum 32 KiB), request bounded JSON Schema output, and validate all suggestions locally. Keep results ephemeral; only an individually accepted suggestion may reach `TagStore::set_if_absent`.

The adapter must fail closed for process, model, endpoint, file, consent, transport, timeout, refusal, or response-validation failures. It never downloads models, logs file content or prompts, or falls back to a remote provider. No startup behavior changes: inference stays disabled unless the user invokes the flow.

## Verified when

A fake local Ollama server observes only the selected file's display name, current tags, and text; request setup proves cloud-off and loopback-only configuration; refusal and every failure path return no suggestions and produce no tag writes; accepting one suggestion writes with `set_if_absent` and leaves existing tags and file bytes unchanged. Focused `id-native-shell` tests run through Fleet.

## Change log

- 2026-12-05: recorded the implementation boundary before code changes, following the accepted contract in `doc/2026-12-04_design_id6381_provider-disclosure.md`.
