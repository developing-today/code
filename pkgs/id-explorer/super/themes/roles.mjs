export const ROLES = Object.freeze([
  "receptionist",
  "bartender",
  "shopkeeper",
  "referee",
  "curator",
  "guest",
]);

export const DEFAULT_ROLE = "guest";
export const NPC_COUNT_AT_LAUNCH = 0;

export const CAPABILITY_KEYS = Object.freeze([
  "canConfigureShop",
  "canRefSoccer",
  "canCurateArcade",
  "canEditEventLayout",
  "canModerate",
  "canServeDrinks",
  "canManageMail",
  "canTriageFeedback",
  "canOperateJukebox",
  "canControlRave",
  "canManageShopInventory",
  "canPerformOfficialCraft",
  "canControlPitchGates",
  "canManageRoles",
  "canScheduleThemes",
]);

function caps(enabled) {
  const obj = {};
  const allow = new Set(enabled);
  for (const key of CAPABILITY_KEYS) {
    obj[key] = allow.has(key);
  }
  return Object.freeze(obj);
}

export const ROLE_CAPABILITIES = Object.freeze({
  receptionist: caps(["canModerate", "canServeDrinks", "canManageMail", "canTriageFeedback"]),
  bartender: caps(["canServeDrinks", "canOperateJukebox", "canControlRave"]),
  shopkeeper: caps(["canConfigureShop", "canManageShopInventory", "canPerformOfficialCraft"]),
  referee: caps(["canRefSoccer", "canControlPitchGates"]),
  curator: caps([
    "canCurateArcade",
    "canEditEventLayout",
    "canModerate",
    "canOperateJukebox",
    "canControlRave",
    "canManageRoles",
    "canScheduleThemes",
  ]),
  guest: caps([]),
});

const FORBIDDEN_IDS = new Set(["__proto__", "constructor", "prototype", "toString", "valueOf", "hasOwnProperty", "isPrototypeOf", "toLocaleString"]);
const NPC_PREFIX_RE = /^(?:npc|bot)(?:$|[-_:\d])/i;
const AI_PREFIX_RE = /^ai(?:$|[-_:\d])/i;
const SERVICE_PREFIX_RE = /^s-/i;
const CONTROL_RE = /[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\p{Cs}\s]/u;

export function isReservedServiceId(id) {
  return typeof id === "string" && SERVICE_PREFIX_RE.test(id);
}

function isSafeUserId(id) {
  if (typeof id !== "string" || id.length === 0 || id.length > 96) return false;
  if (FORBIDDEN_IDS.has(id) || isReservedServiceId(id)) return false;
  if (typeof id.isWellFormed === "function" && !id.isWellFormed()) return false;
  if (CONTROL_RE.test(id)) return false;
  return true;
}

export function isNpcId(userId) {
  return typeof userId === "string" && (NPC_PREFIX_RE.test(userId) || AI_PREFIX_RE.test(userId));
}

function isNpcKind(kind) {
  if (typeof kind !== "string") return false;
  const normalized = kind.trim().toLowerCase();
  return normalized === "npc" || normalized === "bot" || normalized === "ai";
}

export function isNpcTarget(userId, context) {
  if (context?.isNpc === true || context?.npc === true || isNpcKind(context?.kind)) return true;
  if (isNpcId(userId)) return true;
  if (context && typeof context === "object" && (isNpcId(context.targetId) || isNpcId(context.userId) || isNpcId(context.id) || isNpcId(context.actorId))) return true;
  return false;
}

export function isValidRole(role) {
  return typeof role === "string" && ROLES.includes(role);
}

export function getCapabilitiesForRole(role) {
  return isValidRole(role) ? ROLE_CAPABILITIES[role] : ROLE_CAPABILITIES.guest;
}

export function hasCapability(subjectOrRole, capability) {
  if (typeof capability !== "string" || !CAPABILITY_KEYS.includes(capability)) return false;
  if (subjectOrRole && typeof subjectOrRole === "object") {
    if (
      subjectOrRole.isNpc === true ||
      subjectOrRole.npc === true ||
      isNpcKind(subjectOrRole.kind) ||
      isNpcId(subjectOrRole.id) ||
      isNpcId(subjectOrRole.userId) ||
      isNpcId(subjectOrRole.actorId) ||
      isReservedServiceId(subjectOrRole.id) ||
      isReservedServiceId(subjectOrRole.userId) ||
      isReservedServiceId(subjectOrRole.actorId)
    ) {
      return false;
    }
  }
  const role = typeof subjectOrRole === "string"
    ? subjectOrRole
    : subjectOrRole && typeof subjectOrRole === "object"
      ? subjectOrRole.role
      : null;
  if (!isValidRole(role)) return false;
  const matrix = ROLE_CAPABILITIES[role];
  return Object.hasOwn(matrix, capability) && matrix[capability] === true;
}

export function assertCapability(subjectOrRole, capability, actionLabel = "") {
  if (hasCapability(subjectOrRole, capability)) return true;
  const label = actionLabel ? ` (${actionLabel})` : "";
  const err = new Error(`Forbidden: missing role capability "${String(capability)}"${label}`);
  err.code = "FORBIDDEN_ROLE_CAPABILITY";
  err.status = 403;
  err.capability = String(capability);
  throw err;
}

export function getActiveNpcActors() {
  return Object.freeze([]);
}

export function createRoleRegistry({ initialAssignments = {}, systemGrant = null } = {}) {
  const assignments = new Map();
  const internalToken = systemGrant ?? Symbol("super.role.system");
  const npcActors = Object.freeze([]);

  if (initialAssignments && typeof initialAssignments === "object" && !Array.isArray(initialAssignments)) {
    for (const [userId, role] of Object.entries(initialAssignments)) {
      if (!isSafeUserId(userId) || isNpcTarget(userId, null) || !isValidRole(role)) continue;
      if (role !== DEFAULT_ROLE) assignments.set(userId, role);
    }
  }

  function getRole(userId) {
    if (!isSafeUserId(userId)) return DEFAULT_ROLE;
    return assignments.get(userId) || DEFAULT_ROLE;
  }

  function can(userId, capability) {
    return hasCapability(getRole(userId), capability);
  }

  function requireCapability(userId, capability, actionLabel = "") {
    return assertCapability(getRole(userId), capability, actionLabel);
  }

  function isAuthorizedManager(context) {
    if (!context || typeof context !== "object") return false;
    if (context.systemToken !== undefined && context.systemToken === internalToken) return true;
    if (isSafeUserId(context.actorId) && hasCapability(getRole(context.actorId), "canManageRoles")) return true;
    return false;
  }

  function setRole(targetUserId, nextRole, context = {}) {
    if (isNpcTarget(targetUserId, context)) {
      return { ok: false, reason: "npc_disabled", role: getRole(targetUserId) };
    }
    if (!isSafeUserId(targetUserId)) {
      return { ok: false, reason: "invalid_user", role: DEFAULT_ROLE };
    }
    if (!isValidRole(nextRole)) {
      return { ok: false, reason: "invalid_role", role: getRole(targetUserId) };
    }
    if (!isAuthorizedManager(context)) {
      return { ok: false, reason: "unauthorized", role: getRole(targetUserId) };
    }

    const previousRole = getRole(targetUserId);
    if (nextRole === DEFAULT_ROLE) {
      assignments.delete(targetUserId);
    } else {
      assignments.set(targetUserId, nextRole);
    }
    return {
      ok: true,
      reason: "assigned",
      userId: targetUserId,
      previousRole,
      role: nextRole,
    };
  }

  function clearRole(targetUserId, context = {}) {
    if (isNpcTarget(targetUserId, context)) {
      return { ok: false, reason: "npc_disabled", role: DEFAULT_ROLE };
    }
    if (!isSafeUserId(targetUserId)) {
      return { ok: false, reason: "invalid_user", role: DEFAULT_ROLE };
    }
    const selfVoluntaryStepDown =
      isSafeUserId(context?.actorId) &&
      context.actorId === targetUserId &&
      context?.allowSelfRevoke !== false;

    if (!isAuthorizedManager(context) && !selfVoluntaryStepDown) {
      return { ok: false, reason: "unauthorized", role: getRole(targetUserId) };
    }

    const previousRole = getRole(targetUserId);
    assignments.delete(targetUserId);
    return {
      ok: true,
      reason: "revoked",
      userId: targetUserId,
      previousRole,
      role: DEFAULT_ROLE,
    };
  }

  const registry = {
    npcCount: NPC_COUNT_AT_LAUNCH,
    getRole,
    getCapabilities: userId => getCapabilitiesForRole(getRole(userId)),
    hasCapability: can,
    assertCapability: requireCapability,
    assignRole: setRole,
    revokeRole: clearRole,
    getNpcActors: () => npcActors,
    listAssignments: () => Object.freeze(Array.from(assignments.entries())),
  };
  Object.defineProperty(registry, "systemToken", {
    value: internalToken,
    enumerable: false,
    writable: false,
    configurable: false,
  });
  return registry;
}

export function assignRole(registry, targetUserId, nextRole, context = {}) {
  if (!registry || typeof registry.assignRole !== "function") {
    return { ok: false, reason: "invalid_registry" };
  }
  return registry.assignRole(targetUserId, nextRole, context);
}

export function revokeRole(registry, targetUserId, context = {}) {
  if (!registry || typeof registry.revokeRole !== "function") {
    return { ok: false, reason: "invalid_registry" };
  }
  return registry.revokeRole(targetUserId, context);
}
