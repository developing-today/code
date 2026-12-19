// A public score is a player's claim, never proof of a win. Local saves,
// match inputs, other seats and the list of accounts you follow stay private.
import { initializeWake, wakeBoard, submitWake, wakeStandings } from "./wake-league.mjs";
import { hasSoloBoard, maxPoints } from "../player/club/app-services.mjs";
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";

const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const ready = new WeakSet();
const publisher = id => typeof id === "string" && /^u-[0-9a-f]{64}$/.test(id);

class LeagueError extends Error {
  constructor(message, status) { super(message); this.status = status; }
}
function check(value, message, status = 400) {
  if (!value) throw new LeagueError(message, status);
}

function database(storage) {
  const query = (sql, ...args) => storage.sql.exec(sql, ...args).toArray();
  if (!ready.has(storage)) {
    query("CREATE TABLE IF NOT EXISTS league_players(id TEXT PRIMARY KEY, name TEXT NOT NULL, avatar TEXT NOT NULL)");
    query(`CREATE TABLE IF NOT EXISTS league_scores(
      id TEXT NOT NULL, game TEXT NOT NULL, difficulty INTEGER NOT NULL, score INTEGER NOT NULL,
      PRIMARY KEY(id,game,difficulty))`);
    query("CREATE INDEX IF NOT EXISTS league_top ON league_scores(game,difficulty,score DESC,id)");
    query("CREATE TABLE IF NOT EXISTS league_follows(viewer TEXT NOT NULL, player TEXT NOT NULL, PRIMARY KEY(viewer,player))");
    query("CREATE INDEX IF NOT EXISTS league_followers ON league_follows(player)");
    initializeWake(query);
    ready.add(storage);
  }
  return query;
}

async function command(request) {
  check(request.headers.get("content-type")?.split(";")[0] === "application/json", "Expected JSON.", 415);
  const size = Number(request.headers.get("content-length"));
  check(size > 0 && size <= 1024, "Use a small JSON request.", 413);
  const bytes = await request.arrayBuffer();
  check(bytes.byteLength === size, "Request length mismatch.");
  let message;
  try {
    message = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch { throw new LeagueError("Invalid JSON.", 400); }
  check(message && typeof message.action === "string", "Select a league action.");
  return message;
}

function update(query, viewer, game, difficulty, message) {
  const only = (...fields) => check(Object.keys(message).every(k => k === "action" || fields.includes(k)),
    "Unexpected league fields.");
  switch (message.action) {
    case "profile": {
      only("name", "avatar");
      const name = typeof message.name === "string" ? message.name.trim().normalize("NFC") : "";
      check(name && [...name].length <= 24 && !/[\p{Cc}\p{Cs}\p{Bidi_Control}\p{Zl}\p{Zp}]/u.test(name) &&
        /[^\s\p{Cf}]/u.test(name), "Use a display name of 1–24 characters.");
      check(["fox", "owl", "cat", "frog"].includes(message.avatar), "Select a player avatar.");
      query(`INSERT INTO league_players VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET
        name=excluded.name, avatar=excluded.avatar`, viewer, name, message.avatar);
      break;
    }
    case "score": {
      only("score");
      const { score } = message;
      check(Number.isSafeInteger(score) && score >= 0 && score <= maxPoints(game), "Invalid score.");
      check(query("SELECT 1 FROM league_players WHERE id=?", viewer).length,
        "Publish your profile before posting a score.", 409);
      query(`INSERT INTO league_scores VALUES(?,?,?,?) ON CONFLICT(id,game,difficulty)
        DO UPDATE SET score=excluded.score WHERE excluded.score > league_scores.score`,
        viewer, game, difficulty, score);
      break;
    }
    case "follow": {
      only("id", "follow");
      const { id, follow } = message;
      check(publisher(id) && id !== viewer && typeof follow === "boolean", "Select another player.");
      if (!follow) {
        query("DELETE FROM league_follows WHERE viewer=? AND player=?", viewer, id);
        break;
      }
      check(query("SELECT 1 FROM league_players WHERE id=?", id).length, "Unknown player.", 404);
      query("INSERT OR IGNORE INTO league_follows VALUES(?,?)", viewer, id);
      // This check and the insert share a transaction. Retrying the 100th follow is safe.
      check(query("SELECT count(*) AS n FROM league_follows WHERE viewer=?", viewer)[0].n <= 100,
        "Unfollow someone first. You can follow up to 100 players.", 409);
      break;
    }
    case "withdraw":
      only();
      query("DELETE FROM league_follows WHERE viewer=? OR player=?", viewer, viewer);
      query("DELETE FROM wake_rankings WHERE id=?", viewer);
      query("DELETE FROM league_scores WHERE id=?", viewer);
      query("DELETE FROM league_players WHERE id=?", viewer);
      break;
    default:
      throw new LeagueError("Unknown league action.", 400);
  }
}

function standings(query, viewer, game, difficulty, friends) {
  const profile = viewer && query("SELECT id,name,avatar FROM league_players WHERE id=?", viewer)[0] || null;
  const following = !viewer ? [] : query(`SELECT id,name,avatar FROM league_follows f
    JOIN league_players p ON f.player=p.id WHERE viewer=? ORDER BY name,id`, viewer);
  const best = profile ? query("SELECT score FROM league_scores WHERE id=? AND game=? AND difficulty=?",
    viewer, game, difficulty)[0]?.score ?? null : null;
  // Filter *before* taking the top 100 so friends below the global cutoff still appear.
  const rows = friends
    ? query(`SELECT id,name,avatar,score FROM
        (SELECT player AS id FROM league_follows WHERE viewer=? UNION ALL SELECT ?)
        JOIN league_scores USING(id) JOIN league_players USING(id)
        WHERE game=? AND difficulty=? ORDER BY score DESC,id`, viewer, viewer, game, difficulty)
    : query(`SELECT id,name,avatar,score FROM league_scores JOIN league_players USING(id)
        WHERE game=? AND difficulty=? ORDER BY score DESC,id LIMIT 100`, game, difficulty);
  for (const [i, row] of rows.entries()) {
    row.rank = i && rows[i-1].score === row.score ? rows[i-1].rank : i + 1;
  }
  return { viewer, profile, following, rows, best, selfReported: true };
}

export async function leagueResponse(request, storage, actor, admit) {
  try {
    const { origin, searchParams: params } = new URL(request.url);
    const viewer = !actor?.guest && publisher(actor?.id) ? actor.id : null;
    const write = request.method === "POST";
    check(write || request.method === "GET", "Use GET or POST.", 405);
    const game = params.get("game"), level = params.get("difficulty"), filter = params.get("following");
    const wake = game === "wake-rush" ? wakeBoard(params, check) : null;
    if (!wake) check([...params.keys()].every(k => ["game", "difficulty", "following"].includes(k) && params.getAll(k).length === 1),
      "Unexpected league parameters.");
    check(wake || game === "pacifism" || hasSoloBoard(game) || midway.has(game), "Select a league game.");
    const validBoard = wake ? true : game === "pacifism" ? /^2[1-8]$/.test(level ?? "") :
      level === "2" || (midway.get(game)?.playhouse && ["1", "3"].includes(level));
    check(validBoard, "Select a league board.");
    check(filter == null || filter === "1" || filter === "0", "Invalid following filter.");
    const difficulty = Number(level);
    if (filter === "1") check(viewer, "Sign in to see followed players.", 401);
    if (write) {
      check(request.headers.get("origin") === origin, "Same-origin posting required.", 403);
      check(viewer, "Sign in at Launchpad first.", 401);
      check(admit(viewer), "Too many updates. Try again in a minute.", 429);
      const message = await command(request);
      const query = database(storage);
      if (wake) check(["profile", "withdraw", "result"].includes(message.action), "Select a Wake Rush action.");
      storage.transactionSync(() => wake && message.action === "result"
        ? submitWake(query, viewer, wake, message, check) : update(query, viewer, game, difficulty, message));
    }
    if (wake) return Response.json(wakeStandings(database(storage), viewer, wake), { headers });
    return Response.json(standings(database(storage), viewer, game, difficulty, filter === "1"), { headers });
  } catch (error) {
    if (error instanceof LeagueError) return Response.json({ error: error.message }, { status: error.status, headers });
    console.error("League request failed", error.name);
    return Response.json({ error: "Rankings temporarily unavailable." }, { status: 503, headers });
  }
}
