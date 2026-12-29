// The host pins a viewer-authorized projection. No caller-provided query
// is interpolated into SQL, an upstream URL or a grant.
import { descriptor, digest } from "../graph/pack.mjs";
import { graphId, natural, requireRead } from "../graph/read-pull.mjs";

const encode = x => new TextEncoder().encode(JSON.stringify(x));
const snapshots = new WeakSet();

function validQuery(query) {
  return typeof query === "string" && query.length <= 512 &&
    new TextEncoder().encode(query).length <= 512 && !/[\u0000-\u001f\u007f\ud800-\udfff]/u.test(query) &&
    (query.startsWith("links:") ? graphId(query.slice(6)) :
      /^(?:names|search):/u.test(query) && query.slice(query.indexOf(":") + 1).trim().length > 0);
}

const position = value => typeof value === "string" && /^[1-9][0-9]{0,9}$/.test(value);
const limitOk = n => natural(n) && n > 0 && n <= 250;
export function pageArgs(args) {
  return graphId(args?.ref) && Object.keys(args).length === 4 && validQuery(args.query) &&
    limitOk(args.limit) && (args.cursor === null || (graphId(args.cursor?.context) &&
      position(args.cursor.position) && Object.keys(args.cursor).length === 2));
}

// Copy the six committed fields in the same order as the stream host.
// A persisted JSON object can arrive with its keys in a different order.
export function retainedPageBinding(binding) {
  const { schema, query, limit, snapshot, policy, position } = binding ?? {};
  if (schema !== "id.graph.page/v1" || Object.keys(binding).length !== 6 ||
      typeof policy !== "string" || !/^[a-zA-Z0-9._-]{1,128}$/.test(policy) ||
      !pageArgs({ query, limit, ref: snapshot, cursor: position === null ? null :
        { context: snapshot, position } })) return null;
  return { schema, query, limit, snapshot, policy, position };
}

// Input is already ordered by the trusted index. Pin a private copy once,
// outside the guest's per-frame budget. Host row limits apply before copying.
export function graphPageSnapshot(query, items, maxRows) {
  requireRead(validQuery(query) && natural(maxRows) && Array.isArray(items) &&
    items.length <= maxRows && items.every(graphId), "bad_page");
  const ids = Object.freeze([...items]);
  requireRead(ids.every(graphId) && new Set(ids).size === ids.length, "bad_page");
  const bytes = encode(["id.graph.results/v1", query, ids]);
  const snapshot = Object.freeze({ query, ref: digest(bytes), items: ids, size: bytes.length });
  snapshots.add(snapshot);
  return snapshot;
}

// A local verified collection with its host's authenticated name index.
// Never offer the guest a cursor into the unfiltered backing collection.
export async function projectGraphPages(query, { rows, maxRows, authorize, visible, signal }) {
  requireRead(validQuery(query) && natural(maxRows) && typeof authorize === "function" &&
    typeof visible === "function", "bad_args");
  signal?.throwIfAborted();
  requireRead(await authorize(query, signal) === true, "forbidden");
  const at = query.indexOf(":"), kind = query.slice(0, at), term = query.slice(at + 1);
  const text = term.toLowerCase(), matches = new Set();
  let scanned = 0;
  for await (const row of rows) {
    signal?.throwIfAborted();
    requireRead(++scanned <= maxRows && graphId(row?.id), "budget");
    if (await visible(row.id, signal) !== true) continue;
    const object = row.object;
    requireRead(descriptor(object) === row.id, "bad_content");
    if (object.kind === "link" && (await visible(object.from, signal) !== true ||
        await visible(object.to, signal) !== true)) continue;
    if (object.kind === "property" && await visible(object.subject, signal) !== true) continue;
    if (kind === "links") {
      if (object.kind === "link" && (object.from === term || (object.undirected && object.to === term)))
        matches.add(row.id);
    } else if (kind === "names") {
      if (typeof row.name === "string" && row.name.startsWith(term)) matches.add(row.id);
    } else if ([object.label, object.relation, object.note, object.key, object.value]
      .some(s => typeof s === "string" && s.toLowerCase().includes(text))) matches.add(row.id);
  }
  requireRead(await authorize(query, signal) === true, "forbidden");
  signal?.throwIfAborted();
  return graphPageSnapshot(query, [...matches], maxRows);
}

// The host's visible() must check the current grant, classification and
// membership for this viewer, including dependencies of a link or property.
// resolve() is strictly local. It supplies retained authority on replay too.
export function pageReaders({ resolve, visible, maxPageSize, maxObjectBytes = Number.MAX_SAFE_INTEGER }) {
  requireRead(typeof resolve === "function" && typeof visible === "function" && limitOk(maxPageSize) &&
    natural(maxObjectBytes), "budget");
  async function authorize(binding, signal) {
    signal?.throwIfAborted();
    return binding.schema === "id.graph.page/v1" && graphId(binding.snapshot) && validQuery(binding.query) &&
      limitOk(binding.limit) && binding.limit <= maxPageSize &&
      await visible(binding, binding.snapshot, signal) === true;
  }
  async function current(binding, signal) {
    requireRead(await authorize(binding, signal), "forbidden");
    const snapshot = await resolve(binding, signal);
    requireRead(snapshots.has(snapshot) && snapshot.ref === binding.snapshot &&
      snapshot.query === binding.query, "bad_page");
    requireRead(snapshot.size <= maxObjectBytes, "maxObjectBytes");
    const { position: token, limit } = binding;
    const start = token === null ? 0 : Number(token);
    requireRead(token === null || (position(token) && start % limit === 0 && start < snapshot.items.length), "cursor");
    const end = start + limit;
    const items = snapshot.items.slice(start, end);
    // The host also verifies membership after every asynchronous lookup.
    for (const id of items) {
      signal?.throwIfAborted();
      requireRead(await visible(binding, id, signal) === true, "forbidden");
    }
    requireRead(await authorize(binding, signal), "forbidden");
    signal?.throwIfAborted();
    return { items, next: end < snapshot.items.length ? String(end) : null };
  }
  return {
    authorize,
    async pageSource(binding, signal) { return { bytes: encode(await current(binding, signal)) }; },
    async verifyPage(binding, page, signal) {
      const expected = await current(binding, signal);
      return expected.next === page.next && expected.items.length === page.items.length &&
        expected.items.every((id, i) => page.items[i] === id);
    },
  };
}
