//! The budget arithmetic: the payslip, each month's totals, card bills and repayments.

use std::collections::BTreeMap;

use crate::data::{Data, Entry, EntryKind, PayRow};
use crate::payroll::{self, MonthPay};
use crate::money::Money;
use crate::ym::Ym;

/// The payslip rows a month uses: its own copy, or the current payslip for a month that has
/// none (planned months, or files written before copies existed).
pub fn pay_rows(data: &Data, ym: Ym) -> &[PayRow] {
    data.pays.get(&ym).map(Vec::as_slice).unwrap_or(&data.payslip)
}

/// The payroll of month `ym`, with its vacations and bonuses.
pub fn month_pay(data: &Data, ym: Ym) -> MonthPay {
    let bonuses: Vec<(String, Money)> = data
        .months
        .get(&ym)
        .into_iter()
        .flatten()
        .filter(|e| e.kind == EntryKind::Bonus)
        .map(|e| (e.name.clone(), e.amount.unwrap_or_default()))
        .collect();
    payroll::month_pay(pay_rows(data, ym), data.settings.dependants, ym, &data.vacations, &bonuses)
}

/// A payroll payment shown in a month: the advance, the end-of-month salary, vacation pay and
/// the 13º. Bonuses are entries of their own.
#[derive(Debug, Clone, PartialEq)]
pub struct PayLine {
    pub label: String,
    pub amount: Money,
    pub due: Option<u8>,
    pub received: bool,
}

pub fn pay_lines(data: &Data, ym: Ym, pay: &MonthPay) -> Vec<PayLine> {
    let entries = data.months.get(&ym).map(Vec::as_slice).unwrap_or(&[]);
    let received = |label: &str| entries.iter().any(|e| e.kind == EntryKind::Received && e.name == label && e.paid);
    let mut out = Vec::new();
    let mut push = |label: String, amount: Money, due: Option<u8>| {
        if amount != Money::ZERO {
            out.push(PayLine { received: received(&label), label, amount, due });
        }
    };
    for r in &pay.receipts {
        push(format!("Vacation pay ({} days from {})", r.days, r.start.short()), r.net, Some(r.start.plus_days(-2).day as u8));
        push("13º 1st part".into(), r.advance13, Some(r.start.plus_days(-2).day as u8));
    }
    push("Advance".into(), pay.advance, Some(15));
    if let Some(m) = pay.thirteenth_first {
        push("13º 1st part".into(), m, Some(30));
    }
    if let Some(t) = pay.thirteenth_second {
        push("13º 2nd part".into(), t.second, Some(20));
    }
    push("Salary".into(), pay.end, Some(30));
    out
}

/// A line of a month's view: stored entries, plus card bills and repayments, which are
/// computed from the cards.
#[derive(Debug, Clone, PartialEq)]
pub struct CardBill {
    pub card: String,
    pub fixed: Money,
    pub spending: Money,
    pub total: Money,
    pub due: Option<u8>,
    pub paid: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Repayment {
    pub person: String,
    pub amount: Money,
    pub received: bool,
    /// What the repayment is for, for the details pane.
    pub items: Vec<(String, Money)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Totals {
    pub carry: Money,
    /// Payroll: advance, salary, bonuses, vacation pay, 13º.
    pub pay: Money,
    /// Other income lines.
    pub income: Money,
    pub repayments: Money,
    /// carry + pay + income + repayments.
    pub total_in: Money,
    pub bills: Money,
    pub oneoffs: Money,
    pub cards: Money,
    /// bills + one-offs + card bills.
    pub total_out: Money,
    pub free: Money,
    pub maybe: Money,
    /// Still to pay this month: unpaid bills, one-offs and card bills.
    pub unpaid: Money,
}

/// Card bills for `ym`: each card's fixed charges that cover the month plus the month's own
/// spending on it.
pub fn card_bills(data: &Data, ym: Ym, entries: &[Entry]) -> Vec<CardBill> {
    data.cards
        .iter()
        .map(|c| {
            let fixed: Money =
                data.fixed.iter().filter(|f| f.card == c.name && !f.prepaid && f.active(ym)).map(|f| f.amount).sum();
            let spending: Money = entries
                .iter()
                .filter(|e| e.kind == EntryKind::Spend && e.card == c.name)
                .map(|e| e.amount.unwrap_or_default())
                .sum();
            let paid = entries.iter().any(|e| e.kind == EntryKind::CardBill && e.name == c.name && e.paid);
            CardBill { card: c.name.clone(), fixed, spending, total: fixed + spending, due: c.due, paid }
        })
        .collect()
}

fn share_of(amount: Money, share: Option<f64>) -> Money {
    amount.times_round(share.unwrap_or(100.0) / 100.0)
}

/// What people owe back in `ym`, for card charges they made on his card.
pub fn repayments(data: &Data, ym: Ym, entries: &[Entry]) -> Vec<Repayment> {
    let mut by: BTreeMap<String, Vec<(String, Money)>> = BTreeMap::new();
    for f in data.fixed.iter().filter(|f| !f.owed_by.is_empty()) {
        if let Some(n) = f.instalment(ym) {
            let label = match f.months {
                Some(total) => format!("{} {n}/{total}", f.name),
                None => f.name.clone(),
            };
            by.entry(f.owed_by.clone()).or_default().push((label, share_of(f.amount, f.share)));
        }
    }
    for e in entries.iter().filter(|e| e.kind == EntryKind::Spend && !e.owed_by.is_empty()) {
        by.entry(e.owed_by.clone())
            .or_default()
            .push((e.name.clone(), share_of(e.amount.unwrap_or_default(), e.share)));
    }
    by.into_iter()
        .map(|(person, items)| {
            let received = entries.iter().any(|e| e.kind == EntryKind::Repay && e.name == person && e.paid);
            Repayment { amount: items.iter().map(|i| i.1).sum(), person, received, items }
        })
        .collect()
}

/// Totals for every created month, in order. A carry without an amount takes the previous
/// month's FREE (0 for the first month).
pub fn all_totals(data: &Data) -> BTreeMap<Ym, Totals> {
    let mut out = BTreeMap::new();
    let mut prev: Option<(Ym, Money)> = None;
    for (&ym, entries) in &data.months {
        let carried = match prev {
            Some((p, free)) if p.next() == ym => free,
            _ => Money::ZERO,
        };
        let t = totals(data, ym, entries, carried);
        prev = Some((ym, t.free));
        out.insert(ym, t);
    }
    out
}

pub fn totals(data: &Data, ym: Ym, entries: &[Entry], carried: Money) -> Totals {
    let pay = {
        let bonuses: Vec<(String, Money)> =
            entries.iter().filter(|e| e.kind == EntryKind::Bonus).map(|e| (e.name.clone(), e.amount.unwrap_or_default())).collect();
        payroll::month_pay(pay_rows(data, ym), data.settings.dependants, ym, &data.vacations, &bonuses).total()
    };
    let sum = |k: EntryKind| -> Money {
        entries.iter().filter(|e| e.kind == k).map(|e| e.amount.unwrap_or_default()).sum()
    };
    let unpaid_of = |k: EntryKind| -> Money {
        entries.iter().filter(|e| e.kind == k && !e.paid).map(|e| e.amount.unwrap_or_default()).sum()
    };
    let carry = entries
        .iter()
        .find(|e| e.kind == EntryKind::Carry)
        .map(|e| e.amount.unwrap_or(carried))
        .unwrap_or(Money::ZERO);
    let cards = card_bills(data, ym, entries);
    let card_total: Money = cards.iter().map(|c| c.total).sum();
    let card_unpaid: Money = cards.iter().filter(|c| !c.paid).map(|c| c.total).sum();
    let repay: Money = repayments(data, ym, entries).iter().map(|r| r.amount).sum();
    let income = sum(EntryKind::Income);
    let bills = sum(EntryKind::Bill);
    let oneoffs = sum(EntryKind::OneOff);
    let total_in = carry + pay + income + repay;
    let total_out = bills + oneoffs + card_total;
    Totals {
        carry,
        pay,
        income,
        repayments: repay,
        total_in,
        bills,
        oneoffs,
        cards: card_total,
        total_out,
        free: total_in - total_out,
        maybe: sum(EntryKind::Maybe),
        unpaid: unpaid_of(EntryKind::Bill) + unpaid_of(EntryKind::OneOff) + card_unpaid,
    }
}

/// The entries a new month starts with: an automatic carry and the bill template. Amounts
/// are copied, so later template changes leave the month alone. The payslip is copied too
/// (see `Data::pays`); the payroll lines are computed from that copy.
pub fn new_month(data: &Data, _ym: Ym) -> Vec<Entry> {
    let mut out = vec![Entry::new(EntryKind::Carry, "Carried over", None)];
    for b in &data.bills {
        let mut e = Entry::new(EntryKind::Bill, &b.name, Some(b.amount));
        e.due = b.due;
        out.push(e);
    }
    out
}

/// One row of the overview: a created month, or a plan for a month not created yet (built
/// as `new_month` would build it).
#[derive(Debug, Clone, PartialEq)]
pub struct OverviewRow {
    pub ym: Ym,
    pub planned: bool,
    pub totals: Totals,
    /// Fixed card charges in the month (all cards).
    pub card_fixed: Money,
    /// Instalment plans whose last instalment falls in this month.
    pub ending: Vec<String>,
}

pub fn overview(data: &Data, from: Ym, count: usize) -> Vec<OverviewRow> {
    let created = all_totals(data);
    let mut out = Vec::with_capacity(count);
    let mut prev_free: Option<Money> = created.get(&from.prev()).map(|t| t.free);
    for i in 0..count as i64 {
        let ym = from.plus(i);
        let (planned, totals) = match (data.months.get(&ym), created.get(&ym)) {
            (Some(_), Some(t)) => (false, t.clone()),
            _ => {
                let entries = new_month(data, ym);
                (true, totals(data, ym, &entries, prev_free.unwrap_or(Money::ZERO)))
            }
        };
        prev_free = Some(totals.free);
        let card_fixed = data.fixed.iter().filter(|f| !f.prepaid && f.active(ym)).map(|f| f.amount).sum();
        let ending = data
            .fixed
            .iter()
            .filter(|f| f.last() == Some(ym))
            .map(|f| format!("{} ({})", f.name, f.card))
            .collect();
        out.push(OverviewRow { ym, planned, totals, card_fixed, ending });
    }
    out
}

