use super::*;

const LIMIT: usize = 1 << 20;

fn pretty(text: &str) -> String {
    parse(text).unwrap().format(Style::Pretty, LIMIT).unwrap()
}

fn minified(text: &str) -> String {
    parse(text).unwrap().format(Style::Minified, LIMIT).unwrap()
}

#[test]
fn an_object_or_an_array_parses() {
    assert!(parse(r#"{"a":1}"#).is_some());
    assert!(parse("[1,2]").is_some());
    assert!(parse(" \r\n[ ]\n").is_some());
}

#[test]
fn a_scalar_or_what_isnt_json_doesnt() {
    for text in [
        "",
        "   ",
        "42",
        r#""x""#,
        "true",
        r#"{"a":1,}"#,
        "{'a':1}",
        r#"{"a":1} x"#,
        "[citation needed]",
        "[1",
        r#"{"a":"line
break"}"#,
    ] {
        assert!(parse(text).is_none(), "{text:?}");
    }
}

#[test]
fn json_of_any_depth_parses_and_its_pretty_form_stops_at_the_limit() {
    let deep = format!("{}1,2{}", "[".repeat(30_000), "]".repeat(30_000));
    let json = parse(&deep).unwrap();

    assert!(json.has_structure());
    assert!(!json.is(Style::Pretty));
    assert!(json.is(Style::Minified));
    assert!(!json.fits(Style::Pretty, 128 * 1024));
    assert!(json.format(Style::Pretty, 128 * 1024).is_none());
    assert_eq!(json.head(Style::Pretty, 11), "[\n  [\n    [");
}

#[test]
fn a_text_fits_a_limit_when_its_result_takes_no_more() {
    let json = parse(r#"{"a":1}"#).unwrap();

    assert!(json.fits(Style::Pretty, 12));
    assert!(!json.fits(Style::Pretty, 11));
    assert!(json.fits(Style::Minified, 7));
    assert!(!json.fits(Style::Minified, 6));
}

#[test]
fn pretty_printing_indents_by_two_and_keeps_empty_containers_on_one_line() {
    let text = r#"{"b":1,"a":[1,2,{"c":null}],"d":{},"e":[ ]}"#;

    assert_eq!(
        pretty(text),
        "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2,\n    {\n      \"c\": null\n    }\n  ],\n  \"d\": {},\n  \"e\": []\n}"
    );
}

#[test]
fn keys_keep_their_order_and_duplicates() {
    assert_eq!(minified(r#"{ "z": 1, "a": 2, "z": 3 }"#), r#"{"z":1,"a":2,"z":3}"#);
}

#[test]
fn strings_are_copied_as_they_are() {
    let text = r#"{"k" : "a, b: {c} [d] \"e\" \\ é ","zażółć":"gęślą"}"#;

    assert_eq!(minified(text), r#"{"k":"a, b: {c} [d] \"e\" \\ é ","zażółć":"gęślą"}"#);
    assert_eq!(
        pretty(text),
        "{\n  \"k\": \"a, b: {c} [d] \\\"e\\\" \\\\ é \",\n  \"zażółć\": \"gęślą\"\n}"
    );
}

#[test]
fn numbers_are_copied_as_they_are() {
    assert_eq!(
        minified("[ 1.0e10, 12345678901234567890, -0.5, 1E-7 ]"),
        "[1.0e10,12345678901234567890,-0.5,1E-7]"
    );
    assert_eq!(minified("[ \"\\u00e9\\n\" ]"), "[\"\\u00e9\\n\"]");
}

#[test]
fn every_kind_of_whitespace_goes_when_minified() {
    assert_eq!(
        minified("{\r\n\t\"a\" :\r\n [ true ,false, null ]\r\n}"),
        r#"{"a":[true,false,null]}"#
    );
}

#[test]
fn a_text_knows_whether_it_is_written_in_a_style() {
    let pretty_text = "{\n  \"a\": [\n    1\n  ]\n}";
    let minified_text = r#"{"a":[1]}"#;
    let neither = r#"{ "a": [1] }"#;

    assert!(parse(pretty_text).unwrap().is(Style::Pretty));
    assert!(!parse(pretty_text).unwrap().is(Style::Minified));
    assert!(parse(minified_text).unwrap().is(Style::Minified));
    assert!(!parse(minified_text).unwrap().is(Style::Pretty));
    assert!(!parse(neither).unwrap().is(Style::Pretty));
    assert!(!parse(neither).unwrap().is(Style::Minified));
    // Whitespace around the text is no part of it.
    assert!(parse(" \n{\"a\":[1]}\r\n").unwrap().is(Style::Minified));
}

#[test]
fn one_value_alone_has_no_structure_worth_reading() {
    for text in ["[]", "{}", "[1]", r#"["a"]"#] {
        assert!(!parse(text).unwrap().has_structure(), "{text}");
    }
    for text in ["[1,2]", r#"{"a":1}"#, "[[1]]", "[{}]"] {
        assert!(parse(text).unwrap().has_structure(), "{text}");
    }
}

#[test]
fn a_result_past_the_limit_is_none() {
    let deep = format!("{}{}{}", "[".repeat(100), vec!["0"; 10_000].join(","), "]".repeat(100));
    let json = parse(&deep).unwrap();

    assert!(json.format(Style::Pretty, 64 * 1024).is_none());
    assert_eq!(json.format(Style::Minified, 64 * 1024).unwrap(), deep);
}

#[test]
fn the_head_is_the_start_of_the_result_cut_on_a_character() {
    let json = parse(r#"{"zażółć":1}"#).unwrap();

    assert_eq!(json.head(Style::Pretty, 6), "{\n  \"z");
    // `ż` takes two bytes, which the cut doesn't split.
    assert_eq!(json.head(Style::Pretty, 8), "{\n  \"za");
    assert_eq!(json.head(Style::Minified, 100), r#"{"zażółć":1}"#);
}
