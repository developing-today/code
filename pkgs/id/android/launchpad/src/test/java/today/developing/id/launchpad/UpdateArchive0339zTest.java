package today.developing.id.launchpad;

import org.junit.Test;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.Assert.*;

/**
 * Pure JVM regression tests for {@link UpdateArchive} static validation,
 * cache pruning, and atomic-move helpers.
 */
public final class UpdateArchive0339zTest {
    private static String repeatChar(char c, int count) {
        StringBuilder sb = new StringBuilder(count);
        for (int i = 0; i < count; i++) sb.append(c);
        return sb.toString();
    }

    private static final String HASH_A = repeatChar('a', 64);

    @Test
    public void sha256AuthorityAndApkFilenameValidation() {
        assertEquals("launchpad-updates", UpdateArchive.CACHE_DIR_NAME);
        assertEquals(UpdateRelease.PACKAGE + ".updates", UpdateArchive.providerAuthority());

        assertTrue(UpdateArchive.isValidSha256Hex(HASH_A));
        assertTrue(UpdateArchive.isValidSha256Hex("0123456789abcdef" + repeatChar('0', 48)));
        assertFalse(UpdateArchive.isValidSha256Hex(null));
        assertFalse(UpdateArchive.isValidSha256Hex(repeatChar('a', 63)));
        assertFalse(UpdateArchive.isValidSha256Hex(HASH_A.toUpperCase()));
        assertFalse(UpdateArchive.isValidSha256Hex(repeatChar('g', 64)));

        assertTrue(UpdateArchive.isValidApkFilename(HASH_A + ".apk"));
        assertFalse(UpdateArchive.isValidApkFilename(null));
        assertFalse(UpdateArchive.isValidApkFilename(".apk"));
        assertFalse(UpdateArchive.isValidApkFilename("notes.txt"));
        assertFalse(UpdateArchive.isValidApkFilename("../escape.apk"));
        assertFalse(UpdateArchive.isValidApkFilename("sub\\escape.apk"));

        File dir = new File("/tmp/fake-updates");
        assertEquals(new File(dir, HASH_A + ".apk"), UpdateArchive.apkFile(dir, HASH_A));
        assertNull(UpdateArchive.apkFile(null, HASH_A));
        assertNull(UpdateArchive.apkFile(dir, "bad-hash"));
    }

    @Test
    public void isCachedFilePruneDirectoryAndMoveIntoPlaceOperateSafely() throws IOException {
        Path tempDir = Files.createTempDirectory("update-archive-0339z-");
        try {
            Path apk1 = tempDir.resolve(HASH_A + ".apk");
            Path keepTxt = tempDir.resolve("keep.txt");
            Path nestedDir = Files.createDirectory(tempDir.resolve("nested.apk"));

            byte[] bytes = "fake-apk-bytes".getBytes(StandardCharsets.UTF_8);
            Files.write(apk1, bytes);
            Files.write(keepTxt, "keep".getBytes(StandardCharsets.UTF_8));

            assertTrue(UpdateArchive.isCachedFile(apk1.toFile(), bytes.length));
            assertFalse(UpdateArchive.isCachedFile(apk1.toFile(), bytes.length + 1));
            assertFalse(UpdateArchive.isCachedFile(apk1.toFile(), 0));
            assertFalse(UpdateArchive.isCachedFile(nestedDir.toFile(), 1));
            assertFalse(UpdateArchive.isCachedFile(null, bytes.length));

            // Move a fresh staged file over an existing target.
            Path staged = tempDir.resolve("staged.tmp");
            byte[] updatedBytes = "updated-apk-content".getBytes(StandardCharsets.UTF_8);
            Files.write(staged, updatedBytes);
            UpdateArchive.moveIntoPlace(staged, apk1);
            assertFalse(Files.exists(staged));
            assertArrayEquals(updatedBytes, Files.readAllBytes(apk1));

            // Null path must fail closed with IOException.
            try {
                UpdateArchive.moveIntoPlace((Path) null, apk1);
                fail("Expected IOException on null source path");
            } catch (IOException expected) {
                assertTrue(expected.getMessage().contains("Missing update path"));
            }

            // pruneDirectory removes only .apk files, preserving non-.apk files and directories.
            int deleted = UpdateArchive.pruneDirectory(tempDir.toFile());
            assertEquals(1, deleted);
            assertFalse(Files.exists(apk1));
            assertTrue(Files.exists(keepTxt));
            assertTrue(Files.isDirectory(nestedDir));
            assertEquals(0, UpdateArchive.pruneDirectory(null));
        } finally {
            Files.deleteIfExists(tempDir.resolve(HASH_A + ".apk"));
            Files.deleteIfExists(tempDir.resolve("keep.txt"));
            Files.deleteIfExists(tempDir.resolve("nested.apk"));
            Files.deleteIfExists(tempDir);
        }
    }
}
