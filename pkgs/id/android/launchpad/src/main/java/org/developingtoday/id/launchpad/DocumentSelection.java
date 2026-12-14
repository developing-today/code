package org.developingtoday.id.launchpad;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.function.IntFunction;
import java.util.function.Predicate;

/** Deliver a bounded, ordered selection only if every document has a read grant. */
final class DocumentSelection {
    static final int LIMIT = 500;

    private DocumentSelection() {}

    static <T> List<T> collect(boolean multiple, int count, IntFunction<T> item, Predicate<T> readable) {
        if (count < 1 || count > (multiple ? LIMIT : 1)) return Collections.emptyList();
        LinkedHashSet<T> accepted = new LinkedHashSet<>();
        for (int i = 0; i < count; i++) {
            T value = item.apply(i);
            if (value == null || !readable.test(value)) return Collections.emptyList();
            accepted.add(value);
        }
        return new ArrayList<>(accepted);
    }
}
