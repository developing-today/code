package today.developing.id.launchpad;

import android.app.Activity;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.text.InputFilter;
import android.text.InputType;
import android.view.Gravity;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import static android.view.ViewGroup.LayoutParams.MATCH_PARENT;
import static android.view.ViewGroup.LayoutParams.WRAP_CONTENT;

/**
 * Atlas search (#31062): the Launchpad surface over the scoped
 * Atlas client (#30921). One search box, the standing scope note,
 * and the answer's results; the pre-search and refusal states
 * render as states, not errors, per AtlasSearchScreen.
 *
 * Resolve the current account at every resume. Identity never comes from
 * an Intent, and pausing discards the query, results and pending callbacks.
 */
public final class AtlasSearchActivity extends Activity {
    private static final int NIGHT = 0xff101922, PANEL = 0xff1b2936;
    private static final int INK = 0xfff2f6fa, MUTED = 0xffaec2d4, MINT = 0xff70e1c2, BLUE = 0xff99caff;

    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private EditText query;
    private TextView status;
    private LinearLayout resultsBox;
    private volatile long generation;
    private AppSession session;
    private AtlasSearchScreen.State state = AtlasSearchScreen.State.CHECKING;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout root = stack();
        root.setBackgroundColor(NIGHT);
        root.setPadding(dp(16), dp(8), dp(16), dp(8));
        setContentView(root);
        Edges.apply(root);

        LinearLayout bar = row();
        bar.addView(button("‹  Launchpad", this::finish, false));
        TextView title = label("Atlas", 20, INK);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        title.setGravity(Gravity.CENTER_VERTICAL);
        bar.addView(title, flex());
        root.addView(bar);

        query = new EditText(this);
        query.setSingleLine(true);
        query.setSaveEnabled(false);
        query.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        query.setHint("Search Atlas");
        query.setTextSize(15);
        query.setHintTextColor(MUTED);
        query.setFilters(new InputFilter[]{new InputFilter.LengthFilter(160)});
        query.setBackground(card(PANEL));
        query.setPadding(dp(14), dp(12), dp(14), dp(12));
        query.setMinimumHeight(dp(48));
        query.setImeOptions(EditorInfo.IME_ACTION_SEARCH);
        query.setOnEditorActionListener((view, actionId, event) -> {
            if (actionId == EditorInfo.IME_ACTION_SEARCH) {
                search();
                return true;
            }
            return false;
        });
        root.addView(query, margin(12));

        Button go = button("Search Atlas", this::search, true);
        root.addView(go, margin(8));

        TextView scope = label(AtlasSearchScreen.SCOPE_NOTE, 12, MUTED);
        root.addView(scope, margin(8));

        status = label("", 14, MUTED);
        status.setAccessibilityLiveRegion(android.view.View.ACCESSIBILITY_LIVE_REGION_POLITE);
        root.addView(status, margin(10));

        ScrollView scroll = new ScrollView(this);
        resultsBox = stack();
        scroll.addView(resultsBox);
        root.addView(scroll, fill());
        NativeAppearance.apply(this);
    }

    @Override protected void onResume() {
        super.onResume();
        resolveSession();
    }

    @Override protected void onPause() {
        generation++;
        forgetAccount();
        super.onPause();
    }

    private void forgetAccount() {
        session = null;
        query.setText("");
        resultsBox.removeAllViews();
        showState(AtlasSearchScreen.State.SIGNED_OUT);
    }

    private static String currentSession() {
        try {
            return GoogleSignIn.session();
        } catch (RuntimeException unavailable) {
            return "";
        }
    }

    private boolean active(long request) {
        return generation == request && !isDestroyed() && !isFinishing();
    }

    private void resolveSession() {
        long request = ++generation;
        if (!AtlasSearch.isConfigured()) {
            showState(AtlasSearchScreen.State.NOT_CONFIGURED);
            return;
        }
        String submitted = currentSession();
        if (!AppSession.isValidSessionToken(submitted)) {
            forgetAccount();
            return;
        }
        showState(AtlasSearchScreen.State.CHECKING);
        io.execute(() -> {
            if (generation != request) return;
            AppSession settled = AtlasSearch.resolveProfile(submitted, AppSession::check);
            runOnUiThread(() -> {
                if (!active(request)) return;
                if (!submitted.equals(currentSession())) {
                    forgetAccount();
                    return;
                }
                if (settled.signedIn) session = settled;
                else forgetAccount();
                showState(AtlasSearchScreen.initial(true, settled));
            });
        });
    }

    private void showState(AtlasSearchScreen.State next) {
        state = next;
        status.setText(AtlasSearchScreen.message(next));
    }

    private void search() {
        InputMethodManager keyboard = getSystemService(InputMethodManager.class);
        if (keyboard != null) keyboard.hideSoftInputFromWindow(query.getWindowToken(), 0);
        if (!AtlasSearch.isConfigured()) {
            showState(AtlasSearchScreen.State.NOT_CONFIGURED);
            return;
        }
        if (state == AtlasSearchScreen.State.CHECKING || state == AtlasSearchScreen.State.SEARCHING) return;
        if (session == null || !session.signedIn) {
            resolveSession();
            return;
        }
        String text = query.getText().toString().trim();
        if (text.isEmpty()) {
            status.setText("Type a search first.");
            return;
        }
        showState(AtlasSearchScreen.State.SEARCHING);
        resultsBox.removeAllViews();
        long request = ++generation;
        String id = session.userId();
        String submitted = currentSession();
        io.execute(() -> {
            if (generation != request) return;
            AtlasSearch.Outcome outcome = AppSession.isValidSessionToken(submitted) && submitted.equals(currentSession())
                    ? AtlasSearch.search(text, id) : AtlasSearch.Outcome.signedOut();
            runOnUiThread(() -> {
                if (!active(request)) return;
                render(text, AtlasSearchScreen.forDisplay(outcome, submitted, currentSession()));
            });
        });
    }

    private void render(String text, AtlasSearch.Outcome outcome) {
        AtlasSearchScreen.State next = AtlasSearchScreen.afterSearch(outcome);
        if (next == AtlasSearchScreen.State.SIGNED_OUT || next == AtlasSearchScreen.State.UNVERIFIED) {
            forgetAccount();
            showState(next);
            return;
        }
        showState(next);
        if (next == AtlasSearchScreen.State.FAILED) {
            if (outcome != null) status.setText("Atlas search failed: " + outcome.error);
            return;
        }
        if (next == AtlasSearchScreen.State.EMPTY) {
            status.setText("No Atlas results for \u201C" + text + "\u201D.");
            return;
        }
        status.setText(outcome.results.size() + " result"
                + (outcome.results.size() == 1 ? "" : "s") + " from Atlas");
        for (AtlasSearch.Result result : outcome.results) {
            LinearLayout cardLayout = stack();
            cardLayout.setBackground(card(PANEL));
            cardLayout.setPadding(dp(14), dp(12), dp(14), dp(12));
            String heading = result.title == null || result.title.isEmpty()
                    ? "(untitled)" : result.title;
            TextView name = label(heading, 16, INK);
            name.setTypeface(Typeface.DEFAULT_BOLD);
            cardLayout.addView(name);
            String body = result.snippet == null || result.snippet.isEmpty()
                    ? result.text : result.snippet;
            if (body != null && !body.isEmpty()) {
                TextView snippet = label(body, 14, MUTED);
                snippet.setMaxLines(4);
                snippet.setEllipsize(android.text.TextUtils.TruncateAt.END);
                cardLayout.addView(snippet, margin(4));
            }
            LinearLayout.LayoutParams slot = margin(8);
            resultsBox.addView(cardLayout, slot);
        }
    }

    @Override protected void onDestroy() {
        io.shutdownNow();
        super.onDestroy();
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
