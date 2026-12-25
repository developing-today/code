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
    static final String MIME_ANY = "*/*";
    static final String MIME_IMAGE = "image/*";
    private static final Pattern IMAGE_ACCEPT =
            Pattern.compile("(?i)image/(?:\\*|[a-z0-9.+-]+)|\\.(?:png|jpe?g|gif|webp|avif)");
    private DocumentSelection() {}
    static boolean isImageAccept(String token) {
        return token != null && IMAGE_ACCEPT.matcher(token.trim()).matches();
    }
    static int maxCount(boolean multiple) {
        return multiple ? LIMIT : 1;
    }
    static boolean isWithinBounds(boolean multiple, int count) {
        return count >= 1 && count <= maxCount(multiple);
    }
    static int clampCount(boolean multiple, int count) {
        if (count <= 0) return 0;
        return Math.min(count, maxCount(multiple));
    }
    static List<String> normalizeAcceptTokens(String[] accept) {
        if (accept == null || accept.length == 0) return Collections.emptyList();
        LinkedHashSet<String> tokens = new LinkedHashSet<>();
        for (String value : accept) {
            if (value == null) continue;
            for (String raw : value.split(",", -1)) {
                String trimmed = raw.trim();
                if (!trimmed.isEmpty()) tokens.add(trimmed);
            }
        }
        return Collections.unmodifiableList(new ArrayList<>(tokens));
    }
    // Keep mixed imports (sprite packs, notebooks) unrestricted. Pages and profile
    // image inputs get a photo-focused document picker with the same URI grants.
    static String mimeType(String[] accept) {
        if (accept == null || accept.length == 0) return MIME_ANY;
        for (String value : accept) {
            if (value == null) return MIME_ANY;
            for (String type : value.split(",", -1)) {
                if (!isImageAccept(type)) {
                    return MIME_ANY;
                }
            }
        }
        return MIME_IMAGE;
    }
    static boolean isImageOnly(String[] accept) {
        return "image/*".equals(mimeType(accept));
    }
    static <T> List<T> collect(boolean multiple, int count, IntFunction<T> item, Predicate<T> readable) {
        if (item == null || readable == null || !isWithinBounds(multiple, count)) {
            return Collections.emptyList();
        }
        LinkedHashSet<T> accepted = new LinkedHashSet<>(Math.min(count, LIMIT) * 2);
        for (int i = 0; i < count; i++) {
            T value = item.apply(i);
            if (value == null || !readable.test(value)) return Collections.emptyList();
            accepted.add(value);
        }
        return Collections.unmodifiableList(new ArrayList<>(accepted));
    }
    static <T> List<T> collectReadablePrefix(boolean multiple, int count, IntFunction<T> item, Predicate<T> readable) {
        int bounded = clampCount(multiple, count);
        if (item == null || readable == null || bounded == 0) {
            return Collections.emptyList();
        }
        LinkedHashSet<T> accepted = new LinkedHashSet<>(bounded * 2);
        for (int i = 0; i < bounded; i++) {
            T value = item.apply(i);
            if (value != null && readable.test(value)) {
                accepted.add(value);
            }
        }
        return Collections.unmodifiableList(new ArrayList<>(accepted));
    }
    static String normalizedMimeType(String[] accept) {
        List<String> tokens = normalizeAcceptTokens(accept);
        if (tokens.isEmpty()) return MIME_ANY;
        for (String token : tokens) {
            if (!isImageAccept(token)) return MIME_ANY;
        }
        return MIME_IMAGE;
    }
    static boolean hasNormalizedImageOnly(String[] accept) {
        return MIME_IMAGE.equals(normalizedMimeType(accept));
    }
    static int excessCount(boolean multiple, int count) {
        if (count <= 0) return 0;
        return Math.max(0, count - maxCount(multiple));
    }
    static <T> int countUnreadable(boolean multiple, int count, IntFunction<T> item, Predicate<T> readable) {
        int bounded = clampCount(multiple, count);
        if (item == null || readable == null || bounded == 0) return 0;
        int unreadable = 0;
        for (int i = 0; i < bounded; i++) {
            T value = item.apply(i);
            if (value == null || !readable.test(value)) unreadable++;
        }
        return unreadable;
    }
    static <T> boolean allReadable(boolean multiple, int count, IntFunction<T> item, Predicate<T> readable) {
        return item != null && readable != null && isWithinBounds(multiple, count)
                && countUnreadable(multiple, count, item, readable) == 0;
    }
    static boolean hasAnyImageAccept(String[] accept) {
        for (String token : normalizeAcceptTokens(accept)) {
            if (isImageAccept(token)) return true;
        }
        return false;
    }
    static <T> boolean allReadable(boolean multiple, int count, IntFunction<T> item, Predicate<T> readable) {
        if (item == null || readable == null || !isWithinBounds(multiple, count)) {
            return false;
        }
        for (int i = 0; i < count; i++) {
            T value = item.apply(i);
            if (value == null || !readable.test(value)) return false;
        }
        return true;
    }
    static <T> int countReadable(boolean multiple, int count, IntFunction<T> item, Predicate<T> readable) {
        return collectReadablePrefix(multiple, count, item, readable).size();
    }
    static boolean hasAnyAcceptToken(String[] accept) {
        return !normalizeAcceptTokens(accept).isEmpty();
    }
    static boolean hasImageAccept(String[] accept) {
        for (String token : normalizeAcceptTokens(accept)) {
            if (isImageAccept(token)) return true;
        }
        return false;
    }
}
