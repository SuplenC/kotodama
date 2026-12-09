# kotodama-calculator code map

A Bundled extension. Maintained by hand: fix stale lines when you find them, and update this map in the PR that adds, moves or renames a module here. Paths are relative to `src/`. `manifest.toml` declares it; `src/main.rs` runs the protocol loop on `kotodama-extension`, reads `Settings`, answers the Selected text and keeps what its Reading's Actions copy (`kotodama_extension::readings::Kept`), and fails an Action with `RunError`. See also the [root map](../../CODEMAP.md) and [GLOSSARY.md](../../GLOSSARY.md).

- `lib.rs` (`Calculator::evaluate`, `Calculator::read`, `Answer::live_result`)
- `math.rs` (fend; thousands separators checked before it, `round` trims approximate numbers after it; `evaluate_within` a shorter budget), tests in `math/tests.rs`
- `reading.rs` (the Selected text as one `Reading`: a timestamp, a list or an expression, in that order; `Recognised`, `READING_KIND`, the Reading's id and protocol form; a minus shown as `−`)
- `reading/numbers.rs` (a list of numbers: `List`, added exactly as `Decimal`s, its average rounded as answers are, written grouped or not; grouping spaces; the numbers that identify something and are no list), tests in `reading/numbers/tests.rs`
- `locale.rs` (`DecimalSeparator`, from the locale or the `decimal_separator` setting), tests in `locale/tests.rs`
- `dates.rs` (the date and time forms: counting days, arithmetic, relative dates, time zones)
- `dates/words.rs` (cleaning a query, filler words, synonyms, one typo in a keyword), tests in `dates/words/tests.rs`
- `dates/calendar.rs` (reading a date: holidays, Easter, weekdays, `NamedDate` from the `dates` setting), tests in `dates/calendar/tests.rs`
- `rates.rs` (ECB rates fetch and cache, in `dirs::cache("calculator")`; `ParseError`, `FetchError`)
- `../tests/answers.rs`: what `Calculator` answers and leaves alone, in process, with the table of ways to ask about dates and times, and that the Manifest's triggers send each.
- `../tests/readings.rs`: what `Calculator::read` reads in the Selected text and leaves alone, and that the Manifest's `[selected_text]` patterns send what it reads and no prose.
- `../tests/calculator.rs`: the Extension over its stdio, with a fake rates endpoint on localhost; Live queries, the Selected text, and Actions on both.
- `../benches/answer.rs`: arithmetic answered through the real Daemon over its socket; the p99 must stay under 8 ms.
