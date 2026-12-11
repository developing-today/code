# Phase 1 Research Track A — History and Prior Art: Social Worlds, Games, and Shared Computing

- **Target Repo Path:** `doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`
- **Tracking Issue:** `Refs #18437` (`developing-today/code#18437`, Phase 1 — Track A of `doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`)
- **Date:** `2026-12-02`
- **Status:** Research deliverable (docs-only; Phase 1 read-only fan-out)
- **Provisional Inventory ID Prefix:** `IDEA-TA-01` .. `IDEA-TA-14`
- **Existing Repo Prior Art Extended (Not Duplicated):**
  - `pkgs/id/book/research/idea-inventory.toml` (Phase 0 baseline: 457 entries `IDEA-0001..IDEA-0457`, PR `#18442`)
  - `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds.md` (theme pass on bot games & programmable worlds — extended here with wire/memory/permission mechanics and the omitted platforms Minecraft, Garry's Mod, VRChat, and early internet/PARC/Sun/Plan 9 lineages)
  - `doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems.md` (CRDT-vs-authority line, E/Joule/CapTP/seL4/Goblins/OCapN/WASI — its explicitly flagged **revocation gap for passed-in capabilities** is addressed in §4.6 via Jini Distributed Leasing)
  - `doc/2026-11-08T13-20-00Z_research_id6014_ocapn_captp_watch/2026-11-08T13-20-00Z_research_id6014_ocapn_captp_watch.md` (standing T1/T2/T3 OCapN watch triggers — respected verbatim)
  - `doc/2026-11-08_design_id6015.md` (land/parcel capability domains — surfaced as an unindexed Phase 0 gap in "Ideas for the inventory")
  - `pkgs/id/book/research/{research-authority.md,federation.md,research-clients.md,research-economy.md,design-review.md,scale.md}`
- **Citation & Honesty Discipline:** Every URL and GitHub repository cited below was verified live (`HTTP 200` or GitHub API) on `2026-12-02` unless explicitly tagged `[Bibliographic reference; full text not fetched on VM]` for paywalled/offline historical publications. All projections, sizing targets, or unmeasured architectural extrapolations are tagged `[Speculation]`.

---

## Executive Summary

ID is a shared-world and multi-platform application system: a signed graph at the center, apps written in Roc, many presentation surfaces (web/HTML, WASM, terminal, HTTP, Gopher, Gemini, Telnet, SSH), object-capability security (`id-caps`), and local-first peer-to-peer reach (`iroh`) alongside heavy multi-tenant hubs. Fifty years of social worlds, networked platforms, workstation environments, and capability kernels have already paid the tuition for almost every architectural trap ID faces.

Eight structural lessons cut across every lineage surveyed below and directly govern both **heavy-use hubs** (hundreds to thousands of concurrent users, terabytes of graph and blob data, sustained bandwidth) and **local-first P2P** (a user hosting a simple server on their own machine and inviting a friend via iroh ticket with zero central infrastructure):

1. **Authority must be explicit, bounded in time, and decoupled from stack frames or global names.** Java's `SecurityManager` (deprecated in JEP 411, permanently disabled in JEP 486), Second Life's `PERMISSION_DEBIT` (`0x00002`) and ambient `llListen` channels, LambdaMOO's `caller_perms()` stack-inspection traps, and legacy Roblox's client-trusted `DataModel` all failed for the same root reason: ambient authority or unbounded lifetime grants. KeyKOS's unforgeable keys and discreet Factories, E's Membranes, and **Jini's Distributed Leasing (`LE.1–LE.4`)** supply the mechanical cure: every remote/runtime grant, session, and global registration should carry a negotiated, relative-duration lease (`Lease.DURATION`, immune to clock skew) backed by optional third-party renewal (`LeaseRenewalService`) for sleeping local-first peers (§4.6).
2. **Per-process private namespaces unify capability composition and operator-chosen storage.** Plan 9's `bind`/`mount`/`rfork(RFNAMEG)` model and 14-message 9P protocol prove that isolating what an app can _name_ is cleaner, smaller, and easier to compose than adding ACL layers over a shared global filesystem. Applying Plan 9 private namespaces to ID directly solves both Track D custom platform composition (e.g., terminal + scoped `curl`, per-user/per-world/per-world-user storage) and Track B operator-chosen storage backends behind `IDEA-0014` store ports (§5.5).
3. **Honest platform specialization beats brittle "Write Once, Run Anywhere" illusions.** Java's AWT/Swing/JNI/filesystem divergence and NeWS's failure against X11 prove that pretending radically different presentation surfaces are identical produces "Write Once, Debug Everywhere" or proprietary lock-in. Inform's Glulx + Glk I/O abstraction and ID's own `WorldSurface::Semantic` + `Ui.roc` show the viable boundary: standardize semantic intent for the portable core, and require **pre-connect queryable specialization declarations** (`IDEA-0447`) whenever an app relies on platform-specific behavior.
4. **Stateless protocols collapse at coordination boundaries; lease-bounded state wins.** NFSv2/v3's pure statelessness failed the moment concurrent locking (`lockd`/NLM) was bolted on, forcing NFSv4 (RFC 7530) to adopt lease-fenced `stateid`s and `COMPOUND` RPCs. ID must keep content-addressed reads/blobs stateless and cacheable while making mutable coordination (write leases `#2819`, presence, input focus, grant holds) explicitly leased and epoch-fenced.
5. **Simple, deterministic local primitives generate deeper emergent ecosystems than bloated scripting APIs — provided resource ceilings are enforced by the client and host.** Minecraft's Redstone, Furcadia's loop-free DragonSpeak + `.fox` user patches, HyperCard's 5-tier authoring gradient, and Twine's single-file HTML output unlocked massive non-programmer creativity. Conversely, Second Life's grey-goo `llRezObject`, Garry's Mod's Workshop hook collisions, Roblox's backdoored Toolbox models, and VRChat's avatar lag forced explicit **client-enforceable Performance Rank budgets**, static provenance checks, and **containment (`CompositionMode::Embed`) vs integration (`CompositionMode::Integrate`)** isolation (remedying OpenDoc's crash-sharing flaw).
6. **Spatial partitioning, interest management, and snapshot+replay are non-negotiable at 100s–1,000s concurrent users.** Habitat's ~20,000 discrete regions, Meridian 59's room scoping, Ultima Online's shards and ecology collapse, EverQuest's static zones + dynamic instancing, Minecraft's 16×16 Anvil chunks, and Croquet's deterministic TeaTime snapshot+replay show that global O(N²) broadcast kills every shared world. ID's hot-world sharding ladder (`IDEA-0034`) and ECS target (`IDEA-0457`) must make spatial/topic interest sets and explicit cross-zone handoffs first-class primitives.
7. **Store-and-forward offline packets with loop-prevention metadata bridge local-first and unreliable networks.** FidoNet (`FTS-0001`, `MSGID`/`SEEN-BY`/`PATH`) and QWK offline mail packets operated a global federated social network across intermittent dial-up links with zero always-on core. ID's sneakernet bundles (`IDBUNDLE` v1, `#13889`) and member relays (`#9145`) directly inherit this lineage.
8. **Persistent worlds generate constitutional governance crises faster than engineers expect.** Community Memory's unmoderated commons, LambdaMOO's 1993 Mr. Bungle / Wizard-to-ARB transition, Habitat's gun-debate and vending-machine arbitrage, Second Life's bank collapse, and There.com's manual review bottleneck prove that moderation, appeals, quotas, and dispute surfaces must ship as **parameterizable world-level libraries and parcel capability domains** (`IDEA-0414`, `#6015`), never as ad-hoc post-crisis panic patches.

---

## 1. Early Community Internet

### 1.1 BBS Culture and Software: Door Games, Message Bases, and FidoNet

#### A. Door Games (`DOOR.SYS`, FOSSIL Drivers, Multi-Node Locking)

- **What it did:** Bulletin Board Systems (late 1970s–1990s) allowed callers dialing into single- or multi-line PCs to launch external third-party interactive programs ("doors") such as _TradeWars 2002_, _Legend of the Red Dragon (LORD)_, and _BRE_ (Barren Realms Elite) directly inside an active caller's terminal session, seamlessly returning the caller to the BBS menu on exit.
- **Concrete mechanism:**
  1. **Dropfiles (`DOOR.SYS` / `DORINFO1.DEF`):** Before spawning the external door executable, the BBS wrote an ASCII session-context file into a node-specific directory. `DOOR.SYS` (standardized by Ricky Greer in 1988) defines a fixed 52-line positional text contract containing COM port (`COM1:`), baud rate, parity, node number, caller full name, location, security level, remaining session time in minutes (`line 19`), ANSI/RIP graphics capability flag (`GR`/`NG` at `line 20`), screen rows (`line 21`), and alias. When the door exited, the BBS re-read or resumed the line.
  2. **FOSSIL Drivers (Fido/Opus/Seadog Standard Interface Layer):** Because MS-DOS lacked preemptive multitasking or a uniform UART driver ABI, doors accessed the modem via software interrupt `INT 14h` extended by a TSR (Terminate-and-Stay-Resident) FOSSIL driver (Rev. 5, e.g., BNU or X00). FOSSIL standardized buffered non-blocking serial RX/TX, DCD carrier-drop detection (so hanging up cleanly killed/saved the door state), and flow control across disparate hardware.
  3. **Multi-node file locking:** Multi-line BBSes ran concurrent DOS processes (via DESQview/OS/2/NetWare) sharing one game database directory. Doors coordinated turn mutations via DOS `SHARE.EXE` byte-range file locks (`INT 21h` AH=5Ch) or lockfile semaphores (`.LCK` / `NODE*.DAT` presence files) with retry/backoff loops, and cross-BBS "inter-BBS" leagues (like BRE/FE) synced daily battle packets over FidoNet Netmail.
- **What ID should steal:**
  - **Minimal, explicit session-handoff contract:** `DOOR.SYS`'s simplicity—handing a child app only the caller's handle, display capability (`ANSI`/`Text`), viewport height, and remaining time/quota budget—mirrors ID's `WorldSurface` + `app.toml` + `SessionPool` launcher contract (`pkgs/id/crates/id-worlds/src/shell_contract.rs`).
  - **Carrier-loss lifecycle semantics:** FOSSIL's explicit carrier-drop notification so a disconnected peer's session parks or snapshots cleanly without corrupting shared world state or holding locks forever.
  - **Inter-BBS asynchronous league play:** Daily signed turn-batch exchange across independent self-hosted servers (a natural match for ID's turn-based starter games `IDEA-0452` over sneakernet/iroh relays).
- **What ID should avoid:**
  - **Positional unversioned text dropfiles and ambient filesystem paths:** `DOOR.SYS` had dozens of incompatible 31-line vs 52-line dialects and handed doors unrestricted DOS filesystem access (a rogue door could overwrite the BBS's user database).
  - **Advisory lockfiles without lease expiry:** A crashed DOS node left stale `.LCK` files that wedged a game until the sysop manually deleted them (directly cured by Jini-style leases, §4.6).
- **Authoritative citations:**
  - Synchronet Technical Reference, _DOOR.SYS External Program Data File Format_ (verified HTTP 200): https://wiki.synchro.net/ref:door.sys
  - Rick Moore (1988), _Fido/Opus/Seadog Standard Interface Layer (FOSSIL) Specification Rev. 5_ (FTSC FSC-0015) `[Bibliographic reference; full text not fetched on VM]`.

#### B. Message Bases (JAM, Squish, QWK Offline Packets)

- **What it did:** Stored threaded public forums ("message areas") and private mail reliably on slow, tiny personal disks while enabling dial-up users to download thousands of posts in seconds, read/compose offline, and upload replies in a single burst (minimizing long-distance phone charges).
- **Concrete mechanism:**
  1. **JAM (Joaquim-Andrew-Mats, 1993):** Split each message base into four purpose-built files: `.JHR` (fixed header + variable-length tagged subfields for sender, recipient, `MSGID` CRC-32, `REPLYID` CRC-32 threading links, `SEEN-BY`, and arbitrary extensions), `.JDT` (append-only raw message text blocks), `.JDX` (fixed 8-byte `{UserCRC, HdrOffset}` index records enabling O(1) lookup by message number), and `.JLR` (per-user CRC-indexed lastread/highread watermark pointers).
  2. **Squish (Scott Dudley, 1991):** Fixed-size circular ring/free-list doubly-linked frame files (`.SQD` data frames with `prev_frame`/`next_frame` pointers + `.SQI` 12-byte index + `.SQL` lastread), allowing constant-space automatic message base pruning without full-base repacking pauses.
  3. **QWK Offline Mail Packets (Mark "Sparky" Herring, 1987):** Compressed ZIP archive containing `CONTROL.DAT` (BBS metadata + conference number/name directory), `MESSAGES.DAT` (concatenated fixed 128-byte logical records starting with a 128-byte ASCII header block per message and 0xE3 line terminators), and `NNN.NDX` conference index files (4-byte Microsoft Binary Format float record offsets). Users read offline in readers like Blue Wave/SLMR and uploaded a `.REP` packet containing only new replies.
- **What ID should steal:**
  - **Header/body separation + per-reader watermarks (JAM):** Separating small indexed graph headers (`.JHR`/`.JDX`) from content-addressed blob bodies (`.JDT`) directly aligns with ID's graph-plus-blob split (`IDEA-0450`) and per-user read-position watermarks for `phpbb`/chat/stream views.
  - **Self-contained offline sync bundles (QWK/.REP):** A single compressed, deterministic sync archive that captures unread threads for offline reading and returns signed reply batches—directly informing ID's `IDBUNDLE` v1 sneakernet format (`#13889` D4) and disconnected mobile/laptop workflows.
  - **Bounded ring-buffer pruning (Squish):** Constant-space retention bounds for ephemeral chat/presence areas on resource-constrained local-first hosts.
- **What ID should avoid:**
  - **CRC-32 unauthenticated threading/user IDs and 128-byte fixed ASCII record padding:** JAM's 32-bit `UserCRC` collides at scale and proves zero authorship; QWK's fixed 25-char fields and MBF float offsets broke internationalization and long handles. ID's BLAKE3/Ed25519 signed records (`IDEA-0017`) prevent collisions and forgery.
- **Authoritative citations:**
  - Synchronet Technical Reference, _JAM Message Base Format_ (verified HTTP 200): https://wiki.synchro.net/ref:jam
  - Synchronet Technical Reference, _Squish Message Base Format_ (verified HTTP 200): https://wiki.synchro.net/ref:squish
  - Patrick Y. Lee (1992), _The QWK Mail Packet File Layout_ (verified HTTP 200, 38,941 bytes fetched): http://www.textfiles.com/programming/qwk.txt and https://wiki.synchro.net/ref:qwk

#### C. FidoNet (Store-and-Forward FTN, Echomail, Nodelist Governance)

- **What it did:** Connected ~40,000+ volunteer-run personal-computer BBSes worldwide across ordinary voice phone lines (1984–1990s) into a resilient store-and-forward network supporting both routed private mail (**Netmail**) and globally replicated topical conferences (**Echomail**)—with zero central corporate servers.
- **Concrete mechanism:**
  1. **4D Hierarchical Addressing (`Zone:Net/Node.Point`):** e.g., `1:104/422.7` (Zone 1 = North America, Net 104 = Denver region, Node 422 = individual BBS, Point 7 = sub-user polling that BBS).
  2. **`FTS-0001` Type-2 Wire Packet:** A 58-byte binary Packet Header (`origNode`, `destNode`, timestamp, `pktVersion = 2`, `origNet`, `destNet`, `prodCode`, `password`, optional `origZone`/`destZone`/`origPoint`/`destPoint` in Type-2+) followed by null-terminated Packed Messages. Nodes dialed hubs during **Zone Mail Hour (ZMH)** using error-correcting transfer protocols (FTS-0001 / EMSI / BinkleyTerm / BinkP later over TCP).
  3. **Echomail Flood Routing & Loop Prevention:** Each echomail post carried `AREA:<tag>`, a globally unique `^AMSGID: <addr> <serial>` kludge line, `SEEN-BY:` lines listing every `net/node` already sent the message (suppressing redundant transmission to neighboring nodes), and `^APATH:` recording the hop trail for loop detection and routing diagnostics.
  4. **Nodelist Governance:** A weekly plain-text CSV-like `NODELIST.NNN` (distributed as compact `NODEDIFF` patches) mapped every `Zone:Net/Node` to a phone number, modem capabilities, and sysop name. Governance was strictly hierarchical (Policy4): Zone Coordinators (ZC) → Regional Coordinators (RC) → Network Coordinators (NC) → Hubs → Nodes; "annoying behavior" or failing ZMH compliance resulted in **excommunication** (removal from the nodelist).
- **What ID should steal:**
  - **`MSGID` + `SEEN-BY` + `PATH` store-and-forward deduplication and loop detection:** Directly maps onto ID's member-relay chain (`pkgs/id/crates/id-sync/src/relay_gate.rs`, `#9145` relay duplicate/loop handling) and offline sneakernet/asymmetric-carrier propagation where peers cannot assume always-online direct TCP/QUIC links.
  - **Delta-distributed directory snapshots (`NODEDIFF`):** Compact diff updates for federated discovery registries (`IDEA-0040`; historical `#10712` closed `COMPLETED` `2026-12-02` along with child slices `#18465`–`#18469`, leaving `#6277` open) so low-bandwidth or intermittent peers stay synchronized without re-downloading full global indices.
  - **Zero-central-infrastructure federation:** Every sysop ran the same software stack on commodity hardware; hubs were merely voluntary routing aggregators, never protocol-mandated choke points.
- **What ID should avoid:**
  - **Single global hierarchical Nodelist governance (Policy4):** Centralized ZC/RC excommunication triggered bitter "FidoNet politics" and permanent forks (AlterNet, RBBSNet). ID's **local petname overrides + user-chosen upstream opinions** (`IDEA-0009`, `IDEA-0146`) avoid a single global kill-switch.
  - **Unauthenticated `SEEN-BY`/plain-text packet passwords:** Spoofed echomail and routing forgery were trivial; ID signs hop records and origin events cryptographically (`relay_gate.rs`, `IDEA-0017`).
- **Authoritative citations:**
  - Randy Bush (1995), _FTS-0001.016: A Basic FidoNet Technical Standard_ (FTSC, verified HTTP 200, 64,427 bytes fetched): http://ftsc.org/docs/fts-0001.016

---

### 1.2 Timesharing Systems and Social Norms: Community Memory & PLATO

#### A. Community Memory (Berkeley, 1973–1975; Revived 1984–1992)

- **What it did:** Placed public computer terminals in ordinary physical gathering spaces—most famously Leopold's Records in Berkeley, California—allowing anyone off the street to read and post classifieds, musical collaborator requests, housing offers, poetry, and community announcements on a shared computerized bulletin board.
- **Concrete mechanism:** An SDS 940 timeshared mainframe in San Francisco (Resource One) connected via leased phone lines and 110/300-baud modems to Teletype Model 33 (and later Hazeltine CRT) terminals. Software (written in MIRS/FORTRAN-derived custom indexing code by Efrem Lipkin, Ken Colstad, Lee Felsenstein, and Jude Milhon) exposed just two core verbs: **`ADD`** (store a free-text item tagged with arbitrary user-chosen keywords) and **`FIND`** (boolean `AND`/`OR`/`NOT` query over the inverted keyword index). There were no user accounts, no pre-moderation, and no central taxonomy—folksonomy keywords emerged organically.
- **What ID should steal:**
  - **Zero-friction public commons + folksonomy tagging:** Two-verb simplicity (`ADD` / `FIND`) over user-defined keywords proved non-technical people immediately grasp tagged graph search—validating ID's atomic-triple tag claims (`#1793`) and default-view unified stream + explorer.
  - **Public-kiosk / zero-signup guest entry:** Supporting read-only or bounded-guest participation (`WorldScopes::GUEST` in `pkgs/id/crates/id-caps/src/world_scopes.rs:44`) without forcing corporate identity registration.
- **What ID should avoid:**
  - **Unscoped, unattributed mutable commons without spam/rate budgets:** Even in 1973 Berkeley, joke postings and keyword pollution required human "information aides" beside the terminal; at internet scale, anonymous unbudgeted writes invite immediate flood abuse (`IDEA-0091`, `IDEA-0097`).
- **Authoritative citations:**
  - Computer History Museum, _Community Memory: Precedents in Social Media and Movements_ (verified HTTP 200): https://computerhistory.org/blog/community-memory-precedents-in-social-media-and-movements/
  - Ken Colstad & Efrem Lipkin (1975), "Community Memory: A Public Information Network," _ACM SIGCAS Computers and Society_, 6(4):6–7 `[Bibliographic reference; full text not fetched on VM]`.

#### B. PLATO (University of Illinois / CDC Cyber, 1960–1980s)

- **What it did:** Built originally for computer-assisted instruction, PLATO accidentally birthed modern online social computing: threaded message boards (**Notesfiles**, 1973), real-time multi-user split-screen chat (**Talkomatic**, 1973), instant messaging (**Term-talk**), online screen-sharing, and the first networked multiplayer graphical games (_Empire_ 1973, _Spasim_ 1974 3D space battle, _dnd_ 1975 persistent dungeon with the first boss monster, and _Avatar_ 1979 shared-world 3D RPG).
- **Concrete mechanism:**
  1. **Hardware/Presentation:** CDC 6500 / Cyber mainframes driving custom **512×512 monochrome orange plasma display panels** with hardware character generators (including downloadable custom 8×16 bitmap character sets—an early custom tileset/glyph primitive!), vector line drawing, and infrared touch panels, all over narrow 1200-bps links via compact vector/glyph opcodes.
  2. **TUTOR Authoring Language:** Unified authoring language combining graphics, touch/key input, answer-judging, and multi-user shared memory (**`common`** blocks in Extended Core Storage, ECS—ironically the same acronym as modern Entity-Component-System, though on PLATO it meant fast shared mainframe RAM!).
  3. **Notesfiles & Talkomatic:** Notesfiles (David Woolley, 1973) stored structured numbered base notes with appended dated responses and per-user read-date pointers (the ancestor of Lotus Notes, Usenet, and web forums). Talkomatic (Doug Brown & David Woolley, 1973) partitioned the 512×512 screen into up to 5 horizontal live panes—every single keystroke typed by any participant appeared instantaneously in their pane via shared ECS memory polling (character-by-character presence rather than line-buffered chat).
  4. **Social norms & "lessons" governance:** PLATO pioneered real-name/signon identity (`name/group`), system-operator ("sysstaff") policing of game-playing during prime instructional hours (causing games to hide behind benign lesson names or run late at night), and the discovery that user-authored social tools immediately outgrew the institution's original purpose.
- **What ID should steal:**
  - **Custom downloadable glyph/charset primitives over narrow links:** PLATO rendered rich 2D/3D worlds (_Avatar_, _Empire_) at 1200 bps by shipping compact custom bitmap character sets + vector primitives rather than raw framebuffers—directly validating ID's Kitty/Sixel/halfblock/custom-tileset presentation ladder (`IDEA-0267`, Track F user sprites) and bandwidth efficiency at scale.
  - **Real-time presence & split-screen multi-pane layouts:** Talkomatic's per-user live panes and Term-talk's inline interrupts demonstrate how low-latency shared presence transforms text surfaces (`id-layout` + `lounge` + `irc`).
  - **Unified authoring environment where users become authors:** Students using PLATO lessons routinely learned TUTOR and built games/tools on the exact same system.
- **What ID should avoid:**
  - **Single central mainframe timesharing bottleneck & prime-time compute rationing:** Because all computation and shared ECS memory lived on one CDC mainframe, popular games starved instructional workloads and triggered institutional crackdowns. ID's local-first P2P execution + per-account/per-world fuel budgets (`IDEA-0046`, `IDEA-0097`) prevent one world from starving another.
- **Authoritative citations:**
  - CYBER1 PLATO Preservation System (verified HTTP 200): https://cyber1.org/
  - University of Illinois Archives (PLATO / CERL records, verified HTTP 200): https://archives.library.illinois.edu/
  - Brian Dear (2017), _The Friendly Orange Glow: The Untold Story of the PLATO System and the Dawn of Cyberculture_, Pantheon Books; David R. Woolley (1994), _PLATO: The Emergence of Online Community_ `[Bibliographic reference; full text not fetched on VM]`.

---

### 1.3 MUDs and MOOs: LambdaMOO and MUSH/MUCK Variants

#### A. LambdaMOO (Pavel Curtis, Xerox PARC, 1990–present)

_(Builds on and mechanically deepens `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` §B1 and `pkgs/id/book/research/design-review.md` L285.)_

- **What it did:** Combined a persistent multi-user text virtual world with an embedded, live, object-oriented programming language (`MOOcode`) so any authorized resident could create rooms, objects, tools, games, and social mechanics inside the running database—and became the canonical laboratory for online constitutional governance.
- **Concrete mechanism:**
  1. **Prototype-based object model & single inheritance:** Every entity is an integer-numbered object (`#0` System Object, `#1` Root Class, `#2` Wizard, etc.) stored in a single in-memory database periodically checkpointed to disk. Objects own **properties** (data slots with `r`/`w`/`c` read/write/chown permission bits) and **verbs** (executable methods with `r`/`w`/`x`/`d` read/write/executable/debug bits plus command-parser templates like `give any to this`). Inheritance is dynamic single-parent prototyping via `chparent(obj, new_parent)` gated by the parent's `f` (**fertile**) flag.
  2. **Permissions & stack-inspection security trap:** Each executing verb runs with the permissions of its _owner_ (setuid-like!). Inside a verb, `player` is the initiating user, `caller` is the invoking object, and **`caller_perms()`** returns the owner of the calling verb; wizard-owned verbs (`#2.wizard == 1`) bypass all checks unless they explicitly drop privilege with **`set_task_perms(caller_perms())`**. Missing a single `caller_perms()` check on an `x`-bit utility verb creates an instant **confused-deputy / privilege-escalation exploit** (the exact same structural defect that later killed Java's `SecurityManager`!).
  3. **Task metering & byte quotas:** Every MOO task is metered in discrete **ticks** (e.g., 30,000–60,000 ticks for foreground tasks, fewer for forked background tasks) and **seconds** (5s foreground / 3s background) enforced directly by the C server VM; hitting zero raises `E_QUOTA` / kills the task without crashing the world. Object creation is bounded by per-player object-count or byte-based quotas (`$quota_utils`).
  4. **Feature objects (`@addfeature`):** Players dynamically attach command-providing objects to their own character, injecting new verbs into command dispatch without mutating the core player class (cited in ID `design-review.md` L285 as the direct precedent for `#12640` / `IDEA-0330` `pkgs/id/crates/id-caps/src/library_attach.rs`).
  5. **Governance (Wizard → ARB & Petitions/Ballots):** Following Pavel Curtis's 1992 sociological study (_Mudding_) and the 1993 "Mr. Bungle" voodoo-doll virtual assault incident, the wizards issued the _"LambdaMOO Takes a New Direction"_ memo—transferring social policy to a binding player **petition/ballot** system and architectural/quota review to the **Architecture Review Board (ARB)**, reserving wizard power strictly for server operations and emergencies.
- **What ID should steal:**
  - **Feature-object verb attachment with explicit namespace collision refusal:** Already adopted in ID's `library_attach.rs` (`IDEA-0330`)—preserve explicit tick-boundary activation and no silent verb shadowing.
  - **Engine-enforced per-task tick & byte quotas:** Deterministic fuel/memory metering (`IDEA-0046`, `IDEA-0145`, `id-worlds/src/guest_burn.rs`) kills runaway guest code automatically with zero admin intervention.
  - **Pre-designed governance escalation paths:** Separate technical host-operator powers from world-community moderation/charter rules (`IDEA-0414`) _before_ a constitutional crisis hits.
- **What ID should avoid:**
  - **Setuid verb ownership + `caller_perms()` stack inspection:** Ambient wizard bits and manual `set_task_perms()` checks are an endless source of confused-deputy bugs. ID's explicit passed-in capabilities (`id-caps`) and compile-time ceilings eliminate ambient authority structurally.
  - **Monolithic single-process in-RAM database with fork-checkpoint pauses:** LambdaMOO's whole-world single-process memory model hits hard RAM and checkpoint-latency walls (`fork()` copy-on-write storms) far below ID's TB-scale heavy-use target.
- **Authoritative citations:**
  - Pavel Curtis, _LambdaMOO Programmer's Manual_ (verified HTTP 200, 264,431 bytes fetched): https://www.hayseed.net/MOO/manuals/ProgrammersManual.html
  - LambdaMOO C server source repository (verified via `gh api`): https://github.com/wrog/lambdamoo
  - Pavel Curtis (1992), "Mudding: Social Phenomena in Text-Based Virtual Realities," _Proceedings of DIAC '92_ / Xerox PARC CSL-92-4; Pavel Curtis & David A. Nichols (1993), "MUDs Grow Up: Social Virtual Reality in the Real World," Xerox PARC `[Bibliographic reference; full text not fetched on VM]`.

#### B. MUSH and MUCK Variants (PennMUSH & TinyMUCK / Fuzzball MUCK)

- **What it did:** Diverged from LambdaMOO's imperative OOP model into two complementary user-programmable MUD traditions: **PennMUSH** (roleplay/social building with inline functional "softcode" and expressive declarative locks) and **TinyMUCK / Fuzzball MUCK** (high-performance stack-based user scripting via **MUF** and inline **MPI** templates).
- **Concrete mechanism:**
  1. **PennMUSH Softcode & `@lock` Boolean Expressions:** Every object carries arbitrary named **attributes** with per-attribute flags (`no_command`, `wizard`, `locked`, `visual`, `private`) evaluated via a bracketed functional expression language (`[u(me/fn, arg)]`, `iter()`, `switch()`). Crucially, PennMUSH generalized access control into **typed `@lock/<type>` expressions** (`Basic`, `Enter`, `Use`, `Give`, `Zone`, `Mail`, `Page`, `Speech`) accepting a rich boolean DSL combining `&` (AND), `|` (OR), `!` (NOT), `=obj` (exact match), `+obj` (carrying), `$obj` (owned by), `@obj` (indirect lock delegation), and **`attr:wildcard` / `eval` locks** (evaluating a pure predicate attribute to decide admission!). PennMUSH also decomposed monolithic wizardhood into granular **`@power`** flags (`See_All`, `Tel_Anything`, `Boot`, `Quota`, `Functions`) and introduced **Zones** (`@chzone`) for delegated multi-builder sub-regions.
  2. **TinyMUCK / Fuzzball MUCK (MUF & MPI):** **MUF (Multi-User Forth)** compiles user scripts into a fast Forth-like stack-machine bytecode VM with strict **Mucker privilege levels (`M1`–`M3`)**: `M1` (Apprentice: read-only local formatting/output), `M2` (Journeyman: manipulate objects owned by the programmer or current room), `M3` (Master: cross-room messaging, DB queries, background processes), and `W` (Wizard: unrestricted), plus **Setuid (`S`)** / **Link_OK (`L`)** bits, environment-room inheritance (commands bubble up the room containment hierarchy like HyperCard!), and per-process instruction-slice preemption. **MPI (Message Parsing Interpreter)** provided a lighter, safe, loop-bounded inline macro language (`{if:...}`, `{list:...}`) for non-programmers.
- **What ID should steal:**
  - **PennMUSH's declarative typed `@lock` boolean algebra:** Directly informs ID's capability-requirement expression language (`IDEA-0446`: `all-of`/`any-of`/`not` predicates) AND world/parcel admission locks (`#6015`)—allowing world builders to write auditable, side-effect-free entry/use/speech rules without arbitrary imperative scripts.
  - **PennMUSH `@power` decomposition & Zones:** Never bundle all admin rights into one superuser bit; split moderation, building, quota, and delegation scopes cleanly (extending `WorldScopes` in `pkgs/id/crates/id-caps/src/world_scopes.rs:25-39`).
  - **Fuzzball's tiered scripting ladder (MPI → M1 → M2 → M3):** Aligns with ID's progressive purity levels (`IDEA-0451`) and authoring gradient: non-programmers get bounded declarative templates; advanced authors opt into progressively higher declared capability tiers.
- **What ID should avoid:**
  - **Dynamic string-injection softcode (`eval` / bracket parsing):** PennMUSH softcode mixed code and untrusted user strings in one evaluation pass, creating chronic injection bugs (`[]` evaluation exploits). Roc's static types and AST/structured data eliminate string-eval injection.
  - **Implicit `M3`/`S` setuid escalation in MUF:** Like LambdaMOO's `x`-bit verbs, careless `S`-bit MUF programs leaked owner authority to callers.
- **Authoritative citations:**
  - PennMUSH source & help corpus (`game/txt/hlp/pennlock.hlp`, `penncode.hlp`, `pennflag.hlp`, verified via `gh api`): https://github.com/pennmush/pennmush
  - Fuzzball MUCK source & documentation (`docs/mufman.html`, `docs/muf-tutorial`, `docs/mpi-intro`, verified via `gh api`): https://github.com/fuzzball-muck/fuzzball

---

### 1.4 Early Graphical Worlds: Lucasfilm's Habitat & Club Caribe

#### A. Lucasfilm's Habitat (Chip Morningstar & F. Randall Farmer, 1985–1988)

- **What it did:** The first large-scale multi-user graphical virtual environment, hosting thousands of simultaneous **Avatars** across ~20,000 interconnected regions with customizable appearances (interchangeable heads, bodies, gestures), portable objects (vending machines, ATMs, teleport booths, weapons, newspapers, turf/apartments), and an in-world economy—running on home **Commodore 64** computers over **300–1200 baud** dial-up modems on QuantumLink.
- **Concrete mechanism:**
  1. **Thin-wire / thick-client object protocol:** The C64 (64 KB RAM, 1 MHz 6510 CPU) loaded graphical object classes, sprite art, and local animation/rendering routines from **local floppy disks** (later dynamically cacheable). The central **Stratus fault-tolerant mainframe** held the authoritative object database and region simulation, sending tiny asynchronous **object-oriented state-delta messages** (often just a few bytes: `object_id`, `verb_opcode`, `args`) over 300-baud packet-switched X.25/QuantumLink links.
  2. **Strict client-rendering vs server-authority split:** Because the C64 client ran completely untrusted user hardware, the server validated every state transition (`GET`, `PUT`, `DO`, `TALK`, `GO`, `ATTACK`) against region containment and ownership—never trusting client-asserted inventory or currency mutations.
  3. **Emergent society & economic bugs:** Morningstar & Farmer famously documented that central top-down planning failed catastrophically: (a) a pricing typo allowed players to buy dolls at one vending machine for 75 tokens and pawn them at another for 100 tokens, triggering overnight hyperinflation; (b) players used guns to mug/kill avatars in public squares (losing carried items, teleporting back to turf), sparking fierce community debates over pacifism vs law enforcement, leading to player-elected sheriffs, courts, and a self-organized religion (_The Order of the Holy Walnut_).
- **What ID should steal:**
  - **Semantic object-delta protocol over narrow links:** Shipping compact semantic state/action deltas while letting heterogeneous clients render locally using cached assets is the exact architectural principle behind ID's `WorldSurface::Semantic`, content-addressed blob caches (`iroh-blobs`), and multi-transport parity (from 1200-bps-class terminal/Gemini/Gopher up to 120 fps Kitty/WebGL).
  - **"Infrastructure for agency, not pre-scripted theme parks":** Give world authors composable primitives (objects, containers, permissions, communication, governance libraries) and expect players to invent institutions the designers never imagined.
  - **Economic invariant auditing before launch:** Automated invariant checks (no arbitrage loops, explicit mint/sink accounting) directly reinforce ID's `research-economy.md` & `IDEA-0045` offer safety.
- **What ID should avoid:**
  - **Monolithic centralized Stratus mainframe lock-in:** Habitat's backend could not be self-hosted by players; when QuantumLink pivoted, the world vanished (until NeoHabitat resurrected the protocol decades later).
  - **Shipping unmodifiable client class definitions on static media:** Hardcoding object class behaviors into client floppy images prevented rapid world-side extension without client re-releases. ID ships verified sandboxed Roc/WASM world logic dynamically over content hashes.
- **Authoritative citations:**
  - Chip Morningstar & F. Randall Farmer (1990), _The Lessons of Lucasfilm's Habitat_, in M. Benedikt (ed.), _Cyberspace: First Steps_, MIT Press, 1991 (authoritative full text verified HTTP 200, 70,204 bytes fetched): https://www.fudco.com/chip/lessons.html
  - NeoHabitat open-source server & protocol preservation repository (verified via `gh api`): https://github.com/frandallfarmer/neohabitat

#### B. Club Caribe (QuantumLink / AOL, 1988–1991+)

- **What it did:** Commercialized Habitat's engine for QuantumLink's mainstream C64 subscriber base, shrinking the sprawling 20,000-region prototype into a tighter, curated tropical island resort focused on social hangouts, community events, parlor games, and subscriber retention, running continuously in production for over two years (and inspiring Fujitsu's Japanese _Habitat_ / _WorldsAway_).
- **Concrete mechanism:** Reused Habitat's exact C64-floppy + Stratus-mainframe asynchronous object-message architecture, but tightened **operational density and moderation**: fewer regions raised encounter density (solving the "empty world" problem), simplified item complexity reduced mainframe state overhead per concurrent user, and QuantumLink introduced trained **community Guides/Hosts** with bounded in-world moderation powers (muting, teleporting, event hosting) rather than relying solely on developers.
- **What ID should steal:**
  - **Intentional social density & curated entry hubs:** ID's Default View (`id-default-home` with live global stream, recent/recommended worlds, and active sessions) solves the cold-start empty-world problem that killed oversized virtual worlds.
  - **Delegated community-host roles:** Separating non-developer event-host / moderator roles (`WorldScopes::MODERATOR`, `IDEA-0247`) from system-level host operators makes long-lived worlds operationally sustainable.
- **What ID should avoid:**
  - **Stripping user extensibility purely to ease live-ops:** Club Caribe achieved operational stability partly by locking down user-authored objects and complex economies, capping its long-term creative ceiling compared to LambdaMOO or Second Life.
- **Authoritative citations:**
  - Chip Morningstar & F. Randall Farmer (1990), _The Lessons of Lucasfilm's Habitat_ — notes on Club Caribe's 2-year QuantumLink operation (verified HTTP 200): https://www.fudco.com/chip/lessons.html
  - NeoHabitat documentation / historical archive (verified via `gh api`): https://github.com/frandallfarmer/neohabitat

---

### 1.5 First MMOs (Architectural Mechanics): Meridian 59, Ultima Online, EverQuest

#### A. Meridian 59 (Archetype Interactive / 3DO, 1996)

- **What it did:** Widely recognized as the first commercial 3D/2.5D graphical MMORPG on the open internet (1996, open-sourced in 2012), supporting hundreds of concurrent players per server with real-time combat, guilds, player-elected justicars, and persistent room-based worlds.
- **Concrete mechanism:**
  1. **Blakserv + Blakod VM:** The C server (`blakserv/`) embeds a custom object-oriented, message-passing bytecode VM (**Blakod**) with automatic garbage collection, persistent serialized object snapshots, and timer-driven events. Every monster, spell, item, and room is a live Blakod object; game logic can be hot-patched without rewriting the C network loop.
  2. **Room-based spatial interest partitioning:** World geometry consists of discrete 2.5D BSP rooms (`.roo` files). Visibility and state broadcast are naturally scoped to the player's current room—eliminating expensive global distance checks and cross-border spatial handoffs while keeping wire updates compact enough for 14.4–28.8 kbps dial-up modems.
- **What ID should steal:**
  - **Clean engine/logic separation with deterministic timer-driven bytecode:** `blakserv` (Rust host runtime) vs `Blakod` (sandboxed Roc/WASM world guest) is the exact split ID's `id-worlds` + Plaza/Web ABI implements, enabling world hot-updates (`IDEA-0115`, `IDEA-0254`) without restarting the host process.
  - **Room/graph-node scoping as the default interest boundary:** Many ID worlds do not need seamless open-world physics—scoping state updates to discrete rooms/channels/graph neighborhoods yields effortless O(room_size) broadcast cost.
- **What ID should avoid:**
  - **Single-process monolithic world server with mutable heap snapshots:** Blakserv's single-threaded Blakod loop scales only vertically and relies on whole-heap binary saves rather than verifiable signed event journals (`IDEA-0449`).
- **Authoritative citations:**
  - Meridian 59 Official Open-Source Repository (`blakserv/`, `kod/`, verified via `gh api`): https://github.com/Meridian59/Meridian59

#### B. Ultima Online (Origin Systems, 1997)

- **What it did:** Scaled graphical MMOs to >100,000 subscribers with an open, seamless fantasy world featuring skill-based crafting, player-run towns, unrestricted PvP (initially), an ambitious simulated wildlife ecology, and **persistent player-built housing** placed directly on the shared world map.
- **Concrete mechanism:**
  1. **Shard + Multi-Region Server Architecture:** Because a single server cluster could not handle global player concurrency, Origin cloned the entire world into independent parallel **Shards** (in-fiction justified as shattered crystal shards of Sosaria). Within each shard, the continuous world map was partitioned across multiple **area/region servers** passing player state and authority across invisible spatial borders, backed by a periodic world-save serialization loop (famously freezing the shard briefly during global world-save writes).
  2. **Virtual Ecology Simulation Failure:** Origin implemented a cellular resource grid tracking grass, trees, ore, herbivores, and carnivores (herbivores eat grass, carnivores hunt herbivores, creatures migrate when local resources deplete). As Raph Koster documented in his 2006 postmortem, players killed every herbivore and carnivore on sight far faster than the simulated reproduction rate, collapsing the entire trophic web within hours of beta launch—and players didn't even notice the sophisticated ecology existed, forcing replacement with simple bounded spawners.
  3. **Persistent Player Housing & Accidental Leases:** Players could place permanent deeds (houses/castles) on finite open terrain. Because map space was bounded and accounts churned, abandoned houses permanently locked prime real estate—creating real-money housing speculation and forcing Origin to add **house decay timers** ("In Danger of Collapsing" / IDOC unless refreshed by opening the door or paying upkeep)—an ad-hoc rediscovery of **Jini distributed leasing**!
- **What ID should steal:**
  - **Explicit decay/refresh leases for scarce world state:** Any finite shared resource (land parcels, active room claims, hub storage pins, namespace handles) MUST carry an explicit refreshable lease (`§4.6`) rather than eternal squat rights.
  - **Bounded, adversarial-tested simulation loops:** Never rely on fragile emergent equilibrium simulations without stress-testing against worst-case player extraction rates (`#5685` adversarial benchmarks).
  - **Shard-as-independent-world honesty:** When a world genuinely exceeds single-authority capacity, explicit sibling shards (`IDEA-0034` hot-world sharding ladder) with clear cross-shard boundaries beat silent state corruption.
- **What ID should avoid:**
  - **Global stop-the-world checkpoint pauses:** UO's periodic shard-wide save freezes broke real-time play; ID's append-only signed journals + incremental snapshots (`IDEA-0449`, `id-store/src/session_checkpoint.rs`) avoid global pauses.
  - **Scarce non-renewable map real estate as a platform default:** Reinforces `doc/2026-11-08_design_id6015.md`—per-parcel capability domains should never default to speculative tokenized land.
- **Authoritative citations:**
  - Raph Koster (2006), _UO's resource system_ (verified HTTP 200, 400,472 bytes fetched): https://www.raphkoster.com/2006/06/03/uos-resource-system/
  - Raph Koster, _The Online World Timeline_ (verified HTTP 200): https://www.raphkoster.com/games/the-online-world-timeline/

#### C. EverQuest (Verant Interactive / Sony Online Entertainment, 1999)

- **What it did:** Defined the modern 3D theme-park MMO architecture, supporting ~1,500–3,000 concurrent players per server across dozens of themed zones, establishing raid coordination, persistent character progression, and—starting with _Lost Dungeons of Norrath_ (2003)—**dynamic instancing**.
- **Concrete mechanism:**
  1. **Static Zoning:** Instead of UO's fragile seamless cross-server handoffs, EverQuest partitioned the world into ~100+ discrete **zone server processes** separated by explicit **zone lines** (loading screens). Crossing a zone line serialized the character record to the central DB / world router and transferred the client TCP/UDP session cleanly to the target zone process—eliminating cross-border entity synchronization bugs at the cost of immersion breaks.
  2. **Spatial Interest Management:** Within a busy zone (e.g., East Commonlands trade hub), the zone server filtered position, animation, and combat delta packets by Euclidean distance radius and update-rate priority (nearby moving entities sent frequently; distant static entities culled or sent at low Hz), keeping client bandwidth bounded under O(local_density) rather than O(zone_population²).
  3. **Instancing Evolution:** Static public zones suffered severe **content contention** (hundreds of players camping one boss spawn or dungeon wing). Dynamic instancing spun up ephemeral, private copies of a zone template bound to a specific party/raid capability—scaling dungeon capacity linearly with player count while reserving shared social hubs for public static zones.
  4. **Persistence Tradeoff:** EverQuest persisted character inventory, stats, and bank vaults in a central relational database, but disallowed persistent player-built architecture in the world—avoiding UO's housing sprawl and server state explosion completely.
- **What ID should steal:**
  - **Hybrid Public-Hub + Ephemeral-Instance Topology:** Public social plazas/lobbies (ID's Default View, shared lounges, public zones) paired with cheap, capability-gated **ephemeral world instances** (a private poker table, a raid dungeon, a collaborative scratch room) that garbage-collect cleanly when their session lease expires.
  - **Distance/Interest-Set Delta Culling:** Mandatory for Track D's ECS performance architecture (`IDEA-0457`) when hundreds to thousands of users inhabit one world.
  - **Explicit Zone-Transfer Protocol:** Clean serialization + capability handoff across sibling shard-worlds (`IDEA-0034`) rather than brittle invisible cross-server physics seams.
- **What ID should avoid:**
  - **Hard-locking worlds to zero player-built persistence:** While avoiding housing sprawl eased EQ's ops, removing player creation stripped away the UGC/world-authoring vitality that made LambdaMOO, Second Life, and Minecraft enduring platforms.
- **Authoritative citations:**
  - EQEmu Open-Source EverQuest Server Architecture (zone/world/UCS/shared-memory split, verified via `gh api`): https://github.com/EQEmu/EQEmu
  - T. L. Taylor (2006), _Play Between Worlds: Exploring Online Game Culture_, MIT Press `[Bibliographic reference; full text not fetched on VM]`.

---

## 2. Previous Social Games and Platforms

_(This section extends `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` by diving into concrete runtime, protocol, memory, and capability mechanics—plus covering Minecraft, Garry's Mod, and VRChat which `#5988` did not survey—and explicitly analyzing **what made each app/world model succeed or fail** and **what users built that designers never anticipated**.)_

### 2.1 Second Life (Linden Lab, 2003–present)

- **What it did:** Built a continuous 3D user-authored virtual grid where residents create nearly all geometry ("prims" and meshes), textures, animations, wearables, and interactive behaviors in-world, trading them in a real-money-convertible economy (Linden Dollars) across tens of thousands of interconnected 256×256 m regions.
- **Concrete mechanism:**
  1. **Sim-Grid & UUID Asset Store:** Each **simulator process** owns one 256×256 m region (with a strict ~15,000–30,000 prim/land-impact budget and 45 Hz simulation frame budget). Crossing a region border executes an explicit live state transfer (avatar + attached scripts + velocity vector) between neighboring sim servers (notoriously prone to dropped attachments/stuttering under load). All immutable textures, sounds, scripts, and meshes live in a central content store addressed by 128-bit UUIDs.
  2. **Content Economy Permission Matrix:** Every inventory item carries 3-bit masks (`Copy`, `Modify`, `Transfer`) across Base, Owner, Group, Everyone, and **Next-Owner** slots—creating a programmable licensing UX, though bypassed by malicious clients ("CopyBot", 2006) because anything rendered to the viewer's GPU/memory is copyable.
  3. **LSL (Linden Scripting Language) & Concrete Capability/Permission Mistakes** _(verified directly against Linden Lab's `secondlife/lsl-definitions/lsl_definitions.yaml`)_:
     - **Single-agent permission slot + silent auto-grants (`llRequestPermissions`, `func-id: 136`):** A script holds permissions for at most _one_ avatar UUID at a time via a flat integer bitmask (`ScriptPermission`). Calling `llRequestPermissions(agent, mask)` overwrites any previous holder; worse, sitting on an object or attaching a wearable **silently auto-grants** `PERMISSION_TAKE_CONTROLS (0x00004)` and `PERMISSION_TRIGGER_ANIMATION (0x00010)` without prompting, enabling griefing "trap chairs" and forced animations.
     - **Unbounded lifetime debit (`PERMISSION_DEBIT = 0x00002`):** Once a user clicks "Allow" on a debit dialog, the script can call `llGiveMoney` / `llTransferLindenDollars` for **any amount, any number of times, forever** (no per-call ceiling, no total budget cap, no expiry lease)—causing an epidemic of fake-tip-jar / fake-vendor scams that drained accounts completely.
     - **Ambient broadcast channels (`llListen` + `llMessageLinked`):** `llListen(integer channel, ...)` binds to a global 32-bit signed integer namespace (`-2147483648..2147483647`). Scripts routinely tried to secure object-to-object RPC by picking "secret" negative channel numbers—an ambient global namespace vulnerable to trivial eavesdropping and forged commands. Similarly, `llMessageLinked` broadcasts across prim link-sets with no unforgeable sender capability.
     - **Unsolicited inventory spam (`llGiveInventory`, `func-id: 150`) & Grey-Goo self-replication (`llRezObject`):** Any script could push inventory objects to any avatar UUID without consent; worse, an object containing a copy of itself calling `llRezObject` in a loop spawned exponential self-replicating "grey goo" swarms that crashed whole regions until Linden Lab bolted on throttle fences and parcel object-return tools.
     - **Late mitigations:** Linden Lab eventually introduced **Experiences** (persistent, revocable, world-scoped capability grants so users opt in once per experience rather than suffering modal permission fatigue) and is now introducing **SLua** (`slua_definitions.yaml`, based on Roblox's Luau!) to escape LSL's 64 KB Mono script heap ceiling and lack of real data structures.
- **Why it succeeded / failed:** Succeeded brilliantly as a creator economy because in-world live building + per-asset Copy/Modify/Transfer licensing let non-engineers build entire businesses; failed to achieve mainstream web-scale stability because region-border physics handoffs didn't scale to crowded events (>100 avatars crashed a sim), LSL's ambient/unbounded permission model invited endemic griefing/scams, and centralized server hosting made land rent expensive.
- **What users built that designers never anticipated:** Full virtual investment banks and stock exchanges (leading to the 2007 Ginko Financial collapse and Linden Lab's banking ban), live touring musicians and DJ venues, Machinima film studios, massive BDSM/roleplay and furry avatar-rigging industries, virtual university campuses, and self-replicating "grey goo" griefing weapons.
- **What ID should steal:**
  - **Experiences-style world-scoped revocable capability grants** (mapped onto ID's remembered grants `#14050` + Jini leases §4.6) and **per-asset license metadata** (`#5977`/`#5985`) with explicit honesty about the CopyBot rendered-data ceiling.
  - **Per-parcel capability domains** without Linden Lab's centralized rent landlord (`doc/2026-11-08_design_id6015.md`).
- **What ID should avoid:**
  - **Unbounded, non-expiring financial/mutation permissions (`PERMISSION_DEBIT`):** Every economic/destructive capability MUST carry an explicit amount ceiling, expiry lease, and per-operation receipt (`IDEA-0045`, `IDEA-0095`, `research-economy.md`).
  - **Ambient integer IPC channels (`llListen`) and unthrottled self-replication (`llRezObject`):** Replace global channel integers with unforgeable capability handles (`id-caps`) and enforce per-account/per-world entity & memory quotas (`IDEA-0145`, `IDEA-0249`).
- **Authoritative citations:**
  - Linden Lab, _Second Life LSL & SLua Official Definitions_ (`lsl_definitions.yaml` fetched & inspected: `llRequestPermissions` `func-id: 136`, `PERMISSION_DEBIT` `0x00002`, `llGiveInventory` `func-id: 150`, `llListen`, `llRezObject`, verified via `gh api`): https://github.com/secondlife/lsl-definitions
  - OpenSimulator LSL Function Reference (verified HTTP 200): http://opensimulator.org/wiki/LSL_Status/Functions
  - Cross-ref: `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` §A7; `doc/2026-11-08_design_id6015.md`.

---

### 2.2 Roblox (Roblox Corporation, 2006–present)

- **What it did:** Turned user-created multiplayer games into an industrial platform serving tens of millions of daily users across mobile, desktop, console, and VR, where every experience is authored in Roblox Studio and hosted automatically on Roblox's elastic server fleet.
- **Concrete mechanism:**
  1. **Replicated `DataModel` Tree:** Every running experience is a single hierarchical scene/service tree rooted at `game` (`Workspace` for 3D replicated world, `ReplicatedStorage` for shared assets/modules, `ServerScriptService` and `ServerStorage` for server-only code/data, `Players`, `StarterGui`).
  2. **`FilteringEnabled` Client-Trust Catastrophe → Server Authority:** In early Roblox (pre-2014–2018), client-side scripts could directly mutate `Workspace` properties and those changes replicated _upward_ to the server and all other clients. Exploiters injecting local Lua immediately gained arbitrary god-mode, item spawning, and server destruction. Roblox had to undergo a painful multi-year breaking migration making **`FilteringEnabled` mandatory**: client mutations stay strictly local, and all client→server intent must cross explicit **`RemoteEvent`** (one-way async message) or **`RemoteFunction`** (RPC) boundaries where server scripts validate every argument—except physics network ownership of a player's own character (still a perpetual exploit surface requiring server sanity checks).
  3. **Luau Sandboxed VM & `StreamingEnabled`:** Roblox evolved Lua 5.1 into **Luau**—a fast, gradually typed bytecode VM with zero ambient OS/filesystem/FFI access, per-script performance telemetry, and **Parallel Luau (`Actor` model)** isolating mutable state across worker threads. Large worlds use **`StreamingEnabled`** to dynamically stream spatial chunks of `Workspace` to memory-constrained mobile clients within a target radius.
  4. **Service Quotas & Creator Economy:** Persistent `DataStoreService` enforces explicit per-minute request budgets scaling linearly with concurrent players (`60 + numPlayers * 10` style token buckets), preventing abusive write loops. The **Toolbox** enables 1-click insertion of community models/scripts—producing a massive supply-chain attack surface ("backdoored free models" containing hidden `require(assetId)` payloads)—while **DevEx** converts Robux earnings to fiat under strict platform moderation and revenue-share rules.
- **Why it succeeded / failed:** Succeeded by eliminating server ops completely (zero-setup elastic instancing for any creator), cross-device portability from low-end phones to PCs, and a unified `DataModel` + Studio authoring loop; struggled with the painful client-trust rewrite (`FilteringEnabled`), Toolbox supply-chain backdoors, opaque central moderation/revenue-take lock-in, and zero self-hosting/exportability (creators cannot run their game outside Roblox's cloud).
- **What users built that designers never anticipated:** Entire commercial game studios inside Roblox, massive social hangout/roleplay ecosystems (_Brookhaven_, _Adopt Me!_), player-driven trading markets, external professional toolchains (Rojo filesystem sync, Wally package manager, Knit/ProfileService frameworks) working around Studio's closed binary format, and full FPS/RTS/flight-sim engines stretching physics primitives far beyond block-building toys.
- **What ID should steal:**
  - **Mandatory Server/Host Authority over Untrusted Clients from Day One:** Never replicate unvalidated client mutations into authoritative world state; client inputs are typed intent events (`Key`, `Action`, `RemoteEvent` analogs) validated by the host/world guest.
  - **Audience-scaled Token-Bucket Service Quotas (`DataStore` pattern):** Scale persistence and relay rate budgets smoothly with active world population rather than fixed hard ceilings that punish popular worlds.
  - **Spatial Instance Streaming (`StreamingEnabled`):** Essential for heterogeneous clients (mobile/TUI/browser) connecting to massive TB-scale worlds (`IDEA-0457`).
  - **Static Inspection of Imported Libraries:** Prevent Roblox's Toolbox `require(assetId)` backdoor class via ID's `used_caps.rs` static capability scan + `library_gate.rs` + `cap_diff` disclosure (`IDEA-0001`, `#5956`).
- **What ID should avoid:**
  - **Platform lock-in with no self-hosting or source export:** ID's local-first P2P + portable signed `IDBUNDLE`/Roc packages guarantee creators always own and can self-host their worlds (`IDEA-0021`, `IDEA-0455`).
  - **Uninspected dynamic remote code loading (`require(remote_id)`):** All library attachments must be content-addressed, statically scanned, and explicitly approved (`library_attach.rs`, `IDEA-0330`).
- **Authoritative citations:**
  - Roblox Creator Documentation, _Data Model_ (verified HTTP 200): https://create.roblox.com/docs/projects/data-model
  - Roblox Creator Documentation, _Client-Server Runtime_ (verified HTTP 200, 515,498 bytes fetched): https://create.roblox.com/docs/projects/client-server
  - Roblox Creator Documentation, _Instance Streaming_ (verified HTTP 200): https://create.roblox.com/docs/workspace/streaming
  - Luau Language Documentation & Source Repository (verified HTTP 200 / `gh api`): https://luau.org/ and https://github.com/luau-lang/luau

---

### 2.3 Minecraft (Mojang, 2009–present)

- **What it did:** Became the highest-selling sandbox world in history by pairing a brutally simple discrete voxel grid and deterministic cellular/signal rules with self-hosted multiplayer servers, spawning both an unprecedented modding industry and entire computer-science curricula inside the game itself.
- **Concrete mechanism:**
  1. **Chunk & Anvil Region Storage (`.mca`):** Worlds partition into **16×16 horizontal × 384-block vertical chunks** subdivided into 16×16×16 paletted sub-chunk sections stored in Named Binary Tag (**NBT**) trees. Groups of 32×32 chunks pack into single **Anvil `.mca` region files** with an 8 KB header offset table + per-chunk zlib/LZ4 compression. This yields O(1) spatial lookup, cheap circular view-distance interest streaming, and atomic per-chunk dirty saves without locking the whole world.
  2. **Redstone as Emergent Turing-Complete Computation:** A tiny set of local block-update rules—redstone dust (15-block signal attenuation), torches (NOT gate, 1-tick delay), repeaters (diode/delay), comparators (analog subtraction/memory), pistons (moving blocks)—proved **Turing-complete** under deterministic 20 Hz game ticks (`50 ms/tick`). Zero scripting API was needed for computation to emerge inside the shared world!
  3. **Modding & Fragmented Server/Plugin Ecosystems:** Because Mojang never shipped an official cross-client Java mod API, the community reverse-engineered obfuscated bytecode to build **Forge** (heavyweight event-bus + registry loader) and **Fabric** (lightweight ASM/Mixin bytecode injection), while server operators forked the server through **CraftBukkit → Spigot → Paper → Purpur** (with **BungeeCord / Velocity** reverse proxies stitching multiple servers into mega-networks like Hypixel) and **Sponge**—creating notorious version-lock and client-vs-server mod-sync headaches. Mojang later added official JSON/function **Datapacks** and **Resource Packs** (server-pushed textures/models) that run safely without client mod installs.
- **Why it succeeded / failed:** Succeeded because anyone could self-host a server on a home PC, simple deterministic world rules invited limitless creativity (Redstone + building), and visual/gameplay modding thrived despite friction; suffered severely from **ecosystem fragmentation** (Forge vs Fabric vs Bukkit/Paper vs Bedrock C++), lack of safe automatic client mod distribution (forcing mega-servers to fake UIs using chest inventories and server-pushed resource packs!), and single-threaded 20 Hz server tick bottlenecks (only recently addressed by experimental multi-region forks like Folia).
- **What users built that designers never anticipated:** Working 8-bit and 16-bit Redstone CPUs, graphing calculators, Pong, and a playable _Minecraft inside Minecraft_ (Chungus 2); 1:1 scale reconstructions of Earth (_Build The Earth_); giant multi-game arcade networks (_Hypixel_ turning Minecraft into a lobby OS); _2b2t_ decade-long anarchy history and chunk-ban exploit warfare; technical "SciCraft" hyper-optimized automated farms exploiting tick-order quirks; and virtual libraries circumventing state censorship (_The Uncensored Library_).
- **What ID should steal:**
  - **Server-pushed declarative Resource Packs / Datapacks without client binary installs:** ID's architecture—serving pure Roc/WASM world bundles + user-asset blobs automatically on join without users manually installing Forge/Fabric JARs—solves Minecraft's #1 multiplayer friction point!
  - **Region/Chunk-level spatial storage & interest radius:** Partitioning huge worlds into fixed spatial/graph tiles (`Anvil`-style index + content-addressed blob chunks) enables TB-scale worlds with O(view_radius) streaming and fast incremental saves.
  - **Proxy-routed multi-server lobby topologies (Velocity/Hypixel pattern):** Seamless transfer of a player connection across independent backend world processes (`IDEA-0034` sharding + `id-worlds` `serve-proxy` `#14918`).
- **What ID should avoid:**
  - **Bytecode monkey-patching (`Mixin`/ASM) against unstable internals:** Forces every minor platform upgrade to break the entire mod ecosystem. ID's pinned guest ABI profiles (`IDEA-0010`) and stable capability ports (`IDEA-0014`) keep worlds runnable across years.
  - **Single-threaded global world tick with unbounded player-built lag machines:** Redstone/entity lag machines easily drop a 20 Hz Minecraft server to 1 TPS; ID must enforce per-world / per-actor tick fuel budgets (`IDEA-0046`, `id-worlds/src/guest_burn.rs`).
- **Authoritative citations:**
  - Fabric API Repository (verified via `gh api`): https://github.com/FabricMC/fabric-api
  - Minecraft Forge Repository (verified HTTP 200): https://github.com/MinecraftForge/MinecraftForge
  - PrismarineJS `prismarine-chunk` Anvil/NBT Chunk Implementation (verified HTTP 200): https://github.com/PrismarineJS/prismarine-chunk
  - Mojang / Jens Bergensten (2012), _Minecraft Anvil `.mca` Region File Format Specification_ `[Bibliographic reference; minecraft.wiki returned HTTP 403 anti-bot challenge on VM]`.

---

### 2.4 Garry's Mod (Facepunch Studios, 2004/2006–present)

- **What it did:** Turned Valve's Source physics sandbox into an extensible multiplayer game-creation platform where community-run servers compose arbitrary **Gamemodes** and hundreds of **Steam Workshop Addons** dynamically downloaded by joining clients.
- **Concrete mechanism:**
  1. **Three-State Source Lua Sandbox (`Server`, `Client`, `Menu`):** Embeds LuaJIT in three separated states: `SERVER` (authoritative physics/entities), `CLIENT` (rendering/HUD/prediction), and `MENU` (isolated UI). Cross-boundary communication uses explicitly registered **`net`** message strings (`util.AddNetworkString`, `net.Start`/`net.Send`)—preventing direct client→server memory writes, though buggy addon authors routinely forget to authenticate `net.Receive` server handlers (creating classic "net-message backdoor" exploits).
  2. **Virtual Filesystem & Workshop `.gma` Addon Composition:** When joining a server, the client mounts the server's gamemode plus dozens or hundreds of Workshop `.gma` archives into a **single shared virtual filesystem** and **shared global Lua `_G` / `hook.Add` event table**. Addons override game files purely by mount order and hook identifiers.
  3. **Gamemode Inheritance:** New gamemodes subclass `base` or `sandbox` via `DeriveGamemode("sandbox")`, overriding only the hooks they customize.
- **Why it succeeded / failed:** Succeeded because automatic join-time addon/asset download + Source's tactile physics + effortless Lua gamemode derivation created one of the richest indie-genre incubators in PC history; struggled with **addon composition conflicts** (global `_G` and `hook` table collisions between unrelated addons), agonizingly slow join downloads when servers stacked gigabytes of unbudgeted Workshop packs, and server-side RCE/backdoor exploits hidden inside popular Workshop addons (no capability declarations or static scan!).
- **What users built that designers never anticipated:** Entire commercialized game genres—_Trouble in Terrorist Town (TTT)_, _Prop Hunt_, _DarkRP_, _Deathrun_, _Cinema_ (synchronized web-video theaters)—**Wiremod** (an in-game visual/text scripting & Expression 2 CPU/circuit language letting players build autonomous drones, holograms, and full games inside GMod!), **PAC3** (in-world procedural avatar rigging), and a decades-long Machinima culture.
- **What ID should steal:**
  - **Join-time automatic asset/code fetching with explicit budgets:** Seamless join without manual installs, _paired_ with VRChat-style pre-download size/capability budgets so a server cannot force a 4 GB download unexpectedly.
  - **Gamemode derivation / pure core reuse:** Forking and specializing an existing world template (`IDEA-0043` share-and-fork ladder) accelerates ecosystem creativity dramatically.
- **What ID should avoid:**
  - **Global mutable `_G` / shared hook-table addon mashing (`CompositionMode::Integrate` by accident):** Mounting 200 addons into one global Lua namespace guarantees silent collisions and lets any single compromised addon hijack the entire server. ID's strict `CompositionMode::Embed` isolation (`pkgs/id/crates/id-caps/src/composition_purity.rs`) plus explicit verb-collision refusal (`library_attach.rs`) prevent global namespace soup.
  - **Unauthenticated `net.Receive` handlers:** Every client-to-world RPC must carry verified identity and scope checks at the host boundary (`WorldScopes`, `id-caps`).
- **Authoritative citations:**
  - Facepunch Studios, _Garry's Mod Official Lua & Gamemode Wiki_ (verified HTTP 200): https://wiki.facepunch.com/gmod/

---

### 2.5 VRChat (VRChat Inc., 2014–present)

- **What it did:** Built the premier social VR (and desktop) user-created world and avatar platform, hosting tens of thousands of concurrent users across user-uploaded Unity worlds and custom rigged avatars—solving extreme cross-hardware performance and safety challenges in hostile, untrusted UGC environments.
- **Concrete mechanism:**
  1. **Udon VM & UdonSharp:** Because arbitrary Unity C#/.NET assemblies cannot be safely sandboxed on client machines, VRChat built **Udon**—a custom bytecode virtual machine compiled either from a visual **Udon Node Graph** or from a restricted C# subset via **UdonSharp**. Udon exposes **only an explicit allowlist of Unity API symbols** (`VRCPlayerApi`, networked synced variables with `Manual`/`Continuous` serialization, ownership transfer via `Networking.SetOwner`), blocking reflection, `System.IO`, raw sockets, and arbitrary native calls.
  2. **Measurable Avatar & World Performance Rank Budgets:** VRChat measures every uploaded avatar statically across concrete resource axes (polygons/triangles, skinned mesh count, material slots, PhysBone components/transforms, bone count, texture VRAM, compressed download size) and assigns an explicit **Performance Rank** (`Excellent`, `Good`, `Medium`, `Poor`, `Very Poor`) separately for PC and standalone mobile Quest hardware. Clients configure a **Minimum Displayed Performance Rank**—automatically replacing over-budget avatars with lightweight fallback avatars before they can crash the viewer's GPU/RAM!
  3. **Trust & Safety Tiers (Social-Graph-Coupled Capability Ceilings):** Users progress through trust tiers (`Visitor` → `New User` → `User` → `Known User` → `Trusted User`, plus explicit `Friends`) based on play time, content creation, and social connections. Each client's **Safety Shield** maps trust tier → allowed client-side capabilities (voice, avatar display, custom shaders, audio sources, particles/lights, custom animations)—instantly neutralizing drive-by "crasher" shader/audio griefers from throwaway `Visitor` accounts.
- **Why it succeeded / failed:** Succeeded by making high-expressivity custom avatars and worlds safe enough to run on untrusted client GPUs across PC VR and mobile headsets via Udon sandboxing + Performance Ranks + Safety Shields; struggled with Unity SDK upload friction (no live in-world authoring), Udon bytecode execution overhead (making heavy simulations sluggish), centralized instance/identity servers, and mobile/PC content splits (Quest worlds often incompatible with PC worlds).
- **What users built that designers never anticipated:** Global underground virtual nightclubs and multi-day live DJ music festivals (with synchronized audio/lighting), American Sign Language (ASL) teaching communities exploiting finger-tracking, "VR sleep" and phantom-sense hangout subcultures, custom raymarching/shader art galleries, and complete multiplayer board games, escape rooms, flight simulators, and murder-mystery games (_Murder 4_, _Among Us_ clones) built entirely inside Udon.
- **What ID should steal:**
  - **Client-Enforceable Static Performance Rank / Resource Ceilings (`IDEA-TA-05`):** Measure worlds, custom sprites/tilesets (Track F), and embedded components against explicit declared tiers (memory, CPU fuel, blob bytes, frame rate) so low-power terminals, mobile shells, and browsers automatically degrade or refuse over-budget worlds before OOM/lag—combining cleanly with Track D client pre-flight (`IDEA-0447`)!
  - **Trust-Tiered Client Safety Shields (Social-Proximity Capability Ceilings):** Let local clients apply tighter capability ceilings (e.g., disable custom audio/animations/external fetches) to unknown peers than to local petname-trusted friends, without requiring central moderation.
  - **Dual visual + text compilation to one safe bytecode VM (Udon Node Graph + UdonSharp → Udon):** Proves a non-programmer visual/declarative tier and a real programming language can target the exact same capability-restricted VM cleanly (solving Bot Land's tier-parity drift noted in `#5988` §A5).
- **What ID should avoid:**
  - **Heavy offline external SDK compilation required for every world tweak:** VRChat requires installing gigabytes of Unity Editor + SDK to change one line of world logic; ID should keep the edit-test-publish loop fast and lightweight (`roc`, live graph edits).
  - **Silent PC-vs-Quest behavioral splits without clear pre-flight transparency:** Directly informs Track D's honest platform specialization rule (`IDEA-0447`).
- **Authoritative citations:**
  - VRChat Creator Documentation, _Udon Overview_ (verified HTTP 200, 32,190 bytes fetched): https://creators.vrchat.com/worlds/udon/
  - VRChat Community, _UdonSharp C#-to-Udon Compiler_ (verified via `gh api`): https://github.com/vrchat-community/UdonSharp
  - VRChat Creator Documentation, _Avatar Performance Ranking System_ (verified HTTP 200): https://creators.vrchat.com/avatars/avatar-performance-ranking-system/
  - VRChat Documentation, _Safety and Trust System_ (verified HTTP 200): https://docs.vrchat.com/docs/vrchat-safety-and-trust-system

---

### 2.6 There.com (There, Inc., 2003–2010; Relaunched 2011–present)

_(Extends `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` §B4.)_

- **What it did:** Launched contemporaneously with Second Life as a polished, mainstream 3D social world featuring real-time spatial voice chat, lip-synced expressive avatars, hoverboards/buggies/boats with real physics, and a curated user-submitted clothing/item marketplace funded by convertible Therebucks.
- **Concrete mechanism:**
  1. **Distributed Region/Zone Server Architecture:** Partitioned large tropical islands across distributed simulation servers handling physics-based vehicles and spatialized VoIP audio streams simultaneously, prioritizing smooth low-latency social presence over user-executed server code.
  2. **Pre-Publication Marketplace Approval Pipeline:** Rather than exposing an in-world scripting language like LSL, There constrained UGC to template-based textures and 3D submissions uploaded through a formal Developer Program with contractual IP warranties and **mandatory manual QA/policy review** before items entered the public catalog.
- **Why it succeeded / failed:** Succeeded in delivering remarkably friendly social polish, early mainstream spatial voice, and virtually zero script-based griefing; **failed to scale creator velocity** because the manual approval queue created weeks-long bottlenecks and submission fees choked experimentation, while the lack of user scripting meant users could never invent new games or mechanics—letting Second Life and later Roblox capture the creator ecosystem.
- **What users built that designers never anticipated:** Organized vehicle racing leagues and stunt clubs, virtual travel/photography guilds, in-world fashion houses working purely within clothing-template constraints, and persistent voice-first social hangouts years before Discord or VRChat.
- **What ID should steal:**
  - **Optional pre-approval moderation mode as a _world-local_ policy choice (`IDEA-0414`):** Worlds that want There.com's curated safety (e.g., family or classroom worlds) should be able to flip on pre-publication review in their moderation library without imposing a central approval bottleneck on the entire ID ecosystem.
- **What ID should avoid:**
  - **Mandatory central manual approval queues for all user creations:** Kills creative iteration and violates local-first P2P self-hosting.
  - **Banning user programmability to avoid safety work:** Solves griefing by capping the platform permanently to a fixed catalog.
- **Authoritative citations:**
  - Cross-ref: `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` §B4.
  - Will Harvey, Jeffrey Ventrella & There, Inc. architectural and Developer Program record (2003–2010) `[Bibliographic reference; there.com returned HTTP 503 on VM]`.

---

### 2.7 Active Worlds (Activeworlds Inc., 1995–present)

_(Extends `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` §B3.)_

- **What it did:** Pioneered large-scale collaborative 3D browser-based building in 1995 (notably _AlphaWorld_, an enormous flat coordinate plane where tens of thousands of users constructed contiguous cities and roads) with decentralized user-run world servers and HTTP-hosted 3D asset paths.
- **Concrete mechanism:**
  1. **Coordinate-Based Cell & Prop Servers:** Each world divides space into discrete coordinate **cells** indexed in a world server database; each placed object stores `(x, y, z, yaw, pitch, roll, model_name, owner_citizen_id, description, action_string)`. Clients fetch `.rwx` (RenderWare) 3D models and textures from the world's configured HTTP **Object Path** server (caching them locally as zipped assets) and stream cell updates only for cells within the viewer's visibility radius.
  2. **Declarative Prop Trigger Grammar:** Objects carry short inline command strings triggered by discrete events (`create`, `activate`, `bump`, `adone`) executing non-looping visual/navigation actions (`texture`, `move`, `rotate`, `sign`, `teleport`, `url`, `noise`)—bounded O(1) cost per trigger with zero server-side Turing-complete scripting.
  3. **Citizen vs Tourist Permissions & Registries:** Paid **Citizens** received persistent identities, private building rights (cell encroachment protection), and world-hosting access; free **Tourists** received ephemeral `"quoted"` names and read-only/restricted building privileges. Custom worlds could also run external bots via the **Active Worlds SDK** (C API) over the network protocol.
- **Why it succeeded / failed:** Succeeded in enabling effortless collaborative 3D city-building over 1990s dial-up connections and pioneering decoupled HTTP asset servers + external bot SDKs; failed to evolve into a rich application/game platform because declarative prop actions could not express stateful game rules, AlphaWorld suffered suburban sprawl/abandoned builds, and paywalled citizenship + closed client prevented open ecosystem growth.
- **What users built that designers never anticipated:** Sprawling cooperative cities with zoning boards and highway networks in AlphaWorld, virtual university campuses and museums, early machinima, and complex multi-room quests/games engineered by bolting external C/Perl **SDK bots** onto worlds to simulate the statefulness prop scripts lacked!
- **What ID should steal:**
  - **Decoupled content-addressed asset servers separate from world-state deltas:** Serving geometry/textures/media over content-addressed blob fetches (`iroh-blobs` / HTTP) while the world server ships compact placement/state deltas scales bandwidth cleanly.
  - **External bot/agent protocol as a first-class citizen (`IDEA-0247`, `#6280`):** Active Worlds' users proved that if you give worlds a clean external bot/agent API, communities immediately build rich automation, guides, and games on top of it.
- **What ID should avoid:**
  - **Paywalling persistent identity behind a central registry (Citizen vs Tourist):** ID's cryptographic local-first Ed25519 keys give every user sovereign identity for free, while worlds decide local write/build grants via capability scopes (`WorldScopes::BUILDER`).
  - **Permanent unleased coordinate claims:** AlphaWorld's ghost-town sprawl underscores why shared public parcels need lease/curation policies (`#6015`, §4.6).
- **Authoritative citations:**
  - Active Worlds Official Technical Wiki (RWX objects, cell architecture, actions, SDK, verified HTTP 200): https://wiki.activeworlds.com/index.php?title=Main_Page
  - Cross-ref: `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` §B3.

---

### 2.8 Furcadia (Dragon's Eye Productions, 1996–present)

_(Extends `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` §B2.)_

- **What it did:** Created one of the longest continuously operating user-created graphical social worlds (30 years running!) by empowering non-programmers—artists, writers, and roleplayers—to build, skin, and script custom multiplayer isometric spaces called **Dreams** and drop them dynamically into public portals on shared maps.
- **Concrete mechanism:**
  1. **DragonSpeak (Loop-Free Clause Pipeline):** Every Dream includes a `.ds` script composed of numbered English-like rule clauses organized into 5 strict pipeline stages: **`(0:...)` Cause** (trigger event, e.g., _"When somebody moves onto object type N"_), **`(1:...)` Condition** (predicate, e.g., _"and they are holding item X"_), **`(3:...)` Area** (spatial target), **`(4:...)` Filter** (tile/item filter), and **`(5:...)` Effect** (mutation, e.g., _"emit message / move player / swap floor tile / update variable"_). Classic DragonSpeak intentionally **omits general loops and recursion**: every event scans matching trigger blocks in linear O(script_lines) time, guaranteeing termination and tiny server CPU cost per Dream! Later **PhoenixSpeak** added bounded key-value persistent storage per Dream and per visitor.
  2. **User-Supplied Custom Patches & Dreams (`.fox` / `.fsh` Asset Substitution):** A Dream bundle (`.map` + `.ds` + optional `.fox` sprite/tileset patch files) overrides the engine's default isometric floor tiles, walls, objects, avatars, portraits, sound effects, and UI skin automatically when visitors step through the Dream's portal. Visitors download the Dream's custom art patch on entry, transforming the exact same engine into medieval taverns, sci-fi starships, chessboards, or horror mazes. _(This is the direct historical ancestor of ID's Track F **user-supplied tilesets and sprites**!)_
- **Why it succeeded / failed:** Succeeded with extraordinary 25–30 year retention because DragonSpeak eliminated the syntax/CS barrier for writers/artists and custom `.fox` patches gave every community total visual identity inside one lightweight client; limited by its fixed 2D isometric grid, lack of modular script libraries (copy-paste snippet culture), and "Dream Encryption" failing to protect art from client memory dumps (the CopyBot honest-client ceiling).
- **What users built that designers never anticipated:** Full turn-based board/card/RPG combat engines, murder-mystery arenas, and economy sims coded entirely inside loop-free DragonSpeak triggers (using timer triggers + variable arrays as makeshift loops!), thriving custom portrait/patch pixel-art commission markets, player-run taverns/governments/courts, and automated bot-hosted trivia and auction houses.
- **What ID should steal:**
  - **Constrained user-supplied sprite/tileset patch substitution (Direct feed into Track F):** Let any ID app declare named asset slots with strict constraints (dimensions, palette/format, byte budget, visibility policy: _self-only_ vs _visible-to-others_) so users/worlds can drop in content-addressed blob patches (`IDEA-0450`) while the app logic stays pure!
  - **Bounded, total (non-looping) trigger-rule tier for non-programmers:** Offering a declarative Cause/Condition/Effect rule tier that compiles to pure Roc (or runs as data inside a pure world interpreter) gives non-coders Furcadia's zero-fear authoring without risking runaway fuel loops.
  - **Portal-based dynamic world mounting:** Dropping a self-contained Dream into a public hub portal mirrors ID's local-first world publishing & federated discovery (`IDEA-0040`, `IDEA-0455`).
- **What ID should avoid:**
  - **Copy-paste flat script files without versioned modules or imports:** Pair beginner-friendly declarative rules with proper content-addressed library reuse (`IDEA-0043`).
  - **Promising DRM via client-side asset encryption:** State honestly that anything rendered to a visitor's client can be captured; enforce reuse rights at the attribution, provenance, and commerce layers.
- **Authoritative citations:**
  - Dragon's Eye Productions, _Furcadia Official Portal & Creations_ (verified HTTP 200): https://www.furcadia.com/ and https://cms.furcadia.com/
  - Dragon's Eye Productions, _Furcadia DragonSpeak & Custom Patch Reference_ (1996–present) `[Bibliographic reference; sub-path cms.furcadia.com/creations/dreammaking/dragonspeak returned HTTP 404 on VM]`.
  - Cross-ref: `doc/2026-11-08T09-14-46Z_research_id5988_prior_art_bot_games_programmable_worlds/...md` §B2.

---

## 3. Xerox PARC: Live, Inspectable, User-Programmable Computing

Xerox PARC's 1970s–1980s systems pioneered almost every interaction paradigm modern personal computing takes for granted—yet mainstream OSes and the Web discarded PARC's deepest gift: **uniform inspectability and user programmability from inside the running environment**. For ID, the engineering challenge is to harvest PARC's live inspectability _without_ sacrificing ID's security boundaries (untrusted multi-user worlds, strict capabilities, deterministic signed journals).

### 3.1 Smalltalk (Smalltalk-72 / -76 / -80 — Kay, Ingalls, Goldberg)

- **What it did:** Unified programming language, operating system, GUI, and development environment into a single live world where every entity—from integers and stack frames to compiler classes and windows—is an object communicating strictly via message passing, inspectable and editable at runtime.
- **Concrete mechanism:**
  1. **Everything-is-an-object & uniform message passing:** Even control flow (`boolean ifTrue: [...] ifFalse: [...]`) is a message send to an object carrying lexical closures (**Blocks**), dispatched dynamically through a single-inheritance class/metaclass hierarchy running on a compact portable bytecode VM (Smalltalk-80 Virtual Machine).
  2. **Live Image Persistence (`.image` + `.changes`):** The entire heap of live objects (application data, open windows, running processes, compiled classes) snapshots atomically to a `.image` file, accompanied by an append-only `.changes` transaction log recording every source method edit so state survives crashes.
  3. **Browser / Inspector / Debugger & MVC:** Users right-click/select any object on screen to open an **Inspector** over its instance variables, browse its class in the **System Browser**, or drop into a live **Debugger** when an exception fires—editing the broken method _in-place on the live call stack_ and clicking Proceed! **Model-View-Controller (MVC)** decoupled domain state (`Model`, notifying via `changed:`/`update:`) from visual rendering (`View`) and input handling (`Controller`).
- **What ID should steal:**
  - **MVC-like Model/Surface decoupling:** Directly validates ID's `App.roc` state model emitting `WorldSurface::Semantic` (`Ui.roc`) while independent renderers (`id-render::lower`, `lower_terminal`, `lower_gopher`, `lower_gemini`, `renderer.mjs`) handle presentation and input.
  - **Live Read-Only Object/Graph Inspector & Time-Travel Debugger:** Let authorized users and world authors inspect the live graph objects, active capability ledger, layout tree, and journal replay stack of any running world (`IDEA-0456`, `IDEA-TA-11`) without dropping out to opaque log files.
  - **Uniform "inspect any element" affordance:** Making every rendered widget or graph object inspectable back to its content ID, provenance receipt, and capability grants builds deep user trust.
- **What ID should avoid:**
  - **Opaque mutable binary `.image` drift:** Live-edited Smalltalk images notoriously become irreproducible "snowflakes" whose state cannot be audited or reconstructed from source. ID's **pure Roc source + signed event journal + content-addressed snapshots** (`IDEA-0006` "reconstruction is admission", `IDEA-0449`) delivers orthogonal longevity _with_ cryptographic reproducibility.
  - **Zero inter-object authority boundary inside the image:** In classic Smalltalk, any method could invoke `Object allInstances` or mutate global `Smalltalk` dictionaries—completely unsafe for multi-tenant untrusted worlds. (E and Newspeak later cured this by removing ambient globals.)
- **Authoritative citations:**
  - Squeak Smalltalk Project (direct open-source Smalltalk-80 lineage, verified HTTP 200): https://squeak.org/
  - Xerox PARC Technical Reports Archive (bitsavers, verified HTTP 200): http://www.bitsavers.org/pdf/xerox/parc/techReports/
  - Adele Goldberg & David Robson (1983), _Smalltalk-80: The Language and its Implementation_ ("The Blue Book"), Addison-Wesley `[Bibliographic reference; mirror returned HTTP 403 on VM]`.

### 3.2 Alto and Ethernet (Thacker, Lampson, Metcalfe, Boggs, 1973)

- **What it did:** Replaced centralized mainframe timesharing with **personal networked workstations**—one bitmapped, mouse-driven computer with local disk per individual—linked by a **broadcast local area network (Ethernet)** to shared peer/utility servers (file servers IFS, laser print servers Dover, distributed mail/naming Grapevine).
- **Concrete mechanism:** The Alto (16-bit microcoded CPU time-sharing 16 hardware tasks including display refresh, disk, and Ethernet packet DMA in microcode, 128–512 KB RAM, 606×808 portrait bitmapped display, 2.5 MB removable cartridge disk) communicated over 2.94 Mbps experimental **Ethernet** (CSMA/CD shared coaxial broadcast bus with exponential backoff) running **Pup** (PARC Universal Packet, later **XNS**)—a connectionless datagram internetwork with explicit routing, reliable byte streams (BSP), and distributed name lookup (Grapevine / Clearinghouse) using weakly consistent anti-entropy replication across servers.
- **What ID should steal:**
  - **Personal-compute sovereignty + optional shared-service LAN/WAN symmetry:** The Alto + Ethernet + Grapevine triad is the exact spiritual blueprint for ID's **local-first P2P invariant**—every user owns a sovereign local node with local disk and UI, speaking peer-to-peer (`iroh`) to friends and optionally using shared community hubs for always-on hosting/storage without ever becoming a dumb mainframe terminal.
  - **Weakly consistent anti-entropy directory sync (Grapevine):** Directly resonates with ID's federated discovery and offline-tolerant petname/namespace sync (`IDEA-0040`).
- **What ID should avoid:**
  - **Trusted-LAN unencrypted broadcast assumptions:** Ethernet/Pup assumed cooperative corporate-campus peers on a shared coaxial cable; ID runs on hostile open networks and therefore authenticates every transport endpoint via iroh Ed25519 keys and verifies every admitted graph object by cryptographic reconstruction (`IDEA-0006`).
- **Authoritative citations:**
  - Xerox PARC (August 1976), _Alto Hardware Manual_ (bitsavers PDF verified HTTP 200): http://www.bitsavers.org/pdf/xerox/alto/Alto_Hardware_Manual_Aug76.pdf
  - C. P. Thacker, E. M. McCreight, B. W. Lampson, R. F. Sproull & D. R. Boggs (1979), _Alto: A Personal Computer_, Xerox PARC CSL-79-11; R. M. Metcalfe & D. R. Boggs (1976), "Ethernet: Distributed Packet Switching for Local Computer Networks," _CACM_ 19(7):395–404; D. R. Boggs et al. (1980), "Pup: An Internetwork Architecture," _IEEE Trans. Communications_ 28(4):612–624 `[Bibliographic reference; full text not fetched on VM]`.

### 3.3 Interlisp / Interlisp-D (Teitelman, Masinter, 1966–1981; Medley Interlisp)

- **What it did:** Created an extraordinarily durable **resident software engineering environment** (still running today as open-source Medley Interlisp—over 45 years of continuous image/tool lineage!) packed with pioneering whole-program analysis, structured AST editing, and programmer-assistance tools.
- **Concrete mechanism:**
  1. **Masterscope:** An interactive static-and-live **cross-reference and call-graph database** indexing every function in the environment—answering queries like _"WHO CALLS FOO?"_, _"WHO BINDS OR SETS GLOBAL X?"_, _"EDIT WHERE ANY CALLS BAR"_ directly inside the resident runtime.
  2. **Structure Editors (`DEdit` / `SEdit`):** Edited Lisp S-expressions directly as typed syntax trees rather than raw character buffers, eliminating unbalanced-parenthesis errors structurally.
  3. **DWIM ("Do What I Mean"):** Hooked into the evaluator's error path to guess and auto-correct spelling typos, missing parentheses, or unbound variables in user commands and code.
  4. **File Package & Programmer's Assistant:** Tracked every modified definition in memory to serialize clean source modules back to disk, while logging every top-level interaction for `UNDO`/`REDO` replay.
- **What ID should steal:**
  - **Masterscope-style whole-graph capability & dependency querying (`IDEA-TA-11`):** ID's static capability scanner (`pkgs/id/crates/id-caps/src/used_caps.rs`, `IDEA-0001`) is already Masterscope for capability reachability; exposing interactive queries (_"which apps/libraries touch capability X?"_, _"what graph nodes depend on schema Y?"_) directly to authors and operators multiplies auditability.
  - **Structure-aware editing over graph objects:** Editing layouts (`id-layout`), capability expressions (`IDEA-0446`), and knowledge notes structurally prevents malformed declarations before serialization.
- **What ID should avoid:**
  - **DWIM silent heuristic guessing in security or protocol paths:** DWIM famously delighted single users and terrified systems engineers when it guessed _wrong_ silently. ID MUST **fail closed** on every unknown capability, ambiguous namespace, or malformed grant (`CLASS_UNKNOWN` / `CeilingWidened` in `id-caps`).
- **Authoritative citations:**
  - Medley Interlisp Project Portal (verified HTTP 200): https://interlisp.org/
  - Medley Interlisp Source Repository (verified via `gh api`): https://github.com/Interlisp/medley
  - Warren Teitelman & Larry Masinter (1981), "The Interlisp Programming Environment," _IEEE Computer_ 14(4):25–33 `[Bibliographic reference; full text not fetched on VM]`.

### 3.4 NoteCards (Trigg, Halasz, Moran, 1984–1988)

- **What it did:** Built the landmark hypermedia knowledge system on Xerox Lisp machines—far richer structurally than early HTML—featuring typed cards, typed directional links, hierarchical FileBoxes, and live interactive graph maps ("Browser cards"), culminating in Frank Halasz's classic 1988 paper _Reflections on NoteCards: Seven Issues for the Next Generation of Hypermedia Systems_.
- **Concrete mechanism:** Every knowledge unit was a typed **Notecard** (Text, Sketch, Table, Graph, or user-defined Lisp subclass) connected by **typed directional links** (`Supports`, `Refutes`, `Comment`, `See-Also`) anchored inside source cards. **FileBoxes** organized cards into DAG hierarchies, while **Browser cards** rendered live, editable node-and-edge network diagrams of arbitrary link subgraphs. Halasz's **Seven Issues** diagnosed every gap NoteCards exposed: (1) _Search and query_ combining content + graph structure; (2) _Composites_ (first-class compound groups of cards/links); (3) _Virtual structures_ (dynamically computed views/queries rather than static links); (4) _Computation inside hypermedia_ (active rules/triggers); (5) _Versioning_ of individual cards and whole graph states; (6) _Support for collaborative multi-user work_; and (7) _Extensibility and tailorability_.
- **What ID should steal:**
  - **Halasz's Seven Issues as ID's Graph-Layer Acceptance Checklist:** NoteCards' typed links, Browser cards (directly mirrored by ID's Obsidian-style Graph Explorer & `#14037` core graph app), **virtual structures** (Track C live queries), **composites** (compound graph objects/documents), **versioning** (signed revisions `IDEA-0018`), and **collaborative multi-user views** map almost 1:1 onto ID's knowledge and graph roadmap!
  - **Typed, directional, provenance-bearing links:** Never flatten graph edges to untyped web `<a href>` strings; preserve link semantics and read-authority filters (`#13583`).
- **What ID should avoid:**
  - **Single-user monolithic file storage without distributed sync or access boundaries:** NoteCards stored all cards in one local Lisp "NoteFile" that broke down whenever multiple researchers tried to collaborate concurrently—the exact failure ID's signed multi-writer graph + writer-set views (`IDEA-0005`, `IDEA-0008`) prevents.
- **Authoritative citations:**
  - Frank G. Halasz (1988), "Reflections on NoteCards: Seven Issues for the Next Generation of Hypermedia Systems," _Communications of the ACM_, 31(7):836–852, DOI `10.1145/48511.48514` `[Bibliographic reference; ACM DL returned HTTP 403 paywall on VM]`.
  - Randall H. Trigg, Thomas P. Moran & Frank G. Halasz (1987), "Adaptability and Tailorability in NoteCards," _Proceedings of INTERACT '87_, pp. 723–728 `[Bibliographic reference; full text not fetched on VM]`.

### 3.5 Mesa and Cedar (Lampson, Mitchell, Swinehart et al., 1976–1986)

- **What it did:** Engineered PARC's production systems-programming language (**Mesa**, running the Xerox Star workstation and Pilot OS) and its garbage-collected interactive workstation environment (**Cedar**), inventing modern strongly checked module interfaces, practical thread-monitor semantics, and structured tree-based compound documents (**Tioga**).
- **Concrete mechanism:**
  1. **Version-Stamped Module Interfaces (`DEFINITIONS` vs `PROGRAM`):** Mesa enforced strict separation between public interface files (`DEFINITIONS`) and implementations (`PROGRAM`), embedding a **compile-time version stamp** into every compiled interface so the binder/loader mathematically refused to link mismatched ABI versions.
  2. **Mesa Monitor Semantics:** Lampson & Redell (1980) established lightweight preemptive threads synchronized by monitors where `NOTIFY` is a _hint_ (not an atomic handoff as in Hoare's strict monitors)—requiring callers to always guard `WAIT` inside a `WHILE NOT condition DO WAIT` loop. This became the foundation of POSIX pthreads, Java, and Rust `Condvar`.
  3. **Cedar & Tioga:** Cedar added safe traced pointers + incremental garbage collection, dynamic loading into one live environment, and **Tioga**—a structured tree-oriented document editor separating logical document hierarchy (nodes, properties, annotations) from external style sheets (`looks`), supporting embedded graphics and live programmatic formatting.
- **What ID should steal:**
  - **Version-stamped module/ABI interface checking:** Directly supports ID's pinned guest/library profile (`IDEA-0010`, `#5955`) and content-addressed dependency-digest release promotion (`IDEA-0180`)—refusing ABI mismatches deterministically at bind time.
  - **Tioga's structured-tree content/style separation:** Mirrors `WorldSurface::Semantic` (`Ui.roc`) separating semantic tree nodes from platform-specific CSS/terminal/Gemini styling.
- **What ID should avoid:**
  - **Cedar's "open-world single address space" trust model:** Cedar loaded all applications and OS services into one shared address space trusting type safety + collegial PARC norms instead of hardware/sandbox isolation—totally untenable for untrusted third-party apps on the public internet. ID enforces strict WASM/process sandboxing (`id-worlds/src/sandbox.rs`) and `CompositionMode::Embed` containment.
- **Authoritative citations:**
  - Xerox Mesa & Cedar Manuals Archive (bitsavers, verified HTTP 200): http://www.bitsavers.org/pdf/xerox/mesa/
  - Butler W. Lampson & David D. Redell (1980), "Experience with Processes and Monitors in Mesa," _Communications of the ACM_, 23(2):105–117 `[Bibliographic reference; full text not fetched on VM]`.
  - Daniel C. Swinehart, Polle T. Zellweger, Richard J. Beach & Robert B. Hagmann (1986), "A Structural View of the Cedar Programming Environment," _ACM TOPLAS_, 8(4):419–490, DOI `10.1145/6465.6466` `[Bibliographic reference; ACM DL returned HTTP 403 paywall on VM]`.

### 3.6 PARC Evaluation Matrix: Which Live, Inspectable, User-Programmable Ideas Belong in ID?

| PARC Idea                                                                     | Origin                                 | Verdict for ID                    | Concrete Integration Rule in ID                                                                                                                                                                          |
| ----------------------------------------------------------------------------- | -------------------------------------- | --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Live read-only inspection of objects, graph edges, layouts & capabilities** | Smalltalk Inspector, NoteCards Browser | **Adopt**                         | Any user may inspect their own layout/surface tree, visible graph objects, provenance receipts, and granted capabilities (`IDEA-TA-11`), strictly filtered by their active capability set (`IDEA-0240`). |
| **Static + live whole-graph cross-reference queries**                         | Interlisp Masterscope                  | **Adopt**                         | Extend `id-caps/src/used_caps.rs` + graph index into an interactive author/operator query shell (_"who uses capability X?"_, _"what links to blob Y?"_).                                                 |
| **MVC / structured-tree content vs rendering separation**                     | Smalltalk MVC, Cedar Tioga             | **Adopt**                         | Already embodied in `App.roc` → `WorldSurface::Semantic` → `id-render` lowerers; extend cleanly for rich structured documents (`IDEA-0018`, `IDEA-0357`).                                                |
| **Version-stamped module interfaces & digests**                               | Mesa `DEFINITIONS`                     | **Adopt**                         | Enforce strict pinned ABI + BLAKE3 dependency-digest closure (`IDEA-0010`, `IDEA-0180`).                                                                                                                 |
| **Personal workstation + peer LAN/shared-hub symmetry**                       | Alto + Ethernet + Grapevine            | **Adopt**                         | Core invariant of ID: sovereign local node + iroh P2P + optional community hubs (`IDEA-0021`, `IDEA-0455`).                                                                                              |
| **Live hot-editing of running world code**                                    | Smalltalk Debugger, Interlisp          | **Adapt (journaled & sandboxed)** | Permit hot-reload / dynamic user functions (`IDEA-0254`, `#5964`) ONLY via signed, versioned, capability-scanned updates recorded as explicit journal/revision transitions—never unlogged heap mutation! |
| **Opaque mutable binary `.image` as sole persistence**                        | Smalltalk `.image`, Interlisp          | **Reject**                        | Replace with signed append-only event journals + content-addressed deterministic snapshots (`IDEA-0006`, `IDEA-0449`).                                                                                   |
| **Single-address-space open-world trust & DWIM silent guessing**              | Cedar open-world, Interlisp DWIM       | **Reject**                        | Untrusted multi-user worlds require strict WASM/host isolation (`id-caps`, `CompositionMode::Embed`) and fail-closed diagnostics.                                                                        |

---

## 4. Sun Microsystems: Statelessness, WORA Reality, Code-Shipping UI, and Distributed Leasing

### 4.1 NFS (v2 / v3 → v4 — Sandberg et al., 1985; RFC 1094, RFC 1813, RFC 7530)

- **What it did:** Enabled transparent remote filesystem mounting across heterogeneous Unix workstations over LANs, proving the power of simple stateless RPCs—and then proving, over two decades of painful production incidents, **the exact boundary where stateless protocols break and must become leased stateful protocols**.
- **Concrete mechanism:**
  1. **NFSv2 (RFC 1094, 1989) & NFSv3 (RFC 1813, 1995) — Pure Stateless Design:** Every RPC carries an opaque server-issued **file handle (`fhandle`, 32 bytes in v2, up to 64 bytes in v3)** plus explicit byte `offset` and `count` (no server-side file descriptors or seek pointers!). Operations like `READ`, `WRITE`, `LOOKUP`, and `GETATTR` are designed to be **idempotent** over UDP/ONC-RPC: if a server crashes and reboots, clients simply retry their RPCs with the same `fhandle` until the server responds, requiring zero crash-recovery handshake.
  2. **Where Pure Statelessness Broke (`lockd` / NLM + `statd`):** POSIX applications needed advisory/mandatory file locking (`flock`/`fcntl`) and delete-while-open semantics. Sun bolted locking onto stateless NFS via two sidecar stateful daemons—**NLM (`rpc.lockd`)** and **NSM (`rpc.statd`)**—which attempted crash recovery via broadcast reboot notifications. Under network partitions or firewall/NAT drops, `lockd` produced notorious **orphaned locks, split-brain lock grants, and wedged clients**.
  3. **NFSv4 (RFC 7530) — Explicit Lease-Bounded State + `COMPOUND` RPC:** NFSv4 abandoned pure statelessness for coordination: `OPEN` and `LOCK` are integrated into the core protocol, returning a 128-bit **`stateid`** tracked by the server under a **lease-based model** (RFC 7530 §8 / §16.28 `RENEW`). If a client dies or partitions beyond the server's lease period, the server automatically reclaims its locks/delegations; on server reboot, a bounded **grace period** lets surviving clients reclaim state safely. NFSv4 also added **`COMPOUND` RPC** to pipeline `PUTROOTFH + LOOKUP + OPEN + READ` in a single network round-trip.
- **What ID should steal:**
  - **Stateless content-addressed reads + lease-fenced stateful coordination:** Keep immutable content/blob/revision reads 100% stateless and cacheable (`iroh-blobs`, opaque hashes), while making EVERY mutable lock, write-authority handoff (`#2819` / `IDEA-0174`), session slot, and grant hold explicitly **lease-bounded with server grace/fencing epochs** (RFC 7530 + Jini §4.6).
  - **`COMPOUND` RPC batching:** Collapse multi-step graph walks + capability checks + blob fetches into single round-trip batched requests (harmonizing with Falcor path-sets `IDEA-0015` and CapTP pipelining).
- **What ID should avoid:**
  - **Bolting unleased stateful sidecar daemons (`lockd`/`statd`) onto a stateless core:** Any "temporary" lockfile or unleased hold becomes a permanent wedge under partition or client crash.
  - **Hard-mounting remote filesystems synchronously in the UI thread:** Classic NFS "hard mount" froze entire user desktops whenever a server blinked; ID clients MUST remain responsive and usable offline (`#5904`).
- **Authoritative citations:**
  - Sun Microsystems (1989), _RFC 1094: NFS: Network File System Protocol Specification (v2)_ (verified HTTP 200): https://www.rfc-editor.org/rfc/rfc1094.txt
  - B. Callaghan, B. Pawlowski & P. Staubach (1995), _RFC 1813: NFS Version 3 Protocol Specification_ (verified HTTP 200): https://www.rfc-editor.org/rfc/rfc1813.txt
  - T. Haynes & D. Noveck (2015), _RFC 7530: Network File System (NFS) Version 4 Protocol_ (lease model, `stateid`, `COMPOUND`, §16.28 `RENEW`, verified HTTP 200): https://www.rfc-editor.org/rfc/rfc7530.txt
  - Russel Sandberg et al. (1985), "Design and Implementation of the Sun Network Filesystem," _USENIX Summer Conference Proceedings_, pp. 119–130 `[Bibliographic reference; full text not fetched on VM]`.

### 4.2 "The Network is the Computer" (ONC RPC / XDR, Diskless Workstations, Sun Ray)

- **What it did:** Articulated Sun's defining thesis (John Gage, 1984) that computation, storage, and display should decouple cleanly across the network—manifested in **ONC RPC / XDR**, **NIS (Yellow Pages)**, diskless boot workstations, and **Sun Ray** ultra-thin desktop terminals supporting instant smartcard "hot-desking" session mobility.
- **Concrete mechanism:**
  1. **ONC RPC & XDR (RFC 5531 / RFC 4506):** Defined canonical big-endian wire serialization (XDR) and language-independent RPC stubs so SPARC, VAX, x86, and MIPS machines exchanged typed structs seamlessly across networks.
  2. **Sun Ray (SLIM Protocol, 1999):** Stripped the desk unit to an ASIC + Ethernet + smartcard reader + framebuffer with zero local OS or persistent disk. Applications ran on a central server farm streaming low-level drawing primitives (copy-rect, fill-rect, glyph bitmaps, compressed pixel tiles) over UDP/TCP to the Sun Ray. Pulling a smartcard out of one terminal and inserting it into another terminal across the building **moved the entire live desktop session instantaneously** with zero app restart!
- **What ID should steal:**
  - **Instant cross-device session mobility (Sun Ray hot-desking):** Keep running world sessions alive in the host `SessionPool` (`id-worlds` / `id-web`) so a user can detach from a browser tab, reconnect over SSH/TUI or mobile, and pick up the exact live session (`#14918`, `PROJECT.md` §3).
  - **Thin display client + remote/local companion compute split (SLIM → Track D `IDEA-0448`):** Directly validates Track D's **Kitty graphics (120 fps) terminal renderer + companion platform server process** (running Bevy or heavy engines locally or remotely while the terminal holds zero dangerous local privileges!).
- **What ID should avoid:**
  - **Zero-local-state thin-client dependency on central infrastructure:** Sun Ray terminals became inert bricks the millisecond the central server or LAN went down—violating ID's local-first P2P invariant. In ID, the "companion" or "hub" can ALWAYS be `localhost` on the user's own machine.
- **Authoritative citations:**
  - R. Thurlow (2009), _RFC 5531: RPC: Remote Procedure Call Protocol Specification Version 2_ (verified HTTP 200): https://www.rfc-editor.org/rfc/rfc5531.txt
  - Brian K. Schmidt, Monica S. Lam & J. Duane Northcutt (1999), "The Interactive Performance of SLIM: A Stateless, Thin-Client Architecture," _Proceedings of the 17th ACM SOSP_, pp. 32–47 `[Bibliographic reference; full text not fetched on VM]`.

### 4.3 Java: WORA Reality, Where It Broke, and the `SecurityManager` Failure (JEP 411 / JEP 486)

- **What it did:** Promised **"Write Once, Run Anywhere" (WORA)** via a portable bytecode VM (JVM), garbage collection, and safe mobile code execution (Applets / Web Start) governed by a fine-grained stack-inspection `SecurityManager`—creating the largest portable server ecosystem in history while leaving two priceless architectural postmortems for ID.
- **Concrete mechanism:**
  1. **Portable Bytecode + Verifier vs Where WORA Concretely Broke ("Write Once, Debug Everywhere"):**
     - **AWT / Swing UI & Graphics Divergence:** AWT delegated to native OS heavyweight peers (Motif, Win32, Mac Toolbox), causing wildly inconsistent layout metrics, event ordering, z-order bugs, and missing widgets across OSes. Swing replaced native peers with Java-drawn lightweight widgets—only to suffer font-rasterization mismatches, HiDPI scaling failures, non-native shortcut/menu conventions, and latency disparities.
     - **JNI / Native Escape Hatches:** Any serious multimedia, hardware, GPU, or OS-integration app broke WORA via `native` JNI C/C++ libraries tied to OS/CPU ABIs.
     - **OS Filesystem, Threading & Locale Leaks:** Case-insensitive vs case-sensitive paths (`NTFS`/`HFS+` vs `ext4`), Windows mandatory file locking breaking atomic `File.renameTo()`, differing path separators, preemptive vs green-thread scheduling differences in early JVMs, and default charset/line-ending drift broke "portable" bytecode routinely.
  2. **The `SecurityManager` Collapse (JEP 411 & JEP 486):** Java 1.0–1.2 built mobile-code sandboxing on **ambient authority + dynamic stack inspection**: `SecurityManager` checked permissions (`FilePermission`, `SocketPermission`, etc.) by walking the entire call stack (`AccessController.checkPermission`), forcing trusted library code to wrap every internal action in **`AccessController.doPrivileged(...)`** blocks. As Sean Mullan and Alex Buckley formally documented in **JEP 411** (JDK 17, 2021 — _Deprecate the Security Manager for Removal_) and **JEP 486** (JDK 24, 2025 — _Permanently Disable the Security Manager_):
     - **Brittle permission model:** Developers had to craft error-prone static `.policy` files enumerating transitive internal permissions of third-party JARs; granting too little broke apps cryptically, so operators routinely granted `AllPermission`!
     - **Difficult to program & pervasive confused-deputy surface:** Missing or over-broad `doPrivileged` blocks in any of thousands of JDK classes yielded recurring sandbox escapes (fueling the death of Java Applets).
     - **Poor performance & maintenance burden:** Stack-walking permission checks imposed overhead across the entire JDK while almost no modern server applications used it.
- **What ID should steal:**
  - **Portable, statically verified sandboxed bytecode (`wasm32` / Roc) for pure computation:** Keep the JVM's true triumph—deterministic portable execution of pure logic—without its ambient OS stdlib.
  - **Honest Platform Specialization (Direct input to Track D `IDEA-0447`):** Because Java proved that hiding platform differences behind a leaky "universal" facade produces silent behavioral divergence, ID MUST distinguish the **strictly portable semantic core** (`Ui.roc`, `WorldSurface::Semantic`) from **explicitly declared, pre-connect queryable platform specializations** (HTML/CSS/raw HTTP, terminal-only Kitty graphics, Gemini idioms, local file folders). Clients must see _before connecting_ whether a world behaves differently on their platform!
- **What ID should avoid:**
  - **Stack-inspection ACL sandboxes (`SecurityManager` / `AccessController.doPrivileged`):** JEP 411 and JEP 486 are the definitive epitaph for stack-walking permissions over ambient authority. ID's **object-capability passing (`id-caps`, zero ambient imports in `platform-pure.roc` and import-free `wasm32`)** plus **compile-time ceilings** avoid every single failure mode named in JEP 411!
  - **Exposing raw OS filesystem paths, case sensitivity, or native JNI directly to portable apps:** Directly motivates Track B's operator-chosen storage abstraction (§5.5).
- **Authoritative citations:**
  - Sean Mullan (2021), _JEP 411: Deprecate the Security Manager for Removal_ (OpenJDK, JDK 17, verified HTTP 200, 42,198 bytes fetched): https://openjdk.org/jeps/411
  - Sean Mullan & Alex Buckley (2024/2025), _JEP 486: Permanently Disable the Security Manager_ (OpenJDK, JDK 24, verified HTTP 200, 50,793 bytes fetched): https://openjdk.org/jeps/486
  - James Gosling, Bill Joy & Guy Steele (1996), _The Java Language Specification_, Addison-Wesley `[Bibliographic reference; full text not fetched on VM]`.

### 4.4 NeWS (Network extensible Window System — Gosling, Rosenthal, Arden, 1986) vs X11

- **What it did:** Built an extraordinarily elegant networked display server where clients did not merely send fixed draw opcodes—they **shipped executable PostScript programs into the display server**, running as lightweight preemptive threads on arbitrary-shape resolution-independent canvases so dragging, rubber-banding, menus, and animations executed locally at display speed with zero network round-trips.
- **Concrete mechanism:** The NeWS server embedded an extended **PostScript interpreter** augmented with: (a) **lightweight green processes** (`fork`, `pause`, `waitprocess`, monitors) sharing one garbage-collected heap; (b) **event-driven input distribution** dispatching mouse/keyboard events to interest registrations on arbitrary non-rectangular **Canvases**; and (c) object-oriented UI toolkits (`Lite`, later `TNT` — The NeWS Toolkit). A remote application uploaded PostScript procedures once at startup and subsequently exchanged tiny semantic domain messages (a tiny fraction of X11's chatty drawing/event traffic!).
- **Why X11 won despite NeWS's technical elegance:**
  1. **Licensing & Open Ecosystem:** MIT released **X11** (Scheifler & Gettys, 1986) under a permissive free license with portable C source code, allowing DEC, HP, IBM, SGI, and universities to adopt it immediately; Sun kept **NeWS proprietary** and charged steep licensing fees, turning competitors into united X11 backers.
  2. **Debuggability & Language Friction:** Debugging concurrent, stack-based PostScript threads running asynchronously inside the display server was notoriously painful for C/Unix programmers compared to X11's straightforward C client libraries (Xlib/Xt).
  3. **Memory/CPU Cost on 1980s Workstations & Late Merging:** PostScript rasterization and GC consumed precious RAM on 4–8 MB 1980s workstations; Sun's hybrid X11/NeWS server arrived too late, after X11 had already locked in the Unix ISV ecosystem. _(Ironically, the modern Web—HTML + JS/WASM shipped to the browser—eventually reinvented NeWS's exact code-shipping insight!)_
- **What ID should steal:**
  - **Open, permissively spec'd wire protocols + cheap local-feedback code shipping (`roc-web-wasm`):** ID already combines X11's open multi-vendor philosophy (`WorldSurface::Semantic` open protocol) with NeWS's local zero-RTT responsiveness (shipping pure import-free `wasm32` modules to the client when available, while degrading gracefully to server-rendered HTML/TUI/Gemini!).
  - **Debuggable, statically typed client code (Roc/WASM) rather than untyped stack-machine server scripts:** Avoids NeWS's PostScript debugging nightmare.
- **What ID should avoid:**
  - **Proprietary protocol gates or single-vendor runtime lock-in:** Open specs, reference conformance kits (Track D), and commodity portability beat technically superior closed systems every time.
  - **Unisolated shared heap across mutually untrusted client programs inside the display server:** NeWS ran all downloaded PostScript threads in one shared server heap without strict per-app capability/memory isolation—a crash or infinite loop in one client's PostScript took down the whole display server.
- **Authoritative citations:**
  - X.Org Foundation, _X Window System History & Specifications_ (verified HTTP 200): https://www.x.org/wiki/
  - James Gosling, David S. H. Rosenthal & Michelle J. Arden (1989), _The NeWS Book: An Introduction to the Network/extensible Window System_, Springer-Verlag; Robert W. Scheifler & Jim Gettys (1986), "The X Window System," _ACM Transactions on Graphics_, 5(2):79–109 `[Bibliographic reference; full text not fetched on VM]`.

### 4.5 Jini (Waldo, Arnold, Wollrath, Scheifler, Sun 1998–1999; Apache River)

- **What it did:** Architected a self-healing, zero-admin distributed service federation ("spontaneous networking") built explicitly on Jim Waldo et al.'s famous 1994 _Note on Distributed Computing_—treating **partial failure, latency, and network partitions as first-class protocol realities** rather than hiding them behind fake local-object RPC illusions.
- **Concrete mechanism** _(verified directly against Apache River's official Jini specifications `jini-spec.html`, `discovery-spec.html`, `lookup-spec.html`, and `lease-spec.html`)_:
  1. **Discovery & Join (`discovery-spec.html`):** Services and clients discover nearby **`ServiceRegistrar`** lookup services dynamically via UDP **multicast discovery** (LAN zero-config) or **unicast discovery** (WAN/configured endpoint), then execute the Join protocol to register themselves along with typed `Entry` attributes.
  2. **Lookup & Mobile Code Service Proxies (`lookup-spec.html`):** When a client queries a `ServiceRegistrar` by Java interface type + attributes, the lookup service returns a **serialized mobile-code proxy object** (dynamically downloaded via RMI codebase URL). The client invokes the interface locally; the proxy speaks whatever private wire protocol (TCP, custom binary, hardware driver) the service prefers—decoupling interface contract from wire transport!
  3. **Distributed Leasing (`lease-spec.html`, §§LE.1–LE.4):** Every resource grant—lookup registrations, event listener subscriptions, JavaSpaces tuple entries, transaction locks—is time-bounded by a **`Lease`** interface rather than held forever:
     - **Single-round negotiation (§LE.2.1):** Requestor asks for a desired duration (`long duration`, e.g., `Lease.ANY` or `ms`); grantor returns the actual granted duration (strictly capped by grantor policy) in one round-trip.
     - **Clock-skew immunity via relative-duration serialization (§LE.2.3):** A `Lease` supports two serialization formats: **`Lease.DURATION = 1`** (serializes _remaining duration_ relative to transfer time—mandatory when crossing address spaces over the network where clocks cannot be assumed synchronized!) and **`Lease.ABSOLUTE = 2`** (serializes absolute expiration timestamp—valid only within one host/persistent store).
     - **Operations (§LE.2.2):** `renew(long duration)` (throws `LeaseDeniedException` or `UnknownLeaseException`), `cancel()`, and **`LeaseMap`** (`createLeaseMap` / `canBatch` / `renewAll` / `cancelAll`) to amortize network overhead by renewing hundreds of leases to the same grantor in one batched RPC.
     - **Delegated Third-Party Renewal (§LE.3.2 `LeaseRenewalService`):** A client that will sleep, disconnect, or be deactivated registers its leases with a trusted always-on **`LeaseRenewalService`** (which itself holds a lease on the renewal job!) so long-lived registrations survive temporary client absence while still self-expiring cleanly if the client disappears permanently.
- **What ID should steal:**
  - **Jini Distributed Leasing as a universal first-class primitive across ID** (deep architectural design in §4.6 below!).
  - **`Lease.DURATION` relative-time wire encoding + `LeaseMap` batching + `LeaseRenewalService` delegated renewal** (mapping directly onto ID's member relays / offline backstops!).
  - **Self-healing discovery registrations:** Lookup/registry entries (`pkarr`, DHT, hub directory `#10712` [closed `COMPLETED` `2026-12-02`; parent `#6277` open]) automatically disappear when an operator shuts down a host—zero stale ghost listings!
- **What ID should avoid:**
  - **Unconstrained Java/RMI serialized mobile-code deserialization:** Downloading arbitrary serialized Java bytecode proxies over the network created severe JVM-version lock-in and deserialization security nightmares (Java serialization became one of the worst RCE classes in history). ID instead runs **content-addressed, statically capability-scanned, import-free WASM/Roc modules** with explicit pre-flight negotiation (`IDEA-0447`).
- **Authoritative citations:**
  - Apache River (formerly Sun Jini), _Jini Distributed Leasing Specification_ (`LE.1`–`LE.4`, verified HTTP 200, 50,564 bytes fetched): https://river.apache.org/release-doc/current/specs/html/lease-spec.html
  - Apache River, _Jini Architecture Specification_ (verified HTTP 200): https://river.apache.org/release-doc/current/specs/html/jini-spec.html
  - Apache River, _Jini Discovery and Join Specification_ (verified HTTP 200, 141,810 bytes fetched): https://river.apache.org/release-doc/current/specs/html/discovery-spec.html
  - Apache River, _Jini Lookup Service Specification_ (verified HTTP 200, 38,585 bytes fetched): https://river.apache.org/release-doc/current/specs/html/lookup-spec.html
  - Jim Waldo (1999), "The Jini Architecture for Network-Centric Computing," _Communications of the ACM_, 42(7):76–82; Jim Waldo, Geoff Wyant, Ann Wollrath & Sam Kendall (1994), _A Note on Distributed Computing_, Sun Labs TR-94-29 `[Bibliographic reference; scholar.harvard.edu returned HTTP 403 on VM]`.

---

### 4.6 Mandatory Deep Architectural Evaluation: Jini Distributed Leasing Applied to ID

#### Why ID Needs Unified Leasing Now

Inspecting `developing-today/code` `main` reveals **four fragmented, ad-hoc timing mechanisms** already scattered across ID crates, alongside a glaring architectural gap explicitly flagged in `doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/...md` (§1.4 & Synthesis): _"Our model currently has no stated revocation story for passed-in platform capabilities."_

1. **Agent Delegations (`pkgs/id/crates/id-caps/src/agent_delegation.rs:23-31`):** Hardcodes `MIN_LIFETIME_SECS = 900` (15m), `DEFAULT_LIFETIME_SECS = 3_600` (1h), `MAX_LIFETIME_SECS = 14_400` (4h), `DELEGATION_DEPTH = 1` with owner-only renewal—an embryonic lease, but isolated to agent roles only!
2. **Native-Spill Write Lease (`#2819`, `IDEA-0174`):** Uses an epoch-fenced write lease strictly for offloading hot-world compute from a hosted journal to a native spill node (`#7572` failover).
3. **Federation Receipts (`pkgs/id/crates/id-sync/src/federation/slices/b19_signed_receipt.rs`):** Carries `retained_until` deadlines for storage backstops, with no standardized renewal/batching contract.
4. **Remembered Grants (`#14050`, `IDEA-0350`), Passed-in Platform Capabilities (`id-caps`), `SessionPool` Background Slots, and Namespace/Discovery Registrations (`IDEA-0009`, `IDEA-0040`, `#6277`; `#10712` closed `2026-12-02`):** Currently lack a unified expiring-lease contract, inviting both Second Life's eternal-grant trap (`PERMISSION_DEBIT`) and stale ghost entries on crash/disconnect.

#### Proposed ID Unified Lease Contract (`id-lease`, Provisional `IDEA-TA-01`)

Directly adapting Jini `LE.1`–`LE.4` and NFSv4 RFC 7530 to ID's cryptographic, clock-skew-tolerant, local-first + heavy-use reality:

```text
LeaseToken (signed by Grantor Ed25519 key, carried on wire in Lease.DURATION form):
  lease_id         : [u8; 16]      // unique per grantor
  domain           : LeaseDomain   // Capability | GrantHold | WorldSession | WriteEpoch | NamespaceReg
  grantor          : EndpointId    // Ed25519 verifying key
  holder           : EndpointId    // bound recipient (prevents bearer theft / replay)
  scope_digest     : [u8; 32]      // BLAKE3 hash of exact attenuated capability / grant / registration
  epoch            : u64           // strictly monotonic fencing token (prevents delayed old-epoch writes!)
  granted_ttl_ms   : u64           // Jini LE.2.3 Lease.DURATION (relative ms, immune to peer clock skew!)
  local_anchor_ts  : Option<u64>   // populated ONLY inside Grantor's local monotonic clock (Lease.ABSOLUTE)
  renewable        : bool          // false for one-shot / non-renewable grants
  max_renew_ttl_ms : u64           // grantor ceiling on single renewal
  renewer_delegate : Option<EndpointId> // optional Jini LE.3.2 LeaseRenewalService (e.g. member relay)
  signature        : [u8; 64]
```

**Core Mechanical Rules:**

1. **Single-Round Negotiation (`LE.2.1`):** Holder requests `desired_ttl_ms`; Grantor replies with `granted_ttl_ms <= min(desired_ttl_ms, policy_max_ttl_ms)` in the same connect/grant handshake—zero extra round trips.
2. **Relative-Time Wire Format (`LE.2.3` `Lease.DURATION`):** Across the network (`iroh`/HTTP/WS), leases carry `granted_ttl_ms` (relative duration minus estimated RTT safety margin), never raw wall-clock timestamps from another machine—preventing broken clocks on laptops/phones/ESP32 nodes from silently invalidating or immortalizing grants! Inside the Grantor's own enforcement engine, receipt converts `granted_ttl_ms` into a monotonic deadline (`Instant::now() + ttl`).
3. **Batched Renewal (`LE.2.2` `LeaseMap`):** A client or hub holding 50 active capability/session/namespace leases against one peer or hub renews all 50 in a **single batched `RenewBatch([lease_id -> desired_ttl_ms])` frame** (`O(1)` RPCs per keepalive interval instead of `O(leases)`), critical for 1,000-user hubs!
4. **Explicit Early Cancellation + Idempotency:** `Cancel(lease_id)` immediately releases authority/resources and emits a signed `LeaseCancelled` audit record; duplicate cancels are idempotent no-ops; if the holder crashes or partitions, expiry reclaims everything automatically with zero orphan state.
5. **Monotonic Epoch Fencing (NFSv4 + `#2819` synthesis):** Every write-bearing lease carries a strictly increasing `epoch: u64`. If a partitioned holder's delayed RPC arrives after lease expiry and handoff to epoch `E+1`, the store rejects epoch `E` deterministically.

#### Domain-by-Domain Evaluation Across Both Hosting Regimes (Heavy-Use Hub vs Local-First P2P)

| ID Subsystem                                                                                                              | What Expires Unless Renewed                                                                                                   | Heavy-Use Hub Behavior (100s–1,000s users, TB scale) `[Speculation: suggested defaults]`                                                                                                                                                                                                                                                                               | Local-First P2P Behavior (Local server + Friend via iroh ticket, Offline-tolerant)                                                                                                                                                                                                                                                                                                              |
| ------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Runtime Capabilities & Agent Delegations** (`id-caps`, `agent_delegation.rs`, `#5989` revocation gap)                | Passed-in runtime capabilities (`http.fetch`, `client.file.read`, `loc.*`, `layout.inspect.background`, agent role bindings). | Short bounded leases (`5–60 min` `[Speculation]`; agents `15m–4h` already in `agent_delegation.rs:24-29`) renewed transparently via batched `LeaseMap` while session is active; revoking a capability simply denies the next renewal _and_ pushes best-effort immediate `Cancel` (closing `#5989`'s revocation gap!).                                                  | **Crucial distinction:** _Durable user ownership_ (your local signed graph, your local Ed25519 keys, your local saved worlds) **NEVER expires**. Only _active cross-peer or guest-app execution grants_ lease-expire—so an offline laptop running its own local world never locks out its own owner! When a friend reconnects via iroh ticket, a fresh capability lease is negotiated in 1 RTT. |
| **2. Economic & Authority Grants** (`#2723`, `#2294`, `IDEA-0037`, `IDEA-0095`, `research-economy.md`)                    | Pending escrow holds, debit allowances (curing Second Life's `PERMISSION_DEBIT`!), and delegated write authority frontiers.   | Pending transfer holds & debit allowances carry strict TTL + amount ceilings; unvested holds auto-void on expiry without wedging liquidity; staleness frontier lease prevents offline-revoked delegates from executing stale writes (`research-authority.md` L14).                                                                                                     | For offline cooperative spending/trading, combine a **time-bounded lease** with **O'Neil escrow allowances (`IDEA-0394`)**: a friend or secondary device holds a capped, time-limited offline allowance that settles cleanly on reconnect and auto-expires if the device is lost.                                                                                                               |
| **3. Live World & Shell Sessions** (`SessionPool`, `id-worlds`, `#2819` spill `IDEA-0174`)                                | Active player presence, input locks, backgrounded `SessionPool` WASM instances, and hot-world spill write epochs.             | Presence leases (`30–90s` `[Speculation]`) prune ghost avatars automatically; backgrounded `SessionPool` slots carry idle-eviction leases (`15–60m` `[Speculation]`, snapshotting state to journal before eviction so 1,000-user hubs never OOM); `#2819` spill nodes hold short epoch-fenced write leases (`10–30s` `[Speculation]`) with NFSv4-style grace recovery. | Local server + friend over iroh: if friend's Wi-Fi drops, their session lease pauses/parks cleanly (snapshot retained in world journal) instead of holding turn/input locks forever; reconnecting restores from snapshot without data loss.                                                                                                                                                     |
| **4. Namespace Registrations & Discovery** (`IDEA-0009`, `IDEA-0040`, `#6277`, `pkarr`/DHT; `#10712` closed `2026-12-02`) | Global/upstream human-name pointers (`"chess"` → world ID), `pkarr`/DHT endpoint records, and public gallery listings.        | Global/upstream namespace claims MUST be leased (`24h–30d` `[Speculation]`, renewed automatically by active hosts or a Jini `LeaseRenewalService` member-relay backstop) so abandoned worlds/hosts self-prune from public directories and squatting requires active maintenance.                                                                                       | **Hard Local-First Invariant:** **Local petnames (`id-core/src/petname.rs`) and pinned local bookmarks NEVER expire.** Only _cached remote upstream opinions_ carry freshness leases (`stale-while-revalidate` when offline, clearly badged `"offline cached"`—never erasing a user's ability to enter a friend's locally reachable world!).                                                    |

**Delegated Renewal (`LeaseRenewalService`) for Local-First Peers:** Just as Jini `LE.3.2` solved the sleeping-laptop problem, a user hosting a personal world on a laptop that sleeps overnight can optionally grant a narrow, single-purpose `lease.renew` capability to a friend's always-on machine or community member-relay (`id-sync/src/relay_gate.rs`) to keep their discovery/namespace lease alive for a bounded grace window (e.g., 7 days `[Speculation]`), with zero ability for that relay to mutate world data or forge identity! If the laptop never returns, the renewal service's own outer lease expires and the network self-heals completely.

---

## 5. Other Lineages Worth a Pass

### 5.1 HyperCard (Bill Atkinson, Apple, 1987–1998)

- **What it did:** Shipped free with every Macintosh and democratized software creation by letting ordinary teachers, artists, and hobbyists build interactive databases, adventure games (_Myst_ began in HyperCard!), educational tools, and multimedia apps via a smooth **authoring gradient** from passive reader to active programmer.
- **Concrete mechanism:**
  1. **Stacks / Cards / Backgrounds:** Every HyperCard document is a **Stack** containing ordered **Cards**; Cards share reusable **Backgrounds** (common layout fields, graphics, and scripts) while holding per-card text and buttons.
  2. **HyperTalk Message-Passing Hierarchy:** Every user event (`mouseUp`, `openCard`, `keyDown`) bubbles deterministically up a fixed spatial/containment chain: **`Button/Field → Card → Background → Stack → Home Stack → HyperCard Engine`** (unless handled without `pass`). Scripts used readable English-like syntax (`on mouseUp / go to next card / end mouseUp`).
  3. **Five-Tier Authoring Gradient (User Levels 1–5):** Users adjusted a single Preferences slider from **1: Browsing** (read-only) → **2: Typing** (edit card text) → **3: Painting** (draw pixels) → **4: Authoring** (create/move buttons and fields visually) → **5: Scripting** (open any button's HyperTalk script, edit, and run immediately).
  4. **Why lack of network/graph links limited it:** HyperCard cards could jump only to another card in a local file (`go to card "Menu" of stack "Notes"`). There was no global network URI, no multi-user replication, no typed cross-document hypergraph (unlike NoteCards), fixed 512×342 monochrome cards for years, and Apple's strategic neglect allowed the networked World Wide Web (HTTP/HTML) to sweep past it—even though HTML sacrificed HyperCard's effortless authoring gradient!
- **What ID should steal:**
  - **The 5-Level Authoring Gradient (`IDEA-TA-06`):** Give ID users a frictionless ladder inside the _same_ running world: Browse/Play → Annotate/Post → Customize Layout/Tilesets (`id-layout` + Track F user sprites) → Visual/Declarative Rules (DragonSpeak/HyperCard triggers) → Pure Roc Scripting (inspecting and forking the live world's pure Roc source via `IDEA-0043`).
  - **Structured containment event-bubbling:** Clean fallback routing of UI/layout commands from leaf app → enclosing layout pane → workspace shell without ambient globals.
- **What ID should avoid:**
  - **Local-only file silos without graph URIs or P2P sync:** Every ID card/note/world object MUST carry a stable `id://` URI (`IDEA-0019`) and sync natively across peers.
  - **English-like ambiguous parsing at scale:** HyperTalk's loose English syntax hit a maintainability wall for large apps; use declarative UI/rules at the entry tier and strongly typed pure Roc for full programs.
- **Authoritative citations:**
  - Danny Goodman (1987), _The Complete HyperCard Handbook_, Bantam Books; Apple Computer (1993), _HyperCard Script Language Guide: The HyperTalk Language_, Addison-Wesley `[Bibliographic reference; archive.org mirror returned HTTP 404 on VM]`.

---

### 5.2 OpenDoc and Cyberdog (Apple / Component Integration Labs, 1992–1997)

- **What it did:** Challenged monolithic applications ("word processor", "spreadsheet", "web browser") with **document-centric compound components**: a single living document could embed arbitrary live **Parts**—editable text, a live spreadsheet, a 3D chart, and an embedded **Cyberdog** web browser or email viewer—seamlessly inside one canvas with **in-place activation**. _(Direct historical prior art for ID's recursive `id-layout` and `CompositionMode::{Embed, Integrate}`!)_
- **Concrete mechanism:**
  1. **`ODPart` & In-Place Activation:** Every document region ("Frame") delegates rendering, event handling, and persistence to a registered Part Editor (`ODPart`). Clicking inside an embedded spreadsheet frame **activates it in place**—swapping the top menu bar, toolbars, and keyboard focus smoothly to the spreadsheet editor while keeping the surrounding document live and visible.
  2. **Bento Container Storage Format:** Rather than forcing flat files, OpenDoc stored heterogeneous nested parts inside a single structured multi-stream object container (**Bento**), allowing each part to serialize its own typed value streams, cross-part links, and versioned metadata atomically in one file.
  3. **SOM (System Object Model):** Used IBM's language-neutral binary object ABI (SOM/CORBA-aligned) so C++, Pascal, and scripting parts could call across component boundaries without brittle C++ vtable lock-in.
  4. **Cyberdog (1996):** Apple's full internet suite (HTTP browser, SMTP/POP mail, NNTP news, FTP, Notebook bookmarks) built entirely as composable OpenDoc parts—so users could drag a live web page or live mail inbox straight into a research report!
  5. **Why it failed:** (a) **Heavyweight resource footprint**—loading SOM + multiple part editors simultaneously exhausted 8–16 MB 1990s desktop RAM; (b) **No fault or capability isolation between parts**—all parts ran in-process in one shared address space, so one buggy or malicious part crashed or corrupted the host document; (c) **ABI/tooling complexity** and Apple's 1997 NeXT pivot killed vendor support.
- **What ID should steal:**
  - **Document-centric compound embedding + Cyberdog-style protocol-viewer composability:** ID's already-shipped `id-layout` meta-app + `<embed-slot kind="wasm|app">` + `html-viewer`/`gopher-viewer`/`gemini-viewer`/`obsidian`/`sheets`/`default-view` IS Cyberdog reborn cleanly!
  - **Explicit Focus, Menu, Shortcut & Serialization Contract for Embedded Parts (`IDEA-TA-07`):** Formalize OpenDoc's best ergonomics—focus transfer, toolbar/command-palette merging, crash containment, and Bento-like whole-compound-document export (`IDBUNDLE` graph+blob closure)—on top of ID's strict WASM/process isolation (`CompositionMode::Embed` vs `CompositionMode::Integrate` in `pkgs/id/crates/id-caps/src/composition_purity.rs`)!
- **What ID should avoid:**
  - **In-process shared-address-space component embedding without fault/capability boundaries:** Never let an embedded child crash or read memory from its enclosing pure layout host (`ISOLATION_BOUNDARY_VIOLATION` in `composition_purity.rs:40` directly fixes OpenDoc's fatal flaw!).
  - **Heavyweight CORBA/SOM binary ABI bloat:** ID's lean `WorldSurface::Semantic` JSON/postcard + import-free `wasm32` ABI stays tiny (kilobytes, not tens of megabytes per part).
- **Authoritative citations:**
  - Apple Computer (1995), _OpenDoc Programmer's Guide for the Mac OS_, Addison-Wesley; Kurt Piersol (1994), "A Close-Up of OpenDoc," _BYTE_, 19(3):183–188; Jed Harris & Ira Ruben (1993), _Bento Specification Rev. 1.0d5_, Apple Computer `[Bibliographic reference; archive.org / bitsavers paths returned HTTP 404 on VM]`.

---

### 5.3 Croquet and Open Cobalt (Kay, D. A. Reed, Raab, D. P. Reed, Lombardi, 2002–2010; Modern Croquet)

_(Extends `pkgs/id/book/research/research-clients.md` L65 and `doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/...md` §3.3.)_

- **What it did:** Demonstrated bit-identical **late-bound P2P replicated 3D worlds** where every participant's machine independently executes the exact same deterministic world computation—no central game-logic server at all—and **Open Cobalt** linked independent user-hosted Squeak/Smalltalk 3D spaces together via live 3D visual portals.
- **Concrete mechanism:**
  1. **TeaTime Replicated Computation & Pseudo-Time Reflector/Router:** Every replicated world object ("Island") executes strictly deterministically on every joined peer driven by a discrete **virtual pseudo-time clock** (never local wall-clock `Date.now()` or unseeded `Math.random()`). When a user acts, their client sends a tiny input event to a lightweight stateless **Reflector / Router** (using a two-phase Paxos-like or single-reflector sequencer). The Reflector **never runs application logic**—it only stamps each event with a monotonic virtual timestamp and echoes it to all peers in identical order, plus periodic heartbeat ticks.
  2. **Late-Bound Snapshot + Replay Join:** When a new peer joins a live Island mid-session, an existing peer serializes a deterministic state snapshot at virtual timestamp $T$ (hashed for integrity) and hands it to the newcomer; the newcomer loads snapshot $T$ and replays all Reflector-stamped messages $> T$ to converge bit-for-bit with everyone else.
  3. **Model/View Strict Split (Modern Croquet):** Replicated `Model` code runs identically across all peers with zero side effects; local `View` code subscribes to model events and renders asynchronously at the local device's native frame rate (already cited in `research-clients.md` L65!).
- **What ID should steal:**
  - **Stateless Input-Reflector Mode for Pure/Journal-Pure P2P Worlds (`IDEA-TA-13`):** Because ID's pure Roc and Journal-Pure (`IDEA-0451` Levels 1–3) games/worlds are _already deterministic_!—a lightweight iroh relay or friend's laptop can act as a tiny Croquet-style input sequencer/reflector for multiplayer games without needing heavy server compute, cutting hub CPU cost dramatically while preserving exact replayability (`IDEA-0456` time-travel debugging)!
  - **Snapshot-$T$ + Journal-Tail Replay for Fast Join:** Matches ID's `session_checkpoint.rs` + graph-native journal `latest_id` checkpoint contract (`IDEA-0449`), letting late joiners skip replaying a 1-million-event history from genesis.
- **What ID should avoid:**
  - **Mandating bit-identical determinism globally across all ID worlds (preserving `#5989` §3.3 verdict):** Impure worlds (Track G Levels 4–6: external fetches, hidden-information card games like Poker where clients must NOT hold the whole deck state!, or floating-point-divergent native engines) cannot run purely client-replicated—they need host-authoritative execution (`id-worlds`). Furthermore, full client replication breaks **hidden-information games** unless private state stays server-side or encrypted.
- **Authoritative citations:**
  - Croquet Open-Source Repository (`README.md` verified HTTP 200 / `gh api`): https://github.com/croquet/croquet
  - Cross-ref: `pkgs/id/book/research/research-clients.md` L65; `doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/...md` §3.3.
  - David A. Smith, Alan Kay, Andreas Raab & David P. Reed (2003), "Croquet — A Collaboration System Architecture," _Proceedings of C5 2003_, IEEE, pp. 2–9 `[Bibliographic reference; full text not fetched on VM]`.

---

### 5.4 Plan 9 from Bell Labs (Pike, Presotto, Thompson, Trickey, Winterbottom, 1989–1995)

- **What it did:** Redesigned Unix from first principles for distributed computing around three radical, interlocking mechanisms: (1) **every resource is a synthetic filesystem**, (2) **one minimal 14-message RPC protocol (9P / 9P2000)** accesses local and remote resources identically, and (3) **every process owns a private, dynamically composable namespace** built with `bind`, `mount`, `unmount`, and `rfork`.
- **Concrete mechanism** _(verified directly against Plan 9's `9.html`, `names.html`, and `intro(5)` on `9p.io`)_:
  1. **Everything is a File (Synthetic Filesystems):** Network stacks (`/net/tcp/clone`), process control (`/proc/<pid>/ctl`), graphics/windowing (`/dev/draw`, `/dev/wsys` — allowing Rio, the window manager, to nest recursively inside itself simply by re-binding `/dev/draw` and `/dev/cons`!), and user-space service rendezvous (`/srv`) are all hierarchical file trees exposed by user-space or kernel file servers.
  2. **9P2000 Wire Protocol (`intro(5)`):** A tiny, orthogonal RPC protocol over any reliable byte stream: `Tversion`, `Tauth`, `Tattach`, `Twalk`, `Topen`, `Tcreate`, `Tread`, `Twrite`, `Tclunk`, `Tremove`, `Tstat`, `Twstat`, `Tflush` (plus `R*` replies). Clients hold opaque 32-bit **`fid`** handles referencing walked files; servers identify unique file versions via 13-byte **`qid`** tuples (`type[1] vers[4] path[8]`) enabling clean cache validation.
  3. **Per-Process Private Namespaces (`names.html`):** Every process (or process group via `rfork(RFNAMEG)` to copy or `rfork(RFCNAMEG)` to start with a blank namespace!) maintains its own **mount table** mapping path prefixes to 9P channels:
     - `mount(fd, afd, old, flags, aname)` attaches an authenticated 9P service onto path `old`.
     - `bind(new, old, flags)` re-maps one local path onto another using **union directory flags**: **`MREPLACE`** (replace target), **`MBEFORE`** (prepend in union lookup order), **`MAFTER`** (append in union lookup order), and **`MCREATE`** (designate which layer of a union directory receives new file creations).
     - **Capability-by-namespace construction:** If a process's private namespace never mounts `/net`, it _cannot name or reach the network_; if `/tmp` is mounted to an in-memory per-user scratch server, it _cannot see any other user's files_—zero root-level `chroot` hacks or brittle path ACLs needed!
- **What ID should steal:**
  - **Per-session/per-world private namespace mount tables unifying Track D capability composition AND Track B operator-chosen storage abstraction** (full architectural design in §5.5 below!).
  - **Recursive Rio-style UI/surface virtualization:** Just as Plan 9's Rio ran recursively inside a Rio window by re-binding `/dev/draw`, ID's pure `layout` meta-app (`CompositionMode::Embed`) can run recursively inside another layout simply by giving each embedded child its own virtualized `Surface` mount!
  - **Union directories (`MBEFORE`/`MAFTER`) for Track F user-supplied sprite/tileset overrides:** Mount the user's validated sprite blob directory `MBEFORE` the app's default asset directory—the app reads `/assets/tiles/hero.png` unchanged and stays pure!
- **What ID should avoid:**
  - **Untyped string-parsed control files (`ctl` files) for complex structured capability contracts:** Writing free-text strings like `"connect 1.2.3.4!80"` to `/net/tcp/clone` sacrifices static schema verification; ID should keep **Plan 9's namespace-table topology and mount algebra** while preserving **strongly typed Rust/Roc/WIT capability ports** (`IDEA-0014`, `id-caps`) instead of untyped ASCII `ctl` parsing!
  - **Assuming low-latency LAN RTTs for every chatty `Twalk`/`Tread`:** 9P's fine-grained per-read chatter struggled on high-latency WANs; combine Plan 9's namespace model with NFSv4 `COMPOUND` / Falcor path-set batching (`IDEA-0015`) and local content-addressed blob caching.
- **Authoritative citations:**
  - Rob Pike, Dave Presotto, Sean Dorward, Bob Flandrena, Ken Thompson, Howard Trickey & Phil Winterbottom (1995), _Plan 9 from Bell Labs_ (verified HTTP 200): https://9p.io/sys/doc/9.html
  - Rob Pike, Dave Presotto, Ken Thompson, Howard Trickey & Phil Winterbottom (1992/1993), _The Use of Name Spaces in Plan 9_ (`bind`, `mount`, `rfork`, `MBEFORE`/`MAFTER`/`MCREATE`, verified HTTP 200, 49,731 bytes fetched): https://9p.io/sys/doc/names.html
  - Plan 9 Manual Section 5, _`intro(5)` — Introduction to the Plan 9 File Protocol, 9P_ (`Tversion`, `Tattach`, `Twalk`, `fid`, `qid`, verified HTTP 200, 19,696 bytes fetched): https://9p.io/magic/man2html/5/intro

---

### 5.5 Mandatory Deep Architectural Evaluation: Plan 9 Per-Process Namespaces Applied to ID (Track D Capability Composition + Track B Storage Abstraction)

Today in `developing-today/code` `main`, `pkgs/id/crates/id-worlds/src/world_storage.rs:9-12` explicitly documents a flat filesystem layout (`<dir>/journal.jsonl`, `<dir>/modules/<blake3>.wasm`), while `PROMPT.md` §Track B and §Track D state two requirements that look separate on the surface—and are **actually the exact same Plan 9 mechanism**:

1. **Track D (Capability Composition into Custom Platforms):** _"A terminal platform that additionally supports direct HTTP calls from Roc apps (`curl` a specific address set); a platform with file access isolated per user, per world, or per world-user pair; a world that uses both file and HTTP access, composing the two. On the server side, the platform must be able to automatically generate the exact capability combination a world declares, and hand the app exactly that — no more."_
2. **Track B (Operator-Chosen Storage Abstraction):** _"Apps should almost never name file locations. Operators choose where and how data is stored; apps express needs ('a durable append-only journal,' 'a blob of at most N bytes,' 'a scratch area for this session') and the platform satisfies them from the operator's configuration. Only exceptional worlds may demand a specific location — and that demand must be a declared capability (see Track D), visible to clients before they connect."_

#### Concrete ID Private Session Namespace (`NamespaceTable`, Provisional `IDEA-TA-02`)

When an ID host (local laptop server OR 1,000-user cloud hub) instantiates a world/app session for `(world_id, user_id, session_id)`, it executes the exact equivalent of Plan 9's `rfork(RFCNAMEG)`—starting from a **strictly empty private namespace**—and mounts **only** the typed capability ports satisfied by the world's declared Track D capability-requirement expression (`IDEA-0446`), bound to the operator's chosen Track B store adapters (`IDEA-0014`):

```text
Session Private Namespace (constructed automatically by Platform Composer #14056):
  /surface/primary              -> Virtualized WorldSurface port (Web / TUI / Kitty+Companion / Gemini)
  /store/journal/world          -> JournalPort (operator binds: Local SQLite | Hub Redpanda+Turso | Flat JSONL)
  /store/blobs                  -> BlobPort (operator binds: Local iroh-blobs dir | S3/R2 bucket, max_bytes=50MB)
  /store/scratch                -> EphemeralKVPort (in-memory tmpfs, Lease-reclaimed on session exit)
  /store/files/user             -> ScopedFilePort (isolated strictly to /var/id/users/<user_id>/<world_id>/)
  /net/http/api.weather.gov     -> HttpFetchPort (attenuated strictly to host allowlist + GET-only + fuel cap)
  /assets/sprites               -> UnionMount([
                                     MBEFORE: UserBlobOverlay(validated against app constraints, Track F),
                                     MAFTER:  AppDefaultBlobBundle(content-addressed, read-only)
                                   ])
  /host/raw-path/<declared>     -> ONLY mounted if world declares explicit `host.fs.path` specialization
                                   (visible in Track D pre-flight IDEA-0447 & gated by user consent!)
```

#### Why This Plan 9 Synthesis Eliminates Entire Classes of Bugs Across Track B & Track D

1. **Automatic Custom Platform Composition (Track D):** Composing _"terminal + scoped `curl` + per-(world, user) file store"_ requires **zero hand-written bespoke Rust platforms**! The server-side Platform Composer (`#14056` / `IDEA-0296`) evaluates the world's `IDEA-0446` constraint expression, binds the corresponding typed port mounts into the session's `NamespaceTable`, and links the Roc guest's generated import table strictly to those mounted handles. Anything not mounted does not exist in the guest's universe (zero ambient authority, zero JEP 411 stack-walking!).
2. **Zero-Rewrite Hosting Portability (Track B + Track H `IDEA-0021`):** The app reads/writes `/store/journal/world` and `/store/blobs` via abstract typed port handles—never knowing or caring whether a single user on a laptop bound `/store/journal/world` to a local SQLite file, or a community hub bound it to Redpanda + S3 Parquet + per-tenant D1 (`#15538`). Moving a world from a laptop to a 1,000-user hub changes **only the operator's mount configuration**, zero lines of Roc app code!
3. **Clean Isolation Scopes (`per-user`, `per-world`, `per-world-user`):** Implemented trivially by parameterizing the mount's underlying prefix/partition key (`scope = User(u) | World(w) | WorldUser(w, u)`), exactly like Plan 9's per-process `/tmp` and `/srv` bindings.
4. **Union Overlays (`MBEFORE`/`MAFTER`) for Track F User Sprites/Tilesets & `Embed` Layouts:** User-supplied sprite patches mount `MBEFORE` read-only app defaults after passing static constraint validation (dimensions, format, byte ceiling)—preserving app purity (`IDEA-0451`) while letting users customize visuals seamlessly. Similarly, nested `CompositionMode::Embed` panes (`id-layout`) receive child namespaces derived with `rfork(RFCNAMEG)` (empty!) rather than inheriting parent mounts, making cross-pane ambient leaks mechanically impossible!
5. **Honest Escape Hatch for Exceptional Raw-Path Worlds:** If a specialized local utility (e.g., an Obsidian vault editor or local File Explorer) truly demands a concrete host directory path, it MUST declare a Track D specialization capability (`host.fs.path`, `IDEA-0447`), surfaced explicitly during client pre-flight before the session binds `/host/raw-path/...` (using `id-web`'s symlink-safe canonical confinement in `pkgs/id/crates/id-web/src/default_home/surface.rs` [`walk_confined_path`, `api_files_list`, `api_files_read`], `pkgs/id/crates/id-web/src/default_home_routes/apps_common.rs` [`confine_temp_dir`], and `pkgs/id/crates/id-web/src/default_home_routes/apps_interchange.rs` [`check_confined_write_target`, `read_confined_regular_file`, `write_confined_batch`]).

---

### 5.6 The Capability-Security Lineage: KeyKOS, E, and Joule

_(Coordinates with and extends `doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/...md` §1.1–1.2, `pkgs/id/book/research/research-authority.md` L24, and `doc/2026-11-08T13-20-00Z_research_id6014_ocapn_captp_watch/...md`.)_

#### A. KeyKOS (Norm Hardy, Tymshare / Key Logic, 1983–1988; CapROS)

- **What it did:** Built a commercially deployed, ultra-reliable pure object-capability microkernel for IBM/370 mainframes (later ported to x86/ARM as EROS and CapROS) featuring zero ambient authority, formal **mutual-suspicion confinement** via Factories, and **transparent system-wide atomic checkpointing**.
- **Concrete mechanism:**
  1. **Unforgeable Kernel Keys & 16-Slot Nodes:** Kernel memory consists strictly of 4 KB Pages and fixed **16-slot Nodes** holding kernel-protected **Keys** (capabilities). Every execution unit (**Domain**) holds its entire authority solely in its reachable Node/Key slots—there are no UIDs, no ACLs, no root user, and no global filesystem.
  2. **The Confused Deputy (Hardy 1988) & Factory / Constructor / Sense-Key Confinement:** Hardy formalized the **Confused Deputy** problem (a compiler given a billing-log path + a user's output path overwrote its own billing file because it exercised _both_ authorities ambiently without binding each path to its caller's capability). KeyKOS solved **mutual suspicion** (Alice wants Bob's proprietary algorithm to process her secret data, without Alice stealing Bob's code _and_ without Bob leaking Alice's data!) via the **Factory / Constructor**: Bob builds a Factory object sealed with his code and passes Alice a **Requestor's Key**. Before sending her secret data, Alice asks the trusted kernel's **Factory Verification / Discreetness Check** whether every external key inside Bob's Factory is strictly **sensory (read-only / Sense Key)** or explicitly declared—proving mathematically that the spawned instance has **zero covert write/exfiltration channels**!
  3. **Transparent Dual-Disk Checkpointing:** Every few minutes, KeyKOS atomically froze domain transitions momentarily, marked dirty pages copy-on-write, and flushed a consistent snapshot of all modified Pages and Nodes alternately to two checkpoint areas on disk—giving every application orthogonal persistence across power failures with zero application save-code.
- **What ID should steal:**
  - **KeyKOS Factory Discreetness Verification (`IDEA-TA-03`):** Directly maps onto ID's static capability scanner (`id-caps/src/used_caps.rs`, `IDEA-0001`) + Track G Purity Taxonomy (`IDEA-0451`)! Before a user passes sensitive private graph notes or credentials into a third-party Roc app/world (e.g., an AI summarizer or spreadsheet), ID's client pre-flight (`IDEA-0447`) acts as a **KeyKOS Factory Discreetness Verifier**—proving cryptographically from the signed app manifest + static WASM/Roc import closure that the app holds **zero exfiltration (`ExternalIo` / `StateWrite`) keys** (i.e., strictly `Pure` or `Sensory/Read-Only`!) so Alice can safely run Bob's code over Alice's secrets!
  - **Sense Keys (Transitive Read-Only Attenuation):** Attenuating a graph/directory capability into a **Sense Key** guarantees that _every object transitively reached through it_ is also strictly read-only—far stronger than shallow single-node read flags.
- **What ID should avoid:**
  - **Whole-machine monolithic memory checkpointing as the network sync model:** KeyKOS's orthogonal whole-RAM checkpointing works brilliantly on a single mainframe, but opaque binary memory images cannot merge across distributed P2P peers or survive schema upgrades cleanly (use signed graph journals `IDEA-0449` + selective session snapshots instead).
- **Authoritative citations:**
  - Norman Hardy (1988), "The Confused Deputy (or why capabilities might have been invented)," _ACM SIGOPS Operating Systems Review_, 22(4):36–38 (verified HTTP 200 PDF & HTML): https://www.cis.upenn.edu/~sga001/classes/cis331f19/resources/hardy88confused.pdf and http://www.cap-lore.com/CapTheory/ConfusedDeputy.html
  - KeyKOS Architecture Archive (`cap-lore.com`, verified HTTP 200): http://www.cap-lore.com/CapTheory/KK/
  - CapROS (open-source KeyKOS/EROS successor, verified HTTP 200): https://www.capros.org/
  - Norman Hardy (1985), "KeyKOS Architecture," _ACM SIGOPS OSR_ 19(4):8–25; Charles R. Landau (1992), "The Checkpoint Mechanism in KeyKOS," _IEEE IWOOOS '92_ `[Bibliographic reference; full text not fetched on VM]`.

#### B. E (Mark S. Miller, Chip Morningstar, Dan Bornstein, 1997–2006; _Robust Composition_)

_(Extends `doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/...md` §1.1 while strictly honoring the standing OCapN/CapTP watch rule in `doc/2026-11-08T13-20-00Z_research_id6014_ocapn_captp_watch/...md`.)_

- **What it did:** Synthesized Habitat's distributed virtual worlds with KeyKOS's object-capability theory into a distributed programming language (**E**), formally analyzed in Mark Miller's 2006 PhD dissertation _Robust Composition_—inventing **Vat event-loop concurrency**, **CapTP promise pipelining**, **Sealer/Unsealer** rights amplification, and the **Membrane** pattern for transitive revocation.
- **Concrete mechanism:**
  1. **Vat / Communicating Event-Loop Concurrency:** Each **Vat** is a single-threaded event loop hosting synchronous local objects; cross-vat calls use strictly asynchronous eventual-sends (`obj <- msg(args)`), returning a **Promise** immediately. This eliminates shared-memory mutex deadlocks and re-entrancy corruption structurally.
  2. **Promise Pipelining over CapTP:** A client sends messages directly to an _unresolved Promise_ (`(a <- getB()) <- doC()`), streaming both calls in a single network flight rather than waiting 2 RTTs—and supports **Three-Party Handoff** (Introduction) across mutually untrusting machines via cryptographically bound sturdy/live references.
  3. **Caretaker & Membrane Patterns (Miller 2006 §9):** While a **Caretaker** revokes a single forwarded reference, a **Membrane** wraps an entire boundary transitively: every object reference crossing _out_ of or _into_ a sub-world through the Membrane is automatically wrapped in a linked revocable proxy sharing one `revoke()` switch—flipping that single switch **instantly and transitively severs every capability ever exchanged across the sub-world boundary**, preventing stale leaked sub-references from surviving ejection or uninstall!
  4. **Sealer / Unsealer Pairs:** Capability-based analog of public-key sealing—an object seals a private claim (e.g., an effect receipt or currency mint proof) using a `Sealer`; only holders of the matching `Unsealer` can inspect it (`research-authority.md` L24).
- **What ID should steal:**
  - **Membrane Transitive Deep Revocation (`IDEA-TA-04`):** Directly extends `id-caps/src/composition_purity.rs` (`CompositionMode::Embed` / `Integrate`) and `#5989`'s revocation gap! When a user closes an embedded app, revokes a world's grant, or ejects a guest/agent, a Membrane wrapper over the session/embed boundary guarantees _every_ transitive capability handle derived during that session dies atomically in one operation—paired with Jini lease expiry (§4.6) as the defense-in-depth timeout!
  - **Vat Event-Loop Isolation per World:** Matches ID's single-threaded deterministic Roc/WASM world actor loop (`id-worlds/src/world_hub.rs`) communicating via async typed messages—zero lock contention inside guest code.
  - **CapTP / OCapN semantics kept wire-compatible without premature lock-in:** Strictly honor `#6014` (`T1`/`T2`/`T3` watch triggers) before committing to OCapN wire framing while preserving CapTP introduction/sturdyref semantics in ID invites (`#5751`, `IDEA-0023`, `IDEA-0064`, `IDEA-0313`).
- **What ID should avoid:**
  - **Relying solely on dynamic runtime Membranes without static compile-time capability ceilings:** Pure dynamic ocap makes it impossible to tell users _before connecting_ what a world might ask for; ID's static compile-time ceiling + pre-flight declaration (`IDEA-0001`, `IDEA-0447`) complements dynamic Membranes cleanly.
  - **Unbounded promise-pipelining complexity in v1 simple transports:** As `#5989` §1.1 and `federation.md` L81 note (citing Spritely's crossed-hello unresolved-promise bug in Polydraw), promise pipelining adds real debugging cost—adopt selectively where multi-hop latency demands it.
- **Authoritative citations:**
  - Mark S. Miller (2006), _Robust Composition: Towards a Unified Approach to Access Control and Concurrency Control_, PhD Dissertation, Johns Hopkins University (full text verified HTTP 200): https://papers.agoric.com/papers/robust-composition/full-text/
  - ERights.org Portal (verified HTTP 200): http://www.erights.org/
  - OCapN Specification Group (verified HTTP 200): https://ocapn.org/
  - Cross-ref: `doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/...md` §1.1; `doc/2026-11-08T13-20-00Z_research_id6014_ocapn_captp_watch/...md`.

#### C. Joule (Tribble, Miller, Hardy, Krieger, Agorics, 1995)

- **What it did:** Preceded E as a pure concurrent **dataflow object-capability language** built at Agorics specifically for distributed multi-party markets and mutually suspicious services, unifying fine-grained concurrency with capability-based resource accounting.
- **Concrete mechanism:** Instead of synchronous method calls, Joule decomposed every communication primitive into an unforgeable **Channel** split into two distinct capabilities: an **Acceptor** (read/receive end, held by a **Server**) and a **Distributor** (write/send end, passable freely to clients). A Server's entire behavior is defined purely by message-handling clauses over its Acceptors—there is no sequential thread state, no blocking call stack, and zero ambient authority. Channel capacity, message queueing, and computation rights were designed to be explicitly allocatable and analyzable directly from the capability reference graph.
- **What ID should steal:**
  - **Split Read/Write Capability Handles (Acceptor vs Distributor):** Separating _deposit/append_ authority from _read/list_ authority maps directly onto ID's private inbox profile (`IDEA-0179`), write-only journal appenders (`IDEA-0449`), and read-only observers/spectators in multiplayer games!
  - **Interface-visible resource & authority budgets:** Reinforces `#5988` / `#5989` §1.2—fuel and channel backpressure belong inside the typed capability interface, not hidden in global runtime defaults.
- **What ID should avoid:**
  - **Pure dataflow-only syntax for everyday app authors:** Joule's radical elimination of sequential control flow made ordinary sequential game/UI logic difficult to read and debug (which is why its own creators built E on top of sequential Vat turns!). Roc's pure functional expressions + explicit host task effects offer far superior ergonomics.
- **Authoritative citations:**
  - E. Dean Tribble, Mark S. Miller, Norman Hardy & David Krieger (1995), _Joule: Distributed Application Foundations_, Agorics Technical Report ADd03.4P (`MANUAL.B17.pdf` verified HTTP 200): http://www.erights.org/history/joule/MANUAL.B17.pdf
  - Cross-ref: `doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/...md` §1.2.

---

### 5.7 Inform and Twine (Authoring Worlds as Text & Portable Semantic I/O)

#### A. Inform 6 / Inform 7, Z-Machine, and Glulx + Glk (Graham Nelson, 1993 / 2006; Andrew Plotkin, 1999)

- **What it did:** Enabled tens of thousands of writers and game designers to author deeply simulated interactive-fiction worlds that run unchanged for **40+ years** across every OS, terminal, web browser, handheld, and screen reader on Earth.
- **Concrete mechanism:**
  1. **Inform 6 & Inform 7 Rule-Based World Modeling:** Inform 6 offered a compact object-oriented world-model compiler; **Inform 7** pioneered declarative, rule-based natural-language modeling (`"The brass lantern is in the Cellar. Instead of going north from the Cellar when the lantern is unlit: say 'It is pitch black.'"`) compiling down to Inform 6 and then into portable VM bytecode, organizing world physics into composable **Rulebooks** (`Before`, `Instead`, `Check`, `Carry out`, `After`, `Report`) with deterministic specificity ordering!
  2. **Z-Machine (Infocom 1979) & Glulx (Plotkin 1999) + Glk Portable I/O:** The **Z-Machine** (64 KB–512 KB compact stack VM with standardized **Quetzal** portable save-file format so a save created on a 1985 Apple II loads cleanly in a 2026 browser!) proved that a tiny, frozen VM specification yields multi-decade archival longevity. **Glulx** lifted the Z-Machine to a clean 32-bit VM and decoupled **all I/O into Glk**—a strictly **semantic I/O abstraction** defining logical text-buffer windows, text-grid windows, graphics/sound capabilities (`gestalt` capability queries!), hyperlinks, and line/char input events. Every platform (ncurses terminal, screen reader, native GUI, browser JS/WASM) implements a Glk frontend; games query `glk_gestalt(gestalt_Graphics, 0)` to degrade gracefully when graphics/sound are absent!
- **What ID should steal:**
  - **Glk `gestalt` Pre-Flight & Graceful Semantic Degradation (`IDEA-TA-12`):** Glk is the single closest historical ancestor to ID's `WorldSurface::Semantic` + `Ui.roc` + `id-render` lowerers (`IDEA-0357`) and Track D capability queries (`IDEA-0446`, `IDEA-0447`)! Adopting Glk's strict semantic window taxonomy (flowing text buffer vs fixed-grid canvas vs graphic/media slot) + explicit `gestalt`-style capability probes guarantees **screen-reader accessibility** (Track I) and terminal/Gemini/Gopher parity automatically.
  - **Quetzal-style Portable, Versioned Save/Journal Snapshots:** Ensures a world saved in 2026 still loads cleanly in 2036 across completely different host implementations (`IDEA-0010`, `IDEA-0449`).
  - **Inform 7 Rulebooks (`Check` / `Carry out` / `Report`):** Clean separation between _validation_, _state mutation_, and _presentation output_—an ideal pedagogical pattern for Phase 3's ID App Development chapter!
- **What ID should avoid:**
  - **Fragile natural-language syntax ambiguity for general-purpose apps:** Inform 7's English syntax delights fiction authors but frustrates debugging complex data structures; keep natural/declarative rules as a bounded authoring layer over Roc's unambiguous type system.
- **Authoritative citations:**
  - Graham Nelson, _Inform 7 Official Core Repository_ (verified via `gh api`): https://github.com/ganelson/inform
  - Graham Nelson et al., _The Z-Machine Standards Document v1.1_ (verified HTTP 200): https://inform-fiction.org/zmachine/standards/z1point1/index.html
  - Andrew Plotkin, _Glulx: A 32-Bit Virtual Machine for Interactive Fiction_ (verified HTTP 200): https://eblong.com/zarf/glulx/Glulx-Spec.html

#### B. Twine (Chris Klimas, 2009–present)

- **What it did:** Lowered interactive world and hypertext-story creation to near-zero friction—spawning a massive indie creative renaissance by turning a visual node-and-link passage map into a **single self-contained, zero-server HTML file** publishable anywhere.
- **Concrete mechanism:** Authors create named **Passages** connected by wiki-style links (`[[Open the door->Hallway]]`) arranged on a 2D visual spatial canvas (echoing NoteCards' Browser card!). At compile time, Twine embeds the passage graph as structured HTML `<tw-passagedata>` elements bundled with one pluggable **Story Format** runtime (**Harlowe**, **SugarCube**, **Chapbook**) into a **single portable `.html` artifact** (standardized under `iftechfoundation/twine-specs`) that runs completely offline in any browser with zero server, zero build toolchain, and trivial "View Source → Import back into Twine" remixability!
- **What ID should steal:**
  - **Zero-Friction Single-Artifact Export & View-Source Remixability:** Every pure ID world/story/app should export cleanly to a self-contained portable artifact (both `IDBUNDLE` for ID hosts AND standalone zero-server HTML/WASM bundle for web sharing, strengthening Track F "website equivalents" and `IDEA-0043` share-and-fork!).
  - **Visual Passage-Graph Authoring directly over the ID Graph:** Letting non-programmers author interactive narrative/wiki/choose-your-own-adventure worlds straight inside ID's Obsidian-style Graph Explorer (`#14037`) turns the graph UI itself into a Twine-class creation studio.
- **What ID should avoid:**
  - **Unisolated story-format JS `<script>` macros without capability bounds:** SugarCube/Twine HTML files execute arbitrary JavaScript with full browser origin authority; ID's exported/hosted Twine-like worlds must stay strictly inside pure/journal-pure Roc sandboxes unless extra capabilities are explicitly declared.
- **Authoritative citations:**
  - Chris Klimas, _Twine 2 Source Repository_ (verified HTTP 200): https://github.com/klembot/twinejs
  - Interactive Fiction Technology Foundation, _Twine Specifications_ (verified via `gh api`): https://github.com/iftechfoundation/twine-specs

---

### 5.8 Brief Cross-Reference Pointer: Fantasy Consoles (Covered in Depth by Track F)

**PICO-8**, **TIC-80**, **WASM-4**, and **Pyxel** represent the modern convergence of three Track A lineages: **Core War's** fixed-budget symmetric machine, **Z-Machine / HyperCard's** self-contained shareable cartridge + built-in live code/sprite/map editors, and **KeyKOS/WASI's** tiny, fixed, non-ambient capability surface (e.g., WASM-4's strict 64 KB linear RAM, 160×160 4-color framebuffer, 4-channel audio, 1 KB persistent disk, zero OS imports). Because Track F owns the full emulator and fantasy-console technical audit (`IDEA-0453`, `PROMPT.md` §Track F), Track A simply records the historical link: **fantasy consoles are the cleanest minimal conformance tests of ID's capability-declaration and custom-platform-composition machinery** (`IDEA-0446`, `IDEA-0447`, `IDEA-TA-02`).

---

## 6. Heavy-Use + Local-First P2P Architectural Synthesis (`PROMPT.md` §0 Invariant)

Every architectural choice distilled from Track A must hold simultaneously across **both** regimes mandated by `PROMPT.md` §0:

- **Regime A (Heavy-Use Hub):** Hundreds of routine concurrent users, thousands at peak, terabytes of graph + blob data, serious sustained bandwidth, scaling both up and out.
- **Regime B (Local-First P2P):** A single user hosts a simple server on their own laptop/desktop and invites a friend by iroh node ID / ticket with **zero central infrastructure in the path**.

| Historical Failure Mode Avoided                                                                                                                                                      | Adopted Mechanism (Lineage)                                                                                                                                                                                                                     | Heavy-Use Hub Requirement (100s–1,000s users, TB scale)                                                                                                                                                                                                                                                                                    | Local-First P2P Requirement (Local host + iroh friend ticket, 0 central infra)                                                                                                                                                                                         | ID Verification / Measurement Hook                                                                                                                                   |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Eternal grants, zombie locks, stale directory ghosts** (SL `PERMISSION_DEBIT`, NFS `lockd`, BBS `.LCK`, UO abandoned houses)                                                       | **Jini Distributed Leasing** (`LE.1–LE.4`: `Lease.DURATION`, `LeaseMap`, `LeaseRenewalService`) + **NFSv4 Epoch Fencing** (§4.6, `IDEA-TA-01`)                                                                                                  | Batched `LeaseMap` renewal (`O(1)` keepalive RPCs per peer); idle `SessionPool` eviction to journal snapshots; epoch-fenced spill failover (`#2819`/`#7572`); public registry/namespace TTLs auto-prune dead hosts. `[Speculation: <5% hub CPU overhead for 10k active leases]`                                                            | Local owner's graph, keys, and **local petnames NEVER expire**. Offline laptop optionally delegates discovery renewal to a friend/member relay (`LeaseRenewalService`) with zero mutation power; friend reconnect negotiates fresh session lease in 1 RTT.             | Lease expiry, clock-skew (+/- 24h peer clock offset), delayed old-epoch write rejection, and offline-petname survival fixtures.                                      |
| **Ambient authority, stack-walking collapse, storage lock-in** (Java JEP 411/486, LambdaMOO `caller_perms()`, GMod global `_G`)                                                      | **Plan 9 Per-Process Private Namespaces** (`rfork(RFCNAMEG)`, `bind`/`mount`, `MBEFORE`/`MAFTER`) + **KeyKOS Discreet Factories** + **E Membranes** (§5.5, `IDEA-TA-02..04`)                                                                    | Server-side Platform Composer (`#14056`) auto-generates minimal per-(world, user) mount tables backed by operator-chosen hub stores (Turso/D1/Redpanda/S3/Parquet); Membrane revocation cuts all transitive handles atomically on eject/revoke.                                                                                            | Identical Roc app mounts `/store/journal/world` & `/store/blobs` onto a local SQLite file + local `iroh-blobs` directory on the user's laptop with zero app code changes; `Pure`/Sensory Factory check lets users run untrusted friend apps over private notes safely. | `IDEA-0021` peer/hosted equivalence fixture running one app unchanged across local SQLite mount vs hub S3/stream mount; Membrane transitive-revocation torture test. |
| **WORA illusion & silent platform divergence** (Java AWT/Swing, VRChat Quest/PC split, NeWS proprietary lock-in)                                                                     | **Inform Glk `gestalt` semantic I/O** + **Honest Platform Specialization & Client Pre-Flight** (`IDEA-0447`, `IDEA-TA-12`)                                                                                                                      | Hub advertises exact world specialization manifest + required/optional capability expressions (`IDEA-0446`); clients across web, Kitty+Companion (`IDEA-0448`), TUI, Gemini, and mobile see exact behavioral differences pre-connect.                                                                                                      | Local laptop server emits the exact same pre-flight manifest over iroh ticket handshake—a friend connecting over SSH/terminal knows immediately if a world uses an HTML-only or local-folder specialization.                                                           | Pre-flight conformance matrix testing identical vs specialized worlds across all 8 platform forms.                                                                   |
| **O(N²) broadcast storms, single-tick lag machines, GPU/RAM client crashes** (SL sim-grid lag, Minecraft 20Hz TPS collapse, VRChat crasher avatars, GMod 4GB joins)                  | **EverQuest Zoning + Instancing**, **Minecraft 16×16 Anvil Chunks**, **Habitat Thin-Delta Protocol**, **VRChat Performance Ranks & Safety Shields**, **Croquet Reflector** (`IDEA-0034`, `IDEA-0457`, `IDEA-TA-05`, `IDEA-TA-09`, `IDEA-TA-13`) | Spatial/room/topic interest culling caps per-client fan-out at `O(local_interest)`; hot worlds escalate from single actor → topic shards → sibling zone-worlds (`IDEA-0034`) + ephemeral private instances; static Performance Rank ceilings protect clients; Screeps-style average+burst fuel buckets (`IDEA-0410`) prevent lag machines. | A laptop hosting 2–16 friends uses the exact same chunked state + thin semantic deltas (or zero-server-compute Croquet reflector mode for deterministic pure games!), using minimal laptop RAM/CPU and bounding join download bytes via Performance Ranks.             | `#5685` / `#13088` 10× and 100× hub benchmarks (victim p99 ≤ 1.10× calm) + low-end terminal/mobile client Performance Rank enforcement test.                         |
| **Offline divergence, central network choke points, replay loops** (PLATO/Habitat central mainframe, FidoNet Policy4 central nodelist)                                               | **FidoNet `FTS-0001` `MSGID`/`SEEN-BY`/`PATH`**, **QWK Offline Bundles**, **Alto/Ethernet Local-First Sovereignty** (`#13889` `IDBUNDLE`, `#9145`, `IDEA-TA-10`)                                                                                | Member relays (`id-sync/src/relay_gate.rs`) forward signed chained frames with cryptographic hop trails & duplicate/loop suppression across federated hubs without a single root server; delta snapshots (`NODEDIFF`) sync public discovery indexes.                                                                                       | Two friends on flaky links or air-gapped networks exchange signed QWK-style `IDBUNDLE` delta packets carrying unread threads/turns and return signed reply batches cleanly—converging via signed causal history (`IDEA-0005`/`IDEA-0006`) with zero hub required.      | Round-trip sneakernet `IDBUNDLE` loop-rejection & duplicate-coalescing tests (`#9145`).                                                                              |
| **Constitutional governance & UGC moderation crises** (LambdaMOO Mr. Bungle, Habitat theft/inflation, SL bank collapse, There.com manual queue bottleneck, Roblox Toolbox backdoors) | **LambdaMOO Charter/Appeals**, **PennMUSH `@lock`/`@power`**, **Second Life Parcel Capability Domains (`#6015`)**, **World-Local Moderation Libraries (`IDEA-0414`)** (`IDEA-TA-08`, `IDEA-TA-14`)                                              | Community hubs and public worlds parameterize moderation libraries (publish-first vs There-style pre-approval), parcel capability domains (`#6015`), declarative `@lock` admission expressions, static `used_caps` library audits, and transparent appeal/emergency logs.                                                                  | A user hosting a private world for friends runs zero central moderation overhead—using simple local `@lock`/petname admission while retaining the exact same exportable world charter if their small world later grows into a public community hub!                    | World-migration test proving a private P2P world mounts unchanged onto a moderated public hub by attaching a moderation pack (`IDEA-0401`).                          |

---

## Ideas for the inventory

### Updates to Existing Phase 0 Entries (IDEA-0001..0457)

The following existing Phase 0 entries in `pkgs/id/book/research/idea-inventory.toml` are directly strengthened, refined, or unblocked by Track A's historical and mechanical findings—**update these in place during Phase 2 rather than creating duplicate entries**:

| Existing ID               | Phase 0 Title                                                                   | Concrete Track A Refinement / Cross-Reference to Append in Phase 2                                                                                                                                                                                                                |
| ------------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0001`               | Capability model: requested vs discovered-used sets                             | Cross-link **Interlisp Masterscope** (interactive whole-graph reachability queries) and **KeyKOS Factory Discreetness** (static proof of zero exfiltration channels before feeding private user data to untrusted apps); link `IDEA-TA-03` and `IDEA-TA-11`.                      |
| `IDEA-0009`               | Namespace resolution contract                                                   | Incorporate **Jini Distributed Leasing (§4.6)** for global/upstream namespace TTLs (`IDEA-TA-01`) while enshrining the **hard local-first invariant** that local petnames (`IDEA-0146`) never expire; warn explicitly against **FidoNet Policy4** single-root governance lock-in. |
| `IDEA-0014`               | Store port boundaries: separate ports per store kind, no flattening             | Pair store ports directly with **Plan 9 per-process private namespace mount tables** (`IDEA-TA-02`, §5.5) so apps address logical mount points (`/store/journal`, `/store/blobs`, `/store/scratch`) while operators bind concrete backends cleanly across laptop vs hub shapes.   |
| `IDEA-0023`               | Long-term path to decentralised capabilities (OCapN/keyhive direction)          | Record explicit mechanical lessons from **KeyKOS** (Sense Keys, Factories), **E** (Membranes `IDEA-TA-04`, Vats), and **Joule** (split Distributor/Acceptor channels) while preserving `#6014` (`T1`/`T2`/`T3`) OCapN stability watch discipline.                                 |
| `IDEA-0034`               | Hot-world sharding escalation ladder                                            | Ground escalation rungs in **Meridian 59** room scoping, **Ultima Online** shard/region handoffs, **EverQuest** static zoning + dynamic ephemeral instancing, and **Minecraft** 16×16 Anvil chunks (`IDEA-TA-09`).                                                                |
| `IDEA-0037`               | Grant lifecycle: pending holds, fingerprint registry, clawback & shortfall debt | Cite **Second Life `PERMISSION_DEBIT` (`0x00002`)** scam postmortem as hard evidence requiring every financial/debit grant to carry an explicit **amount ceiling + Jini lease TTL** (`IDEA-TA-01`).                                                                               |
| `IDEA-0043`               | Program ecosystem ladder v1: share and fork                                     | Incorporate **Twine's** zero-friction single-artifact export/view-source remixability and **Roblox Toolbox's** `require(assetId)` backdoor lesson (mandatory static `used_caps` scan on import/fork).                                                                             |
| `IDEA-0174`               | Native-spill write lease protocol (`#2819`)                                     | Unify `#2819`'s epoch-fenced write lease as the `LeaseDomain::WriteEpoch` profile inside the generalized **Jini Distributed Leasing** substrate (`IDEA-TA-01`) alongside NFSv4 RFC 7530 crash-recovery grace periods.                                                             |
| `IDEA-0247`               | Agents as citizens: roles, grants and persistent quota ledgers                  | Align `id-caps/src/agent_delegation.rs` (`MIN=900s`, `DEFAULT=3600s`, `MAX=14400s`) with the unified `id-lease` wire contract (`Lease.DURATION`, batched `LeaseMap` renewal, `IDEA-TA-01`).                                                                                       |
| `IDEA-0254` / `IDEA-0255` | Dynamic user functions and hot-swap (`#5964`)                                   | Ground in **Meridian 59 Blakod** hot-patching, **Smalltalk/Interlisp** live editing (strictly journaled, never opaque mutable `.image` drift!), and **VRChat Udon** API-allowlist sandboxing.                                                                                     |
| `IDEA-0296`               | Feature-composition & Roc composer (`#14056`)                                   | Adopt **Plan 9 `rfork(RFCNAMEG)` + `mount`/`bind` private namespace assembly** (`IDEA-TA-02`) as the runtime/compile-time composition model generating exact minimal custom platforms from `IDEA-0446` declarations.                                                              |
| `IDEA-0330`               | Runtime feature-object library attachment (`#12640`)                            | Cross-reference **LambdaMOO** feature objects (explicit verb-collision refusal) and **Garry's Mod** global hook-table collision failure mode.                                                                                                                                     |
| `IDEA-0357`               | Semantic presentation: one tagged state, many renderers                         | Cite **Inform Glulx + Glk** (`gestalt` capability probes, text-buffer/text-grid/graphics windows) and **PARC Tioga/MVC** as foundational precedents (`IDEA-TA-12`).                                                                                                               |
| `IDEA-0414`               | World governance: moderation-as-library, per-world parameterisation             | Incorporate **LambdaMOO's** post-Mr.-Bungle Wizard-to-ARB constitutional lesson, **There.com's** opt-in pre-approval tradeoff, **Habitat/Club Caribe** community guides, and **PennMUSH** `@power` / `@lock` separation (`IDEA-TA-08`, `IDEA-TA-14`).                             |
| `IDEA-0446`               | Capability-requirement expression language                                      | Enrich constraint syntax with **PennMUSH typed `@lock` boolean algebra** (`all-of`/`any-of`/`not`/indirect-delegation predicates) and **Plan 9 namespace mount declarations** (`IDEA-TA-02`, `IDEA-TA-08`).                                                                       |
| `IDEA-0447`               | Platform specialization declaration and client pre-flight                       | Ground squarely in **Java's WORA failure points** (AWT/Swing/JNI/filesystem divergence) and **VRChat's** PC-vs-Quest split + Performance Rank ceilings (`IDEA-TA-05`).                                                                                                            |
| `IDEA-0448`               | Kitty terminal + companion-process platform                                     | Cite **Sun Ray (SLIM)** thin-display + remote/local compute session mobility and **PLATO** compact glyph/vector protocols as direct historical validation.                                                                                                                        |
| `IDEA-0451`               | Declared purity-level taxonomy for apps                                         | Ground in **KeyKOS Discreet Factory verification** (`IDEA-TA-03`), **Furcadia** loop-free DragonSpeak total evaluation, and **Croquet** deterministic TeaTime models (`IDEA-TA-13`).                                                                                              |
| `IDEA-0453`               | Further fantasy consoles as platforms                                           | Cross-link Track A §5.8 (fixed-budget symmetric machine lineage: Core War → Z-Machine → HyperCard → PICO-8/WASM-4/TIC-80/Pyxel) into Track F.                                                                                                                                     |
| `IDEA-0457`               | ECS execution model for large simulations                                       | Integrate **EverQuest** distance/interest culling, **Roblox `StreamingEnabled`**, **Minecraft Anvil** spatial chunks, and **Ultima Online** adversarial resource-extraction testing (`IDEA-TA-09`).                                                                               |

---

### New Candidate Inventory Entries (TOML)

Every entry below conforms strictly to the Phase 0 `pkgs/id/book/research/idea-inventory.toml` schema (`id`, `title`, `statement`, `area`, `kind`, `size`, `tier`, `status = "recorded"`, `sources`, `depends_on`, `unblocks`, optional verified `issues`) using provisional IDs `IDEA-TA-01` .. `IDEA-TA-14` for Phase 2 aggregation:

```toml
[[idea]]
id = "IDEA-TA-01"
title = "Unified Jini-style distributed leasing contract across capabilities, grants, sessions, and namespaces"
statement = "Standardize a signed, clock-skew-immune distributed lease primitive (`Lease.DURATION` relative wire TTL, single-round negotiation, monotonic epoch fencing, `LeaseMap` batched renewal, explicit cancellation, and optional delegated `LeaseRenewalService` on member relays) governing passed-in runtime capabilities, agent delegations, economic grant holds, SessionPool/spill write epochs, and global namespace registrations while keeping local user ownership and local petnames permanently non-expiring."
area = "capabilities"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#46-mandatory-deep-architectural-evaluation-jini-distributed-leasing-applied-to-id",
  "doc/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems/2026-11-09T06-25-00Z_research_id5989_prior_art_capability_systems.md",
  "pkgs/id/crates/id-caps/src/agent_delegation.rs",
]
depends_on = "IDEA-0001; IDEA-0009; IDEA-0017"
unblocks = "IDEA-0023; IDEA-0036; IDEA-0037; IDEA-0040; IDEA-0174; IDEA-0247; IDEA-0350"
issues = [2723, 7572, 14050]

[[idea]]
id = "IDEA-TA-02"
title = "Plan 9 per-session private namespace mount table unifying capability composition and operator-chosen storage"
statement = "Construct each world/app session from an empty private namespace (`rfork(RFCNAMEG)` semantics) mounting only typed capability and storage ports derived from the app's declared requirement expression (`/store/journal/*`, `/store/blobs`, `/store/scratch`, `/store/files/{user,world,world-user}`, `/net/http/<allowlist>`, and `MBEFORE`/`MAFTER` union overlays for validated user asset patches), decoupling app code from file paths and enabling automatic custom platform composition across local laptop and multi-tenant hub backends."
area = "platform-and-language"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#55-mandatory-deep-architectural-evaluation-plan-9-per-process-namespaces-applied-to-id-track-d-capability-composition--track-b-storage-abstraction",
  "pkgs/id/crates/id-worlds/src/world_storage.rs",
]
depends_on = "IDEA-0012; IDEA-0014; IDEA-0296; IDEA-0446"
unblocks = "IDEA-0021; IDEA-0447; IDEA-0449; IDEA-0450"
issues = [10194, 14056]

[[idea]]
id = "IDEA-TA-03"
title = "KeyKOS Factory discreetness verification and transitive Sense-Key read-only attenuation"
statement = "Provide a pre-flight Factory Discreetness verifier over signed app manifests and `used_caps` static call-graph closures that cryptographically proves an untrusted app holds zero exfiltration (`ExternalIo`/`StateWrite`) capabilities before receiving sensitive private user data, paired with transitive read-only Sense-Key attenuation so every graph object reached through a sensory capability remains read-only."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#a-keykos-norm-hardy-tymshare--key-logic-19831988-capros",
  "pkgs/id/book/research/research-authority.md",
]
depends_on = "IDEA-0001; IDEA-0447; IDEA-0451"
unblocks = "IDEA-0023; IDEA-0221"

[[idea]]
id = "IDEA-TA-04"
title = "E-style Membrane transitive deep revocation across embedded sub-worlds and capability bridges"
statement = "Wrap cross-boundary capabilities exchanged across embedded sub-worlds (`CompositionMode::Embed`), integrated libraries (`CompositionMode::Integrate`), and external agent/MCP bridges in a shared Membrane revoker so closing a pane, ejecting a participant, or revoking a world grant transitively invalidates every derived sub-handle in one atomic operation."
area = "capabilities"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#b-e-mark-s-miller-chip-morningstar-dan-bornstein-19972006-robust-composition",
  "pkgs/id/crates/id-caps/src/composition_purity.rs",
]
depends_on = "IDEA-0001; IDEA-TA-01"
unblocks = "IDEA-0023; IDEA-0102; IDEA-0108"

[[idea]]
id = "IDEA-TA-05"
title = "VRChat-style client-enforceable Performance Rank budgets and trust-tiered safety shields"
statement = "Statically measure worlds, embedded apps, and user-supplied asset blobs against explicit Performance Rank ceilings (WASM memory, per-tick fuel, blob download bytes, media/frame complexity) and let local clients enforce minimum rank thresholds and petname-trust-tiered safety shields (auto-degrading or substituting fallbacks for heavy or untrusted peers before connect/render)."
area = "clients-and-shells"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#25-vrchat-vrchat-inc-2014present",
]
depends_on = "IDEA-0145; IDEA-0146; IDEA-0447"
unblocks = "IDEA-0358; IDEA-0448"

[[idea]]
id = "IDEA-TA-06"
title = "Five-tier HyperCard/DragonSpeak/Twine authoring gradient compiling onto pure Roc"
statement = "Provide a continuous zero-cliff authoring ladder inside running ID worlds—Browse/Play -> Annotate/Post -> Layout/Tileset Patch Customization (Furcadia `.fox` analog) -> Loop-Free Declarative Trigger Rules (DragonSpeak/HyperCard analog) & Visual Passage Graph (Twine analog) -> Pure Roc Source Fork—where every lower tier compiles to or executes within the same capability-checked pure Roc semantics so creators never hit an incompatible dialect wall."
area = "apps"
kind = "proposal"
size = "L"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#28-furcadia-dragons-eye-productions-1996present",
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#51-hypercard-bill-atkinson-apple-19871998",
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#b-twine-chris-klimas-2009present",
]
depends_on = "IDEA-0043; IDEA-0267; IDEA-0450; IDEA-0451"
unblocks = "IDEA-0452"
issues = [6282]

[[idea]]
id = "IDEA-TA-07"
title = "OpenDoc/Bento compound-document part lifecycle, focus/menu negotiation, and crash-contained closure export"
statement = "Extend `id-layout` and `CompositionMode::{Embed, Integrate}` with a formal compound-part lifecycle contract covering in-place focus/shortcut/command-palette negotiation, crash-contained slot recovery (restarting a failed child without disturbing siblings or host purity), and Bento-like whole-compound graph+blob closure export into portable `IDBUNDLE` and standalone HTML artifacts."
area = "clients-and-shells"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#52-opendoc-and-cyberdog-apple--component-integration-labs-19921997",
  "pkgs/id/crates/id-caps/src/composition_purity.rs",
]
depends_on = "IDEA-0029; IDEA-0357"
unblocks = "IDEA-0358"
issues = [13880, 14037]

[[idea]]
id = "IDEA-TA-08"
title = "PennMUSH-style declarative typed boolean admission locks (`@lock`) and granular `@power` scopes"
statement = "Add a side-effect-free declarative boolean expression language (`all-of`, `any-of`, `not`, role/petname/tag/capability predicates, indirect lock delegation) for world, room, and parcel admission rules (`Enter`, `Use`, `Speak`, `Build`, `Delegate`) paired with granular non-monolithic operator powers extending `WorldScopes`."
area = "authority-and-trust"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#b-mush-and-muck-variants-pennmush--tinymuck--fuzzball-muck",
  "pkgs/id/crates/id-caps/src/world_scopes.rs",
]
depends_on = "IDEA-0008; IDEA-0446"
unblocks = "IDEA-0414; IDEA-TA-14"

[[idea]]
id = "IDEA-TA-09"
title = "Spatial interest management, chunked region storage, and explicit zone/ephemeral-instance handoff"
statement = "Define the spatial partitioning and interest-culling layer beneath `IDEA-0034` and `IDEA-0457`: discrete rooms/chunks (Anvil-style spatial tiles), distance/topic interest sets capping per-client delta fan-out at O(local_density), explicit cross-zone session/capability handoff between sibling shard-worlds, and cheap lease-bounded ephemeral private instances for high-contention multiplayer rooms."
area = "worlds-and-runtime"
kind = "proposal"
size = "L"
tier = 2
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#15-first-mmos-architectural-mechanics-meridian-59-ultima-online-everquest",
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#23-minecraft-mojang-2009present",
]
depends_on = "IDEA-0031; IDEA-0034; IDEA-TA-01"
unblocks = "IDEA-0457"
issues = [6281, 13088]

[[idea]]
id = "IDEA-TA-10"
title = "FidoNet/QWK store-and-forward offline sync packet profile with cryptographic SEEN-BY/PATH loop prevention"
statement = "Extend `IDBUNDLE` v1 sneakernet bundles and `/id-chained-relay/1` with QWK-style per-user unread delta capture / `.REP` signed reply packets and FidoNet `FTS-0001`-inspired cryptographic `MSGID`/`SEEN-BY`/`PATH` headers so intermittently connected or air-gapped peers sync boards, chat, and turn-based games cleanly with deterministic duplicate coalescing and loop rejection."
area = "sync-and-transport"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#11-bbs-culture-and-software-door-games-message-bases-and-fidonet",
  "pkgs/id/book/research/federation.md",
]
depends_on = "IDEA-0013; IDEA-0017"
unblocks = "IDEA-0195; IDEA-0218"
issues = [5674, 13880]

[[idea]]
id = "IDEA-TA-11"
title = "PARC Smalltalk/Masterscope live read-only world, graph, and capability cross-reference inspector"
statement = "Expose an interactive, capability-filtered read-only Inspector and Masterscope query shell allowing authorized users and authors to inspect any live rendered surface element, its backing graph object and provenance receipt, active session leases, and whole-world static/runtime capability reachability (`who calls capability X?`) without enabling unlogged mutable image drift."
area = "operations"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#36-parc-evaluation-matrix-which-live-inspectable-user-programmable-ideas-belong-in-id",
]
depends_on = "IDEA-0001; IDEA-0003; IDEA-0456"
unblocks = "IDEA-0252"
issues = [6282]

[[idea]]
id = "IDEA-TA-12"
title = "Inform/Glk-style semantic I/O gestalt negotiation and Quetzal portable snapshot profile"
statement = "Refine `WorldSurface::Semantic` and `Ui.roc` with explicit Glk-inspired semantic window roles (text buffer, fixed grid, media/graphics slot), runtime `gestalt` capability probes for graceful degradation down to screen readers and Gemini/Gopher/stdio, and a Quetzal-style versioned portable snapshot header guaranteeing multi-decade replayability across host implementations."
area = "clients-and-shells"
kind = "proposal"
size = "M"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#a-inform-6--inform-7-z-machine-and-glulx--glk-graham-nelson-1993--2006-andrew-plotkin-1999",
]
depends_on = "IDEA-0010; IDEA-0357; IDEA-0447"
unblocks = "IDEA-0452"

[[idea]]
id = "IDEA-TA-13"
title = "Croquet TeaTime-style stateless input-reflector mode for deterministic pure and journal-pure multiplayer worlds"
statement = "Add an optional lightweight input-reflector/sequencer execution mode for deterministic pure and journal-pure (Track G Levels 1-3, no hidden server-only secrets) multiplayer worlds where a tiny relay/laptop host only timestamps and echoes input events while peers execute the Roc/WASM world locally with snapshot-plus-tail late join, slashing hub compute cost for cooperative and open-information worlds."
area = "worlds-and-runtime"
kind = "idea"
size = "L"
tier = 3
status = "recorded"
sources = [
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#53-croquet-and-open-cobalt-kay-d-a-reed-raab-d-p-reed-lombardi-20022010-modern-croquet",
  "pkgs/id/book/research/research-clients.md",
]
depends_on = "IDEA-0031; IDEA-0449; IDEA-0451"
unblocks = "IDEA-0455"

[[idea]]
id = "IDEA-TA-14"
title = "Land/parcel capability domains (#6015) and LambdaMOO/Habitat constitutional world-governance template"
statement = "Index and implement the uninventoried `#6015` land/parcel capability-domain design (per-parcel delegated writer-set policy without platform-tokenized land) together with a parameterizable world-constitution template separating host-operator emergency powers from community moderation, appeals, opt-in pre-approval queues, and charter amendments."
area = "authority-and-trust"
kind = "half-design"
size = "L"
tier = 3
status = "recorded"
sources = [
  "doc/2026-11-08_design_id6015.md",
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#a-lambdamoo-pavel-curtis-xerox-parc-1990present",
  "doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md#a-lucasfilms-habitat-chip-morningstar--f-randall-farmer-19851988",
]
depends_on = "IDEA-0008; IDEA-0414; IDEA-TA-01; IDEA-TA-08"
unblocks = "IDEA-0025; IDEA-0041"
issues = [6276]
```

---

## Candidate issues

### Existing Open Issues to Comment / Link (No Twin Issue)

Verified live against all 109 currently `OPEN` `app/id` issues in `developing-today/code` (`2026-12-02T19:36Z`): comment and cross-link this research record on the following existing issues instead of filing duplicates:

| Live Open Issue                                                                                                            | Current Title                                                                                                            | Track A Finding / Link to Comment                                                                                                                                                                                                                             |
| -------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `#2723`                                                                                                                    | `id: implement grant lifecycle per #2254 spec — registry, pending holds, attestations, clawback/debt, revocation policy` | Link §2.1 (Second Life `PERMISSION_DEBIT` `0x00002` unbounded-debit scam postmortem) and §4.6 / `IDEA-TA-01` (Jini `Lease.DURATION` + amount ceiling + auto-void expiry for pending holds).                                                                   |
| `#5674`                                                                                                                    | `id: design: Wire format & transport adapters — postcard schema, non-UDP carriers, relays/proxies`                       | Link §1.1 (FidoNet `FTS-0001` `MSGID`/`SEEN-BY`/`PATH` + QWK offline delta packets, `IDEA-TA-10`) and §4.1 (NFSv4 `COMPOUND` batching).                                                                                                                       |
| `#5955`                                                                                                                    | `id: design program: worlds — advanced Roc libraries, capabilities, permissions, dynamic user functions, licensing`      | Link full Track A record as the mechanical extension of `#5988` & `#5989`, closing `#5989`'s flagged passed-in capability revocation gap via Jini Leasing (`IDEA-TA-01`) + E Membranes (`IDEA-TA-04`) and indexing uncaptured `#6015` parcels (`IDEA-TA-14`). |
| `#5964`                                                                                                                    | `id: design: dynamic user functions — server-compiled DLLs, hot-swap into running worlds without world recompile`        | Link §1.5 (Meridian 59 Blakod), §2.5 (VRChat Udon allowlist), and §3.1/§3.6 (Smalltalk live editing adapted to journaled, version-stamped Mesa interfaces rather than opaque mutable heap mutation).                                                          |
| `#6276`                                                                                                                    | `id(phase-14): Hosted worlds & always-on hosting — core topic (research + design)`                                       | Link §4.6 (`LeaseRenewalService` delegated renewal for sleeping local-first hosts), §2.6/§1.3 (world governance & parcel capability domains `IDEA-TA-14`), and §6 Heavy-Use + Local-First P2P synthesis.                                                      |
| `#6281`                                                                                                                    | `id(phase-14): Scale & performance hardening — core topic (research + design)`                                           | Link §1.5 (UO shards/ecology collapse, EverQuest static zoning + instancing), §2.3 (Minecraft Anvil chunks), §2.1 (SL sim-grid border handoff limits), and `IDEA-TA-09` spatial interest culling.                                                             |
| `#6282`                                                                                                                    | `id(phase-14): Creator tooling & insight — core topic (research + design)`                                               | Link §2.8/§5.1/§5.7 (5-tier HyperCard/DragonSpeak/Twine authoring gradient `IDEA-TA-06`) and §3.1/§3.3 (Smalltalk/Masterscope live read-only Inspector `IDEA-TA-11`).                                                                                         |
| `#7572`                                                                                                                    | `id: spill v2 phase 1 — pool roster, reader-then-holder eligibility, automatic lease failover (#5787)`                   | Link §4.1 (NFSv4 RFC 7530 `stateid`/lease grace periods) and §4.6 / `IDEA-TA-01` (unified `id-lease` epoch-fenced `LeaseDomain::WriteEpoch`).                                                                                                                 |
| `#10194`                                                                                                                   | `Model peer, link, storage, tier, and namespace planes independently`                                                    | Link §5.4–§5.5 / `IDEA-TA-02` (Plan 9 per-process private namespace mount table separating app logical mounts from operator-chosen storage/link planes).                                                                                                      |
| `#10712` _(closed `COMPLETED` `2026-12-02` along with child slices `#18465`–`#18469`; redirect live follow-up to `#6277`)_ | `id(phase-14): Discovery, registry & federation — v2 — design: the public registry endpoint`                             | Link §4.5–§4.6 (Jini self-healing leased registrations + `LeaseRenewalService`), §1.1 (FidoNet `NODEDIFF` delta snapshots and Policy4 anti-centralization lesson).                                                                                            |
| `#12921` & `#14050`                                                                                                        | Capability-change notices & grant-page rendering + live connect wiring                                                   | Link §2.1 (SL permission fatigue & Experiences), §4.3 (Java JEP 411/486 `SecurityManager` brittle-policy postmortem), §4.6 (lease duration display & renewal in grant UX), and §5.6 (KeyKOS Discreet Factory pre-flight badge `IDEA-TA-03`).                  |
| `#13880` & `#14037`                                                                                                        | `epic(id-apps): ID apps on one graph` & core graph app (Rummager + Cobweb transclusion)                                  | Link §3.4 (NoteCards typed links, Browser cards, Halasz 1988 _Seven Issues_), §5.2 (OpenDoc/Cyberdog compound parts `IDEA-TA-07`), and §5.7 (Twine visual passage-graph authoring).                                                                           |
| `#14056`                                                                                                                   | `id: implement the feature-composition plan — cargo-feature catalogue, named build profiles, Roc composer`               | Link §5.5 / `IDEA-TA-02` (Plan 9 private namespace composition automatically assembling custom capability platforms from Track D constraint declarations).                                                                                                    |

---

### New GitHub Issues to File

The following actionable gaps discovered by Track A have **no open tracking issue** in `developing-today/code` (verified against all 109 open `app/id` issues) and should be filed in Phase 2 (all referencing `Refs #18437` and their `IDEA-TA-##` placeholder until resolved):

1. **`id: design & implement unified Jini-style distributed leasing (`id-lease`) across capabilities, grants, sessions, and namespaces`**
   - **Labels:** `app/id`, `kind/design`, `priority/high`, `effort/l`
   - **Linked Inventory:** `IDEA-TA-01` (refines `IDEA-0001`, `IDEA-0009`, `IDEA-0174`, `IDEA-0247`; `Refs #18437`, `#5955`, `#2723`, `#7572`, `#14050`)
   - **Dependencies:** `IDEA-0001`, `IDEA-0009`, `IDEA-0017`
   - **Evidence:** Track A §4.5–§4.6; closes `#5989`'s explicitly documented revocation gap for passed-in capabilities and unifies ad-hoc timing in `agent_delegation.rs:23-31`, `#2819`, and `b19_signed_receipt.rs`.
   - **Acceptance Criteria:** (1) Signed `LeaseToken` wire schema using `Lease.DURATION` relative ms + monotonic `epoch: u64`; (2) Single-round negotiation + `RenewBatch` (`LeaseMap`) + idempotent `Cancel`; (3) Delegated `LeaseRenewalService` scope for member relays without mutation rights; (4) Proven invariant tests: +/- 24h peer clock skew immunity, delayed old-epoch write rejection, and non-expiration of local user ownership & local petnames offline.

2. **`id: design Plan 9-style per-session private namespace mount tables unifying Track D capability composition and Track B storage abstraction`**
   - **Labels:** `app/id`, `kind/design`, `priority/high`, `effort/l`
   - **Linked Inventory:** `IDEA-TA-02` (bridges `IDEA-0012`, `IDEA-0014`, `IDEA-0296`, `IDEA-0446`, `IDEA-0447`; `Refs #18437`, `#10194`, `#14056`)
   - **Dependencies:** `IDEA-0012`, `IDEA-0014`, `IDEA-0446`
   - **Evidence:** Track A §5.4–§5.5; replaces hardcoded `<dir>/journal.jsonl` assumptions (`world_storage.rs:9-12`) with logical typed mounts.
   - **Acceptance Criteria:** (1) `NamespaceTable` spec starting empty (`rfork(RFCNAMEG)`) and mounting only declared storage/network/asset ports; (2) Isolation scoping rules (`per-user`, `per-world`, `per-world-user`); (3) `MBEFORE`/`MAFTER` union mount semantics for Track F user sprite/tileset overrides; (4) Explicit pre-flight-visible `host.fs.path` escape hatch for exceptional local-path worlds; (5) Peer/hosted equivalence fixture proving one Roc app runs unchanged on local SQLite mount vs hub store mount.

3. **`id: add KeyKOS Discreet Factory pre-flight verifier and transitive Sense-Key read-only capability attenuation`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/m`
   - **Linked Inventory:** `IDEA-TA-03` (extends `IDEA-0001`, `IDEA-0447`, `IDEA-0451`; `Refs #18437`, `#12921`)
   - **Dependencies:** `IDEA-0001`, `IDEA-0451`
   - **Evidence:** Track A §5.6A (KeyKOS Factory/Constructor mutual-suspicion proof & Hardy 1988 Confused Deputy).
   - **Acceptance Criteria:** (1) Static verifier certifying from signed manifest + `used_caps` closure that an app has zero `ExternalIo`/`StateWrite` paths ("Discreet / Sensory-Only" badge in pre-flight UI); (2) Transitive read-only Sense-Key wrapper verified so nested graph links navigated via a sensory grant cannot escalate to write; (3) Negative test proving an app adding a single `http.fetch` import fails discreetness verification.

4. **`id: implement E-style Membrane transitive revocation across embedded sub-worlds and capability bridges`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/m`
   - **Linked Inventory:** `IDEA-TA-04` (extends `IDEA-0023`, `composition_purity.rs`; `Refs #18437`, `#5955`)
   - **Dependencies:** `IDEA-0001`, `IDEA-TA-01`
   - **Evidence:** Track A §5.6B (Miller 2006 _Robust Composition_ §9 Membrane pattern).
   - **Acceptance Criteria:** (1) Membrane boundary wrapper in `id-caps` tracking all capability handles derived across an `Embed`, `Integrate`, or agent/MCP session boundary; (2) Single atomic `revoke_membrane()` call invalidating all transitive child handles immediately with auditable denial reason; (3) Regression test verifying zero surviving sub-handles after pane close or participant ejection.

5. **`id: define VRChat-style static Performance Rank ceilings and petname-trust-tiered client safety shields`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/m`
   - **Linked Inventory:** `IDEA-TA-05` (extends `IDEA-0145`, `IDEA-0146`, `IDEA-0447`; `Refs #18437`, `#557`)
   - **Dependencies:** `IDEA-0145`, `IDEA-0146`, `IDEA-0447`
   - **Evidence:** Track A §2.5 (VRChat Performance Ranks & Safety Shields neutralizing hostile/heavy UGC on constrained clients).
   - **Acceptance Criteria:** (1) Deterministic rank classifier (`Minimal`, `Light`, `Standard`, `Heavy`, `Unbounded`) computed from WASM memory, fuel ceiling, blob bytes, and media tier; (2) Client pre-flight policy automatically degrading or refusing worlds/user-sprites exceeding local device budget; (3) Trust-tiered local shield mapping petname/friend vs unknown peers to stricter client capability ceilings.

6. **`id: specify OpenDoc/Bento compound-part lifecycle, focus/shortcut negotiation, and crash-contained closure export for id-layout`**
   - **Labels:** `app/id`, `kind/design`, `priority/normal`, `effort/m`
   - **Linked Inventory:** `IDEA-TA-07` (extends `IDEA-0029`, `IDEA-0357`, `id-layout`; `Refs #18437`, `#13880`, `#14037`)
   - **Dependencies:** `IDEA-0029`, `IDEA-0357`
   - **Evidence:** Track A §5.2 (OpenDoc/Cyberdog in-place activation & Bento multi-stream storage paired with ID's `Embed` crash isolation).
   - **Acceptance Criteria:** (1) Focus, menu/command-palette, and keyboard shortcut arbitration contract across recursively nested `Embed` slots; (2) Crash-containment proof: panicking/fuel-exhausted child pane shows isolated recovery UI without disturbing sibling panes or host purity; (3) Whole-compound-workspace export/import into a single verified `IDBUNDLE` closure.

7. **`id: design declarative PennMUSH-style boolean admission locks (`@lock`) and spatial interest/zone-handoff contracts`**
   - **Labels:** `app/id`, `kind/design`, `priority/normal`, `effort/l`
   - **Linked Inventory:** `IDEA-TA-08`, `IDEA-TA-09` (extends `IDEA-0034`, `IDEA-0414`, `IDEA-0446`, `IDEA-0457`; `Refs #18437`, `#6281`, `#13088`)
   - **Dependencies:** `IDEA-0008`, `IDEA-0034`, `IDEA-0446`, `IDEA-TA-01`
   - **Evidence:** Track A §1.3B (PennMUSH `@lock` / `@power`), §1.5 (Meridian 59 / UO / EverQuest zoning & instancing), §2.3 (Minecraft Anvil chunks).
   - **Acceptance Criteria:** (1) Side-effect-free boolean `@lock` AST & evaluator for `Enter`/`Use`/`Speak`/`Build`/`Delegate` admission; (2) Spatial chunk/room interest-set interface bounding delta fan-out to `O(local_interest)`; (3) Explicit zone-transfer capability handoff and lease-bounded ephemeral private instance lifecycle; (4) Measurement plan targeting 100s–1,000s concurrent users across hub benchmarks (`#5685`).

8. **`id: implement #6015 land/parcel capability domains and LambdaMOO/Habitat world-constitution governance template`**
   - **Labels:** `app/id`, `kind/feature`, `priority/normal`, `effort/l`
   - **Linked Inventory:** `IDEA-TA-14` (indexes uncaptured `doc/2026-11-08_design_id6015.md`, extends `IDEA-0414`; `Refs #18437`, `#5955`, `#6276`)
   - **Dependencies:** `IDEA-0008`, `IDEA-0414`, `IDEA-TA-01`, `IDEA-TA-08`
   - **Evidence:** Track A §1.3A (LambdaMOO Wizard-to-ARB constitutional crisis), §1.4A (Habitat emergent governance), §2.1/§2.6 (SL parcels vs There.com pre-approval), and unindexed `doc/2026-11-08_design_id6015.md`.
   - **Acceptance Criteria:** (1) Writer-set-delegated parcel capability domain module implementing `#6015` without platform-tokenized land; (2) Parameterizable world-charter library separating host-operator emergency actions from community moderators, appeals, and optional pre-approval queues; (3) Migration test attaching a governance pack to a previously private P2P world cleanly when promoted to a public hub.

9. **`id: add PARC Smalltalk/Masterscope live read-only inspector and Inform/Glk gestalt semantic I/O + Quetzal snapshot profile`**
   - **Labels:** `app/id`, `kind/enhancement`, `priority/low`, `effort/m`
   - **Linked Inventory:** `IDEA-TA-11`, `IDEA-TA-12`, `IDEA-TA-06`, `IDEA-TA-10`, `IDEA-TA-13` (follow-on authoring, inspection, offline delta-sync, and Croquet reflector slices; `Refs #18437`, `#6282`, `#5674`)
   - **Dependencies:** `IDEA-0001`, `IDEA-0010`, `IDEA-0357`, `IDEA-0447`, `IDEA-0449`, `IDEA-0456`
   - **Evidence:** Track A §3.1/§3.3/§3.6 (Smalltalk Inspector & Masterscope), §5.7 (Glk `gestalt` & Quetzal archival snapshots), §5.1/§2.8 (authoring gradient), §1.1 (FidoNet/QWK offline packets), §5.3 (Croquet TeaTime reflector). _(May be split into individual child issues during Phase 2 aggregation if assigned to separate workstreams.)_
   - **Acceptance Criteria:** (1) Capability-filtered read-only live inspector over surface elements, graph provenance, and `used_caps` call graph; (2) Glk-style `gestalt` probe contract + Quetzal-like versioned snapshot header verified across terminal, screen-reader, web, and Gemini shells; (3) Documented design spikes for the 5-tier authoring gradient (`IDEA-TA-06`), FidoNet/QWK `IDBUNDLE` delta sync (`IDEA-TA-10`), and Croquet input-reflector mode for pure worlds (`IDEA-TA-13`).
