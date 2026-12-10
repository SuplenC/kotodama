# Kotodama demo guide

Kotodama is a command menu: you type, and it finds and does things. This
desktop is a demo, with a few projects, scripts, clipboard entries, Aliases and
Quicklinks made up for it. Everything here starts from the menu.

Close this window with Ctrl+Shift+Q, or keep it open beside the menu.

## Keys

On the desktop:

- Ctrl+Space: open or close the menu.
- Ctrl+Shift+H: the clipboard history.
- Ctrl+Shift+B: the bookmarks View (the shell example Extension's).
- Ctrl+Return: a terminal (foot). Ctrl+Shift+Q closes a window.

In the menu:

- Up and Down (or Ctrl+P and Ctrl+N) move the selection; PageUp and PageDown
  jump.
- Enter runs the selected Result's primary Action.
- Ctrl+K opens the Action panel: every Action of the Result, then other
  Extensions' Contributed actions.
- Ctrl+Shift+Backspace forgets the selected Result.
- Ctrl+Z, while the Toast shows, puts back what was forgotten.
- Tab, or Enter, on an app's Result enters the app (see below).
- Esc clears a list's filter, pops a View, leaves an app, or closes the menu.

With nothing typed, the menu shows the Results you use most at this time of
day, then a fixed menu: this guide, the clipboard history and "Clear history".

## Finding things

- Matching ignores case and accents, and the words of a query match in any
  order. A single letter matches only at the start of a word.
- Initials of consecutive words match: `fs` finds Foot Server, `fc` Foot Client.
- Typos are forgiven, one per 4 letters, never in the first letter:
  `featerpad` and `fetherpad` find FeatherPad.
- A subtitle is searched once the query has 3 letters.
- A trailing space makes the last word a whole word.

## Every Extension is an app

Each Extension has an app, found by its title and its word: `projects`,
`calc`, `emoji`, `clipboard`, `system`, `web`. Tab or Enter on its Result
enters it: a chip names the app, and before anything is typed a card says
what it does, with a few queries to try, over its commands and the Items
you pick most. Typing then searches that Extension alone. Backspace on the
empty box, or Esc, goes back to the whole search.

Some Items show only in their app: the emoji and the clipboard history stay
out of the search, so nothing there crowds out apps and files.

## Highlighted text

Highlight text in foot or FeatherPad, then press Ctrl+Space: the first rows
are what can be done with it. Up to two Readings come first, then a row for
the text itself, then the usual rows.

- `+475,237 -331,601`: the sum, `143,636`. Enter copies `143636` and closes
  the menu; open FeatherPad, highlight it there, and Ctrl+K, "Paste Result"
  puts the result over it.
- `12 30 45` or `1700000000`: the sum of a list, or the date a timestamp is
  (see Calculator below).
- `example.com` or `~/Projects`: a row that opens it (see The web below).
- `SuplenC/kotodama#42`: a row that opens the issue on GitHub (see Projects
  and scripts below).
- A few plain words: only the row for the text. Ctrl+K on it offers Copy,
  Search the Web, Translate and Define; typing `translate` puts Translate on
  Enter.

A highlight stays on offer until you highlight something else: after Enter or
Esc, open the menu again and its rows come first again. `fresh_seconds = 30`
offers it only for 30 seconds after the highlight. `[selected_text]` in the demo's config turns it
off (`enabled = false`), keeps it from an Extension (`refused`), or changes
what Enter does on the row for the text (`primary_action`).

## Apps

Every desktop app is a Result. Try `fea` (FeatherPad), `foot`, and `htop`,
which runs in a terminal since its desktop file asks for one. On an equal
match an app ranks before other kinds. Emoji stay out of the search, so
`feather` shows FeatherPad and no 🪶.
Ctrl+K on an app shows its desktop actions, if it has any.

## Projects and scripts (the folders Extension)

The demo's `~/Projects` holds a few git repositories:

- `aurora` opens the project in a terminal, in a tmux session named after it.
  Ctrl+K offers "Open Terminal Here", "Open in Lazygit", "Open in File
  Manager", "Copy Path", and "Paste path", which the shell example Extension
  contributes to every project.
- `aurora#aurora-feature-x` is a linked worktree, shown under its repository
  and named after its folder.
- `api` finds `work/api` and `home/api`: two projects with one name, told apart
  by their parent folders.
- `nimbus` and `dotfiles` are plain repositories.

The demo's `~/Scripts` holds executable scripts, each run in a terminal that
stays open:

- `deploy` finds "Deploy staging", named by its header comment
  (`# kotodama: name=Deploy staging`).
- `greet` asks for its arguments in a form first (`args=prompt`).
- `backup` runs in the background as a job (`terminal=false`); the menu lists
  it while it runs.
- `cleanup` shows as "work › cleanup": scripts in subfolders keep their folder.

Add a repository to `~/Projects` or a script to `~/Scripts` from the terminal
and it shows up within a moment.

Highlight a git reference in any window and open the menu: `SuplenC/kotodama#42`
opens that issue or pull request on GitHub, the address of an issue, a pull
request or a commit on GitHub, GitLab or Codeberg opens as it is, and a commit
SHA such as `0053d5e` searches GitHub for it. A bare `#42` asks which
repository it is in, among the projects with a remote on one of those forges;
the demo's projects have no remote, so here it shows no row.

## Calculator

Its answer takes the top row; Enter copies it, and Ctrl+K offers "Copy
Expression and Answer".

- Math: `2^10`, `(3 + 4) * 2`, `sqrt 2`.
- Units: `12 km in mi`, `100 F to C`, `3 weeks in days`.
- Currency: `100 usd to eur`, at the European Central Bank's rate (it needs
  the network).
- Dates: `today + 3 weeks`, `christmas - 1 month`, `in 3 weeks`, `10 days ago`.
- Days between: `days until dec 25`, `how many days til xmas?`, `days since
  last easter`, `days until friday`.
- Time zones: `5pm PT in Warsaw`, `now in Tokyo`, `what time is it in Tokyo`.
- Anything after `=` that evaluates: `= pi`.
- Highlighted text: highlight `+475,237 -331,601`, `12 30 45` or
  `1700000000` in another window, then open the menu. The first row is the
  result, the sum (with the count, average, min and max under it) or the
  date; Enter copies it, and Ctrl+K offers "Paste Result".

A number alone (`42`) or words get no answer, so they never push other
Results down. In the calculator's app (`calc`, then Tab) everything typed is
evaluated, and its card lists examples such as `15min in sec`.

## Emoji and symbols

Every emoji and the common symbols, in the Emoji app alone: the search
leaves them out and shows the "Emoji" app's Result instead. Type `emoji` and
press Tab, then `fire`, `thumbs`, `like`, `arrow right` or `command` (⌘).
Esc goes back to the search. Enter types the
character into the window the menu was opened from; Ctrl+K offers "Copy" and a
"Type" Action for each skin tone. Open FeatherPad, then the menu, and pick one
to see it typed.

## Text tools

Highlight text in foot or FeatherPad, then open the menu: when it is JSON, a
colour code, Base64 or percent-encoded, the first row reads it. Try
`{"a":[1,2]}` (pretty-printed), `#ff8800` (`rgb(255, 136, 0)`),
`aGVsbG8gd29ybGQ=` (`hello world`) or `caf%C3%A9` (`café`). Enter copies the
result; Ctrl+K offers "Paste Result", which replaces the highlight, and the
other notation or style. The row for the text itself has the transforms in
Ctrl+K, and typing `upper`, `lower`, `title`, `trim`, `sort` or `count` makes
one its Enter.

With nothing highlighted, the Text Tools app (`text`, then Tab) does the same
for what is typed or pasted in it: `Hello World` gives its uppercase,
lowercase and counts, and `aGVsbG8gd29ybGQ=` reads as `hello world` in the
top row.

## Clipboard history

Ctrl+Shift+H, or "Clipboard History" in the Clipboard app (`clipboard`, then
Tab), lists what was copied, newest first; a few entries are there from the
start. Typing filters the list. Enter pastes into the window the menu came
from; Ctrl+K offers "Copy to Clipboard", "Show Details" and "Delete from
History". Copy something in foot or FeatherPad and it joins the list. In the
Clipboard app, entries are also found by their text: try `ssh`. The whole
search leaves them out. What reads as a one-time code (six digits alone) or a
secret token (a private key, an API key) is never kept: copy `482913` and it
stays out of the list. `ignore` in `[extensions.clipboard]` sets the regular
expressions that leave text out, and `ignore = []` keeps everything.

## Your keywords: Aliases and Quicklinks

Both live in the demo's config file.

- `ed` is an Alias for FeatherPad: it ranks first, with a badge naming it.
  Words after an Alias are its Result's Argument.
- `aur` is an Alias for one Action of a project, "Open Terminal Here" on
  aurora, which becomes its primary Action.
- `gh` is a Quicklink to GitHub; `github` finds it by its title too.
- `yt cats` reads "Search YouTube for “cats”".
- `say hello` is a Quicklink that runs a command, here a terminal that echoes.
- `guide` is the Quicklink that opened this file.

There is no browser in the demo: whatever would open a web page shows a
terminal saying what it would have opened.

## Windows and power (the system Extension)

Every open window is a Result, found by its title or app id, on any
compositor with wlr-foreign-toplevel-management; this desktop is sway. Open a
terminal or two (Ctrl+Return), then type `foot`: the app comes first, its
windows after it. Enter focuses a window; Ctrl+K offers "Close Window",
"Minimize", "Toggle Maximized" and "Toggle Fullscreen" (sway has no minimizing,
so that one does nothing here). Close a window and its Result goes.

"Power Off", "Reboot", "Suspend", "Lock Screen" and "Log Out" are Results too,
found by `shutdown`, `restart`, `sleep`, `lock` or `logout` as well. Power Off,
Reboot and Log Out ask first in a small form: a second Enter runs them, Esc
leaves. They go through logind, which the demo's container doesn't run, so here
each says why it failed, and Hibernate isn't listed (it is only when logind can
hibernate).

## Views

Extensions push Views on top of the search: lists, forms, details and
progress. Esc pops one at a time, and closing the menu keeps them, so it opens
again where it was.

- Ctrl+Shift+B lists the shell example's bookmarks; typing filters them.
- `timer 5` counts down five seconds in a progress View. Enter on plain
  `timer` asks for the seconds in a form. Its second Action, "Start a labelled
  timer" (Ctrl+L, or Ctrl+K), asks for a label in the Extension's own form:
  Tab moves between fields, Enter submits.
- Ctrl+Shift+H is the clipboard's list View; "Show Details" on an entry is a detail
  View.

## The web

When the real matches leave rows empty, the bottom rows offer "Search
DuckDuckGo for …", Google and Wikipedia: type something nothing matches, such
as `wayland compositors`. A query that looks like an address, such as
`example.com` or `localhost:8080`, opens it from the top row.

Highlight a link, an email address or a path that exists in another window,
then open the menu: the first row opens it, and its second Action copies it.
Highlight anything else and Enter on its row searches the web; Translate and
Define are in its Action panel, and typing `translate` or `define` puts them on
Enter.

## AI

Start the demo with your Claude API key (`ANTHROPIC_API_KEY=sk-ant-... just
demo`), then type `?` and a request in plain words: `? open a terminal`, `?
start a 10 second timer`. The model proposes Actions other Extensions offer;
nothing runs until you press Enter on one. Without a key the AI Extension stays
off.

## Ranking that learns

- Every pick raises its Result (its Frecency), more at the time of day you
  usually pick it.
- Pick the same Result 3 times for one query and it becomes that query's
  Learned choice: it comes first for that query and for the ones that extend
  it. Try picking `foot` from `f` three times, then type `f` again.
- Ctrl+Shift+Backspace (or "Forget" in Ctrl+K) forgets one Result's History.
  A Toast says "Forgot …" for a minute, and Ctrl+Z puts it back. Later, type
  `undo` for the same.
- Ctrl+K also offers "Clear the history of" the Result's Extension.
- "Clear history" (type `clear history`) forgets everything, and can be undone
  the same way.

## What the demo can't show

- Hyprland's keyboard shortcuts, and moving windows between workspaces or
  floating them: those come from the Hyprland Extension, and this desktop is
  sway.
- Powering off, suspending, locking or logging out: the container has no
  logind.
- Web pages: there is no browser.
- Notifications: there is no notification daemon, so a finished job or timer
  says so only in the menu.
- The speed: the menu is drawn in software and sent over VNC.

The full documentation is the README at https://github.com/SuplenC/kotodama.
