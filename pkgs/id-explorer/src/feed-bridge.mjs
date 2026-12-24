// Called only after Explorer's Access and membership gate. This is a
// one-way public read, with no Explorer identity at the Launchpad actor.
const origin = "https://id-launchpad.developing-today.workers.dev";
const route = "/try/graph/api";
const headers = {"cache-control":"private, no-store", "x-content-type-options":"nosniff"};
const reject = (status,error) => Response.json({error}, {status,headers});

export async function publicFeed(request, community) {
  if (request.method !== "GET") return reject(405,"Use GET for public activity");
  const url = new URL(request.url);
  const p = url.searchParams, feed = p.get("feed");
  if (url.pathname !== route || !["recent","forum","chat","links","connections","room"].includes(feed))
    return reject(400,"Choose a public feed");
  const allowed = new Set(["feed","limit","before","after"]);
  if (feed === "room") {
    allowed.add("room");
    if (!p.has("room") || !/^[a-z0-9][a-z0-9_-]{0,47}$/.test(p.get("room")))
      return reject(400,"Invalid room");
  }
  if (p.has("before") && p.has("after")) return reject(400,"Choose one cursor");
  const dest = new URL(route,origin);
  for (const [key,value] of p) {
    if (!allowed.delete(key)) return reject(400,"Unexpected feed parameter");
    if (key !== "feed" && key !== "room" && (!/^[1-9]\d*$/.test(value) ||
        !Number.isSafeInteger(Number(value)) || (key === "limit" && Number(value)>50)))
      return reject(400,"Invalid cursor or limit");
    dest.searchParams.set(key,value);
  }
  if (!community) return reject(503,"Public activity unavailable");
  try {
    const catalog = community.get(community.idFromName("catalog"));
    const result = await catalog.fetch(new Request(dest,{redirect:"manual"}));
    if (result.status===200 && result.headers.get("content-type")?.split(";")[0]==="application/json") {
      return new Response(result.body, {headers:{...headers,
        "content-type":"application/json","X-ID-Public-Origin":origin}});
    }
  } catch { /* Return no provider details. */ }
  return reject(503,"Public activity unavailable");
}
