# 43. The Selected text is read as the menu opens, and Extensions that sign up answer with Readings

Status: accepted (2026-12-09). Amends ADR 0005; amended by ADR 0044 (the Selected text stays on offer until the next highlight: after an Action ran on it too, and with no time limit unless `fresh_seconds` is set).

Highlighting text in a window and opening the menu should offer what can be done with that text: a sum, a link to open, a search, a transform. The text is the Wayland primary selection, the **Selected text**; what an Extension recognises in it is a **Reading**. The Daemon reads the text, Extensions sign up for it in their Manifest with patterns and answer with ordinary Results, and the plain text has a shared Item kind. This ADR sets the behaviour, the privacy rules and how the code does both.

## What the user sees

- **When.** The menu opens plainly: `kotodama toggle` on a menu that isn't visible, or `kotodama open` with no query, no `--view` and no `--app`. The primary selection changed within the last 30 seconds (`fresh_seconds`), in another window.
- **What shows.** Nothing is typed. At most three rows for the Selected text come first, then the usual Empty query:
  - the Readings, most specific first (link, email, path, colour, JSON, git reference, timestamp, date, then maths), as habit reorders them;
  - last, one plain row for the text itself. With no Reading it is the first Result.

  The plain row always shows, so the Empty query holds at most two Readings. The others aren't lost: typing finds them (below).
- **Enter on a Reading** copies its result, and the menu closes, as Enter on a calculator Result does today. No Toast follows. Its second Action, "Paste result", puts the result into the window the user came from: over the highlight where that window replaces a selection on paste, at the cursor elsewhere. A Reading that opens something, such as a link, opens it on Enter instead.
- **Enter on the plain row** runs the Action `[selected_text] primary_action` names, a web search unless the user sets another; when that Action isn't on offer, it copies the text. Its Action panel holds translate, define, the transforms and the counts.
- **Typing** keeps the Readings and the plain row in the search as ordinary Results: `sum`, `json`, `upper` or `translate` finds the row that offers it, ranked like any match. A query that matches none shows none.
- **Used once.** After an Action runs on a Reading or on the plain row, that Selected text isn't offered again. Esc, or closing without running anything, keeps it on offer until `fresh_seconds` have passed.
- **Ignored**: text over 64 kB, text that is empty or only whitespace, text highlighted in the menu's own search field, and text its source marks sensitive.
- **Speed.** With fresh Selected text, and only then, the menu waits up to 30 ms for the text and the fast Readings, so they are in the first frame. A source too slow to hand the text over loses its turn for that open; a Reading that comes later is a Late Result. With no fresh Selected text, the open is as it was.
- **One switch**, `[selected_text] enabled`, turns it all off.

## What is kept of the text

The rule covers the text read as the menu opens: **the Daemon and the Extensions never store it**.

- **It is read only on a plain open that finds a fresh change.** Until then a change of the primary selection is noted by its time alone, and its text is never read.
- **Nothing keeps it.** Not the History, the Usage log, a cache or a file; the Daemon drops it when the menu it was read for hides. The History keeps only the sorts of Readings picked (below).
- **An Extension never holds the Selected text itself once it has answered.** An Action may run on a Reading after the answer, so an Extension may hold a Reading's results, what its Actions need, until an Action runs on one of them, the next Selected text arrives, or ten minutes pass, whichever comes first. A Reading whose Item carries its own input in its kind (`text`, `url`, `file`) needs to hold nothing, and that is the better way where it fits.
- **It never reaches a log.** What carries it prints `<redacted>` in its place when debug-formatted:
  - `ItemKind::Text` its text, and `ToExtension::SelectedText` its text;
  - an `Item` of kind `text` its title and subtitle as well, since they show a line of that text;
  - a `Reading` its `sort` alone, and its whole Item as `<redacted>`: the title is worked out from the text, and the id and subtitle may hold it;
  - a `ShownResult`, the row a Front end gets, its Item as `<redacted>` beside its kind's name: a Reading's id, and the link or path of its kind, may hold the text;
  - a `ResultRef` that names a row of the Selected text, its id, as a `FromFrontEnd::RunAction` carries it;
  - an `ItemRef`, as `ToExtension::RunAction` names a Reading's Item back to its Extension, everything but its kind's name, always: nothing in it tells a Reading from any other Item;
  - in the Daemon, the event that brings the text, the Readings it holds, and the plain row, none of which prints anything of the text or of a Reading's Item.
- **It leaves the machine** only when the user runs an Action that needs the network, such as the web search.

**A result the user copies is an ordinary copy.** Enter on a Reading, "Paste Result", or Copy on the plain row puts a text on the clipboard because the user asked for it, as any other copy does, and the clipboard history may keep it like any other. That copy is the user's act on a result; the rule above is about the text the Daemon reads without being asked.

## Noting a change without reading it

The Daemon's desktop thread (`kotodamad/src/desktop.rs`) already binds data-control to copy and paste, but connects only on the first paste, and `kotodama_extension::wayland::data_control` destroys every primary-selection offer as it arrives.

- **With `[selected_text] enabled`, the desktop thread connects when the Daemon starts**, and waits for the compositor as it does now, rather than on the first paste. With the switch off it connects on the first paste, as before.
- **`DataControlHandler` gets the primary-selection offer.** A new method, `primary_selected(offer, mimes)`, takes the offer with the MIME types it announced. The default destroys it, so the clipboard Extension is unchanged. The Daemon's handler keeps the newest offer and destroys the one before; a `PrimarySelection` with no offer drops it.
- **The noted time is the last announcement's.** Each announcement replaces the held offer and stores its time in an `AtomicU64` the Daemon reads (milliseconds on the Daemon's monotonic clock; 0 for nothing usable). Measured on Hyprland with Chrome, a mouse drag announces a change about every 10 ms while it lasts, and a double or triple click two or three within 300 ms; the last one is when the user finished highlighting. Each costs the desktop thread one event and the Daemon's own thread nothing: it isn't woken by a change.
- **The first announcement after data-control binds is not a change.** The compositor announces the selection that stands whenever a client binds, at Daemon start and again when the thread reconnects after the compositor went away, and that selection may be hours old. Its offer is destroyed and nothing is noted.
- **What can't be Selected text is noted as nothing**, and its offer destroyed: an offer with no text MIME type, or one that carries `x-kde-passwordManagerHint` (sensitive, as the clipboard Extension reads it). Chrome also announces offers that hold no text at all (0 bytes); one replaces the offer before it like any other, and reads as empty when the menu opens, which is no Selected text.
- **A change noted while one of the Daemon's menus was visible is the menu's own**, text highlighted in its search field, and isn't offered. The Daemon knows a menu is visible from `FromFrontEnd::Shown` to `FromFrontEnd::Hidden` (or `Closed`), and compares the noted time with that span.

The compositor check so far covers Chrome on Hyprland. Firefox, a terminal, keyboard selections, and whether a focus change announces the same selection again are not yet seen. A selection announced again on a focus change would look fresh; if one is, the freshness rule is revisited.

## Reading it on open, inside 30 ms

- **Nothing new happens without fresh Selected text.** On a plain open the Daemon loads the atomic: no change within `fresh_seconds`, a change that was the menu's own, or one already used (below) ends it there. That is one load and two comparisons; the menu opens as it does without the feature.
- **With fresh Selected text, the desktop thread reads the offer it holds**: a pipe, `receive` in the best text MIME type (the clipboard Extension's order, UTF-8 first), then reads until end of file, until 64 kB and one byte, or until the deadline, 30 ms after the request. Empty, only whitespace, over 64 kB, not UTF-8, or the deadline passed: no Selected text this open, and a slow source has lost its turn. The text goes to the Daemon's thread as an `Event`.
- **The Daemon holds the open back**, as `open --view` holds it for its View (ADR 0014), until every Extension asked has answered `done` or the 30 ms from the request are up. It then ranks the Empty query of the menu it opens with the Readings in, and passes `Open` or `Toggle` on, so the first frame shows them. The rows are that menu's alone: no other menu shows, finds or runs them, gets their late Readings, or waits for them on its Empty query. A Reading that comes later is a Late Result (ADR 0020), with the open as its keystroke.
- **Whether a `toggle` opens the menu** the Daemon knows from `Shown` and `Hidden`, which every Front end sends. A `toggle` that closes the menu reads nothing.

## Asking for Readings

- **The Manifest signs up**, with regular expressions in Rust's `regex` syntax, as a Live query's triggers:

  ```toml
  [selected_text]
  patterns = ['^[\s\d.,+\-−*/×÷^%()]*\d[\d.,]*[\s+\-−*/×÷^%()][\s\d.,+\-−*/×÷^%()]*\d[\s\d.,+\-−*/×÷^%()]*$']
  ```

  At least one pattern; the Daemon refuses a Manifest whose pattern doesn't compile, as it does a trigger. A pattern matches anywhere in the text unless it is anchored.
- **`ToExtension::SelectedText { id, text }`** goes, once per plain open, to each running, usable Extension that signed up, isn't refused, and has a pattern that matches the Selected text. Nothing else sends an Extension the text, except a run of its Contributed action on the plain row (below).
- **`FromExtension::Readings { selected_text, readings, done }`** answers it, in as many batches as the Extension likes, the last marked `done` even when it found nothing, so the open waits no longer than it must. Each `Reading` is an ordinary `Item` and its `sort`.
- **A Reading's `sort`** names what it recognised. The sorts the Bundled extensions use, most specific first, are `READING_SORTS` in the protocol: `link`, `email`, `path`, `colour`, `json`, `git`, `timestamp`, `date`, `maths`. Another Extension may name its own sort, a lowercase name; it ranks after these.
- **What the Daemon refuses.** It rejects, with a `ToExtension::Rejected` that says why, a Reading whose sort isn't a name, whose Item is of another Extension's kind, or whose id one of its Extension's Items, Live results or View Items has, or another of its Readings of the open, so that its Extension's `run_action` tells it from its other Results by the id. It takes up to 16 Readings from one Extension per open, across its batches, and drops the rest. Readings for an open that is over, from an Extension not asked, or sent after its `done`, are dropped before anything in them is looked at: the Extension is told nothing, and the Daemon logs, at `debug`, a line that names the Extension alone.
- **A row says it is the Selected text's.** A Reading's row and the plain row carry `ShownResult::selected_text`, and a Front end names such a row back with `ResultRef::selected_text`. The Daemon looks for a row so named among the open's Readings and its plain row alone, in the menu the text was read for, and never among them for a row not so named. So a Reading's row runs the Reading for as long as it shows, whatever its Extension sends under the same id since, Item, Live result or View Item; and neither a Reading nor the plain row is reached by an id alone: not by the Fixed menu, an Alias or the History.
- **A Front end gets of a Reading what it draws**: its title, its subtitle, and the link, path or text of its kind, each cut to its first kilobyte on a character boundary, as the plain row's text is; none of its names and keywords; and its id and Actions whole, since it names the row back by the id. The Daemon keeps the whole Item, and the Extension's `run_action` gets its kind whole.
- **Not a Live query.** A Live query is the query, sent per keystroke after its debounce; this is the Selected text, sent once per open and never the query. An Extension may have both. The ids are counted apart from Live queries' and name the open. There is no cancel: once the menu hides or opens again, answers to the old id are dropped.
- **What an Extension does with a Reading's Actions.** The primary Action, "Copy Result", copies the result (`Outcome::Copy`, which closes the menu), and the second, "Paste Result", pastes it (`Outcome::Paste`). A Reading that opens something has that as its primary instead. The Daemon adds nothing to a Reading's Actions: **no Contributed action reaches a Reading**, whatever its kind, `text` included, so what was read from the text goes to no Extension but the one that read it.

## The plain row

- **The Daemon owns it**, as one of its own Results (ADR 0005): extension `kotodama`, id `selected-text`. It holds the text, which belongs to no Extension, and every Extension may add to it.
- **Its kind is the new shared kind `text`**, `ItemKind::Text { text }`, so Contributed actions by kind reach it. This amends ADR 0005, whose own Results take none because their kinds are namespaced. Any Extension may give its own Items the kind `text`, such as a note or a clipboard entry, and the same Actions reach those. A Contributed action on it gets the text whole in `run_action`'s `item`, when the user runs it.
- **Enter runs the Contributed action `[selected_text] primary_action` names**, `web-search/search` unless the config says otherwise, through `ShownResult::primary` as a verb's choice is sent. When that Action isn't on offer, Enter runs the row's own Action, Copy. The rest of its Action panel is the Contributed actions on `text`.
- **A Front end gets the text cut to its first kilobyte**, on a character boundary. It names the Result by `ResultRef`, as one of the Selected text's rows, and never sends the text back, and the row shows a line of it. A Contributed action gets it whole.

## Placing and ranking

- **On the Empty query, at most three rows come first: up to two Readings, then the plain row.** With no Reading the plain row is the first Result. Readings past the second aren't on the Empty query; they stay in the search, where typing finds them. The usual Empty query follows, each thing once. The rows are put ahead of the ranking that stands (ADR 0023), which is ranked no differently and never holds them.
- **The Readings' order.** First the sorts habit has picked for this sort of Selected text, by their Frecency (below). Then by `READING_SORTS`, then any other sort by name, then in the order the Extensions answered. The first two in this order are the ones on the Empty query.
- **Once the user types**, every Reading and the plain row join the search as ordinary Results. They are matched as the Daemon's own Results are, a handful scanned on every keystroke: a Reading by its title, names and keywords, weak ones too, as any Result, but never by its subtitle, which may be the text itself, so `sum` or `json` finds the Reading that offers it; the plain row by the keywords of its Actions, own and Contributed, and never by the text, and the Action whose keyword the query names is primary, as with a Verb (ADR 0038): `translate` finds the plain row with Translate on Enter. They carry no Frecency of their own and are no answers.

## Habit without the text

- **The sort of Selected text** is the set of sorts its Readings have, such as `date+maths`.
- **A run on a Reading counts one pick** of the Daemon's own id `reading:<the set>:<the sort picked>`, as `reading:date+maths:date`. That is all the History keeps: never the text, the Reading's id or its title. Clearing the History clears these with the rest.
- **The order is by Frecency, per sort.** For a Selected text of the set `date+maths`, the sorts with picks under that set come first, highest Frecency first, decayed as every pick in the History is. One stray pick moves a sort up only as far as its Frecency carries it.
- **Nothing else learns from it.** A Reading is never a Learned choice, the Reading's own Item gets no Frecency, and the Usage log records nothing of the pick. A run on the plain row records nothing.

## Used once, and forgotten

- **Once an Action runs on a Reading or the plain row**, that change of the primary selection is used: the Daemon notes its time, and offers nothing until the next change.
- **Esc, or closing without running anything**, leaves it on offer until `fresh_seconds` have passed since the change.
- **The text and the Readings are dropped when the menu they were read for hides** (`Hidden`, `Closed`) or goes away, or when the menu is asked to open or close again, and a read still under way goes with them: its answer is for no open. Another menu hiding ends nothing, nor does a `Hidden` or `Closed` that comes while the open still waits for the text or its Readings: the menu hasn't been asked to open yet, so it is of the showing before. Nothing keeps them between opens: a later open within the time reads the offer again.

## Config and `kotodama check`

```toml
[selected_text]
enabled = true                       # the one switch
fresh_seconds = 30                   # how long after a change the text is offered
refused = []                         # Extensions that never get it
primary_action = "web-search/search" # what Enter runs on the plain row
```

- **An Extension gets the Selected text two ways**: its Manifest's `[selected_text]` patterns, or a Contributed action on `text`, which gets the text when the user runs it on the plain row.
- **A refused Extension gets it neither way**: it is never sent `selected_text`, and its Contributed actions on `text` aren't offered on the plain row. A name that is no Extension's is a Problem.
- **`ToFrontEnd::Status` carries `selected_text`**: `None` with the switch off, else a `SelectedTextReaders` with `sent_to`, every Extension that gets the text either way and isn't refused, and `refused`. `kotodama check` prints it above the problems, `Selected text: sent to calculator, text-tools, web-search; refused: notes` or `Selected text: off`. It is no problem, so the exit code doesn't change.

## In protocol 1.0

The additions go into protocol 1.0, whose layout is pinned again, rather than into a 1.1. Protocol 1.0 has never been released: no tag names it, release-please stands at 0.0.0, neither crate is on crates.io, and no release is planned yet. ADR 0026 lets 1.0 change until the v1 release by deleting `tests/layouts/1.0.txt` and pinning it again, as ADR 0037 and ADR 0042 did. A 1.1 would serve peers that speak 1.0 alone, and there are none: every Front end and Extension that speaks 1.0 is built from this repository. It would cost a field left out with `unread`, a `Since` on each new variant, Results of the `text` kind filtered out for a 1.0 Front end, a Front end on 1.0 that gets Readings only on `open`, and crates at 1.1 whose 1.0 was never published.

- **New**: `ToExtension::SelectedText`, `FromExtension::Readings` with `Reading`, `FromFrontEnd::Hidden`, `ItemKind::Text` with `"text"` in `SHARED_KINDS`, `ToFrontEnd::Status`'s `selected_text` (`SelectedTextReaders`), `READING_SORTS`, the Manifest's `[selected_text]` (`SelectedTextPatterns`), and `selected_text` on a `ShownResult` and a `ResultRef`.
- **Every new variant and field is at the end** of its enum or struct. The `text` field sits at the end of an Item and an `ItemRef`, after `yields`, apart from the other kinds' fields: fields are numbered by position, and one put among them would renumber every field after it, which the TypeScript example's hand-written protobuf codec reads by number. Every Item of another kind carries it as nothing: one byte in postcard, nothing in protobuf.

## Cost

- **An open with no fresh Selected text**: one atomic load and two comparisons, no read, no message.
- **At rest, with the switch on**: the desktop thread connects to Wayland when the Daemon starts, where without the switch it connects on the first paste. What bounds it: one connection for the Daemon's life, the one the first paste would open anyway (a socket, the registry, the seat's data-control device and the connection's buffers), and at most one held offer, a proxy and its MIME types. It doesn't grow with use: each announcement replaces the offer before it, and only the time is noted. Nothing here is measured.
- **Per Item**, for the absent `text`: one byte in postcard, nothing in protobuf, about 6 bytes in msgpack (the key `text` and a nil, as Items are maps) and 12 in JSON (`,"text":null`).
- **With fresh text**: a read of at most 64 kB, a regular expression per pattern of each signed-up Extension over it, and at most 30 ms before the first frame.

## Considered options

- **The Extensions read the primary selection themselves.** Rejected: every Extension would hold a Wayland connection, see every selection, and read it whenever it liked.
- **Read the text on every change.** Rejected: the text would sit in the Daemon whether or not the menu opens, which the privacy rule forbids.
- **Note the first announcement's time.** Rejected: a drag announces a change every 10 ms, so the first marks when the highlight began, not when it was done.
- **Read on `Shown`.** Rejected: the menu is mapped by then, and the Readings would never be in the first frame.
- **Read on every `toggle`, without knowing whether the menu opens.** Rejected: a `toggle` that closes the menu would read the text, which the privacy rule forbids.
- **Answer with Live results.** Rejected: a Reading needs its sort, has no score against a query, and an Extension would have to tell a Live query from the Selected text by its id.
- **The Daemon adds Copy Result and Paste Result to every Reading.** Rejected: a link opens on Enter, so the Extension decides its Actions, and `Outcome::Copy` and `Outcome::Paste` already do both.
- **A Toast after a copy.** Rejected: a copy closes the menu, as the calculator's does, and the copied result is what the user asked for.
- **Keep a copied result out of the clipboard history.** Rejected: it is the user's own copy, and the clipboard history keeps copies.
- **Order the Readings by the sort picked last.** Rejected: one stray pick would reorder them; Frecency is how every other habit in the menu decays.
- **A Bundled extension owns the plain row.** Rejected: the row needs the text, which only the Daemon holds, and Enter belongs to whichever Extension the user sets.
- **Refuse an Extension in its own `[extensions.<name>]` table.** Rejected: one `refused` list keeps every trust decision about the text in one place, beside the switch.
- **Keep the History of Readings by their Items.** Rejected: an Item's id or title may hold the text.
- **Protocol 1.1, a minor version that only adds.** Rejected while 1.0 is unreleased, for the reasons in "In protocol 1.0".
