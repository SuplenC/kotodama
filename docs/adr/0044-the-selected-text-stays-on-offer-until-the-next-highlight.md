# 44. The Selected text stays on offer until the next highlight

Status: accepted (2026-12-10); amends ADR 0043

ADR 0043 offered a highlight once, and for 30 seconds: after an Action ran on a Reading or on the plain row the menu opened as usual until the next highlight, and so it did 30 seconds after the highlight (`fresh_seconds`). In use, the menu should always propose the selection: a user who copied a sum opens the menu again to paste it, or to search the same words, or comes back to the menu a few minutes after highlighting, and finds the rows gone though the text is still highlighted.

## What it does

- **A highlight is offered on every plain open**, whether or not an Action ran on it before, until the primary selection changes again.
- **There is no time limit by default.** `[selected_text] fresh_seconds` has no default: left out, a highlight is offered however long ago it was made. Set, it is a whole number of seconds from 1, with no upper bound, and the highlight is offered only within that many seconds, as ADR 0043 had it. 0 or less is a Problem, whose message says to leave the key out for no limit; no number stands for "no limit".
- **Text highlighted in one of the Daemon's menus is still never offered.** It is the menu's own: a change noted while a menu shows is noted as the menus' own when that menu hides, and no open reads it. That is the only change the Daemon remembers past an open, and only by its time.
- **A selection that is gone offers nothing.** When its owner clears it or goes away, the compositor announces an empty primary selection and the desktop forgets the change, so no open reads it. An offer that reads as nothing, as Chrome's empty offers do, is read on each plain open and ends at once when the source closes its pipe, within the 30 ms an open waits at most; the menu opens without rows for it.
- **Each open reads the text afresh and asks for its Readings again.** The Extensions' rule stands: an Extension holds a Reading's results until an Action runs on one of them, the next Selected text arrives, or ten minutes pass. Once an Action ran, the next open sends the Selected text again, so the Extension answers with fresh Readings and holds their results anew.
- **Nothing else changes.** The text is dropped when the open is over, nothing of it is logged or stored, an open waits 30 ms for it at most, text over 64 kB is none, and the History counts the sort of a picked Reading on every run.

## Considered options

- **Keep "used once".** Rejected: it hides what the user still has highlighted, and they must highlight it again to act on it twice.
- **Offer it again only after Esc, or after some Actions.** Rejected: a rule per Action is one more thing to learn, and "the highlight is on offer until the next one" is the one the user already expects.
- **Keep a default limit, longer than 30 seconds.** Rejected: any limit makes the rows vanish at a moment the user can't see coming. The time is the user's to set.
- **A number that means no limit**, such as `fresh_seconds = 0`. Rejected: leaving the key out says it, and 0 reads as "never".
- **Stop reading a change whose read came back empty.** Rejected for now: an empty answer can't be told from a read that failed for a moment, and remembering it would hide a real highlight until the next one; reading an empty offer costs one pipe that closes at once.
