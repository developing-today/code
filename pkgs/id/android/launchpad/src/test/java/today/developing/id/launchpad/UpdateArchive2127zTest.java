package today.developing.id.launchpad;

import org.junit.Test;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

/**
 * Additional filesystem boundary tests for {@link UpdateArchive} static cache helpers.
 */
public final class UpdateArchive2127zTest {
    @Test
    public void isValidApkFilenameRejectsTraversalEmptyCaseMismatchAndSeparators() {
        assertFalse(UpdateArchive.isValidApkFilename(null));
        assertFalse(UpdateArchive.isValidApkFilename(""));
        assertFalse(UpdateArchive.isValidApkFilename(".apk"));
        assertFalse(UpdateArchive.isValidApkFilename("release.APK"));
        assertFalse(UpdateArchive.isValidApkFilename("dir/release.apk"));
        assertFalse(UpdateArchive.isValidApkFilename("dir\\release.apk"));
        assertFalse(UpdateArchive.isValidApkFilename("release.zip"));
        assertTrue(UpdateArchive.isValidApkFilename("a.apk"));
        assertTrue(UpdateArchive.isValidApkFilename("deadbeef0123456789.apk"));
    }

    @Test
    public void isCachedFileRejectsNegativeExpectedSizeAndZeroLengthFiles() throws Exception {
        Path dir = Files.createTempDirectory("launchpad-update-archive-2127z-cache");
        try {
            Path empty = dir.resolve("empty.apk");
            Files.write(empty, new byte[0]);
            assertFalse(UpdateArchive.isCachedFile(empty.toFile(), 0L));
            assertFalse(UpdateArchive.isCachedFile(empty.toFile(), -1L));

            Path nonEmpty = dir.resolve("release.apk");
            byte[] data = "apk-content".getBytes(StandardCharsets.UTF_8);
            Files.write(nonEmpty, data);
            assertTrue(UpdateArchive.isCachedFile(nonEmpty.toFile(), data.length));
            assertFalse(UpdateArchive.isCachedFile(nonEmpty.toFile(), -data.length));
            assertFalse(UpdateArchive.isCachedFile(nonEmpty.toFile(), data.length - 1));
        } finally {
            File[] children = dir.toFile().listFiles();
            if (children != null) {
                for (File f : children) f.delete();
            }
            dir.toFile().delete();
        }
    }

    @Test
    public void pruneDirectoryReturnsZeroForRegularFileAndEmptyDirectory() throws Exception {
        Path dir = Files.createTempDirectory("launchpad-update-archive-2127z-prune");
        try {
            assertEquals(0, UpdateArchive.pruneDirectory(dir.toFile()));
            Path regular = dir.resolve("not-a-dir.apk");
            Files.write(regular, "bytes".getBytes(StandardCharsets.UTF_8));
            assertEquals(0, UpdateArchive.pruneDirectory(regular.toFile()));
            assertTrue(Files.exists(regular));
        } finally {
            File[] children = dir.toFile().listFiles();
            if (children != null) {
                for (File f : children) f.delete();
            }
            dir.toFile().delete();
        }
    }

    @Test(expected = IOException.class)
    public void moveIntoPlaceRejectsNullTarget() throws Exception {
        UpdateArchive.moveIntoPlace(new File("source.apk").toPath(), null);
    }

    @Test(expected = IOException.class)
    public void moveIntoPlaceThrowsWhenSourceDoesNotExist() throws Exception {
        Path dir = Files.createTempDirectory("launchpad-update-archive-2127z-missing");
        try {
            UpdateArchive.moveIntoPlace(dir.resolve("missing.apk"), dir.resolve("target.apk"));
        } finally {
            dir.toFile().delete();
        }
    }
}
