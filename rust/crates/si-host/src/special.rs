//! Moderator decisions for the standard-round built-in special rules.
use si_engine::{Verdict, special::Rule};
use std::collections::BTreeSet;

pub struct SpecialSession {
    rule: Rule,
    face_price: i32,
    recipients: Vec<usize>,
    judged: BTreeSet<usize>,
    started: bool,
}

impl SpecialSession {
    pub fn new(rule: Rule, face_price: i32, chooser: usize, players: usize) -> Option<Self> {
        let recipients = match rule {
            Rule::Simple => return None,
            Rule::NoRisk => vec![chooser],
            Rule::ForAll { .. } => (0..players).collect(),
        };
        Some(Self {
            rule,
            face_price,
            recipients,
            judged: BTreeSet::new(),
            started: false,
        })
    }

    pub fn started(&self) -> bool {
        self.started
    }

    pub fn start(&mut self) -> Result<(), String> {
        if self.started {
            return Err("special question already started".into());
        }
        self.started = true;
        Ok(())
    }

    pub fn title(&self) -> &'static str {
        match self.rule {
            Rule::NoRisk => "No risk",
            Rule::ForAll { .. } => "For all",
            Rule::Simple => unreachable!(),
        }
    }

    pub fn setup_text(&self, players: &[String]) -> String {
        match self.rule {
            Rule::NoRisk => format!(
                "{} answers • {} points • No penalty",
                players[self.recipients[0]],
                self.display_price()
            ),
            Rule::ForAll { .. } => format!("All players answer • {} points each", self.face_price),
            Rule::Simple => unreachable!(),
        }
    }

    pub fn display_price(&self) -> i32 {
        if self.rule == Rule::NoRisk {
            self.face_price * 2
        } else {
            self.face_price
        }
    }

    pub fn can_judge(&self, player: usize) -> bool {
        self.started && self.recipients.contains(&player) && !self.judged.contains(&player)
    }

    pub fn scoring(&self, player: usize) -> Result<(i64, i64), String> {
        if !self.can_judge(player) {
            return Err("player not eligible or already judged".into());
        }
        let price = i64::from(self.display_price());
        Ok((price, if self.rule == Rule::NoRisk { 0 } else { price }))
    }

    /// The caller applies the checked score before recording the verdict.
    /// True means the question can reveal now; a host NEXT can also pass
    /// any unresolved participants without a score.
    pub fn record(&mut self, player: usize, verdict: Verdict) -> bool {
        self.judged.insert(player);
        self.recipients.iter().all(|i| self.judged.contains(i))
            || matches!(
                self.rule,
                Rule::ForAll {
                    first_correct: true
                }
            ) && verdict == Verdict::Correct
    }
}
