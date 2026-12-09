//! What the calculator reads in the Selected text, in process: an
//! expression, a list of numbers, or a unix timestamp, and the text it
//! leaves alone.

use std::time::Duration;
use std::time::Instant;

use jiff::Zoned;
use kotodama_calculator::Calculator;
use kotodama_calculator::DecimalSeparator;
use kotodama_calculator::Rates;
use kotodama_calculator::Reading;
use kotodama_calculator::Recognised;
use kotodama_protocol::Manifest;
use kotodama_protocol::READING_SORTS;
use regex::Regex;

/// Tuesday 20 October 2026, 10:00 in Warsaw.
fn now() -> Zoned {
    "2026-10-20T10:00:00+02:00[Europe/Warsaw]".parse().unwrap()
}

fn read_with(calculator: &mut Calculator, text: &str) -> Option<Reading> {
    match calculator.read(text, &now()) {
        Recognised::Reading(reading) => Some(reading),
        Recognised::NeedsRates | Recognised::Nothing => None,
    }
}

fn read(text: &str) -> Option<Reading> {
    read_with(&mut Calculator::new(Rates::default()), text)
}

fn read_with_comma(text: &str) -> Option<Reading> {
    let mut calculator = Calculator::new(Rates::default());
    calculator.set_decimal_separator(DecimalSeparator::Comma);
    read_with(&mut calculator, text)
}

/// The title, subtitle and sort of a Reading, which must be there.
fn shown(reading: Option<Reading>) -> (String, String, &'static str) {
    let reading = reading.expect("the text reads as something");
    (reading.title, reading.subtitle, reading.sort)
}

/// What each of the list's Actions past Copy and Paste copies.
fn more(reading: &Reading) -> Vec<(&'static str, &str)> {
    reading
        .more
        .iter()
        .map(|more| (more.action, more.value.as_str()))
        .collect()
}

fn owned(title: &str, subtitle: &str, sort: &'static str) -> (String, String, &'static str) {
    (title.to_owned(), subtitle.to_owned(), sort)
}

#[test]
fn a_signed_sum_reads_as_one_reading_that_groups_thousands_as_the_text_does() {
    let reading = read("+475,237 -331,601").expect("a reading");

    assert_eq!(reading.title, "143,636");
    assert_eq!(reading.subtitle, "475,237 − 331,601");
    assert_eq!(reading.sort, "maths");
    assert_eq!(reading.result, "143636");
    assert_eq!(
        more(&reading),
        [
            ("copy-count", "2"),
            ("copy-average", "71818"),
            ("copy-min", "-331601"),
            ("copy-max", "475237")
        ]
    );
}

#[test]
fn an_expression_gives_its_result_under_the_text_it_was_read_from() {
    assert_eq!(
        shown(read("475,237 - 331,601")),
        owned("143,636", "475,237 - 331,601", "maths")
    );
    assert_eq!(shown(read("2 * (3 + 4)")), owned("14", "2 * (3 + 4)", "maths"));
    assert_eq!(shown(read("1/3")), owned("0.3333333333", "1/3", "maths"));
    assert_eq!(shown(read("  2 +\n 2\n")), owned("4", "2 + 2", "maths"));

    let reading = read("2 * (3 + 4)").unwrap();
    assert_eq!(reading.result, "14");
    assert!(reading.more.is_empty());
}

#[test]
fn a_list_of_numbers_gives_its_sum_with_the_count_average_min_and_max_under_it() {
    for text in [
        "12 30 45",
        "12, 30, 45",
        "12\t30\t45",
        "12\n30\n45\n",
        "12\r\n30\r\n\r\n45",
    ] {
        let reading = read(text).unwrap_or_else(|| panic!("{text:?} reads"));
        assert_eq!(reading.title, "87", "{text:?}");
        assert_eq!(reading.subtitle, "3 numbers · average 29 · min 12 · max 45", "{text:?}");
        assert_eq!(reading.sort, "maths");
        assert_eq!(reading.result, "87");
        assert_eq!(
            more(&reading),
            [
                ("copy-count", "3"),
                ("copy-average", "29"),
                ("copy-min", "12"),
                ("copy-max", "45")
            ]
        );
    }
}

#[test]
fn a_list_adds_decimals_exactly_and_rounds_its_average_as_answers_are() {
    assert_eq!(
        shown(read("0.1 0.2")),
        owned("0.3", "2 numbers · average 0.15 · min 0.1 · max 0.2", "maths")
    );
    assert_eq!(
        shown(read("10\n20\n25")),
        owned("55", "3 numbers · average 18.3333333333 · min 10 · max 25", "maths")
    );
    assert_eq!(
        shown(read("-5\n+3\n-1.5")),
        owned("-3.5", "3 numbers · average -1.1666666667 · min -5 · max 3", "maths")
    );
    assert_eq!(
        shown(read("1 1 2")),
        owned("4", "3 numbers · average 1.3333333333 · min 1 · max 2", "maths")
    );
}

#[test]
fn a_list_written_with_thousands_separators_is_shown_with_them_and_copied_without() {
    let reading = read("1,234.5\n2,000").unwrap();

    assert_eq!(reading.title, "3,234.5");
    assert_eq!(
        reading.subtitle,
        "2 numbers · average 1,617.25 · min 1,234.5 · max 2,000"
    );
    assert_eq!(reading.result, "3234.5");
    assert_eq!(
        more(&reading),
        [
            ("copy-count", "2"),
            ("copy-average", "1617.25"),
            ("copy-min", "1234.5"),
            ("copy-max", "2000")
        ]
    );
}

#[test]
fn with_a_decimal_comma_a_list_reads_and_writes_decimals_with_a_comma() {
    let reading = read_with_comma("1.234,5\n2.000").unwrap();
    assert_eq!(reading.title, "3.234,5");
    assert_eq!(reading.result, "3234,5");

    assert_eq!(
        read_with_comma("1,5 2,5").map(|reading| reading.title).as_deref(),
        Some("4")
    );
    assert!(
        read("1,5 2,5").is_none(),
        "a decimal comma where a dot is the separator"
    );
}

#[test]
fn units_currency_and_dates_read_as_they_answer_a_query() {
    assert_eq!(
        shown(read("5 km in mi")),
        owned("3.1068559612 mi", "5 km in mi", "maths")
    );
    assert_eq!(
        shown(read("today + 3 weeks")),
        owned("Tuesday, 10 November 2026", "today + 3 weeks", "date")
    );
    assert_eq!(
        shown(read("3 weeks ago")),
        owned("Tuesday, 29 September 2026", "3 weeks ago", "date")
    );
    assert_eq!(
        shown(read("5pm PT in Warsaw")),
        owned("02:00 CEST, Wednesday 21 October", "5pm PT in Warsaw", "date")
    );
}

#[test]
fn currency_waits_for_rates_then_reads_with_them() {
    let rates = Rates::default();
    let mut calculator = Calculator::new(rates.clone());
    assert!(matches!(
        calculator.read("100 usd to eur", &now()),
        Recognised::NeedsRates
    ));

    rates.set([("USD".to_owned(), 1.25)].into());
    assert_eq!(
        read_with(&mut calculator, "100 usd to eur").map(|reading| reading.title),
        Some("80 EUR".to_owned())
    );
}

#[test]
fn a_unix_timestamp_gives_its_date_and_time_where_the_user_is() {
    assert_eq!(
        shown(read("1700000000")),
        owned(
            "23:13:20 CET, Tuesday 14 November 2023",
            "1700000000 · unix time in seconds",
            "timestamp"
        )
    );
    assert_eq!(
        shown(read(" 1700000000123\n")),
        owned(
            "23:13:20.123 CET, Tuesday 14 November 2023",
            "1700000000123 · unix time in milliseconds",
            "timestamp"
        )
    );
    assert_eq!(
        read("1700000000").unwrap().result,
        "23:13:20 CET, Tuesday 14 November 2023"
    );
}

#[test]
fn a_number_out_of_a_timestamps_plausible_range_is_no_timestamp() {
    for text in ["999999999", "99999999999", "9999999999", "9999999999999", "0000000000"] {
        assert!(read(text).is_none(), "{text}");
    }
}

/// Selected text the calculator reads nothing in.
const UNREAD: [&str; 16] = [
    "42",
    "1,000",
    "-5",
    "2 +",
    "hello world",
    "2026-12-09",
    "12/09/2026",
    "09.12.2026",
    "123-456-7890",
    "192.168.1.1",
    "1.2.3",
    "10^10^10",
    "1,5 + 1",
    "3 apples and 2 pears",
    "12 30 forty",
    "1 2 3 4 5 6 7 8 9 0 + +",
];

#[test]
fn text_that_is_not_an_expression_a_list_or_a_timestamp_reads_as_nothing() {
    for text in UNREAD {
        assert!(read(text).is_none(), "{text:?}");
    }
}

#[test]
fn an_expression_that_runs_long_is_given_up_well_inside_the_menus_wait() {
    let started = Instant::now();

    assert!(read("10^10^10").is_none());

    assert!(started.elapsed() < Duration::from_millis(30));
}

#[test]
fn a_long_column_of_numbers_is_summed() {
    let column = (1..=10_000).map(|n| n.to_string()).collect::<Vec<_>>().join("\n");

    let reading = read(&column).unwrap();

    assert_eq!(reading.title, "50005000");
    assert!(
        reading
            .subtitle
            .starts_with("10000 numbers · average 5000.5 · min 1 · max 10000")
    );
}

#[test]
fn a_reading_has_its_own_kind_an_id_without_the_text_and_copy_then_paste_first() {
    let reading = read("12 30 45").unwrap().to_protocol(6);

    assert_eq!(reading.sort, "maths");
    assert_eq!(reading.item.kind.name(), "calculator.reading");
    assert_eq!(reading.item.id, "maths-6");
    assert_eq!(reading.item.title, "87");
    assert_eq!(
        reading.item.subtitle.as_deref(),
        Some("3 numbers · average 29 · min 12 · max 45")
    );
    let actions: Vec<&str> = reading.item.actions.iter().map(|action| action.id.as_str()).collect();
    assert_eq!(
        actions,
        ["copy", "paste", "copy-count", "copy-average", "copy-min", "copy-max"]
    );
    assert!(reading.item.keywords.iter().any(|keyword| keyword == "sum"));
}

#[test]
fn every_sort_the_calculator_reads_is_one_the_menu_knows() {
    for text in ["1 + 1", "today + 1 day", "1700000000"] {
        let reading = read(text).unwrap();
        assert!(READING_SORTS.contains(&reading.sort), "{text}");
        assert_eq!(reading.to_protocol(1).item.id, format!("{}-1", reading.sort));
    }
}

#[test]
fn a_reading_never_prints_what_it_read_or_worked_out() {
    let reading = read("+475,237 -331,601").unwrap();

    let printed = format!("{reading:?}");

    assert!(!printed.contains("475"), "{printed}");
    assert!(!printed.contains("143"), "{printed}");
    assert!(printed.contains("maths"), "{printed}");
}

/// Selected text the Manifest sends, each one read.
const SENT: [&str; 14] = [
    "+475,237 -331,601",
    "475,237 - 331,601",
    "2 * (3 + 4)",
    "12 30 45",
    "12, 30, 45",
    "12\n30\n45\n",
    "1,234.5\n2,000",
    "5 km in mi",
    "100 F to C",
    "5 kg + 300 g",
    "today + 3 weeks",
    "3 weeks ago",
    "5pm PT in Warsaw",
    "1700000000",
];

/// Prose and other text the Manifest never sends.
const NOT_SENT: [&str; 10] = [
    "hello world",
    "The build took 12 minutes and 30 seconds.",
    "I paid 3 bills in 2024",
    "see page 12",
    "https://example.org/12",
    "v1.2.3",
    "1.2.3",
    "#278",
    "a week ago, we met",
    "Fix #12: add 2 + 2",
];

fn patterns() -> Vec<Regex> {
    let manifest = Manifest::from_toml(include_str!("../manifest.toml")).unwrap();
    manifest
        .selected_text
        .expect("the Manifest signs up for the Selected text")
        .patterns
        .iter()
        .map(|pattern| Regex::new(pattern).unwrap())
        .collect()
}

#[test]
fn the_manifest_sends_the_selected_text_the_calculator_reads() {
    let patterns = patterns();

    for text in SENT {
        assert!(patterns.iter().any(|pattern| pattern.is_match(text)), "{text:?}");
        assert!(read(text).is_some(), "{text:?} reads");
    }
}

#[test]
fn the_manifest_never_sends_prose() {
    let patterns = patterns();

    for text in NOT_SENT {
        assert!(!patterns.iter().any(|pattern| pattern.is_match(text)), "{text:?}");
    }
}
