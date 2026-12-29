package org.developingtoday.id;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** SDK-free fixture oracles for the reader-independent NDEF URI decoder. */
public final class NdefUriDecoderFixtureTest {
    private NdefUriDecoderFixtureTest() {}

    public static void main(String[] args) throws IOException {
        acceptsOneUnabridgedIdUriRecord();
        rejectsNoRecordAndMultipleRecords();
        rejectsUnsupportedRecordKinds();
        rejectsAbbreviatedSchemes();
        rejectsNonIdAndMalformedAddresses();
        rejectsOversizedAndMalformedUtf8Payloads();
        previewOmitsExtrasAndBoundsUntrustedText();
        handlesNullInputsBoundaryLengthsAndEmptyNamespaces();
        rejectsUnicodeFormatAndSpaceCharsAndPreservesDefensiveCopies();
        verifiesSharedIdUriFixtures();
        verifiesValueSemanticsAndDecodeSingle();
        verifiesResultAccessorsAndSafePreview();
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
        expectRejected(NdefUriDecoder.Rejection.NO_RECORD, NdefUriDecoder.decode(null));
        expectRejected(NdefUriDecoder.Rejection.NO_RECORD, NdefUriDecoder.decode(List.of()));
        expectRejected(NdefUriDecoder.Rejection.UNSUPPORTED_RECORD,
                NdefUriDecoder.decode(Collections.singletonList(null)));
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
        expectRejected(NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("id://example.test/?query=1")))));
        expectRejected(NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("id://example.test/#frag")))));
        expectRejected(NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("id://?host/ns")))));
        expectRejected(NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("id://#host/ns")))));
    }

    private static void rejectsOversizedAndMalformedUtf8Payloads() {
        // Oracle: the address limit is measured in UTF-8 bytes, matching the
        // existing ID URI parser's 8 KiB bound; malformed UTF-8 is not replaced.
        String prefix = "id://example.test/ns/";
        String exactUri = prefix + "x".repeat(NdefUriDecoder.MAX_ID_URI_BYTES - prefix.length());
        NdefUriDecoder.Result exactResult = NdefUriDecoder.decode(
                List.of(uriRecord((byte) 0, bytes(exactUri))));
        if (!(exactResult instanceof NdefUriDecoder.Candidate exactCandidate)
                || !exactCandidate.uriText().equals(exactUri)) {
            throw new AssertionError("exact MAX_ID_URI_BYTES payload should be accepted: " + exactResult);
        }

        byte[] oversized = bytes(exactUri + "x");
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
        if (!NdefUriDecoder.previewText(null).isEmpty()) {
            throw new AssertionError("null preview input must return empty string");
        }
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

    private static void handlesNullInputsBoundaryLengthsAndEmptyNamespaces() {
        expectRejected(NdefUriDecoder.Rejection.NO_RECORD, NdefUriDecoder.decode(null));
        expectRejected(
                NdefUriDecoder.Rejection.EMPTY_PAYLOAD,
                NdefUriDecoder.decode(List.of(new NdefUriDecoder.Record(
                        NdefUriDecoder.TNF_WELL_KNOWN, NdefUriDecoder.uriRecordType(), null))));
        expectRejected(
                NdefUriDecoder.Rejection.EMPTY_PAYLOAD,
                NdefUriDecoder.decode(List.of(new NdefUriDecoder.Record(
                        NdefUriDecoder.TNF_WELL_KNOWN, NdefUriDecoder.uriRecordType(), new byte[] {0}))));
        expectRejected(
                NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("id://example.test//item")))));
        expectRejected(
                NdefUriDecoder.Rejection.NOT_ID_URI,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes("id://example.test/ns/has space")))));

        String mixedCase = "ID://Example.Test/ns/CasePreserved";
        NdefUriDecoder.Result mixed = NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes(mixedCase))));
        if (!(mixed instanceof NdefUriDecoder.Candidate candidate)
                || !candidate.uriText().equals(mixedCase)) {
            throw new AssertionError("mixed-case id:// scheme must preserve exact spelling: " + mixed);
        }

        String prefix = "id://example.test/ns/";
        int pad = NdefUriDecoder.MAX_ID_URI_BYTES - prefix.length();
        String exactLimit = prefix + "a".repeat(pad);
        NdefUriDecoder.Result atLimit = NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes(exactLimit))));
        if (!(atLimit instanceof NdefUriDecoder.Candidate)) {
            throw new AssertionError("exact MAX_ID_URI_BYTES payload must be accepted: " + atLimit);
        }
        expectRejected(
                NdefUriDecoder.Rejection.TOO_LARGE,
                NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes(exactLimit + "b")))));

        if (!NdefUriDecoder.previewText(null).isEmpty()) {
            throw new AssertionError("previewText(null) must return empty string");
        }
    }

    private static void rejectsUnicodeFormatAndSpaceCharsAndPreservesDefensiveCopies() {
        // Oracle: Unicode space separators (NBSP) and format/bidi controls must be
        // rejected at the NDEF boundary rather than leaking past ASCII char checks.
        for (String bad : List.of(
                "id://example.test/ns/item\u00A0tail",
                "id://example.test/ns/item\u202Etxt",
                "id://example.test/ns/item\u200Bname",
                "\uFEFFid://example.test/ns/item")) {
            expectRejected(NdefUriDecoder.Rejection.NOT_ID_URI,
                    NdefUriDecoder.decode(List.of(uriRecord((byte) 0, bytes(bad)))));
        }

        // Oracle: previewText strips multi-@ userinfo and truncates cleanly on code points.
        String multiAt = NdefUriDecoder.previewText("id://alice@corp:secret@example.test/ns/item?k=v#frag");
        if (!"id://example.test/ns/item".equals(multiAt)) {
            throw new AssertionError("previewText must strip full userinfo up to last @: " + multiAt);
        }
        String astral = "id://example.test/ns/" + "\uD83D\uDE80".repeat(160);
        String truncated = NdefUriDecoder.previewText(astral);
        if (truncated.codePointCount(0, truncated.length()) != 161 || !truncated.endsWith("\u2026")) {
            throw new AssertionError("previewText must truncate by Unicode code points without splitting surrogates");
        }

        // Oracle: Record and uriRecordType defensively copy byte arrays.
        byte[] type = NdefUriDecoder.uriRecordType();
        byte[] payload = new byte[] {0, 'i', 'd', ':', '/', '/', 'a', '/', 'b'};
        NdefUriDecoder.Record record = new NdefUriDecoder.Record(NdefUriDecoder.TNF_WELL_KNOWN, type, payload);
        type[0] = 0x54;
        payload[0] = 0x03;
        byte[] exportedType = record.type();
        byte[] exportedPayload = record.payload();
        exportedType[0] = 0x00;
        exportedPayload[0] = 0x04;
        if (!(NdefUriDecoder.decode(List.of(record)) instanceof NdefUriDecoder.Candidate candidate)
                || !"id://a/b".equals(candidate.uriText())) {
            throw new AssertionError("Record defensive copy was violated");
        }
        if (NdefUriDecoder.uriRecordType()[0] != 0x55) {
            throw new AssertionError("uriRecordType must return a defensive copy");
        }
    }

    private static void verifiesSharedIdUriFixtures() throws IOException {
        Path fixturePath = Path.of("../uri/ndef-id-uri-fixtures.json");
        String json = Files.readString(fixturePath, StandardCharsets.UTF_8);
        @SuppressWarnings("unchecked")
        Map<String, Object> root = (Map<String, Object>) new JsonReader(json).parse();
        String schema = (String) root.get("schema");
        if (!"ndef-id-uri-fixtures/v1".equals(schema)) {
            throw new AssertionError("unexpected fixture schema: " + schema);
        }
        long maxBytes = ((Number) root.get("max_id_uri_bytes")).longValue();
        if (maxBytes != NdefUriDecoder.MAX_ID_URI_BYTES) {
            throw new AssertionError("max_id_uri_bytes mismatch: " + maxBytes);
        }
        @SuppressWarnings("unchecked")
        List<Map<String, Object>> cases = (List<Map<String, Object>>) root.get("cases");
        if (cases == null || cases.isEmpty()) {
            throw new AssertionError("shared id:// fixture list must be non-empty");
        }
        for (Map<String, Object> row : cases) {
            String name = (String) row.get("name");
            String uri = (String) row.get("uri");
            boolean accepts = (Boolean) row.get("ndef_accepts");
            String rejection = (String) row.get("ndef_rejection");
            NdefUriDecoder.Result result = NdefUriDecoder.decode(
                    List.of(uriRecord((byte) 0, bytes(uri))));
            if (accepts) {
                if (rejection != null) {
                    throw new AssertionError(name + ": accepted row must have null ndef_rejection");
                }
                if (!(result instanceof NdefUriDecoder.Candidate candidate)
                        || !candidate.uriText().equals(uri)) {
                    throw new AssertionError(name + ": expected Candidate for " + uri + " but got " + result);
                }
            } else {
                NdefUriDecoder.Rejection expected = NdefUriDecoder.Rejection.valueOf(rejection);
                if (!(result instanceof NdefUriDecoder.Rejected rejected)
                        || rejected.reason() != expected) {
                    throw new AssertionError(name + ": expected " + expected + " but got " + result);
                }
            }
        }
    }

    private static void verifiesValueSemanticsAndDecodeSingle() {
        String uri = "id://user:secret@example.test/ns/item?token=hidden#frag";
        NdefUriDecoder.Record r1 = uriRecord((byte) 0, bytes(uri));
        NdefUriDecoder.Record r2 = uriRecord((byte) 0, bytes(uri));
        if (!r1.equals(r2) || r1.hashCode() != r2.hashCode()) {
            throw new AssertionError("identical Record values must be equal with matching hashCode");
        }
        NdefUriDecoder.Result single = NdefUriDecoder.decodeSingle(r1);
        NdefUriDecoder.Result listRes = NdefUriDecoder.decode(Collections.singletonList(r2));
        if (!single.equals(listRes) || single.hashCode() != listRes.hashCode()) {
            throw new AssertionError("decodeSingle must match decode(singletonList(record)): " + single);
        }
        String text = single.toString();
        if (text.contains("secret") || text.contains("hidden") || !text.contains("id://example.test/ns/item")) {
            throw new AssertionError("Candidate.toString must redact secrets via previewText: " + text);
        }
        NdefUriDecoder.Result nullSingle = NdefUriDecoder.decodeSingle(null);
        NdefUriDecoder.Rejected expectedNoRecord = new NdefUriDecoder.Rejected(NdefUriDecoder.Rejection.NO_RECORD);
        if (!expectedNoRecord.equals(nullSingle) || !expectedNoRecord.toString().equals("Rejected[NO_RECORD]")) {
            throw new AssertionError("decodeSingle(null) must yield Rejected[NO_RECORD]: " + nullSingle);
        }
    }

    private static void verifiesResultAccessorsAndSafePreview() {
        String uri = "id://alice:secret@example.test/ns/item?token=hidden#frag";
        NdefUriDecoder.Record record = NdefUriDecoder.createIdUriRecord(uri);
        NdefUriDecoder.Result ok = NdefUriDecoder.decodeSingle(record);
        if (!ok.isCandidate()
                || ok.isRejected()
                || !uri.equals(ok.candidateUriOrNull())
                || ok.rejectionOrNull() != null
                || !"id://example.test/ns/item".equals(ok.safePreview())
                || !"id://example.test/ns/item".equals(NdefUriDecoder.safePreview(uri))) {
            throw new AssertionError("Result candidate accessors and safePreview mismatch: " + ok);
        }

        NdefUriDecoder.Result bad = NdefUriDecoder.decodeSingle(null);
        if (bad.isCandidate()
                || !bad.isRejected()
                || bad.candidateUriOrNull() != null
                || bad.rejectionOrNull() != NdefUriDecoder.Rejection.NO_RECORD
                || !bad.safePreview().isEmpty()) {
            throw new AssertionError("Result rejected accessors mismatch: " + bad);
        }

        if (!NdefUriDecoder.isIdUriCandidate("id://example.test/ns/item")
                || NdefUriDecoder.isIdUriCandidate(null)
                || NdefUriDecoder.isIdUriCandidate("https://example.test/ns/item")) {
            throw new AssertionError("isIdUriCandidate failed basic shape checks");
        }
    }

    /** Minimal dependency-free RFC 8259 JSON parser for fixture files. */
    private static final class JsonReader {
        private final String input;
        private int pos;

        JsonReader(String input) {
            this.input = input;
        }

        Object parse() {
            skipWhitespace();
            Object value = readValue();
            skipWhitespace();
            if (pos != input.length()) {
                throw new IllegalArgumentException("trailing JSON content at index " + pos);
            }
            return value;
        }

        private Object readValue() {
            skipWhitespace();
            if (pos >= input.length()) {
                throw new IllegalArgumentException("unexpected end of JSON");
            }
            char ch = input.charAt(pos);
            return switch (ch) {
                case '{' -> readObject();
                case '[' -> readArray();
                case '"' -> readString();
                case 't' -> readLiteral("true", Boolean.TRUE);
                case 'f' -> readLiteral("false", Boolean.FALSE);
                case 'n' -> readLiteral("null", null);
                default -> {
                    if (ch == '-' || (ch >= '0' && ch <= '9')) {
                        yield readInteger();
                    }
                    throw new IllegalArgumentException("unexpected JSON char '" + ch + "' at " + pos);
                }
            };
        }

        private Map<String, Object> readObject() {
            expect('{');
            Map<String, Object> map = new LinkedHashMap<>();
            skipWhitespace();
            if (peek('}')) {
                pos++;
                return map;
            }
            while (true) {
                skipWhitespace();
                String key = readString();
                skipWhitespace();
                expect(':');
                Object value = readValue();
                map.put(key, value);
                skipWhitespace();
                if (peek('}')) {
                    pos++;
                    return map;
                }
                expect(',');
            }
        }

        private List<Object> readArray() {
            expect('[');
            List<Object> list = new ArrayList<>();
            skipWhitespace();
            if (peek(']')) {
                pos++;
                return list;
            }
            while (true) {
                list.add(readValue());
                skipWhitespace();
                if (peek(']')) {
                    pos++;
                    return list;
                }
                expect(',');
            }
        }

        private String readString() {
            expect('"');
            StringBuilder out = new StringBuilder();
            while (pos < input.length()) {
                char ch = input.charAt(pos++);
                if (ch == '"') {
                    return out.toString();
                }
                if (ch == '\\') {
                    if (pos >= input.length()) {
                        throw new IllegalArgumentException("unterminated escape at " + pos);
                    }
                    char esc = input.charAt(pos++);
                    switch (esc) {
                        case '"', '\\', '/' -> out.append(esc);
                        case 'b' -> out.append('\b');
                        case 'f' -> out.append('\f');
                        case 'n' -> out.append('\n');
                        case 'r' -> out.append('\r');
                        case 't' -> out.append('\t');
                        case 'u' -> {
                            if (pos + 4 > input.length()) {
                                throw new IllegalArgumentException("truncated \\u escape at " + pos);
                            }
                            out.append((char) Integer.parseInt(input.substring(pos, pos + 4), 16));
                            pos += 4;
                        }
                        default -> throw new IllegalArgumentException("invalid escape \\" + esc);
                    }
                } else {
                    out.append(ch);
                }
            }
            throw new IllegalArgumentException("unterminated JSON string");
        }

        private Long readInteger() {
            int start = pos;
            if (peek('-')) {
                pos++;
            }
            while (pos < input.length() && Character.isDigit(input.charAt(pos))) {
                pos++;
            }
            return Long.parseLong(input.substring(start, pos));
        }

        private Object readLiteral(String literal, Object value) {
            if (!input.startsWith(literal, pos)) {
                throw new IllegalArgumentException("expected " + literal + " at " + pos);
            }
            pos += literal.length();
            return value;
        }

        private void skipWhitespace() {
            while (pos < input.length()) {
                char ch = input.charAt(pos);
                if (ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n') {
                    pos++;
                } else {
                    break;
                }
            }
        }

        private boolean peek(char ch) {
            return pos < input.length() && input.charAt(pos) == ch;
        }

        private void expect(char ch) {
            if (!peek(ch)) {
                throw new IllegalArgumentException("expected '" + ch + "' at " + pos);
            }
            pos++;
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
