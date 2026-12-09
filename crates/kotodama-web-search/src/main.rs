//! The web search Bundled extension, a Fallback (see `manifest.toml`): the
//! Daemon asks it what real matches leave rows empty for, and what looks
//! like an address. It answers with a search of each engine, which the
//! Daemon ranks below every real match, and, for an address, a Result
//! opening it, in the top row. Each opens with `xdg-open`, as a Quicklink
//! does.
//!
//! It also reads the Selected text that is an address, an email address or a
//! path that exists, and offers Search the web, Translate and Define on plain
//! text, such as the menu's row for the Selected text. Nothing leaves the
//! machine before the user runs one, which opens the browser.
//!
//! ```toml
//! [extensions.web-search]
//! # Searched in this order. `{query}` is the query, percent-encoded, as in a
//! # Quicklink. Unset: DuckDuckGo, Google and Wikipedia. Empty: addresses only,
//! # and Search the web on text fails. Search the web on text uses the first.
//! engines = [
//!     { name = "DuckDuckGo", url = "https://duckduckgo.com/?q={query}" },
//!     { name = "YouTube", url = "https://www.youtube.com/results?search_query={query}" },
//! ]
//! # What Translate and Define open: `{query}` is the text, percent-encoded,
//! # and `{language}` the locale's language, such as `pl` (`en` under `C`).
//! translate = "https://translate.google.com/?sl=auto&tl={language}&text={query}&op=translate"
//! define = "https://en.wiktionary.org/w/index.php?search={query}"
//! ```
//!
//! # Owns
//!
//! - The protocol loop: the config, each Live query, each Selected text and each Action.
//!
//! # Not here
//!
//! - The engines, pages, addresses, Readings and Results: the library, `lib.rs`.
//! - Launching a command: `kotodama_extension::launch`.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use kotodama_extension::Connection;
use kotodama_extension::Event;
use kotodama_extension::launch;
use kotodama_protocol::Clipboard;
use kotodama_protocol::FromExtension;
use kotodama_protocol::Outcome;
use kotodama_protocol::Table;
use kotodama_protocol::ToExtension;
use kotodama_web_search::Config;
use kotodama_web_search::Run;
use kotodama_web_search::reading;
use kotodama_web_search::results;
use kotodama_web_search::system_language;

fn main() -> ExitCode {
    kotodama_extension::main("kotodama-web-search", run)
}

fn run() -> Result<(), kotodama_protocol::Error> {
    let Connection {
        mut writer, received, ..
    } = kotodama_extension::connect::<()>()?;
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
            Event::Message(ToExtension::SelectedText { id, text }) => {
                writer.send(&FromExtension::Readings {
                    selected_text: id,
                    readings: reading(&text, home.as_deref()).into_iter().collect(),
                    done: true,
                })?;
            }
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
            Event::Message(_) | Event::Own(()) => {}
            Event::Hangup => break,
        }
    }
    Ok(())
}
