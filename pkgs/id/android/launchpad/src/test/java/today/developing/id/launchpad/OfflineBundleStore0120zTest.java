package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

public final class OfflineBundleStore0120zTest {
    @Rule
    public final TemporaryFolder tempFolder = new TemporaryFolder();

    private static byte[] wasmPayload(byte marker) {
        return new byte[]{0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, marker, (byte) (marker + 1)};
    }

    private static String sha256Hex(byte[] bytes) {
        MessageDigest md = OfflineBundleDiff.newSha256();
        md.update(bytes);
        return OfflineBundleDiff.hex(md.digest());
    }

    @Test
    public void staticHelpersValidateIdsHeadersAndAssetPaths() {
        assertTrue(OfflineBundleStore.validId("snake"));
        assertFalse(OfflineBundleStore.validId("../bad"));
        assertEquals("snake-web.wasm", OfflineBundleStore.moduleFileName("snake"));
        assertTrue(OfflineBundleStore.hasWasmHeader(wasmPayload((byte) 1)));
        assertFalse(OfflineBundleStore.hasWasmHeader(new byte[]{1, 2, 3, 4, 5, 6, 7, 8}));
        assertFalse(OfflineBundleStore.hasWasmHeader(new byte[]{0, 0x61, 0x73, 0x6d}));
        assertEquals(
                "snake",
                OfflineBundleStore.extractModuleIdFromAssetPath("try/player/apps/snake-web.wasm"));
        assertNull(OfflineBundleStore.extractModuleIdFromAssetPath("try/player/other/snake.wasm"));
    }

    @Test
    public void installWithDigestVerifiesMagicAndSha256AndUpdatesInventory() throws Exception {
        File root = tempFolder.newFolder("files");
        OfflineBundleStore store = new OfflineBundleStore(root);

        byte[] v1 = wasmPayload((byte) 10);
        String d1 = sha256Hex(v1);
        store.installWithDigest("snake", new ByteArrayInputStream(v1), d1);

        assertTrue(store.isInstalled("snake"));
        assertTrue(store.installedIds().contains("snake"));
        assertEquals(d1, store.readDigests().get("snake"));

        try (InputStream in = store.openAssetPath("try/player/apps/snake-web.wasm")) {
            assertNotNull(in);
            byte[] read = new byte[v1.length];
            assertEquals(v1.length, in.read(read));
        }

        OfflineBundleStore.Inventory inv = store.inventory();
        assertFalse(inv.isEmpty());
        assertEquals(1, inv.count());
        assertEquals(v1.length, inv.sizeOf("snake"));

        // Bad checksum must throw IOException and preserve existing v1 module.
        byte[] bad = wasmPayload((byte) 99);
        try {
            store.installWithDigest("snake", new ByteArrayInputStream(bad), d1);
            fail("Expected IOException for checksum mismatch");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("checksum"));
        }
        assertEquals(d1, store.readDigests().get("snake"));

        // Non-WASM header must throw IOException.
        try {
            store.install("pong", new ByteArrayInputStream(new byte[]{9, 9, 9, 9, 9, 9, 9, 9}));
            fail("Expected IOException for invalid WASM header");
        } catch (IOException expected) {
            assertTrue(expected.getMessage().contains("WebAssembly"));
        }
        assertFalse(store.isInstalled("pong"));

        assertTrue(store.remove("snake"));
        assertFalse(store.isInstalled("snake"));
        assertTrue(store.readDigests().isEmpty());
    }

    @Test
    public void differentialRefreshSkipsUnchangedPreservesStaleAndPrunesPartFiles() throws Exception {
        File root = tempFolder.newFolder("refresh");
        OfflineBundleStore store = new OfflineBundleStore(root);

        byte[] keepBytes = wasmPayload((byte) 1);
        byte[] oldBytes = wasmPayload((byte) 2);
        byte[] removedBytes = wasmPayload((byte) 3);
        byte[] newBytes = wasmPayload((byte) 4);

        String keepDigest = sha256Hex(keepBytes);
        String oldDigest = sha256Hex(oldBytes);
        String removedDigest = sha256Hex(removedBytes);
        String newDigest = sha256Hex(newBytes);

        store.installWithDigest("alpha", new ByteArrayInputStream(keepBytes), keepDigest);
        store.installWithDigest("beta", new ByteArrayInputStream(oldBytes), oldDigest);
        store.installWithDigest("gamma", new ByteArrayInputStream(removedBytes), removedDigest);

        // Drop a stale .wasm.part file that refresh should prune.
        File stalePart = new File(new File(root, "offline-modules"), "orphan--1.wasm.part");
        Files.write(stalePart.toPath(), new byte[]{1, 2, 3});
        assertTrue(stalePart.isFile());

        Map<String, String> remote = new TreeMap<String, String>();
        remote.put("alpha", keepDigest);
        remote.put("beta", newDigest);
        remote.put("delta", newDigest);

        AtomicInteger fetches = new AtomicInteger(0);
        List<OfflineBundleDiff.RefreshOutcome> outcomes = store.refresh(remote, new OfflineBundleStore.ModuleFetcher() {
            @Override
            public InputStream open(String id) throws IOException {
                fetches.incrementAndGet();
                if ("beta".equals(id)) {
                    throw new IOException("simulated network failure");
                }
                if ("delta".equals(id)) {
                    return new ByteArrayInputStream(newBytes);
                }
                throw new AssertionError("Unexpected fetch for unchanged module: " + id);
            }
        });

        assertFalse(stalePart.exists());
        assertEquals(2, fetches.get());
        assertEquals(4, outcomes.size());
        // beta failed download -> kept oldDigest as STALE; delta installed; gamma still installed as REMOVED.
        assertEquals(oldDigest, store.readDigests().get("beta"));
        assertEquals(newDigest, store.readDigests().get("delta"));
        assertTrue(store.isInstalled("gamma"));
        assertTrue(store.planRefresh(Collections.<String, String>emptyMap()).removed.contains("gamma"));
    }
}
