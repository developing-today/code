import { addresses, MailJournal, valid } from "./journal.mjs";
import { openMailbox } from "./imap.mjs";
import { deliverReceipt } from "./catalog.mjs";

// Pins come from the reviewed operator configuration, never message headers.
// Reject the whole inventory on an incomplete or expired two-domain review.
export function policy(env, now) {
  valid(env.MAIL_ENABLED === "read-only-v1");
  const p = JSON.parse(env.MAIL_POLICY);
  valid(Number.isSafeInteger(p.expiresAt) && now() < p.expiresAt);
  for (const field of ["routingReview", "dnsComparison", "primaryLock", "backupLock", "restoreDrill", "capacityReview"])
    valid(typeof p[field] === "string" && /^[a-zA-Z0-9_-]{12,128}$/.test(p[field]));
  valid(p.primaryLock !== p.backupLock && env.ORIGINALS && env.RECOVERY && env.ORIGINALS !== env.RECOVERY);
  valid(Array.isArray(p.sources) && p.sources.length === addresses.length);
  for (const address of addresses) {
    const source = p.sources.find(s => s.address === address);
    valid(source?.exclusive === true && source.variants === false && source.quarantineReviewed === true &&
      typeof source.mailbox === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(source.mailbox) &&
      Array.isArray(source.folders) && source.folders.includes("INBOX") && source.folders.length <= 128 &&
      new Set(source.folders).size === source.folders.length && source.folders.every(f => typeof f === "string") &&
      typeof source.hostname === "string" && source.hostname.length <= 253 &&
      /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+(?:mxrouting\.net|mxroute\.com)$/i.test(source.hostname));
  }
  valid(p.sources[0].mailbox !== p.sources[1].mailbox);
  return p;
}

export async function poll(storage, env, address, connect, now = Date.now) {
  valid(addresses.includes(address));
  const reviewed = policy(env, now);
  const source = reviewed.sources.find(s => s.address === address);
  const journal = new MailJournal(storage, address, source.mailbox);
  const notify = (receipt, signal) => deliverReceipt(env, receipt, signal);
  const result = { sent: 0, retained: 0, failed: 0, quota: "unknown" };
  const stores = [env.ORIGINALS, env.RECOVERY];
  // A reviewed repair is independent of provider availability. Failure of
  // one repair must not suppress new discoveries or other pending notices.
  const repairs = source.restore ?? [];
  if (!Array.isArray(repairs) || repairs.length > 2) result.failed++;
  else for (const repair of repairs) {
    try {
      if (await journal.restore(stores, repair, now)) result.restored = (result.restored ?? 0) + 1;
    } catch { result.failed++; }
  }
  let box;
  try {
    const password = address === addresses[0] ? env.MAIL_TODAY : env.MAIL_COM;
    valid(password && env.MAIL_TODAY && env.MAIL_COM && env.MAIL_TODAY !== env.MAIL_COM);
    const login = () => openMailbox({ connect, hostname: source.hostname, address, password, folders: source.folders });
    box = await login();
    const folders = await box.folders();
    const turn = journal.sql("SELECT turn FROM source WHERE slot=1")[0].turn;
    const count = Math.min(8, folders.length);

    for (let n = 0; n < count; n++) {
      valid(now() < reviewed.expiresAt);
      const folder = folders[(turn + n) % folders.length];
      journal.sql("UPDATE source SET turn=? WHERE slot=1", (turn + n + 1) % folders.length);
      const before = journal.position(folder);
      try {
        const page = await box.scan(folder, before.scanned, before.validity);
        journal.discover(before, page, now());
        if (page.more) result.more = true;
      } catch {
        // Rotate past an unselectable folder. Already discovered messages
        // in the other folders can still make progress on a new session.
        result.failed++;
        await box.close();
        box = await login();
        await box.folders();
        break;
      }
    }
    valid(now() < reviewed.expiresAt);
    const batch = await journal.archive(box, stores, now);
    result.retained = batch.retained;
    result.failed += batch.failed;
    journal.reconcile(source.reconciled);
    const capacity = await box.quota();
    if (capacity) result.quota = capacity.usedBytes >= capacity.limitBytes * 0.8 ? "high" : "ok";
  } catch {
    // Never include a provider transcript, login, mailbox or message in logs.
    result.failed++;
  } finally {
    if (box) await box.close();
  }
  result.sent = await journal.deliver(notify, now);
  return { ...result, ...journal.status() };
}
