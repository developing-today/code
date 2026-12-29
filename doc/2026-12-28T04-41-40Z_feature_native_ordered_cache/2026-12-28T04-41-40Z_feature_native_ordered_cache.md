# Persistent native graph reads

[#32436](https://github.com/developing-today/code/issues/32436) requires the native host to reopen verified graph objects offline and to respect explicit retention under pressure. The shared [reader](../../pkgs/id-explorer/graph/ordered-reads.md) owns authorization, ordered upstreams and evidence. Keep it as the decision point. Use the existing `id-store` redb backend for the native host's public scalar cache. A bounded standard-input adapter lets the trusted host retain the same rows without a listening port or a new guest capability.

The host chooses a private directory and a logical byte quota, and opens the cache for one session. Membership in the cache grants no authority. Each lookup goes back through the existing reader. Only immutable object keys can be kept. Retain a named selection by its exact descriptor and content keys together. A transaction that cannot fit while protecting kept rows must leave every row unchanged. Provide explicit removal. This cache is for public data. Keep private payloads in the existing account-owned store.

## Verified when

Run the same cold, offline, repair and retraction fixtures as Chromium and workerd, ending the native process and reopening the same database before each phase. Compare all answers and requests. Exercise eviction and quota refusal, close then reopen, and show that an explicit keep survives pressure until removal. Run Rust tests and the real host adapter in Fleet. A successful local run establishes no deployed service or device coverage.
