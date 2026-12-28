use tubao_nghien_core::offsets::{byte_to_utf16, utf16_to_byte};

#[test]
fn vietnamese_precomposed() {
    let s = "Tiếng Việt";
    // "Ti" + "ế" (3 bytes, 1 unit)
    assert_eq!(utf16_to_byte(s, 3), 5);
    assert_eq!(byte_to_utf16(s, 5), 3);
    assert_eq!(byte_to_utf16(s, s.len()), 10);
}

#[test]
fn decomposed_keeps_each_mark() {
    // e + combining circumflex + combining acute
    let s = "e\u{302}\u{301}x";
    assert_eq!(utf16_to_byte(s, 1), 1);
    assert_eq!(utf16_to_byte(s, 3), 5);
    assert_eq!(byte_to_utf16(s, 3), 2);
}

#[test]
fn surrogate_pairs() {
    let s = "a😀b";
    assert_eq!(utf16_to_byte(s, 3), 5);
    assert_eq!(utf16_to_byte(s, 2), 1, "inside the pair rounds down");
    assert_eq!(byte_to_utf16(s, 5), 3);
    assert_eq!(utf16_to_byte(s, 99), s.len());
}
