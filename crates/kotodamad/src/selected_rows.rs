//! The rows the Selected text of one open gives: the Readings the
//! Extensions answer with, in the order they are offered, and the Daemon's
//! own plain row for the text itself.
//!
//! Both live only while the text of the open is held, and print nothing of
//! it: the Readings' Items and the plain row show the text or what was
//! worked out from it.
//!
//! # Owns
//!
//! - [`Readings`]: who was asked for the open, who is done, what each answered, and their order
//!   (habit by sort, then [`READING_SORTS`], then other sorts by name, then arrival).
//! - [`Plain`]: the plain row's Item, cut for a Front end, and its Actions as the search matches
//!   them by their keywords.
//! - The History's id for a pick of a sort, [`history_id`].
//!
//! # Not here
//!
//! - The text, and when it is read: `selected_text.rs`.
//! - Asking, ranking and running them: `daemon/selected_text.rs`, `daemon/search.rs`,
//!   `daemon/picks.rs`.

use std::cmp::Ordering;
use std::fmt;
use std::path::Path;
use std::path::PathBuf;
use std::time::Instant;

use kotodama_protocol::Action;
use kotodama_protocol::ActionRef;
use kotodama_protocol::Item;
use kotodama_protocol::ItemKind;
use kotodama_protocol::READING_SORTS;
use kotodama_protocol::Reading;

use crate::daemon::ExtensionId;
use crate::rank::Haystack;

/// The id of the Daemon's own row for the Selected text.
pub const PLAIN_ROW: &str = "selected-text";
/// The id of the plain row's own Action, which copies the text.
pub const COPY: &str = "copy";
/// How much of the text a Front end gets, in bytes: a row shows a line of
/// it, and the Front end names the Result by its id, never by the text.
pub const FRONT_END_BYTES: usize = 1024;
/// How many Readings one Extension may give one open; the rest are dropped.
/// Every one is scanned on each keystroke while the menu is open, and a
/// piece of text has a handful of things to read in it.
pub const MAX_READINGS: usize = 16;
/// How many Readings the Empty query shows, above the plain row.
pub const ON_EMPTY_QUERY: usize = 2;

/// The id the History keeps a pick of the sort `sort` under, for a Selected
/// text whose Readings have the sorts `set`: never the text, the Reading's
/// id or its title.
#[must_use]
pub fn history_id(set: &str, sort: &str) -> String {
    format!("reading:{set}:{sort}")
}

/// One Reading taken in.
struct Got {
    extension: ExtensionId,
    sort: Box<str>,
    item: Item,
    /// Its title and keywords, as the search matches them: the subtitle,
    /// which may be the text itself, is left out.
    haystack: Haystack,
}

/// The Readings of one open: who was asked, who is done, and what they
/// answered, in the order they are offered.
#[derive(Default)]
pub struct Readings {
    /// The open asked for, as the Extensions were told it; 0 for none.
    id: u64,
    /// Each Extension asked, and whether it said it is done.
    asked: Vec<(ExtensionId, bool)>,
    /// When the open stops waiting for them, while it does.
    deadline: Option<Instant>,
    got: Vec<Got>,
    /// Places in `got`, in the order they are offered.
    order: Vec<u32>,
    /// The sorts of `got`, by name, joined by `+`.
    set: String,
}

/// Prints how many there are and nothing of them.
impl fmt::Debug for Readings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Readings")
            .field("id", &self.id)
            .field("asked", &self.asked)
            .field("deadline", &self.deadline)
            .field("got", &self.got.len())
            .finish_non_exhaustive()
    }
}

/// What an Extension's Readings for an open come to.
#[derive(Debug, PartialEq, Eq)]
pub struct Taken {
    /// Whether any were taken in.
    pub added: bool,
    /// Why each one refused was.
    pub rejected: Vec<String>,
}

impl Readings {
    /// A new open `id`, which waits until `deadline`: what an earlier one
    /// got goes.
    pub fn start(&mut self, id: u64, deadline: Instant) {
        *self = Readings {
            id,
            deadline: Some(deadline),
            ..Readings::default()
        };
    }

    /// Forgets the open: the menu hid, or the text is gone.
    pub fn clear(&mut self) {
        *self = Readings::default();
    }

    /// The Extensions `asked` were sent the text of this open.
    pub fn ask(&mut self, asked: impl IntoIterator<Item = ExtensionId>) {
        self.asked = asked.into_iter().map(|extension| (extension, false)).collect();
    }

    /// The open this is for; 0 for none.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Whether the open waits for the Readings.
    #[must_use]
    pub fn waits(&self) -> bool {
        self.deadline.is_some()
    }

    /// When the open stops waiting, while it does.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Whether the open under way asked `extension` for the Readings of the
    /// open `id`, and still waits for more of them.
    #[must_use]
    pub fn expects(&self, extension: ExtensionId, id: u64) -> bool {
        id != 0 && id == self.id && (self.asked.iter()).any(|&(asked, done)| asked == extension && !done)
    }

    /// Whether every Extension asked is done.
    #[must_use]
    pub fn all_done(&self) -> bool {
        self.asked.iter().all(|&(_, done)| done)
    }

    /// The open stops waiting. Returns whether it waited.
    pub fn settle(&mut self) -> bool {
        self.deadline.take().is_some()
    }

    /// Stops waiting once the deadline is past at `now`. Returns whether it
    /// did.
    pub fn expire(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|deadline| deadline <= now) {
            self.deadline = None;
            return true;
        }
        false
    }

    /// Takes the Readings `extension`, called `name`, gave the open `id`, and
    /// whether it is `done`, once the open [`expects`](Self::expects) them:
    /// those it doesn't are dropped before anything in them is looked at.
    /// A Reading whose sort isn't a name, of another
    /// Extension's kind, or whose id is one the Extension `holds` (an
    /// Item, a Live result or a View Item of its own) or one of its
    /// Readings of the open has, is refused; past [`MAX_READINGS`] one is
    /// dropped.
    pub fn take(
        &mut self,
        extension: ExtensionId,
        name: &str,
        id: u64,
        readings: Vec<Reading>,
        done: bool,
        holds: impl Fn(&str) -> bool,
    ) -> Taken {
        debug_assert!(
            self.expects(extension, id),
            "Readings the open doesn't expect are dropped first"
        );
        if let Some(asked) = self.asked.iter_mut().find(|(asked, _)| *asked == extension) {
            asked.1 = done;
        }
        let mut rejected = Vec::new();
        let mut room = MAX_READINGS - self.got.iter().filter(|got| got.extension == extension).count();
        let mut added = false;
        for Reading { mut item, sort } in readings {
            if !kotodama_protocol::is_valid_name(&sort) {
                rejected.push(format!(
                    "Reading `{}` has the sort `{sort}`, which isn't a name: lowercase letters, digits and hyphens",
                    item.id
                ));
                continue;
            }
            if let Some(owner) = item.kind.extension()
                && owner != name
            {
                rejected.push(format!(
                    "Reading `{}` has another Extension's kind `{}`; name your own kinds `{name}.<kind>`",
                    item.id,
                    item.kind.name()
                ));
                continue;
            }
            // A Result is named by its Extension and id alone, so a second
            // of the same id would run the first one's Actions.
            if holds(&item.id) || self.find(extension, &item.id).is_some() {
                rejected.push(format!(
                    "Reading `{}` has the id of another of your Results; give each Reading an id none of your \
                     Items, Live results, View Items or other Readings of the opening has",
                    item.id
                ));
                continue;
            }
            if room == 0 {
                log::warn!("{name}: dropping Readings past {MAX_READINGS} for one opening");
                break;
            }
            room -= 1;
            // The search matches a Reading by its title and keywords alone.
            let subtitle = item.subtitle.take();
            let haystack = Haystack::new(&item);
            item.subtitle = subtitle;
            self.got.push(Got {
                extension,
                sort: sort.into_boxed_str(),
                haystack,
                item,
            });
            added = true;
        }
        Taken { added, rejected }
    }

    /// Puts the Readings in the order they are offered: first the sorts
    /// habit picked for this set of sorts, by `frecency` of their
    /// [`history_id`], highest first; then by [`READING_SORTS`]; then any
    /// other sort by name; then as they came.
    pub fn order(&mut self, frecency: impl Fn(&str) -> f64) {
        let mut sorts: Vec<&str> = self.got.iter().map(|got| &*got.sort).collect();
        sorts.sort_unstable();
        sorts.dedup();
        self.set = sorts.join("+");
        let habit: Vec<(&str, f64)> = (sorts.iter())
            .map(|&sort| (sort, frecency(&history_id(&self.set, sort))))
            .collect();
        let habit_of = |sort: &str| {
            habit
                .iter()
                .find(|(known, _)| *known == sort)
                .map_or(0.0, |&(_, frecency)| frecency)
        };
        let known = |sort: &str| READING_SORTS.iter().position(|&known| known == sort);
        let mut order: Vec<u32> = (0..self.got.len() as u32).collect();
        // Stable, so Readings of one sort keep the order they came in.
        order.sort_by(|&a, &b| {
            let (a, b) = (&*self.got[a as usize].sort, &*self.got[b as usize].sort);
            habit_of(b)
                .total_cmp(&habit_of(a))
                .then_with(|| match (known(a), known(b)) {
                    (Some(a), Some(b)) => a.cmp(&b),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => a.cmp(b),
                })
        });
        self.order = order;
    }

    /// The Readings by their place, in the order they are offered.
    pub fn offered(&self) -> impl Iterator<Item = u32> + '_ {
        self.order.iter().copied()
    }

    /// How many there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.got.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.got.is_empty()
    }

    /// The Extension and Item of the Reading at `n`.
    #[must_use]
    pub fn get(&self, n: u32) -> Option<(ExtensionId, &Item)> {
        let got = self.got.get(n as usize)?;
        Some((got.extension, &got.item))
    }

    /// What the search matches the Reading at `n` by.
    #[must_use]
    pub fn haystack(&self, n: u32) -> Option<&Haystack> {
        Some(&self.got.get(n as usize)?.haystack)
    }

    /// The place of the Reading `extension` gave with the id `id`.
    #[must_use]
    pub fn find(&self, extension: ExtensionId, id: &str) -> Option<u32> {
        let n = (self.got.iter()).position(|got| got.extension == extension && got.item.id == id)?;
        Some(n as u32)
    }

    /// The id the History keeps a pick of the Reading at `n` under.
    #[must_use]
    pub fn history_id(&self, n: u32) -> Option<String> {
        Some(history_id(&self.set, &self.got.get(n as usize)?.sort))
    }
}

/// The Daemon's own row for the Selected text, while the open holds it.
pub struct Plain {
    /// The row's Item: the text cut to [`FRONT_END_BYTES`], a line of it as
    /// the title, and the one Action of its own, Copy.
    item: Item,
    /// Its Actions, its own and the Contributed actions on `text` of the
    /// Extensions not refused, each by its keywords, as the search matches
    /// them.
    actions: Vec<(ActionRef, Haystack)>,
}

/// Prints how many Actions it offers and nothing of the text.
impl fmt::Debug for Plain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plain")
            .field(
                "actions",
                &self.actions.iter().map(|(action, _)| action).collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

impl Plain {
    /// The plain row for `text`, offering `offered` besides its own Copy.
    #[must_use]
    pub fn new(text: &str, offered: impl IntoIterator<Item = (String, Action)>) -> Self {
        let cut = cut(text, FRONT_END_BYTES);
        let title = (cut.lines().map(str::trim))
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .to_owned();
        let item = Item {
            id: PLAIN_ROW.to_owned(),
            kind: ItemKind::Text { text: cut.to_owned() },
            title,
            subtitle: None,
            icon: None,
            names: Vec::new(),
            identity: None,
            keywords: Vec::new(),
            hidden: false,
            app_only: false,
            weak_keywords: Vec::new(),
            yields: false,
            actions: vec![Action::new(COPY, "Copy").keywords([COPY])],
        };
        let mut plain = Plain {
            item,
            actions: Vec::new(),
        };
        plain.offer(offered);
        plain
    }

    /// Offers `offered`, by Extension name, besides Copy, in place of what
    /// it offered before.
    pub fn offer(&mut self, offered: impl IntoIterator<Item = (String, Action)>) {
        let own = (crate::daemon::OWN.to_owned(), self.item.actions[0].clone());
        self.actions = std::iter::once(own)
            .chain(offered)
            .filter(|(_, action)| !action.keywords.is_empty())
            .map(|(extension, action)| {
                (
                    ActionRef {
                        extension,
                        id: action.id,
                    },
                    keywords_haystack(action.keywords),
                )
            })
            .collect();
    }

    /// The row's Item, as a Front end gets it.
    #[must_use]
    pub fn item(&self) -> &Item {
        &self.item
    }

    /// Its Actions, each with what the search matches it by.
    pub fn actions(&self) -> impl Iterator<Item = (&ActionRef, &Haystack)> {
        self.actions.iter().map(|(action, haystack)| (action, haystack))
    }
}

/// A Reading's Item as a Front end gets it: what it draws, its title and
/// subtitle and the link, path or text of its kind, each cut to
/// [`FRONT_END_BYTES`] as the plain row's text is, and none of its names and
/// keywords, which it never draws. Its id is whole, as the Front end names
/// the row back by it, and so are its Actions. The Extension's `run_action`
/// gets the whole Item's kind, which the Daemon keeps.
#[must_use]
pub fn shown_reading(item: &Item) -> Item {
    let kept = |text: &str| cut(text, FRONT_END_BYTES).to_owned();
    let kind = match &item.kind {
        ItemKind::Url { url } => ItemKind::Url { url: kept(url) },
        ItemKind::Text { text } => ItemKind::Text { text: kept(text) },
        ItemKind::File { path } => ItemKind::File { path: kept_path(path) },
        ItemKind::Folder { path } => ItemKind::Folder { path: kept_path(path) },
        ItemKind::Project { path } => ItemKind::Project { path: kept_path(path) },
        kind => kind.clone(),
    };
    Item {
        id: item.id.clone(),
        kind,
        title: kept(&item.title),
        subtitle: item.subtitle.as_deref().map(kept),
        icon: item.icon.clone(),
        names: Vec::new(),
        identity: item.identity.clone(),
        keywords: Vec::new(),
        hidden: item.hidden,
        app_only: item.app_only,
        weak_keywords: Vec::new(),
        yields: item.yields,
        actions: item.actions.clone(),
    }
}

/// `path` cut to [`FRONT_END_BYTES`] on a character boundary. A path that
/// came over the wire is UTF-8; one that isn't is kept as it is.
fn kept_path(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(text) => PathBuf::from(cut(text, FRONT_END_BYTES)),
        None => path.to_owned(),
    }
}

/// What the search matches an Action of the plain row by: its keywords
/// alone, without a copy of the row's Item and the text it carries.
fn keywords_haystack(keywords: Vec<String>) -> Haystack {
    Haystack::new(&Item {
        id: String::new(),
        kind: ItemKind::Text { text: String::new() },
        title: String::new(),
        subtitle: None,
        icon: None,
        names: Vec::new(),
        identity: None,
        keywords,
        hidden: false,
        app_only: false,
        weak_keywords: Vec::new(),
        yields: false,
        actions: Vec::new(),
    })
}

/// `text` cut to at most `bytes`, on a character boundary.
fn cut(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
