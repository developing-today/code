package today.developing.id.launchpad;

/** The viewer opens edge to edge. Only Back reveals the Android toolbar.
 * Keep the choice through a reload or a fragment change within the page. */
final class ViewerControlsVisibility {
    static final boolean START_FULL = true;

    private ViewerControlsVisibility() {}

    static boolean newPage(String previous, String next) {
        if (previous == null || next == null) return false;
        return !document(previous).equals(document(next));
    }

    private static String document(String url) {
        int hash = url.indexOf('#');
        return hash < 0 ? url : url.substring(0, hash);
    }
}
