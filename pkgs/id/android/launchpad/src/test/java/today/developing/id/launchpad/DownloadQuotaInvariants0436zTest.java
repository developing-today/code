package today.developing.id.launchpad;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;
import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Pure-JDK JUnit 4 invariants for {@link DownloadPolicy} and {@link StorageQuota}
 * (Refs #25996, Refs #29615).
 */
public class DownloadQuotaInvariants0436zTest {

    @Test
    public void sanitizeFilenameStripsTraversalBidiReservedNamesAndCapsLength() {
        assertEquals("passwd", DownloadPolicy.sanitizeFilename("../../etc/passwd", "fallback.bin"));
        assertEquals("report.pdf", DownloadPolicy.sanitizeFilename("dir\\sub\\report.pdf", "fallback.bin"));
        assertEquals("_CON.txt", DownloadPolicy.sanitizeFilename("CON.txt", "fallback.bin"));
        assertEquals("_nul", DownloadPolicy.sanitizeFilename("nul", "fallback.bin"));
        assertEquals("clean.txt", DownloadPolicy.sanitizeFilename("cle\u202Ean\u200B.txt", "fallback.bin"));
        assertEquals("fallback.bin", DownloadPolicy.sanitizeFilename(" ... ", "fallback.bin"));
        assertEquals("download", DownloadPolicy.sanitizeFilename("", "///"));

        StringBuilder longBase = new StringBuilder();
        for (int i = 0; i < 200; i++) {
            longBase.append('a');
        }
        String capped = DownloadPolicy.sanitizeFilename(longBase + ".wasm", "fallback.bin");
        assertTrue(capped.endsWith(".wasm"));
        assertTrue(capped.codePointCount(0, capped.length()) <= DownloadPolicy.MAX_FILENAME_LENGTH);
        assertTrue(capped.getBytes(StandardCharsets.UTF_8).length <= DownloadPolicy.MAX_FILENAME_BYTES);
    }

    @Test
    public void sanitizeHeaderAndMimeEnforceBoundsAndSafeTokens() {
        assertEquals("", DownloadPolicy.sanitizeHeaderValue(null));
        assertEquals("hello world", DownloadPolicy.sanitizeHeaderValue(" hello\r\n world\u2028 "));

        StringBuilder longHeader = new StringBuilder();
        for (int i = 0; i < DownloadPolicy.MAX_HEADER_LENGTH + 64; i++) {
            longHeader.append('x');
        }
        assertEquals(
                DownloadPolicy.MAX_HEADER_LENGTH,
                DownloadPolicy.sanitizeHeaderValue(longHeader.toString()).length());

        assertEquals("application/json", DownloadPolicy.sanitizeMimeType("Application/JSON; charset=utf-8"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType("not a mime"));
        assertEquals("application/octet-stream", DownloadPolicy.sanitizeMimeType(null));
    }

    @Test
    public void byteLimitsAndDataUrlParsingEnforceBounds() {
        assertTrue(DownloadPolicy.isWithinByteLimit(-1L, 128L, 256L));
        assertTrue(DownloadPolicy.isWithinByteLimit(256L, 256L, 256L));
        assertFalse(DownloadPolicy.isWithinByteLimit(257L, 128L, 256L));
        assertFalse(DownloadPolicy.isWithinByteLimit(128L, 257L, 256L));
        assertFalse(DownloadPolicy.isWithinByteLimit(0L, -1L, 256L));
        assertFalse(DownloadPolicy.isWithinByteLimit(0L, 0L, -1L));

        DownloadPolicy.ParsedDataUrl b64 =
                DownloadPolicy.parseDataUrl("data:text/plain;charset=utf-8;base64,SGVsbG8=", 64);
        assertNotNull(b64);
        assertEquals("text/plain", b64.mime);
        assertEquals("Hello", new String(b64.bytes, StandardCharsets.UTF_8));

        DownloadPolicy.ParsedDataUrl pct =
                DownloadPolicy.parseDataUrl("data:,hello%20world", 64);
        assertNotNull(pct);
        assertEquals("text/plain", pct.mime);
        assertEquals("hello world", new String(pct.bytes, StandardCharsets.UTF_8));

        assertNull(DownloadPolicy.parseDataUrl("https://example.org/file", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,!!!invalid!!!", 64));
        assertNull(DownloadPolicy.parseDataUrl("data:text/plain;base64,SGVsbG8=", 2));
        assertNull(DownloadPolicy.parseDataUrl("data:,hi", DownloadPolicy.MAX_SINGLE_SHOT_BYTES + 1));
    }

    @Test
    public void storageQuotaSnapshotFormatsDeterministicallyAndHandlesNullsSafely() {
        Map<String, Long> input = new HashMap<String, Long>();
        input.put("zeta", Long.valueOf(500L));
        input.put("alpha", Long.valueOf(500L));
        input.put("neg", Long.valueOf(-42L));
        input.put(null, Long.valueOf(999L));

        StorageQuota.Snapshot snap = new StorageQuota.Snapshot(input, 2_000_000L);
        assertEquals(3, snap.appCount());
        assertFalse(snap.isEmpty());
        assertTrue(snap.containsApp("alpha"));
        assertFalse(snap.containsApp(null));
        assertEquals(0L, snap.bytesFor("neg"));
        assertEquals(0L, snap.bytesFor("missing"));
        assertEquals(1_000L, snap.totalBundleBytes);
        assertEquals("alpha", snap.largestAppId());
        assertTrue(snap.canFit(0L));
        assertTrue(snap.canFit(2_000_000L));
        assertFalse(snap.canFit(2_000_001L));

        assertEquals("0 B", StorageQuota.formatBytes(-5L));
        assertEquals("0 B", StorageQuota.formatBytes(0L));
        assertEquals("999 B", StorageQuota.formatBytes(999L));
        assertEquals("1.0 KB", StorageQuota.formatBytes(1_000L));
        assertEquals("1.5 MB", StorageQuota.formatBytes(1_500_000L));
        assertEquals("2.0 GB", StorageQuota.formatBytes(2_000_000_000L));

        // Oracle: StorageQuota.formatHeaderSummary separates usage and free space with "  \u00b7  " (two spaces around middle dot).
        StorageQuota.Snapshot oneApp = new StorageQuota.Snapshot(
                Collections.singletonMap("chess", Long.valueOf(1_500_000L)),
                3_000_000_000L);
        assertEquals(
                "Offline: 1.5 MB (1 app)  \u00b7  3.0 GB free",
                StorageQuota.formatHeaderSummary(oneApp));
        assertEquals(
                "Offline: 0 B (0 apps)  \u00b7  0 B free",
                StorageQuota.formatHeaderSummary(null));

        assertTrue(StorageQuota.inspect(null, -10L).isEmpty());
        assertEquals(0L, StorageQuota.inspect(null, -10L).usableDeviceBytes);
        assertFalse(StorageQuota.evictApp(null, "chess"));
        assertEquals(0, StorageQuota.evictAll(null, Arrays.asList("chess")));
        assertEquals(0, StorageQuota.evictApps(null, Arrays.asList("chess")));
    }
}
