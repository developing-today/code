package today.developing.id.launchpad;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.Intent;
import android.net.Uri;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebView;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.CharacterCodingException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/** One page, one port and at most one user-selected document at a time. */
final class NotebookFiles {
    static final int MAX_MESSAGE_CHARS = 6 * 1024 * 1024 + 2048;
    static final int PICKER_MIN = 0x4500;
    static final int PICKER_MAX = 0x7fff;

    private final Activity activity;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private WebMessagePort port;
    private volatile NotebookDocument pending;
    private volatile boolean destroyed;
    private int picker = PICKER_MIN;

    NotebookFiles(Activity activity) { this.activity = activity; }

    static int nextPickerCode(int current) {
        return current < PICKER_MIN || current >= PICKER_MAX ? PICKER_MIN : current + 1;
    }

    static boolean isPayloadWithinLimit(String data) {
        return data != null && data.length() <= MAX_MESSAGE_CHARS;
    }

    boolean isDestroyed() { return destroyed; }

    void attach(WebView view, String url) {
        if (destroyed || view == null || url == null || !NotebookDocument.accepts(url)
                || !url.equals(view.getUrl()) || port != null) return;
        try {
            WebMessagePort[] pair = view.createWebMessageChannel();
            if (pair == null || pair.length < 2 || pair[0] == null || pair[1] == null) return;
            port = pair[0];
            port.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
                @Override public void onMessage(WebMessagePort sender, WebMessage message) {
                    if (pair[0] == port && message != null && NotebookDocument.accepts(view.getUrl())) {
                        receive(message.getData());
                    }
                }
            });
            view.postWebMessage(new WebMessage(NotebookDocument.PROTOCOL, new WebMessagePort[]{pair[1]}),
                    Uri.parse("https://appassets.androidplatform.net"));
        } catch (RuntimeException unsupported) {
            // Older WebViews keep the local editor and saves without file controls.
            detach();
        }
    }

    void detach() {
        pending = null;
        WebMessagePort old = port;
        port = null;
        if (old != null) {
            try { old.close(); } catch (RuntimeException gone) { /* Renderer already exited. */ }
        }
    }

    void destroy() {
        destroyed = true;
        detach();
        io.shutdownNow();
    }

    private void receive(String data) {
        if (destroyed || activity == null || !isPayloadWithinLimit(data)) return;
        int id = 0;
        try {
            JSONObject fields = new JSONObject(data);
            id = NotebookDocument.requestId(fields);
            if (id == 0) return;
            if (pending != null) {
                send(id, "error", null, "Complete the current file choice first.");
                return;
            }
            NotebookDocument request = NotebookDocument.parse(fields);
            Intent intent;
            if (request.bytes == null) {
                // Many providers report .ipynb as JSON, plain text or generic binary.
                intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*");
            } else {
                intent = new Intent(Intent.ACTION_CREATE_DOCUMENT).setType(request.mime)
                        .putExtra(Intent.EXTRA_TITLE, request.name);
            }
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            pending = request;
            picker = nextPickerCode(picker);
            activity.startActivityForResult(intent, picker);
        } catch (JSONException | IOException invalid) {
            if (id != 0) send(id, "error", null, "Check the file type, UTF-8 text and 1 MiB export limit.");
        } catch (ActivityNotFoundException | SecurityException unavailable) {
            pending = null;
            send(id, "error", null, "No document picker is available.");
        } catch (RuntimeException failure) {
            pending = null;
            if (id != 0) send(id, "error", null, "Could not open the document picker.");
        }
    }

    boolean result(int code, int result, Intent data) {
        if (destroyed) return false;
        NotebookDocument request = pending;
        if (request == null || code != picker) return false;
        if (result != Activity.RESULT_OK) {
            finish(request, "cancelled", null, null);
            return true;
        }
        Uri document = data == null ? null : data.getData();
        if (document == null || !ContentResolver.SCHEME_CONTENT.equals(document.getScheme())) {
            finish(request, "error", null, "Choose a document from the system picker.");
            return true;
        }
        try {
            io.execute(() -> {
                if (pending != request) return;
        if (destroyed || activity == null) {
            pending = null;
            return true;
        }
        try {
            io.execute(() -> {
                if (destroyed || pending != request) return;
                ContentResolver resolver = activity.getContentResolver();
                try {
                    String text;
                    if (request.bytes == null) {
                        try (InputStream input = resolver.openInputStream(document)) {
                            if (input == null) throw new IOException();
                            text = NotebookDocument.read(input);
                        }
                    } else {
                        try (OutputStream out = openWritableStream(resolver, document)) {
                        try (OutputStream out = resolver.openOutputStream(document, "wt")) {
                            if (out == null) throw new IOException();
                            out.write(request.bytes);
                        }
                        text = null;
                    }
                    postFinish(request, "ok", text, null);
                } catch (CharacterCodingException invalid) {
                    postFinish(request, "error", null, "Choose a UTF-8 notebook.");
                } catch (IOException | RuntimeException failure) {
                    String message = request.bytes == null ? "Choose a readable notebook up to 256 KiB."
                            : "Could not write the file. Try another location.";
                    postFinish(request, "error", null, message);
                }
            });
        } catch (RejectedExecutionException shuttingDown) {
            if (pending == request) pending = null;
                    }
                    if (!destroyed && !activity.isDestroyed()) {
                        activity.runOnUiThread(() -> finish(request, "ok", text, null));
                    }
                } catch (CharacterCodingException invalid) {
                    if (!destroyed && !activity.isDestroyed()) {
                        activity.runOnUiThread(() -> finish(request, "error", null, "Choose a UTF-8 notebook."));
                    }
                } catch (IOException | RuntimeException failure) {
                    String message = request.bytes == null ? "Choose a readable notebook up to 256 KiB."
                            : "Could not write the file. Try another location.";
                    if (!destroyed && !activity.isDestroyed()) {
                        activity.runOnUiThread(() -> finish(request, "error", null, message));
                    }
                }
            });
        } catch (RejectedExecutionException shuttingDown) {
            pending = null;
        }
        return true;
    }

    private static OutputStream openWritableStream(ContentResolver resolver, Uri document) throws IOException {
        try {
            return resolver.openOutputStream(document, "wt");
        } catch (IllegalArgumentException | UnsupportedOperationException unsupportedMode) {
            return resolver.openOutputStream(document, "w");
        }
    }

    private void postFinish(NotebookDocument request, String status, String text, String error) {
        if (activity.isFinishing() || activity.isDestroyed()) {
            if (pending == request) pending = null;
            return;
        }
        activity.runOnUiThread(() -> finish(request, status, text, error));
    }

    private void finish(NotebookDocument request, String status, String text, String error) {
        if (pending != request) return;
        pending = null;
        send(request.id, status, text, error);
    }

    private void send(int id, String status, String text, String error) {
        if (port == null) return;
        try {
            JSONObject reply = new JSONObject().put("id", id).put("status", status)
                    .put("text", text).put("error", error);
            port.postMessage(new WebMessage(reply.toString()));
        } catch (JSONException | IllegalStateException closed) {
            detach();
        }
    }
}
