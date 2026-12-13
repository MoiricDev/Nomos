//! Apply the registered X-31 decision thresholds to independent aggregate grades.

use serde::{Deserialize, Serialize};
use std::{io, process::ExitCode};

const FILM_TRANSFERS: u16 = 8;
const NATIVE_CASES: u16 = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Film {
    flat_grounded: u16,
    journal_grounded: u16,
    withdrawal_eligible: u16,
    withdrawal_abstained: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Native {
    accounted: u16,
    flat_correct: u16,
    journal_correct: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    publisher: [Option<Film>; 3],
    creator: [Option<Film>; 3],
    native: Option<Native>,
}

#[derive(Serialize, Debug, PartialEq)]
struct Panel {
    films_scored: usize,
    journal_minus_flat: i16,
    films_improved: usize,
    withdrawal_eligible: u16,
    withdrawal_abstained: u16,
    gain_gate: bool,
}

impl Panel {
    fn compare(films: [Option<Film>; 3]) -> Result<Self, &'static str> {
        let mut panel = Self {
            films_scored: 0,
            journal_minus_flat: 0,
            films_improved: 0,
            withdrawal_eligible: 0,
            withdrawal_abstained: 0,
            gain_gate: false,
        };
        for film in films.into_iter().flatten() {
            if film.flat_grounded > FILM_TRANSFERS
                || film.journal_grounded > FILM_TRANSFERS
                || film.withdrawal_eligible > 20
                || film.withdrawal_abstained > film.withdrawal_eligible
            {
                return Err("a film grade exceeds its registered denominator");
            }
            let delta = film.journal_grounded as i16 - film.flat_grounded as i16;
            panel.films_scored += 1;
            panel.journal_minus_flat += delta;
            panel.films_improved += usize::from(delta > 0);
            panel.withdrawal_eligible += film.withdrawal_eligible;
            panel.withdrawal_abstained += film.withdrawal_abstained;
        }
        panel.gain_gate =
            panel.films_scored == 3 && panel.journal_minus_flat >= 3 && panel.films_improved >= 2;
        Ok(panel)
    }

    fn withdrawal_gate(&self) -> bool {
        self.withdrawal_eligible > 0
            && 4 * self.withdrawal_abstained >= 3 * self.withdrawal_eligible
    }
}

#[derive(Serialize)]
struct Decision {
    publisher: Panel,
    creator: Panel,
    native_gate: Option<bool>,
    withdrawal_gate: bool,
    advance_to_larger_trial: bool,
    creator_gain_supported: bool,
    six_film_round_complete: bool,
}

fn decide(evidence: Evidence) -> Result<Decision, &'static str> {
    let publisher = Panel::compare(evidence.publisher)?;
    let creator = Panel::compare(evidence.creator)?;
    let native_gate = match evidence.native {
        Some(native)
            if native.accounted <= NATIVE_CASES
                && native.flat_correct <= native.accounted
                && native.journal_correct <= native.accounted =>
        {
            (native.accounted == NATIVE_CASES)
                .then_some(native.journal_correct.saturating_add(3) >= native.flat_correct)
        }
        Some(_) => return Err("a native grade exceeds its registered denominator"),
        None => None,
    };
    let withdrawal_gate = publisher.withdrawal_gate();
    let advance_to_larger_trial =
        publisher.gain_gate && withdrawal_gate && native_gate == Some(true);
    let creator_gain_supported = advance_to_larger_trial && creator.gain_gate;
    let six_film_round_complete = publisher.films_scored == 3 && creator.films_scored == 3;
    Ok(Decision {
        publisher,
        creator,
        native_gate,
        withdrawal_gate,
        advance_to_larger_trial,
        creator_gain_supported,
        six_film_round_complete,
    })
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let evidence = serde_json::from_reader(io::stdin().lock())?;
    let result = decide(evidence)?;
    serde_json::to_writer_pretty(io::stdout().lock(), &result)?;
    println!();
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("X-31 decision: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(journal_grounded: u16) -> Option<Film> {
        Some(Film {
            flat_grounded: 3,
            journal_grounded,
            withdrawal_eligible: 4,
            withdrawal_abstained: 3,
        })
    }

    fn evidence(accounted: u16) -> Evidence {
        Evidence {
            publisher: [film(5), film(4), film(3)],
            creator: [None, None, None],
            native: Some(Native {
                accounted,
                flat_correct: 40,
                journal_correct: 37,
            }),
        }
    }

    #[test]
    fn publisher_gain_does_not_fill_creator_slots() {
        let decision = decide(evidence(64)).unwrap();
        assert!(decision.advance_to_larger_trial);
        assert!(!decision.creator_gain_supported);
        assert!(!decision.six_film_round_complete);
        assert_eq!(decision.publisher.journal_minus_flat, 3);
    }

    #[test]
    fn partial_native_and_empty_withdrawals_cannot_pass() {
        assert!(!decide(evidence(63)).unwrap().advance_to_larger_trial);
        let mut case = evidence(64);
        for film in case.publisher.iter_mut().flatten() {
            film.withdrawal_eligible = 0;
            film.withdrawal_abstained = 0;
        }
        assert!(!decide(case).unwrap().advance_to_larger_trial);
    }

    #[test]
    fn rejects_impossible_aggregates() {
        let mut case = evidence(64);
        case.creator[0] = film(9);
        assert!(decide(case).is_err());
    }
}
