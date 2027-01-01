import { expect, test } from "@playwright/test";

test.describe("LAN hosting, pool scaling, auto-save, replay, pinning & IDBUNDLE/2 backups", () => {
  test("full browser workflow on /hosting-console with zero console/page errors", async ({
    page,
    request,
  }, testInfo) => {
    // Both Firefox clients run the eight stages concurrently in one VM.
    // Keep one browser session across reloading, pinning and restoring.
    // Bound any stalled UI action more tightly than the full journey.
    if (process.env.PLAYWRIGHT_VM_TEST && testInfo.project.name === "firefox") {
      test.setTimeout(60_000);
      page.setDefaultTimeout(10_000);
    }

    // A retry reuses the same server, which can still hold the first backup.
    const attempt = `${testInfo.repeatEachIndex}-${testInfo.retry}`;
    const backupId = `e2e-bk-${attempt}`;
    const consoleErrors: string[] = [];
    const pageErrors: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() === "error") consoleErrors.push(msg.text());
    });
    page.on("pageerror", (err) => {
      pageErrors.push(String(err));
    });

    // 1. Verify Default Home links to /hosting-console and console loads cleanly.
    await page.goto("/");
    const consoleLink = page.locator("#link-hosting-console");
    await expect(consoleLink).toBeVisible();
    await consoleLink.click();
    await expect(page).toHaveURL(/\/hosting-console$/);
    await expect(page.locator("#hc-backup-scope-notice")).toContainText("GamePersistenceStore");
    await expect(page.locator("#hc-status")).toBeVisible();

    // 2. Host a game on LAN with auto_create_persistence enabled.
    await page.locator("#hc-host-app").fill("chess");
    await page.locator("#hc-host-world").fill(`world-e2e-lan-${attempt}`);
    await page.locator("#hc-host-title").fill("E2E LAN Chess");
    await page.locator("#hc-host-relays").fill("https://relay.e2e.example:3340");
    await page.locator("#hc-host-persistence").selectOption("autosaved");
    await page.locator("#hc-host-auto-persist").check();
    const [hostResp] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/api/hosting/lan/host") && r.request().method() === "POST"),
      page.locator("#hc-host-submit").click(),
    ]);
    expect(hostResp.status()).toBe(201);
    const hostJson = await hostResp.json();
    const instanceId: string = hostJson.instance.instance_id;
    expect(hostJson.persistence_created).toBe(true);
    expect(hostJson.ticket_uri).toMatch(/^id-ticket:\/\/v2\//);
    await expect(page.locator(`tr[data-instance-id="${instanceId}"]`)).toBeVisible();
    await expect(page.locator(`tr[data-persisted-instance="${instanceId}"]`)).toBeVisible();

    // 2b. Observe path telemetry & shape graduation.
    await page.locator("#hc-telemetry-instance").fill(instanceId);
    await page.locator("#hc-telemetry-path").selectOption("lan_direct");
    await page.locator("#hc-telemetry-rtt").fill("4");
    await page.locator("#hc-telemetry-shape").selectOption("community_hub");
    const [telResp] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/api/hosting/lan/telemetry") && r.request().method() === "POST"),
      page.locator("#hc-telemetry-submit").click(),
    ]);
    expect(telResp.status()).toBe(200);
    await expect(page.locator(`tr[data-instance-id="${instanceId}"]`)).toContainText("community_hub");
    await expect(page.locator(`tr[data-instance-id="${instanceId}"]`)).toContainText("lan_direct");

    // 3. Route participant, update pool load, scale pool, and trigger custody sync.
    await page.locator("#hc-route-app").fill("chess");
    await page.locator("#hc-route-role").selectOption("player");
    const [routeResp] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/api/hosting/pool/route") && r.request().method() === "POST"),
      page.locator("#hc-route-submit").click(),
    ]);
    expect(routeResp.status()).toBe(200);

    await page.locator("#hc-load-instance").fill(instanceId);
    await page.locator("#hc-load-players").fill("3");
    await page.locator("#hc-load-drain").uncheck();
    const [loadResp] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/api/hosting/pool/load") && r.request().method() === "POST"),
      page.locator("#hc-load-submit").click(),
    ]);
    expect(loadResp.status()).toBe(200);
    await expect(page.locator(`tr[data-instance-id="${instanceId}"]`)).toContainText("3/4");

    await page.locator("#hc-scale-app").fill("chess");
    await page.locator("#hc-scale-overload").selectOption("warning");
    const [scaleResp] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/api/hosting/pool/scale") && r.request().method() === "POST"),
      page.locator("#hc-scale-submit").click(),
    ]);
    expect(scaleResp.status()).toBe(200);
    await expect(page.locator("#hc-pool-overload")).toHaveText("warning");

    await page.locator("#hc-custody-item-id").fill(`e2e-evt-${attempt}`);
    await page.locator("#hc-custody-payload").fill('{"ok":true}');
    await page.locator("#hc-custody-ack-peer").fill("e2e-peer");
    const [custodyResp] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/api/hosting/sync/trigger") && r.request().method() === "POST"),
      page.locator("#hc-custody-submit").click(),
    ]);
    expect(custodyResp.status()).toBe(200);
    await expect(page.locator("#hc-custody-summary")).toContainText("accepted: 1");

    // 4. Epoch-fenced auto-save and reload survival.
    await page.locator("#hc-active-instance").fill(instanceId);
    await page.locator("#hc-autosave-seq").fill("1");
    await page.locator("#hc-autosave-tick").fill("15");
    await page.locator("#hc-autosave-epoch").fill("1");
    await page.locator("#hc-autosave-state").fill('{"turn":5,"score":42}');
    await page.locator("#hc-autosave-milestone").check();
    const [saveResp] = await Promise.all([
      page.waitForResponse(
        (r) => r.url().endsWith(`/api/instances/${instanceId}/autosave`) && r.request().method() === "POST",
      ),
      page.locator("#hc-autosave-save-btn").click(),
    ]);
    expect(saveResp.status()).toBe(200);

    await page.reload();
    await page.locator("#hc-active-instance").fill(instanceId);
    await page.locator("#hc-autosave-load-btn").click();
    await expect(page.locator("#hc-autosave-state")).toHaveValue('{"turn":5,"score":42}');
    await expect(page.locator("#hc-autosave-output")).toContainText('\\"score\\":42');

    // 5. Record replay frames with a real initial state, seal segment, verify & seek.
    await page.locator("#hc-replay-tick").fill("1");
    await page.locator("#hc-replay-actor").fill("p1");
    await page.locator("#hc-replay-action").fill('{"move":"e2e4"}');
    await page.locator("#hc-replay-initial").fill('{"board":"initial"}');
    await page.locator("#hc-replay-keyframe").fill('{"board":"after-e4"}');
    await page.locator("#hc-replay-seal").check();
    const [frameResp] = await Promise.all([
      page.waitForResponse(
        (r) => r.url().endsWith(`/api/instances/${instanceId}/replay/frame`) && r.request().method() === "POST",
      ),
      page.locator("#hc-replay-append-btn").click(),
    ]);
    expect(frameResp.status()).toBe(200);

    await page.locator("#hc-replay-verify-btn").click();
    await expect(page.locator("#hc-replay-verify-badge")).toHaveAttribute("data-valid", "true");

    await page.locator("#hc-replay-seek-seq").fill("0");
    await page.locator("#hc-replay-seek-tick").fill("");
    await page.locator("#hc-replay-seek-btn").click();
    await expect(page.locator("#hc-replay-output")).toContainText("after-e4");

    await page.locator("#hc-replay-seek-seq").fill("");
    await page.locator("#hc-replay-seek-tick").fill("1");
    await page.locator("#hc-replay-seek-btn").click();
    await expect(page.locator("#hc-replay-output")).toContainText("after-e4");

    // 6. Pin instance permanently, confirm demotion without allow_demotion is refused, then unpin.
    const instRow = page.locator(`tr[data-persisted-instance="${instanceId}"]`);
    await page.locator("#hc-policy-reason").fill("tournament-archive");
    await instRow.getByRole("button", { name: "Pin", exact: true }).click();
    await expect(instRow).toContainText("pinned_permanent");

    await page.locator("#hc-allow-demotion").uncheck();
    await page.locator("#hc-policy-reason").fill("archive-finished");
    await instRow.getByRole("button", { name: "Unpin", exact: true }).click();
    await expect(page.locator("#hc-status")).toHaveAttribute("data-state", "error");
    await expect(page.locator("#hc-status")).toContainText("demotion_not_authorized");
    await expect(instRow).toContainText("pinned_permanent");

    await page.locator("#hc-allow-demotion").check();
    await instRow.getByRole("button", { name: "Unpin", exact: true }).click();
    await expect(instRow).toContainText("auto_saved");

    // 7. Create IDBUNDLE/2 backup, stage/download, verify, mutate live state, restore (?no_auto_pin=1), delete.
    await page.locator("#hc-backup-id-input").fill(backupId);
    const [createBkResp] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith("/api/backup/create") && r.request().method() === "POST"),
      page.locator("#hc-backup-create-btn").click(),
    ]);
    expect(createBkResp.status()).toBe(201);
    const bkRow = page.locator(`tr[data-backup-id="${backupId}"]`);
    await expect(bkRow).toBeVisible();

    await bkRow.getByRole("button", { name: "Download & Stage" }).click();
    await expect(page.locator("#hc-backup-staged")).toContainText(`Staged ${backupId}`);

    await page.locator("#hc-backup-verify-btn").click();
    await expect(page.locator("#hc-backup-output")).toContainText('"valid": true');

    // Mutate live state after backup by saving a newer checkpoint.
    const mutateResp = await request.post(`/api/instances/${instanceId}/autosave`, {
      data: { seq: 2, tick: 99, write_lease_epoch: 1, state: '{"turn":99,"score":999}' },
    });
    expect(mutateResp.status()).toBe(200);

    // Restore staged backup with ?no_auto_pin=1 -> checkpoint reverts to seq 1 (score 42).
    await page.locator("#hc-backup-no-auto-pin").check();
    const [restoreResp] = await Promise.all([
      page.waitForResponse(
        (r) => r.url().includes("/api/backup/restore?no_auto_pin=1") && r.request().method() === "POST",
      ),
      page.locator("#hc-backup-restore-btn").click(),
    ]);
    expect(restoreResp.status()).toBe(200);

    const latestAfterRestore = await request.get(`/api/instances/${instanceId}/autosave/latest`);
    expect(latestAfterRestore.status()).toBe(200);
    const latestJson = await latestAfterRestore.json();
    expect(latestJson.checkpoint.seq).toBe(1);
    expect(latestJson.state_utf8).toContain('"score":42');

    // Delete backup and confirm removal.
    const [delResp] = await Promise.all([
      page.waitForResponse((r) => r.url().endsWith(`/api/backup/${backupId}`) && r.request().method() === "DELETE"),
      bkRow.getByRole("button", { name: "Delete" }).click(),
    ]);
    expect(delResp.status()).toBe(200);
    await expect(bkRow).toHaveCount(0);

    // 8. API-level survival check (cold-restart persistence is covered by Rust router tests).
    const summaryResp = await request.get("/api/instances?summary=1");
    expect(summaryResp.status()).toBe(200);
    const summaryJson = await summaryResp.json();
    const row = summaryJson.instances.find((i: { instance_id: string }) => i.instance_id === instanceId);
    expect(row).toBeTruthy();
    expect(row.autosave_count).toBe(1);
    expect(row.replay_frame_count).toBe(1);
    expect(row.replay_segment_count).toBe(1);
    expect(row.latest_checkpoint_seq).toBe(1);

    expect(consoleErrors).toEqual([]);
    expect(pageErrors).toEqual([]);
  });
});
