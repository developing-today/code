# Research Supplement: End-User Programming, Reactive Spreadsheets, and Moldable Tools (Track A: A37-A39)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track A (A37 VisiCalc reactive dataflow grids and spreadsheet dependency semantics, A38 Boxer spatial naive realism and Potluck gradual computational documents, A39 Glamorous Toolkit moldable inspectors and custom object views)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID aims to let ordinary users inspect, remix, and customize live views of their own data without dropping into a separate build-and-deploy software lifecycle:

1. Why did VisiCalc's visible reactive grid become the most successful end-user programming paradigm in history?
2. How do Boxer's spatial containment ("naive realism") and Ink & Switch's Potluck bridge plain documents and live computational behavior?
3. How does Glamorous Toolkit's moldable development model turn every domain object into a multi-view inspectable artifact?

## 2. Primary Source Findings

### 2.1 Reactive Dataflow Grids: VisiCalc (A37)

VisiCalc introduced a 2D spatial addressing model where data values and formulas inhabit the same visible cells, and every edit triggers immediate topological recalculation across dependent cells (see [VisiCalc Overview](https://en.wikipedia.org/wiki/VisiCalc) and [Ink & Switch: End-User Programming](https://www.inkandswitch.com/end-user-programming/)).

- **No edit-compile-run gulf**: Intermediate values remain continuously visible on screen, eliminating the hidden-state debugging barrier that stops non-programmers in imperative languages.
- **Gradual complexity**: A user can start with plain text and numbers, add a single `SUM` formula, and incrementally grow a reactive model without switching tools or file formats.

### 2.2 Spatial Containment and Dynamic Documents: Boxer & Potluck (A38)

Andrea diSessa's Boxer system unified programs, data, and UI into nested visual boxes governed by "naive realism" - what you see inside a box _is_ the computational state, editable directly in place (see [Andrea diSessa / Boxer Lineage](https://en.wikipedia.org/wiki/Andrea_diSessa)). Ink & Switch's Potluck extended this lineage to plain-text notes by attaching lightweight live searches, computed annotations, and interactive widgets directly onto user-authored prose (see [Ink & Switch: Potluck](https://www.inkandswitch.com/potluck/)).

- **Gradual enrichment**: Documents remain useful and readable even when computation is disabled or unavailable, avoiding lock-in to fragile opaque application binaries.

### 2.3 Moldable Tools: Glamorous Toolkit (A39)

Glamorous Toolkit (feenk) demonstrates that generic text dumps and raw JSON trees hide domain structure; instead, objects expose small, composable custom inspector views (tables, timelines, dependency graphs, previews) written right alongside the domain model (see [Glamorous Toolkit](https://gtoolkit.com/) and [feenkcom/gtoolkit Repository](https://github.com/feenkcom/gtoolkit)).

- **Contextual views over monolithic apps**: Rather than building one rigid app per domain, a host shell renders lightweight views declared by the data schema or user extensions, letting users switch between raw records and rich visual projections in one click.

## 3. Comparative Summary

| Precedent         | Primary Abstraction                  | Live Visibility          | Gradual Adoption             | Key Lesson for ID                               |
| ----------------- | ------------------------------------ | ------------------------ | ---------------------------- | ----------------------------------------------- |
| VisiCalc          | Spatial reactive cell grid           | Full intermediate values | Plain data to formulas       | Make reactive queries inspectable in place      |
| Boxer / Potluck   | Nested boxes / live text annotations | Direct spatial state     | Prose to live widgets        | Keep underlying data readable without custom UI |
| Glamorous Toolkit | Per-object moldable inspector views  | Multi-view projections   | Default view to custom views | Let schemas and users attach lightweight views  |

## 4. Design Takeaways for ID

1. **Preserve a universal fallback inspector**: Every ID entity should always have a lossless structured-data view alongside any rich domain view, so users can inspect, copy, or remix state without hitting opaque walls.
2. **Support gradual computational enrichment**: Allow users to attach pure reactive formulas or query lenses to existing collections and documents without migrating to a separate "app" format.
3. **Make custom views small, declarative, and capability-bounded**: Following Glamorous Toolkit, treat custom domain views as sandboxed read-only projections (or explicitly capability-granted actions) over journal data.

## 5. References

1. [Glamorous Toolkit](https://gtoolkit.com/)
2. [feenkcom/gtoolkit Repository](https://github.com/feenkcom/gtoolkit)
3. [Ink & Switch: End-User Programming](https://www.inkandswitch.com/end-user-programming/)
4. [Ink & Switch: Potluck - Dynamic Documents as Personal Software](https://www.inkandswitch.com/potluck/)
5. [VisiCalc Overview](https://en.wikipedia.org/wiki/VisiCalc)
   Andrea diSessa's Boxer system unified programs, data, and UI into nested visual boxes governed by "naive realism" - what you see inside a box _is_ the computational state, editable directly in place (see [Andrea diSessa / Boxer Lineage](https://en.wikipedia.org/wiki/Andrea_diSessa)). Ink & Switch's Potluck extended this lineage to plain-text notes by attaching lightweight live searches, computed annotations, and interactive widgets directly onto user-authored prose (see [Ink & Switch: Potluck](https://www.inkandswitch.com/potluck/)).
   | Precedent | Primary Abstraction | Live Visibility | Gradual Adoption | Key Lesson for ID |
   | --- | --- | --- | --- | --- |
   | VisiCalc | Spatial reactive cell grid | Full intermediate values | Plain data to formulas | Make reactive queries inspectable in place |
   | Boxer / Potluck | Nested boxes / live text annotations | Direct spatial state | Prose to live widgets | Keep underlying data readable without custom UI |
   | Glamorous Toolkit | Per-object moldable inspector views | Multi-view projections | Default view to custom views | Let schemas and users attach lightweight views |
