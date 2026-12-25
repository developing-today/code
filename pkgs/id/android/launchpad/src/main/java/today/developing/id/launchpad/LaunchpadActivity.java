package today.developing.id.launchpad;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.content.Intent;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodManager;
import android.widget.BaseAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import static android.view.ViewGroup.LayoutParams.MATCH_PARENT;
import static android.view.ViewGroup.LayoutParams.WRAP_CONTENT;

/** A native, public directory. Installed players and hosted pages stay inside Launchpad. */
public final class LaunchpadActivity extends Activity {
    private static final int NIGHT = 0xff101922, PANEL = 0xff1b2936, LIGHT = 0xff263849;
    private static final int INK = 0xfff2f6fa, MUTED = 0xffaec2d4, MINT = 0xff70e1c2, BLUE = 0xff99caff;
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final List<JSONObject> entries = new ArrayList<>();
    private final List<JSONObject> visible = new ArrayList<>();
    private final List<Button> filters = new ArrayList<>();
    private final Rows rows = new Rows();
    private String filter = "All", status = "Loading…", pending;
    private EditText query;
    private TextView summary, storageSummary, message;
    private Button refresh;
    private AccountBadge badge;
    private LaunchpadAudio audio;
    private AppUpdates updates;
    private ListView results;
    private Dialog dialog;
    private Catalog.Target selected;
    private int restorePosition, restoreOffset;
    private boolean loaded;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        audio = new LaunchpadAudio(this);
        LinearLayout root = stack();
        root.setBackgroundColor(NIGHT);
        root.setPadding(dp(16), dp(8), dp(16), dp(8));
        setContentView(root);
        Edges.apply(root);

        LinearLayout bar = row();
        TextView title = label("Launchpad", 24, INK);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setCompoundDrawablesWithIntrinsicBounds(R.drawable.launchpad, 0, 0, 0);
        // Keep the icon at toolbar size independent of launcher asset density.
        android.graphics.drawable.Drawable mark = title.getCompoundDrawables()[0];
        if (mark != null) {
            mark.setBounds(0, 0, dp(34), dp(34));
            title.setCompoundDrawables(mark, null, null, null);
        }
        title.setCompoundDrawablePadding(dp(8));
        bar.addView(title, flex());
        Button sound = button("♪", () -> {
            if (audio != null) audio.playCue("click", 0.7);
            ViewerControls.showAudioDialog(this, bar, null, audio, null);
        }, false);
        sound.setContentDescription("Sound & music");
        sound.setTextSize(20);
        sound.setPadding(0, 0, 0, 0);
        LinearLayout.LayoutParams audioBtn = new LinearLayout.LayoutParams(dp(48), WRAP_CONTENT);
        audioBtn.setMarginEnd(dp(4));
        bar.addView(sound, audioBtn);
        Button appearance = button("⚙", () -> hosted(HostedLinks.APPEARANCE), false);
        appearance.setContentDescription("Appearance");
        appearance.setTextSize(21);
        appearance.setPadding(0, 0, 0, 0);
        LinearLayout.LayoutParams gear = new LinearLayout.LayoutParams(dp(48), WRAP_CONTENT);
        gear.setMarginEnd(dp(4));
        bar.addView(appearance, gear);
        Button account = button("Sign in", () -> badge.openAccount(), true);
        bar.addView(account);
        root.addView(bar);
        badge = new AccountBadge(this, account);

        query = new EditText(this);
        query.setSingleLine(true);
        query.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        query.setHint("Search Launchpad");
        query.setTextSize(15);
        query.setHintTextColor(MUTED);
        query.setFilters(new InputFilter[]{new InputFilter.LengthFilter(160)});
        query.setBackground(card(PANEL));
        query.setPadding(dp(14), dp(12), dp(14), dp(12));
        query.setMinimumHeight(dp(48));
        root.addView(query, margin(12));
        if (state != null) {
            query.setText(state.getString("query", ""));
            filter = state.getString("filter", "All");
            restorePosition = state.getInt("position");
            restoreOffset = state.getInt("offset");
            pending = state.getString("target");
        } else if (Intent.ACTION_SEND.equals(getIntent().getAction())) {
            CharSequence text = getIntent().getCharSequenceExtra(Intent.EXTRA_TEXT);
            String link = text == null || text.length() > 4096 ? "" : text.toString();
            String key = LaunchGraph.shared(link);
            if (key != null) {
                startActivity(new Intent(this, GraphActivity.class).putExtra(GraphActivity.SHARED, key));
            } else pending = link;
        } else {
            String id = getIntent().getStringExtra("listingId");
            if (Catalog.validId(id)) pending = Catalog.listingUrl(id);
        }

        HorizontalScrollView tabs = new HorizontalScrollView(this);
        tabs.setHorizontalScrollBarEnabled(false);
        LinearLayout strip = row();
        for (String key : new String[]{"All", "Featured", "Games", "Racing", "Apps", "Platforms", "Community"}) {
            Button tab = button(key, () -> {
                if (audio != null) audio.playCue("tap", 0.6);
                filter = key;
                filter();
                results.setSelection(0);
            }, false);
            filters.add(tab);
            strip.addView(tab);
        }
        tabs.addView(strip);
        root.addView(tabs, margin(8));

        LinearLayout info = row();
        summary = label(status, 13, MUTED);
        summary.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        info.addView(summary, flex());
        Button versions = button("Updates", () -> updates.open(), false);
        LinearLayout.LayoutParams versionSlot = new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT);
        versionSlot.setMarginEnd(dp(4));
        info.addView(versions, versionSlot);
        updates = new AppUpdates(this, versions, state);
        refresh = button("Refresh", () -> load(false), false);
        info.addView(refresh);
        root.addView(info);
        storageSummary = label("", 13, MUTED);
        storageSummary.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        LinearLayout.LayoutParams storageSlot = margin(2);
        storageSlot.bottomMargin = dp(4);
        root.addView(storageSummary, storageSlot);
        refreshStorageSummary();

        message = label("No matches. Try a shorter search or a different filter.", 16, MUTED);
        message.setGravity(Gravity.CENTER);
        message.setVisibility(View.GONE);
        root.addView(message, fill());
        results = new ListView(this);
        results.setDivider(null);
        results.setDividerHeight(dp(8));
        results.setAdapter(rows);
        results.setEmptyView(message);
        results.setOnItemClickListener((parent, view, index, id) -> {
            if (index >= 0 && index < visible.size()) openListing(visible.get(index));
        });
        root.addView(results, fill());

        HorizontalScrollView navScroll = new HorizontalScrollView(this);
        navScroll.setHorizontalScrollBarEnabled(false);
        navScroll.setHorizontalFadingEdgeEnabled(true);
        navScroll.setFadingEdgeLength(dp(24));
        navScroll.setFillViewport(true);
        LinearLayout nav = row();
        ViewerControls.action(nav, "Super", 1f, () -> hosted(CatalogRouting.SUPER_URL));
        ViewerControls.action(nav, "Graph", 1f, () -> graph(null));
        ViewerControls.action(nav, "Atlas", 1f, () -> atlas());
        ViewerControls.action(nav, "Chat", 0.9f, () -> app("irc"));
        ViewerControls.action(nav, "Forums", 1.1f, () -> app("phpbb"));
        ViewerControls.action(nav, "Pages", 1f, () -> hosted(HostedLinks.PAGES));
        ViewerControls.action(nav, "Store", 1f, () -> hosted(Catalog.STORE));
        int navPad = dp(10);
        int navMinWidth = dp(48);
        int navHalfGap = dp(2); // dp(2) outer edges, dp(2) + dp(2) = dp(4) inner gaps.
        for (int i = 0; i < nav.getChildCount(); i++) {
            View child = nav.getChildAt(i);
            if (child instanceof Button) {
                Button tab = (Button) child;
                tab.setMinWidth(navMinWidth);
                tab.setMinimumWidth(navMinWidth);
                tab.setMaxLines(1);
                tab.setPadding(navPad, tab.getPaddingTop(), navPad, tab.getPaddingBottom());
                ViewGroup.LayoutParams raw = tab.getLayoutParams();
                if (raw instanceof LinearLayout.LayoutParams) {
                    LinearLayout.LayoutParams lp = (LinearLayout.LayoutParams) raw;
                    lp.width = WRAP_CONTENT;
                    lp.setMarginStart(navHalfGap);
                    lp.setMarginEnd(navHalfGap);
                    tab.setLayoutParams(lp);
                }
            }
        }
        navScroll.addView(nav);
        root.addView(navScroll, margin(8));
        query.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
                filter();
                results.setSelection(0);
            }
            @Override public void afterTextChanged(Editable s) {}
        });
        filter();
        load(true);
        NativeAppearance.apply(this);
    }

    private void load(boolean first) {
        refresh.setEnabled(false);
        refresh.setText("Loading…");
        io.execute(() -> {
            if (first) {
                JSONObject saved = Catalog.cached(getApplicationContext());
                if (saved != null) runOnUiThread(() -> render(saved, false, false));
            }
            try {
                JSONObject fresh = Catalog.refresh(getApplicationContext());
                runOnUiThread(() -> render(fresh, true, true));
            } catch (IOException | JSONException unavailable) {
                runOnUiThread(() -> render(null, false, true));
            }
        });
    }

    private void render(JSONObject data, boolean live, boolean done) {
        if (isDestroyed() || isFinishing()) return;
        if (data != null) {
            entries.clear();
            JSONArray list = data.optJSONArray("listings");
            if (list != null) {
                for (int i = 0; i < list.length(); i++) {
                    JSONObject item = list.optJSONObject(i);
                    if (item != null) entries.add(item);
                }
            }
            entries.sort(Comparator.comparingInt(Catalog::priority)
                    .thenComparing(x -> x.optString("title"), String.CASE_INSENSITIVE_ORDER));
            status = live ? "Live" : data.optLong("updated") > 0 ? "Last saved" : "Bundled";
            if (pending != null) {
                Catalog.Target target = Catalog.shared(data, pending);
                if (target != null) {
                    pending = null;
                    details(find(target.id), target.room);
                }
            }
        } else {
            status = entries.isEmpty() ? "Offline" : "Saved · Offline";
        }
        if (done) {
            loaded = true;
            refresh.setText("Refresh");
            refresh.setEnabled(true);
            if (live) PlayerActivity.refreshInstalledOnReconnect(this);
            if (pending != null) {
                pending = null;
                notice("Could not find this Launchpad link. Check the address or refresh the catalog.");
            }
        }
        filter();
        refreshStorageSummary();
        // Restore the saved scroll index AND its pixel offset, clamped to
        // whatever the (possibly filtered) catalog now shows; the old code
        // dropped the offset and skipped out-of-range positions entirely.
        int restore = new Catalog.ViewState(query.getText().toString(), filter,
                restorePosition, restoreOffset).restorePosition(visible.size());
        if (restore >= 0 && (restorePosition > 0 || restoreOffset != 0)) {
            results.setSelectionFromTop(restore, restoreOffset);
            restorePosition = 0;
            restoreOffset = 0;
        }
    }

    private void filter() {
        visible.clear();
        String term = query.getText().toString();
        for (JSONObject item : entries) if (Catalog.matches(item, term, filter)) visible.add(item);
        for (Button tab : filters) {
            boolean on = filter.contentEquals(tab.getText());
            tab.setSelected(on);
            tab.setTextColor(on ? MINT : MUTED);
            tab.setBackground(card(on ? LIGHT : NIGHT));
            NativeAppearance.applyRow(this, tab);
        }
        summary.setText(visible.size() + " of " + entries.size() + "  ·  " + status);
        message.setText(entries.isEmpty()
                ? loaded ? "Catalog unavailable. Refresh when connected." : "Opening catalog…"
                : "No matches. Try a shorter search or a different filter.");
        rows.notifyDataSetChanged();
    }

    private void refreshStorageSummary() {
        if (storageSummary == null || isDestroyed() || isFinishing()) return;
        File filesDir = getFilesDir();
        OfflineBundleStore store = new OfflineBundleStore(filesDir);
        StorageQuota.Snapshot snapshot = StorageQuota.inspect(store, StorageQuota.usableBytesFor(filesDir));
        storageSummary.setText(StorageQuota.formatHeaderSummary(snapshot));
    }

    private JSONObject find(String id) {
        if (id == null) return null;
        for (JSONObject x : entries) if (id.equals(x.optString("id"))) return x;
        return null;
    }

    private void app(String id) {
        JSONObject x = find(id);
        hosted(x == null ? Catalog.ORIGIN + "/try/player/?app=" + id : Catalog.destination(x, null));
    }

    private void graph(String listing) {
        startActivity(new Intent(this, GraphActivity.class).putExtra("listingId", listing));
    }

    private void atlas() {
        Intent intent = new Intent(this, AtlasSearchActivity.class);
        AppSession current = badge == null ? null : badge.current();
        String userId = current == null ? null : current.userId();
        if (userId != null) intent.putExtra(AtlasSearchActivity.EXTRA_USER_ID, userId);
        startActivity(intent);
    }

    private void hosted(String url) {
        openHosted(this, url);
    }

    private static void openHosted(Context context, String url) {
        if (!HostedActivity.open(context, url)) {
            Toast.makeText(context, "Unable to open this Launchpad page.", Toast.LENGTH_LONG).show();
        }
    }

    // The directory and graph must offer the same destinations in the same order.
    static Catalog.LaunchOptions options(Context context, JSONObject item, String room) {
        return new Catalog.LaunchOptions(item, room,
                item != null && PlayerActivity.available(context, item.optString("id")));
    }

    private void share(String url) {
        if (url == null || url.isEmpty()) return;
        Intent intent = new Intent(Intent.ACTION_SEND).setType("text/plain")
                .putExtra(Intent.EXTRA_TEXT, url);
        try {
            startActivity(Intent.createChooser(intent, "Share Launchpad link"));
        } catch (android.content.ActivityNotFoundException | SecurityException unavailable) {
            notice("No app could share this link.");
        }
    }

    private void notice(String text) {
        Toast.makeText(this, text, Toast.LENGTH_LONG).show();
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        updates.save(out);
        out.putString("target", selected == null ? pending : selected.url());
        out.putString("filter", filter);
        out.putString("query", query.getText().toString());
        out.putInt("position", results.getFirstVisiblePosition());
        View first = results.getChildAt(0);
        out.putInt("offset", first == null ? 0 : first.getTop() - results.getListPaddingTop());
    }

    @Override protected void onResume() {
        super.onResume();
        if (audio != null) audio.resume();
        badge.resume();
        updates.resume();
        refreshStorageSummary();
        NativeAppearance.apply(this);
        if (dialog != null && dialog.isShowing()) {
            NativeAppearance.applyRow(this, dialog.findViewById(android.R.id.content));
        }
    }

    @Override protected void onPause() {
        if (audio != null) audio.pause();
        updates.pause();
        badge.pause();
        super.onPause();
    }

    @Override protected void onDestroy() {
        if (audio != null) audio.release();
        updates.close();
        badge.close();
        io.shutdownNow();
        if (dialog != null) {
            dialog.dismiss();
            dialog = null;
        }
        super.onDestroy();
    }

    private final class Rows extends BaseAdapter {
        @Override public int getCount() { return visible.size(); }
        @Override public JSONObject getItem(int i) { return visible.get(i); }
        @Override public long getItemId(int i) { return i; }
        @Override public View getView(int i, View convert, ViewGroup parent) {
            LinearLayout row = (LinearLayout) convert;
            LinearLayout view;
            if (row == null) {
                row = row();
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setBackground(card(PANEL));
                view = stack();
                row.addView(view, flex());
                Button info = button("•••", () -> {}, false);
                info.setMinWidth(dp(48));
                row.addView(info, new LinearLayout.LayoutParams(dp(52), dp(48)));
                view.setPadding(dp(14), dp(13), dp(14), dp(13));
                view.setBackground(card(PANEL));
                view.addView(label("", 12, BLUE));
                TextView name = label("", 19, INK);
                name.setTypeface(Typeface.DEFAULT_BOLD);
                view.addView(name, margin(3));
                TextView description = label("", 14, MUTED);
                description.setMaxLines(2);
                description.setEllipsize(android.text.TextUtils.TruncateAt.END);
                view.addView(description, margin(3));
            } else view = (LinearLayout) row.getChildAt(0);
            JSONObject x = getItem(i);
            view.setOnClickListener(v -> openListing(x));
            view.setFocusable(true);
            Button info = (Button) row.getChildAt(1);
            info.setContentDescription("Details and offline options for " + x.optString("title"));
            info.setOnClickListener(v -> details(x, null));
            TextView heading = (TextView) view.getChildAt(0);
            heading.setText(type(x) + "   ·   " + x.optString("namespace"));
            heading.setTextColor(Catalog.featured(x) ? MINT : BLUE);
            heading.setMaxLines(1);
            heading.setEllipsize(android.text.TextUtils.TruncateAt.MIDDLE);
            ((TextView) view.getChildAt(1)).setText(x.optString("title"));
            ((TextView) view.getChildAt(2)).setText(x.optString("description"));
            NativeAppearance.applyRow(LaunchpadActivity.this, row);
            return row;
        }
    }

    private String type(JSONObject x) {
        return (Catalog.featured(x) ? "★  Featured   ·   " : "")
                + ("platform".equals(x.optString("kind")) ? "Platform" : Catalog.isGame(x) ? "Game" : "App");
    }

    private void openListing(JSONObject item) {
        String url = Catalog.destination(item, null);
        if (url != null && !url.equals(Catalog.listingUrl(item.optString("id")))) hosted(url);
        else details(item, null);
    }

    private void details(JSONObject x, String room) {
        if (x == null) return;
        InputMethodManager keyboard = getSystemService(InputMethodManager.class);
        if (keyboard != null) keyboard.hideSoftInputFromWindow(query.getWindowToken(), 0);
        String id = x.optString("id");
        Catalog.Target target = new Catalog.Target(id, room);
        selected = target;
        if (dialog != null && dialog.isShowing()) dialog.dismiss();
        dialog = new Dialog(this, android.R.style.Theme_Material_NoActionBar);
        dialog.setOnDismissListener(ignored -> selected = null);
        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(NIGHT);
        LinearLayout body = stack();
        body.setPadding(dp(20), dp(12), dp(20), dp(24));
        scroll.addView(body);
        dialog.setContentView(scroll);
        Edges.apply(scroll);
        dialog.setTitle(x.optString("title"));
        LinearLayout bar = row();
        bar.addView(button("‹  Catalog", dialog::dismiss, false), flex());
        bar.addView(button("Share", () -> share(target.url()), false), flex());
        body.addView(bar);
        body.addView(label(type(x) + "   ·   " + x.optString("version"), 14, MINT), margin(18));
        TextView title = label(x.optString("title"), 29, INK);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        body.addView(title, margin(6));
        String publisher = x.optString("namespace");
        body.addView(label("id".equals(publisher) ? "Published by ID" : publisher + " / " + x.optString("name"), 14, BLUE), margin(4));
        body.addView(label(x.optString("description"), 16, INK), margin(14));
        if (room != null) body.addView(label("Public room  ·  " + room, 16, MINT), margin(12));

        Catalog.LaunchOptions options = options(this, x, room);
        LinearLayout play = row();
        play.addView(button(options.primaryLabel, () -> hosted(options.primaryUrl), true), flex());
        if (options.offlineId != null) {
            play.addView(button("Offline", () -> PlayerActivity.open(this, options.offlineId), false), flex());
        }
        body.addView(play, margin(18));
        body.addView(label(options.hint, 13, MUTED), margin(8));
        OfflineBundleStore offlineStore = new OfflineBundleStore(getFilesDir());
        if (offlineStore.isInstalled(id)) {
            long appBytes = StorageQuota.inspect(offlineStore, 0L).bytesFor(id);
            String appSize = StorageQuota.formatBytes(appBytes);
            String appTitle = x.optString("title", id);
            body.addView(button("Remove offline copy (" + appSize + ")", () -> {
                if (StorageQuota.evictApp(offlineStore, id)) {
                    refreshStorageSummary();
                    details(x, room);
                    notice("Removed offline copy of " + appTitle + " (" + appSize + ").");
                } else {
                    notice("Could not remove offline copy of " + appTitle + ".");
                }
            }, false), margin(8));
        }

        String discussion = Catalog.discussion(x);
        if (discussion != null) {
            body.addView(label("Public discussion", 16, BLUE), margin(18));
            String key = room == null ? discussion : room;
            LinearLayout talk = row();
            talk.addView(button("Chat", () -> hosted(Catalog.ORIGIN + "/try/player/?app=irc&room=" + key), false), flex());
            talk.addView(button("Forums", () -> hosted(Catalog.ORIGIN + "/try/player/?app=phpbb&room=" + key), false), flex());
            talk.addView(button("Share room", () -> share(new Catalog.Target("phpbb", key).url()), false), flex());
            body.addView(talk, margin(6));
        }
        LinearLayout more = row();
        more.addView(button("Graph", () -> graph(id), false), flex());
        more.addView(button("Publisher", () -> hosted(Catalog.STORE + "?publisher=" + Uri.encode(publisher)), false), flex());
        more.addView(button("Store", () -> hosted(target.url()), false), flex());
        body.addView(more, margin(8));
        group(body, "Platforms", Catalog.values(x, "platforms"));
        group(body, "Required", Catalog.values(x, "required"));
        group(body, "Optional", Catalog.values(x, "optional"));
        group(body, "Compatibility", x.optString("degraded"));
        group(body, "Audience", x.optString("audience"));
        if (x.has("downloads")) {
            group(body, "Activity", x.optLong("active") + " active now   ·   " + x.optLong("users")
                    + " users   ·   " + x.optLong("downloads") + " downloads");
        }
        if (x.has("topology")) {
            List<String> specs = new ArrayList<>();
            specs.add(x.optString("topology"));
            if (x.optInt("shards") > 1) specs.add(x.optInt("shards") + " shards");
            if (x.optInt("capacity") > 0) specs.add("capacity " + x.optInt("capacity"));
            if (x.optInt("tickRate") > 0) specs.add(x.optInt("tickRate") + " Hz");
            if (x.optInt("minFps") > 0) specs.add("minimum " + x.optInt("minFps") + " FPS");
            if (x.optInt("recommendedFps") > 0) specs.add("recommended " + x.optInt("recommendedFps") + " FPS");
            group(body, "Session", String.join("   ·   ", specs));
        }
        NativeAppearance.applyRow(this, scroll);
        dialog.show();
    }

    private void group(LinearLayout parent, String key, String value) {
        if (value.isEmpty()) return;
        parent.addView(label(key, 14, BLUE), margin(18));
        parent.addView(label(value, 15, INK), margin(4));
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private LinearLayout stack() {
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        return layout;
    }

    private LinearLayout row() {
        LinearLayout layout = new LinearLayout(this);
        layout.setGravity(Gravity.CENTER_VERTICAL);
        return layout;
    }

    private TextView label(String text, int size, int color) {
        TextView t = new TextView(this);
        t.setText(text);
        t.setTextColor(color);
        t.setTextSize(size);
        t.setLineSpacing(dp(1), 1);
        return t;
    }

    private GradientDrawable card(int color) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setCornerRadius(dp(12));
        drawable.setColor(color);
        return drawable;
    }

    private Button button(String text, Runnable click, boolean primary) {
        Button b = new Button(this);
        b.setAllCaps(false);
        b.setText(text);
        b.setTextSize(14);
        b.setMinHeight(dp(48));
        b.setMinimumHeight(dp(48));
        b.setMinWidth(dp(56));
        b.setMinimumWidth(dp(56));
        b.setTextColor(primary ? NIGHT : INK);
        b.setBackground(card(primary ? MINT : PANEL));
        b.setPadding(dp(10), dp(6), dp(10), dp(6));
        b.setOnClickListener(view -> click.run());
        return b;
    }

    private LinearLayout.LayoutParams margin(int top) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT);
        p.topMargin = dp(top);
        return p;
    }

    private LinearLayout.LayoutParams flex() {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(0, WRAP_CONTENT, 1);
        p.setMarginEnd(dp(4));
        return p;
    }

    private LinearLayout.LayoutParams fill() {
        return new LinearLayout.LayoutParams(MATCH_PARENT, 0, 1);
    }
}
