package today.developing.id.launchpad;

import org.json.JSONObject;
import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

import static org.junit.Assert.*;

public class NotebookDocumentTest {
    private JSONObject save(String format, String text) throws Exception {
        return new JSONObject().put("id", 42).put("action", "save").put("format", format).put("text", text);
    }

    @Test public void onlyTheOfflineNotebookCanOwnAFilePort() {
        // Oracle: exact local origin, app, and explicit offline flag. No other route gets this API.
        String page = OfflineAssets.page("notebook");
        assertTrue(NotebookDocument.accepts(page));
        for (String other : Arrays.asList(null, OfflineAssets.page("vault"), page + "&seed=1",
                page.replace("&offline=1", ""), page + "#test", page.replace("notebook", "notebook2"),
                page.replace("appassets.androidplatform.net", "example.org"))) assertFalse(NotebookDocument.accepts(other));
    }

    @Test public void onlyThePickerChoosesLocations() throws Exception {
        // Oracle: no user-supplied URI or content type is part of an accepted request.
        JSONObject open = new JSONObject().put("id", 1).put("action", "open");
        assertNull(NotebookDocument.parse(open).bytes);
        for (JSONObject invalid : Arrays.asList(open.put("uri", "content://test"),
                save("js", "test"), save("ipynb", "{}").put("id", -1), save("html", "").put("id", 1.5),
                save("ipynb", "{}").put("mime", "text/html"), save("ipynb", "{}").put("path", "/tmp/file"),
                save("roc", "abc").put("action", "launch"), save("roc", "abc").put("text", 123)))
            assertThrows(IOException.class, () -> NotebookDocument.parse(invalid));
        for (String format : Arrays.asList("ipynb", "html", "roc")) {
            String name = "Resumé 2." + format;
            String text = "✦\n🪐";
            NotebookDocument file = NotebookDocument.parse(save(format, text).put("name", name));
            assertArrayEquals(text.getBytes(StandardCharsets.UTF_8), file.bytes);
            assertEquals(name, file.name);
            for (String bad : Arrays.asList("../folder/file", "wrong.txt", "a/b", "a\u0000b", "")) {
                assertEquals("Notebook." + format, NotebookDocument.parse(save(format, text).put("name", bad)).name);
            }
        }
    }

    @Test public void byteLimitsAreInclusiveAndUseStrictUtf8() throws Exception {
        // Oracle: UTF-8 bytes, independent of declared MIME type, provider size and Java char count.
        String text = "π".repeat(128 * 1024);
        assertEquals(text, NotebookDocument.read(new ByteArrayInputStream(text.getBytes(StandardCharsets.UTF_8))));
        assertThrows(IOException.class, () -> NotebookDocument.read(new ByteArrayInputStream(
                (text + "x").getBytes(StandardCharsets.UTF_8))));
        assertThrows(IOException.class, () -> NotebookDocument.read(new ByteArrayInputStream(new byte[]{(byte) 0xc3})));
        assertEquals("{}", NotebookDocument.read(new ByteArrayInputStream("\ufeff{}".getBytes(StandardCharsets.UTF_8))));
        assertEquals(1024 * 1024, NotebookDocument.parse(save("roc", text.repeat(4))).bytes.length);
        assertThrows(IOException.class, () -> NotebookDocument.parse(save("roc", text.repeat(4) + "x")));
        assertThrows(IOException.class, () -> NotebookDocument.parse(save("roc", "\ud800")));
    }

    @Test public void nullInputsUppercaseExtensionsAndNonStringNamesFallbackSafely() throws Exception {
        // Oracle: null JSON/streams never throw NPE; JSON null or numeric names never stringify to "null"/"123".
        assertEquals(0, NotebookDocument.requestId(null));
        assertThrows(IOException.class, () -> NotebookDocument.parse(null));
        assertThrows(IOException.class, () -> NotebookDocument.read(null));
        assertEquals("Resumé 2.ipynb",
                NotebookDocument.parse(save("ipynb", "{}").put("name", "Resumé 2.IPYNB")).name);
        assertEquals("Notebook.html",
                NotebookDocument.parse(save("html", "<p/>").put("name", JSONObject.NULL)).name);
        assertEquals("Notebook.roc",
                NotebookDocument.parse(save("roc", "x").put("name", 123)).name);
    }

    @Test public void actionPredicatesByteLengthAndMimeLookupMatchWireContract() throws Exception {
        assertEquals("application/x-ipynb+json", NotebookDocument.mimeForFormat("ipynb"));
        assertEquals("text/html", NotebookDocument.mimeForFormat("html"));
        assertEquals("text/x-roc", NotebookDocument.mimeForFormat("roc"));
        assertNull(NotebookDocument.mimeForFormat("js"));
        assertNull(NotebookDocument.mimeForFormat(null));

        NotebookDocument open = NotebookDocument.parse(new JSONObject().put("id", 7).put("action", "open"));
        assertTrue(open.isOpen());
        assertFalse(open.isSave());
        assertEquals(0, open.byteLength());

        NotebookDocument saved = NotebookDocument.parse(save("roc", "abc"));
        assertFalse(saved.isOpen());
        assertTrue(saved.isSave());
        assertEquals(3, saved.byteLength());
    }
}
