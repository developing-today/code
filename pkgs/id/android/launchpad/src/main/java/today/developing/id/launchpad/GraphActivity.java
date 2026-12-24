package today.developing.id.launchpad;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.hardware.SensorManager;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.text.Editable;
import android.text.InputFilter;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.view.Display;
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
    private Object backCallback;
    private String catalogNote = "";
    private TiltSensor tilt;
    private Button tiltToggle;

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
        // #21844: hands-light navigation. Off until the user turns it on; a
        // flick moves focus like Tab and Shift+Tab, so the same step also
        // works from a keyboard, and Enter or a tap opens the focused item.
        tiltToggle = button("Tilt", this::toggleTilt);
        bar.addView(tiltToggle);
        tilt = new TiltSensor(new GyroscopeSource(getSystemService(SensorManager.class)));
        tilt.addListener(new TiltNavigation(TiltNavigation.DEFAULT_TRIGGER_RAD_S,
                TiltNavigation.DEFAULT_NEUTRAL_RAD_S, TiltNavigation.DEFAULT_MAX_GAP_US,
                this::screenRotationDegrees, this::tiltStep));
        showTiltState();
        Button account = button("Sign in", () -> badge.openAccount());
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
        badge = new AccountBadge(this, account);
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
        backCallback = ViewerControls.registerBackCallback(this, this::back);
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
        if (key == null) {
            String listingId = getIntent().getStringExtra("listingId");
            if (listingId != null && !listingId.isEmpty()) key = "listing:" + listingId;
        }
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
        // Stop on background; a resumed graph starts with tilt off again.
        if (tilt != null) tilt.stop();
        showTiltState();
        badge.pause();
        super.onPause();
    }

    @Override protected void onDestroy() {
        ViewerControls.unregisterBackCallback(this, backCallback);
        backCallback = null;
        if (badge != null) badge.close();
        ++ticket;
        io.shutdownNow();
        super.onDestroy();
    }

    // Fallback for API 26-32 (API 33+ dispatches via OnBackInvokedCallback with manifest opt-in).
    // androidx.activity is not a dependency, so API 33+ uses OnBackInvokedCallback directly.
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
            Node previous = graph == null ? null : graph.nodes.get(step.getString("focus"));
            if (previous != null) restore(previous, step);
            else finish();
        }
    }

    private void toggleTilt() {
        if (tilt.isActive()) {
            tilt.stop();
        } else {
            TiltSensor.Activation result = tilt.activate(SystemClock.elapsedRealtimeNanos());
            if (result == TiltSensor.Activation.UNAVAILABLE) {
                Toast.makeText(this, "This device has no gyroscope.", Toast.LENGTH_SHORT).show();
            } else if (result == TiltSensor.Activation.REFUSED) {
                Toast.makeText(this, "The motion sensor could not be started.", Toast.LENGTH_SHORT).show();
            }
        }
        showTiltState();
    }

    private void showTiltState() {
        if (tiltToggle == null) return;
        boolean on = tilt != null && tilt.isActive();
        tiltToggle.setText(on ? "Tilt on" : "Tilt");
        tiltToggle.setTextColor(on ? MINT : BLUE);
        tiltToggle.setContentDescription(on
                ? "Tilt navigation on. Flick right or left to move focus."
                : "Tilt navigation off");
    }

    private int screenRotationDegrees() {
        Display display = Build.VERSION.SDK_INT >= 30 ? getDisplay() : null;
        @SuppressWarnings("deprecation")
        int rotation = display != null ? display.getRotation()
                : getWindowManager().getDefaultDisplay().getRotation();
        return TiltNavigation.degreesForSurfaceRotation(rotation);
    }

    /** One tilt step: the focus move Tab (right) or Shift+Tab (left) makes. */
    private void tiltStep(TiltNavigation.Action action) {
        View from = getCurrentFocus();
        if (from == null) from = body;
        if (from.isInTouchMode()) {
            // Leave touch mode so the buttons become focus targets.
            from.requestFocusFromTouch();
        }
        View next = from.focusSearch(TiltNavigation.focusDirection(action));
        if (next != null) next.requestFocus();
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
        if (n == null) return;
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
        java.io.File cacheDir = getCacheDir();
        io.execute(() -> {
            try {
                if (request != ticket) return;
                byte[] bytes = read(path, pack ? (8 << 20) + 32 : 2 << 20);
                JSONObject page = pack ? LaunchGraph.readPack(bytes) :
                        new JSONObject(new String(bytes, StandardCharsets.UTF_8));
                if (!pack && !older) LaunchGraph.savePageCache(cacheDir, n.key, page);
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
                JSONObject cached = (!pack && !older) ? LaunchGraph.loadPageCache(cacheDir, n.key) : null;
                runOnUiThread(() -> {
                    if (ticket != request) return;
                    if (cached != null) {
                        try {
                            graph.addPage(n, cached, false);
                            failed = false;
                        } catch (Exception malformed) {
                            failed = true;
                        }
                    } else {
                        failed = true;
                    }
                    fetching = false;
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
        if (link == null || link.isEmpty()) return;
        try {
            startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain")
                    .putExtra(Intent.EXTRA_TEXT, link), "Share public link"));
        } catch (android.content.ActivityNotFoundException | SecurityException unavailable) {
            Toast.makeText(this, "No app could share this link.", Toast.LENGTH_SHORT).show();
        }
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
        private final Button zoomLabel;
        private final LinearLayout canvasBox;
        private final android.view.ScaleGestureDetector scaler;
        private float scale = 1.0f, panX = 0f, panY = 0f, lastX = 0f, lastY = 0f;
        private boolean dragging = false;

        MapCard(Node current, List<Edge> edges) {
            super(GraphActivity.this);
            setOrientation(VERTICAL);
            setClipChildren(true);
            setClipToPadding(true);
            lines.setStrokeWidth(dp(2));

            LinearLayout bar = row();
            bar.setPadding(0, 0, 0, dp(6));
            zoomLabel = button("100%", () -> setScaleAndPan(1.0f, 0f, 0f));
            zoomLabel.setContentDescription("Reset map zoom");
            Button zoomOut = button("−", () -> setScaleAndPan(scale - 0.25f, panX, panY));
            zoomOut.setContentDescription("Zoom out graph map");
            Button zoomIn = button("+", () -> setScaleAndPan(scale + 0.25f, panX, panY));
            zoomIn.setContentDescription("Zoom in graph map");
            bar.addView(zoomOut, slot());
            bar.addView(zoomLabel, slot());
            bar.addView(zoomIn, slot());
            addView(bar);

            canvasBox = new LinearLayout(GraphActivity.this) {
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
            };
            canvasBox.setOrientation(VERTICAL);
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
                canvasBox.addView(pair);
                if (i == 0) {
                    LayoutParams params = new LayoutParams(-2, -2);
                    params.gravity = Gravity.CENTER_HORIZONTAL;
                    params.setMargins(0, dp(18), 0, dp(18));
                    canvasBox.addView(center, params);
                }
            }
            addView(canvasBox);

            scaler = new android.view.ScaleGestureDetector(GraphActivity.this,
                    new android.view.ScaleGestureDetector.SimpleOnScaleGestureListener() {
                        @Override public boolean onScale(android.view.ScaleGestureDetector detector) {
                            setScaleAndPan(scale * detector.getScaleFactor(), panX, panY);
                            return true;
                        }
                    });
        }

        private void setScaleAndPan(float nextScale, float nextX, float nextY) {
            if (!Float.isFinite(nextScale)) nextScale = 1.0f;
            if (!Float.isFinite(nextX)) nextX = 0f;
            if (!Float.isFinite(nextY)) nextY = 0f;
            scale = Math.max(0.6f, Math.min(3.0f, nextScale));
            float limitX = Math.max(0f, (canvasBox.getWidth() * Math.max(scale - 1f, 0f)) * 0.6f);
            float limitY = Math.max(0f, (canvasBox.getHeight() * Math.max(scale - 1f, 0f)) * 0.6f);
            panX = scale <= 1.01f ? 0f : Math.max(-limitX, Math.min(limitX, nextX));
            panY = scale <= 1.01f ? 0f : Math.max(-limitY, Math.min(limitY, nextY));
            canvasBox.setPivotX(canvasBox.getWidth() / 2f);
            canvasBox.setPivotY(0f);
            canvasBox.setScaleX(scale);
            canvasBox.setScaleY(scale);
            canvasBox.setTranslationX(panX);
            canvasBox.setTranslationY(panY);
            zoomLabel.setText(Math.round(scale * 100f) + "%");
        }

        @Override public boolean onInterceptTouchEvent(android.view.MotionEvent ev) {
            scaler.onTouchEvent(ev);
            if (ev.getPointerCount() >= 2) {
                if (getParent() != null) getParent().requestDisallowInterceptTouchEvent(true);
                return true;
            }
            if (scale > 1.01f && ev.getActionMasked() == android.view.MotionEvent.ACTION_MOVE) {
                if (Math.hypot(ev.getX() - lastX, ev.getY() - lastY) > dp(10)) {
                    if (getParent() != null) getParent().requestDisallowInterceptTouchEvent(true);
                    return true;
                }
            }
            if (ev.getActionMasked() == android.view.MotionEvent.ACTION_DOWN) {
                lastX = ev.getX();
                lastY = ev.getY();
                dragging = false;
            }
            return super.onInterceptTouchEvent(ev);
        }

        @Override public boolean onTouchEvent(android.view.MotionEvent ev) {
            scaler.onTouchEvent(ev);
            int action = ev.getActionMasked();
            if (ev.getPointerCount() >= 2) {
                if (getParent() != null) getParent().requestDisallowInterceptTouchEvent(true);
                return true;
            }
            if (action == android.view.MotionEvent.ACTION_DOWN) {
                lastX = ev.getX();
                lastY = ev.getY();
                dragging = true;
            } else if (action == android.view.MotionEvent.ACTION_MOVE && (dragging || scale > 1.01f)) {
                if (scale > 1.01f) {
                    setScaleAndPan(scale, panX + (ev.getX() - lastX), panY + (ev.getY() - lastY));
                }
                lastX = ev.getX();
                lastY = ev.getY();
            } else if (action == android.view.MotionEvent.ACTION_UP
                    || action == android.view.MotionEvent.ACTION_CANCEL) {
                dragging = false;
            }
            return true;
        }

        int lastNodeId() {
            return targets.isEmpty() ? View.NO_ID : targets.get(targets.size() - 1).getId();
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
