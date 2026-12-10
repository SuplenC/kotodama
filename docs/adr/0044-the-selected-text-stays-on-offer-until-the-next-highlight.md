# 44. The Selected text stays on offer until the next highlight

Status: accepted (2026-12-10); amends ADR 0043

ADR 0043 offered a highlight once, and for 30 seconds: after an Action ran on a Reading or on the plain row the menu opened as usual until the next highlight, and so it did 30 seconds after the highlight (`fresh_seconds`). In use, the menu should always propose the selection: a user who copied a sum opens the menu again to paste it, or to search the same words, or comes back to the menu a few minutes after highlighting, and finds the rows gone though the text is still highlighted.

## What it does

- **A highlight is offered on every plain open**, whether or not an Action ran on it before, until the primary selection changes again.
- **There is no time limit by default.** `[selected_text] fresh_seconds` has no default: left out, a highlight is offered however long ago it was made. Set, it is a whole number of seconds from 1, with no upper bound, and the highlight is offered only within that many seconds, as ADR 0043 had it. 0 or less is a Problem, whose message says to leave the key out for no limit; no number stands for "no limit".
- **Text highlighted in one of the Daemon's menus is still never offered.** It is the menu's own: a change noted while a menu shows is noted as the menus' own when that menu hides, and no open reads it. That is the only change the Daemon remembers past an open, and only by its time.
- **A selection that is gone offers nothing.** When its owner clears it or goes away, the compositor announces an empty primary selection and the desktop forgets the change, so no open reads it.
- **An offer read as no text is read once.** When the source closes its pipe after bytes that are no Selected text (none, only whitespace, not UTF-8, as Chrome's empty offers are) or has written over 64 kB, that is a fixed answer: an offer's data never changes. The desktop thread lets the offer go and forgets its change there and then, so later opens cost one atomic load. It notes new changes on the same thread, so the change it forgets is that offer's own.
- **A read that runs out of time is paid once.** A source that takes the read and never answers holds that open back for the 30 ms, and the Daemon then never offers that change, as it never offers the menus' own; the next highlight is read as usual. Without that, a stuck owner would cost every open the whole wait, with no limit to end it. A read that failed on this side (no pipe, a broken poll) says nothing of the offer and is tried again on the next open.
- **A highlight survives the compositor coming back.** What stands when the desktop binds data-control is held. After a reconnect, a selection still standing keeps the time noted before the connection was lost, so the highlight stays on offer as it was. With nothing noted before, at the Daemon's start or the first bind after the switch is turned on, its age is unknown: it is offered with no limit, and not with `fresh_seconds` set, as its age can't be shown to be within it. It is never the menus' own, as no menu has shown before it. A switch turned on while the desktop is already bound, for a copy, notes nothing until the next highlight: the compositor tells what stands only at a bind. Telling it apart costs nothing more: `Changes` holds a reserved value for it in the same atomic.
- **Each open reads the text afresh and asks for its Readings again.** The Extensions' rule stands: an Extension holds a Reading's results until an Action runs on one of them, the next Selected text arrives, or ten minutes pass. Once an Action ran, the next open sends the Selected text again, so the Extension answers with fresh Readings and holds their results anew.
- **Nothing else changes.** The text is dropped when the open is over, nothing of it is logged or stored, an open waits 30 ms for it at most, text over 64 kB is none, and the History counts the sort of a picked Reading on every run.

## Considered options

- **Keep "used once".** Rejected: it hides what the user still has highlighted, and they must highlight it again to act on it twice.
- **Offer it again only after Esc, or after some Actions.** Rejected: a rule per Action is one more thing to learn, and "the highlight is on offer until the next one" is the one the user already expects.
- **Keep a default limit, longer than 30 seconds.** Rejected: any limit makes the rows vanish at a moment the user can't see coming. The time is the user's to set.
- **A number that means no limit**, such as `fresh_seconds = 0`. Rejected: leaving the key out says it, and 0 reads as "never".
- **Read an empty or stuck offer again on every open.** Rejected: with no time limit nothing would end it, and a stuck owner would add the whole wait to every open.
- **Drop what stands at a bind**, as ADR 0043 did because it may be hours old. Rejected: with no limit by default, age alone is no reason to drop it, and a reconnect would lose the highlight the user still sees.
