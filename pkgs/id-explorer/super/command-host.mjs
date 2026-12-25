// Super command-bus host wiring (Lane QV, #31086).
//
// Lane QT landed the bus (commands.mjs); this module is the host side:
// superUsers/grants config, settings + moderation + alias-storage
// adapters over the surfaces main.mjs already has, and `route()` — the
// one entry point chat, the auto text box, the pop-out Quake terminal
// and on-screen buttons hand a raw line to. Plain chat and chat-channel
// prefixes (/g /r /s /y /w /c, atmosphere.mjs) stay chat, never commands.
import { createAliasStore, createCommandBus, createTierStore } from './commands.mjs'
import { defaults, options } from './controls.mjs'
import { SEED_GRANTS, SUPER_USERS } from './command-config.mjs'

// Friendly /set keys mapped onto controls.mjs preference keys.
const SETTING_ALIASES = {
  'chat-position': 'chatButton',
  'chat-button': 'chatButton',
  'tap-walk': 'tapWalk',
  'drag-walk': 'dragWalk',
  'left-handed': 'leftHanded',
  'control-size': 'controlSize',
  'show-pad': 'showPad',
  'run-mode': 'runMode',
  'camera-zoom': 'cameraZoom',
}
const CHANNEL_PREFIX = /^\/(global|room|say|yell|whisper|cabinet|g|r|s|y|w|c)(\s|$)/i

function coerce(value) {
  if (value === 'true' || value === 'on') return true
  if (value === 'false' || value === 'off') return false
  const n = Number(value)
  return value.trim() !== '' && Number.isFinite(n) ? n : value
}

// storage: localStorage-shaped {getItem,setItem} (alias persistence,
// keyed by user inside commands.mjs so aliases carry across cabinets).
// local/save: main.mjs profile-scoped JSON store (cabinet settings,
// mutes, blocked-message records). preferences/persist: live controls
// preferences object + the host's save-and-apply callback.
// safety: optional QN moderation hook {blockMessage?, muteUser?} —
// effects are recorded locally first, then forwarded when present.
export function createSuperCommandHost({
  storage,
  local = () => null,
  save = () => false,
  preferences = {},
  persist = () => {},
  safety = null,
  user = () => null,
  superUsers = SUPER_USERS,
  grants = SEED_GRANTS,
} = {}) {
  const aliasStorage = {
    get: key => { try { return storage?.getItem(key) ?? null } catch { return null } },
    set: (key, value) => { try { storage?.setItem(key, value) } catch { /* full/blocked: aliases stay session-only */ } },
  }
  const extra = () => local('commandSettings', {}) ?? {}
  const settings = {
    get(owner, key) {
      const prefKey = SETTING_ALIASES[key] ?? key
      if (owner && owner === user() && prefKey in defaults && preferences[prefKey] !== undefined)
        return preferences[prefKey]
      return extra()[`${owner}:${key}`]
    },
    set(owner, key, value) {
      const prefKey = SETTING_ALIASES[key] ?? key
      // Own known preference: validate through controls.options() so a
      // bad /set value can never corrupt the live preferences.
      if (owner === user() && prefKey in defaults) {
        const next = options({ ...preferences, [prefKey]: coerce(value) })
        if (next[prefKey] !== coerce(value))
          return { ok: false, error: `invalid value for ${key}: ${value}` }
        Object.assign(preferences, next)
        persist(preferences)
        return { ok: true }
      }
      // Cabinet settings (owner = cabinet id) and unknown keys persist
      // in the profile store; the bus already gated cabinet writes to mod.
      save('commandSettings', { ...extra(), [`${owner}:${key}`]: value })
      return { ok: true }
    },
  }
  const moderation = {
    mute({ user }) {
      if (!user) return { ok: false, error: 'usage: mute <user>' }
      // Same flag the people list already honours (main.mjs mute.<id>).
      save(`mute.${user}`, true)
      safety?.muteUser?.(user)
      return { ok: true, lines: [`muted ${user}`] }
    },
    block({ by, scope, target, message }) {
      if (!message) return { ok: false, error: 'usage: block <message-id>' }
      const blocked = local('blockedMessages', []) ?? []
      if (!blocked.some(b => b.message === message))
        save('blockedMessages', [...blocked, { message, by, scope, target, at: Date.now() }])
      // QN hook: excludes the message from chat-log view/Cloudflare sync.
      safety?.blockMessage?.(message)
      return { ok: true, lines: [`blocked message ${message}`] }
    },
  }
  const tiers = createTierStore([
    ...superUsers.map(user => ({ user, tier: 'super', scope: 'graph' })),
    ...grants,
  ])
  const bus = createCommandBus({
    tiers,
    aliases: createAliasStore(aliasStorage),
    settings,
    moderation,
  })
  return {
    bus,
    // Returns {chat:true} for plain chat / channel prefixes (caller
    // sends as chat), else {chat:false, ok, text} for the caller to
    // show locally — command output is never broadcast as chat.
    route(line, { user, scope = 'super', target = null } = {}) {
      const typed = typeof line === 'string' ? line.trim() : ''
      if (!typed || CHANNEL_PREFIX.test(typed)) return { chat: true }
      const result = bus.run(typed, { user, scope, target })
      if (result.chat) return { chat: true }
      const text = result.ok ? (result.lines ?? []).join('\n') || 'ok' : (result.error ?? 'command failed')
      return { chat: false, ok: Boolean(result.ok), text, result }
    },
  }
}
