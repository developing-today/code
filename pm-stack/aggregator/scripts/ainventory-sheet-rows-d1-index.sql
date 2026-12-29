-- Manual D1 migration (#34265): fleet-platform only.
-- Apply using the scoped D1 operator workflow after measuring read/write rates.
-- Native D1 does not retain the original Postgres sheet lookup indexes.
CREATE INDEX IF NOT EXISTS ainventory_sheet_rows_batch_sheet_row_idx
  ON ainventory_sheet_rows (import_batch, sheet_name, row_index);
