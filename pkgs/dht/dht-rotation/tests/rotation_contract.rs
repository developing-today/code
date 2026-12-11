use dht_rotation::derive;

#[test]
fn derive_is_deterministic_and_matches_legacy_vector() {
    let topic = [0x11; 32];
    let minute = 0x0102_0304_0506_0708;
    let secret = [0x22; 32];
    let expected = [
        0x70, 0xf6, 0xbe, 0x26, 0xf8, 0x91, 0x27, 0xd2, 0xba, 0x46, 0x9b, 0x80, 0x58, 0xe3, 0x37,
        0x17, 0x02, 0x6b, 0x27, 0x4c, 0x01, 0x49, 0xe3, 0x2e, 0x1f, 0x2b, 0x0a, 0xb3, 0x42, 0x3c,
        0x70, 0xf1,
    ];
    let first = derive(topic, minute, secret);
    let second = derive(topic, minute, secret);
    assert_eq!(first, expected);
    assert_eq!(first, second);
}

#[test]
fn derive_separates_topic_minute_and_secret_inputs() {
    let base = derive([0x01; 32], 100, [0x02; 32]);
    assert_ne!(base, derive([0x03; 32], 100, [0x02; 32]));
    assert_ne!(base, derive([0x01; 32], 101, [0x02; 32]));
    assert_ne!(base, derive([0x01; 32], 100, [0x04; 32]));
}
