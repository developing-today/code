# Research Supplement: Cardelli & Wegner (1985) -- On Understanding Types, Data Abstraction, and Polymorphism

- **Batch / Track**: `21513-b448` / Track A (`A595-A597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Luca Cardelli and Peter Wegner, "On Understanding Types, Data Abstraction, and Polymorphism," _ACM Computing Surveys_, Vol. 17, No. 4, pp. 471-522, December 1985 (`https://lucacardelli.name/Papers/OnUnderstanding.A4.pdf`; bibliographic reference: `https://lucacardelli.name/indexBioScientific.html`)

## 1. Taxonomy of Polymorphism

Cardelli and Wegner's 1985 survey established the canonical classification of polymorphism in programming language type systems:

1. **Universal Polymorphism** (code executes uniformly over an infinite set of types sharing a common structure):
   - **Parametric polymorphism**: Functions or data structures parameterized over type variables (System F / universal quantification `forall alpha. T`), operating identically regardless of the instantiated type.
   - **Inclusion polymorphism (subtyping)**: A value of subtype `S <: T` can be used wherever a supertype `T` is expected, forming the formal foundation of object-oriented and record-subtyping hierarchies.
2. **Ad-hoc Polymorphism** (behavior differs across a finite set of distinct types):
   - **Overloading**: A single symbol denotes distinct implementations selected by argument/context types.
   - **Coercion**: Implicit semantic conversion from one type to another at call sites.

## 2. Quantified Types, Data Abstraction, and Bounded Quantification

- **Existential Types for Data Abstraction**: Abstract data types (ADTs) and modules are modeled via existential quantification (`exists alpha. T`), hiding the concrete representation type while exposing a typed interface of operations.
- **Bounded Quantification (`Fun` / System F\_<:)**: Combines parametric polymorphism with inclusion polymorphism by constraining type variables with upper bounds (`forall alpha <: Bound. T`), enabling type-safe generic operations over record/object subtypes without losing precision on return types.
- **Type Soundness and Security**: Formalizing type systems with subtyping establishes static type soundness ("well-typed programs do not go wrong"), a foundational guarantee for both reliability and modern memory/language security.

## 3. Specification and Language-Design Relevance

- **Generics vs. Trait Objects**: In modern typed languages such as Rust, trait bounds (`T: Trait`) mirror bounded parametric quantification, while `dyn Trait` mirrors existential data abstraction.
- **Subtyping Discipline**: Clearly separating parametricity, bounded quantification, and ad-hoc overloading prevents ambiguous dispatch rules and preserves predictable type inference.
