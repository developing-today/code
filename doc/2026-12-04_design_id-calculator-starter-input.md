# ID starter calculator: shared input and conformance contract

Status: design for [#19609](https://github.com/developing-today/code/issues/19609), IDEA-0474. The [starter catalogue](../pkgs/id/book/research/starter-catalogue.md) remains unchanged: this does not ship an app.

## Scope and decision

Use the merged [arithmetic package](../pkgs/id/packages/id-calculator/package.roc) (#19600), rather than implementing arithmetic inside renderers. The first app accepts two explicitly submitted integer operands and one named operation. It is a level-0 computation witness, not a keystroke-driven expression language, unit converter, or programmable calculator. A single submission always starts from its supplied values; there is no hidden accumulator, clock, random input, lookup, or requirement for a host grant.

For a future implementation, one pure parser translates submitted strings into the existing typed Roc operation and I64 operands. It then calls `Arithmetic.eval` and maps its error to the surface-neutral result. Web form and semantic-text adapters render the same result; they do not reparse, recalculate, or narrow values independently. A shell can hold text before submission as transient presentation state, but the canonical result depends only on the submitted triple.

## Contract

- Submission fields: `operation`, `left`, `right`. Operation tokens are exactly `add`, `subtract`, `multiply`, `divide`. Human-facing labels or symbols are presentation only. Only three strings enter the core: adapters reject missing, duplicate, or non-string transport fields before invoking it.
- Operand parser: trim only ASCII space, tab, line feed, and carriage return (`0x20`, `0x09`, `0x0a`, `0x0d`) at each end. Accept ASCII decimal digits with one optional leading minus and at least one digit. Reject internal whitespace, plus signs, decimals, exponent notation, Unicode digits, and expressions. Allow leading zeroes, normalizing `-0` to `0`. Cap each raw operand at 32 UTF-8 bytes before scanning. Accumulate against the numeric bound rather than parsing oversized integers into I64 and checking afterward. If the magnitude exceeds the bound, stop accumulating but continue scanning for malformed syntax.
- Evaluation: inputs and outputs are in `[-1000000000, 1000000000]`. Four operations and truncation toward zero are exactly the arithmetic package behavior. Never approximate using JavaScript numbers parsed from expressions or add fractional formatting on one surface.
- Result: either `ok(value)` where value is a canonical ASCII signed decimal string, or `error(code, field?)`. Use `invalid_operation`, `invalid_operand`, `operand_too_long`, `operand_out_of_range`, `division_by_zero`, or `result_out_of_range`. Include `left` or `right` only for operand errors. Report one error in order: operation, left, right, arithmetic. For each operand, check length then syntax then magnitude; syntax wins over magnitude for a short malformed operand. Surfaces may translate messages but must not omit or change the error code.
- Cache is out of scope. A future pure memoization experiment may key the normalized triple by this contract version, not by renderer, time, user, or session. A cache miss must produce exactly the same result as a hit. No cache lookup or shared storage is needed to pass this witness.

## Golden submissions

Numbers in the operand and result columns are input/output strings. A harness should also verify exactly one result for every submission.

| Operation | Left            | Right | Canonical outcome                   |
| --------- | --------------- | ----- | ----------------------------------- |
| add       | `0002`          | `-0`  | `ok("2")`                           |
| subtract  | `3`             | `5`   | `ok("-2")`                          |
| multiply  | `-8`            | `7`   | `ok("-56")`                         |
| divide    | `-7`            | `3`   | `ok("-2")`                          |
| divide    | `7`             | `-3`  | `ok("-2")`                          |
| divide    | `0`             | `0`   | `error(division_by_zero)`           |
| add       | `999999999`     | `1`   | `ok("1000000000")`                  |
| add       | `1000000000`    | `1`   | `error(result_out_of_range)`        |
| add       | `-1000000001`   | `1`   | `error(operand_out_of_range, left)` |
| add       | `1`             | `1e2` | `error(invalid_operand, right)`     |
| add       | 32 ASCII zeroes | `1`   | `ok("1")`                           |
| add       | 33 ASCII zeroes | `1`   | `error(operand_too_long, left)`     |
| add       | `1000000001x`   | `1`   | `error(invalid_operand, left)`      |
| add       | `1000000001`    | `1e2` | `error(operand_out_of_range, left)` |
| power     | `1e2`           | `x`   | `error(invalid_operation)`          |

## Build and verification sequence

1. Implement and test the parser and result mapping as pure Roc code. Lock the table above as data or exact assertions; do not change the shipped arithmetic core to implement input syntax.
2. Add the smallest existing world text and form adapters, one program path and one app manifest. Declare only surfaces that actually run the same program. In particular do not promise filesystem, live network, or memo-cache use, and do not add platform permissions for the computation.
3. Route the golden submissions through the text and form surfaces chosen for the first release, including two successive submissions with unrelated inputs. Compare canonical result payloads, not pixels; also verify each visible label and status corresponds to the canonical result. Check a fresh start produces the same response and one surface cannot inject an authority requirement.
4. Flip the catalogue row only in the PR that lands the runnable app, its supported-surface proof, and remote exact-head results. A package, parser, design, or screen alone does not earn the flip.
