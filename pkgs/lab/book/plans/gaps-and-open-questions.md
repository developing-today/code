# Gaps and open questions

This chapter is the lab census's gap list (§8 of census C,
2026-11-23/24), carried into the book verbatim in substance. It
is the honest to-do record: where the record is thin, what is
unverified, and which contradictions stand unreconciled. A gap
listed here is not softened anywhere else in the book — chapters
cite these numbers.

1. **No per-machine inventory exists for any basement machine.**
   Only the laptop `amd` has a collected record. CPU model,
   board-per-machine, RAM-per-machine, drive-per-machine: all
   ungathered
   ([#1095](https://github.com/developing-today/code/issues/1095) /
   [#1096](https://github.com/developing-today/code/issues/1096) /
   [#1810](https://github.com/developing-today/code/issues/1810)
   open). Every "identical core boxes" claim rests on Drew's
   2026-10-20 dictation.
2. **NIC specification unverified.** "At least 200 Gb ports"
   (dictated) versus a 100GbE-max switch fabric of record;
   [#1097](https://github.com/developing-today/code/issues/1097)
   open. The LINSTOR/DRBD design cannot be sanity-checked until
   this lands.
3. **The three build-out Dell switches have no model, hostname,
   or state anywhere in the record**
   ([#6073](https://github.com/developing-today/code/issues/6073)–[#6075](https://github.com/developing-today/code/issues/6075)
   will create it), and their sequencing relative to edge routing
   ([#6067](https://github.com/developing-today/code/issues/6067))
   and mesh Wi-Fi
   ([#6068](https://github.com/developing-today/code/issues/6068))
   is an **unreconciled cycle-inversion conflict** flagged live on
   `#6073` (`2026-11-30T09:24Z`, comment `7274171504`; cluster
   interconnect
   [#6077](https://github.com/developing-today/code/issues/6077)
   depends natively on `#6073–#6075` and prose-gates `#1086` and
   `#1087` — see
   [Issue map and dependency graph](../roadmap/issue-map.md)).
   Whether they are the inventoried PowerConnect 5448s is unstated.
   **Location/state (racked, in use, boxed) is unstated for every
   one of the 21 inventoried network devices** —
   [#13920](https://github.com/developing-today/code/issues/13920)'s
   first slice owns exactly this.
4. **DX010 count tension:** the inventory says 4× owned (1
   missing fans/PSU);
   [#6071](https://github.com/developing-today/code/issues/6071)
   says install 3 _more_. Install-of-owned versus buy-more is not
   distinguished in the record.
5. **Racking state unknown.** No record of racks present, rails
   installed, or layout executed;
   [#6070](https://github.com/developing-today/code/issues/6070)'s
   very subject ("another 4 each of racking") is unresolved
   dictation.
6. **Power unverified beyond the brief:** no installed-circuit
   record, no UPS record, no measured draw (600 W per machine is
   a planning assumption in the brief itself).
7. **Nothing cluster-shaped has run since the v1.9 test cluster
   was torn down.** Cozystack, LINSTOR/DRBD, CNPG, RustFS, NATS,
   FluxCD on-cluster: zero deployments. TALM is proven only
   against local containers.
8. **#6078's desk-research verdict extracted (2026-11-30); six
   physical-session measurements remain.** The SBC/Pi research
   issue ([#6078](https://github.com/developing-today/code/issues/6078))
   closed `2026-11-08T08:05:33Z` (`already_solved` under `#7016`),
   with its authoritative findings in comments `6691571266`,
   `6691880405` (replacing the 3970X proxy with the recorded ASUS
   Pro WS `WRX80E-SAGE` / Threadripper PRO `5995WX` baseline at
   `~145 W` idle and `435–461 W` load, leaving verdicts unchanged
   and strengthening the witness case), and `6719063761`:
   - **Quorum / etcd witness — keep the Pis:** Pi 4 (`1.6 W` idle)
     or 3B+ is preferred over Pi 5 (`2.8 W` idle) versus an Intel
     N100 mini PC (`6–12 W` idle) or full cluster node (`~145 W`
     idle), especially as an independent out-of-cluster
     tie-breaker that lets a Threadripper node stay powered off.
   - **Lightweight web serving — wash between Pi 5 and Intel N100;
     Pi 4 marginal; retire Pi 3 and older:** Pi 5 leads in
     server-class perf/W (`≈274 GB6 pts/W`, `2.75 Gflops/W` HPL,
     `2.8 W` idle); N100 offers higher headroom (`~1.4×`
     multi-core, `~1.3×` single-core, `≈149 GB6 pts/W`, x86, RAM,
     NVMe). A dedicated Threadripper node (`≈24–39 GB6 pts/W`) is
     far worse unless using spare capacity on an already-on host.
   - **Free sandbox tier for ID worlds hosting — keep on Pi 5s;
     retire Pi 2 / Pi 3:** fits bursty, low-duty-cycle workloads
     within per-box and ARM-toolchain limits; Pi 3 loses on both
     perf/W and throughput, and Pi 2 lacks modern benchmarks.
   - **Phones (Snapdragon 865 / 730G) and Amazon Fire HD 8 — retire
     from lab compute:** short battery-burst figures do not hold
     headless without Ethernet under Android/Fire OS, and Fire HD 8
     (`2–4 GB` RAM) aborted Geekbench runs.
   - **Remaining open residue (6 physical-session items noted in
     comment `6719063761`):** (1) confirm executed Threadripper
     purchase vs recorded `5995WX` plan via `#1095`/`#1810`; (2) Pi
     2 modern at-wall perf/W; (3) Fire HD 8 (2024 3/4 GB) sustained
     behaviour; (4) phones' sustained headless draw; (5) marginal
     watts of an idle etcd witness VM on an actual lab node; (6) Pi
     5 under compile-heavy ID-worlds burst workload (cf. `#5965`).
9. **OCI contradiction — unreconciled, awaiting Drew's
   `user/review` ruling.** Verified live `2026-11-30`: epic
   [#1091](https://github.com/developing-today/code/issues/1091)
   (`status/triaged`) and child
   [#4904](https://github.com/developing-today/code/issues/4904)
   (`status/blocked`, `user/escalated`, Oracle support refs
   `CPCOE-29381` / `261024-000583` / `261026-001280`, re-flagged
   `2026-11-30` as needing browser action) remain **open** on
   GitHub, while the memory of record (`2026-10-31`) says OCI is
   stood down and is not a backend. Meanwhile, `#1091`'s egress
   child [#5030](https://github.com/developing-today/code/issues/5030)
   carries `user/review` (PR `#8399` merged). Both facts stand in
   this book, flagged as unreconciled; explicit **`user/review`
   programme ruling from Drew** alongside `#5030` is required to
   either close `#4904` and descope OCI from `#1091` or confirm
   that OCI remains active. Neither this chapter nor any other
   picks a winner editorially.
10. **GPU framing tension:** the register lists 3× Intel B50 +
    an RTX 2060 as owned-but-not-a-resource;
    [#6072](https://github.com/developing-today/code/issues/6072)'s
    title records "local (none owned)" for the GPU-capacity
    question. The book uses the register's list and notes the
    #6072 framing difference.
11. **ESP32 ownership is nowhere established.** Hardware-doc is
    research, not ownership; no board is recorded as bought,
    flashed, or run. The AliExpress aggregation
    ([#13910](https://github.com/developing-today/code/issues/13910))
    is the planned fix and is blocked on Drew granting access.
12. **"Which ID app first" is still open** (register open
    question #1, 2026-10-20; repeated in the P9 draft,
    2026-11-12) — it gates epic
    [#1092](https://github.com/developing-today/code/issues/1092)'s
    acceptance.
13. **P9 lab-integration design is unratified**
    ([#8873](https://github.com/developing-today/code/issues/8873))
    — its phased landing plan (Atlas serve, queue workers, PM
    surfaces, build overflow on the cluster) must not be cited as
    decided. This book cites it only as a draft.
14. **Switches research is dated 2026-04-02/03** — the newest
    fact in it is seven months older than the rest of the
    programme; firmware versions, device survival, and the
    DX010's missing fans/PSU may have changed. A physical check
    list is #13920's stated output.
15. **Mini PCs, Dell machines, spare PCs: counts without specs.**
    "2–3 mini PCs", "some Dell machines", "several spare PCs" —
    no models or specifications in any source read.
16. **No timing exists for any lab item.** No record read in the
    census carries a projected or planned date for any physical
    or cluster milestone; the roadmap's Now/Next/Later/Ideas
    horizons are the only sequencing of record. The
    [High-level roadmap](../roadmap/high-level-roadmap.md) keeps
    every lab timing entry as "no timing in record" for exactly
    this reason.

## Closing this list

Each gap names its owning issue. A gap closes when the record
changes — an inventory lands, a physical check is recorded, an
issue is reconciled — and the chapter that carried the gap is
updated in the same pass, per
[Keeping this book current](../development/keeping-this-book-current.md).
Gaps do not close by being reworded.
