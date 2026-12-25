# Research Supplement: Cargo `cargo search` -- Registry Query Limits & Multi-Registry Targeting

- **Batch**: `21513-b182` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I238`-`I240`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo search`](https://doc.rust-lang.org/cargo/commands/cargo-search.html) and [The Cargo Book (Beta): `cargo search`](https://dev-doc.rust-lang.org/beta/cargo/commands/cargo-search.html), covering CLI search options, result-count caps, and private registry targeting.

## 2. Result Limits & Query Options (`I238`)

- **Bounded result pages (`--limit`)**: `cargo search [options] [query...]` queries the configured crate registry and caps output via `--limit <limit>`, which defaults to **`10`** results and enforces a hard upper bound of **`100`** results per invocation.
- **Human-oriented CLI output**: Output prints matching crate names, latest versions, and truncated descriptions formatted for terminal inspection rather than structured JSON pagination.

## 3. Alternative & Private Registry Targeting (`I239`)

- **`--registry <name>`**: Selects a named registry configured in `.cargo/config.toml` (overriding `registry.default`, which defaults to `crates-io`).
- **`--index <url>`**: Targets a registry index URL directly without requiring a pre-configured registry alias in Cargo config files.

## 4. Automation Boundaries (`I240`)

- **Do not parse `cargo search` stdout in CI/CD**: Because `cargo search` is capped at 100 results and emits human-readable text rather than a stable JSON schema, automated tooling that needs exact version resolution or full dependency metadata should query the registry's sparse index or use `cargo metadata` / `cargo info` rather than scraping `cargo search`.

## 5. Actionable Engineering Takeaways

1. **Pass `--limit` up to `100` for broader interactive discovery**: Avoids missing relevant crates hidden past the default 10-result cutoff.
2. **Pass `--registry <name>` explicitly when searching corporate registries**: Prevents leaking internal crate search terms to public crates.io.
3. **Avoid scraping `cargo search` output in scripts**: Use registry APIs or `cargo metadata` for deterministic, machine-readable automation.

## 6. References

- [The Cargo Book: `cargo search`](https://doc.rust-lang.org/cargo/commands/cargo-search.html)
- [The Cargo Book (Beta): `cargo search`](https://dev-doc.rust-lang.org/beta/cargo/commands/cargo-search.html)
