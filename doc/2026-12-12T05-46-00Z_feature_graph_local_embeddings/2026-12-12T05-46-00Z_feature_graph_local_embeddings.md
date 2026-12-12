# Local semantic search for ID collections

Generate embeddings on demand with Atlas's existing local model. Supply explicitly
selected executable, model directory and ONNX runtime library. The helper accepts
one bounded JSON request on stdin, applies Atlas's own query and document encoders
and returns vectors keyed by exact UTF-8 text. Keep vectors private to the current
collection and model. Reuse unchanged documents across queries, never store query
history or include cached vectors in exports. Fail explicitly if the selected
provider cannot complete the request. Existing lexical and file-based modes remain.

Verified when ranking finds a semantically related result without token overlap,
a second query skips cached documents, malformed provider replies never populate
the cache, and tests verify prompt roles and exact text identity through Atlas.
