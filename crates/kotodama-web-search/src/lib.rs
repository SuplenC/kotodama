//! Web search: for a query, a Result searching each configured engine for it and, if the query
//! looks like an address, one opening it, marked as the answer; for the Selected text, a Reading
//! of the link, email address or path it is; and on plain text, a search, a translation and a
//! definition.
//!
//! # Owns
//!
//! - The settings: `engines` and the default engines, and the `translate` and `define` pages.
//! - What counts as an address, and the scheme it opens with.
//! - What counts as an email address, and the Reading of a link or one.
//! - The language pages are asked for, from `LANGUAGE` and the locale.
//! - The Live query results for a query, and what an Action on one of its Items or on plain text
//!   does.
//!
//! # Not here
//!
//! - The protocol loop: `main.rs`.
//! - What a path Reading may open, and the thread that looks at the disk for it: [`paths`].
//! - Filling a URL template and the opener it runs: [`kotodama_extension::url`], shared with
//!   Quicklinks.
//! - Which queries the Extension is asked and where its Results rank: the Daemon's
//!   `Daemon::add_fallbacks`; which Selected text it is sent, its Manifest's patterns.

#![forbid(unsafe_code)]

pub mod paths;

use std::env;
use std::path::Path;

use kotodama_extension::config;
use kotodama_extension::url;
use kotodama_protocol::Action;
use kotodama_protocol::Fraction;
use kotodama_protocol::Item;
use kotodama_protocol::ItemKind;
use kotodama_protocol::ItemRef;
use kotodama_protocol::LiveResult;
use kotodama_protocol::Reading;
use kotodama_protocol::Table;
use kotodama_protocol::Value;

use crate::paths::PathCandidate;

/// The one Action of every Live result, and a Reading's primary: opens its URL, or a Reading's
/// path.
pub const OPEN: &str = "open";
/// A Reading's second Action: copies what it read, made whole, as a URL with its scheme.
pub const COPY: &str = "copy";
/// The Action on plain text that searches the first engine for it.
pub const SEARCH: &str = "search";
/// The Action on plain text that opens the `translate` page for it.
pub const TRANSLATE: &str = "translate";
/// The Action on plain text that opens the `define` page for it.
pub const DEFINE: &str = "define";
/// The placeholder the `translate` and `define` pages take the locale's language in.
pub const LANGUAGE: &str = "{language}";
/// The language pages are asked for when the locale names none, as `C` does.
pub const DEFAULT_LANGUAGE: &str = "en";
/// Google Translate, from the language it detects into the locale's.
pub const DEFAULT_TRANSLATE: &str = "https://translate.google.com/?sl=auto&tl={language}&text={query}&op=translate";
/// The Wiktionary in the locale's language, which goes straight to a word's entry, and searches
/// for anything else.
pub const DEFAULT_DEFINE: &str = "https://{language}.wiktionary.org/w/index.php?search={query}";
/// The most characters of plain text put in a URL. Google Translate takes no more, and the
/// encoded URL stays far below the 128 kB the kernel allows one argument of a program it starts.
pub const MAX_QUERY_CHARS: usize = 5000;
const ICON: &str = "web-browser";
const MAILTO: &str = "mailto:";
/// The longest label a domain name may have (RFC 1035).
const MAX_LABEL: usize = 63;

/// A search engine: what it is called and the URL template a query goes in,
/// with `{query}` where the query goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Engine {
    pub name: String,
    pub url: String,
}

impl Engine {
    #[must_use]
    fn new(name: &str, url: &str) -> Self {
        Engine {
            name: name.into(),
            url: url.into(),
        }
    }
}

/// The engines searched when the config names none.
pub fn default_engines() -> Vec<Engine> {
    vec![
        Engine::new("DuckDuckGo", "https://duckduckgo.com/?q={query}"),
        Engine::new("Google", "https://www.google.com/search?q={query}"),
        Engine::new("Wikipedia", "https://en.wikipedia.org/w/index.php?search={query}"),
    ]
}

/// The `engines` setting: a list of `{ name, url }` tables, in the order
/// their Results show, each `url` a web page ([`is_web_page`]) with `{query}`.
/// An entry of the wrong shape is logged and skipped;
/// without the setting, or with no entry right, the defaults apply. An empty
/// list turns searching off, leaving addresses.
pub fn engines(table: &Table) -> Vec<Engine> {
    let Some(value) = table.get("engines") else {
        return default_engines();
    };
    let Value::Array(entries) = value else {
        config::warn("`engines` should be a list of { name, url } tables");
        return default_engines();
    };
    if entries.is_empty() {
        return Vec::new();
    }
    let engines: Vec<Engine> = entries
        .iter()
        .enumerate()
        .filter_map(|(n, entry)| match engine(entry) {
            Ok(engine) => Some(engine),
            Err(err) => {
                config::warn(format_args!("engines[{n}]: {err}"));
                None
            }
        })
        .collect();
    if engines.is_empty() { default_engines() } else { engines }
}

/// The engine one entry of the `engines` setting names, or why the entry is not one.
fn engine(value: &Value) -> Result<Engine, &'static str> {
    let Value::Table(table) = value else {
        return Err("should be a { name, url } table");
    };
    let string = |key| match table.get(key) {
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(value.clone()),
        _ => Err("needs `name` and `url` strings"),
    };
    let (name, url) = (string("name")?, string("url")?);
    if !is_web_page(&url) {
        return Err("`url` should start with http:// or https://");
    }
    if !url.contains(url::PLACEHOLDER) {
        return Err("`url` has no {query} for the query");
    }
    Ok(Engine { name, url })
}

/// Whether the template `template` opens a web page. The opener takes anything else as a file,
/// a program's URL or, for a template that starts with the text, an option of its own.
fn is_web_page(template: &str) -> bool {
    ["https://", "http://"].into_iter().any(|scheme| {
        template
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// The Extension's settings, from its config table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// The `engines` setting; a search on plain text uses the first.
    pub engines: Vec<Engine>,
    /// The `translate` page, with the language filled in and `{query}` where the text goes.
    pub translate: String,
    /// The `define` page, with the language filled in and `{query}` where the text goes.
    pub define: String,
}

impl Config {
    /// The settings in `table`, the pages asking for `language`. A setting that can't be read
    /// is logged, and its default applies.
    #[must_use]
    pub fn read(table: &Table, language: &Language) -> Self {
        Config {
            engines: engines(table),
            translate: page(table, TRANSLATE, DEFAULT_TRANSLATE).replace(LANGUAGE, &language.translate),
            define: page(table, DEFINE, DEFAULT_DEFINE).replace(LANGUAGE, &language.code),
        }
    }
}

/// The URL template the setting `key` holds, or `default` without one that is a web page
/// ([`is_web_page`]) with `{query}`.
fn page<'a>(table: &'a Table, key: &str, default: &'a str) -> &'a str {
    match table.get(key) {
        None => default,
        Some(Value::String(template)) if is_web_page(template) && template.contains(url::PLACEHOLDER) => template,
        Some(_) => {
            config::warn(format_args!(
                "`{key}` should be an http:// or https:// URL with {{query}} where the text goes"
            ));
            default
        }
    }
}

/// The language the `translate` and `define` pages are asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
    /// The ISO 639 code, such as `pl`: `{language}` in `define`.
    pub code: String,
    /// The code with the region for a language Google Translate tells written forms apart in by
    /// it, `zh-TW` or `zh-CN`, or else the code: `{language}` in `translate`.
    pub translate: String,
}

/// The language messages are wanted in, read from the environment as gettext reads it:
/// [`language_from`].
#[must_use]
pub fn system_language() -> Language {
    language_from(|name| env::var(name).ok())
}

/// The language messages are wanted in, with `var` reading the environment: the first entry of
/// `LANGUAGE`, gettext's priority list, unless the locale is `C` or `POSIX`, where gettext
/// ignores it; else the locale, the first of `LC_ALL`, `LC_MESSAGES` and `LANG` that is set and
/// not empty.
fn language_from(var: impl Fn(&str) -> Option<String>) -> Language {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(&var)
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    let preferred = var("LANGUAGE").and_then(|list| list.split(':').find(|entry| !entry.is_empty()).map(str::to_owned));
    match preferred {
        Some(entry) if !is_c(&locale) => language(&entry),
        _ => language(&locale),
    }
}

/// Whether `locale` is the `C` or `POSIX` locale, or none, which is `C`.
fn is_c(locale: &str) -> bool {
    let name = locale.split(['.', '@']).next().unwrap_or_default();
    matches!(name, "" | "C" | "POSIX")
}

/// The language a POSIX locale name, such as `pl_PL.UTF-8`, names: its ISO 639 code, `pl`, or
/// [`DEFAULT_LANGUAGE`] for one that names none, as `C` and `POSIX` do.
#[must_use]
pub fn language(locale: &str) -> Language {
    let mut parts = locale.split(['.', '@']).next().unwrap_or_default().split('_');
    let code = parts.next().unwrap_or_default();
    if !(2..=3).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Language {
            code: DEFAULT_LANGUAGE.to_owned(),
            translate: DEFAULT_LANGUAGE.to_owned(),
        };
    }
    let code = code.to_ascii_lowercase();
    let region = parts.next().unwrap_or_default().to_ascii_uppercase();
    let translate = match (code.as_str(), region.as_str()) {
        ("zh", "TW" | "HK" | "MO") => "zh-TW".to_owned(),
        ("zh", "CN" | "SG") => "zh-CN".to_owned(),
        _ => code.clone(),
    };
    Language { code, translate }
}

/// The address `query` names, ready to open, if it looks like one:
///
/// - a URL with an `http` or `https` scheme and a host, taken as it is;
/// - a domain name such as `example.com`, opened over `https`, whose last label is a common generic
///   top-level domain ([`GENERIC`]), a two-letter country code that isn't also a common file
///   extension ([`FILES`]), so `main.rs` and `notes.md` stay searches, or not ASCII, such as `рф`;
/// - `localhost` with a port, or an IPv4 address, opened over `http`.
///
/// A port and a path may follow. Anything with whitespace inside is a
/// search, not an address.
pub fn address(query: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() || query.contains(char::is_whitespace) {
        return None;
    }
    for scheme in ["https://", "http://"] {
        if let Some(start) = query.get(..scheme.len())
            && start.eq_ignore_ascii_case(scheme)
        {
            let host = authority(&query[scheme.len()..]);
            return (!host.is_empty()).then(|| query.to_owned());
        }
    }
    let scheme = scheme_for(authority(query))?;
    Some(format!("{scheme}{query}"))
}

/// Generic top-level domains common enough to take without a scheme. Others
/// open with one typed.
pub const GENERIC: &[&str] = &[
    "app", "art", "biz", "blog", "cloud", "club", "com", "design", "dev", "edu", "email", "gov", "info", "int", "link",
    "live", "mil", "name", "net", "news", "online", "org", "page", "pro", "shop", "site", "space", "store", "tech",
    "today", "top", "website", "wiki", "xyz",
];

/// Two-letter file extensions, country codes or not, that a file name ends
/// in more often than an address does.
pub const FILES: &[&str] = &[
    "cc", "cs", "db", "el", "ex", "go", "gz", "hs", "js", "jl", "kt", "md", "mk", "ml", "nb", "pm", "ps", "py", "rb",
    "rc", "rs", "sh", "so", "sv", "ts", "vh", "xz",
];

/// The scheme an address at `authority`, a host and an optional port, opens
/// with, if it is one.
fn scheme_for(authority: &str) -> Option<&'static str> {
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if port.is_some_and(|port| !is_port(port)) {
        return None;
    }
    if host.eq_ignore_ascii_case("localhost") {
        return port.map(|_| "http://");
    }
    if is_ipv4(host) {
        return Some("http://");
    }
    let (rest, tld) = host.rsplit_once('.')?;
    (is_known_tld(tld) && rest.split('.').all(is_label)).then_some("https://")
}

/// The host and port at the start of an address, before its path.
fn authority(address: &str) -> &str {
    address.split(['/', '?', '#']).next().unwrap_or_default()
}

fn is_port(port: &str) -> bool {
    (1..=5).contains(&port.len())
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u32>().is_ok_and(|port| (1..=65535).contains(&port))
}

fn is_ipv4(host: &str) -> bool {
    host.split('.').count() == 4
        && host
            .split('.')
            .all(|octet| (1..=3).contains(&octet.len()) && octet.parse::<u8>().is_ok())
}

/// Whether `tld` is a top-level domain taken without a scheme: one in [`GENERIC`], a two-letter
/// country code not in [`FILES`], or any alphabetic one outside ASCII.
fn is_known_tld(tld: &str) -> bool {
    if !tld.is_ascii() {
        return tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic);
    }
    let tld_lower = tld.to_lowercase();
    match tld.len() {
        2 => tld.bytes().all(|b| b.is_ascii_alphabetic()) && !FILES.contains(&&*tld_lower),
        _ => GENERIC.contains(&&*tld_lower),
    }
}

/// Whether `label`, one dot-separated part of a host below its top-level domain, is a valid one.
fn is_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= MAX_LABEL
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label.chars().all(|c| c.is_alphanumeric() || c == '-')
}

/// The Live query results for `query`: the address it names first, as the answer, then a
/// search of each engine, in order.
pub fn results(query: &str, engines: &[Engine]) -> Vec<LiveResult> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let opening = address(query).map(|address| LiveResult {
        item: item(format!("open:{address}"), format!("Open {query}"), address),
        score: score(0),
        answer: true,
    });
    let searches = engines.iter().enumerate().map(|(n, engine)| LiveResult {
        item: item(
            format!("search:{}", engine.name),
            format!("Search {} for {query}", engine.name),
            url::fill(&engine.url, query),
        ),
        score: score(n),
        answer: false,
    });
    opening.into_iter().chain(searches).collect()
}

/// The score of the Result `rank` places after the first, which scores 1: earlier engines come
/// first, everything else being equal.
fn score(rank: usize) -> Fraction {
    // 1 / (rank + 1) is in (0, 1] for every rank.
    Fraction::new(1.0 / (rank as f32 + 1.0)).expect("a web search score is in range")
}

fn item(id: String, title: String, url: String) -> Item {
    Item {
        id,
        kind: ItemKind::Url { url: url.clone() },
        identity: None,
        title,
        subtitle: Some(url),
        icon: Some(ICON.into()),
        names: Vec::new(),
        keywords: Vec::new(),
        actions: vec![Action::new(OPEN, "Open")],
        hidden: false,
        app_only: false,
        weak_keywords: Vec::new(),
        yields: false,
    }
}

/// The command an Action on `item` runs, if it is one of ours.
pub fn command(action: &str, item: &ItemRef) -> Option<Vec<String>> {
    match (&item.kind, action) {
        (ItemKind::Url { url }, OPEN) => Some(url::opener(url)),
        _ => None,
    }
}

/// One sort of [`Reading`] this Extension gives.
pub(crate) struct Sort {
    /// Its name among `READING_SORTS`.
    name: &'static str,
    /// Its Item's id: the same for every text, so it never holds one.
    id: &'static str,
    icon: &'static str,
    keywords: [&'static str; 2],
    /// The title of [`COPY`].
    copy: &'static str,
}

const LINK: Sort = Sort {
    name: "link",
    id: "reading:link",
    icon: ICON,
    keywords: ["link", "url"],
    copy: "Copy Link",
};
const EMAIL: Sort = Sort {
    name: "email",
    id: "reading:email",
    icon: "mail-message-new",
    keywords: ["email", "mail"],
    copy: "Copy Address",
};
pub(crate) const PATH: Sort = Sort {
    name: "path",
    id: "reading:path",
    icon: "document-open",
    keywords: ["path", "file"],
    copy: "Copy Path",
};

/// What the Selected text is, before any path in it is looked at on disk.
#[expect(
    clippy::large_enum_variant,
    reason = "one is made per Selected text and matched at once; boxing the Reading only adds an allocation"
)]
pub enum Selected {
    /// A link or an email address, read without touching the disk.
    Reading(Reading),
    /// What may be a path, read once [`PathCandidate::check`] has looked at it.
    Path(PathCandidate),
    /// Nothing this Extension reads.
    Nothing,
}

impl std::fmt::Debug for Selected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Selected::Reading(reading) => f.debug_tuple("Reading").field(reading).finish(),
            Selected::Path(candidate) => f.debug_tuple("Path").field(candidate).finish(),
            Selected::Nothing => f.write_str("Nothing"),
        }
    }
}

/// What the Selected text `text` is: one address ([`address`]) or one email address, read at
/// once, or one path, absolute or in `home` after `~/`, left to [`PathCandidate::check`]. Each
/// Reading opens on Enter; its subtitle is what opens.
///
/// A link's title names the host it opens ([`link_host`]), so a user part before an `@` can't
/// pass for it; a link whose host mixes scripts is read as nothing. Neither is text holding a
/// bidi control character, which can turn around what a title shows.
///
/// Nothing here touches the disk or the network.
pub fn read(text: &str, home: Option<&Path>) -> Selected {
    let text = text.trim();
    if text.contains(is_bidi_control) {
        return Selected::Nothing;
    }
    if let Some(url) = address(text) {
        let Some(host) = link_host(&url) else {
            return Selected::Nothing;
        };
        return Selected::Reading(read_as(
            &LINK,
            ItemKind::Url { url: url.clone() },
            format!("Open {host}"),
            url,
        ));
    }
    if let Some(address) = email(text) {
        let url = format!("{MAILTO}{address}");
        return Selected::Reading(read_as(
            &EMAIL,
            ItemKind::Url { url: url.clone() },
            format!("Email {address}"),
            url,
        ));
    }
    match paths::candidate(text, home) {
        Some(candidate) => Selected::Path(candidate),
        None => Selected::Nothing,
    }
}

/// Whether `c` is one of Unicode's bidi controls (`Bidi_Control`), which reorder the text
/// around them when it shows.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// The host and port `url`, an [`address`], opens, as a browser shows them: after any user part
/// and its `@`, before the path, with ASCII letters lowercased. A host outside ASCII is shown as
/// written. `None` when the host is missing or [mixes scripts](mixes_scripts).
fn link_host(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    // A browser ends the host of an `http` URL at a backslash, as at a slash.
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    if host.is_empty() || host.starts_with(':') || mixes_scripts(host) {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

/// The scripts a host's letters may look alike across.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Greek,
    Cyrillic,
    /// Any other letter or digit outside ASCII.
    Other,
}

/// The script of `c`, by its Unicode block, or `None` for an ASCII digit or sign, which any
/// script's host may hold.
fn script(c: char) -> Option<Script> {
    match c {
        'a'..='z'
        | 'A'..='Z'
        | '\u{00C0}'..='\u{024F}'
        | '\u{1E00}'..='\u{1EFF}'
        | '\u{2C60}'..='\u{2C7F}'
        | '\u{A720}'..='\u{A7FF}'
        | '\u{AB30}'..='\u{AB6F}' => Some(Script::Latin),
        _ if c.is_ascii() => None,
        '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}' => Some(Script::Greek),
        '\u{0400}'..='\u{052F}' | '\u{1C80}'..='\u{1C8F}' | '\u{2DE0}'..='\u{2DFF}' | '\u{A640}'..='\u{A69F}' => {
            Some(Script::Cyrillic)
        }
        _ => Some(Script::Other),
    }
}

/// Whether the letters of `host` come from more than one script, as `аррӏе.com`'s Cyrillic and
/// Latin do: such a host may pass for another. Without an IDNA library to show it in punycode,
/// as a browser's address bar does, a link to one gets no Reading.
fn mixes_scripts(host: &str) -> bool {
    let mut scripts = host.chars().filter_map(script);
    let Some(first) = scripts.next() else {
        return false;
    };
    scripts.any(|script| script != first)
}

pub(crate) fn read_as(sort: &Sort, kind: ItemKind, title: String, subtitle: String) -> Reading {
    Reading {
        sort: sort.name.to_owned(),
        item: Item {
            id: sort.id.to_owned(),
            kind,
            identity: None,
            title,
            subtitle: Some(subtitle),
            icon: Some(sort.icon.into()),
            names: Vec::new(),
            keywords: sort.keywords.map(str::to_owned).into(),
            actions: vec![Action::new(OPEN, "Open"), Action::new(COPY, sort.copy).keywords([COPY])],
            hidden: false,
            app_only: false,
            weak_keywords: Vec::new(),
            yields: false,
        },
    }
}

/// The email address `text` is, without a `mailto:` before it: a local part of ASCII letters,
/// digits, `.`, `_`, `+` and `-`, neither starting nor ending with a dot nor with two in a row,
/// then a domain name whose top-level domain is two letters or more. Its characters need no
/// encoding after `mailto:`.
fn email(text: &str) -> Option<&str> {
    let address = match text.get(..MAILTO.len()) {
        Some(scheme) if scheme.eq_ignore_ascii_case(MAILTO) => &text[MAILTO.len()..],
        _ => text,
    };
    let (local, domain) = address.split_once('@')?;
    let local_ok = !local.is_empty()
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'));
    let (rest, tld) = domain.rsplit_once('.')?;
    let domain_ok = tld.chars().count() >= 2 && tld.chars().all(char::is_alphabetic) && rest.split('.').all(is_label);
    (local_ok && domain_ok).then_some(address)
}

/// What an Action does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// Starts this command, and the menu closes.
    Launch(Vec<String>),
    /// Puts this on the clipboard, and the menu closes.
    Copy(String),
    /// A search with the `engines` setting empty, which turns searching off.
    NoEngine,
}

/// What `action` on `item` does, if it is one of ours: one of a Live result or a Reading, or of
/// the Actions on plain text, which take the text's first [`MAX_QUERY_CHARS`] characters.
pub fn run(action: &str, item: &ItemRef, config: &Config) -> Option<Run> {
    if let Some(argv) = command(action, item) {
        return Some(Run::Launch(argv));
    }
    let run = match (&item.kind, action) {
        (ItemKind::File { path } | ItemKind::Folder { path }, OPEN) if item.id == PATH.id => {
            Run::Launch(url::opener(path.to_str()?))
        }
        (ItemKind::Url { url }, COPY) if item.id == LINK.id => Run::Copy(url.clone()),
        (ItemKind::Url { url }, COPY) if item.id == EMAIL.id => Run::Copy(url.strip_prefix(MAILTO)?.to_owned()),
        (ItemKind::File { path } | ItemKind::Folder { path }, COPY) if item.id == PATH.id => {
            Run::Copy(path.to_str()?.to_owned())
        }
        (ItemKind::Text { text }, SEARCH) => match config.engines.first() {
            Some(engine) => Run::Launch(open_page(&engine.url, text)),
            None => Run::NoEngine,
        },
        (ItemKind::Text { text }, TRANSLATE) => Run::Launch(open_page(&config.translate, text)),
        (ItemKind::Text { text }, DEFINE) => Run::Launch(open_page(&config.define, text)),
        _ => return None,
    };
    Some(run)
}

/// The command that opens `template` filled with `text`, trimmed and cut to [`MAX_QUERY_CHARS`].
fn open_page(template: &str, text: &str) -> Vec<String> {
    let text = text.trim();
    let text = match text.char_indices().nth(MAX_QUERY_CHARS) {
        Some((end, _)) => &text[..end],
        None => text,
    };
    url::opener(&url::fill(template, text))
}

#[cfg(test)]
mod tests;
