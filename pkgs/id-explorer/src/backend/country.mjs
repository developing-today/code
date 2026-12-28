// #32514 P2. Privileged first-party website/APK binding only. No guest
// hook or public endpoint. Callers can request only their own projection.
// A synchronous authority owns the scope, review, audit and value source.
export function countryPrivilege(authority) {
  return function request(reason) {
    if (typeof reason !== "string" || !/^[a-z][a-z0-9-]{2,63}$/.test(reason))
      throw Error("country-justification-required");
    const scope = authority.principal();
    if (!scope || !["website", "apk"].includes(scope.surface) ||
        ![scope.actor, scope.artifact].every(value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value)))
      throw Error("country-scope-refused");
    const request = Object.freeze({ privilege: "country.coarse", surface: scope.surface, actor: scope.actor,
      artifact: scope.artifact, reason });
    const review = authority.review(request);
    if (!review || review.approved !== true || typeof review.id !== "string" || !/^[a-f0-9]{64}$/.test(review.id) ||
        !Object.entries(request).every(([key, value]) => review[key] === value))
      throw Error("country-review-required");
    const result = authority.coarse(request);
    const active = authority.principal();
    if (!active || !["actor", "surface", "artifact"].every(key => request[key] === active[key]) ||
        authority.current(request, review.id) !== true || !["declared", "estimated"].includes(result?.source) ||
        typeof result.code !== "string" || !/^[A-Z]{2}$/.test(result.code) ||
        authority.audit(request, review.id) !== true) throw Error("country-unavailable");
    return Object.freeze({ source: result.source, code: result.code });
  };
}
