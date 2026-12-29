package org.developingtoday.id;

import java.util.Arrays;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.List;
import java.util.Objects;

/** Reader-independent NDEF URI boundary for the Android shell (#21845). */
public final class NdefUriDecoder {
    public static final short TNF_WELL_KNOWN = 1;
    private static final byte[] RTD_URI = new byte[] {0x55};
    public static final int MAX_ID_URI_BYTES = 8 * 1024;

    private NdefUriDecoder() {}

    public static byte[] uriRecordType() {
        return RTD_URI.clone();
    }

    public enum Rejection {
        NO_RECORD,
        MULTIPLE_RECORDS,
        UNSUPPORTED_RECORD,
        EMPTY_PAYLOAD,
        UNSUPPORTED_URI_PREFIX,
        TOO_LARGE,
        INVALID_UTF8,
        NOT_ID_URI
    }

    public interface Result {
        default boolean isCandidate() {
            return this instanceof Candidate;
        }

        default boolean isRejected() {
            return this instanceof Rejected;
        }

        /** Return the untrusted candidate URI text, or {@code null} when rejected. */
        default String candidateUriOrNull() {
            return this instanceof Candidate ? ((Candidate) this).uriText() : null;
        }

        /** Return the typed refusal reason, or {@code null} when this is a candidate. */
        default Rejection rejectionOrNull() {
            return this instanceof Rejected ? ((Rejected) this).reason() : null;
        }

        /** Return a redacted, bounded display preview for a candidate, or {@code ""} when rejected. */
        default String safePreview() {
            return this instanceof Candidate ? previewText(((Candidate) this).uriText()) : "";
        }
    }

    /** Untrusted URI text to pass to the existing ID URI parser before preview. */
    public static final class Candidate implements Result {
        private final String uriText;

        public Candidate(String uriText) {
            this.uriText = uriText;
        }

        public String uriText() {
            return uriText;
        }

        @Override
        public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof Candidate)) return false;
            Candidate that = (Candidate) other;
            return Objects.equals(uriText, that.uriText);
        }

        @Override
        public int hashCode() {
            return Objects.hash(uriText);
        }

        @Override
        public String toString() {
            return "Candidate[" + previewText(uriText) + "]";
        }
    }

    /** A typed refusal; no navigation or preview action is performed here. */
    public static final class Rejected implements Result {
        private final Rejection reason;

        public Rejected(Rejection reason) {
            this.reason = reason;
        }

        public Rejection reason() {
            return reason;
        }

        @Override
        public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof Rejected)) return false;
            Rejected that = (Rejected) other;
            return reason == that.reason;
        }

        @Override
        public int hashCode() {
            return Objects.hash(reason);
        }

        @Override
        public String toString() {
            return "Rejected[" + reason + "]";
        }
    }

    /** Only the NDEF fields relevant to URI decoding cross this boundary. */
    public static final class Record {
        private final short tnf;
        private final byte[] type;
        private final byte[] payload;

        public Record(short tnf, byte[] type, byte[] payload) {
            this.tnf = tnf;
            this.type = type == null ? null : type.clone();
            this.payload = payload == null ? null : payload.clone();
        }

        public short tnf() {
            return tnf;
        }

        public byte[] type() {
            return type == null ? null : type.clone();
        }

        public byte[] payload() {
            return payload == null ? null : payload.clone();
        }

        @Override
        public boolean equals(Object other) {
            if (this == other) return true;
            if (!(other instanceof Record)) return false;
            Record that = (Record) other;
            return tnf == that.tnf
                    && Arrays.equals(type, that.type)
                    && Arrays.equals(payload, that.payload);
        }

        @Override
        public int hashCode() {
            int result = Objects.hash(tnf);
            result = 31 * result + Arrays.hashCode(type);
            result = 31 * result + Arrays.hashCode(payload);
            return result;
        }

        @Override
        public String toString() {
            int payloadLen = payload == null ? -1 : payload.length;
            return "Record[tnf=" + tnf + ", typeLen=" + (type == null ? -1 : type.length)
                    + ", payloadLen=" + payloadLen + "]";
        }
    }

    /** Convenience wrapper for decoding a single NDEF record without allocating a list for null. */
    public static Result decodeSingle(Record record) {
        if (record == null) {
            return new Rejected(Rejection.NO_RECORD);
        }
        return decode(Collections.singletonList(record));
    }

    /** Return true iff {@code uriText} is non-null, within byte bounds, and has a valid {@code id://} shape. */
    public static boolean isIdUriCandidate(String uriText) {
        if (uriText == null) {
            return false;
        }
        byte[] utf8 = uriText.getBytes(StandardCharsets.UTF_8);
        return utf8.length <= MAX_ID_URI_BYTES && hasIdUriShape(uriText);
    }

    /** Build a well-known RTD_URI NDEF record carrying {@code uriText} with the 0x00 full-URI prefix. */
    public static Record createIdUriRecord(String uriText) {
        if (uriText == null) {
            throw new IllegalArgumentException("uriText must not be null");
        }
        byte[] utf8 = uriText.getBytes(StandardCharsets.UTF_8);
        if (utf8.length > MAX_ID_URI_BYTES) {
            throw new IllegalArgumentException("uriText exceeds MAX_ID_URI_BYTES");
        }
        byte[] payload = new byte[utf8.length + 1];
        payload[0] = 0x00;
        System.arraycopy(utf8, 0, payload, 1, utf8.length);
        return new Record(TNF_WELL_KNOWN, RTD_URI, payload);
    }

    public static Result decode(List<Record> records) {
        if (records == null || records.isEmpty()) {
            return new Rejected(Rejection.NO_RECORD);
        }
        if (records.size() != 1) {
            return new Rejected(Rejection.MULTIPLE_RECORDS);
        }
        Record record = records.get(0);
        if (record == null || record.tnf() != TNF_WELL_KNOWN
                || !Arrays.equals(record.type(), RTD_URI)) {
            return new Rejected(Rejection.UNSUPPORTED_RECORD);
        }
        byte[] payload = record.payload();
        if (payload == null || payload.length < 2) {
            return new Rejected(Rejection.EMPTY_PAYLOAD);
        }
        int uriLength = payload.length - 1;
        if (uriLength > MAX_ID_URI_BYTES) {
            return new Rejected(Rejection.TOO_LARGE);
        }
        // The URI RTD's 0x00 identifier means the payload contains the
        // complete URI. Other identifiers abbreviate schemes such as http
        // and https; none represents id://, so accepting one would be
        // ambiguous and risks handing another scheme to a viewer.
        if ((payload[0] & 0xff) != 0) {
            return new Rejected(Rejection.UNSUPPORTED_URI_PREFIX);
        }
        final String uriText;
        try {
            uriText = StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(payload, 1, uriLength))
                    .toString();
        } catch (CharacterCodingException invalidUtf8) {
            return new Rejected(Rejection.INVALID_UTF8);
        }
        if (!hasIdUriShape(uriText)) {
            return new Rejected(Rejection.NOT_ID_URI);
        }
        // Keep the spelling intact. The existing ID URI parser owns
        // canonicalization and full syntax validation; this value is not
        // itself permission to preview or navigate anywhere.
        return new Candidate(uriText);
    }

    /** Public safe display preview for UI layers: omits userinfo, query, fragment, and control chars. */
    public static String safePreview(String uriText) {
        return previewText(uriText);
    }

    /** Plain text only: omit URI extras and bound text from a scanned tag. */
    static String previewText(String uriText) {
        if (uriText == null) {
            return "";
        }
        int end = uriText.length();
        for (char marker : new char[]{'?', '#'}) {
            int found = uriText.indexOf(marker);
            if (found >= 0) end = Math.min(end, found);
        }
        String display = uriText.substring(0, end);
        int separator = display.indexOf("://");
        if (separator >= 0) {
            int authorityStart = separator + 3;
            int slash = display.indexOf('/', authorityStart);
            int at = display.lastIndexOf('@', slash < 0 ? display.length() - 1 : slash - 1);
            if (at >= authorityStart) display = display.substring(0, authorityStart) + display.substring(at + 1);
        }
        int limit = Math.min(display.codePointCount(0, display.length()), 160);
        int stop = display.offsetByCodePoints(0, limit);
        StringBuilder safe = new StringBuilder(stop + 1);
        display.substring(0, stop).codePoints().forEach(cp -> {
            if (Character.isISOControl(cp) || Character.getType(cp) == Character.FORMAT) {
                safe.append('\uFFFD');
            } else {
                safe.appendCodePoint(cp);
            }
        });
        if (stop < display.length()) safe.append('\u2026');
        return safe.toString();
    }

    private static boolean hasIdUriShape(String uriText) {
        if (!uriText.regionMatches(true, 0, "id://", 0, 5)) {
            return false;
        }
        for (int i = 0; i < uriText.length(); ) {
            int cp = uriText.codePointAt(i);
            if (Character.isISOControl(cp)
                    || Character.isWhitespace(cp)
                    || Character.isSpaceChar(cp)
                    || Character.getType(cp) == Character.FORMAT) {
                return false;
            }
            i += Character.charCount(cp);
        }
        String rest = uriText.substring(5);
        int extra = rest.length();
        for (char marker : new char[]{'?', '#'}) {
            int found = rest.indexOf(marker);
            if (found >= 0) {
                extra = Math.min(extra, found);
            }
        }
        rest = rest.substring(0, extra);
        int slash = rest.indexOf('/');
        if (slash <= 0 || slash == rest.length() - 1) {
            return false;
        }
        int namespaceEnd = rest.indexOf('/', slash + 1);
        String namespace = namespaceEnd < 0
                ? rest.substring(slash + 1)
                : rest.substring(slash + 1, namespaceEnd);
        return !namespace.isEmpty();
    }
}
