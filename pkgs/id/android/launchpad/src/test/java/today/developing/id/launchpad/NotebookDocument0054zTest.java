package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

import static org.junit.Assert.*;

public class NotebookDocument0054zTest {

    @Test
    public void protocolAndAcceptsMatchOfflineNotebookPage() {
        assertEquals("id.notebook.files/v1", NotebookDocument.PROTOCOL);
        assertTrue(NotebookDocument.accepts(OfflineAssets.page("notebook")));
        assertFalse(NotebookDocument.accepts(null));
        assertFalse(NotebookDocument.accepts(""));
        assertFalse(NotebookDocument.accepts(OfflineAssets.page("notebook", "42")));
        assertFalse(NotebookDocument.accepts(OfflineAssets.page("other")));
        assertFalse(NotebookDocument.accepts("http://appassets.androidplatform.net/try/player/?app=notebook&offline=1"));
    }

    @Test
    public void mimeForFormatCoversSupportedAndUnsupportedFormats() {
        assertEquals("application/x-ipynb+json", NotebookDocument.mimeForFormat("ipynb"));
        assertEquals("text/html", NotebookDocument.mimeForFormat("html"));
        assertEquals("text/x-roc", NotebookDocument.mimeForFormat("roc"));
        assertNull(NotebookDocument.mimeForFormat(null));
        assertNull(NotebookDocument.mimeForFormat(""));
        assertNull(NotebookDocument.mimeForFormat("IPYNB"));
        assertNull(NotebookDocument.mimeForFormat("json"));
        assertNull(NotebookDocument.mimeForFormat("txt"));
    }

    @Test
    public void requestIdRequiresPositiveInteger() throws Exception {
        assertEquals(0, NotebookDocument.requestId(null));
        assertEquals(0, NotebookDocument.requestId(new JSONObject()));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", 0)));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", -7)));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", "1")));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", 1.5)));
        assertEquals(0, NotebookDocument.requestId(new JSONObject().put("id", true)));
        assertEquals(1, NotebookDocument.requestId(new JSONObject().put("id", 1)));
        assertEquals(Integer.MAX_VALUE, NotebookDocument.requestId(new JSONObject().put("id", Integer.MAX_VALUE)));
    }

    @Test
    public void parseOpenValidatesExactShape() throws Exception {
        JSONObject validOpen = new JSONObject().put("id", 3).put("action", "open");
        NotebookDocument doc = NotebookDocument.parse(validOpen);
        assertEquals(3, doc.id);
        assertTrue(doc.isOpen());
        assertFalse(doc.isSave());
        assertEquals(0, doc.byteLength());
        assertNull(doc.name);
        assertNull(doc.mime);
        assertNull(doc.bytes);

        try {
            NotebookDocument.parse(null);
            fail("expected IOException for null fields");
        } catch (IOException expected) {
            assertEquals("Invalid request.", expected.getMessage());
        }

        try {
            NotebookDocument.parse(new JSONObject().put("id", 0).put("action", "open"));
            fail("expected IOException for non-positive id");
        } catch (IOException expected) {
            assertEquals("Invalid request.", expected.getMessage());
        }

        try {
            NotebookDocument.parse(new JSONObject().put("id", 3).put("action", "open").put("extra", "x"));
            fail("expected IOException for extra field on open");
        } catch (IOException expected) {
            assertEquals("Unsupported file request.", expected.getMessage());
        }
    }

    @Test
    public void parseSaveSanitizesStemAndStripsCaseInsensitiveExtension() throws Exception {
        JSONObject noName = new JSONObject()
                .put("id", 10)
                .put("action", "save")
                .put("format", "roc")
                .put("text", "app [main!] {}");
        NotebookDocument d1 = NotebookDocument.parse(noName);
        assertTrue(d1.isSave());
        assertFalse(d1.isOpen());
        assertEquals("Notebook.roc", d1.name);
        assertEquals("text/x-roc", d1.mime);
        assertEquals("app [main!] {}".length(), d1.byteLength());

        JSONObject upperExt = new JSONObject()
                .put("id", 11)
                .put("action", "save")
                .put("format", "ipynb")
                .put("name", "My Notes.IPYNB")
                .put("text", "{}");
        assertEquals("My Notes.ipynb", NotebookDocument.parse(upperExt).name);

        JSONObject unsafeStem = new JSONObject()
                .put("id", 12)
                .put("action", "save")
                .put("format", "html")
                .put("name", "../escape")
                .put("text", "<p>ok</p>");
        assertEquals("Notebook.html", NotebookDocument.parse(unsafeStem).name);

        JSONObject trailingSpace = new JSONObject()
                .put("id", 13)
                .put("action", "save")
                .put("format", "roc")
                .put("name", "Lab 01 ")
                .put("text", "x");
        assertEquals("Lab 01.roc", NotebookDocument.parse(trailingSpace).name);

        JSONObject nonStringName = new JSONObject()
                .put("id", 14)
                .put("action", "save")
                .put("format", "html")
                .put("name", 12345)
                .put("text", "ok");
        assertEquals("Notebook.html", NotebookDocument.parse(nonStringName).name);
    }

    @Test
    public void parseSaveEnforcesExportLimitAndRejectsUnsupportedTypes() throws Exception {
        try {
            NotebookDocument.parse(new JSONObject()
                    .put("id", 20)
                    .put("action", "save")
                    .put("format", "pdf")
                    .put("text", "x"));
            fail("expected IOException for unsupported format");
        } catch (IOException expected) {
            assertEquals("Unsupported export type.", expected.getMessage());
        }

        try {
            NotebookDocument.parse(new JSONObject()
                    .put("id", 21)
                    .put("action", "save")
                    .put("format", "roc")
                    .put("text", "x")
                    .put("extra", true));
            fail("expected IOException for extra field");
        } catch (IOException expected) {
            assertEquals("Unsupported file request.", expected.getMessage());
        }

        String exactLimit = "a".repeat(1024 * 1024);
        NotebookDocument ok = NotebookDocument.parse(new JSONObject()
                .put("id", 22)
                .put("action", "save")
                .put("format", "roc")
                .put("text", exactLimit));
        assertEquals(1024 * 1024, ok.byteLength());

        try {
            NotebookDocument.parse(new JSONObject()
                    .put("id", 23)
                    .put("action", "save")
                    .put("format", "roc")
                    .put("text", exactLimit + "b"));
            fail("expected IOException over 1 MiB ASCII");
        } catch (IOException expected) {
            assertEquals("Export exceeds 1 MiB.", expected.getMessage());
        }

        String multibyteOver = "\u2603".repeat(400_000);
        try {
            NotebookDocument.parse(new JSONObject()
                    .put("id", 24)
                    .put("action", "save")
                    .put("format", "roc")
                    .put("text", multibyteOver));
            fail("expected IOException over 1 MiB encoded UTF-8");
        } catch (IOException expected) {
            assertEquals("Export exceeds 1 MiB.", expected.getMessage());
        }
    }

    @Test
    public void readStripsLeadingBomEnforcesImportLimitAndRejectsMalformedUtf8() throws Exception {
        try {
            NotebookDocument.read(null);
            fail("expected IOException for null stream");
        } catch (IOException expected) {
            assertEquals("Missing document stream.", expected.getMessage());
        }

        byte[] withBom = ("\ufeffhello\ufeffworld").getBytes(StandardCharsets.UTF_8);
        assertEquals("hello\ufeffworld", NotebookDocument.read(new ByteArrayInputStream(withBom)));

        byte[] exactImport = new byte[256 * 1024];
        for (int i = 0; i < exactImport.length; i++) exactImport[i] = 'a';
        assertEquals(256 * 1024, NotebookDocument.read(new ByteArrayInputStream(exactImport)).length());

        byte[] overImport = new byte[256 * 1024 + 1];
        for (int i = 0; i < overImport.length; i++) overImport[i] = 'a';
        try {
            NotebookDocument.read(new ByteArrayInputStream(overImport));
            fail("expected IOException over 256 KiB");
        } catch (IOException expected) {
            assertEquals("Choose a file up to 256 KiB.", expected.getMessage());
        }

        byte[] invalidUtf8 = new byte[]{(byte) 0xFF, (byte) 0xFE};
        try {
            NotebookDocument.read(new ByteArrayInputStream(invalidUtf8));
            fail("expected IOException on invalid UTF-8");
        } catch (IOException expected) {
            assertNotNull(expected);
        }
    }

    @Test
    public void readRespectsInterruptedThread() {
        Thread.currentThread().interrupt();
        try {
            NotebookDocument.read(new ByteArrayInputStream(new byte[]{'a'}));
            fail("expected IOException when thread is interrupted");
        } catch (IOException expected) {
            assertEquals("Cancelled.", expected.getMessage());
        } finally {
            Thread.interrupted();
        }
    }
}
