use super::*;

#[test]
fn base64_decodes_to_its_text() {
    assert_eq!(base64("aGVsbG8gd29ybGQ=").as_deref(), Some("hello world"));
    assert_eq!(base64("SGVsbG8gV29ybGQh").as_deref(), Some("Hello World!"));
    assert_eq!(base64("emHFvMOzxYLEhyBnxJnFm2zEhQ==").as_deref(), Some("zażółć gęślą"));
    assert_eq!(
        base64("bGluZSBvbmUKbGluZSB0d28=").as_deref(),
        Some("line one\nline two")
    );
}

#[test]
fn base64_reads_either_alphabet_padded_or_not() {
    assert_eq!(base64("c3ViamVjdHM/X2Q=").as_deref(), Some("subjects?_d"));
    assert_eq!(base64("c3ViamVjdHM_X2Q=").as_deref(), Some("subjects?_d"));
    assert_eq!(base64("c3ViamVjdHM_X2Q").as_deref(), Some("subjects?_d"));
    assert_eq!(base64("aGVsbG8gd29ybGQ").as_deref(), Some("hello world"));
}

#[test]
fn base64_reads_through_line_breaks_and_around_whitespace() {
    assert_eq!(base64(" aGVsbG8g\r\nd29ybGQ=\n").as_deref(), Some("hello world"));
    assert_eq!(base64("aGVsbG8g\nd29ybGQ=").as_deref(), Some("hello world"));
}

#[test]
fn a_word_is_not_taken_for_base64() {
    for text in [
        "username",
        "Wonderful",
        "internationalization",
        "JavaScript",
        "12345678",
        "3e6c08fa",
        "x86_64",
        "v2",
        "well-known",
        "SGk=",
    ] {
        assert_eq!(base64(text), None, "{text}");
    }
}

#[test]
fn base64_of_what_isnt_text_reads_as_nothing() {
    // Bytes that aren't UTF-8.
    assert_eq!(base64("//79/Pv6"), None);
    // A control character other than a line break or a tab.
    assert_eq!(base64("AAFoZWxsbw=="), None);
    // Only whitespace.
    assert_eq!(base64("ICAgICAg"), None);
}

#[test]
fn malformed_base64_reads_as_nothing() {
    for text in [
        "",
        "aGVsbG8gd29ybGQ=x",
        "aGVsbG8gd29ybGQ==",
        "aGVsbG8g d29ybGQ=",
        "c3ViamVjdHM/X2Q_",
        "aGVsbG8gd29ybGQ=\n=",
        "aGVsbG8gd29ybGR=",
    ] {
        assert_eq!(base64(text), None, "{text:?}");
    }
}

#[test]
fn percent_escapes_decode() {
    assert_eq!(percent("hello%20world").as_deref(), Some("hello world"));
    assert_eq!(percent("caf%C3%A9").as_deref(), Some("café"));
    assert_eq!(percent("caf%c3%a9").as_deref(), Some("café"));
    assert_eq!(percent("50%25 off").as_deref(), Some("50% off"));
    assert_eq!(percent("a%0D%0Ab%09c").as_deref(), Some("a\r\nb\tc"));
}

#[test]
fn what_isnt_an_escape_is_kept() {
    assert_eq!(percent("100% of %zz%20x").as_deref(), Some("100% of %zz x"));
    assert_eq!(percent("a+b%20c").as_deref(), Some("a+b c"));
    assert_eq!(percent("%2").as_deref(), None);
    assert_eq!(percent("%20%").as_deref(), Some(" %"));
}

#[test]
fn text_without_an_escape_reads_as_nothing() {
    for text in ["", "plain", "100%", "%zz", "%"] {
        assert_eq!(percent(text), None, "{text:?}");
    }
}

#[test]
fn escapes_of_what_isnt_text_read_as_nothing() {
    assert_eq!(percent("%FF"), None);
    assert_eq!(percent("%E2%82"), None);
    assert_eq!(percent("a%00b"), None);
    assert_eq!(percent("%1B[31m"), None);
}
