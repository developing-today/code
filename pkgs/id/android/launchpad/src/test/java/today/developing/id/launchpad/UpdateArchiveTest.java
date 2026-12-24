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

    @Test public void pruneDirectoryRemovesOnlyRegularApkFilesAndHandlesMissingDirs() throws Exception {
        assertEquals(0, UpdateArchive.pruneDirectory(null));
        assertFalse(UpdateArchive.isValidApkFilename(null));
        assertFalse(UpdateArchive.isValidApkFilename(".apk"));
        assertFalse(UpdateArchive.isValidApkFilename("../evil.apk"));
        assertTrue(UpdateArchive.isValidApkFilename("abc123.apk"));

        Path dir = Files.createTempDirectory("launchpad-update-prune-test");
        try {
            assertEquals(0, UpdateArchive.pruneDirectory(dir.resolve("missing").toFile()));
            Path apk1 = dir.resolve("old.apk");
            Path apk2 = dir.resolve("stale.apk");
            Path note = dir.resolve("keep.txt");
            Path nestedDir = Files.createDirectory(dir.resolve("nested.apk"));
            Files.write(apk1, "a".getBytes(StandardCharsets.UTF_8));
            Files.write(apk2, "b".getBytes(StandardCharsets.UTF_8));
            Files.write(note, "c".getBytes(StandardCharsets.UTF_8));

            assertEquals(2, UpdateArchive.pruneDirectory(dir.toFile()));
            assertFalse(Files.exists(apk1));
            assertFalse(Files.exists(apk2));
            assertTrue(Files.exists(note));
            assertTrue(Files.isDirectory(nestedDir));
        } finally {
            for (File f : dir.toFile().listFiles()) f.delete();
            dir.toFile().delete();
        }
    }

    @Test(expected = java.io.IOException.class)
    public void moveIntoPlaceRejectsNullPaths() throws Exception {
        UpdateArchive.moveIntoPlace(null, Path.of("target.apk"));
    }
}
