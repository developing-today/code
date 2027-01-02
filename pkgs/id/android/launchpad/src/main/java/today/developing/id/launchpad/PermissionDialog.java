package today.developing.id.launchpad;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.content.SharedPreferences;
import android.graphics.Typeface;
import android.net.Uri;
import android.text.InputFilter;
import android.text.InputType;
import android.view.View;
import android.webkit.WebMessage;
import android.webkit.WebMessagePort;
import android.webkit.WebView;
import android.widget.ArrayAdapter;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Date;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * One private channel per trusted, locally packaged player and admission.
 * The host supplies the verified identity, never a field from a guest call.
 * Close on navigation, pause, withdrawal or replacement of this admission.
 */
final class PermissionDialog implements AutoCloseable {
    private static final String[] ACTIONS = {"deny", "never", "once", "session", "standing"};
    private static final String[] OPTIONS = {
            "Deny", "Do not ask again", "Allow once", "Allow this session", "Keep this grant"
    };
    private final Activity activity;
    private final WebView view;
    private final PermissionAdmission.Session session;
    private final String app, publisher, build;
    private final Runnable beforeSystemPrompt;
    private final WebMessagePort port;
    private AlertDialog dialog;
    private PermissionSheet pending;
    private boolean closed;
    private Runnable expire;

    PermissionDialog(Activity owner, WebView trusted, PermissionAdmission.Session session) {
        this(owner, trusted, session, null);
    }

    PermissionDialog(Activity owner, WebView trusted, PermissionAdmission.Session session,
                     Runnable beforeSystemPrompt) {
        this.activity = owner;
        this.view = trusted;
        this.session = session;
        this.beforeSystemPrompt = beforeSystemPrompt;
        app = session.request.app;
        publisher = session.request.publisher;
        build = session.request.build;
        if (!current()) throw new IllegalArgumentException("Admitted player required");
        WebMessagePort[] pair = trusted.createWebMessageChannel();
        port = pair[0];
        try {
            port.setWebMessageCallback(new WebMessagePort.WebMessageCallback() {
                @Override public void onMessage(WebMessagePort sender, WebMessage message) {
                    if (sender != port || closed) return;
                    try {
                        receive(message.getData());
                    } catch (JSONException | RuntimeException invalid) {
                        close();
                    }
                }
            });
            if (!current()) throw new IllegalStateException("Binding withdrawn");
            trusted.postWebMessage(new WebMessage(session.request.protocol(), new WebMessagePort[]{pair[1]}),
                    Uri.parse("https://appassets.androidplatform.net"));
        } catch (RuntimeException unavailable) {
            close();
            throw unavailable;
        }
    }

    private boolean current() {
        return !closed && !activity.isFinishing() && !activity.isDestroyed() && view.isAttachedToWindow()
                && session.current();
    }

    /** Returns true when a sheet asks for terminal.direct without the user's Settings opt-in. */
    static boolean shouldAutoDenyDirectTerminal(PermissionSheet sheet, SharedPreferences prefs) {
        return sheet != null && sheet.requestsDirectTerminal()
                && !ViewerControls.isDirectTerminalOptIn(prefs);
    }

    private void receive(String data) throws JSONException {
        PermissionSheet.require(current() && data != null && data.length() <= PermissionSheet.MAX_WIRE);
        JSONObject envelope = new JSONObject(data);
        if (Boolean.TRUE.equals(envelope.opt("cancel"))) {
            if (pending != null && pending.id.equals(envelope.opt("id"))) dismiss();
            return;
        }
        PermissionSheet.require(pending == null && activity.hasWindowFocus());
        try {
            pending = new PermissionSheet(data, app, publisher, build, System.currentTimeMillis());
        } catch (PermissionSheet.Expired stale) {
            reply(stale.id, null);
            return;
        }
        SharedPreferences prefs = activity.getSharedPreferences(ViewerControls.PREFS_NAME, Activity.MODE_PRIVATE);
        if (shouldAutoDenyDirectTerminal(pending, prefs)) {
            String deniedId = pending.id;
            pending = null;
            reply(deniedId, null);
            return;
        }
        if (pending.requestsDirectTerminal() && beforeSystemPrompt != null) {
            beforeSystemPrompt.run();
        }
        show(pending);
    }

    private TextView text(LinearLayout box, String content, boolean heading) {
        TextView label = new TextView(activity);
        label.setText(content);
        label.setPadding(0, heading ? 28 : 8, 0, 8);
        if (heading) label.setTypeface(Typeface.DEFAULT_BOLD);
        box.addView(label);
        return label;
    }

    private EditText number(LinearLayout box, String name, String value, int digits) {
        EditText input = new EditText(activity);
        // Ask for the number keyboard without a digit-stripping key listener.
        // Keep one excess character so an oversized paste stays invalid.
        input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        input.setRawInputType(InputType.TYPE_CLASS_NUMBER);
        input.setFilters(new InputFilter[]{new InputFilter.LengthFilter(digits + 1)});
        input.setHint(name);
        input.setContentDescription(name);
        input.setText(value);
        box.addView(input);
        return input;
    }

    private final class Row {
        final PermissionSheet.Ask ask;
        final Spinner choice;
        final EditText uses, seconds, per, total;

        Row(LinearLayout box, PermissionSheet.Ask ask, boolean standing) {
            this.ask = ask;
            text(box, ask.title, true);
            if (ask.currency != null) text(box, ask.currency.terms, false);
            if (ask.warning) text(box, "This exceeds the app’s declared permissions.", true);
            String termKey = ask.title.startsWith("Direct terminal access")
                    ? "terminal.direct"
                    : ask.title.startsWith("Use sandboxed terminal commands")
                            ? "terminal.sandboxed"
                            : "";
            String termWarn = PermissionSheet.terminalWarning(termKey);
            if (!termWarn.isEmpty()) {
                TextView warnView = text(box, termWarn, true);
                warnView.setPadding(32, 16, 32, 16);
                if ("terminal.direct".equals(termKey)) {
                    warnView.setBackgroundColor(0x28D9534F);
                    warnView.setTextColor(0xFFB71C1C);
                } else {
                    warnView.setBackgroundColor(0x14888888);
                }
            }
            text(box, "Up to " + ask.maxUses + " uses, until " + new Date(ask.expires), false);
            if (!ask.reason.isEmpty() || !ask.context.isEmpty()) {
                text(box, "The app says", true);
                TextView quote = text(box, ask.reason + "\n" + ask.context, false);
                quote.setPadding(32, 12, 32, 12);
                quote.setBackgroundColor(0x14888888);
                quote.setTextDirection(View.TEXT_DIRECTION_FIRST_STRONG);
            }
            choice = new Spinner(activity);
            choice.setContentDescription("Access for " + ask.title);
            choice.setAdapter(new ArrayAdapter<>(activity, android.R.layout.simple_spinner_dropdown_item,
                    Arrays.copyOf(OPTIONS, standing ? 5 : 4)));
            box.addView(choice);
            text(box, "Maximum uses", true);
            uses = number(box, "Maximum uses", Long.toString(ask.maxUses), 16);
            text(box, "Optional shorter duration in seconds", true);
            seconds = number(box, "Optional shorter duration in seconds", "", 16);
            if (ask.currency != null && ask.currency.per != null) {
                text(box, "Limit per charge in minor units", true);
                per = number(box, "Limit per charge", ask.currency.per.toString(), 39);
                text(box, "Total charge limit in minor units", true);
                total = number(box, "Total charge limit", ask.currency.total.toString(), 39);
            } else {
                per = total = null;
            }
        }

        JSONObject read(long now) throws JSONException {
            return ask.answer(ACTIONS[choice.getSelectedItemPosition()],
                    uses.getText().toString(), seconds.getText().toString(), now,
                    per == null ? null : per.getText().toString(), total == null ? null : total.getText().toString());
        }
    }

    private void show(PermissionSheet sheet) {
        ScrollView scroll = new ScrollView(activity);
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        int pad = Math.round(20 * activity.getResources().getDisplayMetrics().density);
        box.setPadding(pad, 0, pad, pad);
        scroll.addView(box);
        text(box, app + " by " + publisher, true);
        text(box, "Verified build " + build, false);
        text(box, "Requested at launch", true);
        text(box, sheet.launch.isEmpty() ? "None" : String.join("\n", sheet.launch), false);
        text(box, "Declared for later", true);
        text(box, sheet.later.isEmpty() ? "None" : String.join("\n", sheet.later), false);
        List<Row> rows = new ArrayList<>();
        for (PermissionSheet.Ask ask : sheet.asks) rows.add(new Row(box, ask, sheet.standing));
        TextView error = text(box, "", true);
        dialog = new AlertDialog.Builder(activity).setTitle("Allow more permissions?")
                .setView(scroll)
                .setNegativeButton("Deny all", (d, which) -> finish(sheet, null))
                .setPositiveButton("Apply choices", null)
                .setOnCancelListener(d -> finish(sheet, null))
                .create();
        dialog.show();
        long remaining = Math.min(300000L, sheet.expires - System.currentTimeMillis());
        expire = () -> finish(sheet, null);
        if (remaining <= 0 || !view.postDelayed(expire, remaining)) {
            finish(sheet, null);
            return;
        }
        View apply = dialog.getButton(DialogInterface.BUTTON_POSITIVE);
        apply.setFilterTouchesWhenObscured(true);
        apply.setOnClickListener(v -> {
            if (pending != sheet) return;
            if (!current()) { close(); return; }
            try {
                long now = System.currentTimeMillis();
                if (sheet.expired(now)) { finish(sheet, null); return; }
                JSONArray choices = new JSONArray();
                for (Row row : rows) choices.put(row.read(now));
                finish(sheet, choices);
            } catch (JSONException invalid) {
                error.setText("Check the use limits, charge limits and expiry, or deny access.");
                scroll.fullScroll(View.FOCUS_DOWN);
            }
        });
        dialog.getButton(DialogInterface.BUTTON_NEGATIVE).requestFocus();
    }

    private void finish(PermissionSheet sheet, JSONArray choices) {
        if (pending != sheet) return;
        dismiss();
        reply(sheet.id, sheet.expired(System.currentTimeMillis()) ? null : choices);
    }

    private void reply(String id, JSONArray choices) {
        if (!current()) { close(); return; }
        try {
            JSONObject reply = new JSONObject().put("id", id)
                    .put("choices", choices == null ? JSONObject.NULL : choices);
            port.postMessage(new WebMessage(reply.toString()));
        } catch (JSONException | RuntimeException failure) {
            close();
        }
    }

    private void dismiss() {
        if (expire != null) view.removeCallbacks(expire);
        expire = null;
        pending = null;
        AlertDialog active = dialog;
        dialog = null;
        if (active != null) active.dismiss();
    }

    @Override public void close() {
        if (closed) return;
        closed = true;
        dismiss();
        try { port.postMessage(new WebMessage("{\"closed\":true}")); } catch (RuntimeException ignored) {}
        try { port.close(); } catch (RuntimeException ignored) {}
        session.close();
    }
}
