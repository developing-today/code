# MCP event storage — detail, tiering, cost model (#37134)

Drew, 2027-01-02: recent MCP events clickable with all parameters,
all stored, most efficient at scaled writes. Turso is Atlas's; not used.

## Rates (named sources, checked 2027-01-02)

- D1 (developers.cloudflare.com/d1/platform/pricing): Workers Paid
  includes 50M rows written/mo and 25B rows read/mo; then $1.00/M
  written, $0.001/M read, storage $0.75/GB-mo past 5 GB.
- R2 (developers.cloudflare.com/r2/pricing): Standard storage
  $0.0185/GB-mo (from 2027-01-01 new / 2027-03-15 existing subs),
  Class A (PUT/LIST) $4.50/M, Class B (GET) $0.36/M; free tier
  10 GB-mo, 1M Class A, 10M Class B monthly.
- Workers requests are already the dominant fleet cost (~23M/mo);
  recording rides the existing request + service binding, adding no
  new Worker request per event. No per-event KV, no D1 scans.

## Cost per 1M events (marginal, past included allowances)

Assumptions: metadata row ~200 B; params avg 500 B capped 8 KB;
one index (index maintenance counts as written rows in D1).

| Design                                              | Writes                       | Storage/mo retained   | Marginal $/1M events                    |
| --------------------------------------------------- | ---------------------------- | --------------------- | --------------------------------------- |
| D1 row incl. params (now)                           | ~2M rows written (row+index) | ~0.7 GB               | ~$2.00 + $0.53                          |
| D1 metadata + R2 one object/event                   | 2M D1 + 1M Class A           | 0.2 GB D1 + 0.5 GB R2 | ~$2.00 + $4.50 + $0.16 — worst          |
| D1 metadata + R2 batched JSONL.gz (1 obj/1k events) | 2M D1 + 1k Class A           | same                  | ~$2.00 + $0.005 + $0.16                 |
| R2 batched only, no D1 row                          | 1k Class A                   | 0.7 GB R2             | ~$0.02 — but no live query/detail index |

Reads: Live list is an indexed newest-first read (~100 rows read per
poll, $0.001/M — negligible); detail is a point read by seq. The
fleet's D1 read pressure (~80% quota) is scan-shaped elsewhere;
this table must never be scanned.

## Tiering

1. Hot (now, landed): D1 `pm_mcp_command_log`, metadata + redacted
   capped params in-row, 7-day prune on write, cap 20/request.
   At current volume (thousands/day) this is inside included
   allowances; params_bytes is recorded per row to size tier 2.
2. Warm (when params_bytes/day or rows/day makes D1 writes material,
   roughly >1M events/mo sustained): params move to R2 batched
   JSONL.gz (flush per minute or 1,000 events, whichever first;
   ~43k Class A/mo worst case ≈ $0.19), D1 keeps metadata +
   object key + offset. Detail read = point D1 read + one Class B GET.
3. Cold: R2 lifecycle expires payloads at 30–90 days; D1 aggregates
   (per tool/day: count, outcomes, latency histogram) kept long-term
   — one row per tool-day, not per event.
4. Sampling: none for metadata. If a single method (ping, tools/list)
   dominates volume, aggregate it at the door (count per minute)
   rather than sampling tool calls, whose params are the point.

## Guardrails

- Redaction at the door and again at storage (secret-named keys,
  any depth); results never recorded; params capped 8 KB.
- Exactly one index; prune is a range delete on that index.
- Never one R2 object per event; never KV per event; never scan.
