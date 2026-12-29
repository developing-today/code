// A notification authorizes an opaque link only. The account host
// rechecks the original session, notice access and separate mail grant
// while the private mailbox audits the selected mail or document.
import { readBoundedJson } from "../bounded-body.mjs";
import { addresses } from "./journal.mjs";

const unavailable = () => Error("Mail unavailable");
function check(value) {
  if (!value) throw unavailable();
}
const count = n => Number.isSafeInteger(n) && n >= 0;
const fields = (row, names) => row && typeof row === "object" && !Array.isArray(row) &&
  Object.keys(row).length === names.length && names.every(key => Object.hasOwn(row, key));

function guarded(body, authorize) {
  const reader = body.getReader();
  return new ReadableStream({
    async pull(controller) {
      try {
        await authorize();
        const { done, value } = await reader.read();
        await authorize();
        if (done) controller.close();
        else controller.enqueue(value);
      } catch {
        controller.error(unavailable());
        await reader.cancel().catch(() => {});
      }
    },
    cancel() { return reader.cancel().catch(() => {}); },
  }, { highWaterMark: 0 });
}

export async function readMail({ mailboxes, source, trust, actor, resolve, current, op, value, headers }) {
  const summary = op === "mail-summary";
  check(mailboxes && (summary || op === "mail-file") && fields(value, summary ? ["id"] : ["id", "part"]));
  const part = summary ? "summary" : value.part;
  check(summary || part === null || (count(part) && part < 32));
  let ref;
  async function authorize() {
    const card = await resolve(value.id);
    check(current() && card.id === value.id && card.kind === "dmca-email" && card.destination === "priority");
    if (ref === undefined) {
      check(source(card.ref)?.at === card.at);
      ref = card.ref;
    }
    check(card.ref === ref && trust.canReadMail?.(actor, ref) === true);
  }

  for (const address of addresses) {
    await authorize();
    const mailbox = mailboxes.get(mailboxes.idFromName(address));
    const reply = await mailbox.evidence(ref, actor, part);
    if (reply === null) continue;
    try {
      await authorize();
      check(reply.status === 200 && !reply.redirected);
      if (summary) {
        check(reply.headers.get("content-type")?.split(";")[0] === "application/json");
        const row = await readBoundedJson(reply, 512);
        check(fields(row, ["bytes", "parts", "extraction", "ambiguous"]) && count(row.bytes) &&
          count(row.parts) && row.parts <= 32 && ["complete", "manual"].includes(row.extraction) &&
          typeof row.ambiguous === "boolean");
        await authorize();
        return Response.json(row, { headers });
      }
      check(reply.headers.get("content-type") === "application/octet-stream");
      check(reply.body || reply.headers.get("content-length") === "0");
      return new Response(reply.body ? guarded(reply.body, authorize) : null, { headers: {
        ...headers, "content-type": "application/octet-stream", "content-disposition": "attachment",
        "content-security-policy": "default-src 'none'; sandbox",
      } });
    } catch {
      await reply.body?.cancel().catch(() => {});
      throw unavailable();
    }
  }
  throw unavailable();
}
