# Service catalogue — offerings, free tiers, and value today

- created: 2026-11-30
- last-modified: 2026-11-30
- revision: 1
- author: Archer

Created 2026-11-30 by Archer (research passes run the same day). A living catalogue of the services, platforms, model labs, agents, and benchmarks Drew tracks: what each one offers, exactly what it gives away free / on trial / for eval, and where its value is high or low **today**.

## How it is organized

- **One directory per group, one file per service or org.** A service's file lives in its primary group; where it genuinely fits another group, a symlink in that group points to the same file.
- **[FREE-TIERS.md](FREE-TIERS.md)** is the master table: every service with a free / trial / eval offering, one line each.
- Each service file follows the same shape: what it is, offerings, free/trial/eval terms, a High / Mixed / Low value-today assessment with reasons, watch items, and the sources actually read.
- Terms marked **UNVERIFIED** could not be confirmed from an opened source in this pass — treat them as leads, not facts.
- A few names from the original list could not be identified with confidence (Drops, Sheets Super, FreeAI, Windssor, Kitar, Concept, chisystems, Isaac 0.5, GroqBot). Those files say so plainly, document the best candidates, and state what would settle the question. Nothing was dropped.

## Groups

| Group                 | Files | What belongs there                                                                 |
| --------------------- | ----- | ---------------------------------------------------------------------------------- |
| app-platforms         | 19    | Hosted app/data platforms and builders (Neon, Supabase, Vercel, Railway, Lovable…) |
| cloud-and-data        | 16    | Clouds and data stores (GCP, AWS, Azure, Cloudflare, Turso, ClickHouse…)           |
| ai-inference-and-apis | 40    | Inference providers, AI APIs, media and meeting tools (Modal, Groq, Cohere, Exa…)  |
| model-labs            | 16    | The labs and their model/API/subscription offerings (Claude, GPT, Gemini, GLM…)    |
| frontier-models       | 18    | Frontier and robotics releases, mostly research-stage (π0.5, MolmoAct2, Praxis-1…) |
| persistent-agents     | 6     | Agents that live and act over time (OpenClaw, Hermes, Muse, Manus…)                |
| coding-agents         | 4     | Devin, Copilot, and peers                                                          |
| agent-platforms       | 4     | Agent builders/platforms (Lindy, Emergent…)                                        |
| dev-infrastructure    | 6     | Infrastructure for building agents and dev tools (Freestyle, Langfuse…)            |
| benchmarks            | 3     | Benchmark indexes, split by what they test: general / coding / terminal-agents     |

132 service files, 139 cross-group symlinks. The per-batch research tables that the master table was compiled from are kept in `_batches/` as provenance.

## Change log

- 2026-11-30, revision 1: initial catalogue — 132 service files across 10 groups, master free/trial/eval table, cross-group symlinks.
