// Super command-bus host configuration (Lane QV, #31086).
//
// SUPER_USERS holds account ids (`u-<64 hex>`, see places.mjs `account`)
// granted the graph-scope `super` tier by the host. Drewry's user id is
// not present anywhere in the app config/data (searched 2026-12-24), so
// this ships empty rather than inventing an id: add Drewry's account id
// here and he is mod/super everywhere — every cabinet, the super world,
// and graph commands such as /grant. Until then /grant is unreachable
// and mods can only be seeded by passing `grants` to the host.
//
// Client-side tiers only gate this client's UI. The server must resolve
// tiers from its own grant store before applying moderation/settings
// effects for other users (same rule as commands.md / roles).
export const SUPER_USERS = Object.freeze([])

// Seed grants beyond SUPER_USERS: [{user, tier, scope, target?}] with
// tier user|mod|super and scope game|super|graph (target = cabinet id
// for game scope). Empty by default; /grant manages grants at runtime.
export const SEED_GRANTS = Object.freeze([])
