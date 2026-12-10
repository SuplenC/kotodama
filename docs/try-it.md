# Trying Kotodama on Hyprland

How to run Kotodama on your own Hyprland desktop with home-manager, and what to check by hand once it runs. To look at it first without a Wayland desktop, on a Mac say, see [Try it on macOS](#try-it-on-macos). For other compositors, see [Compositor support](#compositor-support); to install without Nix, [packaging.md](packaging.md). The checks are the ones CI can't cover, from #1.

## Try it on macOS

`just demo` runs Kotodama on a Linux desktop of its own, in the dev container, and shows it to you over VNC. It works the same on Linux, with Nix and without a container.

```sh
just demo           # state starts fresh every run
just demo --keep    # History, clipboard history and the made-up folders kept between runs
```

The first run fetches the toolchain and builds a release, which takes a while. Then Screen Sharing opens `vnc://localhost:5900` and logs in by itself. If you open it by hand and it asks, any password works, `kotodama` say; the server listens on localhost only. Ctrl+C in the terminal stops everything.

What's on the desktop: headless sway with the Daemon, the Bundled extensions, the [shell example Extension](../examples/shell-extension/README.md) and the shipped menu. The menu is open at the start, over a background that explains how Kotodama works and lists queries to try for each feature, each one written to work in the demo.

- **Ctrl+Space** opens and closes the menu. If macOS keeps Ctrl+Space for switching input sources, turn that shortcut off in System Settings > Keyboard > Keyboard Shortcuts > Input Sources while you try the demo.
- **Ctrl+Shift+H** opens the clipboard history; **Ctrl+Shift+B** the shell example's bookmarks View.
- **Ctrl+Return** opens a terminal (foot); **Ctrl+Shift+Q** closes a window.

The keys are on Ctrl because Super doesn't make it through Screen Sharing, and Screen Sharing sends Option with a key as the character macOS makes of it (Option+V is √), which matches no binding. The Alt versions (Alt+Space, Alt+V, Alt+B, Alt+Return, Alt+Shift+Q) work from VNC clients that send Alt as it is.

Type `guide` in the menu for the whole list: the "Kotodama demo guide" Quicklink opens [demo/GUIDE.md](../demo/GUIDE.md) in FeatherPad, with every feature and something to try for each.

The demo makes up things for every Extension to find, in a home directory of its own:

- apps: foot, FeatherPad and htop, which opens in foot;
- `~/Projects`: a few git repositories, one with a linked worktree and two both named `api`, opened in tmux, lazygit or foot from the Action panel;
- `~/Scripts`: scripts that show each header option (a name, a background job, arguments asked for in a form);
- a few clipboard entries;
- Aliases (`ed`, `aur`) and Quicklinks (`gh`, `yt`, `say`, `guide`), in [demo/config.toml](../demo/config.toml);
- the shell example's bookmarks and timer.

For the AI Extension, pass your Claude API key; it reaches the container's environment and nothing else, and the demo's config reads it from there:

```sh
ANTHROPIC_API_KEY=sk-ant-... just demo
```

Then type `?` and a request in plain words, such as `? open a terminal`.

What doesn't work in the demo:

- The Hyprland Extension: the desktop is sway, so there are no Hyprland shortcuts to find. Windows come from the system Extension instead.
- Power and session: the container runs no logind, so Power Off, Lock Screen and the rest are listed but fail, saying why.
- Anything that leaves the desktop: there's no browser, so a web search, a bookmark or a URL Quicklink opens a terminal that names the page it would have opened, and there's no notification daemon.
- Your own desktop: apps, files and clipboard are the demo's, not your Mac's.
- The feel: the menu is drawn in software and sent over VNC, so it is slower than on real hardware.

Logs are in the dev container's cargo volume; `just shell` and look in `$CARGO_TARGET_DIR/demo-logs`.

## Install

Add the flake and its home-manager module:

```nix
{
  inputs.kotodama.url = "github:SuplenC/kotodama";
}
```

```nix
# in your home-manager configuration
{ inputs, ... }:
{
  imports = [ inputs.kotodama.homeModules.default ];

  programs.kotodama = {
    enable = true;
    # The menu runs in a Quickshell of its own, started with the graphical
    # session: `frontEnd.enable`, on unless home-manager runs a Quickshell of yours.
    # Optional: the look, by KotodamaMenu's property names. Unset, its defaults.
    # frontEnd.look = { background = "#1d2021"; accent = "#d79921"; fontFamily = "Inter"; };

    # Apps, calculator, clipboard, emoji, text tools and web search are on
    # unless turned off; the Hyprland and System checks below need these two.
    extensions.hyprland.enable = true;
    extensions.system.enable = true;
    # Optional: something to find besides apps.
    extensions.folders = {
      enable = true;
      folders = [ { path = "~/Projects"; kind = "projects"; } ];
    };
    settings.quicklinks.gh = { title = "GitHub"; url = "https://github.com"; };
  };
}
```

This builds Kotodama, and runs the menu's Quickshell, from Kotodama's own pinned nixpkgs, the one CI tests. If your desktop's Qt comes from another nixpkgs, that is a second Qt on disk (about 760 MiB) and nothing worse, since the menu runs in a Quickshell of its own. To share your Qt instead, add `inputs.kotodama.inputs.nixpkgs.follows = "nixpkgs";` ([Installing](../README.md#installing) has the details); that nixpkgs' Quickshell then runs the menu, so try the pinned one first. The package's dependencies are in the `kotodama` Cachix cache for x86_64 (`cachix use kotodama`).

Then `home-manager switch` (or `nixos-rebuild switch`, with home-manager as a NixOS module).

## Hyprland

The Daemon and the menu are systemd user services, so they see the user manager's environment, not Hyprland's. Hand it over first thing:

```
exec-once = dbus-update-activation-environment --systemd --all
```

uwsm does this for you, and so does home-manager's `wayland.windowManager.hyprland` with its systemd integration (on by default).

The menu's service starts with `graphical-session.target`. uwsm and home-manager's Hyprland module start that target. If you start Hyprland some other way, nothing does, so start the menu yourself, after the import:

```
exec-once = dbus-update-activation-environment --systemd --all && systemctl --user start kotodama-menu
```

The binds:

```
bind = SUPER, Space, exec, kotodama toggle
bind = SUPER, V, exec, kotodama open --view clipboard/history
bind = SUPER, F1, exec, kotodama open --view hyprland/shortcuts
```

`SUPER+Space` is often taken already, by a launcher or a keyboard layout switch, and Hyprland runs both binds. To try Kotodama next to what you have, bind a free key first, such as `SUPER CTRL, Space`, and move it to `SUPER+Space` once you're ready to switch. The same goes for `SUPER+V` and `SUPER+F1`.

`hyprctl reload` applies the binds. The environment import runs only when Hyprland starts, so log out and back in once.

## Is it running?

```sh
systemctl --user status kotodamad.socket kotodamad kotodama-menu
journalctl --user -u kotodama-menu -u kotodamad -f
```

`kotodamad.socket` is always listening. `kotodamad` starts the first time something connects, which is the menu as soon as it starts. `kotodama-menu` is running once the session is up. If it is "inactive (dead)" with a failed condition, the user manager had no `WAYLAND_DISPLAY` when it tried; check the import above, then `systemctl --user start kotodama-menu`.

`systemctl --user show-environment | grep -E 'WAYLAND_DISPLAY|HYPRLAND_INSTANCE_SIGNATURE|DBUS_SESSION_BUS_ADDRESS'` should list all three. If the Daemon started before they arrived, `systemctl --user restart kotodamad`.

For more detail in the logs, including how long each query took from the keystroke to the Results on screen:

```sh
systemctl --user set-environment KOTODAMA_LOG=debug
systemctl --user restart kotodamad kotodama-menu
# and afterwards
systemctl --user unset-environment KOTODAMA_LOG
systemctl --user restart kotodamad kotodama-menu
```

## Updating

```sh
nix flake update kotodama
home-manager switch
systemctl --user restart kotodamad kotodama-menu
```

The restart makes sure both run the new build.

## Compositor support

Kotodama needs a few Wayland protocols, and each compositor has its own set:

- **Menu**: the shipped Front end is a layer-shell surface (wlr-layer-shell, through Quickshell). Without it there is no menu.
- **Typing and paste**: the Daemon types through virtual-keyboard (`zwp_virtual_keyboard_v1`) and sets the clipboard through ext-data-control, or wlr-data-control where that is all there is. The clipboard Extension reads copies the same way.
- **Selected text**: the Daemon follows the primary selection through ext-data-control, or wlr-data-control version 2 (version 1 has no primary selection), and reads it as the menu opens.
- **Windows**: the system Extension lists windows through wlr-foreign-toplevel-management, and steps aside on Hyprland, where the Hyprland Extension lists them from Hyprland's IPC.
- **Keyboard shortcuts**: the Hyprland Extension's Shortcuts View reads Hyprland's binds, so Hyprland only.

| Compositor | Menu | Typing and paste | Selected text | Windows | Shortcuts | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| Hyprland | yes, tested | yes | yes | yes (Hyprland IPC), tested | yes, tested | Tested in CI's Hyprland VM (`nix/tests/hyprland.nix`). The Selected text is seen from Chrome; Firefox, a terminal and keyboard selections are not yet. |
| sway | yes, tested | yes, tested | yes, tested | yes, tested | no | Tested in CI: the e2e tests run on headless sway. |
| river | expected | expected | expected | unverified | no | river has no wlr-foreign-toplevel-management as far as we know. |
| niri | expected | expected | expected | expected | no | Unverified on real hardware. |
| labwc | expected | expected | expected | expected | no | Unverified on real hardware. |
| Wayfire | expected | expected | expected | expected | no | Unverified on real hardware. |
| KDE Plasma | expected | unverified | unverified | no | no | KWin has layer-shell; its virtual-keyboard and data-control support is unverified. No wlr-foreign-toplevel-management, so no windows. |
| GNOME | no | no | no | no | no | Mutter has no layer-shell, so no menu. |

"Tested" means CI runs it. "Expected" means the compositor implements the protocol, but nobody has tried Kotodama on it yet. Reports are welcome, either way.

## Several menus at once

`kotodama toggle` and `kotodama open` go to one menu: the one shown last, else the one that connected last. Two setups run several menus:

- A Quickshell config that puts `KotodamaMenu {}` inside a `Variants` over `Quickshell.screens`, one per screen. The keybind opens the menu on the screen it was last shown on, not the focused one: the Daemon doesn't know which screen has the focus.
- The `kotodama-menu` service (home-manager's `frontEnd.enable`) next to a shell of your own that places `KotodamaMenu` too. The keybind opens one of them, and the other costs memory for nothing. `frontEnd.enable` is off by default when home-manager runs your Quickshell (`programs.quickshell.enable`); started some other way, turn it off yourself.

To have the menu where you want it, run one Front end: place `KotodamaMenu` once in your shell, outside any `Variants`, or turn `frontEnd.enable` off when your own shell has the menu. To pick the screen, set the `screen` of that one `KotodamaMenu` (it is a Quickshell `PanelWindow`).

## Manual checks

What CI can't cover, from #1's "Manual checks on real hardware". Tick them off in #1, and note in a comment what failed and how.

Some need extras: the shell example Extension for the Views checks (link `examples/shell-extension` from the flake into `~/.config/kotodama/extensions/`, as its [README](../examples/shell-extension/README.md) says, with `jq` installed), and the `exec-once` and binds above.

### Setup and session

- [ ] Quickshell loads the QML module from the Nix output (`kotodama-menu` is running and `kotodama toggle` shows the menu).
- [ ] With `kotodama-menu` stopped, `kotodama toggle` waits two seconds, exits with 1 and says no menu is running; started within those two seconds, the menu opens.
- [ ] `WAYLAND_DISPLAY` and `DBUS_SESSION_BUS_ADDRESS` reach the systemd user manager.
- [ ] #59: under socket activation, start the Daemon before Hyprland; the clipboard records copies and paste works.
- [ ] #59: apps launched from the menu start while the Daemon has no `WAYLAND_DISPLAY`.
- [ ] Apps survive a kotodamad restart.
- [ ] Notifications reach a real notification daemon.

### Typing and pasting

- [ ] #59: typing into Qt and GTK apps loses no first keys (50 ms settle after the menu closes).
- [ ] Emoji: multi-part (🧑‍🚒, 🍋‍🟩, flags, toned) and ⏏️ typed into GTK, Qt, Electron and terminal apps.

### Clipboard

- [ ] `bind = SUPER, V, exec, kotodama open --view clipboard/history`: opens on the list at the first press after login, Esc goes to the search.
- [ ] The password manager's `x-kde-passwordManagerHint` keeps its copies out of clipboard history.
- [ ] A 6-digit code copied from an authenticator app stays out of clipboard history, and so does a copied `ghp_…` token; `ignore = []` in `[extensions.clipboard]` keeps both.
- [ ] In the clipboard app, Pause Clipboard History for 5 minutes: the intro card says so, nothing copied shows up, and the history keeps copies again once it is over or resumed.

### Hyprland

- [ ] #59: restart Hyprland; windows and binds come back without restarting the Daemon.
- [ ] Window icons resolve from the class.
- [ ] Rapid title changes send one window at a time.
- [ ] `SUPER+F1` → `kotodama open --view hyprland/shortcuts` opens the View in the first frame.
- [ ] A bind in a submap.
- [ ] "Move to Workspace" with a named workspace.
- [ ] Under a Lua config (`hyprland.lua`, Hyprland 0.56 and later): Focus, Close, Move to Workspace and Toggle Floating act on the window, and a bind runs from the menu.
- [ ] A bind on a keycode (`code:10`) shows its key under the current layout (`1` on us); switch the layout and open the Shortcuts View again: it shows that layout's key.
- [ ] The feel of Views and the Action panel.

### System

- [ ] On Hyprland, every window shows once (the Hyprland Extension's), and the Daemon's log says the system Extension leaves the windows to it.
- [ ] "Lock Screen" locks through hypridle's `lock_cmd`.
- [ ] "Suspend" suspends, and the menu is closed on wake.
- [ ] "Reboot" asks in the footer first; Esc drops the question and keeps the menu open, a second Enter reboots.
- [ ] "Hibernate" is listed only where `busctl call org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager CanHibernate` says `yes`.

### Apps

- [ ] `projects`, then Tab: the chip and the intro card show in the same frame as the projects, with no flicker of the whole search's rows.
- [ ] In the Hyprland app, `screenshot` finds the bind; in the search it finds no bind, only windows.
- [ ] Esc in an app with text typed clears it and stays in the app; the next Esc goes back to the search and keeps the menu open; with text typed there, Esc clears it, and the next closes the menu.
- [ ] `[extensions.clipboard] in_search = true` puts the clips back in the search after a config reload.

### Views

- [ ] `kotodama open --view shell-example/bookmarks` opens the shell example's bookmarks; typing filters; Ctrl+K shows contributed Actions; Esc clears, then pops.
- [ ] A wizard's pop-then-push never shows the search.
- [ ] Restart kotodamad with a View open and it comes back.

### History

- [ ] Forget, and undo by typing `undo`.

### Selected text

- [ ] Highlight `+475,237 -331,601` in a browser and open the menu: `143,636` is the first row in the first frame, the plain row for the text follows, and Enter copies `143636` and closes the menu.
- [ ] Highlight `example.com`, `me@example.com` and `/etc/hosts` in turn: "Open example.com", "Email me@example.com" and "Open /etc/hosts" come first, and each opens on Enter.
- [ ] With the folders Extension on, highlight `SuplenC/kotodama#278`: its row opens the issue on GitHub; `#278` lists the projects with a remote on a forge, and a commit's SHA searches GitHub for it.
- [ ] Highlight `{"a":[1,2]}`: the Text tools Reading pretty-prints it (see [Text tools](#text-tools)).
- [ ] Highlight a few plain words: only the plain row, whose Enter searches the web; Ctrl+K holds Copy, Translate, Define and the transforms, and typing `translate` puts Translate on Enter.
- [ ] Highlight the same text from Firefox, foot and with the keyboard (Shift+arrows): each offers it, and switching windows without highlighting again doesn't make an old highlight fresh.
- [ ] Offered again: after Enter on a row, and after Esc, opening the menu again shows its rows again, and Enter on a Reading runs again.
- [ ] With no `fresh_seconds`, a highlight an hour old is still offered; closing the window it was highlighted in, or clicking where it clears the highlight, makes the menu open as usual.
- [ ] `[selected_text] fresh_seconds = 30`: waiting 30 seconds after a highlight, the menu opens as usual; `fresh_seconds = 0` is a problem in `kotodama check`.
- [ ] Text highlighted in the menu's own search box isn't offered the next time it opens.
- [ ] `[selected_text] enabled = false`: no rows for highlighted text, and `kotodama check` says `Selected text: off`; `refused = ["web-search"]` leaves out its Readings and its Actions on the plain row, and `kotodama check` lists it as refused.

### Web search

- [ ] `weather` shows search rows at the bottom and Enter opens the browser.
- [ ] `example.com` and `localhost:8080` put "Open …" first.
- [ ] An app name that fills the screen shows no search rows.
- [ ] `main.rs` shows no "Open" row.

### Calculator

- [ ] Copy.
- [ ] The frankfurter currency fetch.
- [ ] Time zones.

### Text tools

- [ ] Highlight `{"a":[1,2]}` in a browser and open the menu: the pretty-printed JSON is the first row in the first frame, and Enter copies it.
- [ ] "Paste Result" on `#ff8800` highlighted in a text field replaces it with `rgb(255, 136, 0)`.
- [ ] A word selected with a double click shows no Reading, only the row for the text.
- [ ] `count` with text highlighted, then Enter: the counts View; Enter on a count copies its number.

### Folders

- [ ] The default openers through `xdg-terminal-exec` in a terminal other than Ghostty (a script window stays open until Enter), "Open in Lazygit" gone without lazygit, and the Ghostty, tmux and lazygit openers from the README's example config.
