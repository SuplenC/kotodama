//! Answering the longest text stays linear in it. Each answer's work is
//! counted as the allocations it makes and the bytes they take, the same on
//! every run and in debug builds as in release: a text twice as long may
//! take twice the work and a little more, never four times.

use std::alloc::GlobalAlloc;
use std::alloc::Layout;
use std::alloc::System;
use std::cell::Cell;
use std::fmt::Write;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use kotodama_protocol::ItemKind;
use kotodama_protocol::ItemRef;
use kotodama_text_tools::MAX_INPUT;

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

/// Counts an allocation of `bytes` on this thread, so tests running side by
/// side don't count each other's.
fn note(bytes: usize) {
    let _ = ALLOCATIONS.try_with(|allocations| allocations.set(allocations.get() + 1));
    let _ = BYTES.try_with(|total| total.set(total.get() + bytes));
}

// SAFETY: every call goes to the system's allocator, unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: as the caller promised.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: as the caller promised.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        // SAFETY: as the caller promised.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The work an answer took.
#[derive(Clone, Copy, Debug)]
struct Work {
    allocations: usize,
    bytes: usize,
}

/// The work `answer` takes, what it answers dropped.
fn work<T>(answer: impl FnOnce() -> T) -> Work {
    ALLOCATIONS.set(0);
    BYTES.set(0);
    drop(answer());
    Work {
        allocations: ALLOCATIONS.get(),
        bytes: BYTES.get(),
    }
}

/// Checks that answering `text(MAX_INPUT)` with `answer` takes at most
/// twice and a quarter the work of `text(MAX_INPUT / 2)`, and a few hundred
/// allocations and a few bytes a byte of text at most.
fn is_linear(name: &str, text: impl Fn(usize) -> String, answer: impl Fn(&str)) {
    let (half, whole) = (text(MAX_INPUT / 2), text(MAX_INPUT));
    assert!(whole.len() <= MAX_INPUT, "{name}: {} bytes", whole.len());
    // Once first, so what is built on first use isn't counted.
    answer(&half);

    let (small, large) = (work(|| answer(&half)), work(|| answer(&whole)));

    assert!(
        large.allocations <= small.allocations * 9 / 4 + 64,
        "{name}: {small:?} for half, {large:?} for the whole"
    );
    assert!(
        large.bytes <= small.bytes * 9 / 4 + 64 * 1024,
        "{name}: {small:?} for half, {large:?} for the whole"
    );
    assert!(large.bytes <= 32 * MAX_INPUT, "{name}: {large:?}");
}

/// Words in Latin and Greek, some capitalised and one a sigma at the end,
/// in lines of a few words, `len` bytes at most.
fn prose(len: usize) -> String {
    let words = ["Hello", "world", "ΟΔΟΣ", "ǆungla", "straße", "don't", "x86_64", "  "];
    let mut text = String::with_capacity(len);
    for n in 0.. {
        let word = words[n % words.len()];
        let gap = if n % 7 == 6 { "\n" } else { " " };
        if text.len() + word.len() + gap.len() > len {
            break;
        }
        text.push_str(word);
        text.push_str(gap);
    }
    text
}

fn json(len: usize) -> String {
    let mut json = String::from("[");
    for n in 0.. {
        let mut element = String::new();
        let _ = write!(element, r#"{{"key {n}": [1.5e3, "value", true, null]}},"#);
        if json.len() + element.len() + 1 > len {
            break;
        }
        json.push_str(&element);
    }
    json.pop();
    json.push(']');
    json
}

fn base64(len: usize) -> String {
    STANDARD.encode(prose(len / 4 * 3))
}

fn percent(len: usize) -> String {
    "caf%C3%A9%2F".repeat(len / 12)
}

fn on(text: &str) -> ItemRef {
    ItemRef {
        id: "selected-text".into(),
        kind: ItemKind::Text { text: text.into() },
    }
}

#[test]
fn the_readings_of_the_longest_selected_text_take_work_linear_in_it() {
    for (name, text) in [
        ("JSON", json as fn(usize) -> String),
        ("Base64", base64),
        ("percent-encoding", percent),
        ("prose", prose),
    ] {
        is_linear(name, text, |text| {
            let readings = kotodama_text_tools::readings(text);
            assert!(name == "prose" || !readings.is_empty(), "{name} reads");
        });
    }
}

#[test]
fn the_apps_results_for_the_longest_typed_text_take_work_linear_in_it() {
    for (name, text) in [
        ("JSON", json as fn(usize) -> String),
        ("Base64", base64),
        ("prose", prose),
    ] {
        is_linear(name, text, |text| {
            assert!(!kotodama_text_tools::typed(text).is_empty());
        });
    }
}

#[test]
fn every_action_on_the_longest_text_takes_work_linear_in_it() {
    for action in ["upper", "lower", "title", "trim", "sort", "count", "copy"] {
        is_linear(action, prose, |text| {
            assert!(kotodama_text_tools::run(action, &on(text)).is_ok());
        });
    }
    for action in ["copy-pretty", "copy-minified"] {
        is_linear(action, json, |text| {
            assert!(kotodama_text_tools::run(action, &on(text)).is_ok());
        });
    }
}
