# kotodama-folders code map

A Bundled extension. Maintained by hand: fix stale lines when you find them, and update this map in the PR that adds, moves or renames a module here. Paths are relative to `src/`. `manifest.toml` declares it; `src/main.rs` runs the protocol loop on `kotodama-extension`. See also the [root map](../../CODEMAP.md) and [GLOSSARY.md](../../GLOSSARY.md).

- `settings.rs` (`Settings`, the `DEFAULT_…` commands, whether lazygit is on `PATH`, `fill`; `FolderError` is why a `folders` entry is left out), with its unit tests in `settings/tests.rs`
- `projects.rs` (git repos, tms names, each one's remote on a forge read from its git config as it is found; `by_last_work`, the projects on a forge by when git last wrote their index), with its unit tests in `projects/tests.rs`
- `forge.rs` (`Forge`: GitHub, GitLab, Codeberg; `Repository` from a remote's URL, its page and issue addresses; `remote`, the remote of a git config `gh` would pick), with its unit tests in `forge/tests.rs`
- `reference.rs` (`read`: the git reference the Selected text is, `owner/repo#123`, a forge's address of an issue, pull or merge request or commit, `#123` or a commit SHA; its `Debug` prints nothing of the text), with its unit tests in `reference/tests.rs`
- `recency.rs` (`Recency`: the `recency` and `last-work` threads, which rank the projects on a forge for the `repositories` View within `DEADLINE`, else, or once the `last-work` thread is gone, answer with them unranked, so a mount that hangs never holds up the protocol loop), with its unit tests in `recency/tests.rs`
- `scripts.rs` (executables and header options), with its unit tests in `scripts/tests.rs`
- `scan.rs` (`Scanner` thread, settling changes from a thread-less `Watcher::new`)
- `items.rs` (the Items and their Action ids; the Reading of a git reference, and the `repositories` View a bare `#123` pushes)
- `main.rs`: the protocol loop; after each scan it says whether it can do anything (`SentStatus`): not without folders, or without a project or script in them; a script without a terminal runs as a Job. It answers the Selected text from the projects it holds, reading no file, has `recency.rs` rank them for the `repositories` View and answers that Action when they are, and runs a Reading's Actions from the address its Item carries, so it keeps nothing of the text. `RunError` is why an Action failed, the failed Outcome's message.
- `manifest.toml`: also the `[selected_text]` patterns, each one git reference on its own.
- `../tests/folders.rs`: the Extension over stdio, on a temporary home; git references in the Selected text, and the patterns as the Daemon compiles them.
- `../tests/projects.rs`: finding projects and naming them as `tms` does.
- `../tests/daemon.rs`: the Extension under the real Daemon, with the shell example.
- `../tests/support/git.rs`: making git repositories, shared by the three tests.
