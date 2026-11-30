// Transform the production cf configuration only at the staging isolation seams.
export function stagingConfig(productionConfig, databaseId) {
  if (!/^[0-9a-f-]{36}$/i.test(databaseId)) throw new Error("invalid staging D1 id");
  const replacements = [
    ['name: "cold-store-rehydrator"', 'name: "cold-store-rehydrator-staging"'],
    ['id: "15d5f460-835c-4f24-b229-222908a5b30c",\n        name: "cold-store-manifest"', `id: "${databaseId}",\n        name: "cold-store-manifest-staging"`],
    ['worker: "cold-store-rehydrator"', 'worker: "cold-store-rehydrator-staging"'],
    [
      "// The CLI carries forward the deployed secret values into versions.\n      // Names are declared here; no secret values are committed or read by CI.",
      "// Staging secrets are synthetic, supplied in-process for private smoke checks.\n      // No production secret values are read, copied, or used.",
    ],
  ];
  let result = productionConfig;
  for (const [before, after] of replacements) {
    const count = result.split(before).length - 1;
    if (count !== 1) throw new Error(`production deployment config seam must occur once: ${before}`);
    result = result.replace(before, after);
  }
  return result;
}
