# Bounded capability conformance: test inventory

Receipt for [#27629](https://github.com/developing-today/code/issues/27629).
The issue asks to avoid duplicating modules already covered by integration
tests. This inventory separates the new label series from existing witnesses
and states what the existing results do not imply.

| Series                | Existing witness and verified boundary                                                                                                                                                                                                                                         |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Capability expression | `b93_cap_expr_oracle` checks invalid requirements, refusal on empty choice and wildcard, and a repeatable negotiated digest. `cap_expr_b82_tests` covers limits and empty all/any behavior. These do not prove a live capability grant.                                        |
| Specialization input  | [#27717](https://github.com/developing-today/code/pull/27717) added `preflight_label_limits`, which tests UTF-8 byte length below, at and above the public boundary. This does not claim that every manifest ordering or specialization shape has a dedicated case here.       |
| Consent diff          | `b93_cap_diff_oracle` checks declared subsumption, narrowed vs expanded classes and the returned notice class in the covered cases. It does not add a separate permutation benchmark or alter consent.                                                                         |
| Composition purity    | `composition_purity_b87_tests` covers certified empty and merged profiles, mode difference and the refusal to treat uncertified profiles as pure. No live capability ceiling or cross-runtime isolation measurement is implied.                                                |
| Preflight             | `preflight_b94` covers a matching certified scan, separate uncertified/undeclared usage, and missing offered components vs declared-but-not-observed usage. The digest witness above is separate from live refusal handling and does not establish every summary presentation. |

Re-run these existing series against the exact checked-in revision using
Fleet. No new five-file duplication, protocol variant, runtime behavior or
claim of deployed verification is introduced by this receipt.
