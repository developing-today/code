package today.developing.id.launchpad;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

public final class UpdateArchive0946zTest {

    private static final String HEX64 =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    @Rule
    public TemporaryFolder temp = new TemporaryFolder();

    @Test
    public void authorityAndValidationHelpersEnforceStrictSha256AndApkNames() {
        assertEquals("launchpad-updates", UpdateArchive.CACHE_DIR_NAME);
        assertEquals(UpdateRelease.PACKAGE + ".updates", UpdateArchive.providerAuthority());

        assertTrue(UpdateArchive.isValidSha256Hex(HEX64));
        assertFalse(UpdateArchive.isValidSha256Hex(null));
        assertFalse(UpdateArchive.isValidSha256Hex(HEX64.toUpperCase()));
        assertFalse(UpdateArchive.isValidSha256Hex(HEX64.substring(0, 63)));

        assertTrue(UpdateArchive.isValidApkFilename("release.apk"));
        assertFalse(UpdateArchive.isValidApkFilename(null));
        assertFalse(UpdateArchive.isValidApkFilename(".apk"));
        assertFalse(UpdateArchive.isValidApkFilename("../escape.apk"));
        assertFalse(UpdateArchive.isValidApkFilename("dir\\escape.apk"));
        assertFalse(UpdateArchive.isValidApkFilename("notes.txt"));
    }

    @Test
    public void apkFileAndIsCachedFileValidateDirectoryAndExactSize() throws Exception {
        File dir = temp.newFolder("updates");
        assertNull(UpdateArchive.apkFile(null, HEX64));
        assertNull(UpdateArchive.apkFile(dir, "bad-hash"));

        File target = UpdateArchive.apkFile(dir, HEX64);
        assertNotNull(target);
        assertEquals(HEX64 + ".apk", target.getName());
        assertFalse(UpdateArchive.isCachedFile(target, 5));

        try (FileOutputStream out = new FileOutputStream(target)) {
            out.write("hello".getBytes(StandardCharsets.UTF_8));
        }
        assertTrue(UpdateArchive.isCachedFile(target, 5));
        assertFalse(UpdateArchive.isCachedFile(target, 6));
        assertFalse(UpdateArchive.isCachedFile(target, 0));
    }

    @Test
    public void pruneDirectoryDeletesOnlyApksAndPreservesOtherFiles() throws Exception {
        File dir = temp.newFolder("cache");
        File apk1 = new File(dir, "a.apk");
        File apk2 = new File(dir, "b.apk");
        File keep = new File(dir, "keep.txt");
        assertTrue(apk1.createNewFile());
        assertTrue(apk2.createNewFile());
        assertTrue(keep.createNewFile());

        assertEquals(2, UpdateArchive.pruneDirectory(dir));
        assertFalse(apk1.exists());
        assertFalse(apk2.exists());
        assertTrue(keep.exists());
        assertEquals(0, UpdateArchive.pruneDirectory(null));
    }

    @Test
    public void moveIntoPlaceReplacesTargetAndRejectsNullPaths() throws Exception {
        File dir = temp.newFolder("moves");
        Path src = new File(dir, "tmp.apk").toPath();
        Path dst = new File(dir, "final.apk").toPath();
        Files.write(src, "payload".getBytes(StandardCharsets.UTF_8));

        UpdateArchive.moveIntoPlace(src, dst);
        assertFalse(Files.exists(src));
        assertEquals("payload", new String(Files.readAllBytes(dst), StandardCharsets.UTF_8));

        File src2 = new File(dir, "tmp2.apk");
        Files.write(src2.toPath(), "v2".getBytes(StandardCharsets.UTF_8));
        UpdateArchive.moveIntoPlace(src2, dst.toFile());
        assertEquals("v2", new String(Files.readAllBytes(dst), StandardCharsets.UTF_8));
    }

    @Test(expected = IOException.class)
    public void moveIntoPlaceRejectsNullSource() throws Exception {
        UpdateArchive.moveIntoPlace((Path) null, temp.newFile("dst.apk").toPath());
    }
}
