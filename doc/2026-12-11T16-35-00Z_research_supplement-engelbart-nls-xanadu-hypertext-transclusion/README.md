# Research Supplement: Fine-Grained Addressing, Transclusion, and Bidirectional Hypertext (Track A: A34-A36)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track A (A34 Engelbart NLS/Augment statement addressing and view-specs, A35 Ted Nelson Xanadu transclusion and two-way links, A36 modern bidirectional backlink graphs in Org-roam)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

The modern Web popularized unidirectional, brittle document-level hyperlinks (`<a href>`). Earlier hypertext pioneers designed richer addressing and composition models directly relevant to ID's graph-backed documents:

1. How did Douglas Engelbart's NLS/Augment combine stable paragraph-level statement IDs with composable _view-specs_ (outline folding, filtering, truncation)?
2. How does Ted Nelson's Xanadu _transclusion_ differ from copy-paste by preserving live origin provenance and bidirectional link visibility?
3. How do modern local-first knowledge tools (such as Org-roam) operationalize fast bidirectional backlink queries over plain-text files?

## 2. Primary Source Findings

### 2.1 Engelbart's NLS/Augment Addressing and View-Specs (A34)

Douglas Engelbart's oN-Line System (NLS), demonstrated in 1968, structured documents as hierarchical trees of individually addressable _statements_ (see [Doug Engelbart Institute: 1968 Demo](https://dougengelbart.org/content/view/138/) and [NLS Overview](<https://en.wikipedia.org/wiki/NLS_(computer_system)>)).

- **Fine-grained permanent links**: Any link could target a specific paragraph or outline node directly rather than only the top of a file.
- **View-specs**: Links carried optional display parameters (depth limit, first-line-only, keyword filter) so the same underlying document rendered as an executive outline, a filtered task list, or full prose without duplicating text.

### 2.2 Xanadu Transclusion and Bidirectional Links (A35)

Ted Nelson coined _hypertext_ and _transclusion_ in Project Xanadu to address broken links and lost attribution (see [Project Xanadu](https://xanadu.com/) and [Transclusion Overview](https://en.wikipedia.org/wiki/Transclusion)).

- **Inclusion by reference**: Transclusion embeds a live slice of a source document inside a target document by reference rather than copying bytes, preserving origin attribution and enabling side-by-side origin comparison.
- **Two-way links**: Because links are stored as first-class edge records rather than buried solely inside outbound HTML tags, any document can inspect every incoming link pointing into it.

### 2.3 Modern Local-First Backlink Graphs: Org-roam (A36)

Org-roam brings Xanadu-style bidirectional backlinks to local plain-text Org-mode files by maintaining a derived SQLite graph index of node IDs, outbound links, and backlinks updated on file save (see [Org-roam User Manual](https://www.orgroam.com/manual.html)).

- **Stable UUIDs survive renames**: Linking to immutable node IDs rather than file paths ensures renaming or reorganizing notes never breaks incoming backlinks.

## 3. Comparative Summary

| System         | Addressing Granularity     | Inclusion Model          | Link Directionality       | Key Lesson for ID                                       |
| -------------- | -------------------------- | ------------------------ | ------------------------- | ------------------------------------------------------- |
| NLS / Augment  | Hierarchical statement IDs | View-spec filtered views | Deep statement links      | Separate document storage from parameterized view-specs |
| Project Xanadu | Immutable character spans  | Live transclusion by ref | First-class two-way edges | Store links as graph edges; preserve origin provenance  |
| Org-roam       | Node/heading UUIDs         | Reference + preview      | Indexed SQLite backlinks  | Key links by stable IDs, not mutable paths              |

## 4. Design Takeaways for ID

1. **Address blocks and entities by stable content/node IDs rather than mutable file paths**: Stable IDs prevent link rot when users rename titles or reorganize folders.
2. **Represent transclusions as explicit graph edges with pinned or floating revision semantics**: Letting an author choose either "pin to revision X" (immutable citation) or "track latest" (live include) avoids surprise drift while enabling live reuse.
3. **Support view-specs over shared documents**: Parameterized read views (outline depth, filtered tags, backlink drawer) let one ID document serve multiple workflows cleanly.

## 5. References

1. [Doug Engelbart Institute: 1968 Demo](https://dougengelbart.org/content/view/138/)
2. [NLS Overview](<https://en.wikipedia.org/wiki/NLS_(computer_system)>)
3. [Project Xanadu](https://xanadu.com/)
4. [Transclusion Overview](https://en.wikipedia.org/wiki/Transclusion)
5. [Org-roam User Manual](https://www.orgroam.com/manual.html)
6. How did Douglas Engelbart's NLS/Augment combine stable paragraph-level statement IDs with composable _view-specs_ (outline folding, filtering, truncation)?
7. How does Ted Nelson's Xanadu _transclusion_ differ from copy-paste by preserving live origin provenance and bidirectional link visibility?
   Douglas Engelbart's oN-Line System (NLS), demonstrated in 1968, structured documents as hierarchical trees of individually addressable _statements_ (see [Doug Engelbart Institute: 1968 Demo](https://dougengelbart.org/content/view/138/) and [NLS Overview](<https://en.wikipedia.org/wiki/NLS_(computer_system)>)).
   Ted Nelson coined _hypertext_ and _transclusion_ in Project Xanadu to address broken links and lost attribution (see [Project Xanadu](https://xanadu.com/) and [Transclusion Overview](https://en.wikipedia.org/wiki/Transclusion)).
   | System | Addressing Granularity | Inclusion Model | Link Directionality | Key Lesson for ID |
   | --- | --- | --- | --- | --- |
   | NLS / Augment | Hierarchical statement IDs | View-spec filtered views | Deep statement links | Separate document storage from parameterized view-specs |
   | Project Xanadu | Immutable character spans | Live transclusion by ref | First-class two-way edges | Store links as graph edges; preserve origin provenance |
   | Org-roam | Node/heading UUIDs | Reference + preview | Indexed SQLite backlinks | Key links by stable IDs, not mutable paths |
8. [NLS Overview](<https://en.wikipedia.org/wiki/NLS_(computer_system)>)
