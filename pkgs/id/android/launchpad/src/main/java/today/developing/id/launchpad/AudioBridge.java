package today.developing.id.launchpad;

import android.app.Activity;
import android.net.Uri;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebView;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * Origin-scoped {@code WebMessagePort} audio bridge ({@code id.audio/v1}) connecting
 * hosted or offline Launchpad pages with {@link LaunchpadAudio} and {@link AudioPreferences}.
 */
final class AudioBridge {
    static final String PROTOCOL = "id.audio/v1";

    private final Activity activity;
    private final LaunchpadAudio audio;
    private WebMessagePort port;
    private String boundOrigin;

    AudioBridge(Activity activity, LaunchpadAudio audio) {
        this.activity = activity;
        this.audio = audio;
    }

    void attach(WebView view, String url) {
        if (view == null || audio == null || url == null || port != null) return;
        String targetOrigin = resolveOrigin(url);
        if (targetOrigin == null) return;
        try {
            WebMessagePort[] pair = view.createWebMessageChannel();
            port = pair[0];
            boundOrigin = targetOrigin;
            port.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
                @Override public void onMessage(WebMessagePort sender, WebMessage message) {
                    if (pair[0] != port || message == null) return;
                    handleMessage(message.getData());
                }
            });
            view.postWebMessage(new WebMessage(PROTOCOL, new WebMessagePort[]{pair[1]}),
                    Uri.parse(targetOrigin));
            sendHello();
            sendPrefs(audio.preferences());
        } catch (RuntimeException unsupported) {
            detach();
        }
    }

    private static String resolveOrigin(String url) {
        if (url.startsWith(OfflineAssets.ROOT)) return "https://appassets.androidplatform.net";
        if (HostedLinks.page(url) && !HostedLinks.handoff(url)) return Catalog.ORIGIN;
        return null;
    }

    void detach() {
        WebMessagePort old = port;
        port = null;
        boundOrigin = null;
        if (old != null) {
            try { old.close(); } catch (RuntimeException ignored) {}
        }
    }

    void sendPrefs(AudioPreferences prefs) {
        if (port == null || prefs == null) return;
        try {
            post(new JSONObject().put("type", "setPrefs").put("prefs", prefs.toWebPrefsJson()));
        } catch (JSONException ignored) {}
    }

    private void sendHello() {
        try {
            post(new JSONObject()
                    .put("type", "hello")
                    .put("handlesSfx", true)
                    .put("handlesMusic", true)
                    .put("origin", boundOrigin));
        } catch (JSONException ignored) {}
    }

    private void post(JSONObject payload) {
        WebMessagePort p = port;
        if (p == null) return;
        try {
            p.postMessage(new WebMessage(payload.toString()));
        } catch (IllegalStateException closed) {
            detach();
        }
    }

    private void handleMessage(String raw) {
        if (raw == null || raw.length() > 4096) return;
        try {
            JSONObject msg = new JSONObject(raw);
            String type = msg.optString("type", "");
            switch (type) {
                case "cue" -> audio.playCue(msg.optString("name", "click"), msg.optDouble("gain", 1.0));
                case "tone" -> audio.playTone(
                        msg.optDouble("freq", 440.0),
                        msg.optDouble("duration", 0.12),
                        msg.optString("wave", "triangle"),
                        msg.optDouble("gain", 1.0));
                case "music" -> {
                    String state = msg.optString("state", "");
                    if ("start".equals(state) || "stage".equals(state)) {
                        audio.startMusic(msg.optString("theme", "harbor"), msg.optDouble("intensity", 0.55));
                    } else if ("stop".equals(state)) {
                        audio.stopMusic();
                    }
                }
                case "haptic" -> audio.haptic(msg.optString("style", "light"));
                case "prefs" -> {
                    if (msg.optBoolean("userInitiated", false)) {
                        JSONObject p = msg.optJSONObject("prefs");
                        if (p != null) {
                            AudioPreferences updated = AudioPreferences.decode(p.toString());
                            if (updated != null) {
                                activity.runOnUiThread(() -> audio.updatePreferences(updated));
                            }
                        }
                    }
                }
                default -> {}
            }
        } catch (JSONException ignored) {}
    }
}
