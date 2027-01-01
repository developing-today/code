# Search coverage and download size for the ID book

[Performance X.192](https://github.com/developing-today/code/issues/36101) tracks the size of the search index delivered to readers. The [original build](https://github.com/developing-today/code/actions/runs/53115418557/job/164478507544) measured 16,110,017 bytes. The pinned mdBook renderer warns above 10,000,000 bytes.

[Changing the section depth](https://github.com/developing-today-forks/fleet/actions/runs/53116851318/job/164483009210) reduced the index from 16,113,853 bytes to 15,280,126 at level two, 12,140,667 at level one and 12,123,128 at level zero. All four builds still warned. Coarser results also make readers scroll farther to find the matching text.

The first choice is to retain all sections and update the search library in the ID book renderer. The cost is a separate renderer build when the toolchain changes. Keep this dependency local to the ID book, preserve the upstream size warning and measure the generated file before adopting the change.

**Verified when** both the default and Pages builds produce a search asset below 10,000,000 bytes, keep every chapter searchable and return the intended pages for queries in the onboarding, reference and research sections. Compare the URLs and stored document text to the original index built from the same source pages.

---

## 2027-01-01T09-27-00Z Decision on section links

[The renderer trial](https://github.com/dezren39/fleet/actions/runs/53118472709/job/164488110815) reduced the JSON from 16,113,853 to 10,078,891 bytes while keeping the same 1,738 URLs, text fields and search options across 144 chapters. The existing 10 MB warning still fired. Grouping third-level headings under their parent sections produced a 9,520,798-byte script. This keeps the text of deeper headings searchable and links a match to the parent section. The chapter-only alternative was smaller but lost the section links.

Two upstream test expectations covered the duplicate postings. In the [original fixture diff](https://github.com/developing-today-forks/fleet/actions/runs/53117361594/job/164484603024), documents 9–11 have empty bodies and contain the word “text” in their headings. Only documents 0 and 2 contain it in the body. Update the body count to two. Keep the snapshot comparison and check its corrected JavaScript against a fixed digest before the upstream tests run.

---

## 2027-01-01T09-30-00Z Decision to preserve deep links

Grouping by second-level sections loses direct search links to third-level headings. Retain the original split depth. A frequency of one is common in the search index. Serializing it as the JSON number `1` saves two bytes per entry compared with `1.0`. Both yield the same number in JavaScript. Apply this change to the term-frequency field in the index tree only. The comparison now requires the exact original section URLs and document fields, including third-level headings.
