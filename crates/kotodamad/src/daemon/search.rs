//! The search: ranking a session's query against the index, the Live query
//! Results, the Daemon's own Results and what the History learned.
//!
//! # Owns
//!
//! - Sending each session's Results when they change, and the Live queries that are due.
//! - Adding the candidates of each source, the fallbacks and the near misses.
//! - What the History adds to a candidate: frecency, named picks and learned queries.
//!
//! # Not here
//!
//! - The empty query: `empty.rs`.
//! - Turning a candidate into a row: `rows.rs`.
//! - Matching and scoring text: `crate::rank`.

use std::time::Instant;

use kotodama_protocol::ActionRef;
use kotodama_protocol::Item;
use kotodama_protocol::Scope;
use kotodama_protocol::ToExtension;
use kotodama_protocol::ToFrontEnd;
use nucleo_matcher::pattern::CaseMatching;
use nucleo_matcher::pattern::Normalization;
use nucleo_matcher::pattern::Pattern;

use super::Candidate;
use super::Class;
use super::Daemon;
use super::Desktop;
use super::ExtensionId;
use super::FrontEndId;
use super::HOT_SETTLE;
use super::Keyword;
use super::Launcher;
use super::Live;
use super::MAX_RESULTS;
use super::OWN;
use super::Session;
use super::Source;
use super::Standing;
use super::Update;
use super::alias_id;
use super::key_candidates;
use super::take_answers;
use super::typos_for;
use crate::clock::When;
use crate::history;
use crate::history::IDENTITIES;
use crate::history::Store;
use crate::history::query_key;
use crate::index::Reach;
use crate::index::SIDES;
use crate::index::Slot;
use crate::keywords::Alias;
use crate::most_used::Counts;
use crate::naming;
use crate::naming::Naming;
use crate::naming::Typos;
use crate::rank;
use crate::rank::Haystack;
use crate::rank::Matched;
use crate::rank::Tier;
use crate::verbs::Verbs;

impl<L: Launcher, D: Desktop, S: Store> Daemon<L, D, S> {
    /// Sends what the last event changed: due Live queries, Results, the Action
    /// catalog and the status.
    pub(super) fn flush(&mut self, now: Instant) {
        self.send_due_live_queries(now);
        // First, as the own Item that opens the list may change the Results.
        if self.problems.dirty {
            self.update_problems();
        }

        // The Empty query of the menu an open reads the Selected text for
        // waits for it, so the menu gets it once, with its rows first.
        let waits = self.awaits_selected_text().then_some(self.selected_menu).flatten();
        let ids: Vec<FrontEndId> = self
            .sessions
            .iter()
            .filter(|&(&id, session)| {
                session.update != Update::None && !(waits == Some(id) && session.query.is_empty())
            })
            .map(|(&id, _)| id)
            .collect();
        if !ids.is_empty() {
            for id in ids {
                self.refresh(id, now);
            }
            // A refresh asks fallbacks what real matches left rows empty for.
            self.send_due_live_queries(now);
        }

        let versions = self.versions();
        if versions != self.hot_versions {
            self.hot_versions = versions;
            self.hot_due = self.hot_due.min(now + HOT_SETTLE);
        }
        if self.hot_due <= now {
            self.plan_hot(now);
        }
        self.index.trim();
        // Once the menu has what it shows, so its first keystroke finds what
        // it reads in the CPU's cache.
        if std::mem::take(&mut self.warm) {
            std::hint::black_box(self.index.warm());
            self.warmed += 1;
        }

        if self.catalog_dirty {
            self.catalog_dirty = false;
            if self.extensions.iter().any(|ext| ext.catalog) {
                let catalog = self.compute_catalog();
                if self.catalog.as_ref() != Some(&catalog) {
                    for ext in self.extensions.iter().filter(|ext| ext.catalog) {
                        ext.send(ToExtension::ActionCatalog {
                            entries: catalog.clone(),
                        });
                    }
                    self.catalog = Some(catalog);
                }
            } else {
                self.catalog = None;
            }
        }

        let hung: Vec<FrontEndId> = self
            .sessions
            .iter()
            .filter(|(_, session)| session.hung.get())
            .map(|(&id, _)| id)
            .collect();
        for id in hung {
            log::warn!("front end {} stopped reading; disconnecting it", id.0);
            if let Some(disconnect) = self.sessions.get_mut(&id).and_then(|session| session.disconnect.take()) {
                disconnect();
            }
            self.front_end_down(id);
        }

        for (id, ext) in self.extensions.iter_mut().enumerate() {
            if ext.hung.get() && !ext.stopping {
                log::warn!("{} stopped answering; stopping it", ext.name());
                ext.stopping = true;
                self.launcher.stop(ExtensionId(id), ext.generation);
            }
        }

        let down: Vec<String> = self
            .extensions
            .iter()
            .filter(|ext| ext.is_down())
            .map(|ext| ext.name().to_owned())
            .collect();
        let problems = std::mem::take(&mut self.problems.unsent);
        if down != self.down || problems {
            self.down = down;
            self.broadcast(|| ToFrontEnd::Status {
                down: self.down.clone(),
                problems: self.problems.sent.clone(),
                selected_text: self.readers.clone(),
            });
        }
    }

    pub(super) fn send_due_live_queries(&mut self, now: Instant) {
        for (&front_end, session) in &mut self.sessions {
            for (ext_id, live) in session.live.iter_mut().enumerate() {
                if live.due.is_none_or(|due| due > now) {
                    continue;
                }
                live.due = None;
                let id = self.next_id;
                self.next_id += 1;
                live.sent = Some(id);
                self.live_queries.insert(id, (front_end, ExtensionId(ext_id)));
                self.extensions[ext_id].send(ToExtension::LiveQuery {
                    id,
                    query: live.query.clone(),
                    prefix: live.prefix.clone(),
                });
            }
        }
    }

    /// Ranks one session's Results and sends them. Late Results rank with the
    /// rest while [`Session::reranks`]. After that the rows on
    /// screen stay where they are, and everything new goes below them, except
    /// an answer, which takes the top row.
    pub(super) fn refresh(&mut self, id: FrontEndId, now: Instant) {
        let Some(mut session) = self.sessions.remove(&id) else {
            return;
        };
        let update = std::mem::replace(&mut session.update, Update::None);
        let fresh = update == Update::Fresh;
        let keep = !fresh && !session.reranks(now);
        let typed = !session.searched().trim().is_empty();
        let app = session.scope.and_then(|n| self.apps.get(n));
        let app_scope = app.map(|app| app.scope(typed, self.extensions[app.extension.0].note()));

        if update == Update::Rows {
            self.send_rows_again(&mut session, app_scope);
            self.sessions.insert(id, session);
            return;
        }

        if session.query.is_empty() || (app_scope.is_some() && !typed) {
            self.send_empty(&mut session, keep, fresh, app_scope, now);
            self.sessions.insert(id, session);
            return;
        }

        let mut candidates = Vec::new();
        self.scored.clear();
        let version = self.index.keys_version();
        let within = session
            .last_search
            .within(&session.query[session.rest..], &session.folded, version);
        let narrow = within.is_some();
        self.kind_places.update(&self.kinds, self.index.kinds());
        let Daemon {
            index,
            matcher,
            tiers,
            kind_places,
            scored,
            ..
        } = self;
        index.search(
            &session.pattern,
            matcher,
            session.folded.filter(),
            session.reach,
            within,
            |slot, ranked, score, matched| {
                scored.push(slot);
                if let Some(tier) = tiers.texts(ranked.texts(), &session.folded, matched) {
                    let kind = kind_places.place(slot.segment, ranked.kind());
                    let source = Source::Indexed(slot);
                    candidates.push(Candidate::new(source, tier, kind, score, ranked.title_len()));
                }
            },
        );
        session.last_search.found(
            &session.query[session.rest..],
            &session.folded,
            version,
            self.scored.iter().copied(),
        );
        // Up to here the candidates are in slot order.
        let indexed = self.add_verb_matches(&mut session, &mut candidates);
        let fallbacks = self.add_live(&session, &mut candidates);
        self.add_own(&mut session, &mut candidates);
        let indexed = self.add_near_misses(&mut session, &mut candidates, indexed, narrow, fresh);
        let primary = self.learn(&mut session, &mut candidates, indexed, now);
        self.add_fallbacks(&mut session, &mut candidates, fallbacks, now);

        key_candidates(&mut candidates);
        let answers = take_answers(&mut candidates);

        let mut kept: Vec<Candidate> = Vec::new();
        if keep {
            let visible = session.shown.iter().take(session.rows);
            // A fallback on screen moves down for a real match come late: it
            // never ranks above one.
            for (source, _) in visible.filter(|(_, answer)| !answer) {
                if let Some(at) = candidates
                    .iter()
                    .position(|c| c.source == *source && c.standing != Standing::Fallback)
                {
                    kept.push(candidates.swap_remove(at));
                }
            }
        }

        let room = MAX_RESULTS.saturating_sub(answers.len() + kept.len());
        if candidates.len() > room && room > 0 {
            candidates.select_nth_unstable_by(room - 1, Candidate::rank);
        }
        candidates.truncate(room);
        candidates.sort_unstable_by(Candidate::rank);
        self.lead_with_direct_picks(&session, &mut candidates);

        let ranked: Vec<Candidate> = answers.into_iter().chain(kept).chain(candidates).collect();
        // Room for every row at once: a row is over 400 bytes, and a Vec
        // grown as it fills can copy the rows made so far each time it
        // doubles, as much as 6% of the instructions of sending the rows
        // again (`item_resent`).
        let mut results = Vec::with_capacity(ranked.len());
        results.extend(ranked.iter().filter_map(|candidate| {
            let primary = primary
                .as_ref()
                .filter(|(source, _)| *source == candidate.source)
                .map(|(_, action)| action.as_str());
            self.row(&session, candidate.source, primary)
        }));
        let shown = ranked
            .iter()
            .map(|candidate| (candidate.source, candidate.standing == Standing::Answer))
            .collect();
        session.send_results(shown, results, app_scope, fresh);
        self.sessions.insert(id, session);
    }

    /// Sends the Results on screen again, in the same order, with what their
    /// Items and the Actions on them are at this point: no search, nor any
    /// ranking.
    pub(super) fn send_rows_again(&mut self, session: &mut Session, app_scope: Option<Scope>) {
        let alias_primary = session.via_alias.as_ref().and_then(|(source, keyword)| {
            let action = self.keywords.aliases.get(keyword)?.action.as_deref()?;
            Some((*source, action.to_owned()))
        });
        let shown = session.shown.clone();
        // Room for every row at once, as for a search.
        let mut results = Vec::with_capacity(shown.len());
        results.extend(shown.iter().filter_map(|&(source, _)| {
            let primary = alias_primary
                .as_ref()
                .filter(|(named, _)| *named == source)
                .map(|(_, action)| action.as_str());
            self.row(session, source, primary)
        }));
        session.send_results(shown, results, app_scope, false);
    }

    /// Sends what shows before anything is typed: the Empty query's Results,
    /// or with `app_scope` those of an app. With `keep`, the rows on screen
    /// stay put, as for any query.
    pub(super) fn send_empty(
        &mut self,
        session: &mut Session,
        keep: bool,
        fresh: bool,
        app_scope: Option<Scope>,
        now: Instant,
    ) {
        session.last_search.forget();
        let when = self.when(now);
        let mut ranked = match session.reach {
            Reach::Root => {
                session.empty_ranked_in = Some(history::part_of_day(when));
                self.empty_query(session, when)
            }
            Reach::App(_) => match session.scope {
                Some(n) => self.empty_app(n, when),
                None => Vec::new(),
            },
        };
        if keep {
            let visible: Vec<Source> = session
                .shown
                .iter()
                .take(session.rows)
                .map(|&(source, _)| source)
                .filter(|source| ranked.contains(source))
                .collect();
            ranked.retain(|source| !visible.contains(source));
            ranked.splice(0..0, visible);
        }
        session.via_alias = None;
        session.verb = None;
        session.by_verb.clear();
        session.subject = None;
        session.plain_action = None;
        // Room for every row at once, as for a search.
        let mut results = Vec::with_capacity(ranked.len());
        results.extend(ranked.iter().filter_map(|&source| self.row(session, source, None)));
        let shown = ranked.into_iter().map(|source| (source, false)).collect();
        session.send_results(shown, results, app_scope, fresh);
    }

    /// Builds the table of Action keywords again when the Actions on offer
    /// changed since it was built.
    pub(super) fn update_verbs(&mut self) {
        let version = self.index.verbs_version();
        if self.verbs_from == Some(version) {
            return;
        }
        self.verbs_from = Some(version);
        let mut keywords: Vec<Box<str>> = self.index.verbs().map(Box::from).collect();
        let contributed = self.contributed.values().flatten().map(|(_, action)| action);
        let offered = contributed.chain(self.targets.actions().map(|(_, action)| action));
        keywords.extend(
            offered
                .flat_map(|action| &action.keywords)
                .map(|keyword| rank::fold_text(keyword).into_boxed_str()),
        );
        self.verbs = Verbs::new(keywords);
    }

    /// Finds the verb the session's query names, if it names one, and adds
    /// the Indexed items its subject finds that offer the verb to
    /// `candidates`, ranked as the subject alone ranks them, in place of
    /// the same Items the whole query found. `candidates` holds the Indexed
    /// items alone, in slot order, and keeps them so; returns how many
    /// there are after.
    ///
    /// The table is looked up first: a query naming no verb searches
    /// nothing more.
    pub(super) fn add_verb_matches(&mut self, session: &mut Session, candidates: &mut Vec<Candidate>) -> usize {
        session.by_verb.clear();
        session.subject = None;
        self.update_verbs();
        session.verb = self.verbs.find(session.searched());
        let Some(verb) = &session.verb else {
            return candidates.len();
        };
        let pattern = Pattern::parse(
            &rank::fold_text(&verb.subject),
            CaseMatching::Ignore,
            Normalization::Never,
        );
        let folded = rank::Query::new(&verb.subject);
        session.subject = Some(pattern.clone());
        let Daemon {
            index,
            matcher,
            tiers,
            kind_places,
            contributed,
            targets,
            ..
        } = self;
        // By Segment and kind, whether another Extension contributes an
        // Action the verb names on that kind.
        let by_kind: Vec<(ExtensionId, &str)> = contributed
            .iter()
            .flat_map(|(kind, actions)| actions.iter().map(move |(ext, action)| (*ext, kind.as_str(), action)))
            .filter(|(_, _, action)| verb.names(action))
            .map(|(ext, kind, _)| (ext, kind))
            .collect();
        let kind_offers: Vec<Vec<bool>> = index
            .kinds()
            .enumerate()
            .map(|(segment, kinds)| {
                let owner = ExtensionId(segment / SIDES);
                kinds
                    .iter()
                    .map(|kind| by_kind.iter().any(|&(ext, offered)| ext != owner && offered == kind))
                    .collect()
            })
            .collect();
        let by_target: Vec<(ExtensionId, &str)> = targets
            .actions()
            .filter(|(_, action)| verb.names(action))
            .map(|(ext, action)| (ext, action.id.as_str()))
            .collect();
        let targeted = !targets.is_empty() && !by_target.is_empty();
        let mut found = Vec::new();
        index.search(
            &pattern,
            matcher,
            folded.filter(),
            session.reach,
            None,
            |slot, ranked, score, matched| {
                let owner = slot.extension();
                let offers = kind_offers[slot.segment as usize]
                    .get(ranked.kind() as usize)
                    .copied()
                    .unwrap_or_default()
                    || index.named_action(slot, |keyword| verb.names_folded(keyword)).is_some()
                    || (targeted
                        && index.identity(slot).is_some_and(|identity| {
                            targets
                                .on(identity)
                                .any(|(ext, action)| ext != owner && by_target.contains(&(ext, action.id.as_str())))
                        }));
                if !offers {
                    return;
                }
                if let Some(tier) = tiers.texts(ranked.texts(), &folded, matched) {
                    let kind = kind_places.place(slot.segment, ranked.kind());
                    let source = Source::Indexed(slot);
                    found.push(Candidate::new(source, tier, kind, score, ranked.title_len()));
                }
            },
        );
        session.by_verb.extend(found.iter().map(|candidate| candidate.source));
        let mut whole = std::mem::take(candidates).into_iter().peekable();
        for by_verb in found {
            while let Some(candidate) = whole.next_if(|candidate| candidate.source < by_verb.source) {
                candidates.push(candidate);
            }
            whole.next_if(|candidate| candidate.source == by_verb.source);
            candidates.push(by_verb);
        }
        candidates.extend(whole);
        candidates.len()
    }

    /// Adds the session's Live results to `candidates`, and returns those of
    /// fallback Extensions, which rank apart. Each is matched against what its
    /// Extension was asked, without its routing prefix; the Extension's own
    /// idea of what matches stands, at worst as letters scattered.
    pub(super) fn add_live(&mut self, session: &Session, candidates: &mut Vec<Candidate>) -> Vec<Candidate> {
        let mut fallbacks = Vec::new();
        for (ext, live) in session.live.iter().enumerate() {
            if live.results.is_empty() {
                continue;
            }
            let fallback = self.extensions[ext].fallback();
            let asked = rank::Query::new(&live.query);
            for (n, result) in live.results.iter().enumerate() {
                let haystack = Haystack::new(&result.item);
                let tier = self
                    .tiers
                    .item(&haystack, &result.item, &asked, Matched::ALL)
                    .unwrap_or(Tier::Scattered);
                let score = (result.score.get() * session.max_score as f32).round() as u32;
                let len = result.item.title.chars().count() as u32;
                let kind = self.kinds.place(&result.item.kind);
                let mut candidate = Candidate::new(Source::Live(ExtensionId(ext), n as u32), tier, kind, score, len);
                candidate.standing = if result.answer {
                    Standing::Answer
                } else if fallback {
                    Standing::Fallback
                } else {
                    Standing::Match
                };
                if candidate.standing == Standing::Fallback {
                    fallbacks.push(candidate);
                } else {
                    candidates.push(candidate);
                }
            }
        }
        fallbacks
    }

    /// Adds the Daemon's own Items that match the session's query to
    /// `candidates`, the Selected text's rows among them. In an app, none:
    /// it shows its Extension's Items alone.
    pub(super) fn add_own(&mut self, session: &mut Session, candidates: &mut Vec<Candidate>) {
        let own = match session.reach {
            Reach::Root => &self.own[..],
            Reach::App(_) => &[],
        };
        for (n, own) in own.iter().enumerate() {
            let filter = session.folded.filter();
            if let Some((score, matched)) = own.haystack.score(&session.pattern, &mut self.matcher, filter)
                && let Some(tier) = self.tiers.item(&own.haystack, &own.item, &session.folded, matched)
            {
                let len = own.haystack.title.len() as u32;
                let kind = self.kinds.place(&own.item.kind);
                candidates.push(Candidate::new(
                    Source::Own(n as u32),
                    tier.min(own.tier_cap()),
                    kind,
                    score,
                    len,
                ));
            }
        }
        self.add_selected_text(session, candidates);
    }

    /// Adds the Selected text's rows that match the session's query to
    /// `candidates`, as the Daemon's own Results are matched: a Reading by
    /// its title and keywords, the plain row by the keywords of its Actions,
    /// the one whose keyword matches best becoming what Enter runs. In an
    /// app, or in a menu the text wasn't read for, none.
    fn add_selected_text(&mut self, session: &mut Session, candidates: &mut Vec<Candidate>) {
        session.plain_action = None;
        if session.reach != Reach::Root || !self.selected_rows_in(session) {
            return;
        }
        let filter = session.folded.filter();
        for n in 0..self.readings.len() as u32 {
            let (Some(haystack), Some((_, item))) = (self.readings.haystack(n), self.readings.get(n)) else {
                continue;
            };
            if let Some((score, matched)) = haystack.score(&session.pattern, &mut self.matcher, filter)
                && let Some(tier) = self.tiers.item(haystack, item, &session.folded, matched)
            {
                let len = item.title.chars().count() as u32;
                let kind = self.kinds.place(&item.kind);
                candidates.push(Candidate::new(Source::Reading(n), tier, kind, score, len));
            }
        }
        let Some(plain) = &self.plain else {
            return;
        };
        let mut best: Option<(Tier, u32, &ActionRef)> = None;
        for (action, haystack) in plain.actions() {
            if let Some((score, matched)) = haystack.score(&session.pattern, &mut self.matcher, filter)
                && let Some(tier) = self.tiers.item(haystack, plain.item(), &session.folded, matched)
                && best.is_none_or(|(best, best_score, _)| (tier, score) > (best, best_score))
            {
                best = Some((tier, score, action));
            }
        }
        if let Some((tier, score, action)) = best {
            let len = plain.item().title.chars().count() as u32;
            let kind = self.kinds.place(&plain.item().kind);
            candidates.push(Candidate::new(Source::SelectedText, tier, kind, score, len));
            session.plain_action = Some(action.clone());
        }
    }

    /// Adds the fallback Extensions' results to `candidates`, after what
    /// the Daemon learned is applied to the real matches there, if those
    /// leave rows on screen empty, and asks the query of every fallback not
    /// asked it yet. With the rows full, its results would sit below them
    /// unseen. Their points order them among themselves, below every real
    /// match: a fallback is never a Learned choice.
    pub(super) fn add_fallbacks(
        &self,
        session: &mut Session,
        candidates: &mut Vec<Candidate>,
        mut fallbacks: Vec<Candidate>,
        now: Instant,
    ) {
        if candidates.len() >= session.rows {
            return;
        }
        let searched = self.index.searched();
        for (n, ext) in self.extensions.iter().enumerate() {
            let live = &session.live[n];
            if !self.engine.fallbacks || live.asked || !ext.fallback() || ext.sender().is_none() {
                continue;
            }
            if !session.asks(ExtensionId(n), searched) {
                continue;
            }
            if let Some(debounce) = ext.asked() {
                let query = session.searched().to_owned();
                session.live[n] = Live::asking(query, None, now + debounce);
            }
        }
        if !self.history.is_empty() {
            let when = self.when(now);
            for fallback in &mut fallbacks {
                if let Some((extension, item)) = self.item(session, fallback.source) {
                    fallback.picked(self.frecency(extension, &item, when));
                }
            }
        }
        self.add_points(&mut fallbacks);
        candidates.append(&mut fallbacks);
    }

    /// Adds the near misses of the session's query, Indexed items and the
    /// Daemon's own, to `candidates`, unless the real matches already fill the
    /// rows: near misses rank below every real match, so they would never be
    /// seen, except those on screen when the query hasn't changed.
    /// `narrowed` is whether this search narrowed the last one's matches;
    /// then near misses are looked for among the last one's, if it looked for
    /// them and allowed as many typos. The candidates before `indexed` are the
    /// Indexed items, in slot order, and stay so; returns how many there are
    /// after.
    pub(super) fn add_near_misses(
        &mut self,
        session: &mut Session,
        candidates: &mut Vec<Candidate>,
        indexed: usize,
        narrowed: bool,
        fresh: bool,
    ) -> usize {
        let last = session.last_search.nearly_for.take();
        let narrow = narrowed && last.is_some_and(|last| last.narrows_near_misses_of(&session.folded));
        let typos = session.folded.tolerates_typos();
        let look = self.engine.near_misses && typos && candidates.len() < session.rows;
        let mut nearly = std::mem::take(&mut session.last_search.nearly);

        let Daemon {
            index,
            own,
            tiers,
            kinds,
            kind_places,
            ..
        } = self;
        let folded = &session.folded;
        let known = &candidates[..];
        // The near miss `source` is, unless it is a candidate already.
        let mut near_miss = |source: Source| {
            let (texts, len, kind) = match source {
                Source::Indexed(slot) => {
                    if known[..indexed].binary_search_by_key(&source, |c| c.source).is_ok() {
                        return None;
                    }
                    let ranked = index.ranked(slot)?;
                    // Most rows fail on their letters: their texts aren't
                    // looked up.
                    let (letters, initials) = ranked.letters();
                    if !folded.may_nearly_match(letters, initials) {
                        return None;
                    }
                    let kind = kind_places.place(slot.segment, ranked.kind());
                    (ranked.texts(), ranked.title_len(), kind)
                }
                Source::Own(n) => {
                    if known[indexed..].iter().any(|c| c.source == source) {
                        return None;
                    }
                    let own = own.get(n as usize)?;
                    let len = own.haystack.title.len() as u32;
                    (own.haystack.texts(), len, kinds.place(&own.item.kind))
                }
                Source::Live(..) | Source::Reading(_) | Source::SelectedText | Source::Unavailable => return None,
            };
            tiers
                .near_miss_texts(texts, folded)
                .then(|| Candidate::new(source, Tier::NearMiss, kind, 0, len))
        };
        let mut found = Vec::new();
        if look {
            let (within, all) = if narrow {
                (&nearly[..], None)
            } else {
                let initials = folded.typo_initials();
                (&[][..], Some(index.starting_with(initials, session.reach)))
            };
            let slots = within.iter().copied().chain(all.into_iter().flatten());
            let own_reached = match session.reach {
                Reach::Root => own.len() as u32,
                Reach::App(_) => 0,
            };
            let own = (0..own_reached).map(Source::Own);
            found.extend(slots.map(Source::Indexed).chain(own).filter_map(&mut near_miss));
        } else if typos && !fresh {
            let shown = session.shown.iter().take(session.rows);
            found.extend(shown.filter_map(|&(source, _)| near_miss(source)));
        }

        nearly.clear();
        if look {
            nearly.extend(session.last_search.narrowing.matched());
            nearly.extend(found.iter().filter_map(|candidate| match candidate.source {
                Source::Indexed(slot) => Some(slot),
                _ => None,
            }));
            nearly.sort_unstable();
            // A slot can be both a match and a near miss of another word.
            nearly.dedup();
            session.last_search.nearly_for = Some(session.folded.clone());
        }
        session.last_search.nearly = nearly;
        // The Indexed items first, in slot order, then the Daemon's own.
        found.sort_unstable_by_key(|candidate| candidate.source);
        let own = found.partition_point(|candidate| matches!(candidate.source, Source::Indexed(_)));
        candidates.extend(found.drain(own..));
        let added = found.len();
        candidates.splice(indexed..indexed, found);
        let indexed = indexed + added;
        candidates[..indexed].sort_unstable_by_key(|candidate| candidate.source);
        indexed
    }

    /// Applies what the Daemon learned from the user, and the user's
    /// keywords, to the candidates: each gets its points, from how well it
    /// matches and its Frecency (see [`crate::points`]). What the query names
    /// by an Alias goes first, with exact matches the Learned choice wasn't
    /// picked over, then the Learned choice. The candidates before `indexed`
    /// must be the Indexed items, in slot order. Returns the Action an Alias
    /// makes primary, with the Result it is for.
    pub(super) fn learn(
        &mut self,
        session: &mut Session,
        candidates: &mut Vec<Candidate>,
        indexed: usize,
        now: Instant,
    ) -> Option<(Source, String)> {
        session.via_alias = None;
        if session.key.is_empty() {
            self.add_points(candidates);
            return None;
        }
        let when = self.when(now);
        if !self.history.is_empty() {
            self.add_frecency(session, candidates, indexed, when);
        }
        let primary = self.add_named(session, candidates, when);
        self.add_points(candidates);
        self.add_learned(session, candidates, when.at);
        primary
    }

    /// Gives each candidate its Frecency. The candidates before `indexed`
    /// must be the Indexed items, in slot order.
    pub(super) fn add_frecency(&mut self, session: &Session, candidates: &mut [Candidate], indexed: usize, when: When) {
        let settings = *self.history.settings();
        self.cache_frecent();
        let mut frecencies = std::mem::take(&mut self.frecencies);
        self.frecent.picks.frecency(when, &settings, &mut frecencies);
        for (&(slot, counts), &frecency) in self.frecent.slots.iter().zip(&frecencies) {
            if let Ok(n) = candidates[..indexed].binary_search_by_key(&Source::Indexed(slot), |c| c.source) {
                if counts != Counts::Direct {
                    candidates[n].frecency = frecency as f32;
                }
                if counts != Counts::Shared {
                    candidates[n].direct = frecency as f32;
                }
            }
        }
        self.frecencies = frecencies;
        for candidate in &mut candidates[indexed..] {
            // The Selected text's rows carry no Frecency of their own.
            if matches!(candidate.source, Source::Reading(_) | Source::SelectedText) {
                continue;
            }
            if let Some((extension, item)) = self.item(session, candidate.source) {
                candidate.picked(self.frecency(extension, &item, when));
            }
        }
    }

    /// Works out each candidate's points, and the Tier band they reach,
    /// once its Frecency and what the query names are known.
    pub(super) fn add_points(&self, candidates: &mut [Candidate]) {
        let lift_threshold = self.history.settings().lift_threshold;
        for candidate in candidates {
            let extension = match candidate.source {
                Source::Indexed(slot) => Some(slot.extension()),
                Source::Live(extension, _) => Some(extension),
                Source::Own(_) | Source::Reading(_) | Source::SelectedText | Source::Unavailable => None,
            };
            let boost = extension.and_then(|extension| self.boosts.get(extension.0).copied());
            candidate.score(lift_threshold, boost.unwrap_or_default());
        }
    }

    /// Ranks what the query names. An Alias, typed alone or before an
    /// Argument, goes first. A Quicklink's keyword or one of an Item's names
    /// counts as an exact match, which a Learned choice can beat. An app's
    /// word counts as a word start, so an application named like the app
    /// ranks above its entry Item, and so does the title of an Item that
    /// takes Arguments, typed before one. In an app, only its Extension's Items'
    /// keywords count, typed first past its word. With a verb, an Alias
    /// before or after it names its Item too, if the Item offers the verb:
    /// the Alias picks the Item and the verb its Action. Returns the Action
    /// an Alias makes primary, with the Result it is for.
    pub(super) fn add_named(
        &self,
        session: &mut Session,
        candidates: &mut Vec<Candidate>,
        when: When,
    ) -> Option<(Source, String)> {
        let root = session.reach == Reach::Root;
        let mut words = session.key.split(' ');
        let first = if root { words.next() } else { words.nth(1) };
        let first = first.unwrap_or_default();
        let mut named: Vec<Keyword> = Vec::new();
        let mut primary = None;
        let alias = self.alias_named(session, first).filter(|_| root);
        if let Some(((keyword, alias), by_subject)) = alias
            && let Some(source) = self.alias_source(session, alias)
            && let offers_verb = self.verb_choice(session, source).is_some()
            && (offers_verb || !by_subject)
        {
            if offers_verb && let Err(at) = session.by_verb.binary_search(&source) {
                session.by_verb.insert(at, source);
            }
            named.push(Keyword {
                source,
                alias: true,
                frecency: Some(self.history.frecency(OWN, &alias_id(keyword), when)),
                tier: Tier::Exact,
            });
            if source != Source::Unavailable {
                primary = alias.action.clone().map(|action| (source, action));
            }
            session.via_alias = Some((source, keyword.clone()));
        }
        let typed = session.searched();
        let mut distances = Vec::new();
        if root {
            self.add_own_named(typed, &mut named, &mut distances);
        }
        let first_named = named.len();
        naming::leads(typed, self.index.longest_keyword(session.reach), |lead, _, _| {
            named.extend(self.index.keyed(lead, session.reach).map(|slot| Keyword {
                source: Source::Indexed(slot),
                alias: false,
                frecency: None,
                tier: Tier::Exact,
            }));
            false
        });
        self.add_keyed_with_typos(session, typed, first_named, &mut named, &mut distances);
        self.add_titled(session, typed, &mut named);
        if session.verb.is_some() {
            self.add_keyed_subject(session, &mut named);
        }
        for Keyword {
            source,
            alias,
            frecency,
            tier,
        } in named
        {
            let at_n = match candidates.iter().position(|c| c.source == source) {
                Some(n) => n,
                None if source == Source::Unavailable => {
                    candidates.push(Candidate::new(source, Tier::Exact, 0, 0, 0));
                    candidates.len() - 1
                }
                None => {
                    let Some((extension, item)) = self.item(session, source) else {
                        continue;
                    };
                    let mut candidate = Candidate::new(
                        source,
                        tier,
                        self.kinds.place(&item.kind),
                        session.max_score,
                        item.title.chars().count() as u32,
                    );
                    candidate.picked(self.frecency(extension, &item, when));
                    candidates.push(candidate);
                    candidates.len() - 1
                }
            };
            let candidate = &mut candidates[at_n];
            if alias {
                candidate.class = Class::Named;
                candidate.by_alias = true;
            }
            candidate.fine = candidate.fine.max(tier);
            if let Some(frecency) = frecency {
                candidate.frecency = frecency as f32;
            }
        }
        primary
    }

    /// Adds to `named` the Daemon's own Results whose keyword `typed` names:
    /// a Quicklink, with typos too, and an app's entry Item.
    fn add_own_named(&self, typed: &str, named: &mut Vec<Keyword>, distances: &mut Vec<usize>) {
        for (n, own) in self.own.iter().enumerate() {
            let Some((_, naming)) = naming::named(typed, &own.item.names, typos_for(&own.item), distances) else {
                continue;
            };
            named.push(Keyword {
                source: Source::Own(n as u32),
                alias: false,
                frecency: None,
                tier: match naming {
                    Naming::Exact => own.tier_cap(),
                    Naming::Typo => Tier::NearMiss,
                },
            });
        }
    }

    /// Adds to `named`, past `first_named`, the Items within reach that take
    /// Arguments whose keyword `typed` names with typos, with an Argument
    /// after it. One `named` lists from `first_named` on already, by its
    /// keyword exactly, isn't added again.
    fn add_keyed_with_typos(
        &self,
        session: &Session,
        typed: &str,
        first_named: usize,
        named: &mut Vec<Keyword>,
        distances: &mut Vec<usize>,
    ) {
        // A query without an Argument finds a keyword with typos as a Near
        // miss, so only one with words past the first is looked at here.
        let typed = typed.trim();
        if !typed.contains(char::is_whitespace) {
            return;
        }
        let Some(initial) = typed.chars().next().map(rank::fold) else {
            return;
        };
        let exact = named.len();
        for (keyword, slots) in self.index.keywords(session.reach) {
            if !keyword.starts_with(initial) || naming::nearly(typed, keyword, distances).is_none_or(str::is_empty) {
                continue;
            }
            for slot in slots {
                let source = Source::Indexed(slot);
                if named[first_named..exact].iter().any(|named| named.source == source)
                    || !self
                        .item(session, source)
                        .is_some_and(|(_, item)| typos_for(&item) == Typos::Forgiven)
                {
                    continue;
                }
                named.push(Keyword {
                    source,
                    alias: false,
                    frecency: None,
                    tier: Tier::NearMiss,
                });
            }
        }
    }

    /// Adds to `named` the Item within reach that takes Arguments whose
    /// title `typed` names, with an Argument after it, as a word start. Two
    /// Items with that title name neither, and nor does a title whose words
    /// a keyword holds. An Item `named` lists already isn't added again.
    fn add_titled(&self, session: &Session, typed: &str, named: &mut Vec<Keyword>) {
        let longest = self.index.longest_title(session.reach);
        if longest == 0 {
            return;
        }
        naming::title_leads(typed, longest, |lead, title, rest| {
            if rest.is_empty() {
                return false;
            }
            let Some(slot) = self.titled_alone(session, lead, title) else {
                return false;
            };
            let source = Source::Indexed(slot);
            if !named.iter().any(|named| named.source == source) {
                named.push(Keyword {
                    source,
                    alias: false,
                    frecency: None,
                    tier: Tier::WordStart,
                });
            }
            true
        });
    }

    /// The one Item within reach that takes Arguments whose title is `key`,
    /// as `naming::title_key` makes it, typed as `title`: none when two
    /// Items have it, or a keyword holds the words typed.
    fn titled_alone(&self, session: &Session, key: &str, title: &str) -> Option<Slot> {
        let mut titled = self.index.titled(key, session.reach);
        let (Some(slot), None) = (titled.next(), titled.next()) else {
            return None;
        };
        let squashed = naming::squash(title);
        let held = self.index.keyed(&squashed, session.reach).next().is_some()
            || session.reach == Reach::Root
                && (self
                    .keywords
                    .aliases
                    .keys()
                    .any(|alias| naming::is_squashed(alias, &squashed))
                    || self
                        .own
                        .iter()
                        .any(|own| own.item.names.iter().any(|name| naming::is_squashed(name, &squashed))));
        (!held).then_some(slot)
    }

    /// What the query typed for `item`'s Arguments: what follows the name
    /// the query names, or, if it takes Arguments, its title when that
    /// names it, whichever of the two covers more of the query.
    pub(super) fn typed_for<'q>(&self, session: &'q Session, item: &Item) -> Option<&'q str> {
        let typed = session.searched();
        if typed.trim().is_empty() {
            return None;
        }
        let by_name = naming::named(typed, &item.names, typos_for(item), &mut Vec::new()).map(|(rest, _)| rest);
        if !naming::takes_arguments(item) {
            return by_name;
        }
        let by_title = naming::after_title(typed, &item.title)
            .filter(|&(title, _)| {
                self.titled_alone(session, &naming::title_key(&item.title), title)
                    .is_some()
            })
            .map(|(_, rest)| rest);
        // A name may be the start of the title, as `keep-awake` is of "Keep
        // awake for": the title typed whole is not an Argument. Both rests
        // end the query, so the shorter one follows more of it.
        match (by_name, by_title) {
            (Some(name), Some(title)) => Some(if title.len() < name.len() { title } else { name }),
            (name, title) => name.or(title),
        }
    }

    /// The Alias the session's query names, typed alone or before an
    /// Argument as its `first` word, or else as the subject of its verb, and
    /// whether it is the subject.
    fn alias_named(&self, session: &Session, first: &str) -> Option<((&String, &Alias), bool)> {
        let aliases = &self.keywords.aliases;
        if let Some(named) = aliases
            .get_key_value(session.key.as_str())
            .or_else(|| aliases.get_key_value(first))
        {
            return Some((named, false));
        }
        let mut squashed = None;
        naming::leads(session.searched(), usize::MAX, |lead, _, _| {
            squashed = aliases.iter().find(|(keyword, _)| naming::is_squashed(keyword, lead));
            squashed.is_some()
        });
        if let Some(named) = squashed {
            return Some((named, false));
        }
        let subject = query_key(&session.verb.as_ref()?.subject);
        Some((aliases.get_key_value(subject.as_str())?, true))
    }

    /// Adds to `named` the Items the first words of the session's verb's
    /// subject name by their keyword exactly, as they would typed alone,
    /// among those that offer the verb, unless the query named them already.
    fn add_keyed_subject(&self, session: &mut Session, named: &mut Vec<Keyword>) {
        let Some(verb) = session.verb.as_ref() else {
            return;
        };
        let mut slots = Vec::new();
        naming::leads(
            &verb.subject,
            self.index.longest_keyword(session.reach),
            |lead, _, _| {
                slots.extend(self.index.keyed(lead, session.reach));
                false
            },
        );
        for slot in slots {
            let source = Source::Indexed(slot);
            if named.iter().any(|named| named.source == source) {
                continue;
            }
            match session.by_verb.binary_search(&source) {
                Ok(_) => {}
                Err(at) if self.verb_choice(session, source).is_some() => session.by_verb.insert(at, source),
                Err(_) => continue,
            }
            named.push(Keyword {
                source,
                alias: false,
                frecency: None,
                tier: Tier::Exact,
            });
        }
    }

    /// Ranks the strongest Learned choice that applies and is among the
    /// candidates (every Result of it, when several Extensions offer it) with
    /// the exact matches, and the exact matches first, unless the Learned
    /// choice was picked over them.
    pub(super) fn add_learned(&self, session: &Session, candidates: &mut [Candidate], at: u64) {
        let choices = self.history.learned(&session.key, at);
        let mut passed_over = None;
        for choice in &choices {
            for source in self.sources_of(session, choice.extension, choice.id) {
                if let Some(candidate) = candidates.iter_mut().find(|c| c.source == source) {
                    if candidate.class == Class::Rest {
                        // One that matches exactly, or is used enough to rank
                        // as if it did, goes with the exact matches.
                        candidate.class = if candidate.tier == Tier::Exact.coarse() {
                            Class::Named
                        } else {
                            Class::Learned
                        };
                    }
                    passed_over = Some(choice.passed_over);
                }
            }
            if passed_over.is_some() {
                break;
            }
        }
        // Exact matches go first, unless the Learned choice was picked over
        // them. With a Learned choice, only a true exact match does: one whose
        // habit lifted it to the band doesn't.
        for candidate in candidates.iter_mut() {
            if candidate.class != Class::Rest || candidate.tier != Tier::Exact.coarse() {
                continue;
            }
            let named = match passed_over {
                None => true,
                Some(passed_over) => {
                    candidate.fine.coarse() == Tier::Exact.coarse()
                        && !self
                            .history_key(session, candidate.source)
                            .is_some_and(|(extension, id)| passed_over.iter().any(|(e, i)| e == extension && i == id))
                }
            };
            if named {
                candidate.class = Class::Named;
            }
        }
    }

    /// Reorders the Results of each Identity among the places they ranked
    /// in, so the one the user picked through most takes the best of them:
    /// the thing ranks by its best Result, and leads with the user's way to
    /// it. Everything else stays put.
    pub(super) fn lead_with_direct_picks(&self, session: &Session, ranked: &mut [Candidate]) {
        if !ranked.iter().any(|candidate| candidate.direct > 0.0) {
            return;
        }
        let identity = |candidate: &Candidate| self.identity(session, candidate.source);
        let mut done: Vec<&str> = Vec::new();
        for first in 0..ranked.len() {
            let Some(id) = identity(&ranked[first]) else {
                continue;
            };
            if done.contains(&id) {
                continue;
            }
            done.push(id);
            let places: Vec<usize> = (first..ranked.len())
                .filter(|&n| identity(&ranked[n]) == Some(id))
                .collect();
            if places.len() < 2 {
                continue;
            }
            let mut group: Vec<Candidate> = places.iter().map(|&n| ranked[n]).collect();
            // Stable, so equal direct picks keep their ranked order.
            group.sort_by(|a, b| b.direct.total_cmp(&a.direct));
            for (&n, candidate) in places.iter().zip(group) {
                ranked[n] = candidate;
            }
        }
    }

    /// A Result's Frecency, shared with every Result of its Identity, and
    /// that of picks of the Result itself.
    pub(super) fn frecency(&self, extension: &str, item: &Item, when: When) -> (f64, f64) {
        let own = self.history.frecency(extension, &item.id, when);
        match &item.identity {
            Some(identity) => (self.history.frecency(IDENTITIES, identity, when), own),
            None => (own, own),
        }
    }
}
