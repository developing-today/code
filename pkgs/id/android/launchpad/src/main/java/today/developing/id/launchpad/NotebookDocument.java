package today.developing.id.launchpad;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.regex.Pattern;

/** Narrow wire contract for the offline Notebook. No paths, arbitrary MIME or URI parameters. */
final class NotebookDocument {
    static final String PROTOCOL = "id.notebook.files/v1";
    private static final int IMPORT_LIMIT = 256 * 1024;
    private static final int EXPORT_LIMIT = 1024 * 1024;
    private static final Pattern SAFE_STEM = Pattern.compile("[\\p{L}\\p{N}][\\p{L}\\p{N} _-]{0,79}");
    static final int IMPORT_LIMIT = 256 * 1024;
    static final int EXPORT_LIMIT = 1024 * 1024;
    final int id;
    final String name, mime;
    final byte[] bytes;

    private NotebookDocument(int id, String name, String mime, byte[] bytes) {
        this.id = id;
        this.name = name;
        this.mime = mime;
        this.bytes = bytes;
    }

    boolean isOpen() {
        return bytes == null;
    }

    boolean isSave() {
        return bytes != null;
    }

    int byteLength() {
        return bytes == null ? 0 : bytes.length;
    }

    static String mimeForFormat(String format) {
        if (format == null) return null;
        switch (format) {
            case "ipynb": return "application/x-ipynb+json";
            case "html": return "text/html";
            case "roc": return "text/x-roc";
            default: return null;
        }
    }

    static boolean isSupportedFormat(String format) {
        return mimeForFormat(format) != null;
    }

    static String formatForMime(String mime) {
        if (mime == null) return null;
        switch (mime) {
            case "application/x-ipynb+json": return "ipynb";
            case "text/html": return "html";
            case "text/x-roc": return "roc";
            default: return null;
        }
    }

    static boolean withinImportLimit(long byteCount) {
        return byteCount >= 0 && byteCount <= IMPORT_LIMIT;
    }

    static boolean withinExportLimit(long byteCount) {
        return byteCount >= 0 && byteCount <= EXPORT_LIMIT;
    }

    static String sanitizeStem(String rawName, String format) {
        String stem = rawName != null ? rawName : "Notebook";
        if (format != null && stem.toLowerCase(Locale.ROOT).endsWith("." + format.toLowerCase(Locale.ROOT))) {
            stem = stem.substring(0, stem.length() - format.length() - 1);
        }
        if (!SAFE_STEM.matcher(stem).matches()) return "Notebook";
        return stem.trim();
    }

    static boolean accepts(String page) {
        return OfflineAssets.page("notebook").equals(page);
    }

    static int requestId(JSONObject fields) {
        if (fields == null) return 0;
        Object value = fields.opt("id");
        return value instanceof Integer && (Integer) value > 0 ? (Integer) value : 0;
    }

    static NotebookDocument parse(JSONObject fields) throws IOException, JSONException {
        if (fields == null) throw new IOException("Invalid request.");
        int id = requestId(fields);
        if (id == 0) throw new IOException("Invalid request.");
        if ("open".equals(fields.opt("action")) && fields.length() == 2)
            return new NotebookDocument(id, null, null, null);
        if (!"save".equals(fields.opt("action")) || !(fields.opt("text") instanceof String)
                || !(fields.opt("format") instanceof String)
                || fields.length() != (fields.has("name") ? 5 : 4))
            throw new IOException("Unsupported file request.");
        String format = fields.getString("format");
        String mime = mimeForFormat(format);
        if (mime == null) throw new IOException("Unsupported export type.");
        Object rawName = fields.opt("name");
        String stem = rawName instanceof String ? (String) rawName : "Notebook";
        if (stem.toLowerCase(Locale.ROOT).endsWith("." + format)) {
            stem = stem.substring(0, stem.length() - format.length() - 1);
        }
        if (!SAFE_STEM.matcher(stem).matches()) stem = "Notebook";
        String stem = sanitizeStem(rawName instanceof String ? (String) rawName : null, format);
        String text = fields.getString("text");
        if (text.length() > EXPORT_LIMIT) throw new IOException("Export exceeds 1 MiB.");
        ByteBuffer encoded = StandardCharsets.UTF_8.newEncoder().encode(CharBuffer.wrap(text));
        if (encoded.remaining() > EXPORT_LIMIT) throw new IOException("Export exceeds 1 MiB.");
        byte[] bytes = new byte[encoded.remaining()];
        encoded.get(bytes);
        return new NotebookDocument(id, stem + "." + format, mime, bytes);
    }

    static String read(InputStream input) throws IOException {
        if (input == null) throw new IOException("Missing document stream.");
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        byte[] block = new byte[8192];
        int count;
        while ((count = input.read(block)) >= 0) {
            if (Thread.currentThread().isInterrupted()) throw new IOException("Cancelled.");
            if (bytes.size() + count > IMPORT_LIMIT) throw new IOException("Choose a file up to 256 KiB.");
            bytes.write(block, 0, count);
        }
        String text = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes.toByteArray())).toString();
        // Match the browser's TextDecoder BOM treatment. Cell validation stays in readNotebook().
        return text.startsWith("\ufeff") ? text.substring(1) : text;
    }

    /** True when this parsed request is an offline notebook open action. */
    boolean isOpenRequest() {
        return name == null && mime == null && bytes == null;
    }

    /** True when this parsed request is an offline notebook save/export action. */
    boolean isSaveRequest() {
        return name != null && mime != null && bytes != null;
    }

    /** Maps a supported notebook export format to its narrow MIME type, or null if unsupported. */
    static String mimeForFormat(String format) {
        if (format == null) return null;
        switch (format) {
            case "ipynb": return "application/x-ipynb+json";
            case "html": return "text/html";
            case "roc": return "text/x-roc";
            default: return null;
        }
    }

    static boolean isSupportedFormat(String format) {
        return mimeForFormat(format) != null;
    }

    /** Strips a matching trailing format suffix and falls back to "Notebook" on invalid stems. */
    static String sanitizeStem(String rawName, String format) {
        String stem = rawName != null ? rawName : "Notebook";
        if (format != null && !format.isEmpty() && stem.toLowerCase(Locale.ROOT).endsWith("." + format)) {
            stem = stem.substring(0, stem.length() - format.length() - 1);
        }
        if (!stem.matches("[\\p{L}\\p{N}][\\p{L}\\p{N} _-]{0,79}")) return "Notebook";
        return stem.trim();
    }
}
