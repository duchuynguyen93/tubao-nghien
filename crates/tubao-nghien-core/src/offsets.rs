//! macOS counts text in UTF-16 code units, Rust in UTF-8 bytes.

/// The byte offset of UTF-16 offset `units` in `s`. Past the end gives the length; inside a
/// surrogate pair gives the start of that character.
pub fn utf16_to_byte(s: &str, units: usize) -> usize {
    let mut seen = 0;
    for (byte, c) in s.char_indices() {
        if seen + c.len_utf16() > units {
            return byte;
        }
        seen += c.len_utf16();
    }
    s.len()
}

/// The UTF-16 offset of byte offset `byte` in `s`. Inside a character counts up to its start.
pub fn byte_to_utf16(s: &str, byte: usize) -> usize {
    s.char_indices().take_while(|(i, c)| i + c.len_utf8() <= byte).map(|(_, c)| c.len_utf16()).sum()
}
