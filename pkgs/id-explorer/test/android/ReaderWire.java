package today.developing.id.launchpad;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import org.json.JSONArray;
import org.json.JSONObject;

/** Fleet test process only. Read the JS reader's real ticket, byte stream and request. */
public final class ReaderWire implements PermissionAdmission.Owner {
    private final PermissionAdmission.Request request;
    private Runnable withdrawal;

    private ReaderWire(JSONObject ticket) {
        request = new PermissionAdmission.Request(ticket.getString("app"), ticket.getString("publisher"),
                ticket.getString("buildSha256"), ticket.getString("slug"), ticket.getString("nonce"), this);
    }

    @Override public boolean current(PermissionAdmission.Request candidate) {
        return candidate == request;
    }

    @Override public Runnable onWithdrawal(PermissionAdmission.Request candidate, Runnable cancel) {
        if (!current(candidate)) throw new AssertionError();
        withdrawal = cancel;
        return () -> withdrawal = null;
    }

    private JSONObject run(JSONObject input) throws Exception {
        PermissionAdmission permissions = new PermissionAdmission(Runnable::run);
        String page = input.getString("page");
        permissions.navigate(page);
        byte[] wasm = Base64.getDecoder().decode(input.getString("wasm"));
        try (InputStream stream = permissions.module(OfflineAssets.modulePath(request.slug),
                new ByteArrayInputStream(wasm))) {
            if (stream.readAllBytes().length != wasm.length) throw new AssertionError();
        }
        PermissionAdmission.Session session = permissions.admit(request, () -> page, ignored -> () -> {});
        if (!session.current() || !request.protocol().equals(input.getString("marker"))) throw new AssertionError();
        long now = System.currentTimeMillis();
        PermissionSheet sheet = new PermissionSheet(input.getString("wire"), request.app,
                request.publisher, request.build, now);
        if (sheet.asks.size() != 1 || sheet.asks.get(0).currency == null) throw new AssertionError();
        String cap = input.getString("cap");
        JSONObject choice = sheet.asks.get(0).answer("once", "", "", now, cap, cap);
        withdrawal.run();
        if (session.current() || withdrawal != null) throw new AssertionError();
        return new JSONObject().put("id", sheet.id).put("choices", new JSONArray().put(choice));
    }

    public static void main(String[] args) throws Exception {
        JSONObject input = new JSONObject(new String(System.in.readAllBytes(), StandardCharsets.UTF_8));
        System.out.println(new ReaderWire(input.getJSONObject("ticket")).run(input));
    }
}
