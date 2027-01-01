// Super command-bus host configuration (Lane QV, #31086).
//
// SUPER_USERS holds account ids (`u-<64 hex>`, see places.mjs `account`)
// granted the graph-scope `super` tier by the host. Drewry supplied his
// id on 2026-12-31; he is mod/super everywhere — every cabinet, the
// super world, and graph commands such as /grant. The same id is the
// server-side owner bootstrap in wrangler.launchpad.jsonc
// (SUPER_MOD_ACTORS → curator/canModerate in world.mjs getRole).
//
// Client-side tiers only gate this client's UI. The server must resolve
// tiers from its own grant store before applying moderation/settings
// effects for other users (same rule as commands.md / roles).
export const SUPER_USERS = Object.freeze(["u-489103096c6da59de0672a29767bacba674945572087d207ea5d02b8a5ed5bc5"])

// Seed grants beyond SUPER_USERS: [{user, tier, scope, target?}] with
// tier user|mod|super and scope game|super|graph (target = cabinet id
// for game scope). Empty by default; /grant manages grants at runtime.
export const SEED_GRANTS = Object.freeze([])
