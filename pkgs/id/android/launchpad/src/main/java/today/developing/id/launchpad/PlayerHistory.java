package today.developing.id.launchpad;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Only IDs of installed apps cross an Activity restart. */
final class PlayerHistory {
    static final int MAX_ENTRIES = 32;
    private final Set<String> installed;
    private final ArrayList<String> ids = new ArrayList<>();

    PlayerHistory(Set<String> installed, String initial, List<String> restored) {
        if (installed == null || installed.isEmpty()) {
            this.installed = Collections.emptySet();
        } else {
            HashSet<String> copy = new HashSet<>();
            for (String appId : installed) {
                if (appId != null) copy.add(appId);
            }
            this.installed = Collections.unmodifiableSet(copy);
        }
        if (restored != null) {
            for (String id : restored) if (id != null) visit(OfflineAssets.page(id));
        }
        if (ids.isEmpty() && initial != null) visit(OfflineAssets.page(initial));
    }

    boolean visit(String page) {
        String id = OfflineAssets.pageId(page, installed);
        if (id == null) return false;
        if (!id.equals(current())) {
            if (ids.size() >= MAX_ENTRIES) ids.remove(0);
            ids.add(id);
        }
        return true;
    }

    String current() {
        return ids.isEmpty() ? null : ids.get(ids.size() - 1);
    }

    String previous() {
        if (ids.size() < 2) return null;
        ids.remove(ids.size() - 1);
        return current();
    }

    String browserPath(String page) {
        String id = OfflineAssets.pageId(page, installed);
        // Reject a click racing a navigation. Only the ID is public.
        return id != null && id.equals(current()) ? "/try/player/?app=" + id : null;
    }

    String peekPrevious() {
        return ids.size() < 2 ? null : ids.get(ids.size() - 2);
    }

    boolean isInstalled(String id) {
        return id != null && installed.contains(id);
    }

    boolean contains(String id) {
        return id != null && ids.contains(id);
    }

    void clear() {
        ids.clear();
    }

    boolean canGoBack() { return ids.size() >= 2; }

    int size() { return ids.size(); }

    ArrayList<String> snapshot() { return new ArrayList<>(ids); }
}
