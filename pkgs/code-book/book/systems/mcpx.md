# mcpx

mcpx is the project's MCP gateway: it puts every MCP (Model Context
Protocol) server behind one local daemon and gives agents a TypeScript
client — code mode — instead of dozens of tool schemas in context. A script
written once runs again at no context cost; a script that earns its place is
published as a named script. One MCP configuration is shared across clients,
can be shared on the tailnet, and carries per-client policy: which servers a
client may see, and the capability ceiling it runs under.

mcpx is the oldest book in the project and the largest: 84 chapters and
about 288,000 words at the 2026-11-23 audit, published at the Pages site
root. Its book predates the house form the later books follow, and the
2026-11-23 run aligned it: a coverage audit against the binary's own dumped
surface, with disagreements filed as #13420 and #13422.

## Current state (2026-11-30T11:28Z)

- **Active P0 emergency (`#16561`):** `main-broken` MCPX CI failure
  (`priority/critical`, `status/in-progress`, `queue/claimed`) is the top
  live override on MCPX (`#3016` closed `2026-11-30T07:31Z`; `#16797` closed
  `03:17Z`).
- **Live issue census (`2026-11-30T11:28Z`):** **51** live open MCPX-domain
  issues (`9` `app/mcpx`, `24` `epic/mcpx-platform`, plus seam/adjacent
  issues).
- The daemon, about 50 commands and 252 settings are live. Census figures in
  programme documents rot fast, and the mcpx audit re-derived them from the
  binary on the day: the settings count differs by whether test fixtures are
  counted, and the book states its counting rule with the number.
- Completion work is merged-list item 25, with major Census B trackers now
  closed: supervisor design (`#1384`, closed 2026-11-30), supervised stdio
  by default (`#9963`, closed 2026-11-30), session resume (`#1414`, closed
  2026-11-25), and both held exemption trackers (`#8473` closed 2026-11-23;
  `#8472` closed 2026-11-26). OAuth for remote servers (`#1950`) remains
  **OPEN** for follow-on work alongside `#13264`, `#1900`, and `#1877`.
- **Documentation contract (`DOC-01`):** added in `pkgs/mcpx/docs/story.md`,
  preserving `pkgs/mcpx/README.md` as a symlink to `docs/story.md`.
- The Atlas integration is live: the laptop's mcpx carries the `atlas`
  remote server, so agents reach Atlas search through the gateway.

## Where its detail lives

- Book: the [mcpx book](https://developing-today.github.io/code/) — the site
  root (130 chapters, sources at `pkgs/mcpx/docs/`).
- Canonical issue map: the mcpx book's [issue
  map](https://developing-today.github.io/code/program/issue-map.html).
- This programme's slice: the mcpx book's [high-level
  roadmap](https://developing-today.github.io/code/program/high-level-roadmap.html)
  carries mcpx's share of the merged list (item 25 in full), alongside
  super-tracker [#1900](https://github.com/developing-today/code/issues/1900).
- Programme tracker: [#13264](https://github.com/developing-today/code/issues/13264).
- Merged-list items: 25 is mcpx-primary; mcpx also carries cross-links to
  items 12, 14, 22, 27, 28, 29 and 30.
