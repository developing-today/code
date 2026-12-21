export function pairingErrorKind(error) {
  if (error?.code === "pairing_code_wrong") return "wrong";
  if (error?.code === "pairing_code_expired") return "expired";
  if (error?.code === "pairing_rate_limited") return "rate-limited";
  return "other";
}

export function pairingErrorMessage(error) {
  switch (pairingErrorKind(error)) {
    case "wrong": return "That code is incorrect. Return to the Launchpad app and request a new one.";
    case "expired": return "This code expired. Return to the Launchpad app and request a new one.";
    case "rate-limited": return "Too many active Launchpad requests. Wait a few minutes before trying again.";
    default: return error?.message || "Could not complete the Launchpad handoff.";
  }
}

export function recoverPairingApproval(error, field, submit) {
  const kind=pairingErrorKind(error);
  if (kind!=="wrong" && kind!=="expired") return null;
  field.value="";
  submit.disabled=true;
  return pairingErrorMessage(error);
}

export class PairingStartGate {
  blockedUntil = 0;

  canStart(now = Date.now()) {
    return now >= this.blockedUntil;
  }

  blockFor(seconds, now = Date.now()) {
    const boundedSeconds = Number.isFinite(seconds) ? Math.max(1, Math.min(300, seconds)) : 180;
    this.blockedUntil = Math.max(this.blockedUntil, now + boundedSeconds * 1000);
    return this.blockedUntil;
  }

  remainingMs(now = Date.now()) {
    return Math.max(0, this.blockedUntil - now);
  }
}
