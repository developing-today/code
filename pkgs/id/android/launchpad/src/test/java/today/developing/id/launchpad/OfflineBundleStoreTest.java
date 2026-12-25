package today.developing.id.launchpad;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Map;
import java.util.Set;

import static org.junit.Assert.*;

public final class OfflineBundleStoreTest {
    @Test public void downloadUsesExactLaunchpadOriginAndInstalledRoute() throws Exception {
        // Oracle: public download and WebView resolve to the same catalog resource.
        var url = OfflineBundleStore.downloadUrl("tide-lines");
        assertEquals("https://id-launchpad.developing-today.workers.dev/try/player/apps/tide-lines-web.wasm",
                url.toExternalForm());
        var local = OfflineAssets.ROOT + "apps/tide-lines-web.wasm";
        assertEquals(url.getPath().substring(1), OfflineAssets.resolve(local, false, Set.of("tide-lines")));
        assertNull(OfflineAssets.resolve(local, true, Set.of("tide-lines")));
        assertNull(OfflineAssets.resolve(local, false, Set.of()));
        for (String invalid : new String[]{"../x", "x?y", "x#y", "x/y", "x%2Fy", ""}) {
            assertThrows(IllegalArgumentException.class, () -> OfflineBundleStore.downloadUrl(invalid));
        }
    }

    private static byte[] wasm(int... payload) {
        byte[] bytes = new byte[8 + payload.length];
        byte[] header = {0, 0x61, 0x73, 0x6d, 1, 0, 0, 0};
        System.arraycopy(header, 0, bytes, 0, header.length);
        for (int i = 0; i < payload.length; i++) bytes[8 + i] = (byte) payload[i];
        return bytes;
    }

    @Test public void modulesHavePerAppByteInventoryAndCanBeRemovedIndependently() throws Exception {
        // Oracle: exact file contents and byte lengths in the app-private store.
        File files = Files.createTempDirectory("offline-bundles").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] chess = wasm(1, 2, 3);
        byte[] notebook = wasm(4, 5);
        store.install("chess", new ByteArrayInputStream(chess));
        store.install("notebook", new ByteArrayInputStream(notebook));

        OfflineBundleStore.Inventory inventory = store.inventory();
        assertEquals(Map.of("chess", (long) chess.length, "notebook", (long) notebook.length), inventory.appBytes);
        assertEquals(chess.length + notebook.length, inventory.totalBytes);
        assertTrue(inventory.usableBytes >= 0);
        assertTrue(store.remove("chess"));
        assertEquals(Set.of("notebook"), store.installedIds());
        assertArrayEquals(notebook, store.open("notebook").readAllBytes());
        assertFalse(store.isInstalled("chess"));
        byte[] restored = wasm(7, 8);
        store.install("chess", new ByteArrayInputStream(restored));
        assertArrayEquals(restored, store.open("chess").readAllBytes());
    }

    @Test public void emptyStoreReportsZeroBundleAndInvalidReplacementPreservesInstalledModule() throws Exception {
        // Oracle: zero-bundle inventory is empty; failed acquisition leaves the last good file intact.
        File files = Files.createTempDirectory("offline-bundles-empty").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        OfflineBundleStore.Inventory empty = store.inventory();
        assertTrue(empty.isEmpty());
        assertEquals(0L, empty.totalBytes);
        assertTrue(empty.appBytes.isEmpty());
        assertTrue(empty.usableBytes >= 0);

        byte[] good = wasm(9);
        store.install("chess", new ByteArrayInputStream(good));
        try {
            store.install("chess", new ByteArrayInputStream(new byte[]{1, 2, 3}));
            fail("Invalid WebAssembly module must be rejected");
        } catch (java.io.IOException expected) {
            assertTrue(expected.getMessage().contains("WebAssembly"));
        }
        assertArrayEquals(good, store.open("chess").readAllBytes());
        assertThrows(IllegalArgumentException.class,
                () -> store.install("../chess", new ByteArrayInputStream(wasm())));
    }

    @Test public void pruneTemporaryFilesReclaimsOrphanedPartFilesAndRefreshRejectsNullDigests() throws Exception {
        File files = Files.createTempDirectory("offline-bundles-prune").toFile();
        OfflineBundleStore store = new OfflineBundleStore(files);
        byte[] chess = wasm(1, 2, 3, 4);
        store.install("chess", new ByteArrayInputStream(chess));

        File storeDir = new File(files, "offline-modules");
        File orphanWasm = new File(storeDir, "chess--12345.wasm.part");
        File orphanManifest = new File(storeDir, "digests--67890.tsv.part");
        Files.write(orphanWasm.toPath(), new byte[]{0, 1, 2});
        Files.write(orphanManifest.toPath(), new byte[]{3, 4, 5});

        assertEquals(2, store.pruneTemporaryFiles());
        assertFalse(orphanWasm.exists());
        assertFalse(orphanManifest.exists());
        assertTrue(store.isInstalled("chess"));
        assertArrayEquals(chess, store.open("chess").readAllBytes());
        assertEquals(0, store.pruneTemporaryFiles());

        assertThrows(IllegalArgumentException.class,
                () -> store.refresh(null, id -> new ByteArrayInputStream(wasm())));
    }
}
