# Drift Haven

## Goals

Let a visitor land in a shared world, learn by playing and invite friends. Give people something to do before anyone else arrives. Keep sign-in optional for the single-player games and the meeting planner.

## Boundaries

- Sky Courier is an original Roc game. The browser supplies controls, route guidance and a view of the three ports. The Roc program owns the trading rules, inventory and progression. Local saves are separate from public game records and can never mint shared currency or items.
- Public Launchpad exposes 16 docks under the existing Durable Object binding. Each dock owns a bounded set of numbered berths, shared lighthouse supplies, barters and recent events. Existing Launchpad accounts can join. Public readers see assigned names, selected companions, decorated rooms, offers and recent actions. Inventory, rate counters and identity keys stay on the server or in the owner's response.
- Use one synchronous SQLite transaction per accepted dock command. Use a server clock for resource renewal, an increasing revision for stale commands, a limit on commands and fixed action types. No background scheduler, passive public posting, unrestricted custom text or external economy. Use the existing named chat and forum for conversations.
- Signal Loom is a second game. Share a reproducible puzzle by number. Crew Calls helps plan real game nights across time zones using explicitly shared invites, replies and calendar exports. Keep planner data out of the shared world and omit shared widgets from these pages.
- Retain existing Explorer Access. Public rooms use Launchpad. The private Worker can serve the independent local activities without receiving the public account cookie.

## Verification plan

Use remote Fleet runs for the Roc and browser hosts, saved-game recovery, a complete delivery route, mobile controls, multi-account state isolation, stale commands, trade conservation, co-operative construction, puzzle solutions and event coordination. Exercise the public worker locally inside workerd with disposable identities. Restrict live release checks to reads and local changes.
