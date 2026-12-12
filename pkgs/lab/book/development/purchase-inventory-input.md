# Purchase inventory staging input

This is an offline staging contract for the inventory work tracked by
[#13910](https://github.com/developing-today/code/issues/13910). It is **not**
an AliExpress export format: no raw account export has been supplied or
validated, and no login or account access is performed by this tool. A future
adapter for a real export must be based on a user-provided file and preserve
its source references.

## `lab-purchase-v1` JSONL

Each non-empty UTF-8 line is one normalized order line, represented by a JSON
object with exactly these fields (only `variant` is optional):

| Field        | Type                                                                    | Meaning                                                         |
| ------------ | ----------------------------------------------------------------------- | --------------------------------------------------------------- |
| `order_id`   | non-empty string                                                        | Source order reference, as normalized by the operator           |
| `line_id`    | non-empty string                                                        | Stable line identity within that order                          |
| `order_date` | `YYYY-MM-DD` string                                                     | Order date                                                      |
| `item`       | non-empty string                                                        | Product title/name from the source                              |
| `variant`    | string, optional                                                        | Listed option/specification; defaults to empty                  |
| `quantity`   | positive integer                                                        | Number ordered on this line                                     |
| `unit_price` | non-negative decimal string                                             | Unit price, kept as text to avoid float rounding                |
| `currency`   | three uppercase letters                                                 | Currency code                                                   |
| `lab_use`    | one of `cluster`, `microcontrollers`, `networking`, `spares`, `unknown` | Explicit best-effort classification; use `unknown` when unclear |

The normalized input is intentionally a human-reviewed interchange shape. It
does not claim that a price is an amount paid after discounts, shipping, tax,
or refund unless the source and normalization process establish that meaning.
No private or real account data belongs in repository fixtures.

## Canonicalize a supplied file

```sh
python3 -I scripts/aliexpress-inventory.py \
  --input /path/to/reviewed-normalized.jsonl \
  --output /path/to/canonical-inventory.jsonl
```

Use `--output -` to write canonical JSONL to stdout. Invalid JSON, unknown or
missing fields, invalid values, and repeated `(order_id, line_id)` identities
are rejected before output is written. Rows sort by date, order id, then line
id; records retain all normalized fields. The output is a stable staging
snapshot, not a reconciliation with physical hardware and not a claim that
any particular product is present in the lab.

The automated contract test uses only synthetic records:

```sh
python3 -I scripts/tests/test_aliexpress_inventory.py
```

## Not yet covered

This staging tool does not parse a raw AliExpress download, fetch account data,
map purchased items to physical devices, calculate order totals, or diff prior
snapshots. Those require a supplied and verified source export and a separate
reconciliation step. #13910 remains open until its full-history acceptance
criteria are evidenced.
