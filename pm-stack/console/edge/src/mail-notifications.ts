// PM authenticates the caller. Only the ID catalog can resolve that
// verified issuer/subject pair to an explicitly authorized reviewer.
import { readBoundedJson } from "../../../../pkgs/id-explorer/src/bounded-body.mjs";
import { mailPanelScript } from "../../../../pkgs/id-explorer/src/mail/panel.mjs";
import type { Identity } from "../../src/auth.ts";

const host = "pm.security.cab";
const origin = "https://" + host;
export const mailPath = "/private/mail-notifications";
const panel = "/private/mail-panel.js";
const headers = {
  "cache-control": "private, no-store",
  "x-content-type-options": "nosniff",
  "cross-origin-resource-policy": "same-origin",
  "referrer-policy": "no-referrer",
};
const refuse = () => new Response(null, { status: 404, headers });
const isJson = (value: Request | Response) =>
  !value.headers.has("content-encoding") &&
  value.headers.get("content-type")?.split(";")[0].trim().toLowerCase() === "application/json";
const permitted = (request: Request) =>
  request.url === origin + mailPath &&
  request.method === "POST" &&
  request.headers.get("origin") === origin &&
  isJson(request) &&
  !request.signal.aborted;

export interface MailNotices {
  service: { fetch(request: Request): Promise<Response> };
  token?: string;
}

const stable = (id: unknown): id is string =>
  typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const token = (value: unknown): value is string => typeof value === "string" && /^[!-~]{1,128}$/.test(value);

function command(value: unknown) {
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const { op, viewer, before, id, read } = value as Record<string, unknown>;
  const size = Object.keys(value).length;
  if (op === "list") {
    if (size === 1) return { op };
    if (stable(viewer) && size === 2) return { op, viewer };
    if (stable(viewer) && stable(before) && size === 3) return { op, viewer, before };
  }
  if (op === "mark" && stable(viewer) && stable(id) && typeof read === "boolean" && size === 4)
    return { op, viewer, id, read };
  return null;
}

// No response header, evidence bytes, or error body from the service is
// visible to this origin. Check the shape even for successful responses.
async function accepted(reply: Response) {
  if (reply.status !== 200 || reply.redirected || !isJson(reply)) return refuse();
  const value = await readBoundedJson(reply, 64 * 1024);
  if (!value || typeof value !== "object") return refuse();
  const size = Object.keys(value).length;
  if (size === 2 && stable(value.id) && typeof value.read === "boolean") return Response.json(value, { headers });
  if (
    size === 3 &&
    stable(value.viewer) &&
    (value.next === null || stable(value.next)) &&
    Array.isArray(value.items) &&
    value.items.length <= 20 &&
    value.items.every(
      (item: Record<string, unknown>) =>
        item &&
        Object.keys(item).length === 4 &&
        stable(item.id) &&
        stable(item.ref) &&
        Number.isSafeInteger(item.at) &&
        typeof item.read === "boolean",
    )
  )
    return Response.json(value, { headers });
  return refuse();
}

// Intercept before passThroughOnException. Nothing on either path may
// fall through to the tunnel, static assets or a general console action.
export async function privateMailRoute(request: Request, publicHost: string, state: () => Promise<Response>) {
  const path = new URL(request.url).pathname;
  if (path !== mailPath && path !== panel) return null;
  try {
    if (publicHost !== host) return refuse();
    if (path === panel)
      return request.url === origin + panel && request.method === "GET" ? mailPanelScript() : refuse();
    if (!permitted(request)) return refuse();
    return await accepted(await state());
  } catch {
    return refuse();
  }
}

export async function mailNotifications(
  request: Request,
  notices: MailNotices | undefined,
  owner: () => Promise<Identity>,
) {
  const abort = new AbortController();
  const cancel = () => abort.abort();
  const timer = setTimeout(cancel, 10_000);
  request.signal.addEventListener("abort", cancel, { once: true });
  try {
    if (!permitted(request) || !notices?.token || !/^[!-~]{32,512}$/.test(notices.token)) return refuse();
    const body = command(await readBoundedJson(request, 1024));
    if (!body) return refuse();
    const who = await owner();
    if (
      !who.email?.trim() ||
      who.certName ||
      !token(who.sub) ||
      !token(who.via) ||
      /^(loopback|tailscale-serve|mtls)$/i.test(who.via) ||
      abort.signal.aborted
    )
      return refuse();
    const reply = await notices.service.fetch(
      new Request("https://mail-review.internal" + mailPath, {
        method: "POST",
        redirect: "manual",
        signal: abort.signal,
        headers: {
          "content-type": "application/json",
          "x-pm-review-token": notices.token,
          "x-mail-issuer": who.via,
          "x-mail-subject": who.sub,
        },
        body: JSON.stringify(body),
      }),
    );
    const result = await accepted(reply);
    return abort.signal.aborted ? refuse() : result;
  } catch {
    return refuse();
  } finally {
    clearTimeout(timer);
    request.signal.removeEventListener("abort", cancel);
  }
}
