//! The edit overlay: a short list of labelled fields. Up/Down move, typing edits, Left/Right
//! cycle a choice, Enter saves, Esc cancels.

use crate::money::Money;
use crate::ym::Ym;

#[derive(Debug, Clone, PartialEq)]
pub enum FieldKind {
    Text,
    /// An amount; `optional` allows it empty.
    Money { optional: bool },
    /// A day of the month, optional.
    Day,
    /// A count above zero, optional.
    Count,
    /// A whole number, zero included, optional.
    Number,
    /// A percentage, optional.
    Percent,
    /// `YYYY-MM`.
    Month,
    /// `YYYY-MM-DD`.
    Date,
    /// An amount or a percentage of the salary (`5%`).
    AmountOrPercent,
    Choice(Vec<&'static str>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub label: &'static str,
    pub value: String,
    pub kind: FieldKind,
}

impl Field {
    pub fn new(label: &'static str, kind: FieldKind, value: impl Into<String>) -> Field {
        Field { label, value: value.into(), kind }
    }

    pub fn choice(&self) -> usize {
        match &self.kind {
            FieldKind::Choice(opts) => opts.iter().position(|o| *o == self.value).unwrap_or(0),
            _ => 0,
        }
    }

    fn cycle(&mut self, step: i32) {
        if let FieldKind::Choice(opts) = &self.kind {
            let n = opts.len() as i32;
            let i = (self.choice() as i32 + step).rem_euclid(n);
            self.value = opts[i as usize].to_string();
        }
    }

    /// Why the value is not acceptable, if it is not.
    pub fn problem(&self) -> Option<String> {
        let v = self.value.trim();
        let bad = match &self.kind {
            FieldKind::Text | FieldKind::Choice(_) => false,
            FieldKind::Money { optional } => {
                if v.is_empty() { !optional } else { Money::parse(v).is_none() }
            }
            FieldKind::Day => !v.is_empty() && !v.parse::<u8>().is_ok_and(|d| (1..=31).contains(&d)),
            FieldKind::Count => !v.is_empty() && !v.parse::<u32>().is_ok_and(|n| n > 0),
            FieldKind::Number => !v.is_empty() && v.parse::<u32>().is_err(),
            FieldKind::Percent => {
                !v.is_empty() && !v.trim_end_matches('%').replace(',', ".").parse::<f64>().is_ok_and(|p| (0.0..=100.0).contains(&p))
            }
            FieldKind::Month => Ym::parse(v).is_none(),
            FieldKind::Date => crate::date::Date::parse(v).is_none(),
            FieldKind::AmountOrPercent => !v.is_empty() && crate::data::Amount::parse(v).is_none(),
        };
        bad.then(|| format!("{}: check the value", self.label))
    }

    pub fn hint(&self) -> &'static str {
        match &self.kind {
            FieldKind::Text => "",
            FieldKind::Money { optional: true } => "amount, or empty",
            FieldKind::Money { optional: false } => "amount",
            FieldKind::Day => "day 1-31, or empty",
            FieldKind::Count => "number, or empty",
            FieldKind::Number => "number (0 or more)",
            FieldKind::Percent => "percent, empty = 100",
            FieldKind::Month => "YYYY-MM",
            FieldKind::Date => "YYYY-MM-DD",
            FieldKind::AmountOrPercent => "amount or 5%",
            FieldKind::Choice(_) => "←/→ to change",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Form<S> {
    pub title: String,
    pub fields: Vec<Field>,
    pub focus: usize,
    pub error: Option<String>,
    pub submit: S,
}

pub enum FormKey {
    Up,
    Down,
    Left,
    Right,
    Char(char),
    Backspace,
    Clear,
}

impl<S> Form<S> {
    pub fn new(title: impl Into<String>, fields: Vec<Field>, submit: S) -> Form<S> {
        Form { title: title.into(), fields, focus: 0, error: None, submit }
    }

    pub fn key(&mut self, k: FormKey) {
        let n = self.fields.len();
        let f = &mut self.fields[self.focus];
        match k {
            FormKey::Up => self.focus = (self.focus + n - 1) % n,
            FormKey::Down => self.focus = (self.focus + 1) % n,
            FormKey::Left => f.cycle(-1),
            FormKey::Right => f.cycle(1),
            FormKey::Char(c) => match f.kind {
                FieldKind::Choice(_) => {
                    if c == ' ' {
                        f.cycle(1)
                    }
                }
                _ => f.value.push(c),
            },
            FormKey::Backspace => {
                if !matches!(f.kind, FieldKind::Choice(_)) {
                    f.value.pop();
                }
            }
            FormKey::Clear => {
                if !matches!(f.kind, FieldKind::Choice(_)) {
                    f.value.clear();
                }
            }
        }
        self.error = None;
    }

    /// The first problem, which also focuses its field.
    pub fn validate(&mut self) -> bool {
        for (i, f) in self.fields.iter().enumerate() {
            if let Some(p) = f.problem() {
                self.focus = i;
                self.error = Some(p);
                return false;
            }
        }
        true
    }

    pub fn get(&self, label: &str) -> &str {
        self.fields.iter().find(|f| f.label == label).map(|f| f.value.trim()).unwrap_or("")
    }
}
