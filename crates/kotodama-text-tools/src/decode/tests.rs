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
fn textbook_padded_base64_reads() {
    assert_eq!(base64("aGVsbG8=").as_deref(), Some("hello"));
    assert_eq!(base64("aGVsbA==").as_deref(), Some("hell"));
}

#[test]
fn base64_of_text_in_any_script_reads() {
    for (encoded, text) in [
        ("5pel5pys6Kqe44Gu44OG44Kt44K544OI", "日本語のテキスト"),
        ("zpXOu867zrfOvc65zrrOrCBhbmQgRW5nbGlzaA==", "Ελληνικά and English"),
        ("16nXnNeV150g16LXldec150=", "שלום עולם"),
        ("0J/RgNC40LLQtdGCLCDQvNC40YA=", "Привет, мир"),
        ("2YXYsdit2KjYpyDYqNin2YTYudin2YTZhQ==", "مرحبا بالعالم"),
        ("5Lit5paHIHRleHQgb2s=", "中文 text ok"),
        ("7ZWc6rWt7Ja0IO2FjeyKpO2KuA==", "한국어 텍스트"),
        ("8J+RjSBvaw0KbmV4dAlsaW5l", "👍 ok\r\nnext\tline"),
        ("ZcyBY29sZQ==", "e\u{301}cole"),
        ("YStiPWM7IDEwMCU=", "a+b=c; 100%"),
    ] {
        assert_eq!(base64(encoded).as_deref(), Some(text), "{encoded}");
    }
}

#[test]
fn ordinary_strings_are_not_taken_for_base64() {
    for text in [
        // Numbers: digits alone are never Base64.
        "12345678",
        "34406620",
        "47243612",
        "1234567890123456",
        // Hashes: hex digits alone are never Base64.
        "3e6c08fa",
        "d92a4aa2",
        "DEADBEEF",
        "d41d8cd98f00b204e9800998ecf8427e",
        "da39a3ee5e6b4b0d3255bfef95601890afd80709",
        // Identifiers.
        "x86_64",
        "node_modules",
        "utf8mb4_general_ci",
        "ListTmp2",
        "UserTmp2",
        "ItemImg2",
        "ListIndex64",
        "WinWindow64",
        // Words with digits.
        "Keylog12",
        "Window10",
        "WinCode2",
        "Keyapi01",
        "Ubuntu2404",
    ] {
        assert_eq!(base64(text), None, "{text}");
    }
}

#[test]
fn base64_of_bytes_that_are_utf8_but_not_text_reads_as_nothing() {
    // A carriage return alone, not before a line feed.
    assert_eq!(base64("aGVsbG8NeA=="), None);
    // A character no version of Unicode has assigned.
    assert_eq!(base64("aGVsbG/NuGE="), None);
    // A format character and a private-use one.
    assert_eq!(base64("aGVsbG/igK5h"), None);
    assert_eq!(base64("aGVsbG/uhIFh"), None);
    // Letters of three scripts: Latin, Greek and Cyrillic.
    assert_eq!(base64("YWJjIM6xzrLOsyDQsNCx0LI="), None);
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
    assert_eq!(percent("50%25%20off").as_deref(), Some("50% off"));
    assert_eq!(percent("  a%2Fb\n").as_deref(), Some("a/b"));
    assert_eq!(percent("a%0D%0Ab%09c").as_deref(), Some("a\r\nb\tc"));
}

#[test]
fn a_plus_is_kept() {
    assert_eq!(percent("a+b%20c").as_deref(), Some("a+b c"));
}

#[test]
fn a_percent_that_starts_no_escape_is_not_percent_encoding() {
    for text in ["%zz%20x", "%20%", "%2", "100%25%"] {
        assert_eq!(percent(text), None, "{text:?}");
    }
}

#[test]
fn text_with_whitespace_inside_is_not_percent_encoding() {
    for text in ["50%25 off", "a%20b and more", "a%20b\tc", "a%20b\nc"] {
        assert_eq!(percent(text), None, "{text:?}");
    }
}

#[test]
fn escapes_of_letters_and_digits_alone_are_not_percent_encoding() {
    for text in ["%41%42", "abc%31", "%7a%30"] {
        assert_eq!(percent(text), None, "{text:?}");
    }
    assert_eq!(percent("%41%2D").as_deref(), Some("A-"));
}

#[test]
fn format_strings_are_not_taken_for_percent_encoding() {
    for text in [
        // C.
        r#"printf("%3d\n", n)"#,
        r#"printf("%-5s|%3d", s, n);"#,
        r#""%5.2f%%""#,
        "%s=%3d",
        "%2d:%02d",
        // Python.
        r#""%(name)s is %3d years" % person"#,
        "'%s=%2f' % (key, value)",
        r#"datetime.strftime("%Y-%m-%d %H:%M")"#,
        "%(count)3d",
    ] {
        assert_eq!(percent(text), None, "{text}");
    }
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
