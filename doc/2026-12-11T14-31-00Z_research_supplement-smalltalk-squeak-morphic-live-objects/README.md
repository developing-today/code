# Research Supplement: Live Object Environments, Morphic Composition, and Capability Modules (Track A: A28-A30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track A (A28 Smalltalk/Pharo live images and VM portability, A29 Self/Morphic direct manipulation and Glamorous Toolkit moldable views, A30 Newspeak object-capability nested modules)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement reviews the Smalltalk, Self, and Newspeak lineage for lessons on live authoring, inspectable runtime objects, and modular capability isolation in ID:

1. What are the operational strengths and durability hazards of persistent Smalltalk/Pharo object images?
2. How do Self's Morphic UI and Glamorous Toolkit's moldable inspectors let users inspect and compose live domain objects without leaving the workspace?
3. How does Newspeak eliminate global static namespaces so every module receives its dependencies strictly as capability parameters?

## 2. Primary Source Findings

### 2.1 Live Object Images and VM Portability (A28)

Pharo and OpenSmalltalk preserve the classic Smalltalk model where code, running processes, and user data coexist in a single live object graph serialized as a snapshot image (see [Pharo Project](https://pharo.org/) and [OpenSmalltalk VM Repository](https://github.com/OpenSmalltalk/opensmalltalk-vm)).

- **Immediate liveness**: Editing a method updates live instances immediately without restarting the application or losing workspace state.
- **Durability trade-off**: Pure binary image snapshots can drift from source control and accumulate undocumented mutable state; modern Pharo workflows pair images with source-based version control (Iceberg/Git) so every image can be rebuilt cleanly from declarative code.

### 2.2 Self, Morphic, and Moldable Inspection (A29)

The Self language introduced prototype-based objects and the Morphic UI framework, where every visible element on screen is a live, inspectable graphical object ("morph") that users can pick up, embed inside other morphs, and modify directly (see [Self Language](https://selflanguage.org/)).

Glamorous Toolkit extends this tradition into _moldable development_: domain objects define lightweight contextual inspector views (graphs, tables, previews) directly alongside their methods so developers inspect data in domain-appropriate representations rather than raw field dumps (see [Glamorous Toolkit](https://gtoolkit.com/)).

### 2.3 Newspeak Capability-Scoped Modules (A30)

Newspeak redesigns Smalltalk modularity around object-capability security (see [Newspeak Language](https://newspeaklanguage.org/)).

- **No global namespace**: Top-level module definitions are stateless factories that cannot reference global singletons (like a global filesystem or network class).
- **Explicit platform injection**: To interact with the outside world, a module instance must be explicitly passed a `platform` capability object at instantiation time, enabling clean sandboxing, virtualized testing, and multi-version coexistence in the same runtime.

## 3. Comparative Summary

| System                | Persistence Model            | Inspection / UI Model                 | Authority / Modularity               | Key Lesson for ID                                      |
| --------------------- | ---------------------------- | ------------------------------------- | ------------------------------------ | ------------------------------------------------------ |
| Pharo / OpenSmalltalk | Snapshot image + source sync | Live browser and debugger             | Global class dictionary              | Pair live state with reproducible declarative logs     |
| Self / Morphic        | Prototype object graph       | Direct-manipulation composable morphs | Prototype delegation                 | Make UI widgets inspectable, composable entities       |
| Glamorous Toolkit     | Live image + Git repos       | Moldable per-object contextual views  | Smalltalk reflection                 | Let domain types declare custom inspector views        |
| Newspeak              | Stateless module classes     | Live IDE + object mirrors             | Zero globals; injected platform caps | Pass platform capabilities explicitly at instantiation |

## 4. Design Takeaways for ID

1. **Combine live inspectability with append-only source truth**: Give ID workspaces immediate live feedback like Smalltalk/Morphic, but keep durable state grounded in replayable journals rather than opaque binary images.
2. **Support moldable object views**: Allowing ID entity types to attach custom read-only inspector views makes debugging graphs, journals, and layouts dramatically clearer.
3. **Follow Newspeak's zero-global module instantiation**: Passing scoped platform capabilities into every app or plugin constructor simplifies both security review and deterministic testing.

## 5. References

1. [Pharo Project](https://pharo.org/)
2. [OpenSmalltalk VM Repository](https://github.com/OpenSmalltalk/opensmalltalk-vm)
3. [Self Language](https://selflanguage.org/)
4. [Glamorous Toolkit](https://gtoolkit.com/)
5. [Newspeak Language](https://newspeaklanguage.org/)
   Glamorous Toolkit extends this tradition into _moldable development_: domain objects define lightweight contextual inspector views (graphs, tables, previews) directly alongside their methods so developers inspect data in domain-appropriate representations rather than raw field dumps (see [Glamorous Toolkit](https://gtoolkit.com/)).
   | System | Persistence Model | Inspection / UI Model | Authority / Modularity | Key Lesson for ID |
   | --- | --- | --- | --- | --- |
   | Pharo / OpenSmalltalk | Snapshot image + source sync | Live browser and debugger | Global class dictionary | Pair live state with reproducible declarative logs |
   | Self / Morphic | Prototype object graph | Direct-manipulation composable morphs | Prototype delegation | Make UI widgets inspectable, composable entities |
   | Glamorous Toolkit | Live image + Git repos | Moldable per-object contextual views | Smalltalk reflection | Let domain types declare custom inspector views |
   | Newspeak | Stateless module classes | Live IDE + object mirrors | Zero globals; injected platform caps | Pass platform capabilities explicitly at instantiation |
