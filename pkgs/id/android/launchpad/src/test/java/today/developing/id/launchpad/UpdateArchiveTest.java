package today.developing.id.launchpad;

import org.junit.Test;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.Assert.*;

public class UpdateArchiveTest {
    @Test public void isCachedFileRequiresPositiveExpectedSizeAndRegularFile() throws Exception {
        Path dir = Files.createTempDirectory("launchpad-update-cache-test");
        try {
            File missing = new File(dir.toFile(), "missing.apk");
            assertFalse(UpdateArchive.isCachedFile(missing, 0));
            assertFalse(UpdateArchive.isCachedFile(missing, 12));
            assertFalse(UpdateArchive.isCachedFile(null, 12));
            assertFalse(UpdateArchive.isCachedFile(dir.toFile(), dir.toFile().length()));

            Path apk = dir.resolve("release.apk");
            byte[] payload = "signed-apk-bytes".getBytes(StandardCharsets.UTF_8);
            Files.write(apk, payload);
            assertTrue(UpdateArchive.isCachedFile(apk.toFile(), payload.length));
            assertFalse(UpdateArchive.isCachedFile(apk.toFile(), payload.length + 1));
            assertFalse(UpdateArchive.isCachedFile(apk.toFile(), 0));
        } finally {
            for (File f : dir.toFile().listFiles()) f.delete();
            dir.toFile().delete();
        }
    }

    @Test public void moveIntoPlaceCreatesAndReplacesTargetAtomically() throws Exception {
        Path dir = Files.createTempDirectory("launchpad-update-move-test");
        try {
            Path src1 = dir.resolve("temp1.apk");
            Path src2 = dir.resolve("temp2.apk");
            Path target = dir.resolve("final.apk");
            Files.write(src1, "v1".getBytes(StandardCharsets.UTF_8));
            Files.write(src2, "v2-newer".getBytes(StandardCharsets.UTF_8));

            UpdateArchive.moveIntoPlace(src1, target);
            assertFalse(Files.exists(src1));
            assertEquals("v1", new String(Files.readAllBytes(target), StandardCharsets.UTF_8));

            UpdateArchive.moveIntoPlace(src2, target);
            assertFalse(Files.exists(src2));
            assertEquals("v2-newer", new String(Files.readAllBytes(target), StandardCharsets.UTF_8));
        } finally {
            for (File f : dir.toFile().listFiles()) f.delete();
            dir.toFile().delete();
        }
    }

    @Test public void apkFileRejectsNonCanonicalHashesAndBuildsExpectedPath() {
        File dir = new File("/tmp/launchpad-updates");
        String valid = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assertEquals(new File(dir, valid + ".apk"), UpdateArchive.apkFile(dir, valid));
        assertNull(UpdateArchive.apkFile(null, valid));
        assertNull(UpdateArchive.apkFile(dir, null));
        assertNull(UpdateArchive.apkFile(dir, ""));
        assertNull(UpdateArchive.apkFile(dir, valid.toUpperCase(java.util.Locale.ROOT)));
        assertNull(UpdateArchive.apkFile(dir, "../" + valid.substring(3)));
        assertEquals("today.developing.id.launchpad.updates", UpdateArchive.providerAuthority());
    }

    @Test public void pruneDirectoryRemovesOnlyTopLevelApkFiles() throws Exception {
        Path dir = Files.createTempDirectory("launchpad-update-prune-test");
        Path nested = dir.resolve("nested.apk");
        try {
            Files.write(dir.resolve("old-a.apk"), "a".getBytes(StandardCharsets.UTF_8));
            Files.write(dir.resolve("old-b.apk"), "b".getBytes(StandardCharsets.UTF_8));
            Files.write(dir.resolve("keep.json"), "{}".getBytes(StandardCharsets.UTF_8));
            Files.createDirectory(nested);

            assertEquals(2, UpdateArchive.pruneDirectory(dir.toFile()));
            assertFalse(Files.exists(dir.resolve("old-a.apk")));
            assertFalse(Files.exists(dir.resolve("old-b.apk")));
            assertTrue(Files.exists(dir.resolve("keep.json")));
            assertTrue(Files.isDirectory(nested));
            assertEquals(0, UpdateArchive.pruneDirectory(null));
            assertEquals(0, UpdateArchive.pruneDirectory(dir.resolve("missing").toFile()));
        } finally {
            Files.deleteIfExists(nested);
            for (File f : dir.toFile().listFiles()) f.delete();
            dir.toFile().delete();
        }
    }
}
