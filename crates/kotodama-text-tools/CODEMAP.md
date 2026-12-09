# kotodama-text-tools code map

A Bundled extension. Maintained by hand: fix stale lines when you find them, and update this map in the PR that adds, moves or renames a module here. Paths are relative to `src/`. `manifest.toml` declares it: its app (`text`, outside the search), its Selected text patterns and its Contributed actions on `text`; `src/main.rs` runs the protocol loop on `kotodama-extension` and keeps nothing between messages. See also the [root map](../../CODEMAP.md) and [GLOSSARY.md](../../GLOSSARY.md).

- `lib.rs`: `run` (an Action on the text an Item carries: `Ran::Done` with its Outcome, or `Ran::Counts` with the View), `RunError`; the bounds `MAX_INPUT`, `MAX_OUTPUT`, `TITLE_CHARS`; `COUNTS_VIEW`.
- `results.rs`: `readings` (the Selected text's Readings), `typed` (the app's Results for a typed text: the answer, the rows every text has, then those that come and go), `counts_view`, `preview` (a title's one line); `Found`, what a text reads as and the Item of the kind `text` that offers it.
- `form.rs`: `Form` (each form an Action copies: the text, a transform, pretty or minified JSON, a colour notation; `apply`) and `Run` (what an Action id asks: `copy-<form>`, `paste-<form>`, a Contributed action's id, `count`).
- `transform.rs`: `upper`, `lower`, `title` (Unicode words, each first letter in its titlecase), `is_upper`/`is_lower`/`is_title` (whether the case changes nothing), `trim`, `sorted_lines`/`sort_lines`, `count` (`Counts`: grapheme clusters, Unicode words, lines), tests in `transform/tests.rs`.
- `json.rs`: `parse` (an object or array `serde_json` checks without building it), `Json` (`format` within a limit, `head`, `fits`, `is`, `has_structure`; written a token at a time, strings and numbers copied as they are), `Style`, tests in `json/tests.rs`.
- `colour.rs`: `parse` (hex, `rgb()`/`rgba()`, `hsl()`/`hsla()`), `Colour::format`, `Notation`, tests in `colour/tests.rs`.
- `decode.rs`: `base64` (either alphabet, padded or not, wrapped; the exact rule in its doc), `percent` (no whitespace inside, every `%` an escape); each only to text, tests in `decode/tests.rs`. `decode/plain.rs`: `is_plain_text` (assigned letters, marks, digits, punctuation, symbols and spaces, letters of at most two scripts; tables from `regex-syntax`), tests in `decode/plain/tests.rs`.
- `tests.rs`: `lib.rs`'s and `results.rs`'s unit tests: the Readings, the app's Results, every Action, and the bounds.
- `../tests/extension.rs`: the Extension over its stdio, and the Manifest's patterns compiled as the Daemon compiles them (what it reads is sent, no word is).
