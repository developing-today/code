// A destination is an explicit choice even when malformed or empty. A web
// host without that transport must never quietly send the request elsewhere.
const target = key => /^(?:iroh(?:id|node|nodeid|endpoint|endpointid)?|dns(?:name)?|peer(?:id)?|node(?:id)?|endpoint|server|graph(?:url|endpoint)?|offline|private|local|tenant|relay|host)$/i.test(key.replace(/[-_]/g, ""));
export function hasOverride(params) {
  return [...params.keys()].some(target);
}
export function withTarget(href, source = new URL(location.href)) {
  const dest = new URL(href, source);
  if (dest.origin !== source.origin || !hasOverride(source.searchParams) || hasOverride(dest.searchParams)) return href;
  for (const [key,value] of source.searchParams) if (target(key)) dest.searchParams.append(key,value);
  return dest.href;
}
