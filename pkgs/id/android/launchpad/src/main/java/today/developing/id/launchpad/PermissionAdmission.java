package today.developing.id.launchpad;

import java.io.IOException;
import java.io.InputStream;
import java.security.MessageDigest;
import java.util.HashSet;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Supplier;

/** Private reader handoff. Only the admission owner can supply a request. */
final class PermissionAdmission {
    interface Owner {
        boolean current(Request request);
        // Subscribe to this exact binding and return its unsubscribe action.
        Runnable onWithdrawal(Request request, Runnable cancel);
    }

    static final class Request {
        final String app, publisher, build, slug, nonce;
        final Owner owner;

        Request(String app, String publisher, String build, String slug, String nonce, Owner owner) {
            if (app == null || !(app.matches("[A-Za-z0-9._-]{1,128}") ||
                    app.matches("content/raw-blake3-256\\.[a-f0-9]{64}")) ||
                    publisher == null || !publisher.matches("[A-Za-z0-9._-]{1,128}") ||
                    !OfflineBundleDiff.isValidDigest(build) || !OfflineAssets.isValidId(slug) ||
                    nonce == null || !nonce.matches("[a-f0-9]{64}") || owner == null) {
                throw new IllegalArgumentException("Invalid reader admission");
            }
            this.app = app;
            this.publisher = publisher;
            this.build = build;
            this.slug = slug;
            this.nonce = nonce;
            this.owner = owner;
        }

        String protocol() { return PermissionSheet.PROTOCOL + "/" + nonce; }
    }

    private static final class Page {
        final String url;
        private boolean started;
        volatile boolean ambiguous;
        volatile String digest;

        Page(String url) { this.url = url; }

        synchronized boolean start(String slug) {
            if (started || slug == null || !OfflineAssets.page(slug).equals(url)) ambiguous = true;
            started = true;
            return !ambiguous;
        }
    }

    private final Consumer<Runnable> ui;
    private final Set<String> used = new HashSet<>();
    private volatile Page page;
    private Session active;

    PermissionAdmission(Consumer<Runnable> ui) { this.ui = ui; }

    void navigate(String url) {
        page = url == null ? null : new Page(url);
        detach();
    }

    // Hash the actual response as WebView reads it off the UI thread. A
    // manifest or reopened file could describe a different installation.
    // Only a single complete response can identify this page's module.
    InputStream module(String path, InputStream content) {
        Page target = page;
        if (target == null) return content;
        if (!target.start(OfflineBundleStore.extractModuleIdFromAssetPath(path))) {
            ui.accept(() -> { if (page == target) detach(); });
            return content;
        }
        return new InputStream() {
            private final MessageDigest hash = OfflineBundleDiff.newSha256();
            private long bytes;
            private boolean done;

            private void complete() {
                if (!done && bytes >= 8 && bytes <= OfflineBundleStore.MAX_MODULE_BYTES)
                    target.digest = OfflineBundleDiff.hex(hash.digest());
                done = true;
            }

            @Override public int read() throws IOException {
                int value = content.read();
                if (value < 0) complete();
                else { hash.update((byte) value); bytes++; }
                return value;
            }

            @Override public int read(byte[] buffer, int start, int length) throws IOException {
                int count = content.read(buffer, start, length);
                if (count < 0) complete();
                else { hash.update(buffer, start, count); bytes += count; }
                return count;
            }

            @Override public int available() throws IOException { return content.available(); }
            @Override public void close() throws IOException { done = true; content.close(); }
        };
    }

    // UI thread only. A delayed cancellation owns its original dialog,
    // even when another session has since opened the same app.
    Session admit(Request request, Supplier<String> currentPage, Function<Session, Runnable> open) {
        Session next = new Session(request, page, currentPage);
        if (!next.valid() || !used.add(request.nonce)) throw new IllegalStateException("Admission unavailable");
        detach();
        active = next;
        try {
            next.unsubscribe = request.owner.onWithdrawal(request, next::close);
            if (next.unsubscribe == null || !next.current()) throw new IllegalStateException("Binding withdrawn");
            next.dismiss = open.apply(next);
            if (next.dismiss == null || !next.current()) throw new IllegalStateException("Binding withdrawn");
            return next;
        } catch (RuntimeException error) {
            next.cancelled = true;
            next.release();
            throw error;
        }
    }

    void detach() {
        if (active != null) active.close();
    }

    final class Session implements AutoCloseable {
        final Request request;
        private final Page target;
        private final Supplier<String> currentPage;
        private volatile boolean cancelled;
        private Runnable unsubscribe, dismiss;

        private Session(Request request, Page target, Supplier<String> currentPage) {
            this.request = request;
            this.target = target;
            this.currentPage = currentPage;
        }

        private boolean valid() {
            try {
                return !cancelled && target != null && target == page && !target.ambiguous &&
                        OfflineAssets.page(request.slug).equals(target.url) &&
                        OfflineBundleDiff.digestsEqual(request.build, target.digest) &&
                        target.url.equals(currentPage.get()) && request.owner.current(request) && !cancelled;
            } catch (RuntimeException unavailable) {
                return false;
            }
        }

        boolean current() {
            if (active != this || cancelled) return false;
            if (valid() && active == this) return true;
            close();
            return false;
        }

        @Override public void close() {
            if (cancelled) return;
            cancelled = true;
            ui.accept(this::release);
        }

        private void release() {
            if (active == this) active = null;
            Runnable closeChannel = dismiss, remove = unsubscribe;
            dismiss = unsubscribe = null;
            try {
                if (closeChannel != null) closeChannel.run();
            } finally {
                if (remove != null) remove.run();
            }
        }
    }
}
