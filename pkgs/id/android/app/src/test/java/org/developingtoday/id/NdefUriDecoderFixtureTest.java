package org.developingtoday.id;

import java.nio.charset.StandardCharsets;
import java.util.List;

/** SDK-free fixture oracles for the reader-independent NDEF URI decoder. */
public final class NdefUriDecoderFixtureTest {
    private NdefUriDecoderFixtureTest() {}

    public static void main(String[] args) {
        acceptsOneUnabridgedIdUriRecord();
        rejectsNoRecordAndMultipleRecords();
        rejectsUnsupportedRecordKinds();
        rejectsAbbreviatedSchemes();
        rejectsNonIdAndMalformedAddresses();
        rejectsOversizedAndMalformedUtf8Payloads();
        previewOmitsExtrasAndBoundsUntrustedText();
        System.out.println("PASS: Android NDEF URI fixtures");
    }

    private static void acceptsOneUnabridgedIdUriRecord() {
        String uri = "id://example.test/objects/notebook-7";
        NdefUriDecoder.Record record = uriRecord((byte) 0, uri.getBytes(StandardCharsets.UTF_8));

        NdefUriDecoder.Result result = NdefUriDecoder.decode(List.of(record));

        // Oracle: the one-record fixture yields the same complete URI text
        // for the existing ID URI parser; the decoder performs no navigation.
        if (!(result instanceof NdefUriDecoder.Candidate candidate)
                || !candidate.uriText().equals(uri)) {
            throw new AssertionError("one unabridged id:// URI should become a parser candidate: " + result);
        }
    }

    private static void rejectsNoRecordAndMultipleRecords() {
        // Oracle: a scan must resolve one record, never an empty or
        // multi-record message whose target is ambiguous.
        expectRejected(NdefUriDecoder.Rejection.NO_RECORD, NdefUriDecoder.decode(List.of()));
        NdefUriDecoder.Record one = uriRecord((byte) 0, bytes("id://example.test/ns/object"));
        NdefUriDecoder.Record two = uriRecord((byte) 0, bytes("id://example.test/ns/other"));
        expectRejected(NdefUriDecoder.Rejection.MULTIPLE_RECORDS,
                NdefUriDecoder.decode(List.of(one, two)));
    }

    private static void rejectsUnsupportedRecordKinds() {
        // Oracle: only the NFC Forum Well Known URI RTD is accepted; a
        // text record or an external/application record cannot be guessed.
        NdefUriDecoder.Record text = new NdefUriDecoder.Record(
                NdefUriDecoder.TNF_WELL_KNOWN, new byte[] {0x54}, bytes("id://example.test/ns/x"));
        expectRejected(NdefUriDecoder.Rejection.UNSUPPORTED_RECORD,
                NdefUriDecoder.decode(List.of(text)));
        NdefUriDecoder.Record external = new NdefUriDecoder.Record(
                (short) 4, new byte[] {0x55}, bytes("id://example.test/ns/x"));
        expectRejected(NdefUriDecoder.Rejection.UNSUPPORTED_RECORD,
                NdefUriDecoder.decode(List.of(external)));
    }

    private static void rejectsAbbreviatedSchemes() {
        // Oracle: only identifier code 0 is unabridged. URI RTD prefix codes
        // describe other schemes, none of which denotes id://.
        expectRejected(NdefUriDecoder.Rejection.UNSUPPORTED_URI_PREFIX,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 3, bytes("example.test/ns/x")))));
    }

    private static void rejectsNonIdAndMalformedAddresses() {
        // Oracle: text that is not an id:// hierarchical address is never
        // returned as a candidate for preview.
        expectRejected(NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("https://example.test/ns/x")))));
        expectRejected(NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("id://example.test")))));
        expectRejected(NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("id://example.test/")))));
    }

    private static void rejectsOversizedAndMalformedUtf8Payloads() {
        // Oracle: the address limit is measured in UTF-8 bytes, matching the
        // existing ID URI parser's 8 KiB bound; malformed UTF-8 is not replaced.
        byte[] oversized = bytes("id://example.test/ns/" + "x".repeat(NdefUriDecoder.MAX_ID_URI_BYTES));
        expectRejected(NdefUriDecoder.Rejection.TOO_LARGE,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, oversized))));

        byte[] malformed = new byte[] {
                'i', 'd', ':', '/', '/', 'h', '/', 'n', 's', '/', (byte) 0xc3
        };
        expectRejected(NdefUriDecoder.Rejection.INVALID_UTF8,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, malformed))));
        expectRejected(NdefUriDecoder.Rejection.EMPTY_PAYLOAD,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, new byte[0]))));
    }

    private static void previewOmitsExtrasAndBoundsUntrustedText() {
        String plain = "id://example.test/ns/item";
        if (!NdefUriDecoder.previewText(plain).equals(plain)
                || !NdefUriDecoder.previewText(plain + "?key=hidden#fragment").equals(plain)
                || !NdefUriDecoder.previewText("id://user:secret@example.test/ns/item").equals(plain)
                || !NdefUriDecoder.previewText(plain + "\u202E").equals(plain + "\uFFFD")) {
            throw new AssertionError("NDEF preview must be plain, redacted display text");
        }
        String longText = NdefUriDecoder.previewText(plain + "x".repeat(200));
        if (longText.length() != 161 || !longText.endsWith("\u2026")) {
            throw new AssertionError("oversized preview must end in an ellipsis");
        }
    }

    private static byte[] bytes(String text) {
        return text.getBytes(StandardCharsets.UTF_8);
    }

    private static void expectRejected(NdefUriDecoder.Rejection expected, NdefUriDecoder.Result result) {
        // Oracle: each invalid NDEF fixture maps to its named refusal class.
        if (!(result instanceof NdefUriDecoder.Rejected rejected) || rejected.reason() != expected) {
            throw new AssertionError("expected " + expected + " but got " + result);
        }
    }

    private static NdefUriDecoder.Record uriRecord(byte prefix, byte[] uriBytes) {
        byte[] payload = new byte[uriBytes.length + 1];
        payload[0] = prefix;
        System.arraycopy(uriBytes, 0, payload, 1, uriBytes.length);
        return new NdefUriDecoder.Record(
                NdefUriDecoder.TNF_WELL_KNOWN,
                NdefUriDecoder.uriRecordType(),
                payload);
    }
}
