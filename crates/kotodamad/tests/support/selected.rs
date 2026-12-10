//! A desk for the Selected text: a Daemon with a menu and the `kotodama`
//! command beside it, a faked desktop that notes the primary selection's
//! changes and answers each read, and Extensions that sign up for the text
//! and answer with Readings.

use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use kotodama_protocol::*;
use kotodamad::daemon::Event;
use kotodamad::discovery::Found;
use kotodamad::selected_text::Changes;
use kotodamad::selected_text::Text;

use crate::harness::Ext;
use crate::harness::FrontEnd;
use crate::harness::Harness;
use crate::harness::manifest;

pub const SECOND: Duration = Duration::from_secs(1);
/// How long an open waits for the text and the Readings.
pub const BUDGET: Duration = Duration::from_millis(30);
/// The Daemon's own row for the Selected text.
pub const PLAIN_ROW: &str = "selected-text";

/// A Daemon with a menu and the `kotodama` command beside it.
pub struct Desk {
    pub h: Harness,
    pub menu: FrontEnd,
    pub command: FrontEnd,
}

/// A desk with no Extension, and `config`.
pub fn desk(config: &str) -> Desk {
    desk_with(vec![], config)
}

/// A desk with `extensions`, none of them up yet, and `config`.
pub fn desk_with(extensions: Vec<Found>, config: &str) -> Desk {
    let mut h = Harness::with_config(extensions, crate::harness::config(config));
    let menu = h.front_end();
    h.query(&menu, "");
    let command = h.front_end();
    h.advance(SECOND);
    menu.drain();
    command.drain();
    Desk { h, menu, command }
}

/// An Extension called `name` that signs up for the Selected text with
/// `patterns`.
pub fn reader(name: &str, patterns: &[&str]) -> Found {
    let patterns: Vec<String> = patterns.iter().map(|pattern| format!("'{pattern}'")).collect();
    manifest(&format!(
        "name = \"{name}\"\ncommand = [\"x\"]\n[selected_text]\npatterns = [{}]",
        patterns.join(", ")
    ))
}

/// An Extension called `name` that offers the Action `id`, found by
/// `keywords`, on the shared kind `text`.
pub fn text_action(name: &str, id: &str, title: &str, keywords: &[&str]) -> Found {
    let keywords: Vec<String> = keywords.iter().map(|keyword| format!("\"{keyword}\"")).collect();
    manifest(&format!(
        "name = \"{name}\"\ncommand = [\"x\"]\n\
         [[contributed_actions]]\nkind = \"text\"\nid = \"{id}\"\ntitle = \"{title}\"\nkeywords = [{}]",
        keywords.join(", ")
    ))
}

/// A Reading of the sort `sort` by the Extension `extension`, titled
/// `title`, found by `keywords`: Copy, then Paste result.
pub fn reading(extension: &str, id: &str, title: &str, sort: &str, keywords: &[&str]) -> Reading {
    Reading {
        item: Item {
            id: id.into(),
            kind: ItemKind::Namespaced(NamespacedKind::new(format!("{extension}.reading")).unwrap()),
            title: title.into(),
            subtitle: Some("read from the Selected text".into()),
            icon: None,
            names: Vec::new(),
            identity: None,
            keywords: keywords.iter().map(|&keyword| keyword.to_owned()).collect(),
            hidden: false,
            app_only: false,
            weak_keywords: Vec::new(),
            yields: false,
            actions: vec![Action::new("copy", "Copy"), Action::new("paste", "Paste result")],
        },
        sort: sort.into(),
    }
}

/// The Selected text the Daemon sent `ext` since last asked, each by the
/// id of its open.
pub fn sent_text(ext: &Ext) -> Vec<(u64, String)> {
    ext.drain()
        .into_iter()
        .filter_map(|message| match message {
            ToExtension::SelectedText { id, text } => Some((id, text)),
            _ => None,
        })
        .collect()
}

/// What the Daemon told `ext` it rejected since last asked.
pub fn rejected(ext: &Ext) -> Vec<String> {
    ext.drain()
        .into_iter()
        .filter_map(|message| match message {
            ToExtension::Rejected { reason } => Some(reason),
            _ => None,
        })
        .collect()
}

impl Desk {
    /// Where the desktop notes the primary selection's changes, while the
    /// Daemon has it watch them.
    pub fn changes(&self) -> Option<Arc<Changes>> {
        self.h.outputs.4.borrow().clone()
    }

    /// The user highlights text in another window, at this moment.
    pub fn highlight(&self) {
        self.changes()
            .expect("the desktop watches the primary selection")
            .note(self.h.now);
    }

    /// The reads the Daemon asked of the desktop, each by its id and deadline.
    pub fn reads(&self) -> Vec<(u64, Instant)> {
        self.h.outputs.5.borrow().clone()
    }

    /// The desktop answers the read `id` with `text`.
    pub fn answer(&mut self, id: u64, text: Option<&str>) {
        let text = text.and_then(|text| Text::read(text.as_bytes().to_vec()));
        self.h.event(Event::SelectedText {
            id,
            text,
            too_slow: false,
        });
    }

    /// The desktop says the source took the read `id` and ran out of time.
    pub fn too_slow(&mut self, id: u64) {
        self.h.event(Event::SelectedText {
            id,
            text: None,
            too_slow: true,
        });
    }

    pub fn toggle(&mut self) {
        self.h.front_end_sends(&self.command, FromFrontEnd::Toggle);
    }

    pub fn open(&mut self, query: &str, view: Option<&str>) {
        self.h.front_end_sends(
            &self.command,
            FromFrontEnd::Open {
                query: query.into(),
                view: view.map(Into::into),
            },
        );
    }

    pub fn menu_says(&mut self, message: FromFrontEnd) {
        self.h.front_end_sends(&self.menu, message);
    }

    /// What the menu was asked to do since last asked: open or toggle.
    pub fn asked(&self) -> Vec<ToFrontEnd> {
        self.menu
            .drain()
            .into_iter()
            .filter(|message| matches!(message, ToFrontEnd::Toggle | ToFrontEnd::Open { .. }))
            .collect()
    }

    /// Highlights, then toggles the menu open `after` that, and answers the
    /// read with `text`. Returns the id of the open.
    pub fn open_on(&mut self, text: &str, after: Duration) -> u64 {
        self.highlight();
        self.h.advance(after);
        self.toggle();
        let (id, _) = *self.reads().last().expect("the open reads the Selected text");
        self.answer(id, Some(text));
        id
    }

    /// The Extension answers the open `id` with `readings`, and is done.
    pub fn readings(&mut self, ext: &Ext, id: u64, readings: Vec<Reading>) {
        self.h.send(
            ext,
            FromExtension::Readings {
                selected_text: id,
                readings,
                done: true,
            },
        );
    }

    /// The menu shows itself, then hides, as Esc or a run closes it.
    pub fn show_and_hide(&mut self) {
        self.menu_says(FromFrontEnd::Shown);
        self.h.advance(SECOND);
        self.menu_says(FromFrontEnd::Hidden);
        self.h.advance(SECOND);
    }

    /// The latest Results the menu got since last asked.
    pub fn rows(&self) -> Vec<ShownResult> {
        self.menu.results().expect("the menu got Results")
    }

    /// What the menu got since last asked, in order: `Results` as the titles
    /// of its rows, `Toggle` and `Open` by name, and nothing of the rest.
    pub fn got(&self) -> Vec<String> {
        self.menu
            .drain()
            .into_iter()
            .filter_map(|message| match message {
                ToFrontEnd::Results { results, .. } => Some(format!("Results {:?}", row_titles(&results))),
                ToFrontEnd::Toggle => Some("Toggle".to_owned()),
                ToFrontEnd::Open { .. } => Some("Open".to_owned()),
                _ => None,
            })
            .collect()
    }

    /// Types `query` in the menu.
    pub fn typed(&mut self, query: &str) -> Vec<ShownResult> {
        self.h.query(&self.menu, query)
    }

    /// Runs `action`, by the Extension `by`, on the Selected text's row of
    /// `owner` and `id`: a Reading, or the plain row.
    pub fn run(&mut self, owner: &str, id: &str, by: &str, action: &str) {
        let result = ResultRef {
            extension: owner.into(),
            id: id.into(),
            selected_text: true,
        };
        self.run_named(result, by, action);
    }

    /// Runs `action`, by the Extension `by`, on `row`, naming it as a Front
    /// end names the row it shows.
    pub fn run_row(&mut self, row: &ShownResult, by: &str, action: &str) {
        let result = ResultRef {
            extension: row.extension.clone(),
            id: row.item.id.clone(),
            selected_text: row.selected_text,
        };
        self.run_named(result, by, action);
    }

    fn run_named(&mut self, result: ResultRef, by: &str, action: &str) {
        self.h.front_end_sends(
            &self.menu,
            FromFrontEnd::RunAction {
                result,
                shown: self.menu.shown.get(),
                action: ActionRef {
                    extension: by.into(),
                    id: action.into(),
                },
                arguments: std::collections::BTreeMap::new(),
            },
        );
    }
}

/// Each row's title.
pub fn row_titles(rows: &[ShownResult]) -> Vec<&str> {
    rows.iter().map(|row| row.item.title.as_str()).collect()
}

/// The row of the Daemon's own for the Selected text.
pub fn plain_row(rows: &[ShownResult]) -> Option<&ShownResult> {
    rows.iter()
        .find(|row| row.extension == "kotodama" && row.item.id == PLAIN_ROW && row.selected_text)
}
