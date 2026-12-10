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

mod duplicates {
    use kumiko::name;
    use kumiko::spec::{
        DeclKind, DeclPosition, DuplicateName, Name, Spec, SpecBuilder, SpecError, Writes,
    };

    struct Machine;
    struct Job;

    /// 7 種類の宣言を 1 つずつ持つ仕様の、宣言の名前。並びは `KINDS` と同じ。
    type Names = [Name; 7];

    const KINDS: [DeclKind; 7] = [
        DeclKind::KeySpace,
        DeclKind::Constant,
        DeclKind::Decision,
        DeclKind::Quantity,
        DeclKind::Constraint,
        DeclKind::ObjectiveTerm,
        DeclKind::Move,
    ];

    fn distinct_names() -> Names {
        [
            name!("機械"),
            name!("負荷"),
            name!("割当"),
            name!("作業数"),
            name!("上限"),
            name!("総量"),
            name!("付け替え"),
        ]
    }

    fn build(names: Names) -> Result<Spec, SpecError> {
        let [
            key_space,
            constant,
            decision,
            quantity,
            constraint,
            term,
            move_name,
        ] = names;
        let mut spec = SpecBuilder::new();
        spec.key_space::<Machine>(key_space, 2)?;
        spec.key_space::<Job>(name!("作業"), 3)?;
        let load = spec.constant_table::<Job, i64>(constant, vec![4, 5, 6])?;
        let jobs_of = spec.partition::<Machine, Job>(decision)?;
        let job_count = spec.define(quantity, jobs_of.size())?;
        spec.constraint(constraint, job_count.le(3))?;
        spec.objective_term(term, 1.0, load.sum_all_keys().to_real())?;
        spec.declare_move(move_name, [Writes::all(&jobs_of)])?;
        spec.finish()
    }

    fn duplicates_of(names: Names) -> Vec<DuplicateName> {
        match build(names) {
            Err(SpecError::DuplicateNames { duplicates }) => duplicates,
            other => panic!("名前の重複の誤りにならなかった: {other:?}"),
        }
    }

    fn first_of(kind: DeclKind) -> DeclPosition {
        DeclPosition { kind, position: 0 }
    }

    #[test]
    fn distinct_names_finish() {
        build(distinct_names()).expect("名前は全て違う");
    }

    #[test]
    fn a_name_shared_by_any_two_kinds_is_reported_with_both_declarations() {
        for first in 0..KINDS.len() {
            for second in first + 1..KINDS.len() {
                let mut names = distinct_names();
                names[first] = name!("重複");
                names[second] = name!("重複");

                assert_eq!(
                    duplicates_of(names),
                    [DuplicateName {
                        name: name!("重複"),
                        holders: vec![first_of(KINDS[first]), first_of(KINDS[second])],
                    }],
                    "{} と {}",
                    KINDS[first],
                    KINDS[second]
                );
            }
        }
    }

    #[test]
    fn every_duplicated_name_and_every_holder_is_reported() {
        let mut names = distinct_names();
        for shared in [1, 3, 6] {
            names[shared] = name!("三重");
        }
        for shared in [2, 5] {
            names[shared] = name!("二重");
        }

        assert_eq!(
            duplicates_of(names),
            [
                DuplicateName {
                    name: name!("三重"),
                    holders: vec![
                        first_of(DeclKind::Constant),
                        first_of(DeclKind::Quantity),
                        first_of(DeclKind::Move),
                    ],
                },
                DuplicateName {
                    name: name!("二重"),
                    holders: vec![
                        first_of(DeclKind::Decision),
                        first_of(DeclKind::ObjectiveTerm)
                    ],
                },
            ]
        );
    }

    #[test]
    fn a_name_shared_within_one_kind_is_reported_with_positions() {
        let mut names = distinct_names();
        names[0] = name!("作業");

        assert_eq!(
            duplicates_of(names),
            [DuplicateName {
                name: name!("作業"),
                holders: vec![
                    DeclPosition {
                        kind: DeclKind::KeySpace,
                        position: 0
                    },
                    DeclPosition {
                        kind: DeclKind::KeySpace,
                        position: 1
                    },
                ],
            }]
        );
    }

    #[test]
    fn a_parsed_name_and_a_literal_name_collide() {
        let mut names = distinct_names();
        names[4] = Name::parse("負荷").expect("空でない");

        let duplicates = duplicates_of(names);
        assert_eq!(duplicates.len(), 1);
        assert_eq!(duplicates[0].name.as_str(), "負荷");
    }

    #[test]
    fn the_message_lists_the_name_and_every_holder() {
        let mut names = distinct_names();
        names[4] = name!("機械");
        let message = build(names).expect_err("名前が重複").to_string();

        for part in ["機械", "キー空間", "制約"] {
            assert!(message.contains(part), "{message}");
        }
    }

    #[test]
    fn an_empty_spec_finishes() {
        SpecBuilder::new().finish().expect("宣言が無い");
    }
}
