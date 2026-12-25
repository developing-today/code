package today.developing.id.launchpad;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** Only IDs of installed apps cross an Activity restart. */
final class PlayerHistory {
    private static final int LIMIT = 32;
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
            if (ids.size() >= LIMIT) ids.remove(0);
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

    boolean canGoBack() { return ids.size() >= 2; }

    boolean isEmpty() { return ids.isEmpty(); }

    boolean isInstalled(String appId) { return appId != null && installed.contains(appId); }

    boolean contains(String appId) { return appId != null && ids.contains(appId); }

    String root() { return ids.isEmpty() ? null : ids.get(0); }

    /**
     * Removes every occurrence of {@code appId} from the stack and collapses any newly
     * adjacent duplicate entries so consecutive stack entries remain distinct.
     */
    boolean removeApp(String appId) {
        if (appId == null || ids.isEmpty()) return false;
        boolean removed = false;
        ArrayList<String> compacted = new ArrayList<>(ids.size());
        for (String existing : ids) {
            if (appId.equals(existing)) {
                removed = true;
                continue;
            }
            if (compacted.isEmpty() || !existing.equals(compacted.get(compacted.size() - 1))) {
                compacted.add(existing);
            }
        }
        if (removed) {
            ids.clear();
            ids.addAll(compacted);
        }
        return removed;
    }

    void clear() { ids.clear(); }

    int size() { return ids.size(); }

    ArrayList<String> snapshot() { return new ArrayList<>(ids); }
}
