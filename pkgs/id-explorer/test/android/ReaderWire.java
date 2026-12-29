package today.developing.id.launchpad;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import org.json.JSONArray;
import org.json.JSONObject;

/** Fleet test process only. Read the JS reader's real ticket, byte stream and request. */
public final class ReaderWire implements PermissionAdmission.Owner {
    private PermissionAdmission.Request request;
    private Runnable withdrawal;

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
        try (InputStream stream = permissions.module(OfflineAssets.modulePath("arcade"),
                new ByteArrayInputStream(wasm))) {
            if (stream.readAllBytes().length != wasm.length) throw new AssertionError();
        }
        boolean[] closed = {false};
        PermissionReader reader = new PermissionReader(input.getString("app"), input.getString("publisher"),
                input.getString("build"), "arcade", this, (candidate, released) -> {
                    request = candidate;
                    return permissions.admit(candidate, () -> page, ignored -> released);
                }, ignored -> closed[0] = true);
        reader.receive(input.getString("ticket"));
        if (closed[0] || withdrawal == null || !request.protocol().equals(input.getString("marker")))
            throw new AssertionError();
        long now = System.currentTimeMillis();
        PermissionSheet sheet = new PermissionSheet(input.getString("wire"), request.app,
                request.publisher, request.build, now);
        if (sheet.asks.size() != 1 || sheet.asks.get(0).currency == null) throw new AssertionError();
        String cap = input.getString("cap");
        JSONObject choice = sheet.asks.get(0).answer("once", "", "", now, cap, cap);
        withdrawal.run();
        if (!closed[0] || withdrawal != null) throw new AssertionError();
        return new JSONObject().put("id", sheet.id).put("choices", new JSONArray().put(choice));
    }

    public static void main(String[] args) throws Exception {
        JSONObject input = new JSONObject(new String(System.in.readAllBytes(), StandardCharsets.UTF_8));
        System.out.println(new ReaderWire().run(input));
    }
}
