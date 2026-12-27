# `llm-wiki` (LLM-Maintained Markdown Knowledge Base)

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Tracking Issue(s):** Pending Wave 5 Research Issue
- **Related Entries:** [`agent-fs.md`](agent-fs.md), [`prosemirror.md`](prosemirror.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

`llm-wiki` denotes a pattern and class of tools for maintaining an interlinked markdown wiki continuously curated, cross-linked, summarized, and audited by LLMs alongside human contributors.

## 2. Architecture / Mechanics / Specification

Pending dedicated research run. Core questions: link-graph maintenance (`[[wikilinks]]`), provenance tracking (human-authored vs LLM-synthesized claims), staleness detection, and deterministic index/TOC regeneration.

## 3. State of the Art & Prior Art

Comparable to Emanote, Obsidian Vaults, Logseq, Dendron, and Karpathy-style LLM-compiled wiki workflows.

## 4. Related Entities for Recursive Discovery

- [`agent-fs.md`](agent-fs.md)
- BM25 hybrid retrieval + graph link traversal
- Bidirectional backlink indexing

## Supplemental: Relevance to `developing-today/code`

- Surfaced from census goal `look-into-agent-fs-and-llm-wiki-further`.
- Closely mirrors this very Living Research Catalog (`doc/living/research-catalog/`), `Vault`/`Pages` (`#28273`), and Atlas continuous ingestion (`#9097`).
