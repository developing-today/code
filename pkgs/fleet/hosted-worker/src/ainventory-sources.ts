// Fixed read path for the Artificial Analysis workbook registry in the
// authoritative fleet-config D1. This route exposes no SQL, caller-selected
// table, or fields outside the source index consumed by the aggregator.
import type { D1DatabaseLike } from "./d1-queue-store.ts";

export interface AinventorySourceRow {
  id: number;
  importBatch: string;
  name: string | null;
  importedAt: string | null;
  driveModifiedAt: string | null;
}

export interface AinventorySourcesStore {
  listDriveWorkbooks(): Promise<AinventorySourceRow[]>;
}

const DRIVE_WORKBOOK_SOURCES_SQL = `
select id, name, import_batch as importBatch, imported_at as importedAt,
       drive_modified_at as driveModifiedAt
from ainventory_sources
where kind = ?
order by imported_at desc nulls last`;

function validNullableText(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

function validBatch(value: unknown): value is string {
  return typeof value === "string" && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value);
}

export class D1AinventorySourcesStore implements AinventorySourcesStore {
  constructor(private readonly db: D1DatabaseLike) {}

  async listDriveWorkbooks(): Promise<AinventorySourceRow[]> {
    const result = await this.db.prepare(DRIVE_WORKBOOK_SOURCES_SQL).bind("drive-workbook").all();
    const rows = result.results;
    if (
      !Array.isArray(rows) ||
      rows.some(
        (row) =>
          !Number.isSafeInteger(row.id) ||
          !validBatch(row.importBatch) ||
          !validNullableText(row.name) ||
          !validNullableText(row.importedAt) ||
          !validNullableText(row.driveModifiedAt),
      )
    ) {
      throw new Error("fleet-config ainventory source rows do not match the deployed schema");
    }
    return rows.map((row) => ({
      id: row.id as number,
      importBatch: row.importBatch as string,
      name: row.name as string | null,
      importedAt: row.importedAt as string | null,
      driveModifiedAt: row.driveModifiedAt as string | null,
    }));
  }
}
