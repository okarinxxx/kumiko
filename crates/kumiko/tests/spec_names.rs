use kumiko::name;
use kumiko::spec::{Name, NameError};

#[test]
fn literal_and_parsed_names_are_the_same_name() {
    assert_eq!(name!("製品"), Name::parse("製品").expect("空でない"));
    assert_eq!(name!("製品").to_string(), "製品");
}

#[test]
fn parse_rejects_the_empty_string() {
    assert_eq!(Name::parse(""), Err(NameError::Empty));
}

#[test]
fn parse_rejects_blank_strings() {
    for blank in [" ", "\t\n", "\u{3000}", " \u{3000} ", "\u{00A0}"] {
        assert_eq!(Name::parse(blank), Err(NameError::Blank), "{blank:?}");
    }
}

#[test]
fn parse_keeps_surrounding_blanks_of_a_real_name() {
    let name = Name::parse(" \u{3000}総量 ").expect("空白だけではない");
    assert_eq!(name.as_str(), " \u{3000}総量 ");
}

#[test]
fn a_single_character_is_blank_exactly_when_it_is_white_space() {
    let mut buffer = [0u8; 4];
    for c in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
        let text: &str = c.encode_utf8(&mut buffer);
        let expected = if c.is_whitespace() {
            Err(NameError::Blank)
        } else {
            Ok(())
        };
        assert_eq!(
            Name::parse(text).map(drop),
            expected,
            "U+{:04X}",
            u32::from(c)
        );
    }
}

#[test]
fn a_blank_prefix_of_any_width_does_not_hide_a_following_character() {
    for prefix in [" ", "\u{00A0}", "\u{3000}", "\u{2003}"] {
        for tail in ["a", "é", "量", "🧩"] {
            let text = format!("{prefix}{tail}");
            assert!(Name::parse(&text).is_ok(), "{text:?}");
        }
    }
}
