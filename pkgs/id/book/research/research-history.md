# Shared worlds before ID: history and prior art

_Track A of the ID research fan-out ([#18437](https://github.com/developing-today/code/issues/18437)), written 2026-12-03 against `main` at `2f0d59e976`. The commissioning prompt is [`doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md`](https://github.com/developing-today/code/blob/main/doc/2026-12-02T18-50-08Z_design_id-research-fanout-prompt/PROMPT.md). For each source system: what it did, the mechanism (not just the vibe), what ID should steal, what ID should avoid, and the citation. Code observations name files under `pkgs/id/` and were read at that revision; nothing here was built or run. Historical claims are cited to the primary paper trail named in the prompt; where a statement is an inference rather than a reading, it says so._

## The answer first

ID is at least the fifth generation of the same idea — a shared, persistent, user-programmable world — and every previous generation paid full price for a small set of lessons:

- **The world is a database of objects with behaviour, and users will program it.** LambdaMOO proved in 1990 that giving every object verbs and properties, and letting users write new ones in-world, produces a society, not a game. ID's Roc worlds plus the used-capability scan are the same bet with the safety property MOO never had: MOO permissions were advisory bits on objects; ID derives what a program can reach from its code and fails closed.
- **Persistence of player creations is the retention mechanism.** Habitat, Ultima Online and Second Life all found that what keeps people is the stuff they made and own. ID's graph, bundles and journals already persist creations; the historical warning is that persistence without governance tooling (MOO's wizard bottleneck, Second Life's copy disputes) becomes the operator's full-time job.
- **Leasing beats owning for registrations and grants.** Sun's Jini made every registration expire unless renewed, so dead services clean themselves up. ID already has the grant half — delegation tokens in `id-caps` are attenuated and expiring — but namespace registrations and world registrations have no equivalent renewal discipline named yet.
- **Replicated deterministic computation is an old, working answer to P2P worlds.** Croquet's TeaTime ran the same computation on every peer and synchronised only inputs — which is exactly the shape ID's journal replay already has (Track G: module hash + seed + journal regenerates a world). The lineage validates the design; it also warns that Croquet stayed a research demo largely on tooling and authoring friction, not on the core idea.
- **The authoring gradient decides who builds.** HyperCard's ladder — paint, author, script — and MOO's in-world programming both show that the distance from user to programmer must be a ramp, not a wall. ID's starter-library and platform work (Tracks D and F) is where this lesson lands.

What ID should avoid is equally consistent across fifty years: central-operator omnipotence as the only governance tool (MOO wizards, BBS sysops), permission systems whose bits users cannot predict (Second Life's copy/modify/transfer), and stateless-protocol tricks applied where state was the point (NFS's lesson, learned by its own successors).

> **Status update (2026-12-27, `main` at `0be9176594cd`):** Several Track A recommendations noted as missing at `2f0d59e976` have landed in `pkgs/id/`:
>
> - **Jini-style distributed leasing & namespace renewal (`IDEA-0542`, `IDEA-0476`):** `pkgs/id/crates/id-core/src/jini_lease/mod.rs` implements clock-skew-immune distributed leasing (`LeaseRequest`, `LeaseGrant`, `LeaseToken`, `LeaseCancelled`, `LeaseRenewalDelegate`, `LocalLeaseWindow`, `negotiate_lease`, `LeaseFence`, `LeaseMap`), paired with `pkgs/id/crates/id-caps/src/lease_policy/mod.rs` and namespace-registry lease enforcement in `pkgs/id/crates/id-store/src/namespace_registry.rs` (`pkgs/id/crates/id-store/tests/namespace_registry_lease.rs`).
> - **Governance capability bits (`IDEA-0477`, `IDEA-0509`, `#18842`):** `pkgs/id/crates/id-caps/src/governance.rs` defines attenuable `GovernanceScopes` action bits for world moderation and operator lifecycle actions.
> - **Signed pre-join `WorldFacts` (`IDEA-0479`, `#18843`):** `pkgs/id/crates/id-caps/src/world_facts.rs` defines signed `WorldFacts` (`WorldFacts::digest`, `WorldFacts::digest_bytes`, `FACTS_HASH_ALGORITHM`), validated against `platform_declaration` and bound into world announcements via `Announcement::facts_hash` in `pkgs/id/crates/id-sync/src/announcement.rs`.
> - **Still open:** client pre-join `WorldFacts` rendering and warned join-without-facts (`#18843`), full runtime migration of moderation and succession paths to explicit bearer governance grants (`#18842`), and host-succession ceremonies (`IDEA-0483`).

## Timesharing and the first online communities

**Community Memory** (Berkeley, 1973) put a terminal in a record store and let anyone post and find messages, organised by user-chosen keywords. The mechanism was a shared, searchable, user-tagged bulletin space with no central editor. _Steal:_ user-chosen indexing over curator-chosen taxonomy — ID's graph tags and namespaces follow this line. _Avoid:_ nothing structural; it died of funding, not design. (Lipkin, Ken Colstad, Mark Szpakowski et al., Community Memory Project records.)

**PLATO** (University of Illinois, from 1960; social features from 1973) is the richest single ancestor. PLATO Notes (David Woolley, 1973) was threaded conferencing; **talk­omatic** (Woolley and Douglas Brown, 1973) was multi-channel real-time chat with per-character echo — presence as a first-class surface. PLATO also hosted early multiplayer games (Empire, 1973; Spasim, 1974) on a timeshared mainframe with a lesson-authoring language (TUTOR) that made users into builders. The mechanism that matters: one shared machine, many simultaneous users, and communication tools built _into_ the same system as the applications, so a game and its community lived in one place. _Steal:_ presence and chat as platform services every world gets for free, not per-app inventions — ID's shell contract already treats presence this way. _Avoid:_ the single central machine as the only home; PLATO communities died with their host. ID's local-first, host-your-own-world shape is the correction. (Woolley, "PLATO: The Emergence of Online Community," 1994.)

## BBS culture and FidoNet

The dial-up BBS era (Ward Christensen's CBBS, 1978; FidoNet, Tom Jennings, 1984) ran thousands of independent single-operator worlds. Three mechanisms matter:

- **Message bases with local ownership.** Each board's sysop set norms and could delete anything. Governance was fast, legitimate and unscalable — the same trade MOO wizards later hit.
- **Door games** (Trade Wars 2002, Legend of the Red Dragon): external programs the BBS handed the caller to, with a drop-file contract describing the user. This is an early app model: a host platform, third-party programs, a narrow interface between them. _Steal:_ the narrowness — ID's capability platform is the door contract with the security done properly. _Avoid:_ the drop file itself, which trusted the program with the user's identity record.
- **FidoNet store-and-forward**: echomail conferences replicated board-to-board overnight. A federated, delay-tolerant, operator-run network with no centre — and chronic governance fights (the "nodelist" as the namespace of record, with exclusion from it as the ultimate sanction). _Steal:_ federation between independently operated hosts as a normal case (ID's hosted backstop + self-hosted worlds). _Avoid:_ identity-by-listing; ID's capability/petname direction (Track C) exists precisely because a single global list becomes a political chokepoint.

## MUDs and MOOs: the object model ID inherits

**MUD1** (Roy Trubshaw and Richard Bartle, Essex, 1978) established the persistent multi-user text world: rooms, objects, and a world that outlived any session. Bartle's later player-types work is design lore; the architectural inheritance is persistence plus a world described as data.

**LambdaMOO** (Stephen White's MOO server; Pavel Curtis at Xerox PARC, from 1990) is the closest ancestor to ID's app model, and the prompt names its three load-bearing parts:

- **Object model.** Everything is an object with a number, a parent (prototype inheritance), properties and verbs (methods written in MOOcode, in-world, by users). Generic object classes ($room, $thing, $player) are cloned and specialised. This is a live, inspectable, user-extensible object graph — the direct ancestor of "worlds as programs over a shared graph."
- **Permissions.** Object ownership plus read/write/ferry bits and verb permissions decided who could read, move or program what. The mechanism was per-object and owner-controlled, but the _effective_ permission of a verb call chain was hard to predict — the same class of failure Second Life later repeated commercially, and the failure ID's used-capability scan is designed to eliminate: the scan derives the reachable set from code, over-approximates, and refuses to certify what it cannot see (see Track G's chapter, `research-purity.md`).
- **Governance.** Wizards were omnipotent administrators; social problems (the 1993 "rape in cyberspace" incident, chronicled by Julian Dibbell) forced ad-hoc political invention — petitions, ballots, an arbitration culture — because the system shipped with power but no governance machinery. _Steal:_ in-world building and prototype inheritance of behaviour. _Avoid:_ governance as an afterthought and wizard omnipotence as the only tool; ID needs moderation and dispute surfaces as designed capabilities (Track I's territory), not operator shell access. (Curtis, "Mudding: Social Phenomena in Text-Based Virtual Realities," 1992; Curtis & Nichols, "MUDs Grow Up," 1994.)

The MUSH/MUCK variants traded MOO's programming depth for softer, social-first building (PennMUSH's in-world softcode, TinyMUCK's minimalism) — evidence that most users want building without full programming, which is the HyperCard gradient again.

## Habitat: the founding lessons paper

**Lucasfilm's Habitat** (Chip Morningstar and F. Randall Farmer, Quantum Link, 1986; Club Caribe its successor) was the first graphical avatar world, and its post-mortem — "The Lessons of Lucasfilm's Habitat" (1991) — is the founding document of the field. The mechanisms: avatars in regions; objects with behaviours, many user-carryable and tradeable; an in-world economy; and a region-server architecture sized for modem-era concurrency. The lessons the paper itself draws, and which ID should treat as settled:

- A multi-user world is a **communications medium**, not a game with chat attached; the social layer is the product.
- **The users' activity, not the designers' content, is what scales** — provide objects and let behaviour emerge; the paper's famous finding is that detailed central planning of activities failed where loose object affordances succeeded.
- Operators need **in-world tools for in-world problems**; Habitat's operators ("Oracle" staff) intervened as participants, and the paper is blunt that running the world is a service discipline, not a launch event.

_Steal:_ object affordances over scripted content; operator presence as participants with bounded, visible powers. _Avoid:_ Habitat's per-region central servers as a hard scaling wall — ID's interest management and hosting shapes are Tracks D/H, but the direction (worlds that can live on a user's own machine) is already the correction.

## The first MMOs: architecture at scale

- **Meridian 59** (3DO, 1996) shipped the commercial template: persistent characters, zoned world servers, guild and economy systems on dial-up-era hardware. Its mechanism of note is the zone as the unit of both simulation and administration.
- **Ultima Online** (Origin, 1997; design led by Raph Koster) bet on persistence of player creations — player housing placed in the shared world, a player economy, crafting — and learned the governance lessons at commercial scale: an unpoliced PvP commons collapsed into its most aggressive users until the world was split (the Trammel/Felucca facet split). _Steal:_ creations persist in the shared world, visibly owned. _Avoid:_ one shared space with one ruleset for incompatible play styles; facets/instancing are a governance tool, not a failure. ID's per-world rules and capability sets are the general form of the facet answer.
- **EverQuest** (Verant/Sony, 1999) hardened the zone model: discrete zones with hard borders, server-side authority for everything, instancing added later when contention for content became the dominant complaint. _Steal:_ server (host) authority over world state — ID's host-runs-the-world, clients-render shape agrees. _Avoid:_ hard zone borders as a user-visible seam; ID's graph has no architectural reason to inherit them.

## The social-platform generation

- **Second Life** (Linden Lab, 2003) is the cautionary core of this track. Mechanisms: everything user-created; an in-world scripting language (LSL) attached to objects; a land-and-currency economy (Linden Dollar); and a permissions system of three independent bits — copy, modify, transfer — whose combinations users chronically misunderstood, and which the 2006 CopyBot episode showed could not be enforced client-side at all. _Steal:_ the economy of user creation and objects that carry scripts. _Avoid, precisely:_ (1) permission bits whose effective meaning emerges from combinations — ID's declared, scan-checked capability sets are the alternative and Track G/D should keep them legible; (2) trusting the client to enforce content rights — enforcement belongs at the host/capability layer; (3) LSL's event model leaking platform limits into every script. Koster's and Linden's own retrospectives, plus the CopyBot record, are the citations.
- **Minecraft** (Mojang, 2009) succeeded with almost the opposite surface: no in-world scripting for most users, but total world mutability, a thriving third-party server ecosystem, and redstone — an accidental, complete computer inside the world. _Lesson:_ users build computers out of whatever you give them; an honest capability (Roc worlds) beats an accidental one. Server ecosystems also show that independent hosting with a shared client is a durable distribution model — ID's shape again.
- **Roblox** (2006) paired a curated client with user-built games and a revenue share; its lesson is the starter-library effect (Track F): the platform's own exemplars teach the app model. **Garry's Mod** (2004) shows a physics sandbox plus Lua becoming a platform by accretion. **VRChat** (2014) shows avatar/world uploading with a trust-rank system — governance by earned capability tiers, a mechanism ID's delegation system could express natively. **There.com**, **Active Worlds** and **Furcadia** each confirm the pattern at smaller scale: persistent identity + user building + one strong social hook; Furcadia (1996, still running) is the longevity evidence for small, focused, operator-loved worlds over grand ones.

## Xerox PARC: live, inspectable, user-programmable

PARC is where both LambdaMOO and much of ID's philosophy were literally built.

- **Smalltalk** (Alan Kay's group; Kay & Goldberg, "Personal Dynamic Media," 1977): everything is an object, the environment is live and inspectable, the user can change the system from inside the system. _Steal:_ liveness and inspectability as platform values — a world's state and code should be examinable by its users with platform tools, which in ID terms argues for the graph-inspection and journal-replay surfaces being user-facing, not debug-only.
- **Alto/Ethernet**: personal machines on a local network, resources discovered and shared locally first. The local-first instinct ID inherits.
- **Interlisp** and **NoteCards** (Halasz, 1988): hypermedia as a working environment — cards, links and typed relationships over a personal corpus. ID's graph with typed links is this idea with capabilities added.
- **Mesa/Cedar**: systems programming with strong interfaces and safe components — the ancestor argument for declared interfaces between components (Track D's specialization declarations).

## Sun Microsystems: statelessness, WORA, and leasing

- **NFS** (1985; RFC 1094) made the protocol stateless so servers could crash and recover without client-visible state repair. The mechanism is right _for file bytes_; its successors reintroduced state (leases, delegations in NFSv4) when the domain turned out to need it. _Lesson for ID:_ statelessness is a recovery tool, not a virtue — journals and world state are stateful by nature, and ID correctly keeps them so.
- **"The network is the computer"** (John Gage, 1984): the slogan is ID's deployment reality — worlds reachable over iroh, WebSocket and SSH (Track E) with the capability, not the wire, carrying authority.
- **Java's write-once-run-anywhere** broke on version skew, vendor extensions and the browser sandbox's limits. _Avoid:_ promising portability without a conformance kit; Track D's conformance-kit proposal is the direct corrective, and ID's pinned Wasm determinism gap (Track G) is the same failure in embryo.
- **NeWS** (1987) put a programmable (PostScript) server at the display end — power at the edge, abandoned partly on performance and complexity. A reminder that "programmable everything" has a cost budget.
- **Jini** (1999; Waldo et al., "The Jini Architecture for Network-centric Computing") contributes the single most importable mechanism in this chapter: **leasing**. Services register with a lookup service under a lease; registrations, event listeners and transactions all expire unless renewed. Dead services vanish; no administrator garbage-collects. _Steal, concretely:_ ID's agent delegation already implements expiring, attenuated grants (`crates/id-caps/src/agent_delegation.rs`: `expires_at`, derived grants that lapse) — the Jini move is to apply the same discipline to **registrations**: namespace entries, world directory listings and service advertisements should be leases with renewal, so the directory reflects what is alive. No open issue covers leasing for ID registrations (checked 2026-12-03; the open "lease" issues are pm-stack orchestration and the #7572 spill pool, different domains). This is candidate issue 1 below.

## Other lineages

- **HyperCard** (Bill Atkinson, Apple, 1987): stacks of cards, HyperTalk scripting, and the explicit authoring gradient — browsing, typing, painting, authoring, scripting — five user levels in one product. _Steal:_ the gradient as a design requirement for ID's app authoring (Track F's starter library is the teaching end of the ramp).
- **OpenDoc/Cyberdog** (Apple, 1995): compound documents from component parts ("part editors") — embedding as the primary composition. It lost to the monolithic-app-plus-web world on complexity and performance, but its embedding model is ID's Embed composition (Track G) with the capability discipline OpenDoc lacked.
- **Croquet / Open Cobalt** (Alan Kay, David A. Smith et al., from 2003): replicated computation — every peer runs the same deterministic simulation, synchronising inputs through a router (TeaTime). _Steal/validate:_ ID's journal replay is the same architecture with the journal as the synchronised input log; Croquet's history says the model works and the authoring/tooling layer is where such systems live or die.
- **Plan 9** (Bell Labs; Pike et al., 1995): everything is a file, served by file servers over 9P, composed by **per-process namespaces** — each process assembles its own view by binding resources. This is capability composition in OS form and the direct ancestor to cite for Track D's composed platforms: a platform is a namespace assembled for a world, and two worlds on one host can hold different namespaces. _Steal:_ the assembly view of platforms; _avoid:_ file-shaped interfaces for things that are not honestly files.
- **The capability-security lineage itself**: KeyKOS (Norm Hardy, from the 1980s) proved a commercial OS could run on capabilities alone; **E** (Mark S. Miller et al.) brought object capabilities to a distributed language with CapTP and the petname work Track C builds on; Joule preceded both in the actor line. ID's OCAP spine is this lineage's mainstream arrival — the chapters in Tracks C and G carry the technical thread; this chapter records that the lineage's recurring failure was never the model but distribution and tooling.
- **Inform/Twine**: worlds authored as text with a low floor (Track F covers the authoring surface); their lesson is that prose-shaped authoring recruits authors that code-shaped authoring never reaches.

## Synthesis: what ID already does, and the gaps this history names

| Historical mechanism               | ID today                                        | Gap named by history                                                 |
| ---------------------------------- | ----------------------------------------------- | -------------------------------------------------------------------- |
| MOO objects + in-world programming | Roc worlds over the graph; used-capability scan | Governance/moderation surfaces are not yet designed capabilities     |
| Habitat object affordances         | Graph objects, bundles, journals                | Operator-as-participant tooling (bounded, visible powers) undesigned |
| UO persistence of creations        | Persistent graph + bundle lineage               | Facet-equivalent: per-world rule visibility before joining           |
| Second Life permissions            | Declared + scan-checked capability sets         | Keep grant meaning legible to non-programmers (client UX)            |
| Jini leasing                       | Expiring delegation grants in `id-caps`         | Registrations (names, directory) do not lease/renew yet              |
| Croquet replicated computation     | Journal replay (module hash + seed + journal)   | Authoring/tooling is the historical failure point — invest there     |
| Plan 9 namespaces                  | Capability composition (Embed/Integrate)        | "Platform as assembled namespace" not yet the stated model           |
| HyperCard gradient                 | Starter library (Track F), Roc platform         | No explicit user→author→programmer ramp is specified                 |
| PLATO presence/chat in-platform    | Shell-contract presence                         | Chat/notes as guaranteed platform services, per world, undesigned    |
| FidoNet federation                 | Multi-transport, self-hosting, hosted backstop  | Inter-host governance (disputes across operators) unaddressed        |

## Reflection: what a routine user would want next

- **After 3 months**: to know, before entering a world, who runs it, what rules apply, and what the world can do — the UO/Second Life lesson that legitimacy is a pre-join surface.
- **After 1 year**: their creations to still exist, be findable under names that have not been squatted or silently expired, and to carry a legible statement of what others may do with them.
- **After 2 years**: governance that does not require finding a wizard — disputes, moderation and appeals as ordinary in-world processes with records.
- **After 5 years**: worlds and names that outlive their original host and operator, with the journal and registration history to prove continuity — the Furcadia/PLATO contrast: communities die with hosts unless the system plans otherwise.

## Ideas for the inventory

Appended to [`idea-inventory.toml`](idea-inventory.toml) as IDEA-0476 to IDEA-0483.

| ID        | Idea                                                                                                                                                                        |
| --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| IDEA-0476 | Lease namespace registrations and world-directory listings: entries expire unless renewed, mirroring the expiring delegation grants in `id-caps`.                           |
| IDEA-0477 | Design governance as capabilities: moderation, dispute and appeal actions as declared, journaled capability uses, not operator shell access (the LambdaMOO wizard lesson).  |
| IDEA-0478 | Operator-as-participant tooling: bounded, visible in-world powers for world operators (the Habitat Oracle model), distinct from host administration.                        |
| IDEA-0479 | Pre-join world facts: operator identity, ruleset/facet, capability set and persistence policy shown by the client before joining (the UO facet lesson).                     |
| IDEA-0480 | State platforms as assembled namespaces (Plan 9): a platform declaration is the set of resources bound for a world, diffable between worlds.                                |
| IDEA-0481 | An explicit authoring gradient for ID apps (HyperCard's five levels): browse → annotate → assemble → configure → program, each level a supported surface.                   |
| IDEA-0482 | Presence, chat and notes as guaranteed platform services in every world (the PLATO lesson), implemented over the shell contract rather than per app.                        |
| IDEA-0483 | Host-succession for worlds: a journaled handover of a world's hosting and registration to a new operator, so worlds outlive their first host (the PLATO/Furcadia contrast). |

## Candidate issues

Checked against open issues on 2026-12-03 (title scans for "lease" and "governance" return only pm-stack orchestration and spill-pool items, different domains; no open issue covers these). Recorded here for Phase 2 filing, per the track protocol; this lane files none directly so Phase 2 can dedupe against the other tracks' candidates.

1. **Lease ID namespace and directory registrations** (IDEA-0476): registrations carry a lease term and renewal, reusing the expiry discipline of `agent_delegation.rs`; expired entries leave the directory without an administrator.
2. **Governance capabilities for worlds** (IDEA-0477): a design issue for moderation/dispute/appeal as declared capability uses with journal records — the governance counterpart to Track I's gap pass.
3. **Pre-join world facts surface** (IDEA-0479): client-visible operator, ruleset, capabilities and persistence policy before a join capability is exercised; depends on Track D's declaration format.
