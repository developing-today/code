package today.developing.id.launchpad;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.function.IntFunction;
import java.util.function.Predicate;
import java.util.regex.Pattern;

/** Deliver a bounded, ordered selection only if every document has a read grant. */
final class DocumentSelection {
    static final int LIMIT = 500;
    private static final Pattern IMAGE_ACCEPT =
            Pattern.compile("(?i)image/(?:\\*|[a-z0-9.+-]+)|\\.(?:png|jpe?g|gif|webp|avif)");

    private DocumentSelection() {}

    // Keep mixed imports (sprite packs, notebooks) unrestricted. Pages and profile
    // image inputs get a photo-focused document picker with the same URI grants.
    static String mimeType(String[] accept) {
        if (accept == null || accept.length == 0) return "*/*";
        for (String value : accept) {
            if (value == null) return "*/*";
            for (String type : value.split(",", -1)) {
                if (!IMAGE_ACCEPT.matcher(type.trim()).matches()) {
                    return "*/*";
                }
            }
        }
        return "image/*";
    }

    static boolean isImageOnly(String[] accept) {
        return "image/*".equals(mimeType(accept));
    }

    static int maxCount(boolean multiple) {
        return multiple ? LIMIT : 1;
    }

    static <T> List<T> collect(boolean multiple, int count, IntFunction<T> item, Predicate<T> readable) {
        if (item == null || readable == null || count < 1 || count > maxCount(multiple)) {
            return Collections.emptyList();
        }
        LinkedHashSet<T> accepted = new LinkedHashSet<>();
        for (int i = 0; i < count; i++) {
            T value = item.apply(i);
            if (value == null || !readable.test(value)) return Collections.emptyList();
            accepted.add(value);
        }
        return Collections.unmodifiableList(new ArrayList<>(accepted));
    }
}
