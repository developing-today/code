# Atlas embedding bake-off round 2 — historical results and corpus gate

Date: 2026-12-02. Issue: [#18141](https://github.com/developing-today/code/issues/18141).

This record captures the Qwen3 and Arctic results already present in the
October local bake-off artifacts, and checks whether the current local
corpus can support the round-2 run. It records a partial historical result;
it does not claim that the round-2 acceptance criteria are met.

## Historical arms found

Both saved evaluator logs report the frozen golden-v3 fingerprint
`07b3e17b88c07e8b46e466feb58f0da64c9e1f4213b0292eb253ff6f8c214075` and
101,471 corpus chunks at their run times. The golden query file used was
`~/atlas/v3/golden-queries-v3.json`, SHA-256
`b64bc1905384405c9127c744d3874ffd149a9429b6710b0664c2198505bf291c`.
Its 311 parsed query records match the checked-in
`pkgs/atlas-search/eval/fixtures/golden-311.json` field-for-field; the byte
hashes differ due to serialization.

| Arm                                   | Dimension | Recall@10 |    MRR | Evaluator seconds | Embedding/index evidence                                                                                        |
| ------------------------------------- | --------: | --------: | -----: | ----------------: | --------------------------------------------------------------------------------------------------------------- |
| Qwen3-Embedding-0.6B, full            |     1,024 |   156/311 | 0.2833 |              78.1 | Historical vector DB is no longer present; build duration, size and model revision were not retained.           |
| Qwen3-Embedding-0.6B, MRL             |       384 |   139/311 | 0.2597 |               5.8 | Same historical run and vector table.                                                                           |
| Qwen3-Embedding-0.6B, MRL             |       256 |   117/311 | 0.2267 |               4.2 | Same historical run and vector table.                                                                           |
| Snowflake Arctic Embed m-v2.0 control |       768 |   176/311 | 0.3618 |             164.9 | `vec-snowflake.db` is 416,645,120 bytes; historical embed log reports 36,010.8 seconds to embed 101,471 chunks. |

The historical raw summaries and provenance hashes are in
[`supplements/historical-results.json`](supplements/historical-results.json).
The Qwen log ends at 2026-10-31T15:33:27-05 and shows a scored matrix of
shape `(101471, 1024)`; the Arctic full-dimension score was saved at
2026-10-31T10:53:20-05 and its sweep ended at 10:54:35-05. These runs were
hours apart, not a same-pass control. Neither artifact records the model
commit used, so their metrics are useful context only. The current
Qwen model card lists Apache-2.0 and a 0.6B model with up to 1,024 dimensions;
the historical model revision is not recorded in the local results.
[Qwen3-Embedding-0.6B model card](https://huggingface.co/Qwen/Qwen3-Embedding-0.6B),
[Snowflake Arctic Embed m-v2.0 model card](https://huggingface.co/Snowflake/snowflake-arctic-embed-m-v2.0).

This corrects the issue's statement that Qwen embeddings had never been run:
one historical Qwen3-Embedding-0.6B evaluation exists. It does not satisfy the
round-2 acceptance by itself because its vector DB and model revision are
missing and it lacks an Arctic control from the same pass.

## Frozen-corpus gate

The current evaluator (`pkgs/atlas-search/eval/eval3.py`) refuses to score
unless the corpus has exactly 101,471 rows and the frozen fingerprint above.
The available `/home/user/atlas/v3/corpus.db` has 101,276 `chunks` rows. Its
sampled fingerprint happens to match, but two golden qrel chunk IDs are absent;
the saved Snowflake vector table has 101,471 rows, 195 of whose IDs are absent
from the current corpus. The Modal volume
`atlas-bakeoff-18141-20261202/corpus.db` contains the same 101,276-row copy.
Other local snapshot candidates checked did not satisfy the count and
fingerprint together.

Decision: keep the frozen corpus gate intact and do not score round-2 arms on
the changed corpus. The smallest next slice is to restore an exact
101,471-row corpus snapshot, verify the evaluator guard, then score one model
arm with the Arctic control in the same Modal run. The remaining arms and the
recommendation still need their own measured rows.

## Acceptance status

- All new arms plus same-pass Arctic control: not met; historical Qwen/Arctic
  results are not a round-2 run.
- Dated results table: partially documented here; new arm rows remain.
- Recommendation: not made; no new same-pass data supports a decision.
