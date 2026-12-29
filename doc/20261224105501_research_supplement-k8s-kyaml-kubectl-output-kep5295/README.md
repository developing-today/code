# Kubernetes KEP-5295: KYAML Output Format for `kubectl`

- **Batch / Cell**: `21513-b628` / Track F (`F829-F831`)
- **Primary Source**: [KEP-5295: Introducing KYAML, a safer, less ambiguous YAML subset / encoding](https://github.com/kubernetes/enhancements/blob/master/keps/sig-cli/5295-kyaml/README.md)
- **Responsible SIGs**: SIG CLI (lead), SIG Docs, SIG Architecture, SIG Apps
- **Lifecycle**: Alpha in Kubernetes v1.34 (`KUBECTL_KYAML=true`), Beta on-by-default in v1.35, Stable (GA) in v1.37
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Purpose and Design Goals

Standard YAML suffers from whitespace-sensitive indentation bugs and unquoted scalar type coercion (such as the classic Norway problem where unquoted `NO` parses as boolean `false`), whereas strict JSON forbids comments, forbids trailing commas, and requires every key to be double-quoted.

KEP-5295 defines **KYAML**, a strict, safer subset of YAML designed specifically as a client-side `kubectl` output format (`kubectl get -o kyaml`). Because every valid KYAML document is valid YAML, existing Kubernetes API servers and YAML parsers accept KYAML input without any new parser or server-side change.

## 2. Core KYAML Formatting Rules

| Construct          | KYAML Output Rule                                                                                                                                                                  |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Document Header    | Prepends a YAML document separator (`---`) at the top of each document or multi-document stream.                                                                                   |
| Value Strings      | Always double-quoted, eliminating type ambiguity around values like `"NO"`, `"on"`, or version numbers.                                                                            |
| Mapping Keys       | Left unquoted when obviously safe (alphanumerics, certain punctuation, label keys with prefixes), but quoted when type-ambiguous (e.g., `"no"`). Non-string map keys are rejected. |
| Mappings / Structs | Always rendered using flow-style curly braces (`{}`) rather than indentation-sensitive block mappings.                                                                             |
| Lists / Arrays     | Always rendered using flow-style square brackets (`[]`) rather than block dash lists.                                                                                              |
| Human Ergonomics   | Unlike JSON, permits user-authored comments, trailing commas on the last element of lists/maps, and unquoted safe keys.                                                            |

## 3. Scope, Feature Gating, and Compatibility

- **Client-Side Only**: KEP-5295 exclusively governs client-side formatting in `kubectl` and `sigs.k8s.io/yaml`; it introduces zero API server changes and no control-plane downtime.
- **Feature Gate Graduation**: Introduced as opt-in Alpha in Kubernetes v1.34 behind `KUBECTL_KYAML=true`, promoted to on-by-default Beta in v1.35, and graduated to Stable in Kubernetes v1.37 with the environment-variable gate removed so `-o kyaml` is unconditionally available.
- **Input Tolerance**: Although KYAML specifies a strict output profile, `kubectl` continues to accept any valid YAML as input rather than demanding strict KYAML conformance.

## 4. Operational Audit Checklist

- Verify `kubectl` client version (`>= v1.35` or `>= v1.37` GA) before standardizing `-o kyaml` in CI/CD scripts or automation.
- Do not rely on struct field declaration order in KYAML output; map keys are sorted, and `kubectl` does not guarantee preserving arbitrary struct field order.
- Expect YAML documents with non-string keys to fail reformatting into KYAML.

## 5. References

- [KEP-5295: Introducing KYAML](https://github.com/kubernetes/enhancements/blob/master/keps/sig-cli/5295-kyaml/README.md)
- [Kubernetes v1.37 Release Notes (KYAML Stable)](https://kubernetes.io/blog/2026/08/26/kubernetes-v1-37-release/)
