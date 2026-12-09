//! Results as the Front ends see them: the rows, and the Items behind them.
//!
//! # Owns
//!
//! - Finding the Item a source, an Alias or a History key names.
//! - Building a row: its texts, its Actions and the contributed ones.
//! - The catalog of every Action an Extension offers.
//!
//! # Not here
//!
//! - Ranking the candidates: `search.rs`.

use std::collections::BTreeMap;

use kotodama_protocol::Action;
use kotodama_protocol::ActionRef;
use kotodama_protocol::ActionRole;
use kotodama_protocol::ArgumentKind;
use kotodama_protocol::CatalogEntry;
use kotodama_protocol::Item;
use kotodama_protocol::KindName;
use kotodama_protocol::OfferedAction;
use kotodama_protocol::ResultRef;
use kotodama_protocol::ShownResult;

use super::Daemon;
use super::Desktop;
use super::ExtensionId;
use super::Launcher;
use super::OWN;
use super::OwnAction;
use super::Session;
use super::Source;
use super::after_keyword;
use super::named_only;
use super::typos_for;
use crate::arguments;
use crate::history::IDENTITIES;
use crate::history::Store;
use crate::index::ItemRef;
use crate::keywords::Alias;
use crate::rank;
use crate::rank::Text;
use crate::selected_rows;
use crate::selected_rows::PLAIN_ROW;
use crate::verbs::Verb;

impl<L: Launcher, D: Desktop, S: Store> Daemon<L, D, S> {
    /// Where the Result `alias` names comes from in this session:
    /// [`Source::Unavailable`] when its Item is gone or its Extension is down,
    /// and `None` for a hidden Item, which only `kotodama open --view` reaches,
    /// or for one a running Live query Extension may still answer with.
    pub(super) fn alias_source(&self, session: &Session, alias: &Alias) -> Option<Source> {
        if let Some(source) = self.source_of(session, &alias.extension, &alias.item) {
            return Some(source);
        }
        let Some(ext) = self.extension_named(&alias.extension) else {
            return Some(Source::Unavailable);
        };
        let running = &self.extensions[ext.0];
        let answers_live = running.sender().is_some() && running.debounce().is_some();
        let hidden = self
            .hidden
            .get(&ext)
            .is_some_and(|hidden| hidden.contains_key(&alias.item));
        (!answers_live && !hidden).then_some(Source::Unavailable)
    }

    /// Where the Result named by an Extension's name and an Item id comes from
    /// in this session, if it is there. Never one of the Selected text's
    /// rows: the Fixed menu, an Alias or the History naming an id reaches an
    /// Item, and a Reading or the plain row is reached only as its own row
    /// ([`shown_source`](Self::shown_source)).
    pub(super) fn source_of(&self, session: &Session, extension: &str, id: &str) -> Option<Source> {
        if extension == OWN {
            return self.own_source(id);
        }
        let ext = self.extension_named(extension)?;
        if let Some(slot) = self.index.find(ext, id) {
            return Some(Source::Indexed(slot));
        }
        let live = session.live[ext.0].results.iter().position(|live| live.item.id == id);
        live.map(|n| Source::Live(ext, n as u32))
    }

    /// Where the row a Front end names comes from in this session. A row of
    /// the Selected text says it is one, and is looked for among them alone,
    /// in the menu the text was read for: a Reading's row runs the Reading
    /// for as long as it shows, whatever its Extension gets under the same
    /// id since. Any other row is what [`source_of`](Self::source_of) finds.
    pub(super) fn shown_source(&self, session: &Session, result: &ResultRef) -> Option<Source> {
        if !result.selected_text {
            return self.source_of(session, &result.extension, &result.id);
        }
        if !self.selected_rows_in(session) {
            return None;
        }
        if result.extension == OWN {
            return (result.id == PLAIN_ROW && self.plain.is_some()).then_some(Source::SelectedText);
        }
        let ext = self.extension_named(&result.extension)?;
        self.readings.find(ext, &result.id).map(Source::Reading)
    }

    /// Where the Result named by an Extension's name and an Item id comes
    /// from, if the Daemon or the Index holds it: the same in every session.
    pub(super) fn held_source(&self, extension: &str, id: &str) -> Option<Source> {
        if extension == OWN {
            return self.own_source(id);
        }
        let ext = self.extension_named(extension)?;
        self.index.find(ext, id).map(Source::Indexed)
    }

    /// The Daemon's own Result with the id `id`, if there is one; never the
    /// plain row, which is reached only as its row.
    pub(super) fn own_source(&self, id: &str) -> Option<Source> {
        self.own
            .iter()
            .position(|own| own.item.id == id)
            .map(|n| Source::Own(n as u32))
    }

    /// Where the Results the History keeps under `extension` and `id` come
    /// from in this session: every one of the Identity's, for [`IDENTITIES`],
    /// or else the one [`source_of`](Self::source_of) finds.
    pub(super) fn sources_of(&self, session: &Session, extension: &str, id: &str) -> Vec<Source> {
        if extension != IDENTITIES {
            return self.source_of(session, extension, id).into_iter().collect();
        }
        let indexed = self.index.identified(id).map(Source::Indexed);
        let live = session.live.iter().enumerate().flat_map(|(ext, live)| {
            live.results
                .iter()
                .enumerate()
                .filter(|(_, result)| result.item.identity.as_deref() == Some(id))
                .map(move |(n, _)| Source::Live(ExtensionId(ext), n as u32))
        });
        indexed.chain(live).collect()
    }

    /// A Result's Item and the name of the Extension that owns it.
    pub(super) fn item<'a>(&'a self, session: &'a Session, source: Source) -> Option<(&'a str, ItemRef<'a>)> {
        match source {
            Source::Indexed(slot) => {
                let item = self.index.item(slot)?;
                Some((self.extensions[slot.extension().0].name(), ItemRef::Resident(item)))
            }
            Source::Live(ext, n) => Some((
                self.extensions[ext.0].name(),
                ItemRef::Borrowed(&session.live[ext.0].results.get(n as usize)?.item),
            )),
            Source::Own(n) => Some((OWN, ItemRef::Borrowed(&self.own.get(n as usize)?.item))),
            Source::Reading(n) => {
                let (ext, item) = self.readings.get(n)?;
                Some((self.extensions[ext.0].name(), ItemRef::Borrowed(item)))
            }
            Source::SelectedText => Some((OWN, ItemRef::Borrowed(self.plain.as_ref()?.item()))),
            Source::Unavailable => None,
        }
    }

    /// A Result's id and Identity, and the name of the Extension that owns
    /// it, without reading an Indexed item off its Shelf. The Selected
    /// text's rows have none: the History keeps nothing by them, and they
    /// share no Identity.
    pub(super) fn names<'a>(
        &'a self,
        session: &'a Session,
        source: Source,
    ) -> Option<(&'a str, &'a str, Option<&'a str>)> {
        let item = match source {
            Source::Indexed(slot) => {
                return Some((
                    self.extensions[slot.extension().0].name(),
                    self.index.id(slot)?,
                    self.index.identity(slot),
                ));
            }
            Source::Live(ext, n) => &session.live[ext.0].results.get(n as usize)?.item,
            Source::Own(n) => &self.own.get(n as usize)?.item,
            Source::Reading(_) | Source::SelectedText | Source::Unavailable => return None,
        };
        let extension = match source {
            Source::Live(ext, _) => self.extensions[ext.0].name(),
            _ => OWN,
        };
        Some((extension, &item.id, item.identity.as_deref()))
    }

    /// What the History keeps a Result under: its Identity under
    /// [`IDENTITIES`], or else its Extension and id.
    pub(super) fn history_key<'a>(&'a self, session: &'a Session, source: Source) -> Option<(&'a str, &'a str)> {
        let (extension, id, identity) = self.names(session, source)?;
        Some(match identity {
            Some(identity) => (IDENTITIES, identity),
            None => (extension, id),
        })
    }

    /// A Result's Identity, if it has one.
    pub(super) fn identity<'a>(&'a self, session: &'a Session, source: Source) -> Option<&'a str> {
        match source {
            Source::Indexed(slot) => self.index.identity(slot),
            _ => self.names(session, source)?.2,
        }
    }

    /// One Result as the Front end gets it. `primary`, one of the Item's own
    /// Actions, is moved to the front.
    pub(super) fn row(&mut self, session: &Session, source: Source, primary: Option<&str>) -> Option<ShownResult> {
        if source == Source::SelectedText {
            return self.plain_row(session);
        }
        let (live_title, mut live_starts);
        let (owner, item, title): (Option<ExtensionId>, ItemRef, Text) = match source {
            Source::Indexed(slot) => (
                Some(slot.extension()),
                ItemRef::Resident(self.index.item(slot)?),
                self.index.texts(slot)?.title,
            ),
            Source::Live(ext, n) => {
                let item = &session.live[ext.0].results.get(n as usize)?.item;
                live_title = rank::folded(&item.title);
                live_starts = Vec::new();
                rank::word_starts(live_title.slice(..), Some(&item.title), &mut live_starts);
                let title = Text {
                    chars: live_title.slice(..),
                    starts: &live_starts,
                };
                (Some(ext), ItemRef::Borrowed(item), title)
            }
            Source::Own(n) => {
                let own = self.own.get(n as usize)?;
                (None, ItemRef::Borrowed(&own.item), own.haystack.texts().title)
            }
            Source::Reading(n) => {
                let (ext, item) = self.readings.get(n)?;
                (
                    Some(ext),
                    ItemRef::Borrowed(item),
                    self.readings.haystack(n)?.texts().title,
                )
            }
            Source::SelectedText => return None,
            Source::Unavailable => return self.unavailable_row(session),
        };
        self.highlights.clear();
        let pattern = match &session.subject {
            Some(subject) if session.by_verb.binary_search(&source).is_ok() => subject,
            _ => &session.pattern,
        };
        if pattern
            .indices(title.chars, &mut self.matcher, &mut self.highlights)
            .is_some()
        {
            self.highlights.sort_unstable();
            self.highlights.dedup();
        } else {
            self.highlights.clear();
            // A near miss: the words it nearly matches.
            if session.folded.tolerates_typos() {
                self.tiers
                    .near_miss_highlights(title, &session.folded, &mut self.highlights);
            }
        }
        let reading = matches!(source, Source::Reading(_));
        let mut item = row_item(&item, reading, &mut self.highlights);
        if let Source::Own(n) = source {
            self.name_own_query(session, n, &mut item);
        }
        if let Some(at) = primary.and_then(|id| item.actions.iter().position(|a| a.id == id)) {
            item.actions[..=at].rotate_right(1);
        }
        let (extension, mut contributed) = match owner {
            // The Extension decides a Reading's Actions: no Contributed
            // action reaches one, so none gets what was read from the text.
            Some(owner) if reading => (self.extensions[owner.0].name().to_owned(), Vec::new()),
            Some(owner) => (
                self.extensions[owner.0].name().to_owned(),
                self.contributed_for(owner, item.kind.name(), item.identity.as_deref(), &item.actions),
            ),
            None => (OWN.to_owned(), Vec::new()),
        };
        self.mark_item_forms(session, &mut item, &mut contributed);
        if !reading {
            self.offer_forgetting(&extension, &mut item, &mut contributed);
        }
        let chosen = session
            .verb
            .as_ref()
            .filter(|_| session.by_verb.binary_search(&source).is_ok())
            .and_then(|verb| verb_choice(verb, &extension, &item.actions, &contributed))
            .filter(|chosen| !is_first(chosen, &extension, &item.actions));
        let alias = session
            .via_alias
            .as_ref()
            .filter(|(named, _)| *named == source)
            .map(|(_, keyword)| keyword.clone());
        Some(ShownResult {
            extension,
            item,
            contributed,
            highlights: self.highlights.clone(),
            alias,
            unavailable: None,
            primary: chosen,
            selected_text: reading,
        })
    }

    /// Names in the title of the Daemon's own Result `n` what the query
    /// searches with it: a Quicklink's or an app's.
    fn name_own_query(&self, session: &Session, n: u32, item: &mut Item) {
        match self.own.get(n as usize).map(|own| own.does) {
            Some(OwnAction::Quicklink(quicklink)) => {
                let quicklink = &self.keywords.quicklinks[quicklink];
                if quicklink.takes_query()
                    && let Some(query) = after_keyword(&session.query, &quicklink.keyword, typos_for(item))
                    && !query.is_empty()
                {
                    item.title = format!("{} for “{query}”", item.title);
                }
            }
            Some(OwnAction::App(app)) => {
                if let Some(query) = self.after_word(session, app)
                    && !query.is_empty()
                {
                    item.title = format!("Search {} for “{query}”", item.title);
                }
            }
            _ => {}
        }
    }

    /// The plain row for the Selected text: Enter runs the Action the query
    /// named by its keyword, or with nothing typed the one
    /// `[selected_text] primary_action` names, when either is on offer, and
    /// otherwise Copy. Its title isn't matched, so nothing in it is
    /// highlighted.
    fn plain_row(&self, session: &Session) -> Option<ShownResult> {
        let item = self.plain.as_ref()?.item().clone();
        let contributed = self.plain_row_contributed();
        let offered = |chosen: &ActionRef| {
            (contributed.iter()).any(|offered| offered.extension == chosen.extension && offered.action.id == chosen.id)
        };
        let chosen = if session.searched().trim().is_empty() {
            Some(&self.selected_settings.primary_action)
        } else {
            session.plain_action.as_ref()
        };
        Some(ShownResult {
            extension: OWN.to_owned(),
            item,
            primary: chosen.filter(|chosen| offered(chosen)).cloned(),
            contributed,
            highlights: Vec::new(),
            alias: None,
            unavailable: None,
            selected_text: true,
        })
    }

    /// The row of the Alias the session's query names when it can't run: the
    /// Item as last seen, or its id, without Actions, and why it can't run.
    pub(super) fn unavailable_row(&self, session: &Session) -> Option<ShownResult> {
        let (_, keyword) = session
            .via_alias
            .as_ref()
            .filter(|(source, _)| *source == Source::Unavailable)?;
        let alias = self.keywords.aliases.get(keyword)?;
        let name = &alias.extension;
        let why = match self.extension_named(name) {
            None => format!("No Extension {name}"),
            Some(ext) if self.extensions[ext.0].sender().is_none() => {
                format!("{name} isn't running")
            }
            Some(_) => format!("No longer in {name}"),
        };
        let seen = self.last_seen.get(&(name.clone(), alias.item.clone()));
        let mut item = match seen {
            Some(item) => Item::clone(item),
            None => named_only(&alias.item),
        };
        item.actions.clear();
        Some(ShownResult {
            extension: name.clone(),
            item,
            contributed: Vec::new(),
            highlights: Vec::new(),
            alias: Some(keyword.clone()),
            unavailable: Some(why),
            primary: None,
            selected_text: false,
        })
    }

    /// The Action the session's verb names on the Indexed item `source`, if
    /// it offers one, and whether that is the Item's first own Action: see
    /// [`verb_choice`].
    pub(super) fn verb_choice(&self, session: &Session, source: Source) -> Option<(ActionRef, bool)> {
        let verb = session.verb.as_ref()?;
        let Source::Indexed(slot) = source else {
            return None;
        };
        let (extension, item) = self.item(session, source)?;
        let contributed = self.contributed_for(
            slot.extension(),
            item.kind.name(),
            item.identity.as_deref(),
            &item.actions,
        );
        let chosen = verb_choice(verb, extension, &item.actions, &contributed)?;
        let first = is_first(&chosen, extension, &item.actions);
        Some((chosen, first))
    }

    /// Other running Extensions' Actions for an Item of `kind` whose Identity
    /// is `identity`, in Extension order, and within one Extension those
    /// offered on the kind before those targeted at the Identity. When a
    /// shortcut clashes, the owner's binding in `own` wins, then the earlier
    /// Extension's.
    /// Marks the Actions of `item`, its own and `contributed`, that would ask
    /// for their Arguments in a form, as [`Daemon::mark_forms`] does, with
    /// what the query typed for them.
    fn mark_item_forms(&self, session: &Session, item: &mut Item, contributed: &mut [OfferedAction]) {
        // Most rows have no Action that could ask for a form, so what was
        // typed for their Arguments isn't worked out.
        let mut checked = item
            .actions
            .iter()
            .chain(contributed.iter().map(|offered| &offered.action));
        let typed = if checked.any(may_ask) {
            self.typed_for(session, item).unwrap_or_default()
        } else {
            ""
        };
        let offered = contributed.iter_mut().map(|offered| &mut offered.action);
        Self::mark_forms(typed, item.actions.iter_mut().chain(offered));
    }

    pub(super) fn contributed_for(
        &self,
        owner: ExtensionId,
        kind: &str,
        identity: Option<&str>,
        own: &[Action],
    ) -> Vec<OfferedAction> {
        let by_kind = self.contributed.get(kind);
        let identity = identity.filter(|_| !self.targets.is_empty());
        if by_kind.is_none() && identity.is_none() {
            return Vec::new();
        }
        let by_kind = by_kind.into_iter().flatten().map(|(ext, action)| (*ext, action));
        let mut offered: Vec<(ExtensionId, &Action)> = by_kind.collect();
        if let Some(identity) = identity {
            let by_kind = offered.len();
            offered.extend(self.targets.on(identity));
            if offered.len() > by_kind && by_kind > 0 {
                offered.sort_by_key(|(ext, _)| ext.0);
            }
        }
        let mut taken: Vec<&str> = own.iter().filter_map(|action| action.shortcut.as_deref()).collect();
        offered
            .into_iter()
            .filter(|(ext, _)| *ext != owner)
            .map(|(ext, offered)| {
                let mut action = offered.clone();
                if let Some(shortcut) = offered.shortcut.as_deref() {
                    if taken.contains(&shortcut) {
                        action.shortcut = None;
                    } else {
                        taken.push(shortcut);
                    }
                }
                OfferedAction {
                    extension: self.extensions[ext.0].name().to_owned(),
                    action,
                }
            })
            .collect()
    }

    /// Reports [`ActionRole::Form`] for each of `actions` that would ask for
    /// its Arguments in a form if it ran: a required one is left
    /// unfilled by `typed`, what the query typed for the Item's Arguments. A
    /// destructive Action stays destructive.
    pub(super) fn mark_forms<'a>(typed: &str, actions: impl IntoIterator<Item = &'a mut Action>) {
        for action in actions {
            if !may_ask(action) {
                continue;
            }
            let mut given = BTreeMap::new();
            arguments::fill(&action.arguments, typed, &mut given);
            if arguments::missing(&action.arguments, &given).is_some()
                || !arguments::invalid(&action.arguments, &given).is_empty()
            {
                action.role = ActionRole::Form;
            }
        }
    }

    /// Every Action on offer from running Extensions: their Contributed
    /// actions, then the Actions on their Indexed items, one entry per Item
    /// kind and Action id. Never the Items themselves.
    pub(super) fn compute_catalog(&self) -> Vec<CatalogEntry> {
        let mut entries = Vec::new();
        for (id, ext) in self.extensions.iter().enumerate() {
            if ext.sender().is_none() {
                continue;
            }
            for contributed in &ext.found.manifest.contributed_actions {
                // The catalog lists Actions by the kind they run on, and a
                // targeted one runs on no kind.
                let Some(kind) = contributed.to.kind() else {
                    continue;
                };
                entries.push(CatalogEntry {
                    extension: ext.name().to_owned(),
                    kind: kind.clone(),
                    action: contributed.action.clone(),
                });
            }
            let mut own: BTreeMap<(String, String), Action> = BTreeMap::new();
            for (kind, action) in self.index.offered(ExtensionId(id)) {
                own.entry((kind, action.id.clone())).or_insert(action);
            }
            for ((kind, _), action) in own {
                if let Ok(kind) = KindName::new(&kind) {
                    entries.push(CatalogEntry {
                        extension: ext.name().to_owned(),
                        kind,
                        action,
                    });
                }
            }
        }
        entries
    }
}

/// The Action `verb` names among a Result's Actions: the first of its own,
/// `own`, owned by `owner`, with a keyword the verb names, else the first
/// such of `contributed`.
fn verb_choice(verb: &Verb, owner: &str, own: &[Action], contributed: &[OfferedAction]) -> Option<ActionRef> {
    if let Some(action) = own.iter().find(|action| verb.names(action)) {
        return Some(ActionRef {
            extension: owner.to_owned(),
            id: action.id.clone(),
        });
    }
    let offered = contributed.iter().find(|offered| verb.names(&offered.action))?;
    Some(ActionRef {
        extension: offered.extension.clone(),
        id: offered.action.id.clone(),
    })
}

/// Whether `chosen` is the first of `own`, the Actions of a Result `owner`
/// owns: the Action Enter runs anyway.
fn is_first(chosen: &ActionRef, owner: &str, own: &[Action]) -> bool {
    chosen.extension == owner && own.first().is_some_and(|first| first.id == chosen.id)
}

/// Whether `action` may ask for its Arguments in a form: it is a normal
/// one, and one of them is required or a number, which may be typed wrong.
fn may_ask(action: &Action) -> bool {
    action.role == ActionRole::Normal
        && action
            .arguments
            .iter()
            .any(|argument| !argument.optional || argument.kind == ArgumentKind::Number)
}

/// The Item a row carries: a Reading's as a Front end gets it, without the
/// `highlights` past its title once cut; any other whole.
fn row_item(item: &Item, reading: bool, highlights: &mut Vec<u32>) -> Item {
    if !reading {
        return item.clone();
    }
    let shown = selected_rows::shown_reading(item);
    if shown.title.len() < item.title.len() {
        let chars = shown.title.chars().count();
        highlights.retain(|&at| (at as usize) < chars);
    }
    shown
}
