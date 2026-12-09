//! The text tools Bundled extension: reads JSON, colour codes, Base64 and
//! percent-encoding in the Selected text as Readings; offers uppercase,
//! lowercase, title case, trimmed, sorted lines and the counts of any text
//! as Contributed actions on `text`; and in its app, gives all of them for
//! the text typed or pasted after its word. It has no settings.
//!
//! It keeps nothing between messages: each Result carries the text its
//! Actions work on, and the Selected text is dropped once it is answered.
//! Nothing it reads is logged, stored or sent anywhere but the Daemon.
//!
//! # Owns
//!
//! - The protocol loop: the Selected text, Live queries and Actions.
//!
//! # Not here
//!
//! - What a text reads as, and what each Action does: the library, `lib.rs`.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use kotodama_extension::Connection;
use kotodama_extension::Event;
use kotodama_protocol::FromExtension;
use kotodama_protocol::Outcome;
use kotodama_protocol::ToExtension;
use kotodama_text_tools::COUNTS_VIEW;
use kotodama_text_tools::Ran;

fn main() -> ExitCode {
    kotodama_extension::main("kotodama-text-tools", run)
}

fn run() -> Result<(), kotodama_protocol::Error> {
    let Connection {
        mut writer, received, ..
    } = kotodama_extension::connect::<()>()?;
    for event in received {
        let message = match event {
            Event::Message(message) => message,
            Event::Own(()) => continue,
            Event::Hangup => break,
        };
        match message {
            ToExtension::SelectedText { id, text } => {
                let readings = kotodama_text_tools::readings(&text);
                drop(text);
                writer.send(&FromExtension::Readings {
                    selected_text: id,
                    readings,
                    done: true,
                })?;
            }
            ToExtension::LiveQuery { id, query, .. } => {
                writer.send(&FromExtension::LiveResults {
                    live_query: id,
                    results: kotodama_text_tools::typed(&query),
                    done: true,
                })?;
            }
            ToExtension::RunAction {
                invocation,
                action,
                item,
                ..
            } => {
                let outcome = match kotodama_text_tools::run(&action, &item.kind) {
                    Ok(Ran::Done(outcome)) => outcome,
                    Ok(Ran::Counts(view)) => {
                        // Replacing pushes the View when none is open, and
                        // swaps the counts of an earlier text for these.
                        writer.send(&FromExtension::ReplaceView {
                            view: COUNTS_VIEW.to_owned(),
                            with: view,
                        })?;
                        Outcome::KeepOpen
                    }
                    Err(err) => Outcome::Failed {
                        message: err.to_string(),
                    },
                };
                writer.send(&FromExtension::ActionDone { invocation, outcome })?;
            }
            _ => {}
        }
    }
    Ok(())
}
