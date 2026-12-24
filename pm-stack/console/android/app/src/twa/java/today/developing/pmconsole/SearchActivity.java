package today.developing.pmconsole;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Unified search: one box over Atlas (live), the Atlas Ledger, the Drive
 * patch exchange and GitHub, answered by the search door (pm-search-door).
 *
 * <p>The app holds no fleet credentials: it calls the door with the
 * low-value caller token baked in at build time (the {@code
 * search_app_token} string, which arrives from the build environment),
 * and the Worker fans out to the sources with its own credentials.
 * Results render grouped by source, with each group's note — including
 * the Atlas snapshot date — shown under the source label: freshness is
 * part of the result, not a footnote.
 *
 * <p>Search was a standalone app ({@code today.developing.pm}, #30595)
 * until the owner ruled on 2026-12-24 that it belongs in this app
 * (#30919). The standalone is superseded; the door is unchanged. This
 * screen is the standalone's, carried over as it was — same request,
 * same rendering — in this app's language and idiom.
 */
public class SearchActivity extends Activity {

    private EditText queryField;
    private ProgressBar progress;
    private TextView statusLine;
    private LinearLayout resultsBox;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(dp(16), dp(16), dp(16), dp(16));

        TextView title = new TextView(this);
        title.setText(R.string.search_title);
        title.setTextSize(22f);
        title.setTypeface(title.getTypeface(), Typeface.BOLD);
        root.addView(title);

        TextView subtitle = new TextView(this);
        subtitle.setText(R.string.search_subtitle);
        subtitle.setTextSize(13f);
        subtitle.setPadding(0, dp(2), 0, dp(10));
        root.addView(subtitle);

        queryField = new EditText(this);
        queryField.setHint(R.string.search_hint);
        queryField.setImeOptions(EditorInfo.IME_ACTION_SEARCH);
        queryField.setSingleLine(true);
        queryField.setOnEditorActionListener(
                (view, actionId, event) -> {
                    if (actionId == EditorInfo.IME_ACTION_SEARCH) {
                        runSearch();
                        return true;
                    }
                    return false;
                });
        root.addView(queryField);

        Button button = new Button(this);
        button.setText(R.string.search_button);
        button.setOnClickListener(view -> runSearch());
        root.addView(button);

        progress = new ProgressBar(this);
        progress.setVisibility(View.GONE);
        LinearLayout.LayoutParams progressParams =
                new LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        progressParams.gravity = Gravity.CENTER_HORIZONTAL;
        progress.setLayoutParams(progressParams);
        root.addView(progress);

        statusLine = new TextView(this);
        statusLine.setTextSize(13f);
        statusLine.setPadding(0, dp(6), 0, dp(6));
        root.addView(statusLine);

        resultsBox = new LinearLayout(this);
        resultsBox.setOrientation(LinearLayout.VERTICAL);
        ScrollView scroll = new ScrollView(this);
        scroll.addView(resultsBox);
        root.addView(
                scroll,
                new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));

        setContentView(root);
    }

    private int dp(int value) {
        return (int) (value * getResources().getDisplayMetrics().density);
    }

    private void runSearch() {
        String query = queryField.getText().toString().trim();
        if (query.isEmpty()) {
            statusLine.setText(R.string.search_empty);
            return;
        }
        progress.setVisibility(View.VISIBLE);
        statusLine.setText(R.string.search_searching);
        resultsBox.removeAllViews();

        new Thread(
                        () -> {
                            JSONObject outcome = null;
                            Exception failure = null;
                            try {
                                outcome = fetchSearch(query);
                            } catch (Exception e) {
                                failure = e;
                            }
                            final JSONObject result = outcome;
                            final Exception error = failure;
                            runOnUiThread(
                                    () -> {
                                        progress.setVisibility(View.GONE);
                                        if (error != null) {
                                            statusLine.setText(
                                                    getString(R.string.search_failed, error.getMessage()));
                                        } else {
                                            render(result);
                                        }
                                    });
                        },
                        "pm-search")
                .start();
    }

    private JSONObject fetchSearch(String query) throws Exception {
        String backend = getString(R.string.search_backend_url);
        while (backend.endsWith("/")) {
            backend = backend.substring(0, backend.length() - 1);
        }
        URL url = new URL(backend + "/search");
        HttpURLConnection conn = (HttpURLConnection) url.openConnection();
        conn.setRequestMethod("POST");
        conn.setConnectTimeout(15_000);
        // 60 s: the door answers in seconds warm, but a first-ever cold
        // snapshot build on the Drive source can take ~30 s (#30686).
        conn.setReadTimeout(60_000);
        conn.setDoOutput(true);
        conn.setRequestProperty("Content-Type", "application/json");
        conn.setRequestProperty("Authorization", "Bearer " + getString(R.string.search_app_token));
        String payload = new JSONObject().put("query", query).put("perSource", 8).toString();
        try (OutputStream out = conn.getOutputStream()) {
            out.write(payload.getBytes(StandardCharsets.UTF_8));
        }
        int code = conn.getResponseCode();
        InputStream stream = code >= 200 && code < 300 ? conn.getInputStream() : conn.getErrorStream();
        String body = stream == null ? "" : new String(readAll(stream), StandardCharsets.UTF_8);
        if (code < 200 || code >= 300) {
            throw new IllegalStateException(
                    "backend answered " + code + ": " + body.substring(0, Math.min(160, body.length())));
        }
        return new JSONObject(body);
    }

    private static byte[] readAll(InputStream stream) throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buffer = new byte[8192];
        int read;
        while ((read = stream.read(buffer)) != -1) {
            out.write(buffer, 0, read);
        }
        return out.toByteArray();
    }

    private void render(JSONObject response) {
        JSONArray groups = response.optJSONArray("groups");
        if (groups == null) {
            groups = new JSONArray();
        }
        int total = 0;
        for (int i = 0; i < groups.length(); i++) {
            JSONObject group = groups.optJSONObject(i);
            if (group == null) {
                continue;
            }
            JSONArray results = group.optJSONArray("results");
            if (results == null) {
                results = new JSONArray();
            }
            total += results.length();
            addGroup(group, results);
        }
        statusLine.setText(
                total == 0
                        ? getString(R.string.search_no_results)
                        : getString(R.string.search_results, total, groups.length()));
    }

    private void addGroup(JSONObject group, JSONArray results) {
        String label = group.optString("label", group.optString("source", "Source"));
        String status = group.optString("status", "ok");
        TextView header = new TextView(this);
        if ("ok".equals(status)) {
            header.setText(label);
        } else if ("not_wired".equals(status)) {
            header.setText(getString(R.string.search_not_wired, label));
        } else {
            header.setText(getString(R.string.search_unavailable, label));
        }
        header.setTextSize(17f);
        header.setTypeface(header.getTypeface(), Typeface.BOLD);
        header.setPadding(0, dp(14), 0, dp(2));
        resultsBox.addView(header);

        String note = group.optString("note", "");
        if (!note.isEmpty()) {
            TextView noteView = new TextView(this);
            noteView.setText(note);
            noteView.setTextSize(12f);
            noteView.setPadding(0, 0, 0, dp(4));
            resultsBox.addView(noteView);
        }

        if ("ok".equals(status) && results.length() == 0) {
            TextView none = new TextView(this);
            none.setText(R.string.search_no_matches);
            none.setTextSize(13f);
            resultsBox.addView(none);
        }

        for (int j = 0; j < results.length(); j++) {
            JSONObject item = results.optJSONObject(j);
            if (item != null) {
                resultsBox.addView(resultView(item));
            }
        }
    }

    private View resultView(JSONObject item) {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(0, dp(6), 0, dp(6));
        box.setClickable(true);

        String titleText = item.optString("title", getString(R.string.search_untitled));
        Double score =
                item.has("score") && !item.isNull("score") ? item.optDouble("score") : null;
        TextView title = new TextView(this);
        title.setText(score != null ? titleText + "  ·  " + String.format("%.2f", score) : titleText);
        title.setTextSize(15f);
        title.setTypeface(title.getTypeface(), Typeface.BOLD);
        box.addView(title);

        String snippet = item.optString("snippet", "");
        if (!snippet.isEmpty()) {
            TextView snippetView = new TextView(this);
            snippetView.setText(snippet);
            snippetView.setTextSize(13f);
            box.addView(snippetView);
        }

        String updated = item.optString("updatedAt", "");
        if (!updated.isEmpty()) {
            TextView updatedView = new TextView(this);
            updatedView.setText(updated);
            updatedView.setTextSize(11f);
            box.addView(updatedView);
        }

        String url = item.has("url") && !item.isNull("url") ? item.optString("url") : "";
        String fullText = item.optString("text", "");
        box.setOnClickListener(
                view -> {
                    if (!url.isEmpty()) {
                        startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
                    } else if (!fullText.isEmpty()) {
                        showFullText(titleText, fullText);
                    }
                });
        return box;
    }

    private void showFullText(String title, String fullText) {
        TextView body = new TextView(this);
        body.setText(fullText);
        body.setTextSize(13f);
        body.setPadding(dp(16), dp(8), dp(16), dp(8));
        ScrollView scroll = new ScrollView(this);
        scroll.addView(body);
        new AlertDialog.Builder(this)
                .setTitle(title)
                .setView(scroll)
                .setPositiveButton(R.string.search_close, null)
                .show();
    }
}
