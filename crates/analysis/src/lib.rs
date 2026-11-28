//! Move labels describe measured loss of expected score, from the mover's side.
use analyzer_chess::Color;
use analyzer_engine::Score;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classification {
    Brilliant,
    Best,
    Excellent,
    Good,
    Book,
    Inaccuracy,
    Mistake,
    Blunder,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Thresholds {
    pub excellent: f64,
    pub good: f64,
    pub inaccuracy: f64,
    pub mistake: f64,
    pub logistic_scale_cp: f64,
}
impl Default for Thresholds {
    fn default() -> Self {
        Self {
            excellent: 0.01,
            good: 0.035,
            inaccuracy: 0.08,
            mistake: 0.18,
            logistic_scale_cp: 220.0,
        }
    }
}
impl Thresholds {
    pub fn valid(&self) -> bool {
        self.excellent.is_finite()
            && self.good.is_finite()
            && self.inaccuracy.is_finite()
            && self.mistake.is_finite()
            && self.logistic_scale_cp.is_finite()
            && 0.0 <= self.excellent
            && self.excellent <= self.good
            && self.good <= self.inaccuracy
            && self.inaccuracy <= self.mistake
            && self.mistake <= 1.0
            && (50.0..=1000.0).contains(&self.logistic_scale_cp)
    }
}
pub struct Evidence {
    pub before: Score,
    pub after: Score,
    pub mover: Color,
    pub played_best: bool,
    pub legal_moves: usize,
    /// Only set by an actual opening database lookup. The application has no book bundled.
    pub verified_book: bool,
    /// Reserved for separately verified sacrifice/tactical evidence. Never inferred from centipawns.
    pub verified_brilliancy: bool,
}
pub struct Assessment {
    pub class: Classification,
    pub expected_loss: f64,
    pub cp_loss: Option<i32>,
    pub explanation: String,
}
pub fn classify(e: &Evidence, t: &Thresholds) -> Option<Assessment> {
    if !t.valid() {
        return None;
    }
    let probability = |s: Score| match s {
        Score::Cp(v) => 1.0 / (1.0 + (-(v as f64) / t.logistic_scale_cp).exp()),
        Score::Outcome(v) => {
            if v > 0 {
                1.0
            } else if v < 0 {
                0.0
            } else {
                0.5
            }
        }
        Score::Mate(v) => {
            if v > 0 {
                1.0
            } else {
                0.0
            }
        }
    };
    let sign = if e.mover == Color::White { 1.0 } else { -1.0 };
    let loss = ((probability(e.before) - probability(e.after)) * sign).max(0.0);
    let cp_loss = match (e.before, e.after) {
        (Score::Cp(a), Score::Cp(b)) => Some(
            if e.mover == Color::White {
                a.saturating_sub(b)
            } else {
                b.saturating_sub(a)
            }
            .max(0),
        ),
        _ => None,
    };
    let lost_forced_mate = match (e.before, e.after) {
        (Score::Mate(a), Score::Mate(b)) => {
            a.signum() != b.signum() && ((a > 0) == (e.mover == Color::White))
        }
        (Score::Mate(a), Score::Outcome(v)) => {
            (a > 0) == (e.mover == Color::White)
                && !((v > 0 && e.mover == Color::White) || (v < 0 && e.mover == Color::Black))
        }
        (Score::Mate(a), _) => (a > 0) == (e.mover == Color::White),
        _ => false,
    };
    let class = if lost_forced_mate {
        Classification::Blunder
    } else if e.verified_book {
        Classification::Book
    } else if e.verified_brilliancy && e.played_best && loss <= t.excellent {
        Classification::Brilliant
    } else if e.legal_moves == 1 || (e.played_best && loss <= t.good) {
        Classification::Best
    } else if loss <= t.excellent {
        Classification::Excellent
    } else if loss <= t.good {
        Classification::Good
    } else if loss <= t.inaccuracy {
        Classification::Inaccuracy
    } else if loss <= t.mistake {
        Classification::Mistake
    } else {
        Classification::Blunder
    };
    Some(Assessment {
        class,
        expected_loss: loss,
        cp_loss,
        explanation: if lost_forced_mate {
            "The search no longer establishes the mover's previously forced mate.".into()
        } else if e.legal_moves == 1 {
            "Only one legal move was available.".into()
        } else {
            format!(
                "Expected-score loss {:.1}% (configurable logistic estimate, not a strategic explanation).",
                loss * 100.0
            )
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn evidence(before: Score, after: Score, mover: Color) -> Evidence {
        Evidence {
            before,
            after,
            mover,
            played_best: false,
            legal_moves: 20,
            verified_book: false,
            verified_brilliancy: false,
        }
    }
    #[test]
    fn black_perspective() {
        let a = classify(
            &evidence(Score::Cp(0), Score::Cp(300), Color::Black),
            &Thresholds::default(),
        )
        .unwrap();
        assert_eq!(a.class, Classification::Blunder);
        assert_eq!(a.cp_loss, Some(300));
    }
    #[test]
    fn context_matters() {
        let t = Thresholds::default();
        let equal = classify(&evidence(Score::Cp(0), Score::Cp(-100), Color::White), &t).unwrap();
        let winning = classify(
            &evidence(Score::Cp(1500), Score::Cp(1400), Color::White),
            &t,
        )
        .unwrap();
        assert!(equal.expected_loss > winning.expected_loss);
        assert_ne!(equal.class, winning.class);
    }
    #[test]
    fn forced_and_best() {
        let mut e = evidence(Score::Cp(20), Score::Cp(20), Color::White);
        e.played_best = true;
        assert_eq!(
            classify(&e, &Thresholds::default()).unwrap().class,
            Classification::Best
        );
    }
    #[test]
    fn mates() {
        let a = classify(
            &evidence(Score::Mate(4), Score::Cp(300), Color::White),
            &Thresholds::default(),
        )
        .unwrap();
        assert_eq!(a.class, Classification::Blunder);
        assert_eq!(a.cp_loss, None);
        let a = classify(
            &evidence(Score::Mate(1), Score::Outcome(1), Color::White),
            &Thresholds::default(),
        )
        .unwrap();
        assert_eq!(a.class, Classification::Excellent);
        assert_eq!(a.expected_loss, 0.0);
    }
    #[test]
    fn no_unproven_brilliancy_or_book() {
        assert_eq!(
            classify(
                &evidence(Score::Cp(20), Score::Cp(50), Color::White),
                &Thresholds::default()
            )
            .unwrap()
            .class,
            Classification::Excellent
        );
        let t = Thresholds {
            mistake: f64::NAN,
            ..Thresholds::default()
        };
        assert!(!t.valid());
    }
}
