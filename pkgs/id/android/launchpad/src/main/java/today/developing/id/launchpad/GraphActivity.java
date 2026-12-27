package today.developing.id.launchpad;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Build;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputFilter;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import org.json.JSONArray;
import org.json.JSONObject;

import today.developing.id.launchpad.LaunchGraph.Edge;
import today.developing.id.launchpad.LaunchGraph.Node;

/** Native graph navigation. Public reads never carry account or browser state. */
public final class GraphActivity extends Activity {
    private static final int BG = 0xff101922, PANEL = 0xff1b2936, INK = 0xfff2f6fa;
    private static final int MUTED = 0xffaec2d4, MINT = 0xff70e1c2, BLUE = 0xff99caff;
    static final String SHARED = "publicGraphKey";
    private static final int PAGE = 24;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final ArrayDeque<Bundle> history = new ArrayDeque<>();
    private LaunchGraph graph;
    private AccountBadge badge;
    private Node focus;
    private LinearLayout body;
    private EditText search;
    private ScrollView scroll;
    private int limit = PAGE;
    private volatile int ticket;
    private boolean returningFromDiscussion;
    private boolean fetching, failed, retryOlder;
    private String catalogNote = "";

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout page = column();
        page.setBackgroundColor(BG);
        page.setFocusableInTouchMode(true);
        page.requestFocus();
        page.setPadding(dp(14), dp(10), dp(14), 0);
        Edges.apply(page);
        LinearLayout bar = row();
        bar.addView(button("Back", this::back));
        TextView title = label("Graph", 17, INK);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setGravity(Gravity.CENTER);
        bar.addView(title, slot());
        bar.addView(button("Home", () -> {
            if (graph == null) return;
            history.clear();
            show(graph.nodes.get(LaunchGraph.ROOT));
        }));
        Button account = button("Sign in", () -> HostedActivity.open(this, HostedActivity.ACCOUNT));
        account.setTextColor(MINT);
        account.setTextSize(13);
        bar.addView(account);
        for (int i = 0; i < bar.getChildCount(); i++) {
            View item = bar.getChildAt(i);
            if (item instanceof Button) {
                ((Button) item).setMinWidth(dp(56));
                item.setMinimumWidth(dp(56));
            }
        }
        badge = new AccountBadge(this, account, null);
        page.addView(bar);
        search = new EditText(this);
        search.setHint("Find an app, ID or #room");
        search.setHintTextColor(MUTED);
        search.setTextColor(INK);
        search.setSingleLine();
        search.setFilters(new InputFilter[]{new InputFilter.LengthFilter(128)});
        search.setEnabled(false);
        search.setSaveEnabled(false);
        search.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            public void onTextChanged(CharSequence s, int start, int before, int count) {}
            public void afterTextChanged(Editable value) {
                limit = PAGE;
                render(true);
            }
        });
        page.addView(search);
        body = column();
        scroll = new ScrollView(this);
        scroll.addView(body);
        page.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));
        setContentView(page);
        if (Build.VERSION.SDK_INT >= 33)
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        body.addView(label("Opening graph…", 16, MUTED));
        LaunchGraph retained = (LaunchGraph) getLastNonConfigurationInstance();
        if (retained != null) {
            ready(retained, state);
            return;
        }
        io.execute(() -> {
            JSONObject data = null;
            try {
                data = Catalog.cached(this);
                if (data == null) data = Catalog.refresh(this);
            } catch (Exception unavailable) {
                // Public rooms remain useful without the release directory.
            }
            JSONArray listings = data == null ? null : data.optJSONArray("listings");
            LaunchGraph model = new LaunchGraph(listings != null ? listings : new JSONArray());
            runOnUiThread(() -> {
                if (isDestroyed()) return;
                if (listings == null) catalogNote = "Open Launchpad to refresh the app directory.";
                ready(model, state);
            });
        });
    }

    private void ready(LaunchGraph model, Bundle state) {
        graph = model;
        String key = getIntent().getStringExtra(SHARED);
        if (key == null) key = "listing:" + getIntent().getStringExtra("listingId");
        if (state != null) {
            key = state.getString("focus", key);
            for (int i = 0; i < state.getInt("depth"); i++) {
                Bundle step = state.getBundle("step" + i);
                if (step != null && model.destination(step.getString("focus")) != null)
                    history.addLast(step);
            }
        }
        search.setEnabled(true);
        Node target = model.destination(key);
        restore(target != null ? target : model.nodes.get(LaunchGraph.ROOT), state);
    }

    @Override public Object onRetainNonConfigurationInstance() { return graph; }

    // Long directories and search results must return to the selected row.
    // Keep only navigation state here, never discussion or collection data.
    private Bundle position() {
        Bundle step = new Bundle();
        step.putString("focus", focus.key);
        step.putString("query", search.getText().toString());
        step.putInt("limit", limit);
        step.putInt("scroll", scroll.getScrollY());
        return step;
    }

    private void restore(Node node, Bundle step) {
        show(node);
        if (step == null) return;
        String query = step.getString("query", "");
        if (!query.isEmpty()) search.setText(query);
        limit = step.getInt("limit", PAGE);
        if (limit != PAGE) render(false);
        int request = ticket;
        scroll.post(() -> {
            if (request == ticket) scroll.scrollTo(0, step.getInt("scroll"));
        });
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        if (focus != null) {
            state.putAll(position());
            state.putInt("depth", history.size());
            int index = 0;
            for (Bundle step : history) state.putBundle("step" + index++, step);
        }
        super.onSaveInstanceState(state);
    }

    @Override protected void onResume() {
        super.onResume();
        NativeAppearance.apply(this);
        badge.resume();
        if (returningFromDiscussion && focus != null) {
            returningFromDiscussion = false;
            load(focus, false);
        }
    }

    @Override protected void onPause() {
        badge.pause();
        super.onPause();
    }

    @Override protected void onDestroy() {
        badge.close();
        ++ticket;
        io.shutdownNow();
        super.onDestroy();
    }

    @SuppressWarnings("deprecation")
    @Override public void onBackPressed() { back(); }

    private void back() {
        if (search.length() > 0) {
            search.setText("");
            hideKeyboard();
        } else if (history.isEmpty()) {
            finish();
        } else {
            Bundle step = history.pop();
            restore(graph.nodes.get(step.getString("focus")), step);
        }
    }

    private void navigate(Node n) {
        if (focus != n) {
            if (history.size() == 100) history.removeLast();
            history.push(position());
        }
        show(n);
    }

    private void hideKeyboard() {
        search.clearFocus();
        InputMethodManager keyboard = getSystemService(InputMethodManager.class);
        if (keyboard != null) keyboard.hideSoftInputFromWindow(search.getWindowToken(), 0);
    }

    private void show(Node n) {
        ++ticket;
        focus = n;
        fetching = failed = false;
        limit = PAGE;
        if (search.length() > 0) search.setText("");
        hideKeyboard();
        if (!n.request.isEmpty() && !n.loaded) load(n, false);
        else render(true);
        scroll.scrollTo(0, 0);
    }

    private void load(Node n, boolean older) {
        String path = n.request + (older ? "&before=" + n.cursor : "");
        boolean pack = n.key.startsWith("pack:");
        int request = ++ticket;
        fetching = true;
        retryOlder = older;
        failed = false;
        render(false);
        io.execute(() -> {
            try {
                if (request != ticket) return;
                byte[] bytes = read(path, pack ? (8 << 20) + 32 : 2 << 20);
                JSONObject page = pack ? LaunchGraph.readPack(bytes) :
                        new JSONObject(new String(bytes, StandardCharsets.UTF_8));
                runOnUiThread(() -> {
                    if (ticket != request) return;
                    try {
                        if (pack) graph.addPack(n, page);
                        else graph.addPage(n, page, older);
                        if (older) limit += 25;
                    } catch (Exception malformed) {
                        failed = true;
                    }
                    fetching = false;
                    render(false);
                });
            } catch (Exception unavailable) {
                runOnUiThread(() -> {
                    if (ticket != request) return;
                    fetching = false;
                    failed = true;
                    render(false);
                });
            }
        });
    }

    private static byte[] read(String path, int max) throws IOException {
        HttpURLConnection connection = (HttpURLConnection) new URL(Catalog.ORIGIN + path).openConnection();
        connection.setUseCaches(false);
        connection.setInstanceFollowRedirects(false);
        connection.setConnectTimeout(6000);
        connection.setReadTimeout(10000);
        try {
            if (connection.getResponseCode() != 200) throw new IOException("Unavailable");
            try (InputStream input = connection.getInputStream()) {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                byte[] buffer = new byte[8192];
                int count;
                while ((count = input.read(buffer)) != -1) {
                    if (Thread.currentThread().isInterrupted() || out.size() + count > max)
                        throw new IOException("Read cancelled");
                    out.write(buffer, 0, count);
                }
                return out.toByteArray();
            }
        } finally {
            connection.disconnect();
        }
    }

    private void render(boolean reset) {
        if (focus == null) return;
        String query = search.getText().toString().trim();
        boolean searching = !query.isEmpty();
        body.removeAllViews();
        Node current = focus;
        List<Edge> links = searching ? graph.search(query) : new ArrayList<>(current.links.values());
        if (!searching) {
            TextView title = label(current.title, 24, INK);
            title.setTypeface(Typeface.DEFAULT_BOLD);
            title.setTextIsSelectable(true);
            body.addView(title);
            if (!current.detail.isEmpty()) {
                TextView detail = label(current.detail, 15, MUTED);
                detail.setTextIsSelectable(true);
                body.addView(detail);
            }
            if (current.key.equals(LaunchGraph.ROOT) && !catalogNote.isEmpty())
                body.addView(label(catalogNote, 15, MUTED));
            boolean listing = !current.listing.isEmpty();
            if (listing || !current.path.isEmpty()) {
                if (current.launchable != null) {
                    Catalog.LaunchOptions options = LaunchpadActivity.options(this, current.launchable, null);
                    LinearLayout play = row();
                    Button launch = button(options.primaryLabel, () -> openHosted(current, options.primaryUrl));
                    launch.setBackground(card(MINT));
                    launch.setTextColor(BG);
                    play.addView(launch, slot());
                    if (options.offlineId != null) {
                        play.addView(button("Offline", () -> PlayerActivity.open(this, options.offlineId)), slot());
                    }
                    body.addView(play);
                    if (options.offlineId != null) body.addView(label(options.hint, 13, MUTED));
                }
                LinearLayout actions = row();
                String link = listing ? Catalog.listingUrl(current.listing) : Catalog.ORIGIN + current.path;
                boolean inPack = current.key.startsWith("pack:") && current.request.isEmpty();
                actions.addView(button(listing ? "View listing" : inPack ? "Open collection" : "Open in app",
                        () -> {
                            if (listing) startActivity(new Intent(this, LaunchpadActivity.class)
                                    .putExtra("listingId", current.listing));
                            else openHosted(current, link);
                        }), slot());
                actions.addView(button(inPack ? "Share collection" : "Share", () -> share(link)), slot());
                body.addView(actions);
            }
            if (fetching || failed) {
                TextView status = label(fetching ? "Loading public data…" : "Could not load public data.", 15, MUTED);
                status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
                body.addView(status);
                if (failed) body.addView(button("Retry", () -> load(current, retryOlder)));
            } else if (!current.request.isEmpty() && !current.key.startsWith("pack:")) {
                LinearLayout actions = row();
                actions.addView(button("Refresh", () -> load(current, false)), slot());
                if (current.cursor > 0) actions.addView(button("Older", () -> load(current, true)), slot());
                body.addView(actions);
            }
        }
        int start = 0;
        String heading = searching ? "Results" : "Connections";
        body.addView(label(heading + "  ·  " + links.size(), 14, MINT));
        int previousNodeId = View.NO_ID;
        if (!searching && links.size() >= 2) {
            start = Math.min(links.size(), 4);
            MapCard map = new MapCard(current, links.subList(0, start));
            body.addView(map);
            previousNodeId = map.lastNodeId();
        }
        for (int i = start; i < Math.min(links.size(), limit); ++i) {
            Button target = edgeButton(links.get(i), previousNodeId);
            body.addView(target);
            previousNodeId = target.getId();
        }
        if (links.size() > limit) body.addView(button("Show more", () -> {
            limit += PAGE;
            render(false);
        }));
        if (links.isEmpty() && !fetching && !failed)
            body.addView(label(searching ? "No loaded matches. Try a shorter query." : "No connections yet.", 15, MUTED));
        NativeAppearance.applyRow(this, body);
        if (reset) scroll.scrollTo(0, 0);
    }

    private void share(String link) {
        startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain")
                .putExtra(Intent.EXTRA_TEXT, link), "Share public link"));
    }

    private void openHosted(Node current, String link) {
        if (!HostedActivity.open(this, link)) {
            Toast.makeText(this, "This link cannot open in Launchpad.", Toast.LENGTH_SHORT).show();
            return;
        }
        returningFromDiscussion = current.key.startsWith("post:") ||
                (current.key.startsWith("room:") && !current.key.equals("room:connections"));
    }

    // The diagram uses real buttons. Touch, TalkBack and keyboard traversal
    // all reach the same labelled destinations without a second set of controls.
    private final class MapCard extends LinearLayout {
        private final Paint lines = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final List<View> targets = new ArrayList<>();
        private final TextView center;

        MapCard(Node current, List<Edge> edges) {
            super(GraphActivity.this);
            setOrientation(VERTICAL);
            lines.setStrokeWidth(dp(2));
            center = label(current.kind, 14, MINT);
            center.setGravity(Gravity.CENTER);
            center.setTypeface(Typeface.DEFAULT_BOLD);
            center.setBackground(card(0xff263849));
            center.setMinHeight(dp(40));
            for (int i = 0; i < edges.size(); i += 2) {
                LinearLayout pair = row();
                for (int j = i; j < Math.min(i + 2, edges.size()); ++j) {
                    Button target = edgeButton(edges.get(j), lastNodeId());
                    pair.addView(target, slot());
                    targets.add(target);
                }
                addView(pair);
                if (i == 0) {
                    LayoutParams params = new LayoutParams(-2, -2);
                    params.gravity = Gravity.CENTER_HORIZONTAL;
                    params.setMargins(0, dp(18), 0, dp(18));
                    addView(center, params);
                }
            }
        }

        int lastNodeId() {
            return targets.isEmpty() ? View.NO_ID : targets.get(targets.size() - 1).getId();
        }

        @Override protected void dispatchDraw(Canvas canvas) {
            lines.setColor(NativeAppearance.link(GraphActivity.this));
            float x = getWidth() / 2f, y = (center.getTop() + center.getBottom()) / 2f;
            Rect bounds = new Rect();
            for (View target : targets) {
                target.getDrawingRect(bounds);
                offsetDescendantRectToMyCoords(target, bounds);
                canvas.drawLine(x, y, bounds.exactCenterX(), bounds.exactCenterY(), lines);
            }
            super.dispatchDraw(canvas);
        }
    }

    private Button edgeButton(Edge edge, int previousNodeId) {
        Node target = edge.target;
        String title = target.key.startsWith("post:") && !target.detail.isEmpty() ? target.detail : target.title;
        if (title.length() > 180) title = title.substring(0, 180) + "…";
        Button b = button(edge.label + "\n" + title, () -> navigate(graph.resolve(target)));
        b.setTextColor(INK);
        b.setBackground(card(PANEL));
        b.setMinHeight(dp(68));
        b.setMaxLines(3);
        b.setEllipsize(TextUtils.TruncateAt.END);
        b.setId(View.generateViewId());
        if (previousNodeId != View.NO_ID) b.setAccessibilityTraversalAfter(previousNodeId);
        b.setContentDescription(edge.accessibilityLabel(title));
        return b;
    }

    private int dp(int units) { return Math.round(units * getResources().getDisplayMetrics().density); }

    private LinearLayout column() {
        LinearLayout view = new LinearLayout(this);
        view.setOrientation(LinearLayout.VERTICAL);
        return view;
    }

    private LinearLayout row() {
        LinearLayout view = new LinearLayout(this);
        view.setGravity(Gravity.CENTER_VERTICAL);
        return view;
    }

    private LinearLayout.LayoutParams slot() {
        LinearLayout.LayoutParams params = new LinearLayout.LayoutParams(0, -2, 1);
        params.setMargins(dp(2), dp(3), dp(2), dp(3));
        return params;
    }

    private GradientDrawable card(int color) {
        GradientDrawable background = new GradientDrawable();
        background.setColor(color);
        background.setCornerRadius(dp(14));
        return background;
    }

    private TextView label(String text, int size, int color) {
        TextView label = new TextView(this);
        label.setText(text);
        label.setTextSize(size);
        label.setTextColor(color);
        label.setPadding(dp(10), dp(8), dp(10), dp(8));
        return label;
    }

    private Button button(String text, Runnable action) {
        Button b = new Button(this);
        b.setText(text);
        b.setAllCaps(false);
        b.setBackground(card(0xff263849));
        b.setTextColor(BLUE);
        b.setTextSize(15);
        b.setMinHeight(dp(48));
        b.setPadding(dp(10), dp(10), dp(10), dp(10));
        b.setOnClickListener(view -> action.run());
        return b;
    }
}
