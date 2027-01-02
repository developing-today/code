package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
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
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import static android.view.ViewGroup.LayoutParams.MATCH_PARENT;
import static android.view.ViewGroup.LayoutParams.WRAP_CONTENT;

/** A native, public directory. Installed players and hosted pages stay inside Launchpad. */
public final class LaunchpadActivity extends Activity {
    private static final int NIGHT = 0xff101922, PANEL = 0xff1b2936, LIGHT = 0xff263849;
    private static final int BORDER = 0xff40536a;
    private static final int INK = 0xfff2f6fa, MUTED = 0xffaec2d4, MINT = 0xff70e1c2, BLUE = 0xff99caff;
    private static final String UI_PREFS = "launchpad.ui.v1";
    private static final String SORT_KEY = "sortMode";
    private static final String[] THEME_KEYS = {
            "app", "auto", "midnight", "oled", "sneak", "arch", "mech", "plum",
            "tide", "ember", "rose", "paper", "meadow", "sky", "ink", "contrast"
    };
    private static final String[] THEME_LABELS = {
            "Launchpad Default", "Auto (follow system)", "Midnight", "OLED", "Sneak", "Arch",
            "Mech", "Plum", "Tide", "Ember", "Rose", "Paper (Light)", "Meadow (Light)",
            "Sky (Light)", "Ink (Light)", "High Contrast"
    };
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final List<JSONObject> entries = new ArrayList<>();
    private final List<JSONObject> visible = new ArrayList<>();
    private final List<Button> filters = new ArrayList<>();
    private final Set<String> installedIds = new HashSet<>();
    private final Map<String, Long> recentPlays = new HashMap<>();
    private final Rows rows = new Rows();
    private String filter = "All", status = "Loading…", pending;
    private Catalog.SortMode sortMode = Catalog.SortMode.FEATURED;
    private EditText query;
    private Button clearQuery, sortButton;
    private LinearLayout heroCard;
    private TextView summary, storageSummary, message;
    private Button refresh;
    private AccountBadge badge;
    private LaunchpadAudio audio;
    private TextView titleView;
    private AppUpdates updates;
    private ListView results;
    private Dialog dialog;
    private AlertDialog activeDialog;
    private Catalog.Target selected;
    private int restorePosition, restoreOffset;
    private boolean loaded;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        audio = new LaunchpadAudio(this);
        LinearLayout root = stack();
        root.setBackgroundColor(NIGHT);
        root.setPadding(dp(16), dp(8), dp(16), dp(8));
        if (state == null) {
            // Full-page boot splash: shipped mark/effects filling the
            // page over the first frame, fading out once boot settles.
            FrameLayout frame = new FrameLayout(this);
            frame.addView(root, new FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT));
            ImageView splash = new ImageView(this);
            splash.setImageResource(MarkColor.load(this).splashResource());
            splash.setScaleType(ImageView.ScaleType.CENTER_CROP);
            splash.setContentDescription("iD");
            frame.addView(splash, new FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT));
            setContentView(frame);
            splash.postDelayed(() -> splash.animate().alpha(0f).setDuration(350)
                    .withEndAction(() -> frame.removeView(splash)).start(), 1000);
        } else {
            setContentView(root);
        }
        Edges.apply(root);

        LinearLayout bar = row();
        TextView title = label("Launchpad", 24, INK);
        titleView = title;
        title.setTypeface(Typeface.DEFAULT_BOLD);
        applyTitleMark();
        // Heal any drift between the stored mark color and the launcher icon.
        LauncherIcon.applyStored(this);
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
        Button appearance = button("⚙", this::showAppearanceDialog, false);
        appearance.setContentDescription("Settings and appearance");
        appearance.setTextSize(21);
        appearance.setPadding(0, 0, 0, 0);
        LinearLayout.LayoutParams gear = new LinearLayout.LayoutParams(dp(48), WRAP_CONTENT);
        gear.setMarginEnd(dp(4));
        bar.addView(appearance, gear);
        Button account = button("Sign in", () -> badge.openAccount(), true);
        bar.addView(account);
        root.addView(bar);
        badge = new AccountBadge(this, account);

        LinearLayout searchBar = row();
        searchBar.setBackground(borderedCard(PANEL, BORDER, 1));
        query = new EditText(this);
        query.setSingleLine(true);
        query.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        query.setHint("Search Launchpad");
        query.setTextSize(15);
        query.setTextColor(INK);
        query.setHintTextColor(MUTED);
        query.setBackground(null);
        query.setFilters(new InputFilter[]{new InputFilter.LengthFilter(160)});
        query.setPadding(dp(14), dp(12), dp(6), dp(12));
        query.setMinimumHeight(dp(48));
        searchBar.addView(query, flex());
        clearQuery = new Button(this);
        clearQuery.setAllCaps(false);
        clearQuery.setText("×");
        clearQuery.setContentDescription("Clear search");
        clearQuery.setTextSize(20);
        clearQuery.setTextColor(MUTED);
        clearQuery.setBackground(null);
        clearQuery.setPadding(0, 0, 0, 0);
        clearQuery.setMinWidth(dp(48));
        clearQuery.setMinimumWidth(dp(48));
        clearQuery.setMinHeight(dp(48));
        clearQuery.setMinimumHeight(dp(48));
        clearQuery.setVisibility(View.GONE);
        clearQuery.setOnClickListener(v -> {
            if (audio != null) audio.playCue("tap", 0.5);
            query.setText("");
            query.requestFocus();
        });
        searchBar.addView(clearQuery, new LinearLayout.LayoutParams(dp(48), dp(48)));
        root.addView(searchBar, margin(10));

        SharedPreferences uiPrefs = getSharedPreferences(UI_PREFS, Context.MODE_PRIVATE);
        sortMode = Catalog.SortMode.fromName(uiPrefs.getString(SORT_KEY, Catalog.SortMode.FEATURED.name()));
        if (state != null) {
            query.setText(state.getString("query", ""));
            filter = state.getString("filter", "All");
            sortMode = Catalog.SortMode.fromName(state.getString(SORT_KEY, sortMode.name()));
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
        for (String key : Catalog.FILTERS) {
            Button tab = button(key, () -> {
                if (audio != null) audio.playCue("tap", 0.6);
                filter = key;
                filter();
                results.setSelection(0);
            }, false);
            tab.setMaxLines(1);
            tab.setPadding(dp(12), dp(6), dp(12), dp(6));
            LinearLayout.LayoutParams tabLp = new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT);
            tabLp.setMarginEnd(dp(6));
            filters.add(tab);
            strip.addView(tab, tabLp);
        }
        tabs.addView(strip);
        root.addView(tabs, margin(8));

        LinearLayout info = row();
        summary = label(status, 13, MUTED);
        summary.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        info.addView(summary, flex());
        sortButton = button("Sort: " + sortMode.label, this::showSortDialog, false);
        sortButton.setContentDescription("Sort catalog");
        sortButton.setMaxLines(1);
        sortButton.setTextSize(12);
        LinearLayout.LayoutParams sortSlot = new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT);
        sortSlot.setMarginEnd(dp(4));
        info.addView(sortButton, sortSlot);
        Button versions = button("Updates", () -> updates.open(), false);
        versions.setTextSize(12);
        LinearLayout.LayoutParams versionSlot = new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT);
        versionSlot.setMarginEnd(dp(4));
        info.addView(versions, versionSlot);
        updates = new AppUpdates(this, versions, state);
        refresh = button("Refresh", () -> load(false), false);
        refresh.setTextSize(12);
        info.addView(refresh);
        root.addView(info, margin(4));
        storageSummary = label("", 12, MUTED);
        storageSummary.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        LinearLayout.LayoutParams storageSlot = margin(2);
        storageSlot.bottomMargin = dp(4);
        root.addView(storageSummary, storageSlot);
        refreshStorageSummary();

        heroCard = buildHeroCard();
        LinearLayout.LayoutParams heroSlot = margin(4);
        heroSlot.bottomMargin = dp(6);
        root.addView(heroCard, heroSlot);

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
        ViewerControls.action(nav, "Cartridges", 1.35f, () -> hosted(Catalog.ORIGIN + "/try/system/"));
        ViewerControls.action(nav, "Graph", 1f, () -> graph(null));
        ViewerControls.action(nav, "Atlas", 1f, () -> atlas());
        ViewerControls.action(nav, "Chat", 0.9f, () -> app("irc"));
        ViewerControls.action(nav, "Forums", 1.1f, () -> app("forums"));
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
        recentPlays.clear();
        recentPlays.putAll(Catalog.loadRecentPlays(this));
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
            entries.sort(Catalog.comparator(sortMode, recentPlays));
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
        refreshStorageSummary();
        filter();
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
        if (clearQuery != null) {
            clearQuery.setVisibility(term.isEmpty() ? View.GONE : View.VISIBLE);
        }
        if (heroCard != null) {
            boolean showHero = term.trim().isEmpty();
            heroCard.setVisibility(showHero ? View.VISIBLE : View.GONE);
        }
        if (sortButton != null) {
            sortButton.setText("Sort: " + sortMode.label);
        }
        entries.sort(Catalog.comparator(sortMode, recentPlays));
        for (JSONObject item : entries) {
            if (Catalog.matches(item, term, filter, installedIds)) visible.add(item);
        }
        for (Button tab : filters) {
            boolean on = filter.contentEquals(tab.getText());
            tab.setSelected(on);
            tab.setTextColor(on ? MINT : MUTED);
            tab.setTypeface(on ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
            tab.setBackground(rippleCard(on ? LIGHT : NIGHT, on ? MINT : BORDER, on ? 1 : 0));
            NativeAppearance.applyRow(this, tab);
        }
        summary.setText(visible.size() + " of " + entries.size() + "  ·  " + status);
        message.setText(entries.isEmpty()
                ? loaded ? "Catalog unavailable. Refresh when connected." : "Opening catalog…"
                : "Installed".equals(filter)
                ? "No offline apps installed yet. Open any app and choose Offline to download."
                : "No matches. Try a shorter search or a different filter.");
        rows.notifyDataSetChanged();
    }

    private void refreshStorageSummary() {
        if (storageSummary == null || isDestroyed() || isFinishing()) return;
        File filesDir = getFilesDir();
        OfflineBundleStore store = new OfflineBundleStore(filesDir);
        installedIds.clear();
        installedIds.addAll(store.installedIds());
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
        startActivity(new Intent(this, AtlasSearchActivity.class));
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
        out.putString(SORT_KEY, sortMode.name());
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
        recentPlays.clear();
        recentPlays.putAll(Catalog.loadRecentPlays(this));
        refreshStorageSummary();
        filter();
        NativeAppearance.apply(this);
        if (dialog != null && dialog.isShowing()) {
            NativeAppearance.applyRow(this, dialog.findViewById(android.R.id.content));
        }
    }

    @Override public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if (level >= TRIM_MEMORY_BACKGROUND) {
            CatalogIcons.clearCache();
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
        if (activeDialog != null) {
            try {
                activeDialog.dismiss();
            } catch (IllegalArgumentException detached) {
                // Window already detached during teardown.
            }
            activeDialog = null;
        }
        super.onDestroy();
    }

    private static final class RowHolder {
        final ImageView icon;
        final LinearLayout content;
        final TextView title;
        final TextView description;
        final LinearLayout badges;
        final Button info;

        RowHolder(ImageView icon, LinearLayout content, TextView title,
                  TextView description, LinearLayout badges, Button info) {
            this.icon = icon;
            this.content = content;
            this.title = title;
            this.description = description;
            this.badges = badges;
            this.info = info;
        }
    }

    private final class Rows extends BaseAdapter {
        @Override public int getCount() { return visible.size(); }
        @Override public JSONObject getItem(int i) { return visible.get(i); }
        @Override public long getItemId(int i) { return i; }
        @Override public View getView(int i, View convert, ViewGroup parent) {
            LinearLayout row = (LinearLayout) convert;
            RowHolder holder;
            if (row == null) {
                row = row();
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setPadding(dp(12), dp(11), dp(8), dp(11));
                row.setBackground(rippleCard(PANEL, BORDER, 1));
                row.setElevation(dp(1));

                ImageView icon = new ImageView(LaunchpadActivity.this);
                icon.setScaleType(ImageView.ScaleType.FIT_CENTER);
                icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
                LinearLayout.LayoutParams iconLp = new LinearLayout.LayoutParams(dp(48), dp(48));
                iconLp.setMarginEnd(dp(12));
                row.addView(icon, iconLp);

                LinearLayout content = stack();
                content.setFocusable(true);
                TextView name = label("", 17, INK);
                name.setTypeface(Typeface.DEFAULT_BOLD);
                name.setMaxLines(1);
                name.setEllipsize(android.text.TextUtils.TruncateAt.END);
                content.addView(name);

                TextView description = label("", 13, MUTED);
                description.setMaxLines(2);
                description.setEllipsize(android.text.TextUtils.TruncateAt.END);
                content.addView(description, margin(2));

                LinearLayout badges = row();
                badges.setGravity(Gravity.CENTER_VERTICAL);
                content.addView(badges, margin(5));
                row.addView(content, flex());

                Button info = button("ⓘ\nDetails", () -> {}, false);
                info.setTextSize(10.5f);
                info.setMaxLines(2);
                info.setBackground(rippleCard(LIGHT, BORDER, 0));
                info.setMinWidth(dp(56));
                info.setMinimumWidth(dp(56));
                info.setPadding(dp(4), dp(2), dp(4), dp(2));
                LinearLayout.LayoutParams infoLp = new LinearLayout.LayoutParams(WRAP_CONTENT, dp(48));
                infoLp.setMarginStart(dp(4));
                row.addView(info, infoLp);

                holder = new RowHolder(icon, content, name, description, badges, info);
                row.setTag(holder);
            } else {
                holder = (RowHolder) row.getTag();
            }
            JSONObject x = getItem(i);
            String id = x.optString("id");
            CatalogIcons.bind(LaunchpadActivity.this, holder.icon, x, dp(48));
            row.setOnClickListener(v -> openListing(x));
            holder.content.setOnClickListener(v -> openListing(x));
            holder.info.setContentDescription("Details and offline options for " + x.optString("title"));
            holder.info.setOnClickListener(v -> details(x, null));
            holder.title.setText(x.optString("title"));
            holder.description.setText(x.optString("description"));

            holder.badges.removeAllViews();
            int pillCount = 0;
            if (Catalog.featured(x) && pillCount < 3) {
                holder.badges.addView(badgePill("★ Featured", MINT, LIGHT), pillParams());
                pillCount++;
            }
            if (installedIds.contains(id) && pillCount < 3) {
                holder.badges.addView(badgePill("Offline", MINT, NIGHT), pillParams());
                pillCount++;
            }
            if (pillCount < 3) {
                String catLabel = Catalog.typeLabel(x);
                if (!"id".equals(x.optString("namespace"))) {
                    catLabel = x.optString("namespace");
                }
                holder.badges.addView(badgePill(catLabel, BLUE, NIGHT), pillParams());
                pillCount++;
            }
            if (pillCount < 3 && Catalog.hasProgression(x)) {
                holder.badges.addView(badgePill("Progress", MUTED, NIGHT), pillParams());
                pillCount++;
            }
            if (pillCount < 3 && Catalog.hasReplayOverlay(x)) {
                holder.badges.addView(badgePill("Replay", MUTED, NIGHT), pillParams());
            }

            NativeAppearance.applyRow(LaunchpadActivity.this, row);
            return row;
        }
    }

    private LinearLayout.LayoutParams pillParams() {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT);
        p.setMarginEnd(dp(5));
        return p;
    }

    private TextView badgePill(String text, int textColor, int fillColor) {
        TextView pill = new TextView(this);
        pill.setText(text);
        pill.setTextSize(10.5f);
        pill.setTypeface(Typeface.DEFAULT_BOLD);
        pill.setTextColor(textColor);
        pill.setSingleLine(true);
        pill.setPadding(dp(7), dp(2), dp(7), dp(2));
        GradientDrawable bg = new GradientDrawable();
        bg.setCornerRadius(dp(999));
        bg.setColor(fillColor);
        int strokePx = Math.max(1, dp(1));
        bg.setStroke(strokePx, BORDER);
        NativeAppearance.recordStroke(bg, strokePx, BORDER);
        pill.setBackground(bg);
        return pill;
    }

    private String type(JSONObject x) {
        return (Catalog.featured(x) ? "★  Featured   ·   " : "") + Catalog.typeLabel(x);
    }

    private void openListing(JSONObject item) {
        String id = item.optString("id");
        Catalog.recordRecentPlay(this, id);
        recentPlays.put(id, System.currentTimeMillis());
        String url = Catalog.destination(item, null);
        if (url != null && !url.equals(Catalog.listingUrl(id))) hosted(url);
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
        LinearLayout header = row();
        ImageView detailIcon = new ImageView(this);
        detailIcon.setScaleType(ImageView.ScaleType.FIT_CENTER);
        detailIcon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        LinearLayout.LayoutParams detailIconLp = new LinearLayout.LayoutParams(dp(64), dp(64));
        detailIconLp.setMarginEnd(dp(14));
        header.addView(detailIcon, detailIconLp);
        CatalogIcons.bind(this, detailIcon, x, dp(64));
        LinearLayout headerText = stack();
        headerText.addView(label(type(x) + "   ·   " + x.optString("version"), 14, MINT));
        TextView title = label(x.optString("title"), 26, INK);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        headerText.addView(title, margin(4));
        String publisher = x.optString("namespace");
        headerText.addView(label("id".equals(publisher) ? "Published by ID" : publisher + " / " + x.optString("name"), 14, BLUE), margin(2));
        header.addView(headerText, flex());
        body.addView(header, margin(18));
        body.addView(label(x.optString("description"), 16, INK), margin(14));
        if (room != null) body.addView(label("Public room  ·  " + room, 16, MINT), margin(12));

        Catalog.LaunchOptions options = options(this, x, room);
        LinearLayout play = row();
        play.addView(button(options.primaryLabel, () -> {
            Catalog.recordRecentPlay(this, id);
            recentPlays.put(id, System.currentTimeMillis());
            hosted(options.primaryUrl);
        }, true), flex());
        if (options.offlineId != null) {
            play.addView(button("Offline", () -> {
                Catalog.recordRecentPlay(this, id);
                recentPlays.put(id, System.currentTimeMillis());
                PlayerActivity.open(this, options.offlineId);
            }, false), flex());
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
                    filter();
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
            talk.addView(button("Forums", () -> hosted(Catalog.ORIGIN + "/try/player/?app=forums&room=" + key), false), flex());
            talk.addView(button("Share room", () -> share(new Catalog.Target("forums", key).url()), false), flex());
            body.addView(talk, margin(6));
        }
        LinearLayout more = row();
        more.addView(button("Graph", () -> graph(id), false), flex());
        more.addView(button("Publisher", () -> hosted(Catalog.STORE + "?publisher=" + Uri.encode(publisher)), false), flex());
        more.addView(button("Store", () -> hosted(target.url()), false), flex());
        body.addView(more, margin(8));
        group(body, "Platforms", Catalog.platformLabels(x));
        List<Catalog.PlatformAccess> nonWebLinks = Catalog.nonWebPlatformLinks(x);
        if (!nonWebLinks.isEmpty()) {
            body.addView(label("Non-web access", 14, BLUE), margin(18));
            for (Catalog.PlatformAccess access : nonWebLinks) {
                LinearLayout accessCard = stack();
                accessCard.setPadding(dp(10), dp(8), dp(10), dp(8));
                accessCard.setBackground(borderedCard(PANEL, BORDER, 1));
                LinearLayout accessHeader = row();
                TextView accessTitle = label(access.label, 14, MINT);
                accessTitle.setTypeface(Typeface.DEFAULT_BOLD);
                accessHeader.addView(accessTitle, flex());
                Button openGuide = button("Open guide ›", () -> hosted(access.url), false);
                openGuide.setTextSize(12);
                openGuide.setMinHeight(dp(36));
                openGuide.setMinimumHeight(dp(36));
                openGuide.setPadding(dp(10), dp(4), dp(10), dp(4));
                accessHeader.addView(openGuide, new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT));
                accessCard.addView(accessHeader);
                accessCard.addView(label(access.summary, 13, INK), margin(4));
                accessCard.setOnClickListener(v -> hosted(access.url));
                body.addView(accessCard, margin(6));
            }
        }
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

    private LinearLayout buildHeroCard() {
        LinearLayout card = row();
        card.setGravity(Gravity.CENTER_VERTICAL);
        card.setPadding(dp(12), dp(10), dp(12), dp(10));
        card.setBackground(rippleCard(LIGHT, MINT, 1));
        card.setElevation(dp(2));

        ImageView icon = new ImageView(this);
        icon.setScaleType(ImageView.ScaleType.FIT_CENTER);
        icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        LinearLayout.LayoutParams iconLp = new LinearLayout.LayoutParams(dp(44), dp(44));
        iconLp.setMarginEnd(dp(12));
        card.addView(icon, iconLp);
        CatalogIcons.bindPath(this, icon, "try/store/cabinet-icons/super.svg", "S", 0xff0d9488, dp(44));

        LinearLayout text = stack();
        LinearLayout top = row();
        TextView heading = label("Super", 16, INK);
        heading.setTypeface(Typeface.DEFAULT_BOLD);
        top.addView(heading);
        TextView badge = badgePill("PINNED · LIVE HUB", NIGHT, MINT);
        LinearLayout.LayoutParams badgeLp = new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT);
        badgeLp.setMarginStart(dp(8));
        top.addView(badge, badgeLp);
        text.addView(top);
        TextView sub = label("2.5D arcade floor · jukebox · multiplayer", 12, MUTED);
        sub.setMaxLines(1);
        sub.setEllipsize(android.text.TextUtils.TruncateAt.END);
        text.addView(sub, margin(2));
        card.addView(text, flex());

        Button enter = button("Enter ›", () -> {
            Catalog.recordRecentPlay(this, CatalogRouting.SUPER_ID);
            recentPlays.put(CatalogRouting.SUPER_ID, System.currentTimeMillis());
            hosted(CatalogRouting.SUPER_URL);
        }, true);
        enter.setMaxLines(1);
        enter.setPadding(dp(12), dp(4), dp(12), dp(4));
        card.addView(enter, new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT));

        card.setOnClickListener(v -> {
            Catalog.recordRecentPlay(this, CatalogRouting.SUPER_ID);
            recentPlays.put(CatalogRouting.SUPER_ID, System.currentTimeMillis());
            hosted(CatalogRouting.SUPER_URL);
        });
        return card;
    }

    private void dismissActiveDialog() {
        if (activeDialog != null) {
            try {
                activeDialog.dismiss();
            } catch (IllegalArgumentException detached) {
                // Window already detached during teardown.
            }
            activeDialog = null;
        }
    }

    private void showSortDialog() {
        if (isDestroyed() || isFinishing()) return;
        dismissActiveDialog();
        Catalog.SortMode[] modes = Catalog.SortMode.values();
        String[] labels = new String[modes.length];
        int checked = 0;
        for (int i = 0; i < modes.length; i++) {
            labels[i] = modes[i].label;
            if (modes[i] == sortMode) checked = i;
        }
        AlertDialog picker = new AlertDialog.Builder(this)
                .setTitle("Sort catalog")
                .setSingleChoiceItems(labels, checked, (d, which) -> {
                    sortMode = modes[which];
                    getSharedPreferences(UI_PREFS, Context.MODE_PRIVATE).edit()
                            .putString(SORT_KEY, sortMode.name()).apply();
                    filter();
                    results.setSelection(0);
                    d.dismiss();
                })
                .setNegativeButton("Cancel", null)
                .create();
        picker.setOnDismissListener(d -> {
            if (activeDialog == d) activeDialog = null;
        });
        activeDialog = picker;
        picker.show();
    }

    /** Paints the header mark in the user's chosen colorway (green default). */
    private void applyTitleMark() {
        if (titleView == null) return;
        MarkColor markColor = MarkColor.load(this);
        titleView.setCompoundDrawablesWithIntrinsicBounds(markColor.compositeResource(), 0, 0, 0);
        // Keep the icon at toolbar size independent of asset density.
        android.graphics.drawable.Drawable mark = titleView.getCompoundDrawables()[0];
        if (mark != null) {
            mark.setBounds(0, 0, dp(34), dp(34));
            titleView.setCompoundDrawables(mark, null, null, null);
        }
    }

    private void showAppearanceDialog() {
        if (isDestroyed() || isFinishing()) return;
        dismissActiveDialog();
        boolean dark = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        AppearanceChoice initial = NativeAppearance.getCurrent(this);
        final AppearanceChoice[] draft = {initial};

        ScrollView scroll = new ScrollView(this);
        LinearLayout body = stack();
        body.setPadding(dp(20), dp(12), dp(20), dp(12));
        scroll.addView(body);

        TextView sizeLabel = label("Text size: " + draft[0].size + " sp", 14, INK);
        body.addView(sizeLabel);
        SeekBar sizeBar = new SeekBar(this);
        sizeBar.setMax(AppearanceChoice.MAX_SIZE - AppearanceChoice.MIN_SIZE);
        sizeBar.setProgress(draft[0].size - AppearanceChoice.MIN_SIZE);
        sizeBar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar bar, int progress, boolean fromUser) {
                int sp = AppearanceChoice.MIN_SIZE + progress;
                sizeLabel.setText("Text size: " + sp + " sp");
                if (fromUser) {
                    draft[0] = draft[0].withSize(sp);
                    NativeAppearance.save(LaunchpadActivity.this, draft[0]);
                }
            }
            @Override public void onStartTrackingTouch(SeekBar bar) {}
            @Override public void onStopTrackingTouch(SeekBar bar) {}
        });
        body.addView(sizeBar, margin(4));

        body.addView(label("Theme (applies offline & live)", 14, MUTED), margin(12));
        LinearLayout list = stack();
        body.addView(list, margin(6));

        body.addView(label("Mark color", 14, MUTED), margin(12));
        LinearLayout markList = stack();
        body.addView(markList, margin(6));
        final MarkColor[] markDraft = {MarkColor.load(this)};
        final LinearLayout[] markRowViews = new LinearLayout[MarkColor.ALL.size()];
        final TextView[] markRowLabels = new TextView[MarkColor.ALL.size()];
        final Runnable updateMarkSelection = () -> {
            for (int j = 0; j < MarkColor.ALL.size(); j++) {
                boolean active = MarkColor.ALL.get(j).equals(markDraft[0].color);
                markRowViews[j].setBackground(borderedCard(active ? LIGHT : PANEL, active ? MINT : BORDER, active ? 2 : 1));
                markRowLabels[j].setText(MarkColor.label(MarkColor.ALL.get(j)) + (active ? "   ✓" : ""));
                markRowLabels[j].setTypeface(active ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
            }
        };
        for (int i = 0; i < MarkColor.ALL.size(); i++) {
            final int index = i;
            final String key = MarkColor.ALL.get(i);
            MarkColor option = MarkColor.of(key);
            LinearLayout item = row();
            item.setPadding(dp(10), dp(8), dp(10), dp(8));
            item.setMinimumHeight(dp(48));

            ImageView thumb = new ImageView(this);
            thumb.setScaleType(ImageView.ScaleType.FIT_CENTER);
            thumb.setImageResource(option != null ? option.compositeResource() : R.drawable.mark_green);
            LinearLayout.LayoutParams thumbLp = new LinearLayout.LayoutParams(dp(34), dp(34));
            thumbLp.setMarginEnd(dp(12));
            item.addView(thumb, thumbLp);

            TextView tv = label(MarkColor.label(key), 14, INK);
            item.addView(tv, flex());

            markRowViews[index] = item;
            markRowLabels[index] = tv;
            item.setOnClickListener(v -> {
                MarkColor chosen = MarkColor.of(key);
                if (chosen == null) return;
                markDraft[0] = chosen;
                MarkColor.save(LaunchpadActivity.this, chosen);
                applyTitleMark();
                LauncherIcon.apply(LaunchpadActivity.this, chosen);
                updateMarkSelection.run();
            });
            markList.addView(item, margin(4));
        }
        updateMarkSelection.run();

        SharedPreferences viewerPrefs = getSharedPreferences(ViewerControls.PREFS_NAME, Context.MODE_PRIVATE);
        body.addView(label("Direct Terminal (Advanced)", 14, MUTED), margin(14));
        CheckBox directTerminalOptIn = new CheckBox(this);
        directTerminalOptIn.setText("Allow apps to request Direct Terminal access");
        directTerminalOptIn.setTextColor(INK);
        directTerminalOptIn.setChecked(ViewerControls.isDirectTerminalOptIn(viewerPrefs));
        directTerminalOptIn.setOnClickListener(v -> {
            if (directTerminalOptIn.isChecked()) {
                directTerminalOptIn.setChecked(false);
                ViewerControls.showDirectTerminalConfirmDialog(
                        LaunchpadActivity.this,
                        viewerPrefs,
                        () -> {
                            ViewerControls.setDirectTerminalOptIn(viewerPrefs, true);
                            directTerminalOptIn.setChecked(true);
                        },
                        () -> directTerminalOptIn.setChecked(false));
            } else {
                ViewerControls.setDirectTerminalOptIn(viewerPrefs, false);
            }
        });
        body.addView(directTerminalOptIn, margin(4));

        AlertDialog picker = new AlertDialog.Builder(this)
                .setTitle("Settings & appearance")
                .setView(scroll)
                .setPositiveButton("Done", null)
                .setNeutralButton("Reset", (d, w) -> {
                    NativeAppearance.save(this, AppearanceChoice.DEFAULT);
                    MarkColor.save(this, MarkColor.DEFAULT);
                    ViewerControls.setDirectTerminalOptIn(viewerPrefs, false);
                    applyTitleMark();
                    LauncherIcon.apply(this, MarkColor.DEFAULT);
                    notice("Appearance and settings reset to default.");
                })
                .setNegativeButton("Web editor…", (d, w) -> hosted(HostedLinks.APPEARANCE))
                .create();
        picker.setOnDismissListener(d -> {
            if (activeDialog == d) activeDialog = null;
        });

        final LinearLayout[] rowViews = new LinearLayout[THEME_KEYS.length];
        final TextView[] rowLabels = new TextView[THEME_KEYS.length];
        final Runnable updateSelection = () -> {
            for (int j = 0; j < THEME_KEYS.length; j++) {
                boolean active = THEME_KEYS[j].equals(draft[0].theme);
                rowViews[j].setBackground(borderedCard(active ? LIGHT : PANEL, active ? MINT : BORDER, active ? 2 : 1));
                rowLabels[j].setText(THEME_LABELS[j] + (active ? "   ✓" : ""));
                rowLabels[j].setTypeface(active ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
            }
        };

        for (int i = 0; i < THEME_KEYS.length; i++) {
            final int index = i;
            final String key = THEME_KEYS[i];
            final String name = THEME_LABELS[i];
            AppearanceChoice preview = AppearanceChoice.DEFAULT.withTheme(key);
            AppearanceChoice.Palette p = preview.palette(dark);
            LinearLayout item = row();
            item.setPadding(dp(10), dp(8), dp(10), dp(8));
            item.setMinimumHeight(dp(48));

            View swatch = new View(this);
            GradientDrawable circle = new GradientDrawable();
            circle.setShape(GradientDrawable.OVAL);
            circle.setColor(p != null ? p.background : NIGHT);
            circle.setStroke(dp(2), p != null ? p.accent : MINT);
            swatch.setBackground(circle);
            LinearLayout.LayoutParams swLp = new LinearLayout.LayoutParams(dp(22), dp(22));
            swLp.setMarginEnd(dp(12));
            item.addView(swatch, swLp);

            TextView tv = label(name, 14, INK);
            item.addView(tv, flex());

            rowViews[index] = item;
            rowLabels[index] = tv;
            item.setOnClickListener(v -> {
                draft[0] = draft[0].withTheme(key);
                NativeAppearance.save(this, draft[0]);
                updateSelection.run();
            });
            LinearLayout.LayoutParams lp = margin(4);
            list.addView(item, lp);
        }
        updateSelection.run();
        activeDialog = picker;
        picker.show();
    }

    private GradientDrawable card(int color) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setCornerRadius(dp(12));
        drawable.setColor(color);
        return drawable;
    }

    private GradientDrawable borderedCard(int color, int strokeColor, int strokeDp) {
        GradientDrawable drawable = card(color);
        if (strokeDp > 0) {
            int strokePx = Math.max(1, dp(strokeDp));
            drawable.setStroke(strokePx, strokeColor);
            NativeAppearance.recordStroke(drawable, strokePx, strokeColor);
        }
        return drawable;
    }

    private RippleDrawable rippleCard(int color, int strokeColor, int strokeDp) {
        GradientDrawable content = borderedCard(color, strokeColor, strokeDp);
        GradientDrawable mask = card(0xffffffff);
        int rippleColor = (MINT & 0x00ffffff) | 0x38000000;
        return new RippleDrawable(ColorStateList.valueOf(rippleColor), content, mask);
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
