use super::*;

#[test]
fn a_list_and_its_numbers_never_print_what_they_hold() {
    let list = read("475237 -331601", DecimalSeparator::Dot).expect("a list");

    let printed = [
        format!("{list:?}"),
        format!("{:?}", list.sum),
        format!("{:?}", list.max),
    ];

    for printed in printed {
        assert!(printed.contains("<redacted>"), "{printed}");
        for held in ["475", "331", "143", "2"] {
            assert!(!printed.contains(held), "{printed}");
        }
    }
}
