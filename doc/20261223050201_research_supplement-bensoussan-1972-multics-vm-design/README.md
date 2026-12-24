# Bensoussan, Clingen, and Daley (1972): The Multics Virtual Memory -- Concepts and Design

- **Batch**: `21513-b584` (`Track A`, cells `A775-A777`)
- **Primary Reference**:
  - A. Bensoussan, C. T. Clingen, and R. C. Daley, _The Multics Virtual Memory: Concepts and Design_, Communications of the ACM, Vol. 15, No. 5, May 1972 (archival full text: `https://multicians.org/multics-vm.html`)

## Scope and Architectural Context

Whereas Daley and Dennis (1968) introduced the conceptual two-dimensional virtual memory model for Multics, Bensoussan, Clingen, and Daley (1972) document the concrete hardware/software implementation on the GE-645 processor: how segmented and paged addressing interact, how the supervisor multiplexes scarce hardware page tables across a much larger universe of segments, and how ring-based protection applies uniformly to both user programs and the supervisor itself.

## Two-Dimensional Segmented and Paged Addressing

In the GE-645 Multics virtual memory, every generalized virtual address is an ordered pair `[s, i]`:

- `s` is a segment number (`0 <= s < 2^18`).
- `i` is a word index within segment `s` (`0 <= i < 2^18`).

Hardware address translation proceeds in two stages:

1. **Descriptor Segment (`DS`) Lookup**: Segment number `s` indexes the process's Descriptor Segment (`DS`) to fetch its Segment Descriptor Word `SDW(s)`. Each `SDW(s)` stores:
   - `SDW(s)*core`: Absolute core memory address (pointing to the segment's Page Table when paged).
   - `SDW(s)*L`: Segment length bound.
   - `SDW(s)*acc`: Access rights (read/write/execute and ring brackets).
   - `SDW(s)*F`: Missing-segment fault switch.
2. **Fixed-Size Paging**: All Multics segments are paged with fixed 1,024-word pages. The hardware decomposes word index `i` into page number `p = (i - w) / 1024` and within-page offset `w = i mod 1024`, then indexes the contiguous Page Table (`PT`) of Page Table Words (`PTW`s) referenced by `SDW(s)*core` to locate the physical frame or raise a missing-page fault.

## Supervisor Data Structures and Segment Fault Handling

Because the number of virtual memory segments across the system vastly exceeds the number of Page Tables that can reside in core memory simultaneously, Multics multiplexes a small shared pool of `(PT, ASTE)` pairs across active segments:

| Structure                    | Scope                 | Role in Address Translation and Fault Resolution                                            |
| ---------------------------- | --------------------- | ------------------------------------------------------------------------------------------- |
| Descriptor Segment (`DS`)    | Per-process           | Hardware-read array of `SDW`s mapping segment numbers `s` to Page Tables and access rights. |
| Known Segment Table (`KST`)  | Per-process           | Maps process-local segment numbers `s` to file-system directory branches.                   |
| Active Segment Table (`AST`) | System-wide           | Fixed pool of `ASTE` entries paired 1-to-1 with core-resident Page Tables (`(PT, ASTE)`).   |
| Directory Branch             | File-system hierarchy | Persistent metadata holding segment map, length, access control, and active status pointer. |

When a process references a segment whose `SDW(s)*F` missing-segment switch is set:

1. The segment fault handler looks up segment number `s` in the process's `KST` to locate its file-system directory branch.
2. If the segment is not yet active in the system, the supervisor **activates** it: it allocates a free `(PT, ASTE)` pair (deactivating/evicting a less-recently-used active segment if necessary), copies the segment's secondary-storage map and length from the directory branch into the `ASTE`, sets the directory branch's active switch ON, and stores a pointer to the `ASTE` in the branch.
3. The handler **connects** the process's `SDW(s)` to the active segment's Page Table and clears the missing-segment switch so the faulting instruction can restart transparently.

## Ring Protection and Uniform Supervisor Execution

Multics generalizes binary user/supervisor mode into concentric **protection rings**, segregating segments by privilege level. Crucially, the virtual memory supervisor itself runs within the segmented, paged, ring-protected environment rather than bypassing it, reducing the trusted computing base and allowing controlled cross-ring procedure calls without separate address-space layouts.

## Relevance to Modern Systems Design

The `(PT, ASTE)` multiplexing architecture anticipates modern OS separation between persistent file-system vnodes/inodes, shared page-cache/address-space objects, and per-process hardware page-table mappings (`vm_area_struct` / `mm_struct`), demonstrating how single-level store semantics can be sustained over finite physical memory.
