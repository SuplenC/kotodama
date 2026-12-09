//! Drives the calculator Extension the way the Daemon does: over its stdio,
//! with its cache in a temporary directory and its exchange rates from a fake
//! endpoint on localhost.

use std::collections::BTreeMap;
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;
use std::time::SystemTime;

use kotodama_extension::testing::Spawned;
use kotodama_protocol::*;
use tempfile::TempDir;

/// Long enough for the Extension to answer, or to fetch rates.
const WAIT: Duration = Duration::from_secs(10);

const RATES: &str = r#"{"amount":1.0,"base":"EUR","date":"2026-10-19","rates":{"PLN":4.0,"USD":1.25}}"#;

struct Calculator {
    extension: Spawned,
    _cache: TempDir,
    next_query: u64,
}

impl Calculator {
    /// Starts the Extension with its cache in `cache` and sends it `config`.
    fn start(cache: TempDir, config: Table) -> Self {
        Self::start_in(cache, config, "C")
    }

    /// Like `start`, with the user's locale `locale`.
    fn start_in(cache: TempDir, config: Table, locale: &str) -> Self {
        let mut extension = Spawned::start(
            Command::new(env!("CARGO_BIN_EXE_kotodama-calculator"))
                .env("XDG_CACHE_HOME", cache.path())
                .env("LC_ALL", locale),
            WAIT,
        );
        extension.send(ToExtension::Config(config));
        Calculator {
            extension,
            _cache: cache,
            next_query: 1,
        }
    }

    fn send(&mut self, message: ToExtension) {
        self.extension.send(message);
    }

    /// Sends `query` as a Live query and returns its id.
    fn ask(&mut self, query: &str, prefix: Option<&str>) -> u64 {
        let id = self.next_query;
        self.next_query += 1;
        self.send(ToExtension::LiveQuery {
            id,
            query: query.into(),
            prefix: prefix.map(str::to_owned),
        });
        id
    }

    /// The results for the Live query `id`, which must come all at once.
    fn results(&self, id: u64) -> Vec<LiveResult> {
        match self.extension.recv_timeout(WAIT) {
            Ok(FromExtension::LiveResults {
                live_query,
                results,
                done: true,
            }) if live_query == id => results,
            other => panic!("expected the results of {id}, got {other:?}"),
        }
    }

    /// Asks `query` and returns the title of its answer, if there is one.
    fn answer(&mut self, query: &str) -> Option<String> {
        let id = self.ask(query, None);
        let results = self.results(id);
        assert!(results.len() <= 1, "{results:?}");
        results.into_iter().next().map(|result| {
            assert!(result.answer);
            result.item.title
        })
    }

    fn run(&mut self, id: &str, action: &str) -> Outcome {
        self.run_on("calculator.answer", id, action)
    }

    fn run_on(&mut self, kind: &str, id: &str, action: &str) -> Outcome {
        let item = ItemRef {
            id: id.into(),
            kind: ItemKind::Namespaced(NamespacedKind::new(kind).unwrap()),
        };
        self.extension.start_run(7, action, item, BTreeMap::new());
        self.extension.outcome(7, |_| false)
    }

    /// Sends `text` as the Selected text of the opening `id`, and returns the
    /// Readings that answer it, up to the one marked `done`.
    fn read(&mut self, id: u64, text: &str) -> Vec<Reading> {
        self.send(ToExtension::SelectedText { id, text: text.into() });
        self.extension.readings(id)
    }

    fn run_reading(&mut self, id: &str, action: &str) -> Outcome {
        self.run_on("calculator.reading", id, action)
    }
}

/// A fake rates endpoint: answers every request with [`RATES`], and reports
/// each request's first line.
struct Endpoint {
    url: String,
    requests: Receiver<String>,
}

impl Endpoint {
    fn start() -> Self {
        let (release, released) = mpsc::channel();
        drop(release);
        Self::start_held(released)
    }

    /// An endpoint that answers each request once `released` gets a message
    /// or its sender is dropped.
    fn start_held(released: Receiver<()>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest", listener.local_addr().unwrap());
        let (sender, requests) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let _ = released.recv();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{RATES}",
                    RATES.len()
                );
                let _ = sender.send(first.trim().to_owned());
            }
        });
        Endpoint { url, requests }
    }

    fn requested(&self) -> bool {
        self.requests.recv_timeout(WAIT).is_ok()
    }

    fn quiet(&self) {
        if let Ok(request) = self.requests.recv_timeout(Duration::from_millis(300)) {
            panic!("expected no request, got {request}");
        }
    }
}

/// A rates URL nothing listens on, so a fetch from it fails at once.
fn unreachable() -> Table {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/latest", listener.local_addr().unwrap());
    drop(listener);
    config(&[("rates_url", Value::String(url))])
}

fn config(pairs: &[(&str, Value)]) -> Table {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

fn online(endpoint: &Endpoint) -> Table {
    config(&[("rates_url", Value::String(endpoint.url.clone()))])
}

fn offline(endpoint: &Endpoint) -> Table {
    config(&[
        ("rates_url", Value::String(endpoint.url.clone())),
        ("network", Value::Bool(false)),
    ])
}

fn rates_file(cache: &TempDir) -> PathBuf {
    cache.path().join("kotodama/calculator/rates.json")
}

/// A cache holding [`RATES`], fetched `age` ago.
fn cached(age: Duration) -> TempDir {
    let cache = tempfile::tempdir().unwrap();
    let file = rates_file(&cache);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, RATES).unwrap();
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(SystemTime::now() - age)
        .unwrap();
    cache
}

#[test]
fn a_decimal_comma_locale_reads_and_writes_decimals_with_a_comma() {
    let mut calc = Calculator::start_in(tempfile::tempdir().unwrap(), Table::new(), "de_DE.UTF-8");

    assert_eq!(calc.answer("3,5 * 2").as_deref(), Some("7"));
    assert_eq!(calc.answer("10 / 4").as_deref(), Some("2,5"));
    assert_eq!(calc.answer("1.000 + 1").as_deref(), Some("1001"));
    assert_eq!(calc.answer("3.5 * 2"), None);
}

#[test]
fn the_config_overrides_the_locales_decimal_separator() {
    let comma = config(&[("decimal_separator", Value::String("comma".into()))]);
    let mut calc = Calculator::start_in(tempfile::tempdir().unwrap(), comma, "en_US.UTF-8");
    assert_eq!(calc.answer("3,5 * 2").as_deref(), Some("7"));

    let dot = config(&[("decimal_separator", Value::String("dot".into()))]);
    calc.send(ToExtension::Config(dot));
    assert_eq!(calc.answer("3,5 * 2"), None);
    assert_eq!(calc.answer("1,000 * 2").as_deref(), Some("2000"));

    calc.send(ToExtension::Config(Table::new()));
    assert_eq!(calc.answer("10 / 4").as_deref(), Some("2.5"), "the locale's again");
}

#[test]
fn math_is_answered_with_an_answer_that_copies() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());
    let id = calc.ask("42*2", None);
    let results = calc.results(id);
    assert_eq!(results.len(), 1);
    let result = &results[0];
    assert!(result.answer);
    assert_eq!(result.item.title, "84");
    assert_eq!(result.item.subtitle.as_deref(), Some("42*2"));
    assert_eq!(result.item.kind.name(), "calculator.answer");
    let actions: Vec<&str> = result.item.actions.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(actions, ["copy", "copy-expression"]);

    let item = result.item.id.clone();
    assert_eq!(calc.run(&item, "copy"), Outcome::Copy(Clipboard::Text("84".into())));
    assert_eq!(
        calc.run(&item, "copy-expression"),
        Outcome::Copy(Clipboard::Text("42*2 = 84".into()))
    );
}

#[test]
fn what_is_not_math_gets_no_results() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());
    assert_eq!(calc.answer("fi"), None);
    assert_eq!(calc.answer("42"), None);
    assert_eq!(calc.answer("2 +"), None);
}

#[test]
fn the_prefix_answers_what_evaluates_without_looking_like_math() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());
    let id = calc.ask(" pi", Some("="));
    let titles: Vec<String> = calc.results(id).into_iter().map(|r| r.item.title).collect();
    assert_eq!(titles, ["3.1415926536"]);
}

#[test]
fn dates_and_times_are_answered() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());
    assert_eq!(calc.answer("days until tomorrow").as_deref(), Some("1 day"));
    assert!(calc.answer("now in Tokyo").is_some_and(|time| time.contains("JST")));
}

#[test]
fn the_dates_the_config_names_are_read_and_one_that_isnt_a_date_is_left_out() {
    let dates = Table::from([
        ("launch".to_owned(), Value::String("2027-01-01".into())),
        ("party".to_owned(), Value::String("soon".into())),
        ("count".to_owned(), Value::Integer(3)),
    ]);
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), config(&[("dates", Value::Table(dates))]));

    assert_eq!(
        calc.answer("launch + 1 day").as_deref(),
        Some("Saturday, 2 January 2027")
    );
    assert_eq!(calc.answer("party + 1 day"), None);
}

#[test]
fn rates_are_fetched_only_once_currency_is_asked_for_and_then_cached() {
    let endpoint = Endpoint::start();
    let cache = tempfile::tempdir().unwrap();
    let file = rates_file(&cache);
    let mut calc = Calculator::start(cache, online(&endpoint));
    assert_eq!(calc.answer("1+1").as_deref(), Some("2"));
    assert_eq!(calc.answer("5 km in mi").as_deref(), Some("3.1068559612 mi"));
    endpoint.quiet();

    assert_eq!(calc.answer("100 usd to eur").as_deref(), Some("80 EUR"));
    assert!(endpoint.requested());
    assert_eq!(fs::read_to_string(&file).unwrap(), RATES);

    assert_eq!(calc.answer("10 eur to pln").as_deref(), Some("40 PLN"));
    endpoint.quiet();
}

#[test]
fn a_query_given_up_while_rates_are_fetched_gets_no_results() {
    let endpoint = Endpoint::start();
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), online(&endpoint));
    let id = calc.ask("100 usd to eur", None);
    calc.send(ToExtension::CancelLiveQuery { id });
    assert!(endpoint.requested());
    assert_eq!(calc.answer("1+2").as_deref(), Some("3"));
}

#[test]
fn rates_cached_today_are_used_without_fetching() {
    let endpoint = Endpoint::start();
    let mut calc = Calculator::start(cached(Duration::from_hours(1)), online(&endpoint));
    assert_eq!(calc.answer("100 usd to eur").as_deref(), Some("80 EUR"));
    endpoint.quiet();
}

#[test]
fn rates_older_than_a_day_are_used_and_fetched_again() {
    let endpoint = Endpoint::start();
    let mut calc = Calculator::start(cached(Duration::from_hours(25)), online(&endpoint));
    assert_eq!(calc.answer("100 usd to eur").as_deref(), Some("80 EUR"));
    assert!(endpoint.requested());
}

#[test]
fn with_the_network_off_cached_rates_still_answer() {
    let endpoint = Endpoint::start();
    let mut calc = Calculator::start(cached(Duration::from_hours(30 * 24)), offline(&endpoint));
    assert_eq!(calc.answer("100 usd to eur").as_deref(), Some("80 EUR"));
    endpoint.quiet();
}

#[test]
fn with_the_network_off_and_nothing_cached_currency_gets_no_results() {
    let endpoint = Endpoint::start();
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), offline(&endpoint));
    assert_eq!(calc.answer("100 usd to eur"), None);
    endpoint.quiet();
}

#[test]
fn the_selected_text_is_answered_with_a_reading_whose_actions_copy_and_paste_its_result() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());

    let readings = calc.read(6, "+475,237 -331,601");

    assert_eq!(readings.len(), 1);
    let item = &readings[0].item;
    assert_eq!(readings[0].sort, "maths");
    assert_eq!(item.title, "143,636");
    assert_eq!(item.subtitle.as_deref(), Some("475,237 − 331,601"));
    assert_eq!(
        calc.run_reading(&item.id, "paste"),
        Outcome::Paste(Clipboard::Text("143636".into()))
    );
}

#[test]
fn enter_on_a_reading_copies_its_result_and_the_action_panel_each_number_of_a_list() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());
    let id = calc.read(1, "12\n30\n45").remove(0).item.id;
    assert_eq!(
        calc.run_reading(&id, "copy"),
        Outcome::Copy(Clipboard::Text("87".into()))
    );

    for (action, copied) in [
        ("copy-count", "3"),
        ("copy-average", "29"),
        ("copy-min", "12"),
        ("copy-max", "45"),
    ] {
        let id = calc.read(2, "12\n30\n45").remove(0).item.id;
        assert_eq!(
            calc.run_reading(&id, action),
            Outcome::Copy(Clipboard::Text(copied.into())),
            "{action}"
        );
    }
}

#[test]
fn a_selected_text_that_reads_as_nothing_is_answered_done_with_no_readings() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());

    assert!(calc.read(3, "2026-12-09").is_empty());
    assert!(calc.read(4, "2 +").is_empty());
}

#[test]
fn an_action_runs_on_the_readings_of_the_latest_opening_only_and_only_once() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());
    let old = calc.read(1, "1 + 1").remove(0).item.id;
    let new = calc.read(2, "2 + 2").remove(0).item.id;
    assert_ne!(old, new);

    assert!(matches!(calc.run_reading(&old, "copy"), Outcome::Failed { .. }));
    let new = calc.read(3, "2 + 2").remove(0).item.id;
    assert_eq!(
        calc.run_reading(&new, "copy"),
        Outcome::Copy(Clipboard::Text("4".into()))
    );
    assert!(matches!(calc.run_reading(&new, "copy"), Outcome::Failed { .. }));
}

#[test]
fn a_failed_action_on_a_reading_says_nothing_of_the_text() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());
    let id = calc.read(1, "1234 + 5678").remove(0).item.id;
    calc.read(2, "3 + 4");

    let Outcome::Failed { message } = calc.run_reading(&id, "copy") else {
        panic!("a Reading of an earlier opening runs nothing");
    };

    assert!(!message.contains("1234"), "{message}");
    assert!(!message.contains("6912"), "{message}");
}

#[test]
fn a_selected_text_that_converts_currency_is_read_once_the_rates_are_fetched() {
    let endpoint = Endpoint::start();
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), online(&endpoint));

    let readings = calc.read(5, "100 usd to eur");

    assert!(endpoint.requested());
    let titles: Vec<&str> = readings.iter().map(|reading| reading.item.title.as_str()).collect();
    assert_eq!(titles, ["80 EUR"]);
}

#[test]
fn a_selected_text_waiting_for_rates_is_dropped_when_the_next_one_arrives() {
    let (release, released) = mpsc::channel();
    let endpoint = Endpoint::start_held(released);
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), online(&endpoint));
    calc.send(ToExtension::SelectedText {
        id: 5,
        text: "100 usd to eur".into(),
    });

    let titles: Vec<String> = calc
        .read(6, "1 + 1")
        .into_iter()
        .map(|reading| reading.item.title)
        .collect();
    release.send(()).unwrap();

    assert_eq!(titles, ["2"]);
    assert!(endpoint.requested());
    calc.extension.quiet();
}

#[test]
fn a_selected_text_waiting_for_rates_is_answered_done_with_no_readings_when_the_fetch_fails() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), unreachable());

    assert!(calc.read(5, "100 usd to eur").is_empty());
}

#[test]
fn reading_the_selected_text_leaves_the_typed_calculator_as_it_was() {
    let mut calc = Calculator::start(tempfile::tempdir().unwrap(), Table::new());
    let id = calc.ask("42*2", None);
    let item = calc.results(id).remove(0).item.id;

    calc.read(1, "12 30 45");

    assert_eq!(calc.run(&item, "copy"), Outcome::Copy(Clipboard::Text("84".into())));
    assert_eq!(calc.answer("1+1").as_deref(), Some("2"));
    assert_eq!(calc.answer("12 30 45"), None);
}
