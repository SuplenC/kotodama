use kotodama_protocol::Clipboard;

use super::*;

fn text(text: &str) -> Clipboard {
    Clipboard::Text(text.into())
}

#[test]
fn a_kept_result_is_copied_by_copy_and_pasted_by_paste() {
    let mut kept = Kept::default();
    kept.result("maths-6", "143636");

    let copied = kept.clone().take("maths-6", COPY);
    let pasted = kept.take("maths-6", PASTE);

    assert_eq!(copied, Some(Outcome::Copy(text("143636"))));
    assert_eq!(pasted, Some(Outcome::Paste(text("143636"))));
}

#[test]
fn an_outcome_is_kept_for_its_own_reading_and_action() {
    let mut kept = Kept::default();
    kept.result("maths-6", "87");
    kept.keep("maths-6", "copy-count", Outcome::Copy(text("3")));

    assert_eq!(
        kept.clone().take("maths-6", "copy-count"),
        Some(Outcome::Copy(text("3")))
    );
    assert_eq!(kept.clone().take("maths-6", "copy-max"), None);
    assert_eq!(kept.take("maths-7", COPY), None);
}

#[test]
fn taking_an_outcome_forgets_every_one_kept() {
    let mut kept = Kept::default();
    kept.result("maths-6", "87");
    kept.result("date-6", "Tuesday");

    assert!(kept.take("maths-6", COPY).is_some());

    assert_eq!(kept.take("maths-6", COPY), None);
    assert_eq!(kept.take("date-6", COPY), None);
}

#[test]
fn forgetting_drops_the_outcomes_of_the_opening_before() {
    let mut kept = Kept::default();
    kept.result("maths-6", "87");

    kept.forget();

    assert_eq!(kept.take("maths-6", COPY), None);
}

#[test]
fn the_kept_outcomes_never_print() {
    let mut kept = Kept::default();
    kept.result("maths-6", "143636");

    let printed = format!("{kept:?}");

    assert!(!printed.contains("143636"), "{printed}");
    assert!(!printed.contains("maths-6"), "{printed}");
}

#[test]
fn a_reading_copies_its_result_first_then_pastes_it() {
    let actions = result_actions();

    let ids: Vec<&str> = actions.iter().map(|action| action.id.as_str()).collect();

    assert_eq!(ids, [COPY, PASTE]);
}
