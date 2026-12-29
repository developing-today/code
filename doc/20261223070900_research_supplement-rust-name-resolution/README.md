# The Rust Reference: Name Resolution Stages, Speculative Expansion, and Macro Sub-Namespaces

- **Batch**: `21513-b585` (`Track D`, cells `D775-D777`)
- **Primary References**:
  - The Rust Reference -- Name resolution: `https://doc.rust-lang.org/reference/names/name-resolution.html`
  - The Rust Reference -- Namespaces: `https://doc.rust-lang.org/reference/names/namespaces.html`

## Scope and Three-Stage Resolution Pipeline

Name resolution in Rust is the compile-time process of binding paths, identifiers, lifetimes, and labels to their entity declarations across segregated namespaces (Type, Value, Macro, Lifetime, and Label). The Rust Reference partitions name resolution into three ordered stages:

| Stage                        | Alternative Name               | What It Resolves                                                                                   |
| ---------------------------- | ------------------------------ | -------------------------------------------------------------------------------------------------- |
| 1. Expansion-time resolution | Early resolution               | Macro invocations and `use` declarations needed to expand macros and construct the full crate AST. |
| 2. Primary resolution        | Late resolution                | All remaining names that do not depend on type information (types, values, lifetimes, labels).     |
| 3. Type-relative resolution  | Post-type-inference resolution | Associated items, method calls, and fields whose lookup depends on type information.               |

## Expansion-Time (Early) Resolution and Speculation

Because macros can emit new items and `use` imports while `use` imports can bring path-based macros into scope, expansion-time resolution and macro expansion are mutually recursive:

1. **Complete Expansion Requirement**: After expansion-time resolution finishes, the AST must contain zero unexpanded macro invocations; every invocation must resolve to a valid definition in the final AST or an external crate.
2. **Expansion-Order Stability**: Name resolution must be order-independent -- every name in the fully expanded AST must resolve to the same definition regardless of the order in which macros were expanded or imports resolved.
3. **Speculative Candidates and Final Validation**: Every candidate selected during macro expansion is treated as _speculative_. Once the entire crate is expanded, the compiler re-validates all speculative import resolutions to guarantee that later macro expansions did not introduce new ambiguities.

## Glob Imports, Shadowing, and Ambiguity Rules

- **Lazy Glob Conflict Detection**: Two glob imports (`use m1::*; use m2::*;`) bringing identically named items into the same scope do not error on declaration alone; an ambiguity error occurs only if the ambiguous name is actually used through those globs. A local item (`struct Ambig;`) in an inner block can shadow the conflicting globs without error.
- **Identical-Target Glob Merging**: Multiple glob imports that resolve to the _same_ underlying item (following re-exports) are allowed, and the resulting visibility is the maximum visibility of the imports.
- **Expansion-Specific Ambiguity**: Ambiguity errors of this kind are specific to expansion-time resolution; in later stages, once imports are unambiguous, the compiler selects the single closest candidate.
- **Ambiguous Macro Re-Exports**: Names may not resolve through a macro re-export if that re-export would shadow a textual `macro_rules!` candidate with the same name in an outer scope.

## Macro Sub-Namespaces and Derive Helpers

Within the Macro namespace, Rust separates candidates into two disjoint sub-namespaces:

- **Function-like (bang) macros** (`foo!(...)`)
- **Attributes and derives** (`#[foo]`, `#[derive(Foo)]`)

Candidates from the non-matching sub-namespace are ignored during lookup, allowing names such as the `cfg` attribute and the `cfg!` macro to coexist without shadowing. For derive helper attributes, the compiler visits in-scope derive helper candidates before legacy pre-declaration derive helper scopes (which the Reference notes as slated for removal).
