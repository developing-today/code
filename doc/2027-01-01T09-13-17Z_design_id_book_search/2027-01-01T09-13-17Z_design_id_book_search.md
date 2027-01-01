# Search coverage and download size for the ID book

[Performance X.192](https://github.com/developing-today/code/issues/36101) tracks the size of the search index delivered to readers. The [original build](https://github.com/developing-today/code/actions/runs/53115418557/job/164478507544) measured 16,110,017 bytes. The pinned mdBook renderer warns above 10,000,000 bytes.

[Changing the section depth](https://github.com/developing-today-forks/fleet/actions/runs/53116851318/job/164483009210) reduced the index from 16,113,853 bytes to 15,280,126 at level two, 12,140,667 at level one and 12,123,128 at level zero. All four builds still warned. Coarser results also make readers scroll farther to find the matching text.

The first choice is to retain all sections and update the search library in the ID book renderer. The cost is a separate renderer build when the toolchain changes. Keep this dependency local to the ID book, preserve the upstream size warning and measure the generated file before adopting the change.

**Verified when** both the default and Pages builds produce a search asset below 10,000,000 bytes, keep every chapter searchable and return the intended pages for queries in the onboarding, reference and research sections. Compare the URLs and stored document text to the original index built from the same source pages.
