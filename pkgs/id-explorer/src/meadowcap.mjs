// #32492 namespace scopes in the Meadowcap algebra. The catalog verifies
// signatures, issuer = parent recipient, and the live, unrevoked lineage.
// Here an area uses a stable graph ID, segment prefix and [start,end) ms.
import { splitName } from "./graph-names.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { stableId } from "./namespace-registry.mjs";

export const DEFAULT_GRANT_MS = 30 * 86_400_000;
export const MAX_DELEGATION_DEPTH = 64; // id-grants::MAX_DELEGATION_DEPTH

// Managing publish grants does not confer direct authority to publish.
// No role has an ownership, transfer or grant-of-ownership operation.
const roles = new Map([
  ["preview", { operations: ["preview"], issues: [], depth: 0 }],
  ["publish", { operations: ["publish"], issues: [], depth: 0 }],
  ["manage-delegates", { operations: ["manage-delegates"], issues: ["publish"], depth: 1 }],
  ["admin", { operations: ["publish", "manage-delegates", "admin"],
    issues: ["publish", "manage-delegates", "admin"], depth: 2 }],
]);

const areaFields = ["namespace", "prefix", "role", "recipient", "start", "end", "depth"];
const actionFields = ["namespace", "path", "operation", "at", "recipient"];
const natural = value => Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0);

function check(condition) {
  if (!condition) throw Object.assign(new Error("Invalid namespace scope"), { code: "scope" });
}

// Read only own data properties. Unknown or hidden fields must not change
// the meaning of a signed scope when it crosses a serialization boundary.
function fields(input, allowed) {
  check(input && typeof input === "object" && [null, Object.prototype].includes(Object.getPrototypeOf(input)));
  const copy = Object.create(null);
  for (const key of Reflect.ownKeys(input)) {
    check(allowed.includes(key));
    const field = Object.getOwnPropertyDescriptor(input, key);
    check(field?.enumerable && Object.hasOwn(field, "value") && field.value !== undefined);
    copy[key] = field.value;
  }
  return copy;
}

function pathIn(namespace, path) {
  // Reuse the exact graph binding grammar. An empty prefix denotes the
  // namespace root. A publish operation must name an actual binding.
  return path === "" || (typeof path === "string" && splitName(namespace + "/" + path)?.path === path);
}

function covers(prefix, path) {
  return prefix === "" || path === prefix || path.startsWith(prefix + "/");
}

function area(input, create, preview = false) {
  const row = fields(input, areaFields);
  const { namespace, prefix, role, recipient, start } = row;
  check(typeof namespace === "string" && stableId.test(namespace) && pathIn(namespace, prefix));
  check(roles.has(role) && validPersonID(recipient) && natural(start));
  const end = create && row.end === undefined ? start + DEFAULT_GRANT_MS : row.end;
  const depth = create && row.depth === undefined ? roles.get(role).depth : row.depth;
  check(natural(end) && start < end && natural(depth) && depth <= MAX_DELEGATION_DEPTH);
  check((role === "preview") === preview);
  check(!preview || (prefix !== "" && depth === 0 && row.end !== undefined));
  check(role !== "publish" || depth === 0);
  return Object.freeze({ namespace, prefix, role, recipient, start, end, depth });
}

// Only creation can supply defaults. Persisted areas must carry all fields.
export function namespaceArea(input) {
  return area(input, true);
}

// A new recipient can receive only the authority that the parent may
// delegate. The caller must also authenticate the issuer and check
// permits(parent, ...) at the time of delegation.
export function attenuates(parent, child) {
  try {
    const from = area(parent, false), to = area(child, false);
    return from.namespace === to.namespace && covers(from.prefix, to.prefix) &&
      from.start <= to.start && to.end <= from.end && to.depth < from.depth &&
      roles.get(from.role).issues.includes(to.role);
  } catch { return false; }
}

// A private choice to view one group's draft can never be encoded as a
// namespace grant, delegated or inferred from a publisher role.
export function previewArea(input) {
  return area(input, true, true);
}

export function permits(grant, action) {
  try {
    const { namespace, path, operation, at, recipient } = fields(action, actionFields);
    const scope = area(grant, false, operation === "preview");
    return namespace === scope.namespace && recipient === scope.recipient &&
      natural(at) && scope.start <= at && at < scope.end && roles.get(scope.role).operations.includes(operation) &&
      pathIn(namespace, path) && (path !== "" || operation !== "publish") &&
      (operation === "preview" ? scope.prefix === path : covers(scope.prefix, path));
  } catch { return false; }
}
