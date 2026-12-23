/** The push census read behind health and census endpoints.
 * A missing alert store is reported as unavailable. */
export async function readPushCensusForHealth<RegistryClient, ItemStages, Census>(
  getAlertsStore: () => Promise<{
    registryClient(): RegistryClient;
    itemStages(): ItemStages;
  } | null>,
  readPushCensus: (registryClient: RegistryClient, itemStages: ItemStages) => Census | Promise<Census>,
): Promise<{ available: false } | Awaited<Census>> {
  const store = await getAlertsStore();
  if (!store) return { available: false };
  return await readPushCensus(store.registryClient(), store.itemStages());
}
