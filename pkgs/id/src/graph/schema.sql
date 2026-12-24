CREATE TABLE IF NOT EXISTS objects(id TEXT PRIMARY KEY, descriptor BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS cache(hash TEXT PRIMARY KEY, data BLOB);
CREATE INDEX IF NOT EXISTS graph_from ON objects(
    json_extract(CAST(descriptor AS TEXT), '$.from'),
    json_extract(CAST(descriptor AS TEXT), '$.relation'))
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link';
CREATE INDEX IF NOT EXISTS graph_to ON objects(
    json_extract(CAST(descriptor AS TEXT), '$.to'),
    json_extract(CAST(descriptor AS TEXT), '$.relation'))
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link';
CREATE INDEX IF NOT EXISTS graph_relation_ordered ON objects(
    json_extract(CAST(descriptor AS TEXT), '$.relation'), id)
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='link';
CREATE INDEX IF NOT EXISTS graph_subject ON objects(
    json_extract(CAST(descriptor AS TEXT), '$.subject'),
    json_extract(CAST(descriptor AS TEXT), '$.key'))
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property';
CREATE INDEX IF NOT EXISTS graph_hash ON objects(
    json_extract(CAST(descriptor AS TEXT), '$.hash'))
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file';

-- Name lookups start from owner/path, independently of the target subject.
CREATE INDEX IF NOT EXISTS graph_name_key ON objects(
    json_extract(CAST(descriptor AS TEXT), '$.key'), id)
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
      AND json_extract(CAST(descriptor AS TEXT), '$.key') GLOB 'id.name.v1.*';

-- The hashed name key cannot support ordered component-prefix seeks.
-- Guard both expressions: even under a name-like key the value may be
-- arbitrary text. These are hints; verify the signed descriptor on read.
CREATE INDEX IF NOT EXISTS graph_name_area ON objects(
    CASE WHEN json_valid(json_extract(CAST(descriptor AS TEXT), '$.value'))
         THEN json_extract(json_extract(CAST(descriptor AS TEXT), '$.value'), '$.claim.owner') END,
    CASE WHEN json_valid(json_extract(CAST(descriptor AS TEXT), '$.value'))
         THEN json_extract(json_extract(CAST(descriptor AS TEXT), '$.value'), '$.claim.path') END,
    id)
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='property'
      AND json_extract(CAST(descriptor AS TEXT), '$.key') GLOB 'id.name.v1.*';

-- Named nodes remain ordinary portable files. Confirm descriptor identity
-- in the evaluator before treating the indexed source label as a namespace.
CREATE INDEX IF NOT EXISTS graph_node_namespace ON objects(
    json_extract(CAST(descriptor AS TEXT), '$.sources[0]'), id)
    WHERE json_extract(CAST(descriptor AS TEXT), '$.kind')='file'
      AND json_extract(CAST(descriptor AS TEXT), '$.sources[0]') GLOB 'id.graph.node.v1/*';
