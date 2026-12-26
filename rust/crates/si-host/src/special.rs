//! Moderator decisions for the standard-round built-in special rules.
//! All wagers reside privately in this host session, never in the audience projection.
use si_engine::{Verdict, special::Rule};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StakeInput {
    pub player: usize,
    pub minimum: i32,
    pub maximum: i32,
    pub value: i32,
    pub can_pass: bool,
    pub hidden: bool,
}

#[derive(Debug)]
enum Setup {
    Ready,
    Auction(Auction),
    Hidden(HiddenStakes),
}

#[derive(Debug)]
struct Auction {
    active: Vec<usize>,
    balances: Vec<i32>,
    turn: usize,
    price: i32,
    value: i32,
    minimum: i32,
    first: bool,
    all_in: bool,
}

impl Auction {
    fn new(face: i32, chooser: usize, balances: Vec<i32>) -> Self {
        let mut others: Vec<_> = (0..balances.len())
            .filter(|&i| i != chooser && balances[i] > face)
            .collect();
        others.sort_by_key(|&i| (balances[i], i));
        let active = std::iter::once(chooser).chain(others).collect();
        Self {
            active,
            balances,
            turn: 0,
            price: face,
            value: face,
            minimum: face,
            first: true,
            all_in: false,
        }
    }

    fn input(&self) -> StakeInput {
        let player = self.active[self.turn];
        StakeInput {
            player,
            minimum: self.minimum,
            maximum: self.balances[player].max(self.minimum),
            value: self.value,
            can_pass: !self.first,
            hidden: false,
        }
    }

    fn set_next_minimum(&mut self) {
        let max = self.balances[self.active[self.turn]];
        self.minimum = if self.all_in {
            max
        } else {
            self.price.saturating_add(100).min(max)
        };
        self.value = self.minimum;
    }

    fn commit(&mut self) -> Option<(usize, i32)> {
        let bidder = self.active[self.turn];
        self.price = self.value;
        self.all_in = self.balances[bidder] == self.price;
        self.active
            .retain(|&i| i == bidder || self.balances[i] > self.price);
        if self.active.len() == 1 {
            return Some((bidder, self.price));
        }
        let position = self
            .active
            .iter()
            .position(|&i| i == bidder)
            .expect("bidder retained");
        self.turn = (position + 1) % self.active.len();
        self.first = false;
        self.set_next_minimum();
        None
    }

    fn pass(&mut self) -> Result<Option<(usize, i32)>, String> {
        if self.first {
            return Err("the chooser must make the initial stake".into());
        }
        self.active.remove(self.turn);
        if self.active.len() == 1 {
            return Ok(Some((self.active[0], self.price)));
        }
        self.turn %= self.active.len();
        self.set_next_minimum();
        Ok(None)
    }
}

#[derive(Debug)]
struct HiddenStakes {
    balances: Vec<i32>,
    wagers: Vec<Option<i32>>,
    turn: usize,
    value: i32,
}

impl HiddenStakes {
    fn new(balances: Vec<i32>) -> Self {
        let wagers = balances
            .iter()
            .map(|&balance| (balance <= 0).then_some(0))
            .collect::<Vec<_>>();
        let turn = wagers
            .iter()
            .position(Option::is_none)
            .unwrap_or(wagers.len());
        Self {
            balances,
            wagers,
            turn,
            value: 0,
        }
    }

    fn input(&self) -> Option<StakeInput> {
        self.balances.get(self.turn).map(|&maximum| StakeInput {
            player: self.turn,
            minimum: 0,
            maximum,
            value: self.value,
            can_pass: true,
            hidden: true,
        })
    }

    fn commit(&mut self) -> Option<Vec<i32>> {
        self.wagers[self.turn] = Some(self.value);
        if let Some(next) = self.wagers.iter().position(Option::is_none) {
            self.turn = next;
            self.value = 0;
            None
        } else {
            Some(
                self.wagers
                    .iter()
                    .map(|wager| wager.expect("all stakes recorded"))
                    .collect(),
            )
        }
    }
}

pub struct SpecialSession {
    rule: Rule,
    face_price: i32,
    common_price: i32,
    recipients: Vec<usize>,
    wagers: Vec<i32>,
    judged: BTreeSet<usize>,
    setup: Setup,
    started: bool,
}

impl SpecialSession {
    pub fn new(rule: Rule, face_price: i32, chooser: usize, balances: Vec<i64>) -> Option<Self> {
        let players = balances.len();
        // SImulator's question prices and wager editor use signed 32-bit amounts.
        let balances = balances
            .into_iter()
            .map(|v| v.clamp(0, i64::from(i32::MAX)) as i32)
            .collect::<Vec<_>>();
        let (recipients, setup, wagers) = match rule {
            Rule::Simple => return None,
            Rule::NoRisk => (vec![chooser], Setup::Ready, vec![]),
            Rule::ForAll { .. } => ((0..players).collect(), Setup::Ready, vec![]),
            Rule::Stake => {
                let auction = Auction::new(face_price, chooser, balances);
                if auction.active.len() == 1 {
                    (vec![chooser], Setup::Ready, vec![])
                } else {
                    (vec![], Setup::Auction(auction), vec![])
                }
            }
            Rule::StakeAll => {
                let hidden = HiddenStakes::new(balances);
                if hidden.input().is_none() {
                    ((0..players).collect(), Setup::Ready, vec![0; players])
                } else {
                    ((0..players).collect(), Setup::Hidden(hidden), vec![])
                }
            }
        };
        Some(Self {
            rule,
            face_price,
            common_price: if rule == Rule::NoRisk {
                face_price * 2
            } else {
                face_price
            },
            recipients,
            wagers,
            judged: BTreeSet::new(),
            setup,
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
        if !matches!(self.setup, Setup::Ready) {
            return Err("finish the stake decisions first".into());
        }
        self.started = true;
        Ok(())
    }

    pub fn title(&self) -> &'static str {
        match self.rule {
            Rule::NoRisk => "No risk",
            Rule::ForAll { .. } => "For all",
            Rule::Stake => "Auction stake",
            Rule::StakeAll => "Hidden stakes",
            Rule::Simple => unreachable!(),
        }
    }

    pub fn setup_text(&self, players: &[String]) -> String {
        match self.rule {
            Rule::NoRisk => format!(
                "{} answers • {} points • No penalty",
                players[self.recipients[0]], self.common_price
            ),
            Rule::ForAll { .. } => format!("All players answer • {} points each", self.face_price),
            Rule::Stake => {
                if let Setup::Auction(auction) = &self.setup {
                    format!(
                        "{} bids • Current stake {}",
                        players[auction.input().player],
                        auction.price
                    )
                } else {
                    format!(
                        "{} answers • Stake {}",
                        players[self.recipients[0]], self.common_price
                    )
                }
            }
            Rule::StakeAll => {
                if matches!(self.setup, Setup::Ready) {
                    "All hidden stakes are ready".into()
                } else {
                    "Players enter private stakes".into()
                }
            }
            Rule::Simple => unreachable!(),
        }
    }

    pub fn display_price(&self) -> i32 {
        self.common_price
    }

    pub fn hidden_stakes(&self) -> bool {
        self.rule == Rule::StakeAll
    }

    pub fn auction_winner(&self) -> Option<usize> {
        if self.rule == Rule::Stake && matches!(self.setup, Setup::Ready) {
            self.recipients.first().copied()
        } else {
            None
        }
    }

    pub fn stake_input(&self) -> Option<StakeInput> {
        match &self.setup {
            Setup::Auction(auction) => Some(auction.input()),
            Setup::Hidden(hidden) => hidden.input(),
            Setup::Ready => None,
        }
    }

    pub fn set_stake_extreme(&mut self, maximum: bool) -> Result<(), String> {
        let input = self.stake_input().ok_or("no stake input is active")?;
        self.set_stake_value(if maximum {
            input.maximum
        } else {
            input.minimum
        })
    }

    pub fn set_stake_value(&mut self, amount: i32) -> Result<(), String> {
        let input = self.stake_input().ok_or("no stake input is active")?;
        if amount < input.minimum
            || amount > input.maximum
            || (!input.hidden && amount != input.maximum && (amount - input.minimum) % 100 != 0)
        {
            return Err("stake is outside the legal range or increment".into());
        }
        match &mut self.setup {
            Setup::Auction(auction) => auction.value = amount,
            Setup::Hidden(hidden) => hidden.value = amount,
            Setup::Ready => unreachable!(),
        }
        Ok(())
    }

    pub fn adjust_stake(&mut self, delta: i32) -> Result<(), String> {
        let input = self.stake_input().ok_or("no stake input is active")?;
        let amount = if input.hidden {
            input
                .value
                .saturating_add(delta)
                .clamp(input.minimum, input.maximum)
        } else if delta > 0 {
            let steps = i64::from(input.value - input.minimum) / 100 + 1;
            (i64::from(input.minimum) + steps * 100).min(i64::from(input.maximum)) as i32
        } else if delta < 0 {
            let diff = input.value - input.minimum;
            input.minimum + ((diff.saturating_sub(1)) / 100) * 100
        } else {
            input.value
        };
        self.set_stake_value(amount)
    }

    pub fn commit_stake(&mut self) -> Result<(), String> {
        match &mut self.setup {
            Setup::Auction(auction) => {
                if let Some((winner, price)) = auction.commit() {
                    self.recipients = vec![winner];
                    self.common_price = price;
                    self.setup = Setup::Ready;
                }
            }
            Setup::Hidden(hidden) => {
                if let Some(wagers) = hidden.commit() {
                    self.wagers = wagers;
                    self.setup = Setup::Ready;
                }
            }
            Setup::Ready => return Err("no stake input is active".into()),
        }
        Ok(())
    }

    pub fn pass_stake(&mut self) -> Result<(), String> {
        match &mut self.setup {
            Setup::Auction(auction) => {
                if let Some((winner, price)) = auction.pass()? {
                    self.recipients = vec![winner];
                    self.common_price = price;
                    self.setup = Setup::Ready;
                }
                Ok(())
            }
            Setup::Hidden(_) => {
                self.set_stake_value(0)?;
                self.commit_stake()
            }
            Setup::Ready => Err("no stake input is active".into()),
        }
    }

    /// Private moderator-only stake. The read-only board never calls this.
    pub fn private_wager(&self, player: usize) -> Option<i32> {
        self.hidden_stakes()
            .then(|| self.wagers.get(player).copied())
            .flatten()
    }

    pub fn can_judge(&self, player: usize) -> bool {
        self.started && self.recipients.contains(&player) && !self.judged.contains(&player)
    }

    pub fn scoring(&self, player: usize) -> Result<(i64, i64), String> {
        if !self.can_judge(player) {
            return Err("player not eligible or already judged".into());
        }
        let price = i64::from(if self.hidden_stakes() {
            self.wagers[player]
        } else {
            self.common_price
        });
        Ok((price, if self.rule == Rule::NoRisk { 0 } else { price }))
    }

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
