// Frozen reference point from src/graph.mjs at ba4024aedd65, with only the
// function name changed. Keep the old SQL in the benchmark after deployment.
export function baseline(viewer,target,first,last,order,limit,compact) {
  const budget=256;
  const context=compact?"events":"post_context";
  const fields=compact?"e.target,e.category,e.image,e.quote_id,e.preview,e.pack_label":
    "c.target,c.category,c.image,c.quote_id,c.preview,o.body,b.data,b.size";
  const joins=compact?"":`LEFT JOIN post_context c ON c.seq=e.seq
    LEFT JOIN objects o ON o.id=e.id AND c.preview IS NULL
    LEFT JOIN blobs b ON b.hash=o.hash`;
  // Bound the actor seek before probing the target. CROSS JOIN preserves
  // this loop order even if a single target has millions of comments.
  const sql=`WITH candidates AS MATERIALIZED (
      SELECT seq FROM events INDEXED BY event_actor
      WHERE actor=? AND seq BETWEEN ? AND ? ORDER BY seq ${order} LIMIT ${budget+1}
    ), progress AS (
      SELECT CASE WHEN count(*)>${budget} THEN
        (SELECT seq FROM candidates ORDER BY seq ${order} LIMIT 1 OFFSET ${budget-1})
      END AS scanned FROM candidates
    ), matched AS MATERIALIZED (
      SELECT page.seq FROM (SELECT seq FROM candidates ORDER BY seq ${order} LIMIT ${budget}) page
      CROSS JOIN ${context} x ON x.seq=page.seq
      WHERE x.target=? ORDER BY page.seq ${order} LIMIT ?
    )
    SELECT progress.scanned,e.id,e.seq,e.room,e.actor,e.created,e.reply,${fields}
    FROM progress LEFT JOIN matched ON 1
    LEFT JOIN events e ON e.seq=matched.seq
    ${joins}
    ORDER BY matched.seq ${order}`;
  return {sql,args:[viewer,first,last,target,limit+1],limit,intersection:target};
}

// The first proposal preferred a primary row lookup in ordinary windows and
// a direct target check in sealed ones. The covering version uses the same
// bounded actor seek but probes the narrow (target, seq) index in both.
export const candidate=(...args)=>bounded(false,...args)
export const covering=(...args)=>bounded(true,...args)

function bounded(cover,viewer,target,first,last,order,limit,compact) {
  const budget=256;
  const context=cover?`CROSS JOIN ${compact?"events":"post_context"} x ON x.seq=page.seq`:
    compact?"":"CROSS JOIN post_context x NOT INDEXED ON x.seq=page.seq";
  const column=compact&&!cover?"page.target":"x.target";
  const fields=compact?"e.target,e.category,e.image,e.quote_id,e.preview,e.pack_label":
    "c.target,c.category,c.image,c.quote_id,c.preview,o.body,b.data,b.size";
  const joins=compact?"":`LEFT JOIN post_context c ON c.seq=e.seq
    LEFT JOIN objects o ON o.id=e.id AND c.preview IS NULL
    LEFT JOIN blobs b ON b.hash=o.hash`;
  const newer=order==="ASC";
  const edge="COALESCE((SELECT scanned FROM progress),?)";
  const span=newer?"? AND "+edge:edge+" AND ?";
  const sql=`WITH progress AS MATERIALIZED (
      SELECT CASE WHEN count(*)=2 THEN ${newer?"min":"max"}(seq) END AS scanned
      FROM (SELECT seq FROM events INDEXED BY event_actor
        WHERE actor=? AND seq BETWEEN ? AND ?
        ORDER BY seq ${order} LIMIT 2 OFFSET ${budget-1})
    ), matched AS MATERIALIZED (
      SELECT page.seq FROM events page INDEXED BY event_actor
      ${context}
      WHERE page.actor=? AND page.seq BETWEEN ${span} AND ${column}=?
      ORDER BY page.seq ${order} LIMIT ?
    )
    SELECT progress.scanned,e.id,e.seq,e.room,e.actor,e.created,e.reply,${fields}
    FROM progress LEFT JOIN matched ON 1
    LEFT JOIN events e ON e.seq=matched.seq
    ${joins}
    ORDER BY matched.seq ${order}`;
  return {sql,args:[viewer,first,last,viewer,first,last,target,limit+1],limit,intersection:target};
}
