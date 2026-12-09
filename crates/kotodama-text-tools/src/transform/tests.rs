use super::*;

#[test]
fn upper_follows_unicode_case_mapping() {
    assert_eq!(upper("straße"), "STRASSE");
    assert_eq!(upper("zażółć"), "ZAŻÓŁĆ");
    assert_eq!(upper("e\u{301}cole"), "E\u{301}COLE");
    assert_eq!(upper("a\r\nb"), "A\r\nB");
    assert_eq!(upper(""), "");
}

#[test]
fn lower_writes_a_final_sigma() {
    assert_eq!(lower("ΟΔΟΣ"), "οδος");
    assert_eq!(lower("HELLO World"), "hello world");
    assert_eq!(lower("A\r\nB"), "a\r\nb");
    assert_eq!(lower(""), "");
}

#[test]
fn title_case_capitalises_each_word_and_lowers_the_rest() {
    assert_eq!(title("hello wORLD"), "Hello World");
    assert_eq!(title("don't stop"), "Don't Stop");
    assert_eq!(title("well-known 3rd place"), "Well-Known 3rd Place");
    assert_eq!(title("zażółć gęślą jaźń"), "Zażółć Gęślą Jaźń");
    assert_eq!(title("a\r\nb"), "A\r\nB");
    assert_eq!(title(""), "");
}

#[test]
fn title_case_keeps_a_combining_accent_on_its_letter() {
    assert_eq!(title("e\u{301}cole normale"), "E\u{301}cole Normale");
    assert_eq!(title("c\u{327}a va"), "C\u{327}a Va");
}

#[test]
fn title_case_lowers_the_rest_of_a_word_as_a_whole_with_its_final_sigma() {
    assert_eq!(title("ΟΔΟΣ"), "Οδος");
    assert_eq!(title("ΟΔΟΣ ΚΑΙ ΣΟΦΙΑ"), "Οδος Και Σοφια");
}

#[test]
fn title_case_writes_a_digraph_in_its_titlecase() {
    assert_eq!(title("ǆungla"), "ǅungla");
    assert_eq!(title("Ǆungla"), "ǅungla");
    assert_eq!(title("ǉubav ǌegoš ǳ"), "ǈubav ǋegoš ǲ");
}

#[test]
fn title_case_writes_a_letter_whose_uppercase_is_two_with_only_the_first_uppercase() {
    assert_eq!(title("ßa"), "Ssa");
    assert_eq!(title("ﬁsh ﬄy"), "Fish Ffly");
    assert_eq!(title("ŉa"), "ʼNa");
}

#[test]
fn title_case_keeps_letters_whose_titlecase_is_not_their_uppercase() {
    // Georgian is written without capitals: its uppercase is for headings only.
    assert_eq!(title("გამარჯობა"), "გამარჯობა");
    // A Greek letter with a subscript iota takes it along, not as a capital iota.
    assert_eq!(title("ᾳ ᾀ"), "ᾼ ᾈ");
}

#[test]
fn a_text_is_in_a_case_when_the_case_changes_nothing() {
    assert!(is_upper("HELLO 12"));
    assert!(!is_upper("Hello"));
    assert!(is_lower("οδος 12"));
    assert!(!is_lower("ΟΔΟΣ"));
    assert!(is_title("Hello World 12"));
    assert!(!is_title("hello World"));
    assert!(!is_title("ǄUNGLA"));
    assert!(is_title("Οδος"));
    for nothing_cased in ["12345", "日本語", "— !? —", ""] {
        assert!(is_upper(nothing_cased) && is_lower(nothing_cased) && is_title(nothing_cased));
    }
}

#[test]
fn trim_takes_unicode_whitespace_off_both_ends() {
    assert_eq!(trim("  a b \r\n"), "a b");
    assert_eq!(trim("\u{3000}x\u{a0}"), "x");
    assert_eq!(trim("\r\n"), "");
    assert_eq!(trim(""), "");
}

#[test]
fn lines_sort_without_regard_to_case_and_keep_their_ending() {
    assert_eq!(sort_lines("b\nA\na\n"), "A\na\nb\n");
    assert_eq!(sort_lines("b\r\na\r\n"), "a\r\nb\r\n");
    assert_eq!(sort_lines("Banana\napple\ncherry"), "apple\nBanana\ncherry");
    assert_eq!(sort_lines("b\n\na"), "\na\nb");
    assert_eq!(sort_lines("one"), "one");
    assert_eq!(sort_lines(""), "");
}

#[test]
fn equal_lines_keep_their_order() {
    assert_eq!(sorted_lines("b\na\nb"), ["a", "b", "b"]);
    assert_eq!(sorted_lines("B\nb\nA"), ["A", "B", "b"]);
}

#[test]
fn nothing_counts_nothing() {
    assert_eq!(
        count(""),
        Counts {
            characters: 0,
            words: 0,
            lines: 0
        }
    );
}

#[test]
fn a_character_is_what_a_reader_sees_as_one() {
    assert_eq!(count("e\u{301}").characters, 1);
    assert_eq!(count("👨\u{200d}👩\u{200d}👧").characters, 1);
    assert_eq!(count("zażółć gęślą jaźń").characters, 17);
    // A line break written as CR LF is one character.
    assert_eq!(count("a\r\nb").characters, 3);
}

#[test]
fn words_are_unicode_words() {
    assert_eq!(count("Hello, world!\r\nBye.").words, 3);
    assert_eq!(count("don't stop").words, 2);
    assert_eq!(count("zażółć gęślą jaźń").words, 3);
    assert_eq!(count("— !? —").words, 0);
}

#[test]
fn lines_are_counted_as_a_text_editor_shows_them_but_the_last_empty_one() {
    assert_eq!(count("one").lines, 1);
    assert_eq!(count("one\n").lines, 1);
    assert_eq!(count("one\r\ntwo").lines, 2);
    assert_eq!(count("\n\n").lines, 2);
}
