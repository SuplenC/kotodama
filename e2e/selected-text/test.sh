# shellcheck shell=bash
# The Selected text: what is highlighted in another window, on the primary
# selection, is read as the menu opens plainly. The calculator's Reading of a
# sum is the first row, the plain row for the text follows, and Enter copies
# the result and closes the menu. With the default config a highlight is
# offered however old it is, and again after an Action ran on it; with
# `fresh_seconds` set, one older is offered no more. Paste Result pastes the
# result into the window the user came from.
root=$(cd ../.. && pwd)
target=$(cargo metadata --format-version 1 --no-deps --manifest-path "$root/Cargo.toml" | jq -r .target_directory)
cargo build --quiet --manifest-path "$root/Cargo.toml" -p kotodamad -p kotodama -p kotodama-calculator \
    --bin kotodamad --bin kotodama --bin kotodama-calculator --example front-end
imports=$("$root/scripts/qml-module")

home=$(mktemp -d)
export XDG_CONFIG_HOME="$home/config" XDG_CONFIG_DIRS="$home/etc" XDG_DATA_DIRS="$home/share" XDG_STATE_HOME="$home/state" XDG_CACHE_HOME="$home/cache"

# Installed as a package installs it: the binary next to its Manifest.
ext="$XDG_DATA_DIRS/kotodama/extensions/calculator"
mkdir -p "$ext"
cp "$root/crates/kotodama-calculator/manifest.toml" "$ext/"
ln -s "$target/debug/kotodama-calculator" "$ext/kotodama-calculator"

# The default config: no `fresh_seconds`, so a highlight is offered until the
# next one. `fresh` is the limit the test sets later, and waits out.
fresh=10
config="$XDG_CONFIG_HOME/kotodama/config.toml"
mkdir -p "$XDG_CONFIG_HOME/kotodama"
printf '[selected_text]\n' >"$config"

# At debug, the Daemon logs when it starts following the primary selection,
# from which a highlight counts, and each copy once the compositor has it.
KOTODAMA_LOG=debug HOME=$home spawn "$target/debug/kotodamad"
wait_for_log kotodamad.log "following the primary selection through"

# The calculator answers, so it is there to read the first highlight. Asked
# before the menu connects: `kotodama open` goes to the Front end that
# searched and connected last, which must be the menu.
front_end="$target/debug/examples/front-end"
for _ in $(seq 50); do
    if "$front_end" "=1+1" 2>/dev/null | awk -F'\t' '$1 == "calculator"' | grep -q .; then
        break
    fi
    sleep 0.1
done

QML_IMPORT_PATH=$imports spawn quickshell --path shell.qml
wait_for_log quickshell.log "connected: true"
# The window the text is highlighted in, which has the keys back once the
# menu closes.
spawn quickshell --path ../type-and-paste/client.qml
wait_for_log quickshell.log "ready"

# put <wl-copy option>... <text>: puts the text on the clipboard, or with
# --primary on the primary selection as highlighting it does, and returns
# once it is there. It is held until something else takes its place.
put() {
    local text=${!#}
    spawn wl-copy --foreground "${@:1:$#-1}" -- "$text"
    for _ in $(seq 50); do
        if [ "$(wl-paste "${@:1:$#-1}" --no-newline 2>/dev/null)" = "$text" ]; then
            return 0
        fi
        sleep 0.1
    done
    echo "never got there: $text" >&2
    return 1
}
kotodama="$target/debug/kotodama"
# open: opens the menu plainly, as its key does, and waits until keys reach
# it.
open() {
    local mark
    mark=$(log_lines quickshell.log)
    "$kotodama" open
    wait_for_log quickshell.log "focused: true" "$mark"
}
# close: closes the open menu and waits until it lets go of the keys.
close() {
    local mark
    mark=$(log_lines quickshell.log)
    "$kotodama" toggle
    wait_for_log quickshell.log "focused: false" "$mark"
}
# press <wtype args>: sends keys, then waits for the log line given last.
press() {
    local mark
    mark=$(log_lines quickshell.log)
    # wtype's first key is lost if it arrives before the compositor has taken
    # wtype's keymap, so it waits a moment first.
    wtype -s 200 "${@:1:$#-1}"
    wait_for_log quickshell.log "${!#}" "$mark"
}
# limit <seconds>: sets `fresh_seconds` and waits until the Daemon has read
# it. The config first also holds a setting that isn't one, so `kotodama
# check` tells when it is read, then holds the limit alone.
limit() {
    local toml
    toml=$(printf '[selected_text]\nfresh_seconds = %d\n' "$1")
    printf '%s\nnot_a_setting = true\n' "$toml" >"$config"
    checked "selected_text.not_a_setting"
    printf '%s\n' "$toml" >"$config"
    checked ""
}
# checked <key>: waits until `kotodama check` lists a problem with the key,
# or, with none given, lists none.
checked() {
    for _ in $(seq 50); do
        if [ -z "$1" ]; then
            "$kotodama" check >"$E2E_OUT/check.txt" && return 0
        elif ! "$kotodama" check >"$E2E_OUT/check.txt" && grep -q "^$1" "$E2E_OUT/check.txt"; then
            return 0
        fi
        sleep 0.2
    done
    echo "the Daemon never read the config: $(cat "$E2E_OUT/check.txt")" >&2
    return 1
}

sum="+475,237 -331,601"
# The calculator's Reading first, then the plain row for the text itself.
offered="rows: [calculator: 143,636 | kotodama: $sum"
# offers_nothing <mark>: the menu opened after the log's first lines shows
# neither row, once its first frame has had time to come.
offers_nothing() {
    wait_for_log quickshell.log "rows: [" "$1"
    sleep 1
    if tail -n "+$(($1 + 1))" "$E2E_OUT/quickshell.log" | grep -F "rows: [" | grep -qF -e "143,636" -e "$sum"; then
        echo "the menu offered the Selected text: $(grep -F "rows: [" "$E2E_OUT/quickshell.log" | tail -n1)" >&2
        return 1
    fi
}

# Highlighted, then read as the menu opens however long after: the Reading
# is the first row.
put --primary "$sum"
sleep $((fresh + 1))
mark=$(log_lines quickshell.log)
open
wait_for_log quickshell.log "$offered" "$mark"

# Enter runs Copy Result: the menu closes, and the clipboard holds the
# result as a number reads, without its grouping.
copied=$(log_lines kotodamad.log)
press -k Return "focused: false"
wait_for_log kotodamad.log "copied to the clipboard through" "$copied"
clipboard=$(wl-paste --no-newline)
if [ "$clipboard" != 143636 ]; then
    echo "Enter copied $clipboard" >&2
    exit 1
fi

# The same highlight is offered again by the next open.
mark=$(log_lines quickshell.log)
open
wait_for_log quickshell.log "$offered" "$mark"
close

# With fresh_seconds set, a highlight older is offered no more.
limit "$fresh"
put --primary "$sum"
sleep $((fresh + 1))
mark=$(log_lines quickshell.log)
open
offers_nothing "$mark"
close

# Paste Result puts the result on the clipboard and pastes it into the
# window the user came from; the clipboard holds something else before.
put "not the result"
put --primary "$sum"
mark=$(log_lines quickshell.log)
open
wait_for_log quickshell.log "$offered" "$mark"
press -M ctrl -k k -m ctrl "actions: Copy Result, Paste Result"
press -k Down -k Return "typed: 143636"
