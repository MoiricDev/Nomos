use super::*;

#[test]
fn wrong_episode_comparisons_are_paired_on_donor_eligible_dev() {
    let dev = |id: &str, pass| {
        (
            (id.to_owned(), "prose_transfer".to_owned()),
            Unit {
                pass,
                suite: Suite::Dev,
            },
        )
    };
    let units = BTreeMap::from([
        (
            Arm::T1,
            BTreeMap::from([dev("one", true), dev("two", true), dev("three", false)]),
        ),
        (
            Arm::T1WrongEpisode,
            BTreeMap::from([dev("one", true), dev("two", false)]),
        ),
        (
            Arm::T1Zero,
            BTreeMap::from([dev("one", false), dev("two", false), dev("three", true)]),
        ),
    ]);
    let real = paired(&units, Arm::T1, Arm::T1WrongEpisode, Suite::Dev, None, 50);
    let wrong = paired(
        &units,
        Arm::T1WrongEpisode,
        Arm::T1Zero,
        Suite::Dev,
        None,
        50,
    );
    assert_eq!((real.n_paired, wrong.n_paired), (2, 2));
    assert_eq!(
        (real.left_rate, real.right_rate, wrong.right_rate),
        (1.0, 0.5, 0.0)
    );
    assert_eq!(
        (real.wins, real.losses, wrong.wins, wrong.losses),
        (1, 0, 1, 0)
    );
}
