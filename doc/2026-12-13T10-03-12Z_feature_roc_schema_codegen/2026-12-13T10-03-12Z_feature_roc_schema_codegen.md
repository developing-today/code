# First schema-to-Roc codegen slice (#21986)

## Request

IDEA-0610 asks for pure `id-graph` and `id-journal` Roc packages and schema-to-Roc generation without upstream compiler reflection. The typed packages and synthetic consumer slices are already on `main`; this slice starts the remaining generator work.

## Scope and decision

Implement a pure, deterministic generator core for a deliberately small JSON Schema subset: one titled object with required properties whose types are string, integer, number, or boolean. Emit a Roc record type alias. Sort fields for stable output, validate Roc identifiers, and refuse optional, nested, additional, or unknown schema forms rather than silently weakening their meaning.

This slice does not add the `id schema gen-roc` CLI adapter, JSON Schema references/composition, Roc compiler reflection, live graph operations, or host authority. Keeping parsing/rendering separate gives the later CLI and broader schema support a tested seam.

## Verified when

A package unit test passes for an exact generated Roc type from a synthetic schema, and refusal tests establish that unsupported or lossy inputs fail with a useful error. The test oracle is the explicit JSON-Schema-to-Roc type mapping in this document; a pinned Roc consumer test can validate syntax when the generated fixture is added.
