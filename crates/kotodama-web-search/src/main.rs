//! The web search Bundled extension, a Fallback (see `manifest.toml`): the
//! Daemon asks it what real matches leave rows empty for, and what looks
//! like an address. It answers with a search of each engine, which the
//! Daemon ranks below every real match, and, for an address, a Result
//! opening it, in the top row. Each opens with `xdg-open`, as a Quicklink
//! does.
//!
//! It also reads the Selected text that is an address, an email address or a
//! path to a folder or a file, and offers Search the Web, Translate and Define
//! on plain text, such as the menu's row for the Selected text. A path is
//! looked at on a thread of its own, so a hung mount never holds up the loop.
//! Nothing leaves the machine before the user runs one, which opens the
//! browser.
//!
//! ```toml
//! [extensions.web-search]
//! # Searched in this order. `{query}` is the query, percent-encoded, as in a
//! # Quicklink; each template here and below starts with `https://` or
//! # `http://`. Unset: DuckDuckGo, Google and Wikipedia. Empty: addresses only,
//! # and Search the Web on text fails. Search the Web on text uses the first.
//! engines = [
//!     { name = "DuckDuckGo", url = "https://duckduckgo.com/?q={query}" },
//!     { name = "YouTube", url = "https://www.youtube.com/results?search_query={query}" },
//! ]
//! # What Translate and Define open: `{query}` is the text, percent-encoded,
//! # and `{language}` the language, the first in `LANGUAGE` or the locale's,
//! # such as `pl` (`en` under `C`; `zh-TW` or `zh-CN` for Translate).
//! translate = "https://translate.google.com/?sl=auto&tl={language}&text={query}&op=translate"
//! define = "https://{language}.wiktionary.org/w/index.php?search={query}"
//! ```
//!
//! # Owns
//!
//! - The protocol loop: the config, each Live query, each Selected text, each path checked and each
//!   Action.
//!
//! # Not here
//!
//! - The engines, pages, addresses, Readings and Results: the library, `lib.rs`.
//! - Launching a command: `kotodama_extension::launch`.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use kotodama_extension::Connection;
use kotodama_extension::Event;
use kotodama_extension::Writer;
use kotodama_extension::launch;
use kotodama_protocol::Clipboard;
use kotodama_protocol::FromExtension;
use kotodama_protocol::Outcome;
use kotodama_protocol::Reading;
use kotodama_protocol::Table;
use kotodama_protocol::ToExtension;
use kotodama_web_search::Config;
use kotodama_web_search::Run;
use kotodama_web_search::Selected;
use kotodama_web_search::paths::PathCandidate;
use kotodama_web_search::paths::PathChecks;
use kotodama_web_search::read;
use kotodama_web_search::results;
use kotodama_web_search::system_language;

fn main() -> ExitCode {
    kotodama_extension::main("kotodama-web-search", run)
}

/// A path the paths thread checked: the Selected text's id, and its Reading if it has one.
struct Checked {
    id: u64,
    reading: Option<Reading>,
}

fn run() -> Result<(), kotodama_protocol::Error> {
    let Connection {
        mut writer,
        events,
        received,
    } = kotodama_extension::connect::<Checked>()?;
    let paths = PathChecks::start(PathCandidate::check, move |id, reading| {
        events.send(Event::Own(Checked { id, reading })).is_ok()
    })
    .map_err(kotodama_protocol::Error::Io)?;
    let language = system_language();
    let home = std::env::home_dir();
    let mut config = Config::read(&Table::new(), &language);
    for event in received {
        match event {
            Event::Message(ToExtension::Config(table)) => {
                config = Config::read(&table, &language);
            }
            Event::Message(ToExtension::LiveQuery { id, query, .. }) => {
                writer.send(&FromExtension::LiveResults {
                    live_query: id,
                    results: results(&query, &config.engines),
                    done: true,
                })?;
            }
            Event::Message(ToExtension::SelectedText { id, text }) => match read(&text, home.as_deref()) {
                Selected::Reading(reading) => answer(&mut writer, id, Some(reading))?,
                // The paths thread answers it once it has looked at the disk.
                Selected::Path(candidate) => {
                    if let Some(replaced) = paths.check(id, candidate) {
                        answer(&mut writer, replaced, None)?;
                    }
                }
                Selected::Nothing => answer(&mut writer, id, None)?,
            },
            Event::Own(Checked { id, reading }) => answer(&mut writer, id, reading)?,
            Event::Message(ToExtension::RunAction {
                invocation,
                action,
                item,
                ..
            }) => {
                let outcome = match kotodama_web_search::run(&action, &item, &config) {
                    Some(Run::Launch(argv)) => match launch::launch(&argv, None) {
                        Ok(()) => Outcome::Close,
                        Err(err) => Outcome::Failed {
                            message: err.to_string(),
                        },
                    },
                    Some(Run::Copy(text)) => Outcome::Copy(Clipboard::Text(text)),
                    Some(Run::NoEngine) => Outcome::Failed {
                        message: "web-search has no engine to search with: its `engines` setting is empty".into(),
                    },
                    None => Outcome::Failed {
                        message: format!("web-search has no Action `{action}`"),
                    },
                };
                writer.send(&FromExtension::ActionDone { invocation, outcome })?;
            }
            Event::Message(_) => {}
            Event::Hangup => break,
        }
    }
    Ok(())
}

/// Answers the Selected text `id` with its Reading, if it has one, and says no more will follow.
fn answer(writer: &mut Writer, id: u64, reading: Option<Reading>) -> Result<(), kotodama_protocol::Error> {
    writer.send(&FromExtension::Readings {
        selected_text: id,
        readings: reading.into_iter().collect(),
        done: true,
    })
}
