//! Runs every message through every Wire format and checks it comes back the
//! same, then pins down the JSON shape that Extension authors write by hand.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::path::PathBuf;

use kotodama_protocol::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + Debug>(message: &T) {
    for format in WireFormat::ALL {
        let bytes = format.encode(message).unwrap();
        let back: T = format
            .decode(&bytes)
            .unwrap_or_else(|err| panic!("{format:?}: {err}: {:?}\n{message:?}", std::error::Error::source(&err)));
        assert_eq!(&back, message, "{format:?}");
    }
}

fn action(id: &str) -> Action {
    Action::new(id, id)
}

fn items() -> Vec<Item> {
    vec![
        Item {
            id: "firefox".into(),
            kind: ItemKind::App {
                desktop_id: "firefox.desktop".into(),
            },
            title: "Firefox".into(),
            subtitle: Some("Web browser".into()),
            icon: Some("firefox".into()),
            names: Vec::new(),
            identity: Some("app:firefox.desktop".into()),
            keywords: vec!["browser".into(), "web".into()],
            hidden: false,
            app_only: false,
            weak_keywords: Vec::new(),
            yields: false,
            actions: vec![
                action("open"),
                Action {
                    shortcut: Some("ctrl+n".into()),
                    ..action("new-window")
                },
                action("remove")
                    .keywords(["remove", "uninstall"])
                    .role(ActionRole::Destructive)
                    .confirm(),
            ],
        },
        Item {
            id: "go".into(),
            kind: ItemKind::Namespaced(NamespacedKind::new("kubaos.toolchain").unwrap()),
            title: "Go toolchain".into(),
            subtitle: None,
            icon: None,
            names: vec!["go".into()],
            identity: None,
            keywords: vec![],
            hidden: false,
            app_only: false,
            weak_keywords: Vec::new(),
            yields: false,
            actions: vec![Action {
                arguments: vec![
                    Argument::new("version").placeholder("1.23"),
                    Argument::new("note").optional(),
                    Argument::new("config").file(["mod", "application/json"]).optional(),
                    Argument::new("into").folder().optional(),
                ],
                ..action("install")
            }],
        },
        Item {
            id: "kotodama".into(),
            kind: ItemKind::Project {
                path: PathBuf::from("/src/kotodama"),
            },
            title: "kotodama".into(),
            subtitle: None,
            icon: None,
            names: Vec::new(),
            identity: None,
            keywords: vec![],
            hidden: false,
            app_only: false,
            weak_keywords: Vec::new(),
            yields: false,
            actions: vec![action("open")],
        },
    ]
}

fn table() -> Table {
    let mut nested = Table::new();
    nested.insert("depth".into(), Value::Integer(2));
    BTreeMap::from([
        ("greeting".into(), Value::String("hi".into())),
        ("enabled".into(), Value::Bool(true)),
        ("limit".into(), Value::Integer(-40)),
        ("ratio".into(), Value::Float(0.5)),
        (
            "roots".into(),
            Value::Array(vec![Value::String("~/src".into()), Value::Integer(1)]),
        ),
        ("nested".into(), Value::Table(nested)),
    ])
}

fn view(content: ViewContent) -> View {
    View {
        id: "v".into(),
        title: "A View".into(),
        content,
    }
}

fn to_extension_messages() -> Vec<ToExtension> {
    vec![
        ToExtension::Config(table()),
        ToExtension::Config(Table::new()),
        ToExtension::LiveQuery {
            id: 7,
            query: "2+2".into(),
            prefix: None,
        },
        ToExtension::LiveQuery {
            id: 8,
            query: "rust".into(),
            prefix: Some("g ".into()),
        },
        ToExtension::CancelLiveQuery { id: 7 },
        ToExtension::RunAction {
            invocation: 1,
            action: "pin-version".into(),
            item: items()[2].to_ref(),
            arguments: BTreeMap::from([("version".into(), "1.23".into())]),
        },
        ToExtension::SubmitForm {
            view: "new".into(),
            values: table(),
        },
        ToExtension::ViewPopped { view: "new".into() },
        ToExtension::FilterView {
            view: "history".into(),
            text: "rust".into(),
        },
        ToExtension::ActionCatalog {
            entries: vec![CatalogEntry {
                extension: "kubaos".into(),
                kind: KindName::new("project").unwrap(),
                action: Action {
                    arguments: vec![Argument::new("version")],
                    ..action("pin-version")
                },
            }],
        },
        ToExtension::Rejected {
            reason: "Item `a` has no Actions".into(),
        },
        ToExtension::SelectedText {
            id: 4,
            text: "  żółw  \n1,234 + 5".into(),
        },
    ]
}

fn from_extension_messages() -> Vec<FromExtension> {
    [item_messages(), view_messages(), job_and_status_messages()].concat()
}

fn item_messages() -> Vec<FromExtension> {
    vec![
        FromExtension::AddItems { items: items() },
        FromExtension::RemoveItems {
            ids: vec!["firefox".into(), "go".into()],
        },
        FromExtension::LiveResults {
            live_query: 7,
            results: vec![
                LiveResult {
                    item: items()[0].clone(),
                    score: Fraction::new(1.0).unwrap(),
                    answer: true,
                },
                LiveResult {
                    item: items()[1].clone(),
                    score: Fraction::new(0.25).unwrap(),
                    answer: false,
                },
            ],
            done: true,
        },
        FromExtension::ActionDone {
            invocation: 1,
            outcome: Outcome::Close,
        },
        FromExtension::ActionDone {
            invocation: 2,
            outcome: Outcome::KeepOpen,
        },
        FromExtension::ActionDone {
            invocation: 3,
            outcome: Outcome::Type {
                text: "ÿ ✓ 言霊".into(),
            },
        },
        FromExtension::ActionDone {
            invocation: 4,
            outcome: Outcome::Paste(Clipboard::Text("hello".into())),
        },
        FromExtension::ActionDone {
            invocation: 5,
            outcome: Outcome::Paste(Clipboard::Image {
                mime: "image/png".into(),
                data: Bytes(vec![0x89, b'P', 0, 255]),
            }),
        },
        FromExtension::ActionDone {
            invocation: 7,
            outcome: Outcome::Copy(Clipboard::Text("84".into())),
        },
        FromExtension::ActionDone {
            invocation: 6,
            outcome: Outcome::Failed {
                message: "no network".into(),
            },
        },
        FromExtension::ActionDone {
            invocation: 8,
            outcome: Outcome::RunCatalogAction {
                extension: "kubaos".into(),
                kind: KindName::new("kubaos.suite").expect("a valid kind"),
                action: "new-project".into(),
                arguments: BTreeMap::from([("name".into(), "demo".into())]),
            },
        },
    ]
}

/// The options of a select and a multi-select.
fn options() -> Vec<SelectOption> {
    vec![
        SelectOption {
            value: "stable".into(),
            label: "Stable".into(),
        },
        SelectOption {
            value: "beta".into(),
            label: "Beta".into(),
        },
    ]
}

/// A form field of each kind, required and optional, with and without a
/// pattern.
fn form_fields() -> Vec<FormField> {
    vec![
        FormField::new(
            "name",
            "Name",
            FormInput::Text {
                placeholder: Some("suite".into()),
                default: None,
                secret: false,
            },
        )
        .pattern("[a-z-]+"),
        FormField::new(
            "token",
            "Token",
            FormInput::Text {
                placeholder: None,
                default: None,
                secret: true,
            },
        )
        .optional(),
        FormField::new("force", "Force", FormInput::Checkbox { default: true }),
        FormField::new(
            "channel",
            "Channel",
            FormInput::Select {
                options: options(),
                default: Some("stable".into()),
            },
        ),
        FormField::new(
            "config",
            "Config",
            FormInput::File {
                accept: vec!["conf".into()],
                folder: false,
                default: Some("~/Downloads/work.conf".into()),
                placeholder: Some("A WireGuard config".into()),
            },
        ),
        FormField::new(
            "into",
            "Into",
            FormInput::File {
                accept: Vec::new(),
                folder: true,
                default: None,
                placeholder: None,
            },
        ),
        FormField::new(
            "notes",
            "Notes",
            FormInput::TextArea {
                placeholder: Some("What changed".into()),
                default: None,
            },
        )
        .optional(),
        FormField::new(
            "jobs",
            "Jobs",
            FormInput::Number {
                min: Some(1.0),
                max: Some(64.0),
                step: Some(1.0),
                default: Some(8.0),
            },
        ),
        FormField::new(
            "when",
            "When",
            FormInput::Date {
                time: true,
                default: Some("2026-10-30T09:30".into()),
            },
        ),
        FormField::new(
            "channels",
            "Channels",
            FormInput::MultiSelect {
                options: options(),
                default: vec!["beta".into()],
            },
        )
        .optional(),
        FormField::new(
            "about",
            "",
            FormInput::Description {
                text: "A suite is a set of projects built together.".into(),
            },
        ),
    ]
}

fn view_messages() -> Vec<FromExtension> {
    vec![
        FromExtension::PushView(view(ViewContent::List {
            items: items(),
            filters_itself: false,
            filter: String::new(),
        })),
        FromExtension::PushView(view(ViewContent::List {
            items: vec![],
            filters_itself: true,
            filter: String::new(),
        })),
        FromExtension::PushView(view(ViewContent::Form {
            fields: form_fields(),
            submit: "Create".into(),
        })),
        FromExtension::UpdateView(view(ViewContent::Detail {
            markdown: "# Title\n\nBody".into(),
            metadata: vec![MetadataEntry {
                label: "Size".into(),
                value: "4 KiB".into(),
            }],
        })),
        FromExtension::UpdateView(view(ViewContent::Progress { job: "install".into() })),
        FromExtension::PopView { view: "v".into() },
        FromExtension::ReplaceView {
            view: "v".into(),
            with: view(ViewContent::Progress { job: "j".into() }),
        },
    ]
}

fn job_and_status_messages() -> Vec<FromExtension> {
    vec![
        FromExtension::JobProgress(Job {
            id: "install".into(),
            title: "Installing Go 1.23".into(),
            state: JobState::Running,
            progress: Some(Fraction::new(0.5).unwrap()),
            message: Some("Downloading".into()),
        }),
        FromExtension::JobProgress(Job {
            id: "install".into(),
            title: "Installing Go 1.23".into(),
            state: JobState::Succeeded,
            progress: None,
            message: None,
        }),
        FromExtension::JobProgress(Job {
            id: "install".into(),
            title: "Installing Go 1.23".into(),
            state: JobState::Failed,
            progress: None,
            message: Some("disk full".into()),
        }),
        FromExtension::RequestActionCatalog,
        FromExtension::WithdrawPick { invocation: 7 },
        FromExtension::Status {
            usable: false,
            note: Some("Hyprland isn't running".into()),
        },
        FromExtension::Status {
            usable: true,
            note: None,
        },
        FromExtension::TargetAction {
            action: "remove".into(),
            identities: vec!["app:firefox.desktop".into()],
        },
        FromExtension::TargetAction {
            action: "remove".into(),
            identities: vec![],
        },
        FromExtension::Readings {
            selected_text: 4,
            readings: vec![Reading {
                item: Item {
                    id: "sum".into(),
                    kind: ItemKind::Namespaced(NamespacedKind::new("calculator.sum").unwrap()),
                    subtitle: Some("1,234 + 5".into()),
                    ..items()[0].clone()
                },
                sort: "maths".into(),
            }],
            done: false,
        },
        FromExtension::Readings {
            selected_text: 4,
            readings: vec![],
            done: true,
        },
    ]
}

/// Maps each variant to an index. The matches are exhaustive, so a new variant
/// doesn't compile until it is added here, and the coverage tests then fail
/// until it has a sample above.
fn to_extension_variant(message: &ToExtension) -> usize {
    match message {
        ToExtension::Config(_) => 0,
        ToExtension::LiveQuery { .. } => 1,
        ToExtension::CancelLiveQuery { .. } => 2,
        ToExtension::RunAction { .. } => 3,
        ToExtension::SubmitForm { .. } => 4,
        ToExtension::ViewPopped { .. } => 5,
        ToExtension::FilterView { .. } => 6,
        ToExtension::ActionCatalog { .. } => 7,
        ToExtension::Rejected { .. } => 8,
        ToExtension::SelectedText { .. } => 9,
    }
}
const TO_EXTENSION_VARIANTS: usize = 10;

fn from_extension_variant(message: &FromExtension) -> usize {
    match message {
        FromExtension::AddItems { .. } => 0,
        FromExtension::RemoveItems { .. } => 1,
        FromExtension::LiveResults { .. } => 2,
        FromExtension::ActionDone { .. } => 3,
        FromExtension::PushView(_) => 4,
        FromExtension::UpdateView(_) => 5,
        FromExtension::PopView { .. } => 6,
        FromExtension::ReplaceView { .. } => 7,
        FromExtension::JobProgress(_) => 8,
        FromExtension::RequestActionCatalog => 9,
        FromExtension::WithdrawPick { .. } => 10,
        FromExtension::Status { .. } => 11,
        FromExtension::TargetAction { .. } => 12,
        FromExtension::Readings { .. } => 13,
    }
}
const FROM_EXTENSION_VARIANTS: usize = 14;

fn to_front_end_messages() -> Vec<ToFrontEnd> {
    [results_messages(), status_messages(), menu_and_view_messages()].concat()
}

fn results_messages() -> Vec<ToFrontEnd> {
    vec![
        ToFrontEnd::Results {
            version: 1,
            results: vec![ShownResult {
                extension: "projects".into(),
                item: items()[2].clone(),
                contributed: vec![OfferedAction {
                    extension: "kubaos".into(),
                    action: action("pin-version"),
                }],
                highlights: vec![0, 1, 4],
                alias: Some("code".into()),
                unavailable: None,
                primary: Some(ActionRef {
                    extension: "kubaos".into(),
                    id: "pin-version".into(),
                }),
                selected_text: false,
            }],
            scope: None,
        },
        ToFrontEnd::Results {
            version: 2,
            results: vec![],
            scope: Some(Scope {
                word: "emoji".into(),
                title: "Emoji".into(),
                icon: Some("face-smile".into()),
                intro: Some(Intro {
                    about: "Emoji and symbols, typed where you were.".into(),
                    examples: vec![Example {
                        query: "fire".into(),
                        result: "🔥".into(),
                    }],
                    note: None,
                }),
            }),
        },
        ToFrontEnd::Results {
            version: 3,
            results: vec![unavailable_row()],
            scope: None,
        },
    ]
}

fn path_completions() -> Vec<PathCompletion> {
    vec![
        PathCompletion {
            path: PathBuf::from("/home/kuba/Downloads/work.conf"),
            title: "work.conf".into(),
            folder: false,
            modified: Some(1_761_700_000),
            highlights: Vec::new(),
        },
        PathCompletion {
            path: PathBuf::from("/mnt/ünïcode"),
            title: "ünïcode".into(),
            folder: true,
            modified: None,
            highlights: vec![0, 2],
        },
    ]
}

fn status_messages() -> Vec<ToFrontEnd> {
    vec![
        ToFrontEnd::Status {
            down: vec!["calculator".into()],
            problems: vec![Problem {
                about: "extension calculator".into(),
                message: "its program doesn't exist".into(),
            }],
            selected_text: None,
        },
        ToFrontEnd::Status {
            down: vec![],
            problems: vec![],
            selected_text: Some(SelectedTextReaders {
                sent_to: vec!["calculator".into(), "web-search".into()],
                refused: vec![],
            }),
        },
    ]
}

fn menu_and_view_messages() -> Vec<ToFrontEnd> {
    vec![
        ToFrontEnd::Close,
        ToFrontEnd::ActionFailed {
            message: "no network".into(),
        },
        ToFrontEnd::PushView {
            extension: "kubaos".into(),
            view: view(ViewContent::Detail {
                markdown: "# Hi".into(),
                metadata: vec![],
            }),
            contributed: BTreeMap::new(),
        },
        ToFrontEnd::PushView {
            extension: "projects".into(),
            view: view(ViewContent::List {
                items: items(),
                filters_itself: false,
                filter: String::new(),
            }),
            contributed: BTreeMap::from([(
                "project".into(),
                vec![OfferedAction {
                    extension: "kubaos".into(),
                    action: action("pin-version"),
                }],
            )]),
        },
        ToFrontEnd::UpdateView {
            extension: "kubaos".into(),
            view: view(ViewContent::Progress { job: "j".into() }),
            contributed: BTreeMap::new(),
        },
        ToFrontEnd::PopView {
            extension: "kubaos".into(),
            view: "v".into(),
        },
        ToFrontEnd::ReplaceView {
            extension: "kubaos".into(),
            view: "v".into(),
            with: view(ViewContent::Progress { job: "j".into() }),
            contributed: BTreeMap::new(),
        },
        ToFrontEnd::FilteredView {
            extension: "projects".into(),
            view: "v".into(),
            text: "kot".into(),
            matches: vec![ListMatch {
                item: 2,
                highlights: vec![0, 1, 2],
            }],
        },
        ToFrontEnd::JobProgress {
            extension: "kubaos".into(),
            job: Job {
                id: "j".into(),
                title: "Installing".into(),
                state: JobState::Running,
                progress: Some(Fraction::new(0.5).unwrap()),
                message: None,
            },
        },
        ToFrontEnd::Open {
            query: "fir".into(),
            view: Some("clipboard".into()),
        },
        ToFrontEnd::Open {
            query: String::new(),
            view: None,
        },
        ToFrontEnd::Toggle,
        ToFrontEnd::OfferUndo {
            change: 3,
            title: "Forgot “Firefox”".into(),
        },
        ToFrontEnd::WithdrawUndo { change: 3 },
        ToFrontEnd::SetQuery { text: "emoji ".into() },
        ToFrontEnd::Reached { menus: 1 },
        ToFrontEnd::PathCompletions {
            extension: "kotodama".into(),
            view: "arguments-3".into(),
            field: "config".into(),
            text: "~".into(),
            entries: path_completions(),
        },
        form_errors(),
    ]
}

fn form_errors() -> ToFrontEnd {
    ToFrontEnd::FormErrors {
        extension: "kubaos".into(),
        view: "new".into(),
        errors: vec![
            FieldError {
                field: "name".into(),
                message: "Required".into(),
            },
            FieldError {
                field: "jobs".into(),
                message: "At most 64".into(),
            },
        ],
    }
}

fn from_front_end_messages() -> Vec<FromFrontEnd> {
    vec![
        FromFrontEnd::Query { text: "fir".into() },
        FromFrontEnd::Viewport { top: 3, rows: 8 },
        FromFrontEnd::SelectionMoved,
        FromFrontEnd::RunAction {
            result: ResultRef {
                extension: "projects".into(),
                id: "kotodama".into(),
                selected_text: false,
            },
            shown: 12,
            action: ActionRef {
                extension: "kubaos".into(),
                id: "pin-version".into(),
            },
            arguments: BTreeMap::from([("version".into(), "1.23".into())]),
        },
        FromFrontEnd::SubmitForm {
            extension: "kubaos".into(),
            view: "new".into(),
            values: table(),
        },
        FromFrontEnd::ViewPopped {
            extension: "kubaos".into(),
            view: "new".into(),
        },
        FromFrontEnd::FilterView {
            extension: "clipboard".into(),
            view: "history".into(),
            text: "żółw".into(),
        },
        FromFrontEnd::Closed,
        FromFrontEnd::Open {
            query: "fir".into(),
            view: None,
        },
        FromFrontEnd::Toggle,
        FromFrontEnd::Undo { change: 3 },
        FromFrontEnd::Shown,
        FromFrontEnd::CompletePath {
            extension: "kotodama".into(),
            view: "arguments-3".into(),
            field: "config".into(),
            text: "~".into(),
        },
        FromFrontEnd::Hidden,
    ]
}

fn to_front_end_variant(message: &ToFrontEnd) -> usize {
    match message {
        ToFrontEnd::Results { .. } => 0,
        ToFrontEnd::Status { .. } => 1,
        ToFrontEnd::Close => 2,
        ToFrontEnd::ActionFailed { .. } => 3,
        ToFrontEnd::PushView { .. } => 4,
        ToFrontEnd::UpdateView { .. } => 5,
        ToFrontEnd::PopView { .. } => 6,
        ToFrontEnd::ReplaceView { .. } => 7,
        ToFrontEnd::FilteredView { .. } => 8,
        ToFrontEnd::JobProgress { .. } => 9,
        ToFrontEnd::Open { .. } => 10,
        ToFrontEnd::Toggle => 11,
        ToFrontEnd::OfferUndo { .. } => 12,
        ToFrontEnd::WithdrawUndo { .. } => 13,
        ToFrontEnd::SetQuery { .. } => 14,
        ToFrontEnd::Reached { .. } => 15,
        ToFrontEnd::PathCompletions { .. } => 16,
        ToFrontEnd::FormErrors { .. } => 17,
    }
}
const TO_FRONT_END_VARIANTS: usize = 18;

fn from_front_end_variant(message: &FromFrontEnd) -> usize {
    match message {
        FromFrontEnd::Query { .. } => 0,
        FromFrontEnd::Viewport { .. } => 1,
        FromFrontEnd::SelectionMoved => 2,
        FromFrontEnd::RunAction { .. } => 3,
        FromFrontEnd::SubmitForm { .. } => 4,
        FromFrontEnd::ViewPopped { .. } => 5,
        FromFrontEnd::FilterView { .. } => 6,
        FromFrontEnd::Closed => 7,
        FromFrontEnd::Open { .. } => 8,
        FromFrontEnd::Toggle => 9,
        FromFrontEnd::Undo { .. } => 10,
        FromFrontEnd::Shown => 11,
        FromFrontEnd::CompletePath { .. } => 12,
        FromFrontEnd::Hidden => 13,
    }
}
const FROM_FRONT_END_VARIANTS: usize = 14;

/// The row the Daemon shows for an Alias whose Item it can't run: the Item
/// as last seen, with its Actions taken off.
fn unavailable_row() -> ShownResult {
    let mut item = items()[0].clone();
    item.actions.clear();
    ShownResult {
        extension: "apps".into(),
        item,
        contributed: vec![],
        highlights: vec![],
        alias: Some("ff".into()),
        unavailable: Some("apps isn't running".into()),
        primary: None,
        selected_text: false,
    }
}

#[test]
fn a_result_that_can_run_still_needs_an_action() {
    let row = ShownResult {
        unavailable: None,
        ..unavailable_row()
    };

    for format in WireFormat::ALL {
        let bytes = format.encode(&row).unwrap();
        assert!(
            format.decode::<ShownResult>(&bytes).is_err(),
            "{format:?} took a runnable Result without Actions"
        );
    }
}

#[test]
fn every_message_to_a_front_end_survives_every_wire_format() {
    let messages = to_front_end_messages();
    let mut covered: Vec<usize> = messages.iter().map(to_front_end_variant).collect();
    covered.dedup();
    assert_eq!(
        covered,
        (0..TO_FRONT_END_VARIANTS).collect::<Vec<_>>(),
        "a variant has no sample"
    );
    messages.iter().for_each(round_trip);
}

#[test]
fn every_message_from_a_front_end_survives_every_wire_format() {
    let messages = from_front_end_messages();
    let mut covered: Vec<usize> = messages.iter().map(from_front_end_variant).collect();
    covered.dedup();
    assert_eq!(
        covered,
        (0..FROM_FRONT_END_VARIANTS).collect::<Vec<_>>(),
        "a variant has no sample"
    );
    messages.iter().for_each(round_trip);
}

#[test]
fn every_message_to_an_extension_survives_every_wire_format() {
    let messages = to_extension_messages();
    let mut covered: Vec<usize> = messages.iter().map(to_extension_variant).collect();
    covered.dedup();
    assert_eq!(
        covered,
        (0..TO_EXTENSION_VARIANTS).collect::<Vec<_>>(),
        "a variant has no sample"
    );
    messages.iter().for_each(round_trip);
}

#[test]
fn every_message_from_an_extension_survives_every_wire_format() {
    let messages = from_extension_messages();
    let mut covered: Vec<usize> = messages.iter().map(from_extension_variant).collect();
    covered.dedup();
    assert_eq!(
        covered,
        (0..FROM_EXTENSION_VARIANTS).collect::<Vec<_>>(),
        "a variant has no sample"
    );
    messages.iter().for_each(round_trip);
}

#[test]
fn the_handshake_survives_every_wire_format() {
    round_trip(&Hello::new(&WireFormat::ALL));
}

/// Other languages read `MessagePack` with a generic decoder, so it must have the
/// same shape as JSON: named fields, variant names as keys or strings.
#[test]
fn messagepack_has_the_same_shape_as_json() {
    fn same_shape<T: Serialize + Debug>(message: &T) {
        let bytes = WireFormat::MessagePack.encode(message).unwrap();
        let generic: serde_json::Value = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(generic, json(message), "{message:?}");
    }
    to_extension_messages().iter().for_each(same_shape);
    from_extension_messages().iter().for_each(same_shape);
    to_front_end_messages().iter().for_each(same_shape);
    from_front_end_messages().iter().for_each(same_shape);
}

fn json<T: Serialize>(message: &T) -> serde_json::Value {
    serde_json::from_slice(&WireFormat::Json.encode(message).unwrap()).unwrap()
}

#[test]
fn json_messages_are_tagged_by_a_snake_case_key() {
    assert_eq!(
        json(&FromExtension::RemoveItems { ids: vec!["a".into()] }),
        serde_json::json!({"remove_items": {"ids": ["a"]}})
    );
    assert_eq!(
        json(&FromExtension::RequestActionCatalog),
        serde_json::json!("request_action_catalog")
    );
    assert_eq!(
        json(&FromExtension::ActionDone {
            invocation: 1,
            outcome: Outcome::Close
        }),
        serde_json::json!({"action_done": {"invocation": 1, "outcome": "close"}})
    );
}

#[test]
fn config_reaches_a_json_extension_as_a_plain_object() {
    assert_eq!(
        json(&ToExtension::Config(table())),
        serde_json::json!({"config": {
            "greeting": "hi",
            "enabled": true,
            "limit": -40,
            "ratio": 0.5,
            "roots": ["~/src", 1],
            "nested": {"depth": 2},
        }})
    );
}

#[test]
fn an_extension_may_leave_out_optional_fields() {
    let message: FromExtension = WireFormat::Json
        .decode(
            br#"{"add_items": {"items": [{"id": "h", "kind": "folder", "path": "/home", "title": "Home",
                "actions": [{"id": "open", "title": "Open"}]}]}}"#,
        )
        .unwrap();
    let FromExtension::AddItems { items } = message else {
        panic!("{message:?}")
    };
    assert_eq!(items[0].subtitle, None);
    assert_eq!(items[0].keywords, Vec::<String>::new());
    assert_eq!(items[0].actions[0].arguments, vec![]);

    let message: FromExtension = WireFormat::Json
        .decode(br#"{"live_results": {"live_query": 3, "results": [{"item": {"id": "4", "kind": "calc.answer", "title": "4",
                "actions": [{"id": "copy", "title": "Copy"}]}, "score": 1}]}}"#)
        .unwrap();
    let FromExtension::LiveResults { results, done, .. } = message else {
        panic!("{message:?}")
    };
    assert!(!results[0].answer);
    assert!(!done);
}

#[test]
fn an_extension_asks_for_a_file_with_an_argument_of_kind_file() {
    let action: Action = WireFormat::Json
        .decode(
            br#"{"id": "import", "title": "Import", "arguments": [
                {"name": "path", "kind": "file", "accept": ["conf"], "placeholder": "~/Downloads/work.conf"},
                {"name": "into", "kind": "folder"},
                {"name": "label"}]}"#,
        )
        .unwrap();

    assert_eq!(
        action.arguments,
        vec![
            Argument::new("path")
                .file(["conf"])
                .placeholder("~/Downloads/work.conf"),
            Argument::new("into").folder(),
            Argument::new("label"),
        ]
    );
}

#[test]
fn an_extension_asks_for_a_file_in_a_form() {
    let field: FormField = WireFormat::Json
        .decode(br#"{"id": "path", "label": "Config", "input": {"file": {"accept": ["conf"]}}}"#)
        .unwrap();

    assert_eq!(
        field.input,
        FormInput::File {
            accept: vec!["conf".into()],
            folder: false,
            default: None,
            placeholder: None,
        }
    );
}

#[test]
fn a_form_field_is_required_and_takes_any_text_unless_it_says_otherwise() {
    let field: FormField = WireFormat::Json
        .decode(br#"{"id": "name", "label": "Name", "input": {"text": {}}}"#)
        .unwrap();

    assert!(!field.optional);
    assert_eq!(field.pattern, None);
}

#[test]
fn an_extension_asks_for_a_number_a_date_several_options_and_more_text_in_a_form() {
    let fields: Vec<FormField> = WireFormat::Json
        .decode(
            br#"[
                {"id": "notes", "label": "Notes", "input": {"text_area": {}}},
                {"id": "minutes", "label": "Minutes", "input": {"number": {"min": 1, "step": 1}}},
                {"id": "on", "label": "On", "input": {"date": {}}},
                {"id": "tags", "label": "Tags", "optional": true,
                 "input": {"multi_select": {"options": [{"value": "a", "label": "A"}]}}},
                {"id": "about", "label": "", "input": {"description": {"text": "Read me"}}}
            ]"#,
        )
        .unwrap();

    let inputs: Vec<FormInput> = fields.into_iter().map(|field| field.input).collect();
    assert_eq!(
        inputs,
        [
            FormInput::TextArea {
                placeholder: None,
                default: None,
            },
            FormInput::Number {
                min: Some(1.0),
                max: None,
                step: Some(1.0),
                default: None,
            },
            FormInput::Date {
                time: false,
                default: None,
            },
            FormInput::MultiSelect {
                options: vec![SelectOption {
                    value: "a".into(),
                    label: "A".into(),
                }],
                default: Vec::new(),
            },
            FormInput::Description { text: "Read me".into() },
        ]
    );
}

#[test]
fn an_extension_asks_for_a_number_with_an_argument_of_kind_number() {
    let argument: Argument = WireFormat::Json
        .decode(br#"{"name": "minutes", "kind": "number"}"#)
        .unwrap();

    assert_eq!(argument, Argument::new("minutes").number());
}

/// An Argument as protobuf code generated from `kotodama.proto` may write
/// it: without `kind`, or with it empty.
#[derive(Serialize)]
struct Generated {
    name: &'static str,
    placeholder: Option<&'static str>,
    optional: bool,
    kind: &'static str,
}

#[derive(Serialize)]
struct Bare {
    name: &'static str,
}

#[test]
fn a_protobuf_argument_without_a_kind_is_text() {
    let without = WireFormat::Protobuf.encode(&Bare { name: "path" }).unwrap();
    let empty = WireFormat::Protobuf
        .encode(&Generated {
            name: "path",
            placeholder: None,
            optional: false,
            kind: "",
        })
        .unwrap();

    for bytes in [without, empty] {
        let argument: Argument = WireFormat::Protobuf.decode(&bytes).unwrap();
        assert_eq!(argument, Argument::new("path"));
    }
}

#[test]
fn an_argument_of_a_kind_that_isnt_one_is_refused() {
    let refused = WireFormat::Json.decode::<Argument>(br#"{"name": "when", "kind": "date"}"#);

    let message = std::error::Error::source(&refused.unwrap_err()).unwrap().to_string();
    assert!(message.contains("`date` isn't an Argument kind"), "{message}");
}

#[test]
fn an_action_without_a_role_or_keywords_is_normal_and_known_by_its_title_alone() {
    let action: Action = WireFormat::Json.decode(br#"{"id": "open", "title": "Open"}"#).unwrap();

    assert_eq!(action.role, ActionRole::Normal);
    assert!(action.keywords.is_empty());
}

#[test]
fn an_actions_role_is_its_name_on_the_wire() {
    let action: Action = WireFormat::Json
        .decode(br#"{"id": "rm", "title": "Remove", "keywords": ["remove", "uninstall"], "role": "destructive"}"#)
        .unwrap();

    assert_eq!(
        action,
        Action::new("rm", "Remove")
            .keywords(["remove", "uninstall"])
            .role(ActionRole::Destructive)
    );
    assert_eq!(json(&Action::new("f", "F").role(ActionRole::Form))["role"], "form");
}

/// An Action as protobuf code generated from `kotodama.proto` may write
/// it: with its role empty.
#[derive(Serialize)]
struct GeneratedAction {
    id: &'static str,
    title: &'static str,
    shortcut: Option<&'static str>,
    arguments: Vec<Bare>,
    confirm: bool,
    keywords: Vec<&'static str>,
    role: &'static str,
}

#[test]
fn a_protobuf_action_with_an_empty_role_is_normal() {
    let bytes = WireFormat::Protobuf
        .encode(&GeneratedAction {
            id: "open",
            title: "Open",
            shortcut: None,
            arguments: Vec::new(),
            confirm: false,
            keywords: Vec::new(),
            role: "",
        })
        .unwrap();

    let action: Action = WireFormat::Protobuf.decode(&bytes).unwrap();
    assert_eq!(action, Action::new("open", "Open"));
}

#[test]
fn an_action_role_that_isnt_one_is_refused() {
    let refused = WireFormat::Json.decode::<Action>(br#"{"id": "a", "title": "A", "role": "scary"}"#);

    let message = std::error::Error::source(&refused.unwrap_err()).unwrap().to_string();
    assert!(message.contains("`scary` isn't an Action role"), "{message}");
}

#[test]
fn image_bytes_travel_as_base64_in_json() {
    let message = FromExtension::ActionDone {
        invocation: 9,
        outcome: Outcome::Paste(Clipboard::Image {
            mime: "image/png".into(),
            data: Bytes(b"PNG".to_vec()),
        }),
    };
    assert_eq!(
        json(&message),
        serde_json::json!({"action_done": {"invocation": 9, "outcome": {"paste": {"image": {"mime": "image/png", "data": "UE5H"}}}}})
    );
}

#[test]
fn a_copy_outcome_in_json_names_what_to_copy() {
    let message = FromExtension::ActionDone {
        invocation: 9,
        outcome: Outcome::Copy(Clipboard::Text("84".into())),
    };
    assert_eq!(
        json(&message),
        serde_json::json!({"action_done": {"invocation": 9, "outcome": {"copy": {"text": "84"}}}})
    );
}

#[test]
fn a_score_outside_zero_to_one_is_rejected() {
    for score in ["1.5", "-0.1"] {
        let bytes = format!(
            r#"{{"live_results": {{"live_query": 3, "results": [{{"item": {{"id": "4", "kind": "calc.answer", "title": "4",
                "actions": [{{"id": "copy", "title": "Copy"}}]}}, "score": {score}}}], "done": true}}}}"#
        );
        assert!(
            WireFormat::Json.decode::<FromExtension>(bytes.as_bytes()).is_err(),
            "{score}"
        );
    }
    assert!(Fraction::new(f32::NAN).is_err());
}

#[test]
fn config_values_json_cannot_express_are_rejected() {
    assert!(
        WireFormat::Json
            .decode::<ToExtension>(br#"{"config": {"x": null}}"#)
            .is_err()
    );
    assert!(
        WireFormat::Json
            .decode::<ToExtension>(br#"{"config": {"x": 18446744073709551615}}"#)
            .is_err()
    );
}

#[test]
fn the_selected_text_prints_redacted_in_debug_output() {
    let message = ToExtension::SelectedText {
        id: 4,
        text: "+475,237 -331,601".into(),
    };

    assert_eq!(format!("{message:?}"), "SelectedText { id: 4, text: <redacted> }");
}

#[test]
fn a_reading_prints_its_sort_and_nothing_of_its_item() {
    let reading = Reading {
        item: Item {
            id: "sum-of-475,237".into(),
            kind: ItemKind::Namespaced(NamespacedKind::new("calculator.sum").unwrap()),
            title: "143,636".into(),
            subtitle: Some("+475,237 -331,601".into()),
            keywords: vec!["475,237".into()],
            ..items()[0].clone()
        },
        sort: "maths".into(),
    };
    let message = FromExtension::Readings {
        selected_text: 4,
        readings: vec![reading.clone()],
        done: true,
    };

    let printed = [format!("{reading:?}"), format!("{message:?}"), format!("{message:#?}")];

    assert_eq!(printed[0], r#"Reading { sort: "maths", item: <redacted> }"#);
    for printed in printed {
        for secret in ["143,636", "475,237", "sum-of"] {
            assert!(!printed.contains(secret), "{printed}");
        }
    }
}

#[test]
fn a_row_made_from_a_reading_prints_nothing_of_its_item_but_its_kind() {
    let row = ShownResult {
        extension: "calculator".into(),
        item: Item {
            id: "sum-of-475,237".into(),
            kind: ItemKind::Namespaced(NamespacedKind::new("calculator.sum").unwrap()),
            title: "143,636".into(),
            subtitle: Some("+475,237 -331,601".into()),
            keywords: vec!["475,237".into()],
            ..items()[0].clone()
        },
        contributed: Vec::new(),
        highlights: vec![0, 1],
        alias: None,
        unavailable: None,
        primary: None,
        selected_text: false,
    };
    let message = ToFrontEnd::Results {
        version: 3,
        results: vec![row.clone()],
        scope: None,
    };

    let printed = [format!("{row:?}"), format!("{row:#?}"), format!("{message:?}")];

    for printed in printed {
        for secret in ["143,636", "475,237", "sum-of"] {
            assert!(!printed.contains(secret), "{printed}");
        }
        assert!(printed.contains("calculator.sum"), "{printed}");
    }
}

#[test]
fn a_row_made_from_a_link_reading_prints_its_kinds_name_alone() {
    let row = ShownResult {
        extension: "links".into(),
        item: Item {
            id: "open".into(),
            kind: ItemKind::Url {
                url: "https://example.com/highlighted".into(),
            },
            title: "Open link".into(),
            ..items()[0].clone()
        },
        contributed: Vec::new(),
        highlights: Vec::new(),
        alias: None,
        unavailable: None,
        primary: None,
        selected_text: false,
    };

    let printed = [format!("{row:?}"), format!("{row:#?}")];

    for printed in printed {
        assert!(!printed.contains("example.com"), "{printed}");
        assert!(printed.contains("url"), "{printed}");
    }
}

#[test]
fn a_run_on_a_reading_prints_nothing_of_its_id() {
    let message = FromFrontEnd::RunAction {
        result: ResultRef {
            extension: "calculator".into(),
            id: "sum-of-475,237".into(),
            selected_text: true,
        },
        shown: 3,
        action: ActionRef {
            extension: "calculator".into(),
            id: "copy".into(),
        },
        arguments: BTreeMap::new(),
    };

    let printed = [format!("{message:?}"), format!("{message:#?}")];

    for printed in printed {
        assert!(!printed.contains("475,237"), "{printed}");
        assert!(printed.contains("calculator"), "{printed}");
    }
}

#[test]
fn a_run_on_another_result_prints_its_id() {
    let result = ResultRef {
        extension: "apps".into(),
        id: "firefox".into(),
        selected_text: false,
    };

    assert!(format!("{result:?}").contains(r#"id: "firefox""#));
}

#[test]
fn an_item_named_to_its_extension_prints_its_kinds_name_alone() {
    let run = |id: &str, kind: ItemKind| ToExtension::RunAction {
        invocation: 7,
        action: "open".into(),
        item: ItemRef { id: id.into(), kind },
        arguments: BTreeMap::new(),
    };
    let runs = [
        (
            run(
                "https://example.com/highlighted",
                ItemKind::Url {
                    url: "https://example.com/highlighted".into(),
                },
            ),
            "url",
        ),
        (
            run(
                "/home/user/highlighted.txt",
                ItemKind::File {
                    path: "/home/user/highlighted.txt".into(),
                },
            ),
            "file",
        ),
        (
            run(
                "the-highlighted-text",
                ItemKind::Text {
                    text: "the highlighted text".into(),
                },
            ),
            "text",
        ),
    ];

    for (run, kind) in runs {
        let ToExtension::RunAction { item, .. } = &run else {
            unreachable!();
        };
        assert_eq!(
            format!("{item:?}"),
            format!("ItemRef {{ kind: {kind:?}, id: <redacted> }}")
        );
        for printed in [format!("{run:?}"), format!("{run:#?}")] {
            assert!(!printed.contains("highlighted"), "{printed}");
            assert!(printed.contains(kind), "{printed}");
        }
    }
}

#[test]
fn an_item_of_kind_text_prints_nothing_of_the_text_it_shows() {
    let item = Item {
        id: "selected-text".into(),
        kind: ItemKind::Text {
            text: "+475,237 -331,601".into(),
        },
        title: "+475,237 -331,601".into(),
        subtitle: Some("+475,237".into()),
        ..items()[0].clone()
    };
    let row = ShownResult {
        extension: "kotodama".into(),
        item: item.clone(),
        contributed: Vec::new(),
        highlights: Vec::new(),
        alias: None,
        unavailable: None,
        primary: None,
        selected_text: false,
    };

    let printed = [format!("{item:?}"), format!("{item:#?}")];
    let row = format!("{row:?}");

    for printed in printed {
        assert!(!printed.contains("475,237"), "{printed}");
        assert!(printed.contains("selected-text"), "{printed}");
    }
    assert!(!row.contains("475,237"), "{row}");
}

#[test]
fn an_item_of_another_kind_prints_in_full() {
    let printed = format!("{:?}", items()[0]);

    assert!(printed.contains(r#"title: "Firefox""#), "{printed}");
    assert!(printed.contains(r#"subtitle: Some("Web browser")"#), "{printed}");
}

#[test]
fn a_message_without_the_selected_text_prints_in_full() {
    let message = ToExtension::FilterView {
        view: "notes".into(),
        text: "groceries".into(),
    };

    assert_eq!(
        format!("{message:?}"),
        r#"FilterView { view: "notes", text: "groceries" }"#
    );
}
