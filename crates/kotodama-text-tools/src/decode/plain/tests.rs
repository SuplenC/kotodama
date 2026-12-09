use super::*;

#[test]
fn every_script_named_is_one_regex_syntax_knows() {
    for name in SCRIPTS.split_whitespace() {
        assert!(!class(&format!(r"\p{{Script={name}}}")).is_empty(), "{name}");
    }
    assert!(!TABLES.plain.is_empty());
}

#[test]
fn text_in_one_or_two_scripts_is_plain() {
    assert!(is_plain_text("hello, world!"));
    assert!(is_plain_text("Ελληνικά and English"));
    assert!(is_plain_text("a\tb\r\nc\n"));
    assert!(is_plain_text("👨\u{200d}👩\u{200d}👧 € ½ №"));
}

#[test]
fn chinese_japanese_and_korean_count_as_one_script() {
    assert!(is_plain_text("日本語のテキスト and English"));
    assert!(is_plain_text("한국어 漢字 and English"));
}

#[test]
fn letters_of_three_scripts_are_not_plain() {
    assert!(!is_plain_text("abc αβγ абв"));
    assert!(!is_plain_text("ab 日本 αβ"));
}

#[test]
fn a_control_a_lone_carriage_return_or_an_unassigned_character_is_not_plain() {
    for text in [
        "a\u{0}b",
        "a\rb",
        "a\u{7f}",
        "a\u{378}",
        "a\u{202e}b",
        "a\u{e101}",
        "   ",
        "",
    ] {
        assert!(!is_plain_text(text), "{text:?}");
    }
}
