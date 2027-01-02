package today.developing.id.launchpad;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import static org.junit.Assert.*;

/**
 * Pure-JVM contract tests for {@link PermissionSheet} terminal capability labels/warnings
 * and {@link PermissionDialog}'s Settings opt-in gate for {@code terminal.direct}.
 */
public final class PermissionSheetAndDialogTest {
    private static final String BUILD_SHA = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    private static final String REQ_ID = "12345678-1234-1234-1234-123456789abc";

    private static PermissionSheet buildSheet(String key) throws Exception {
        long now = 1_700_000_000_000L;
        JSONObject ask = new JSONObject()
                .put("key", key)
                .put("reason", "Run commands")
                .put("context", "Terminal panel")
                .put("warning", "terminal.direct".equals(key))
                .put("maxUses", 5)
                .put("expires", now + 60_000L);
        JSONObject model = new JSONObject()
                .put("id", REQ_ID)
                .put("app", "super")
                .put("publisher", "id")
                .put("buildSha256", BUILD_SHA)
                .put("allowStanding", false)
                .put("launch", new JSONArray())
                .put("later", new JSONArray())
                .put("requests", new JSONArray().put(ask));
        return new PermissionSheet(model.toString(), "super", "id", BUILD_SHA, now);
    }

    @Test public void terminalLabelsAndWarningsDistinguishDirectFromSandboxed() throws Exception {
        assertEquals("Direct terminal access (chat, forums, notifications, commands)",
                PermissionSheet.label(new JSONObject().put("key", "terminal.direct")));
        assertEquals("Use sandboxed terminal commands",
                PermissionSheet.label(new JSONObject().put("key", "terminal.sandboxed")));

        String directWarn = PermissionSheet.terminalWarning("terminal.direct");
        assertFalse(directWarn.isEmpty());
        assertTrue(directWarn.contains("Warning"));
        assertTrue(directWarn.contains("Settings"));

        String sandboxWarn = PermissionSheet.terminalWarning("terminal.sandboxed");
        assertFalse(sandboxWarn.isEmpty());
        assertTrue(sandboxWarn.contains("Sandboxed"));
        assertTrue(sandboxWarn.contains("cannot access"));

        assertEquals("", PermissionSheet.terminalWarning("time.tick"));
        assertEquals("", PermissionSheet.terminalWarning(null));
    }

    @Test public void directTerminalPermissionRequiresSettingsOptInOrAutoDenies() throws Exception {
        PermissionSheet direct = buildSheet("terminal.direct");
        PermissionSheet sandboxed = buildSheet("terminal.sandboxed");
        PermissionSheet clock = buildSheet("time.tick");

        assertTrue(direct.requestsDirectTerminal());
        assertFalse(sandboxed.requestsDirectTerminal());
        assertFalse(clock.requestsDirectTerminal());

        ViewerControlsTest.MemoryPrefs prefs = new ViewerControlsTest.MemoryPrefs();
        // Default (not opted in): direct terminal auto-denies; sandboxed and clock are allowed to prompt.
        assertTrue(PermissionDialog.shouldAutoDenyDirectTerminal(direct, prefs));
        assertTrue(PermissionDialog.shouldAutoDenyDirectTerminal(direct, null));
        assertFalse(PermissionDialog.shouldAutoDenyDirectTerminal(sandboxed, prefs));
        assertFalse(PermissionDialog.shouldAutoDenyDirectTerminal(clock, prefs));

        // After explicit Settings opt-in: direct terminal prompt is allowed to surface.
        ViewerControls.setDirectTerminalOptIn(prefs, true);
        assertFalse(PermissionDialog.shouldAutoDenyDirectTerminal(direct, prefs));
        assertFalse(PermissionDialog.shouldAutoDenyDirectTerminal(sandboxed, prefs));

        // Turning opt-in back off restores fail-closed auto-deny.
        ViewerControls.setDirectTerminalOptIn(prefs, false);
        assertTrue(PermissionDialog.shouldAutoDenyDirectTerminal(direct, prefs));
    }

    @Test public void settingsCancelLeavesDirectTerminalOptInUntouchedWhileSavePersists() throws Exception {
        ViewerControlsTest.MemoryPrefs prefs = new ViewerControlsTest.MemoryPrefs();
        PermissionSheet direct = buildSheet("terminal.direct");

        // User checks Direct Terminal and confirms warning dialog, then clicks Cancel on Settings.
        // SharedPreferences must remain false (fail-closed).
        assertFalse(ViewerControls.applyDirectTerminalSettingsSave(prefs, false, true, true));
        assertFalse(ViewerControls.isDirectTerminalOptIn(prefs));
        assertTrue(PermissionDialog.shouldAutoDenyDirectTerminal(direct, prefs));

        // Clicking Save without confirming warning dialog must also remain false.
        assertFalse(ViewerControls.applyDirectTerminalSettingsSave(prefs, true, true, false));
        assertFalse(ViewerControls.isDirectTerminalOptIn(prefs));

        // Clicking Save after checking AND confirming persists true.
        assertTrue(ViewerControls.applyDirectTerminalSettingsSave(prefs, true, true, true));
        assertTrue(ViewerControls.isDirectTerminalOptIn(prefs));
        assertFalse(PermissionDialog.shouldAutoDenyDirectTerminal(direct, prefs));

        // Unchecking and clicking Cancel preserves previous persisted true value.
        assertTrue(ViewerControls.applyDirectTerminalSettingsSave(prefs, false, false, false));
        assertTrue(ViewerControls.isDirectTerminalOptIn(prefs));

        // Unchecking and clicking Save persists false and restores fail-closed auto-deny.
        assertFalse(ViewerControls.applyDirectTerminalSettingsSave(prefs, true, false, false));
        assertFalse(ViewerControls.isDirectTerminalOptIn(prefs));
        assertTrue(PermissionDialog.shouldAutoDenyDirectTerminal(direct, prefs));
    }
}
