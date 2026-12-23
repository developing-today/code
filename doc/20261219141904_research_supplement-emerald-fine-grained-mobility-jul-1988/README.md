# Research Supplement: Jul et al. (1988) -- Fine-Grained Mobility in the Emerald System

- **Batch**: `21513-b398` (Track A, cells `A529-A531`)
- **Primary Sources**:
  - E. Jul, H. Levy, N. Hutchinson, and A. P. Black, "Fine-Grained Mobility in the Emerald System," _ACM Transactions on Computer Systems (TOCS)_, vol. 6, no. 1, pp. 109-133, February 1988 (DOI: <https://doi.org/10.1145/35037.42182>; extended abstract in 11th ACM SOSP, November 1987)
  - The Emerald Programming Language archive (University of Washington): <https://www.emeraldprogramminglanguage.org/>

## 1. Single Object Model for Local and Distributed Objects

Developed at the University of Washington starting in 1984, Emerald is an object-oriented distributed programming language and runtime designed to simplify distributed applications by providing fine-grained mobility for individual objects -- from small passive data objects to active objects with their own processes -- rather than restricting migration to heavyweight OS processes.

- **Explicit Mobility Primitives**: Emerald exposes language-level location and migration constructs (`locate`, `move ... to ...`), allowing an active object (such as the classic `Kilroy` mobile object) to query active nodes and migrate its own execution across nodes and back to its origin.
- **Parameter-Passing Mobility (`call-by-move`)**: Alongside standard pass-by-reference for remote invocations, Emerald introduces `call-by-move`, relocating argument objects to the callee's node to co-locate frequently accessed data with the computation and reduce remote invocation latency.

## 2. Decentralized Object Location

To locate mobile objects without a centralized registry bottleneck, Emerald builds on decentralized forwarding-address chains (related University of Washington work on forwarding addresses) combined with language-level runtime support for updating object references as objects move between nodes.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the DOI and Emerald archive URLs resolve.
