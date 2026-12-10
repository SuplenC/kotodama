# 44. The Selected text is offered on every plain open while it is fresh

Status: accepted (2026-12-10); amends ADR 0043

ADR 0043 offered a highlight once: after an Action ran on a Reading or on the plain row, the Daemon noted that change of the primary selection as used, and the menu opened as usual until the next highlight. In use, the menu should always propose the selection: a user who copied a sum opens the menu again to paste it, or to search the same words, and finds the rows gone though the text is still highlighted.

## What it does

- **A fresh highlight is offered on every plain open**, whether or not an Action ran on it before. Fresh is as ADR 0043 sets it: within `fresh_seconds` of the change.
- **Text highlighted in one of the Daemon's menus is still never offered.** It is the menu's own: a change noted while a menu shows is noted as the menus' own when that menu hides, and no open reads it. That is the only change the Daemon remembers past an open, and only by its time.
- **Each open reads the text afresh and asks for its Readings again.** The Extensions' rule stands: an Extension holds a Reading's results until an Action runs on one of them, the next Selected text arrives, or ten minutes pass. Once an Action ran, the next open sends the Selected text again, so the Extension answers with fresh Readings and holds their results anew.
- **Nothing else changes.** The text is dropped when the open is over, nothing of it is logged or stored, and the History counts the sort of a picked Reading as before, on every run.

## Considered options

- **Keep "used once".** Rejected: it hides what the user still has highlighted, and they must highlight it again to act on it twice.
- **Offer it again only after Esc, or after some Actions.** Rejected: a rule per Action is one more thing to learn, and "the highlight is on offer while it is fresh" is the one the user already expects.
