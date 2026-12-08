//! Character classes as Python 3.12 reads them (Unicode 15.0). The tables of the Rust crates are
//! newer: characters added since then are unassigned in Python and assigned here.

use unicode_general_category::{GeneralCategory, get_general_category};

/// The first letter of the general category, as unicodedata.category(c)[0] gives it
pub fn major_category(c: char) -> char {
    use GeneralCategory::*;
    match get_general_category(c) {
        LowercaseLetter | ModifierLetter | OtherLetter | TitlecaseLetter | UppercaseLetter => 'L',
        EnclosingMark | NonspacingMark | SpacingMark => 'M',
        DecimalNumber | LetterNumber | OtherNumber => 'N',
        ClosePunctuation | ConnectorPunctuation | DashPunctuation | FinalPunctuation
        | InitialPunctuation | OpenPunctuation | OtherPunctuation => 'P',
        CurrencySymbol | MathSymbol | ModifierSymbol | OtherSymbol => 'S',
        LineSeparator | ParagraphSeparator | SpaceSeparator => 'Z',
        // The enum is non-exhaustive: a category added later counts as unassigned
        _ => 'C',
    }
}

/// str.isalpha(): the letter categories only
pub fn is_alpha(c: char) -> bool {
    major_category(c) == 'L'
}

/// str.isalnum(): letters and numbers. The numeric characters outside category N are letters
/// (CJK numerals), so the two categories cover it.
pub fn is_alnum(c: char) -> bool {
    matches!(major_category(c), 'L' | 'N')
}

/// Characters that have a digit value without being decimal digits (superscripts, circled
/// digits...): what str.isdigit() accepts besides category Nd. Taken from Python 3.12.
const DIGITS_NOT_DECIMAL: [(u32, u32); 20] = [
    (0x00B2, 0x00B3),
    (0x00B9, 0x00B9),
    (0x1369, 0x1371),
    (0x19DA, 0x19DA),
    (0x2070, 0x2070),
    (0x2074, 0x2079),
    (0x2080, 0x2089),
    (0x2460, 0x2468),
    (0x2474, 0x247C),
    (0x2488, 0x2490),
    (0x24EA, 0x24EA),
    (0x24F5, 0x24FD),
    (0x24FF, 0x24FF),
    (0x2776, 0x277E),
    (0x2780, 0x2788),
    (0x278A, 0x2792),
    (0x10A40, 0x10A43),
    (0x10E60, 0x10E68),
    (0x11052, 0x1105A),
    (0x1F100, 0x1F10A),
];

/// `\d` of a str pattern of the re module: a decimal digit of any script
pub fn is_decimal(c: char) -> bool {
    get_general_category(c) == GeneralCategory::DecimalNumber
}

/// The value of a decimal digit, as int() reads it. Decimal digits come in runs of ten from
/// zero, so the value is the distance to the start of the run, modulo ten.
pub fn decimal_value(c: char) -> Option<u32> {
    if !is_decimal(c) {
        return None;
    }
    let code = u32::from(c);
    let start = (0..code)
        .rev()
        .take_while(|&before| char::from_u32(before).is_some_and(is_decimal))
        .last()
        .unwrap_or(code);
    Some((code - start) % 10)
}

/// int() of a text of decimal digits, any script: None when one is not decimal (int("²")
/// raises), saturated beyond u64
pub fn decimal_number(text: &str) -> Option<u64> {
    text.chars().try_fold(0u64, |total, c| {
        Some(
            total
                .saturating_mul(10)
                .saturating_add(u64::from(decimal_value(c)?)),
        )
    })
}

/// str.isdigit()
pub fn is_digit(c: char) -> bool {
    is_decimal(c)
        || DIGITS_NOT_DECIMAL
            .iter()
            .any(|&(first, last)| (first..=last).contains(&u32::from(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_match_python() {
        assert!(is_alpha('é') && is_alpha('ǅ') && !is_alpha('1') && !is_alpha('_'));
        assert!(is_digit('7') && is_digit('٣') && is_digit('²') && is_digit('①'));
        assert!(!is_digit('½') && !is_digit('Ⅳ'));
        assert_eq!(decimal_value('7'), Some(7));
        assert_eq!(decimal_value('٣'), Some(3));
        assert_eq!(decimal_value('\u{1D7D9}'), Some(1));
        assert_eq!(decimal_number("０12"), Some(12));
        assert_eq!(decimal_number("²"), None);
        assert_eq!(major_category('\u{301}'), 'M');
        assert_eq!(major_category('\u{a0}'), 'Z');
        assert_eq!(major_category('\u{200b}'), 'C');
    }
}
