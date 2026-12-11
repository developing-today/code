package org.developingtoday.id;

import java.nio.charset.StandardCharsets;
import java.util.List;

/** SDK-free fixture oracles for the reader-independent NDEF URI decoder. */
public final class NdefUriDecoderFixtureTest {
    private NdefUriDecoderFixtureTest() {}

    public static void main(String[] args) {
        acceptsOneUnabridgedIdUriRecord();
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

    private static NdefUriDecoder.Record uriRecord(byte prefix, byte[] uriBytes) {
        byte[] payload = new byte[uriBytes.length + 1];
        payload[0] = prefix;
        System.arraycopy(uriBytes, 0, payload, 1, uriBytes.length);
        return new NdefUriDecoder.Record(
                NdefUriDecoder.TNF_WELL_KNOWN,
                NdefUriDecoder.RTD_URI.clone(),
                payload);
    }
}
