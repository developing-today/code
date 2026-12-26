# Research Supplement: YAML 1.2.2 -- Core Schema, JSON Tag Resolution & Parser Interoperability

- **Batch**: `21513-b131` (`code-producer-seat`)
- **Track / Cells**: Track C (`C172`-`C174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the YAML 1.2.2 Core Schema, JSON Schema tag alignment, and non-specific tag resolution rules from the official [YAML Ain't Markup Language (YAML) Revision 1.2.2 Specification](https://yaml.org/spec/1.2.2/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Core Schema & JSON Schema Alignment

- **Shared Tag Set**: Published in October 2021, YAML 1.2.2 defines the **Core Schema** (Section 10.3) as the recommended default schema for YAML 1.2 processors. Its tag set matches the **JSON Schema** (`tag:yaml.org,2002:null`, `bool`, `int`, `float`, `str`, `seq`, `map`), making valid JSON documents parseable as YAML 1.2 with consistent types.
- **Core Schema Tag Resolution (Section 10.3.2)**: Core Schema tag resolution extends JSON Schema resolution to support idiomatic unquoted YAML scalars (such as `true`/`True`/`TRUE`, `null`/`Null`/`NULL`/`~`, and `0o`/`0x` integer prefixes) while rejecting legacy YAML 1.1 implicit coercions that caused notorious configuration bugs (for example, `NO`, `yes`, `on`, `off`, or sexagesimal `1:20` values silently turning into booleans or integers).

### 2.2 Non-Specific `!` Tag & Scalar Quoting

- **Standard Convention for `!`**: Under Section 10.3.2, all nodes carrying the non-specific `!` tag resolve strictly to `tag:yaml.org,2002:seq` (for sequences), `tag:yaml.org,2002:map` (for mappings), or `tag:yaml.org,2002:str` (for scalars) -- preventing implicit type coercion on quoted strings or explicitly tagged values.
- **Cross-Library Version Drift**: Because many older parsers still default to YAML 1.1 rules while modern parsers implement YAML 1.2.2 Core Schema, relying on unquoted ambiguous scalars (`yes`, `no`, `off`, `0123`, `1.0`) creates silent schema divergence across toolchains.

## 3. Architecture & Operational Guardrails

| Hazard                                                              | Root Cause                                                                           | Guardrail                                                                                                              |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------- |
| Silent string-to-boolean coercion (`NO` -> `false`, `on` -> `true`) | Mixing YAML 1.1 parsers with YAML 1.2.2 Core Schema expectations on unquoted scalars | Quote string identifiers explicitly (e.g., `"NO"`, `"on"`, `"1.0"`) and standardize on YAML 1.2 Core Schema parsers    |
| Unexpected octal/sexagesimal parsing across languages               | Legacy YAML 1.1 leading-zero octals (`0123`) vs YAML 1.2 `0o123`                     | Quote numeric-looking strings (ports, versions, zip codes, git SHAs) so they always resolve to `tag:yaml.org,2002:str` |
| Alias/anchor expansion DoS on untrusted YAML inputs                 | Parsing untrusted YAML with unbounded anchor/alias expansion                         | Disable aliases or enforce strict node-count and depth limits in YAML loaders                                          |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [YAML Ain't Markup Language (YAML) Revision 1.2.2 -- YAML.org](https://yaml.org/spec/1.2.2/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent string-to-boolean coercion (`NO` -> `false`, `on` -> `true`) | Mixing YAML 1.1 parsers with YAML 1.2.2 Core Schema expectations on unquoted scalars | Quote string identifiers explicitly (e.g., `"NO"`, `"on"`, `"1.0"`) and standardize on YAML 1.2 Core Schema parsers |
  | Unexpected octal/sexagesimal parsing across languages | Legacy YAML 1.1 leading-zero octals (`0123`) vs YAML 1.2 `0o123` | Quote numeric-looking strings (ports, versions, zip codes, git SHAs) so they always resolve to `tag:yaml.org,2002:str` |
  | Alias/anchor expansion DoS on untrusted YAML inputs | Parsing untrusted YAML with unbounded anchor/alias expansion | Disable aliases or enforce strict node-count and depth limits in YAML loaders |
