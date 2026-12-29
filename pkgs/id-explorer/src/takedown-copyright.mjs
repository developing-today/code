// #32552 private form intake. The signed event commits to the exact
// contact record. Contact values never enter a graph submission, case
// report, log entry or notification. There is no mail adapter here.
import { canReadNamespace, claimDecision } from "./namespace-policy.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";

const graph = value => typeof value === "string" && stableId.test(value);
function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

export function initializeCopyright(sql) {
  sql(`CREATE TABLE IF NOT EXISTS takedown_contacts(
    filing TEXT PRIMARY KEY, commitment TEXT NOT NULL,
    real_name TEXT NOT NULL, address TEXT NOT NULL)`);
  sql(`CREATE TABLE IF NOT EXISTS takedown_contact_reads(
    seq INTEGER PRIMARY KEY, filing TEXT NOT NULL REFERENCES takedown_contacts(filing),
    operator TEXT NOT NULL, at INTEGER NOT NULL)`);
  for (const table of ["contacts", "contact_reads"]) {
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_${table}_${op}
      BEFORE ${op} ON takedown_${table} BEGIN SELECT RAISE(ABORT,'immutable contact record'); END`);
  }
}

function value(row, name, max) {
  const field = Object.getOwnPropertyDescriptor(row, name);
  const text = field?.value;
  check(field?.enumerable && typeof text === "string" && text.trim() && text.length <= max &&
    !/[\u0000-\u0009\u000b-\u001f\p{Bidi_Control}\p{Cs}]/u.test(text));
  return text;
}

// Capture synchronously, before the first signature or session await.
export function contactRecord(actor, nonce, input) {
  check(input && [Object.prototype, null].includes(Object.getPrototypeOf(input)) && Reflect.ownKeys(input).length === 2);
  const realName = value(input, "realName", 256), address = value(input, "address", 2048);
  check(!realName.includes("\n"));
  const commitment = graphRecord({ schema: "id.dmca.contact/v1", actor, nonce, realName, address }).id;
  return Object.freeze({ realName, address, commitment });
}

export function validateCopyright(event, contact) {
  const { data, actor, nonce } = event;
  if (!Object.hasOwn(data, "copyright")) {
    check(contact === null);
    return null;
  }
  const item = data.copyright;
  check(item && Object.keys(item).join() === "claim,contact,kind,ownership");
  if (item.kind === "regular") {
    check(item.claim === null && item.ownership === null && item.contact === null && contact === null);
    return null;
  }
  check(item.kind === "official" && graph(item.contact) && graph(item.ownership));
  check(item.claim === null ? data.targets.every(target => target.scope === "object") :
    graph(item.claim) && item.claim !== item.ownership);
  for (const id of [item.claim, item.ownership]) {
    if (id !== null) check(data.evidence.some(ref => ref.kind === "support" && ref.id === id));
  }
  const captured = contactRecord(actor, nonce, contact);
  check(captured.commitment === item.contact);
  return captured;
}

// Do not substitute a caller's claim of ownership for verified evidence.
// The trusted host binds the supplied rights proof to this actor and each
// exact target, and supplies the same live evidence as the claim service.
export function assessCopyright(event, trust, ceiling) {
  const { data, actor } = event;
  if (data.copyright?.kind !== "official") return null;
  const { ownership, claim } = data.copyright;
  return data.targets.map(target => {
    const grant = trust.copyrightClaim?.(actor, target, claim, ownership);
    check(grant && grant.actor === actor && grant.scope === target.scope && grant.id === target.id &&
      grant.namespace === target.namespace && grant.ownership === ownership && grant.claim === claim &&
      graph(grant.proof) && grant.evidence?.ceiling === ceiling);
    let result;
    try {
      result = claimDecision(grant.name, actor, grant.evidence, grant.established, Date.now());
    } catch { check(false); }
    check(canReadNamespace(result.classification, ceiling));
    return { proof: grant.proof, ...result };
  });
}

export function saveContact(sql, filing, record) {
  sql("INSERT INTO takedown_contacts VALUES(?,?,?,?)", filing, record.commitment, record.realName, record.address);
}

export function readContact(sql, filing, actor, trust) {
  check(graph(filing) && trust.copyrightOperator?.(actor) === true &&
    canReadNamespace("private", trust.ceiling(actor)));
  const row = sql(`SELECT c.real_name AS realName,c.address,c.commitment,coalesce(f.signed,h.signed) AS signed
    FROM takedown_contacts c LEFT JOIN takedown_filings f ON f.id=c.filing
    LEFT JOIN takedown_holds h ON h.id=c.filing WHERE c.filing=?`, filing)[0];
  check(row?.signed);
  const { realName, address } = row;
  const record = validateCopyright(JSON.parse(row.signed).event, { realName, address });
  check(record && record.commitment === row.commitment);
  sql("INSERT INTO takedown_contact_reads(filing,operator,at) VALUES(?,?,?)", filing, actor, Date.now());
  return { realName, address };
}
