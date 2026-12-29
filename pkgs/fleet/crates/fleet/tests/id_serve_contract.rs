#![cfg(feature = "id")]

use fleet::id_serve::{
    CBOR_PROTOCOL, CHUNK_SIZE, CONVERSION_THRESHOLD, DEFAULT_BIND, ENVELOPE_VERSION,
    EXIT_NO_CREDENTIALS, EXIT_SERVE, EXIT_USAGE, EnvelopeKind, MSGPACK_PROTOCOL,
    SESSION_EVENT_KIND, WireFormat,
};

#[test]
fn id_serve_protocol_and_wire_constants_are_pinned() {
    assert_eq!(CBOR_PROTOCOL, "fleet-id-cbor-v1");
    assert_eq!(MSGPACK_PROTOCOL, "fleet-id-msgpack-v1");
    assert_eq!(ENVELOPE_VERSION, 1);
    assert_eq!(CONVERSION_THRESHOLD, 1024 * 1024);
    assert_eq!(CHUNK_SIZE, 256 * 1024);
    assert_eq!(DEFAULT_BIND, "127.0.0.1:9473");
    assert_eq!(SESSION_EVENT_KIND, EnvelopeKind::Resp);

    assert_eq!(WireFormat::Cbor.protocol(), CBOR_PROTOCOL);
    assert_eq!(WireFormat::Msgpack.protocol(), MSGPACK_PROTOCOL);

    assert_eq!(EXIT_USAGE, 2);
    assert_eq!(EXIT_NO_CREDENTIALS, 3);
    assert_eq!(EXIT_SERVE, 4);
}
