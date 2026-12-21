// Legacy Wake Rush boards are self-reported. Only a finite set of splits and
// categories is accepted. No replay, game save or device identity is stored.
export const controls = ["touch", "pointer", "keyboard", "gamepad", "mixed", "unknown"];
export const orders = { best: "score DESC,frames", fast: "frames,score DESC", recent: "posted DESC" };
export const better = {
  best: "excluded.score > score OR (excluded.score = score AND excluded.frames < frames)",
  fast: "excluded.frames < frames OR (excluded.frames = frames AND excluded.score > score)",
  recent: "1",
};

export function wakeBoard(params, check) {
  const verified = params.get("trust") === "verified";
  const receipt = params.get("receipt");
  const keys = verified && receipt !== null ? ["game", "trust", "receipt"] :
    ["game", "difficulty", "stage", "lap", "control", "sort", ...(verified ? ["trust"] : [])];
  check([...params.keys()].every(k => keys.includes(k) && params.getAll(k).length === 1),
    "Unexpected Wake Rush parameters.");
  if (receipt !== null) {
    check(verified && /^[a-f0-9]{64}$/.test(receipt), "Invalid Wake Rush receipt.");
    return { verified, receipt };
  }
  const { difficulty, stage, lap, control, sort } = Object.fromEntries(params);
  check(/^[0-2]$/.test(difficulty) && /^[0-3]$/.test(stage) && /^(0|[1-9]\d{0,2})$/.test(lap) &&
    (control === "all" || controls.includes(control)) && Object.hasOwn(orders, sort),
    "Choose a valid difficulty, bay, lap and control.");
  return { difficulty: +difficulty, stage: +stage, lap: +lap, control, sort, verified };
}

export function initializeWake(query) {
  query(`CREATE TABLE IF NOT EXISTS wake_rankings(
    id TEXT NOT NULL, difficulty INTEGER NOT NULL, stage INTEGER NOT NULL, lap INTEGER NOT NULL,
    category TEXT NOT NULL, bucket TEXT NOT NULL, control TEXT NOT NULL, score INTEGER NOT NULL,
    frames INTEGER NOT NULL, posted INTEGER NOT NULL,
    PRIMARY KEY(id,difficulty,stage,lap,category,bucket))`);
  for (const [key, order] of Object.entries(orders)) {
    query(`CREATE INDEX IF NOT EXISTS wake_${key} ON wake_rankings(difficulty,stage,lap,category,bucket,${order},id)`);
  }
}

export function submitWake(query, viewer, board, message, check) {
  check(Object.keys(message).every(k => ["action", "score", "frames", "control"].includes(k)),
    "Unexpected Wake Rush fields.");
  const { difficulty, stage, lap } = board;
  const { score, frames, control } = message;
  // A bay is at most 54 seconds, including bonus time. Stage 0 means
  // cumulative at a complete three-bay finish, with a separate board per lap.
  const bays = stage ? 1 : 3 * (lap + 1);
  check(Number.isSafeInteger(score) && score >= 0 && score <= 999999999 &&
    Number.isSafeInteger(frames) && frames >= bays && frames <= 3240 * bays &&
    controls.includes(control) && (board.control === "all" || board.control === control),
    "Invalid Wake Rush result.");
  check(query("SELECT 1 FROM league_players WHERE id=?", viewer).length,
    "Publish a League name before posting a result.", 409);
  const existing = query(
    "SELECT 1 FROM wake_rankings WHERE id=? AND difficulty=? AND stage=? AND lap=? LIMIT 1",
    viewer, difficulty, stage, lap,
  ).length > 0;
  if (!existing) {
    const count = query("SELECT count(*) AS n FROM wake_rankings WHERE id=?", viewer)[0].n;
    check(count < 512, "Wake Rush board limit reached for this profile.", 422);
  }
  const now = Date.now();
  // Each player occupies one place in overall and one in their input class.
  // Keep the fastest crossing independent of the highest-scoring one.
  for (const bucket of ["all", control]) for (const [category, where] of Object.entries(better)) {
    query(`INSERT INTO wake_rankings VALUES(?,?,?,?,?,?,?,?,?,?)
      ON CONFLICT(id,difficulty,stage,lap,category,bucket) DO UPDATE SET
      score=excluded.score,frames=excluded.frames,posted=excluded.posted,control=excluded.control
      WHERE ${where}`, viewer, difficulty, stage, lap, category, bucket, control, score, frames, now);
  }
}

export function wakeStandings(query, viewer, board, isHidden = null) {
  const { difficulty, stage, lap, control, sort } = board;
  const profile = viewer && query("SELECT id,name,avatar FROM league_players WHERE id=?", viewer)[0] || null;
  const limitSql = isHidden ? "" : " LIMIT 100";
  const rawRows = query(`SELECT id,name,control,score,frames,posted FROM wake_rankings
    JOIN league_players USING(id) WHERE difficulty=? AND stage=? AND lap=? AND category=? AND bucket=?
    ORDER BY ${orders[sort]},id${limitSql}`, difficulty, stage, lap, sort, control);
  const rows = isHidden ? rawRows.filter(row => !isHidden(row.id, null)).slice(0, 100) : rawRows;
  const field = sort === "fast" ? "frames" : "score";
  if (sort !== "recent") for (const [i, row] of rows.entries()) {
    row.rank = i && rows[i-1][field] === row[field] ? rows[i-1].rank : i + 1;
  }
  return { viewer, profile, rows, selfReported: true };
}
