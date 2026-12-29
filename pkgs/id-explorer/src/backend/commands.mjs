// Optional, operation-only profile for a service-built, single shared Roc model.
// No host events, simulation ticks, clocks, backend links or ambient effects.
const verb = value => typeof value === "string" && /^[a-z][a-z0-9_]{0,47}$/.test(value);
export function commandProfile(protocol, { route, effects, idle }) {
  if (protocol === undefined) return undefined;
  const verbs = protocol?.commands;
  if (protocol?.name !== "id.roc.command/v1" || Object.keys(protocol).length !== 2 ||
      route !== "roc" || effects.length || idle !== "freeze" ||
      !Array.isArray(verbs) || !verbs.length || verbs.length > 32 ||
      new Set(verbs).size !== verbs.length || ![...verbs].every(verb)) throw Error("backend-admission-refused");
  return { name: protocol.name, commands: [...verbs].sort() };
}

// Authorize the exact first token sent to the guest. Preserve the rest of
// the command byte for byte, including spaces inside item text.
export function acceptsCommand(profile, payload) {
  return typeof payload === "string" && payload.length <= 1024 &&
    !/[\p{Cc}\p{Cs}\p{Zl}\p{Zp}\p{Bidi_Control}]/u.test(payload) &&
    profile.commands.includes(payload.split(" ", 1)[0]) && new TextEncoder().encode(payload).length <= 1024;
}
