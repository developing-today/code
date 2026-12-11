package org.developingtoday.id;

import java.util.List;

/** Reader-independent NDEF URI boundary for the Android shell (#21845). */
public final class NdefUriDecoder {
    public static final short TNF_WELL_KNOWN = 1;
    public static final byte[] RTD_URI = new byte[] {0x55};
    public static final int MAX_ID_URI_BYTES = 8 * 1024;

    private NdefUriDecoder() {}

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

    public sealed interface Result permits Candidate, Rejected {}

    /** Untrusted URI text to pass to the existing ID URI parser before preview. */
    public record Candidate(String uriText) implements Result {}

    /** A typed refusal; no navigation or preview action is performed here. */
    public record Rejected(Rejection reason) implements Result {}

    /** Only the NDEF fields relevant to URI decoding cross this boundary. */
    public record Record(short tnf, byte[] type, byte[] payload) {}

    public static Result decode(List<Record> records) {
        return new Rejected(Rejection.UNSUPPORTED_RECORD);
    }
}
