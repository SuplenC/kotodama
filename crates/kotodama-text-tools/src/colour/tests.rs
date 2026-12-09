use super::*;

/// `text` read, then written in `notation`.
fn written(text: &str, notation: Notation) -> String {
    let (colour, _) = parse(text).unwrap_or_else(|| panic!("{text} is a colour"));
    colour.format(notation)
}

#[test]
fn hex_codes_of_every_length_read() {
    assert_eq!(parse("#f80").map(|(_, notation)| notation), Some(Notation::Hex));
    assert_eq!(written("#f80", Notation::Rgb), "rgb(255, 136, 0)");
    assert_eq!(written("#FF8800", Notation::Rgb), "rgb(255, 136, 0)");
    assert_eq!(written("#f808", Notation::Rgb), "rgba(255, 136, 0, 0.533)");
    assert_eq!(written("#ff880080", Notation::Rgb), "rgba(255, 136, 0, 0.502)");
    assert_eq!(written("  #fff \n", Notation::Rgb), "rgb(255, 255, 255)");
    assert_eq!(written("#123456", Notation::Rgb), "rgb(18, 52, 86)");
}

#[test]
fn what_isnt_a_hex_code_doesnt_read() {
    for text in ["#", "#ff", "#12345", "#1234567", "#ggg", "#fff fff", "fff", "#ff88001"] {
        assert!(parse(text).is_none(), "{text}");
    }
}

#[test]
fn a_hex_code_of_digits_alone_reads() {
    assert_eq!(written("#333", Notation::Rgb), "rgb(51, 51, 51)");
    assert_eq!(written("#000", Notation::Hex), "#000000");
    assert_eq!(written("#1234", Notation::Rgb), "rgba(17, 34, 51, 0.267)");
    assert_eq!(written("#12345678", Notation::Rgb), "rgba(18, 52, 86, 0.471)");
}

#[test]
fn a_number_that_isnt_finite_reads_as_no_colour() {
    for text in [
        "hsl(1e400, 100%, 50%)",
        "hsl(1e308turn, 100%, 50%)",
        "hsl(0, 1e400%, 50%)",
        "rgb(1e400, 0, 0)",
        "rgba(0, 0, 0, 1e400)",
    ] {
        assert!(parse(text).is_none(), "{text}");
    }
}

#[test]
fn rgb_reads_with_commas_spaces_percentages_and_alpha() {
    assert_eq!(
        parse("rgb(255, 136, 0)").map(|(_, notation)| notation),
        Some(Notation::Rgb)
    );
    assert_eq!(written("rgb(255, 136, 0)", Notation::Hex), "#ff8800");
    assert_eq!(written("rgb(255 136 0)", Notation::Hex), "#ff8800");
    assert_eq!(written("rgb(255 136 0 / 50%)", Notation::Hex), "#ff880080");
    assert_eq!(written("RGBA(255,136,0,0.5)", Notation::Rgb), "rgba(255, 136, 0, 0.5)");
    assert_eq!(written("rgba(255, 136, 0)", Notation::Hex), "#ff8800");
    assert_eq!(written("rgb(100%, 0%, 0%)", Notation::Hex), "#ff0000");
    assert_eq!(written("rgb(127.5, 0, 0)", Notation::Hex), "#800000");
}

#[test]
fn what_isnt_an_rgb_colour_doesnt_read() {
    for text in [
        "rgb()",
        "rgb(1, 2)",
        "rgb(1, 2, 3, 4, 5)",
        "rgb(a, b, c)",
        "rgb(256, 0, 0)",
        "rgb(-1, 0, 0)",
        "rgb(0, 0, 0, 2)",
        "rgb(0, 0, 0 / 150%)",
        "rgb(1,, 2, 3)",
        "rgb 1 2 3",
        "rgb(1 2 3",
        "rgb(1, 2, 3) x",
    ] {
        assert!(parse(text).is_none(), "{text}");
    }
}

#[test]
fn hsl_reads_with_any_angle_unit() {
    assert_eq!(
        parse("hsl(120, 100%, 50%)").map(|(_, notation)| notation),
        Some(Notation::Hsl)
    );
    assert_eq!(written("hsl(120, 100%, 50%)", Notation::Hex), "#00ff00");
    assert_eq!(
        written("hsl(120deg 100% 25% / 0.5)", Notation::Rgb),
        "rgba(0, 128, 0, 0.5)"
    );
    assert_eq!(written("hsla(0.5turn, 100%, 50%, 1)", Notation::Hex), "#00ffff");
    assert_eq!(written("hsl(-120, 100%, 50%)", Notation::Hex), "#0000ff");
    assert_eq!(written("hsl(480, 100%, 50%)", Notation::Hex), "#00ff00");
}

#[test]
fn what_isnt_an_hsl_colour_doesnt_read() {
    for text in [
        "hsl(1, 2)",
        "hsl(0, 101%, 50%)",
        "hsl(0, 50%, -1%)",
        "hsl(0px, 50%, 50%)",
        "hsl(x, 1%, 1%)",
    ] {
        assert!(parse(text).is_none(), "{text}");
    }
}

#[test]
fn hsl_is_written_to_a_tenth() {
    assert_eq!(written("#f80", Notation::Hsl), "hsl(32, 100%, 50%)");
    assert_eq!(written("rgb(51, 102, 153)", Notation::Hsl), "hsl(210, 50%, 40%)");
    assert_eq!(written("rgb(10, 20, 30)", Notation::Hsl), "hsl(210, 50%, 7.8%)");
    assert_eq!(written("#808080", Notation::Hsl), "hsl(0, 0%, 50.2%)");
    assert_eq!(written("#ff000080", Notation::Hsl), "hsla(0, 100%, 50%, 0.502)");
}

#[test]
fn a_colour_comes_back_the_same_through_each_notation() {
    for hex in ["#ff8800", "#123456", "#00000000", "#abcdef80", "#ffffff"] {
        let rgb = written(hex, Notation::Rgb);
        let hsl = written(hex, Notation::Hsl);

        assert_eq!(written(&rgb, Notation::Hex), hex);
        assert_eq!(written(&hsl, Notation::Rgb), rgb, "{hex} through {hsl}");
    }
}
