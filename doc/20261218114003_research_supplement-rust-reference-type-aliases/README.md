# Research Supplement: The Rust Reference -- Type Aliases

- **Batch**: `21513-b345` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D457`-`D459`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Type aliases_ -- https://doc.rust-lang.org/reference/items/type-aliases.html

## 1. Transparent Aliasing and Grammar (D457)

A Rust type alias defines an alternative name for an existing type rather than creating a distinct nominal type:

```text
TypeAlias :
    type IDENTIFIER GenericParams? ( : TypeParamBounds )? WhereClause? ( = Type WhereClause? )? ;
```

Key semantic properties from the Rust Reference:

- **Full Type Equivalence**: An alias `type Point = (u8, u8);` is completely interchangeable with `(u8, u8)` in type checking, trait resolution, method dispatch, and ABI layout. Unlike a newtype tuple struct (`struct Point(u8, u8);`), no conversion or wrapping occurs.
- **Two Contexts**:
  - **Free (module-level or block-level) type aliases**: Must include `= Type` and cannot specify `: TypeParamBounds` on the alias item itself.
  - **Associated type aliases**: Declared inside `trait` definitions (where `= Type` is optional as a default or omitted, and `: TypeParamBounds` constrains implementors) and defined inside `impl` blocks (where `= Type` is required and `: TypeParamBounds` is disallowed).
- **Visibility vs. Underlying Type Privacy**: A `pub type Alias = PrivateType;` is permitted in module items, but callers outside the defining module still cannot access private fields or private inherent methods of `PrivateType` unless exposed through public methods or traits.

## 2. Generic Parameters, Unchecked Bounds, and Constructor Resolution (D458)

### Generic Parameters and Non-Enforced Bounds

Free type aliases may declare generic lifetime, type, and const parameters (e.g., `type Result<T> = std::result::Result<T, MyError>;`). However, the Rust Reference specifies a critical rule:

- **Bounds on free type alias parameters and `where` clauses are not enforced at use sites** (only well-formedness of the expanded aliased type is checked where used). Consequently, `rustc` emits the `type_alias_bounds` warn-by-default lint when bounds appear on a free type alias, because callers can instantiate the alias without satisfying those bounds unless the underlying type itself requires them.
- Default generic arguments on free type aliases are permitted in syntax, though `rustc` checks type-parameter defaults carefully during expansion.

### Value-Namespace vs. Type-Namespace Resolution

A type alias introduces a binding **only in the type namespace**, not in the value namespace, with specific consequences for constructors:

- **Enum Variants**: `type MyOpt<T> = Option<T>;` allows `MyOpt::Some(1)` and `MyOpt::None` in both expressions and patterns because variant paths resolve through the type namespace.
- **Tuple and Unit Structs**: For `struct S(u32); type A = S;`, `A(1)` is a compile error because `S(1)` invokes the value-namespace constructor `S`, which `A` does not alias. However, struct-literal syntax `A { 0: 1 }` and braced struct literals `Alias { field: val }` resolve via the type namespace and are valid.
- **Inherent Methods**: `Alias::assoc_fn()` resolves to inherent items on the underlying type.

## 3. Coherence, Associated Types, and Spec-Gen Invariants (D459)

- **Coherence & Orphan Rules**: Because type aliases are transparent, `impl ForeignTrait for LocalAliasOfForeignType` violates the orphan rule identically to implementing `ForeignTrait` directly for the foreign type. Similarly, duplicate `impl` blocks targeting `T` and `type Alias = T` collide as conflicting implementations.
- **Recursive Type Aliases**: Direct or indirect cyclic free type aliases (`type A = (A,);`) are rejected by `rustc` because type aliases expand eagerly without introducing indirection or a nominal boundary.
- **Associated Type `WhereClause` Placement**: In `trait` and `impl` associated types, both pre-`=` and post-`=` `where` clauses exist in the grammar (`type Item<'a> where Self: 'a = &'a T;`), supporting Generic Associated Types (GATs).
- **Compiler & Spec-Gen Test Targets**:
  1. Confirm free type alias bounds trigger `type_alias_bounds` and do not reject instantiations that satisfy the RHS type.
  2. Confirm `Alias::Variant` works for enum variants and braced struct literals work via `Alias { ... }`, while tuple-struct call syntax `Alias(x)` fails in the value namespace.
  3. Confirm orphan-rule and overlapping-impl diagnostics treat `Alias` identically to its expanded target type.
- **Primary Source**: The Rust Reference, _Type aliases_ -- https://doc.rust-lang.org/reference/items/type-aliases.html
