// server-wiring selects its source at module evaluation. Opt into the
// fixture source only during the import, including transitive imports.
// Other suites must still see the original environment and the startup
// guard must continue to reject a missing source outside dev mode.
export async function importWithFixtureSource<T>(load: () => Promise<T>): Promise<T> {
  const previous = process.env.PM_AGG_SOURCE;
  process.env.PM_AGG_SOURCE = "fixtures";
  try {
    return await load();
  } finally {
    if (previous === undefined) delete process.env.PM_AGG_SOURCE;
    else process.env.PM_AGG_SOURCE = previous;
  }
}
