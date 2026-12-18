//! How much room text takes up in a fixed-width terminal.

/// The cells a string occupies, which is not its character count.
pub fn display_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

/// A good-enough width test: CJK unified ideographs, kana, hangul and fullwidth punctuation
/// count as two cells, combining marks as none, everything else as one. No attempt is made to
/// cover the whole Unicode East Asian Width table — that would need a range table of several
/// KB, and all this is for is keeping one terminal table from drifting.
pub fn char_width(c: char) -> usize {
    let cp = c as u32;

    // Combining marks occupy no cell of their own: they are drawn onto the character before
    // them. macOS matters here specifically — HFS+ and APFS hand back decomposed (NFD)
    // filenames, so a directory called "café" arrives as five chars, not four, and counting
    // it as five is a column of drift on the one platform that produces it.
    let combining = (0x0300..=0x036F).contains(&cp)  // Combining Diacritical Marks
        || (0x1AB0..=0x1AFF).contains(&cp)
        || (0x1DC0..=0x1DFF).contains(&cp)
        || (0x20D0..=0x20FF).contains(&cp)           // Combining Marks for Symbols
        || (0xFE00..=0xFE0F).contains(&cp)           // Variation selectors
        || (0xFE20..=0xFE2F).contains(&cp)
        || cp == 0x200D; // zero-width joiner, which is what holds an emoji sequence together
    if combining {
        return 0;
    }

    let wide = (0x1100..=0x115F).contains(&cp)      // Hangul Jamo
        || (0x2E80..=0xA4CF).contains(&cp)          // CJK Radicals … Yi
        || (0xAC00..=0xD7A3).contains(&cp)          // Hangul Syllables
        || (0xF900..=0xFAFF).contains(&cp)          // CJK Compatibility Ideographs
        || (0xFE30..=0xFE6F).contains(&cp)          // CJK Compatibility Forms
        || (0xFF00..=0xFF60).contains(&cp)          // Fullwidth ASCII
        || (0xFFE0..=0xFFE6).contains(&cp)
        // Emoji. The old single 1F300..=1F9FF sweep swallowed 1F300..1F5FF wholesale, which
        // holds a good deal of narrow symbol-like material, and stopped short of the ranges
        // added since Unicode 12.
        || (0x1F300..=0x1F320).contains(&cp)
        || (0x1F32D..=0x1F335).contains(&cp)
        || (0x1F337..=0x1F37C).contains(&cp)
        || (0x1F380..=0x1F393).contains(&cp)
        || (0x1F3A0..=0x1F3CA).contains(&cp)
        || (0x1F3CF..=0x1F3D3).contains(&cp)
        || (0x1F3E0..=0x1F3F0).contains(&cp)
        || (0x1F400..=0x1F43E).contains(&cp)
        || (0x1F440..=0x1F4FC).contains(&cp)
        || (0x1F4FF..=0x1F53D).contains(&cp)
        || (0x1F54B..=0x1F567).contains(&cp)
        || (0x1F5FB..=0x1F64F).contains(&cp)
        || (0x1F680..=0x1F6C5).contains(&cp)
        || (0x1F900..=0x1F9FF).contains(&cp)
        || (0x1FA70..=0x1FAFF).contains(&cp);
    if wide {
        2
    } else {
        1
    }
}
