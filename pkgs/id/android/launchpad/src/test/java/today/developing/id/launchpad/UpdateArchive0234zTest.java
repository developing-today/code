package today.developing.id.launchpad;

import org.junit.Test;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.Assert.*;

/** Edge-case tests for {@link UpdateArchive} filename, hash-path, and prune guards (Refs #25105). */
public final class UpdateArchive0234zTest {

    @Test public void apkFileAndFilenameValidationRejectTraversalAndMalformedHashes() {
        assertEquals(UpdateRelease.PACKAGE + ".updates", UpdateArchive.providerAuthority());
        assertEquals("launchpad-updates", UpdateArchive.CACHE_DIR_NAME);

        File dir = new File("/tmp/launchpad-updates");
        String validHash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        File resolved = UpdateArchive.apkFile(dir, validHash);
        assertNotNull(resolved);
        assertEquals(validHash + ".apk", resolved.getName());

        assertNull(UpdateArchive.apkFile(null, validHash));
        assertNull(UpdateArchive.apkFile(dir, null));
        assertNull(UpdateArchive.apkFile(dir, validHash.toUpperCase()));
        assertNull(UpdateArchive.apkFile(dir, "short"));
        assertNull(UpdateArchive.apkFile(dir, "../" + validHash));

        assertTrue(UpdateArchive.isValidApkFilename("release.apk"));
        assertFalse(UpdateArchive.isValidApkFilename(null));
        assertFalse(UpdateArchive.isValidApkFilename(".apk"));
        assertFalse(UpdateArchive.isValidApkFilename("release.zip"));
        assertFalse(UpdateArchive.isValidApkFilename("sub/release.apk"));
        assertFalse(UpdateArchive.isValidApkFilename("sub\\release.apk"));
    }

    @Test public void pruneDirectoryDeletesOnlyApkFilesAndMoveRejectsNullPaths() throws Exception {
        assertEquals(0, UpdateArchive.pruneDirectory(null));

        Path dir = Files.createTempDirectory("launchpad-prune-0234z");
        try {
            Path apk1 = dir.resolve("a.apk");
            Path apk2 = dir.resolve("b.apk");
            Path keep = dir.resolve("notes.txt");
            Path subDir = dir.resolve("nested.apk");
            Files.write(apk1, "1".getBytes(StandardCharsets.UTF_8));
            Files.write(apk2, "2".getBytes(StandardCharsets.UTF_8));
            Files.write(keep, "keep".getBytes(StandardCharsets.UTF_8));
            Files.createDirectory(subDir);

            assertEquals(2, UpdateArchive.pruneDirectory(dir.toFile()));
            assertFalse(Files.exists(apk1));
            assertFalse(Files.exists(apk2));
            assertTrue(Files.exists(keep));
            assertTrue(Files.isDirectory(subDir));

            boolean threwOnNullSource = false;
            try {
                UpdateArchive.moveIntoPlace(null, keep);
            } catch (IOException expected) {
                threwOnNullSource = true;
            }
            assertTrue(threwOnNullSource);
        } finally {
            File[] entries = dir.toFile().listFiles();
            if (entries != null) {
                for (File f : entries) f.delete();
            }
            dir.toFile().delete();
        }
    }
}
