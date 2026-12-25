// Super command bus: permission tiers, slash/@ triggers, BusyBox-style
// conveniences, and per-user aliases that carry across games and cabinets.
//
// Entry points (game chat, text box, Quake terminal, buttons) all hand the
// raw line to `bus.run(line, context)`; this module owns parsing, alias
// expansion, permission and scope checks, and dispatch. Hosts inject the
// effects (settings store, moderation hooks, persistence) so the same bus
// works client-side for conveniences and server-side for enforcement —
// never trust a client-supplied tier: resolve it from `tiers` server-side.

export const TIERS = ['user', 'mod', 'super']
export const SCOPES = ['game', 'super', 'graph']
const tierRank = tier => TIERS.indexOf(tier)
const scopeRank = scope => SCOPES.indexOf(scope)

// A grant is {user, tier, scope, target?}: a mod of one game holds
// {tier:'mod', scope:'game', target:'<cabinet id>'} and cannot act in
// another cabinet, the super world, or the graph. Super-users hold
// {tier:'super', scope:'graph'} and may act anywhere.
export function createTierStore(grants = []) {
  const rows = grants.map(g => ({ ...g }))
  const covers = (g, scope, target) =>
    scopeRank(g.scope) >= scopeRank(scope) &&
    (g.scope !== 'game' || scope !== 'game' || g.target === target)
  return {
    tierOf(user, scope = 'game', target = null) {
      let best = 'user'
      for (const g of rows)
        if (g.user === user && covers(g, scope, target) && tierRank(g.tier) > tierRank(best))
          best = g.tier
      return best
    },
    grant(grant) {
      if (!TIERS.includes(grant.tier) || !SCOPES.includes(grant.scope))
        return { ok: false, error: 'unknown tier or scope' }
      if (grant.scope === 'game' && !grant.target)
        return { ok: false, error: 'game-scope grant needs a target cabinet' }
      rows.push({ ...grant })
      return { ok: true }
    },
    revoke(user, scope, target = null) {
      const before = rows.length
      for (let i = rows.length - 1; i >= 0; i--)
        if (rows[i].user === user && rows[i].scope === scope && (rows[i].target ?? null) === target)
          rows.splice(i, 1)
      return { ok: true, removed: before - rows.length }
    },
    list: () => rows.map(g => ({ ...g })),
  }
}

// Aliases persist per user (not per cabinet), so they carry with the user
// across games. `storage` is any {get(key), set(key, value)} pair —
// localStorage on the client, the account record on the server.
export function createAliasStore(storage) {
  const key = user => `super:aliases:${user}`
  const load = user => {
    try { return JSON.parse(storage.get(key(user)) ?? '{}') } catch { return {} }
  }
  return {
    list: user => ({ ...load(user) }),
    set(user, name, expansion) {
      if (!/^[a-z][a-z0-9_-]{0,31}$/.test(name)) return { ok: false, error: 'bad alias name' }
      if (!expansion?.trim()) return { ok: false, error: 'empty expansion' }
      const aliases = load(user)
      aliases[name] = expansion.trim()
      storage.set(key(user), JSON.stringify(aliases))
      return { ok: true }
    },
    unset(user, name) {
      const aliases = load(user)
      const had = name in aliases
      delete aliases[name]
      storage.set(key(user), JSON.stringify(aliases))
      return { ok: true, removed: had }
    },
  }
}

export function parseCommand(line) {
  const text = String(line ?? '').trim()
  if (!text.startsWith('/') && !text.startsWith('@')) return null
  const [head, ...rest] = text.slice(1).split(/\s+/)
  if (!head) return null
  return { trigger: text[0], name: head.toLowerCase(), args: rest, raw: text }
}

// Expand a leading alias, following chains with a cycle/depth guard.
// Extra args typed after the alias are appended to the expansion.
export function expandAlias(parsed, aliases, depth = 0) {
  if (!parsed || depth > 8) return parsed
  const expansion = aliases[parsed.name]
  if (!expansion) return parsed
  const inner = parseCommand(expansion.startsWith('/') || expansion.startsWith('@') ? expansion : `/${expansion}`)
  if (!inner || inner.name === parsed.name) return parsed
  return expandAlias({ ...inner, args: [...inner.args, ...parsed.args] }, aliases, depth + 1)
}

export function createCommandBus({ tiers, aliases, settings, moderation, superUsers = [] } = {}) {
  const tierStore = tiers ?? createTierStore(superUsers.map(user => ({ user, tier: 'super', scope: 'graph' })))
  const commands = new Map()
  const register = (name, spec) => commands.set(name, { name, tier: 'user', scope: 'game', ...spec })

  register('help', {
    help: 'list commands you may run here',
    run: ({ tier }) => ({
      ok: true,
      lines: [...commands.values()]
        .filter(c => tierRank(tier) >= tierRank(c.tier))
        .map(c => `/${c.name} — ${c.help} [${c.tier}/${c.scope}]`),
    }),
  })
  register('whoami', {
    help: 'show your identity, tier and scope here',
    run: ({ user, tier, scope, target }) => ({ ok: true, lines: [`${user} · ${tier} · ${scope}${target ? `:${target}` : ''}`] }),
  })
  register('alias', {
    help: 'alias list | alias set <name> <expansion…> | alias unset <name>',
    run: ({ user, args }) => {
      if (!aliases) return { ok: false, error: 'aliases unavailable here' }
      const [verb, name, ...rest] = args
      if (!verb || verb === 'list')
        return { ok: true, lines: Object.entries(aliases.list(user)).map(([k, v]) => `${k} = ${v}`) }
      if (verb === 'set') return aliases.set(user, name ?? '', rest.join(' '))
      if (verb === 'unset') return aliases.unset(user, name ?? '')
      return { ok: false, error: 'usage: alias list|set|unset' }
    },
  })
  register('set', {
    help: 'set <key> <value> — your settings; mods may set cabinet settings with set @<cabinet> <key> <value>',
    run: ({ user, tier, scope, target, args }) => {
      if (!settings) return { ok: false, error: 'settings unavailable here' }
      let [key, ...rest] = args
      let owner = user
      if (key?.startsWith('@')) {
        // Writing another scope's settings needs mod tier in that scope.
        if (tierRank(tier) < tierRank('mod'))
          return { ok: false, error: 'permission denied: cabinet settings need mod' }
        owner = key.slice(1)
        ;[key, ...rest] = rest
      }
      if (!key || !rest.length) return { ok: false, error: 'usage: set <key> <value>' }
      const applied = settings.set(owner, key, rest.join(' '))
      if (applied && applied.ok === false) return applied
      return { ok: true, lines: [`${owner} ${key} = ${rest.join(' ')}`] }
    },
  })
  register('get', {
    help: 'get <key> — read one of your settings',
    run: ({ user, args }) => {
      if (!settings || !args[0]) return { ok: false, error: 'usage: get <key>' }
      const value = settings.get(user, args[0])
      return { ok: true, lines: [`${args[0]} = ${value ?? '(unset)'}`] }
    },
  })
  // Moderation hooks are Lane QN's; the bus only gates and forwards.
  register('mute', {
    tier: 'mod', help: 'mute <user> — mod: mute a user in this scope',
    run: ({ user, scope, target, args }) =>
      moderation?.mute ? moderation.mute({ by: user, scope, target, user: args[0] })
        : { ok: false, error: 'moderation unavailable here' },
  })
  register('block', {
    tier: 'mod', help: 'block <message-id> — mod: block a message in this scope',
    run: ({ user, scope, target, args }) =>
      moderation?.block ? moderation.block({ by: user, scope, target, message: args[0] })
        : { ok: false, error: 'moderation unavailable here' },
  })
  register('grant', {
    tier: 'super', scope: 'graph', help: 'grant <user> <mod|super> <game|super|graph> [cabinet] — super only',
    run: ({ args }) => tierStore.grant({ user: args[0], tier: args[1], scope: args[2], target: args[3] ?? null }),
  })
  register('revoke', {
    tier: 'super', scope: 'graph', help: 'revoke <user> <scope> [cabinet] — super only',
    run: ({ args }) => tierStore.revoke(args[0], args[1], args[2] ?? null),
  })

  return {
    register,
    tiers: tierStore,
    // context: {user, scope='game', target=cabinetId|null}
    run(line, { user, scope = 'game', target = null } = {}) {
      const parsed = parseCommand(line)
      if (!parsed) return { ok: false, error: 'not a command', chat: true }
      const expanded = expandAlias(parsed, aliases?.list(user) ?? {})
      const command = commands.get(expanded.name)
      if (!command) return { ok: false, error: `unknown command /${expanded.name} — try /help` }
      // Resolve tier at the command's own scope: a super-user may run a
      // graph command from inside a game, but a game mod's grant does not
      // cover super/graph scope, so it resolves to plain user there.
      const effectiveScope = command.scope === 'game' ? scope : command.scope
      const tier = tierStore.tierOf(user, effectiveScope, effectiveScope === 'game' ? target : null)
      if (tierRank(tier) < tierRank(command.tier))
        return { ok: false, error: `permission denied: /${command.name} needs ${command.tier}, you are ${tier} here` }
      return command.run({ user, tier, scope, target, args: expanded.args, bus: this })
    },
  }
}
