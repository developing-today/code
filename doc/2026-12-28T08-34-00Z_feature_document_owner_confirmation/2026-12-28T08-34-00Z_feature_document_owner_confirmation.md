# Private graph document owner confirmation

#32464 and #32509 require an explicit bridge from the signed Explorer
resolution to the two signed native heads. A preview alone leaves the
private document divergent. Signing from the UI would hand it the note
owner's authority. Keep the private catalog decision as input data and
confirm the exact editor result on the existing owner device.

The host supplies an approved local editor, actor and catalog pins. The
document supplies its namespace. Bind the preview to both parents, the
changelog position and proof. Repeat the editor replay under the writer
and atomically append the signed merge and history entry. Preserve the
record for later verification without the signing key.

**Verified when** the Fleet `native_document_owner_confirmation` test
uses real SQLite and Chromium to resolve a signed two-device fork, proves
wrong grants, changed reviews and incorrect keys fail, then reads both
old pins and replays the saved merge after reopening the log without a
key. The maintained invocation lives in
[the graph CLI reference](../../pkgs/id/book/reference/cli-graph.md).
