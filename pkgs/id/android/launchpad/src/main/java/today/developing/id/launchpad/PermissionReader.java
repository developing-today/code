package today.developing.id.launchpad;

import java.util.function.BiFunction;
import java.util.function.Consumer;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * One UI-thread control port per authenticated reader. The native owner
 * supplies the verified binding independently of the ticket. Only the
 * single-use nonce comes from the reader. No guest endpoint or authority.
 */
final class PermissionReader implements AutoCloseable {
    private final String app, publisher, build, slug;
    private final PermissionAdmission.Owner owner;
    private final BiFunction<PermissionAdmission.Request, Runnable, PermissionAdmission.Session> admit;
    private final Consumer<PermissionReader> release;
    private PermissionAdmission.Session session;
    private boolean submitted, closed;

    PermissionReader(String app, String publisher, String build, String slug, PermissionAdmission.Owner owner,
            BiFunction<PermissionAdmission.Request, Runnable, PermissionAdmission.Session> admit,
            Consumer<PermissionReader> release) {
        this.app = app;
        this.publisher = publisher;
        this.build = build;
        this.slug = slug;
        this.owner = owner;
        this.admit = admit;
        this.release = release;
    }

    // The only non-ticket message is cancellation. Any second packet,
    // including another ticket, retires this port and its own session.
    void receive(String data) {
        if (closed) return;
        if (submitted || data == null || data.length() > 1024 || "cancel".equals(data)) {
            close();
            return;
        }
        submitted = true;
        try {
            JSONObject ticket = new JSONObject(data);
            PermissionSheet.require(ticket.length() == 5 && app.equals(ticket.opt("app")) &&
                    publisher.equals(ticket.opt("publisher")) && build.equals(ticket.opt("buildSha256")) &&
                    slug.equals(ticket.opt("slug")) && ticket.opt("nonce") instanceof String);
            PermissionAdmission.Request request = new PermissionAdmission.Request(
                    app, publisher, build, slug, (String) ticket.get("nonce"), owner);
            PermissionAdmission.Session opened = admit.apply(request, this::close);
            if (closed) opened.close();
            else session = opened;
        } catch (JSONException | RuntimeException unavailable) {
            close();
        }
    }

    @Override public void close() {
        if (closed) return;
        closed = true;
        try {
            if (session != null) session.close();
        } finally {
            release.accept(this);
        }
    }
}
