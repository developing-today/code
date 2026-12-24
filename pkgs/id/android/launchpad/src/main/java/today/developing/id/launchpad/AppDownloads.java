package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.os.Handler;
import android.os.HandlerThread;
import android.provider.MediaStore;
import android.util.Base64;
import android.webkit.CookieManager;
import android.webkit.URLUtil;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebView;
import android.widget.Toast;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.URL;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.atomic.AtomicInteger;

import javax.net.ssl.HttpsURLConnection;

/**
 * In-app authenticated downloader and {@code id.downloads/v1} {@code WebMessagePort} bridge.
 *
 * <p>Uses only the WebView's own {@link CookieManager} cookies for same-origin HTTPS requests,
 * streams bytes into {@link MediaStore.Downloads} (API 29+) or {@link Intent#ACTION_CREATE_DOCUMENT}
 * (API 26–28 / fallback), and handles {@code blob:}/{@code data:} exports without leaving the app
 * for an external browser.
 *
 * <p>Document-picker request codes live strictly in {@code 0x4000..0x44ff}, disjoint from
 * {@code HostedActivity.PICK (81)} and {@code NotebookFiles (0x4500..0x7fff)}.
 */
final class AppDownloads {
    private static final int PICKER_MIN = 0x4000;
    private static final int PICKER_MAX = 0x44ff;
    private static final int CONNECT_TIMEOUT_MS = 10_000;
    private static final int READ_TIMEOUT_MS = 30_000;
    private static final int MAX_CONCURRENT_STREAMS = 4;
    private static final int MAX_QUEUED_JOBS = 8;
    private static final long STREAM_IDLE_TTL_MS = 5 * 60 * 1000L;

    private static final String JS_SHIM_TEMPLATE =
            "(() => {"
            + " if (window.__idNativeDownloadInstalled) return;"
            + " window.__idNativeDownloadInstalled = true;"
            + " const OFFLINE_ONLY = %s;"
            + " let port = null, seq = 0;"
            + " const pending = new Map();"
            + " const inFlightBlobs = new Map();"
            + " const nextId = () => ++seq;"
            + " const rejectPending = (reason) => {"
            + "   const err = reason instanceof Error ? reason : new Error(String(reason || 'Download bridge closed.'));"
            + "   err.__idNativeReported = true;"
            + "   for (const waiter of pending.values()) waiter.reject(err);"
            + "   pending.clear();"
            + " };"
            + " const reportError = (err, id) => {"
            + "   const message = err && err.message ? String(err.message) : String(err || 'Download failed.');"
            + "   try { console.error('[idNativeDownload]', message); } catch (_) {}"
            + "   if (err && err.__idNativeReported) return;"
            + "   if (port) {"
            + "     try {"
            + "       port.postMessage(JSON.stringify({op:'error', id: id > 0 ? id : nextId(), message: message.slice(0, 200)}));"
            + "     } catch (_) {}"
            + "   }"
            + " };"
            + " const isBlobUrl = (s) => typeof s === 'string' && s.length >= 5 && s.slice(0, 5).toLowerCase() === 'blob:';"
            + " const isDataUrl = (s) => typeof s === 'string' && s.length >= 5 && s.slice(0, 5).toLowerCase() === 'data:';"
            + " const isDownloadHref = (s) => {"
            + "   if (typeof s !== 'string' || !s) return false;"
            + "   try { return new URL(s, location.href).pathname.toLowerCase().endsWith('.download'); }"
            + "   catch (_) { return false; }"
            + " };"
            + " const origRevokeObjectURL = typeof URL === 'function' && typeof URL.revokeObjectURL === 'function'"
            + "   ? URL.revokeObjectURL.bind(URL) : null;"
            + " if (origRevokeObjectURL) {"
            + "   URL.revokeObjectURL = function(url) {"
            + "     const key = typeof url === 'string' ? url : '';"
            + "     const entry = inFlightBlobs.get(key);"
            + "     if (entry) { entry.revoked = true; return; }"
            + "     return origRevokeObjectURL(url);"
            + "   };"
            + " }"
            + " const trackBlob = (blobUrl) => {"
            + "   let entry = inFlightBlobs.get(blobUrl);"
            + "   if (!entry) {"
            + "     entry = { count: 0, revoked: false, timer: null };"
            + "     inFlightBlobs.set(blobUrl, entry);"
            + "   }"
            + "   entry.count++;"
            + "   if (!entry.timer) {"
            + "     entry.timer = setTimeout(() => {"
            + "       const cur = inFlightBlobs.get(blobUrl);"
            + "       if (cur) {"
            + "         inFlightBlobs.delete(blobUrl);"
            + "         if (cur.revoked && origRevokeObjectURL) {"
            + "           try { origRevokeObjectURL(blobUrl); } catch (_) {}"
            + "         }"
            + "       }"
            + "     }, 15000);"
            + "   }"
            + "   return () => {"
            + "     const cur = inFlightBlobs.get(blobUrl);"
            + "     if (!cur) return;"
            + "     cur.count--;"
            + "     if (cur.count <= 0) {"
            + "       if (cur.timer) clearTimeout(cur.timer);"
            + "       inFlightBlobs.delete(blobUrl);"
            + "       if (cur.revoked && origRevokeObjectURL) {"
            + "         try { origRevokeObjectURL(blobUrl); } catch (_) {}"
            + "       }"
            + "     }"
            + "   };"
            + " };"
            + " const send = (msg) => {"
            + "   if (!port) return Promise.reject(new Error('Download bridge unavailable.'));"
            + "   return new Promise((resolve, reject) => {"
            + "     pending.set(msg.id, {resolve, reject});"
            + "     try { port.postMessage(JSON.stringify(msg)); }"
            + "     catch (e) { pending.delete(msg.id); reject(e); }"
            + "   });"
            + " };"
            + " const toBase64 = (bytes) => {"
            + "   let out = '';"
            + "   const step = 0x8000;"
            + "   for (let i = 0; i < bytes.length; i += step) {"
            + "     out += String.fromCharCode.apply(null, bytes.subarray(i, i + step));"
            + "   }"
            + "   return btoa(out);"
            + " };"
            + " const saveBlob = async (blob, name, mime) => {"
            + "   if (!blob || typeof blob.slice !== 'function') return;"
            + "   const maxBytes = 64 * 1024 * 1024;"
            + "   if (blob.size > maxBytes) throw new Error('Download exceeds 64 MiB limit.');"
            + "   const id = nextId();"
            + "   const type = mime || blob.type || 'application/octet-stream';"
            + "   await send({op:'start', id, name: String(name || 'download'), mime: type, totalBytes: blob.size});"
            + "   const chunkSize = 256 * 1024;"
            + "   try {"
            + "     for (let offset = 0; offset < blob.size; offset += chunkSize) {"
            + "       const buf = await blob.slice(offset, offset + chunkSize).arrayBuffer();"
            + "       await send({op:'chunk', id, data: toBase64(new Uint8Array(buf))});"
            + "     }"
            + "     return await send({op:'finish', id});"
            + "   } catch (err) {"
            + "     try { port && port.postMessage(JSON.stringify({op:'abort', id})); } catch (_) {}"
            + "     throw err;"
            + "   }"
            + " };"
            + " const saveBlobUrl = (blobUrl, name) => {"
            + "   if (!port || !isBlobUrl(blobUrl)) return false;"
            + "   const release = trackBlob(blobUrl);"
            + "   fetch(blobUrl).then((r) => {"
            + "     if (!r.ok) throw new Error('Could not read blob download.');"
            + "     return r.blob();"
            + "   }).then((b) => saveBlob(b, name || '', b.type))"
            + "     .catch((e) => reportError(e, 0))"
            + "     .finally(release);"
            + "   return true;"
            + " };"
            + " const saveDataUrl = (dataUrl, name) => {"
            + "   const id = nextId();"
            + "   return send({op:'saveDataUrl', id, name: String(name || 'download'), dataUrl: String(dataUrl || '')});"
            + " };"
            + " const saveBase64 = async (b64, name, mime) => {"
            + "   if (typeof b64 !== 'string') throw new Error('Invalid base64 download.');"
            + "   const compact = b64.replace(/\\s+/g, '');"
            + "   if ((compact.length & 3) !== 0) throw new Error('Malformed base64 download.');"
            + "   const pad = compact.endsWith('==') ? 2 : (compact.endsWith('=') ? 1 : 0);"
            + "   const byteLen = compact.length === 0 ? 0 : Math.floor(compact.length / 4) * 3 - pad;"
            + "   const maxBytes = 16 * 1024 * 1024;"
            + "   if (byteLen < 0 || byteLen > maxBytes) throw new Error('Download exceeds 16 MiB limit.');"
            + "   const id = nextId();"
            + "   const type = typeof mime === 'string' && mime ? mime : 'application/octet-stream';"
            + "   await send({op:'start', id, name: String(name || 'download'), mime: type, totalBytes: byteLen});"
            + "   const chunkChars = 256 * 1024;"
            + "   try {"
            + "     for (let offset = 0; offset < compact.length; offset += chunkChars) {"
            + "       await send({op:'chunk', id, data: compact.slice(offset, offset + chunkChars)});"
            + "     }"
            + "     return await send({op:'finish', id});"
            + "   } catch (err) {"
            + "     try { port && port.postMessage(JSON.stringify({op:'abort', id})); } catch (_) {}"
            + "     throw err;"
            + "   }"
            + " };"
            + " const saveUrl = (url, name) => {"
            + "   if (OFFLINE_ONLY) return Promise.reject(new Error('HTTP downloads unavailable offline.'));"
            + "   const id = nextId();"
            + "   return send({op:'saveUrl', id, url: String(url || ''), name: name ? String(name) : undefined});"
            + " };"
            + " const downloadUrl = (url, name, mime) => saveUrl(url, name);"
            + " window.addEventListener('pagehide', () => rejectPending('Page navigated away.'));"
            + " window.addEventListener('message', (event) => {"
            + "   if (event.data !== 'id.downloads/v1' || !event.ports || event.ports.length !== 1) return;"
            + "   if (event.source !== null && event.source !== window) return;"
            + "   if (event.origin && event.origin !== 'null' && event.origin !== location.origin) return;"
            + "   const nextPort = event.ports[0];"
            + "   if (port && port !== nextPort) {"
            + "     try { port.onmessage = null; port.onmessageerror = null; port.close(); } catch (_) {}"
            + "     rejectPending('Download bridge replaced.');"
            + "   }"
            + "   port = nextPort;"
            + "   port.onmessageerror = () => rejectPending('Download bridge message error.');"
            + "   port.onmessage = ({data}) => {"
            + "     let msg; try { msg = JSON.parse(data); } catch (_) { return; }"
            + "     const waiter = pending.get(msg && msg.id);"
            + "     if (!waiter) return;"
            + "     pending.delete(msg.id);"
            + "     if (msg.status === 'ok' || msg.status === 'ack' || msg.status === 'cancelled') waiter.resolve(msg);"
            + "     else { const err = new Error(msg.error || 'Download failed.'); err.__idNativeReported = true; waiter.reject(err); }"
            + "   };"
            + " });"
            + " window.idNativeDownload = { saveBlob, saveDataUrl, saveUrl, downloadUrl, saveBase64 };"
            + " window.__idNativeSaveBlobUrl = saveBlobUrl;"
            + " const maybeIntercept = (href, downloadAttr) => {"
            + "   if (!port || typeof href !== 'string' || !href) return false;"
            + "   if (isBlobUrl(href)) {"
            + "     return saveBlobUrl(href, downloadAttr || '');"
            + "   }"
            + "   if (isDataUrl(href)) {"
            + "     saveDataUrl(href, downloadAttr || '').catch((e) => reportError(e, 0));"
            + "     return true;"
            + "   }"
            + "   if (!OFFLINE_ONLY) {"
            + "     try {"
            + "       const u = new URL(href, location.href);"
            + "       if (u.origin === location.origin && u.protocol === 'https:'"
            + "           && (u.pathname.toLowerCase().endsWith('.download') || downloadAttr !== null)) {"
            + "         saveUrl(u.href, downloadAttr || undefined).catch((e) => reportError(e, 0));"
            + "         return true;"
            + "       }"
            + "     } catch (_) {}"
            + "   }"
            + "   return false;"
            + " };"
            + " document.addEventListener('click', (event) => {"
            + "   const a = event.target && event.target.closest ? event.target.closest('a[href]') : null;"
            + "   if (!a) return;"
            + "   const rawHref = a.getAttribute('href') || '';"
            + "   const resolved = a.href || rawHref;"
            + "   const dl = a.hasAttribute('download') ? (a.getAttribute('download') || '') : null;"
            + "   if ((dl !== null || isBlobUrl(rawHref) || isDataUrl(rawHref) || isBlobUrl(resolved) || isDataUrl(resolved)"
            + "       || (!OFFLINE_ONLY && isDownloadHref(resolved)))"
            + "       && maybeIntercept(resolved, dl)) {"
            + "     event.preventDefault();"
            + "     event.stopPropagation();"
            + "   }"
            + " }, true);"
            + " const origClick = HTMLAnchorElement.prototype.click;"
            + " HTMLAnchorElement.prototype.click = function() {"
            + "   const rawHref = this.getAttribute('href') || '';"
            + "   const resolved = this.href || rawHref;"
            + "   const dl = this.hasAttribute('download') ? (this.getAttribute('download') || '') : null;"
            + "   if ((dl !== null || isBlobUrl(rawHref) || isDataUrl(rawHref) || isBlobUrl(resolved) || isDataUrl(resolved)"
            + "       || (!OFFLINE_ONLY && isDownloadHref(resolved)))"
            + "       && maybeIntercept(resolved, dl)) {"
            + "     return;"
            + "   }"
            + "   return origClick.apply(this, arguments);"
            + " };"
            + "})();";

    private static final class PendingStream {
        final int id;
        final String name;
        final String mime;
        final long declaredBytes;
        final File tempFile;
        OutputStream out;
        long bytesWritten;
        long lastActivityMs;

        PendingStream(int id, String name, String mime, long declaredBytes, File tempFile,
                      OutputStream out, long nowMs) {
            this.id = id;
            this.name = name;
            this.mime = mime;
            this.declaredBytes = declaredBytes;
            this.tempFile = tempFile;
            this.out = out;
            this.lastActivityMs = nowMs;
        }

        void closeQuietly() {
            if (out != null) {
                try { out.close(); } catch (IOException ignored) {}
                out = null;
            }
        }
    }

    private static final class PendingSave {
        final int requestCode;
        final int portId;
        final String name;
        final String mime;
        final File tempFile;
        final long bytes;

        PendingSave(int requestCode, int portId, String name, String mime, File tempFile, long bytes) {
            this.requestCode = requestCode;
            this.portId = portId;
            this.name = name;
            this.mime = mime;
            this.tempFile = tempFile;
            this.bytes = bytes;
        }
    }

    private final Activity activity;
    private final boolean offlineOnly;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final HandlerThread workerThread;
    private final Handler workerHandler;
    private final Object streamsLock = new Object();
    private final Map<Integer, PendingStream> streams = new HashMap<>();
    private final AtomicInteger queuedJobs = new AtomicInteger(0);
    private volatile WebMessagePort port;
    private volatile String boundOrigin;
    private volatile String activePageUrl;
    private volatile String currentUserAgent;
    private volatile boolean destroyed;
    private volatile int attachGeneration;
    private volatile PendingSave pendingPicker;
    private int nextPickerCode = PICKER_MIN;
    private AlertDialog doneDialog;

    AppDownloads(Activity activity, boolean offlineOnly) {
        this.activity = activity;
        this.offlineOnly = offlineOnly;
        this.workerThread = new HandlerThread("id-downloads");
        this.workerThread.start();
        this.workerHandler = new Handler(this.workerThread.getLooper());
        final long initTimeMs = System.currentTimeMillis();
        this.workerHandler.post(() -> sweepOrphanTempFiles(initTimeMs));
    }

    boolean accepts(String url) {
        if (url == null) return false;
        if (offlineOnly) return url.startsWith(OfflineAssets.ROOT);
        return HostedLinks.page(url) && !HostedLinks.handoff(url) && !HostedLinks.hasApproveLinkParam(url);
    }

    private String resolveOrigin(String url) {
        if (!accepts(url)) return null;
        return offlineOnly ? "https://appassets.androidplatform.net" : Catalog.ORIGIN;
    }

    void attach(WebView view, String url) {
        if (destroyed || view == null || url == null || !accepts(url) || !url.equals(view.getUrl())) return;
        final String origin = resolveOrigin(url);
        if (origin == null) return;
        final int gen = ++attachGeneration;
        final String safeUrl = url;
        activePageUrl = safeUrl;
        try {
            currentUserAgent = view.getSettings().getUserAgentString();
            String shim = String.format(Locale.ROOT, JS_SHIM_TEMPLATE, offlineOnly ? "true" : "false");
            view.evaluateJavascript(shim, value -> {
                if (destroyed || gen != attachGeneration || !safeUrl.equals(view.getUrl())) return;
                try {
                    WebMessagePort[] pair = view.createWebMessageChannel();
                    if (pair == null || pair.length < 2 || pair[0] == null || pair[1] == null) return;
                    replacePort(pair[0], origin);
                    final WebMessagePort localPort = pair[0];
                    localPort.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
                        @Override public void onMessage(WebMessagePort sender, WebMessage message) {
                            if (destroyed || sender != port || message == null) return;
                            String pageUrl = activePageUrl;
                            String expectedOrigin = boundOrigin;
                            if (!accepts(pageUrl) || expectedOrigin == null
                                    || !expectedOrigin.equals(resolveOrigin(pageUrl))) {
                                return;
                            }
                            receive(message.getData());
                        }
                    }, workerHandler);
                    view.postWebMessage(
                            new WebMessage(DownloadPolicy.BRIDGE_PROTOCOL, new WebMessagePort[]{pair[1]}),
                            Uri.parse(origin));
                } catch (RuntimeException unsupported) {
                    detach();
                }
            });
        } catch (RuntimeException unsupported) {
            detach();
        }
    }

    void triggerBlobUrl(WebView view, String blobUrl) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed() || destroyed) return;
        if (view == null || blobUrl == null || !blobUrl.regionMatches(true, 0, "blob:", 0, 5)) {
            toast("Download could not start. Reload the page and try again.");
            return;
        }
        if (port == null) {
            toast("Download could not start. Reload the page and try again.");
            return;
        }
        String quoted = JSONObject.quote(blobUrl);
        String script = "(() => {"
                + " const url = " + quoted + ";"
                + " if (typeof window.__idNativeSaveBlobUrl === 'function') return window.__idNativeSaveBlobUrl(url);"
                + " return false;"
                + "})()";
        try {
            view.evaluateJavascript(script, result -> {
                if (!"true".equals(result)) {
                    toast("Download could not start. Reload the page and try again.");
                }
            });
        } catch (RuntimeException unavailable) {
            toast("Download could not start. Reload the page and try again.");
        }
    }

    private void replacePort(WebMessagePort next, String origin) {
        abortAllStreams();
        WebMessagePort old = port;
        port = next;
        boundOrigin = origin;
        if (old != null && old != next) {
            try { old.close(); } catch (RuntimeException ignored) {}
        }
    }

    void detach() {
        ++attachGeneration;
        activePageUrl = null;
        abortAllStreams();
        WebMessagePort old = port;
        port = null;
        boundOrigin = null;
        if (old != null) {
            try { old.close(); } catch (RuntimeException ignored) {}
        }
    }

    void destroy() {
        destroyed = true;
        detach();
        dismissDialog();
        PendingSave pending = pendingPicker;
        pendingPicker = null;
        if (pending != null) deleteQuietly(pending.tempFile);
        io.shutdownNow();
        workerThread.quitSafely();
    }

    void startHttp(String url, String userAgent, String contentDisposition, String mimetype, long contentLength) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) return;
        if (url != null && url.regionMatches(true, 0, "data:", 0, 5)) {
            startDataUrl(url, null, 0);
            return;
        }
        if (offlineOnly) {
            toast("Downloads from the web are disabled in offline mode.");
            return;
        }
        if (!DownloadPolicy.isAllowedHttpDownload(url)) {
            toast("Only same-origin HTTPS downloads are supported in Launchpad.");
            return;
        }
        if (!DownloadPolicy.isWithinByteLimit(contentLength, 0L, DownloadPolicy.MAX_STREAM_BYTES)) {
            toast("Download exceeds the 64 MiB limit.");
            return;
        }
        String fallbackAgent = userAgent != null && !userAgent.isEmpty() ? userAgent : currentUserAgent;
        String safeAgent = DownloadPolicy.sanitizeHeaderValue(fallbackAgent);
        String guessedMime = DownloadPolicy.sanitizeMimeType(mimetype);
        String guessedName = guessFilename(url, contentDisposition, guessedMime);
        String cookie = readWebViewCookie(url);
        toast("Downloading " + guessedName + "…");
        executeHttp(url, safeAgent, cookie, contentDisposition, guessedMime, guessedName, 0);
    }

    private void executeHttp(String url, String safeAgent, String cookie,
                             String initialDisposition, String initialMime, String initialName, int portId) {
        if (queuedJobs.incrementAndGet() > MAX_QUEUED_JOBS) {
            queuedJobs.decrementAndGet();
            fail(portId, "Too many downloads in progress. Wait for one to finish.");
            return;
        }
        try {
            io.execute(() -> {
                String currentUrl = url;
                String activeCookie = cookie;
                HttpsURLConnection conn = null;
                File temp = null;
                try {
                    for (int hop = 0; hop <= DownloadPolicy.MAX_REDIRECTS; hop++) {
                        conn = (HttpsURLConnection) new URL(currentUrl).openConnection();
                        conn.setInstanceFollowRedirects(false);
                        conn.setUseCaches(false);
                        conn.setConnectTimeout(CONNECT_TIMEOUT_MS);
                        conn.setReadTimeout(READ_TIMEOUT_MS);
                        conn.setRequestMethod("GET");
                        if (activeCookie != null && !activeCookie.isEmpty()) {
                            conn.setRequestProperty("Cookie", activeCookie);
                        }
                        if (!safeAgent.isEmpty()) {
                            conn.setRequestProperty("User-Agent", safeAgent);
                        }
                        int status = conn.getResponseCode();
                        if (status == 301 || status == 302 || status == 303 || status == 307 || status == 308) {
                            String location = conn.getHeaderField("Location");
                            conn.disconnect();
                            conn = null;
                            if (hop == DownloadPolicy.MAX_REDIRECTS) {
                                fail(portId, "Too many redirects.");
                                return;
                            }
                            String nextUrl = DownloadPolicy.resolveSameOriginRedirect(currentUrl, location);
                            if (nextUrl == null) {
                                fail(portId, "Blocked redirect outside Launchpad.");
                                return;
                            }
                            currentUrl = nextUrl;
                            activeCookie = readWebViewCookie(currentUrl);
                            continue;
                        }
                        if (status < 200 || status >= 300) {
                            fail(portId, "Download failed (HTTP " + status + ").");
                            return;
                        }
                        long declaredLength = conn.getContentLengthLong();
                        if (!DownloadPolicy.isWithinByteLimit(declaredLength, 0L, DownloadPolicy.MAX_STREAM_BYTES)) {
                            fail(portId, "Download exceeds the 64 MiB limit.");
                            return;
                        }
                        String headerDisposition = conn.getHeaderField("Content-Disposition");
                        String headerType = conn.getContentType();
                        String mime = DownloadPolicy.sanitizeMimeType(
                                headerType != null && !headerType.isEmpty() ? headerType : initialMime);
                        String disposition = headerDisposition != null ? headerDisposition : initialDisposition;
                        String rawGuess = URLUtil.guessFileName(currentUrl, disposition, mime);
                        boolean keepInitial = initialName != null && !initialName.isEmpty()
                                && disposition == null && currentUrl.equals(url) && mime.equals(initialMime);
                        String finalName = DownloadBridgeProtocol.ensureFilenameWithFallback(
                                keepInitial ? initialName : rawGuess,
                                mime,
                                "download");
                        temp = createTempFile();
                        long written;
                        try (InputStream in = conn.getInputStream();
                             OutputStream out = new FileOutputStream(temp)) {
                            written = copyBounded(in, out, DownloadPolicy.MAX_STREAM_BYTES);
                        }
                        if (written < 0) {
                            deleteQuietly(temp);
                            temp = null;
                            fail(portId, "Download exceeds the 64 MiB limit.");
                            return;
                        }
                        File ready = temp;
                        temp = null;
                        commitTempFile(ready, finalName, mime, written, portId);
                        return;
                    }
                } catch (IOException | RuntimeException error) {
                    deleteQuietly(temp);
                    fail(portId, "Could not complete download.");
                } finally {
                    if (conn != null) conn.disconnect();
                    queuedJobs.decrementAndGet();
                }
            });
        } catch (RejectedExecutionException shuttingDown) {
            queuedJobs.decrementAndGet();
            fail(portId, "Download cancelled.");
        }
    }

    private void startDataUrl(String dataUrl, String rawName, int portId) {
        if (queuedJobs.incrementAndGet() > MAX_QUEUED_JOBS) {
            queuedJobs.decrementAndGet();
            fail(portId, "Too many downloads in progress. Wait for one to finish.");
            return;
        }
        try {
            io.execute(() -> {
                File temp = null;
                try {
                    DownloadPolicy.ParsedDataUrl parsed =
                            DownloadPolicy.parseDataUrl(dataUrl, DownloadPolicy.MAX_SINGLE_SHOT_BYTES);
                    if (parsed == null) {
                        fail(portId, "Unsupported or oversize data URL.");
                        return;
                    }
                    String name = DownloadBridgeProtocol.ensureFilenameWithFallback(rawName, parsed.mime, "download");
                    temp = createTempFile();
                    try (OutputStream out = new FileOutputStream(temp)) {
                        out.write(parsed.bytes);
                    }
                    File ready = temp;
                    temp = null;
                    commitTempFile(ready, name, parsed.mime, parsed.bytes.length, portId);
                } catch (IOException | RuntimeException failure) {
                    deleteQuietly(temp);
                    fail(portId, "Could not save download.");
                } finally {
                    queuedJobs.decrementAndGet();
                }
            });
        } catch (RejectedExecutionException shuttingDown) {
            queuedJobs.decrementAndGet();
            fail(portId, "Download cancelled.");
        }
    }

    private void receive(String raw) {
        DownloadBridgeProtocol.BridgeMessage msg = DownloadBridgeProtocol.parse(raw);
        if (msg.kind == DownloadBridgeProtocol.Kind.INVALID) {
            if (msg.id > 0) sendReply(msg.id, "error", null, msg.error);
            return;
        }
        switch (msg.kind) {
            case START:
                handleStart(msg);
                break;
            case CHUNK:
                handleChunk(msg);
                break;
            case FINISH:
                handleFinish(msg.id);
                break;
            case ABORT:
                abortStream(msg.id);
                sendReply(msg.id, "cancelled", null, null);
                break;
            case SAVE_DATA_URL:
                startDataUrl(msg.dataUrl, msg.name, msg.id);
                break;
            case SAVE_URL:
                if (offlineOnly) {
                    sendReply(msg.id, "error", null, "HTTP downloads unavailable offline.");
                    return;
                }
                String safeAgent = DownloadPolicy.sanitizeHeaderValue(currentUserAgent);
                String cookie = readWebViewCookie(msg.url);
                String name = msg.name != null ? msg.name : guessFilename(msg.url, null, "application/octet-stream");
                toast("Downloading " + name + "…");
                executeHttp(msg.url, safeAgent, cookie, null, "application/octet-stream", name, msg.id);
                break;
            case ERROR:
                toast(msg.error != null && !msg.error.isEmpty() ? msg.error : "Download failed.");
                break;
            default:
                break;
        }
    }

    private void handleStart(DownloadBridgeProtocol.BridgeMessage msg) {
        long now = System.currentTimeMillis();
        synchronized (streamsLock) {
            reapStaleStreamsLocked(now);
            if (!streams.containsKey(msg.id) && streams.size() >= MAX_CONCURRENT_STREAMS) {
                sendReply(msg.id, "error", null, "Too many active downloads.");
                return;
            }
            abortStreamLocked(msg.id);
            try {
                File temp = createTempFile();
                OutputStream out = new FileOutputStream(temp);
                streams.put(msg.id, new PendingStream(msg.id, msg.name, msg.mime, msg.totalBytes, temp, out, now));
                sendReply(msg.id, "ack", msg.name, null);
            } catch (IOException error) {
                sendReply(msg.id, "error", null, "Could not prepare temporary download storage.");
            }
        }
    }

    private void handleChunk(DownloadBridgeProtocol.BridgeMessage msg) {
        long now = System.currentTimeMillis();
        synchronized (streamsLock) {
            reapStaleStreamsLocked(now);
            PendingStream stream = streams.get(msg.id);
            if (stream == null || stream.out == null) {
                sendReply(msg.id, "error", null, "Download session not found.");
                return;
            }
            try {
                byte[] decoded = Base64.decode(msg.chunkBase64, Base64.DEFAULT);
                long nextTotal = stream.bytesWritten + decoded.length;
                if (!DownloadPolicy.isWithinByteLimit(stream.declaredBytes, nextTotal, DownloadPolicy.MAX_STREAM_BYTES)) {
                    abortStreamLocked(msg.id);
                    sendReply(msg.id, "error", null, "Download exceeds the 64 MiB limit.");
                    return;
                }
                stream.out.write(decoded);
                stream.bytesWritten = nextTotal;
                stream.lastActivityMs = now;
                sendReply(msg.id, "ack", stream.name, null);
            } catch (IllegalArgumentException | IOException error) {
                abortStreamLocked(msg.id);
                sendReply(msg.id, "error", null, "Invalid download chunk.");
            }
        }
    }

    private void handleFinish(int id) {
        final PendingStream stream;
        synchronized (streamsLock) {
            stream = streams.remove(id);
        }
        if (stream == null) {
            sendReply(id, "error", null, "Download session not found.");
            return;
        }
        stream.closeQuietly();
        final File ready = stream.tempFile;
        try {
            io.execute(() -> commitTempFile(ready, stream.name, stream.mime, stream.bytesWritten, id));
        } catch (RejectedExecutionException shuttingDown) {
            deleteQuietly(ready);
        }
    }

    private void commitTempFile(File temp, String name, String mime, long bytes, int portId) {
        if (Build.VERSION.SDK_INT >= 29) {
            Uri saved = writeToMediaStore(temp, name, mime);
            if (saved != null) {
                deleteQuietly(temp);
                postSaved(portId, saved, name, mime, bytes);
                return;
            }
        }
        // API 26-28 (or MediaStore insert failure): hand off to ACTION_CREATE_DOCUMENT.
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) {
            deleteQuietly(temp);
            return;
        }
        activity.runOnUiThread(() -> launchSavePicker(temp, name, mime, bytes, portId));
    }

    private Uri writeToMediaStore(File temp, String name, String mime) {
        if (activity == null) return null;
        ContentResolver resolver = activity.getContentResolver();
        ContentValues values = new ContentValues();
        values.put(MediaStore.Downloads.DISPLAY_NAME, name);
        values.put(MediaStore.Downloads.MIME_TYPE, mime);
        values.put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS);
        values.put(MediaStore.Downloads.IS_PENDING, 1);
        Uri item = null;
        try {
            item = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
            if (item == null) return null;
            try (InputStream in = new FileInputStream(temp);
                 OutputStream out = resolver.openOutputStream(item, "w")) {
                if (out == null) throw new IOException("No output stream");
                long copied = copyBounded(in, out, DownloadPolicy.MAX_STREAM_BYTES);
                if (copied < 0) throw new IOException("Oversize");
            }
            ContentValues done = new ContentValues();
            done.put(MediaStore.Downloads.IS_PENDING, 0);
            resolver.update(item, done, null, null);
            return item;
        } catch (IOException | RuntimeException failure) {
            if (item != null) {
                try { resolver.delete(item, null, null); } catch (RuntimeException ignored) {}
            }
            return null;
        }
    }

    private void launchSavePicker(File temp, String name, String mime, long bytes, int portId) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) {
            deleteQuietly(temp);
            return;
        }
        if (pendingPicker != null) {
            deleteQuietly(temp);
            fail(portId, "Finish the current save dialog first.");
            return;
        }
        int code = nextPickerCode;
        nextPickerCode = nextPickerCode >= PICKER_MAX ? PICKER_MIN : nextPickerCode + 1;
        PendingSave save = new PendingSave(code, portId, name, mime, temp, bytes);
        pendingPicker = save;
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(mime)
                .putExtra(Intent.EXTRA_TITLE, name);
        try {
            activity.startActivityForResult(intent, code);
        } catch (ActivityNotFoundException | SecurityException unavailable) {
            pendingPicker = null;
            deleteQuietly(temp);
            fail(portId, "No file picker available to save this download.");
        }
    }

    boolean result(int requestCode, int resultCode, Intent data) {
        PendingSave save = pendingPicker;
        if (save == null || requestCode != save.requestCode) return false;
        pendingPicker = null;
        if (resultCode != Activity.RESULT_OK || data == null || data.getData() == null) {
            deleteQuietly(save.tempFile);
            if (save.portId > 0) sendReply(save.portId, "cancelled", save.name, null);
            return true;
        }
        Uri target = data.getData();
        if (!ContentResolver.SCHEME_CONTENT.equals(target.getScheme())) {
            deleteQuietly(save.tempFile);
            fail(save.portId, "Choose a destination from the system picker.");
            return true;
        }
        try {
            io.execute(() -> {
                try (InputStream in = new FileInputStream(save.tempFile);
                     OutputStream out = openWritable(activity.getContentResolver(), target)) {
                    if (out == null) throw new IOException("No output stream");
                    long copied = copyBounded(in, out, DownloadPolicy.MAX_STREAM_BYTES);
                    if (copied < 0) throw new IOException("Oversize");
                    postSaved(save.portId, target, save.name, save.mime, copied);
                } catch (IOException | RuntimeException error) {
                    fail(save.portId, "Could not save file.");
                } finally {
                    deleteQuietly(save.tempFile);
                }
            });
        } catch (RejectedExecutionException shuttingDown) {
            deleteQuietly(save.tempFile);
        }
        return true;
    }

    private static OutputStream openWritable(ContentResolver resolver, Uri target) throws IOException {
        try {
            return resolver.openOutputStream(target, "wt");
        } catch (IllegalArgumentException | UnsupportedOperationException ignored) {
            return resolver.openOutputStream(target, "w");
        }
    }

    private void postSaved(int portId, Uri uri, String name, String mime, long bytes) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) return;
        activity.runOnUiThread(() -> {
            if (portId > 0) sendReply(portId, "ok", name, null);
            if (activity.isFinishing() || activity.isDestroyed()) return;
            dismissDialog();
            String sizeLabel = StorageQuota.formatBytes(Math.max(0L, bytes));
            doneDialog = new AlertDialog.Builder(activity)
                    .setTitle("Download complete")
                    .setMessage(name + " (" + sizeLabel + ")")
                    .setPositiveButton("Open", (d, w) -> openSaved(uri, mime))
                    .setNeutralButton("Share", (d, w) -> shareSaved(uri, mime, name))
                    .setNegativeButton("Done", null)
                    .setOnDismissListener(d -> {
                        if (d == doneDialog) doneDialog = null;
                    })
                    .show();
        });
    }

    private void openSaved(Uri uri, String mime) {
        Intent view = new Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, mime)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try {
            activity.startActivity(view);
        } catch (ActivityNotFoundException | SecurityException missing) {
            toast("No app can open this file.");
        }
    }

    private void shareSaved(Uri uri, String mime, String name) {
        Intent share = new Intent(Intent.ACTION_SEND)
                .setType(mime)
                .putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try {
            activity.startActivity(Intent.createChooser(share, "Share " + name));
        } catch (ActivityNotFoundException | SecurityException missing) {
            toast("No app can share this file.");
        }
    }

    private void fail(int portId, String message) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) return;
        activity.runOnUiThread(() -> {
            if (portId > 0) sendReply(portId, "error", null, message);
            toast(message);
        });
    }

    private void toast(String message) {
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) return;
        activity.runOnUiThread(() -> {
            if (!activity.isFinishing() && !activity.isDestroyed()) {
                Toast.makeText(activity, message, Toast.LENGTH_SHORT).show();
            }
        });
    }

    private void sendReply(int id, String status, String filename, String error) {
        final WebMessagePort target = port;
        final String expectedOrigin = boundOrigin;
        final String pageUrl = activePageUrl;
        final int gen = attachGeneration;
        if (destroyed || target == null || expectedOrigin == null
                || !expectedOrigin.equals(resolveOrigin(pageUrl))) {
            return;
        }
        final String payload;
        try {
            JSONObject reply = new JSONObject().put("id", id).put("status", status);
            if (filename != null) reply.put("filename", filename);
            if (error != null) reply.put("error", error);
            payload = reply.toString();
        } catch (JSONException invalid) {
            return;
        }
        if (activity == null || activity.isFinishing() || activity.isDestroyed()) return;
        activity.runOnUiThread(() -> {
            if (destroyed || target != port || gen != attachGeneration) return;
            String liveOrigin = boundOrigin;
            if (liveOrigin == null || !liveOrigin.equals(expectedOrigin)
                    || !liveOrigin.equals(resolveOrigin(activePageUrl))) {
                return;
            }
            try {
                target.postMessage(new WebMessage(payload));
            } catch (IllegalStateException closed) {
                detach();
            }
        });
    }

    private void abortStream(int id) {
        synchronized (streamsLock) {
            abortStreamLocked(id);
        }
    }

    private void abortStreamLocked(int id) {
        PendingStream stream = streams.remove(id);
        if (stream != null) {
            stream.closeQuietly();
            deleteQuietly(stream.tempFile);
        }
    }

    private void abortAllStreams() {
        synchronized (streamsLock) {
            for (PendingStream stream : streams.values()) {
                stream.closeQuietly();
                deleteQuietly(stream.tempFile);
            }
            streams.clear();
        }
    }

    private void reapStaleStreamsLocked(long nowMs) {
        Iterator<Map.Entry<Integer, PendingStream>> it = streams.entrySet().iterator();
        while (it.hasNext()) {
            PendingStream stream = it.next().getValue();
            if (nowMs - stream.lastActivityMs >= STREAM_IDLE_TTL_MS) {
                it.remove();
                stream.closeQuietly();
                deleteQuietly(stream.tempFile);
            }
        }
    }

    private void sweepOrphanTempFiles(long beforeMs) {
        if (activity == null) return;
        try {
            File dir = new File(activity.getCacheDir(), "id-downloads");
            File[] files = dir.listFiles();
            if (files == null) return;
            for (File file : files) {
                String name = file.getName();
                if (file.isFile() && name.startsWith("dl-") && name.endsWith(".part")
                        && file.lastModified() <= beforeMs) {
                    deleteQuietly(file);
                }
            }
        } catch (RuntimeException ignored) {
            // Best-effort cleanup of orphaned cache files.
        }
    }

    private void dismissDialog() {
        if (doneDialog != null) {
            if (doneDialog.isShowing()) {
                try { doneDialog.dismiss(); } catch (IllegalArgumentException ignored) {}
            }
            doneDialog = null;
        }
    }

    private File createTempFile() throws IOException {
        File dir = new File(activity.getCacheDir(), "id-downloads");
        if (!dir.isDirectory() && !dir.mkdirs()) {
            throw new IOException("Could not create download cache dir");
        }
        return File.createTempFile("dl-", ".part", dir);
    }

    private static void deleteQuietly(File file) {
        if (file != null && file.exists()) {
            // Best-effort cleanup of temp cache files.
            //noinspection ResultOfMethodCallIgnored
            file.delete();
        }
    }

    private static long copyBounded(InputStream in, OutputStream out, long maxBytes) throws IOException {
        byte[] buffer = new byte[16 * 1024];
        long total = 0;
        int n;
        while ((n = in.read(buffer)) != -1) {
            total += n;
            if (total > maxBytes) return -1L;
            out.write(buffer, 0, n);
        }
        return total;
    }

    private static String guessFilename(String url, String contentDisposition, String mime) {
        String raw = URLUtil.guessFileName(url, contentDisposition, mime);
        return DownloadBridgeProtocol.ensureFilenameWithFallback(raw, mime, "download");
    }

    private static String readWebViewCookie(String url) {
        try {
            String raw = CookieManager.getInstance().getCookie(url);
            return raw == null ? "" : raw;
        } catch (RuntimeException missingWebView) {
            return "";
        }
    }
}
