//! The budget arithmetic: the payslip, each month's totals, card bills and repayments.

use std::collections::BTreeMap;

use crate::data::{Amount, Data, Entry, EntryKind, PayKind};
use crate::money::Money;
use crate::tax;
use crate::ym::Ym;

#[derive(Debug, Clone, PartialEq)]
pub struct PayLine {
    pub name: String,
    pub kind: PayKind,
    pub amount: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Payslip {
    pub lines: Vec<PayLine>,
    pub salary: Money,
    /// Pay subject to INSS and IRRF.
    pub taxable: Money,
    pub gross: Money,
    pub inss: Money,
    pub irrf: Money,
    pub deductions: Money,
    /// Everything received in the month: gross − INSS − IRRF − deductions.
    pub net: Money,
    /// Paid on the 15th.
    pub advance: Money,
    /// Paid at the end of the month: net − advance.
    pub rest: Money,
}

/// Compute the payslip model for month `ym` (which picks the tax tables).
pub fn payslip(data: &Data, ym: Ym) -> Payslip {
    let rows = &data.payslip;
    let salary: Money = rows
        .iter()
        .filter(|r| r.kind == PayKind::Salary)
        .map(|r| r.amount.map(|a| a.of(Money::ZERO)).unwrap_or_default())
        .sum();
    let amount = |a: Option<Amount>| a.map(|a| a.of(salary)).unwrap_or_default();
    let taxable: Money = salary
        + rows.iter().filter(|r| r.kind == PayKind::Earning).map(|r| amount(r.amount)).sum::<Money>();
    let taxfree: Money = rows.iter().filter(|r| r.kind == PayKind::TaxFree).map(|r| amount(r.amount)).sum();
    let inss = tax::inss(taxable, ym);
    let irrf = tax::irrf(taxable, inss, data.settings.dependants, ym);
    let mut deductions = Money::ZERO;
    let mut advance = Money::ZERO;
    let lines = rows
        .iter()
        .map(|r| {
            let value = match r.kind {
                PayKind::Inss => inss,
                PayKind::Irrf => irrf,
                PayKind::Salary => salary,
                _ => amount(r.amount),
            };
            match r.kind {
                PayKind::Deduction => deductions += value,
                PayKind::Advance => advance += value,
                _ => {}
            }
            PayLine { name: r.name.clone(), kind: r.kind, amount: value }
        })
        .collect();
    let gross = taxable + taxfree;
    let net = gross - inss - irrf - deductions;
    Payslip { lines, salary, taxable, gross, inss, irrf, deductions, net, advance, rest: net - advance }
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
    pub income: Money,
    pub repayments: Money,
    /// carry + income + repayments.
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
                data.fixed.iter().filter(|f| f.card == c.name && f.active(ym)).map(|f| f.amount).sum();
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
    let total_in = carry + income + repay;
    let total_out = bills + oneoffs + card_total;
    Totals {
        carry,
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

/// The entries a new month starts with: an automatic carry, the payslip's advance and rest,
/// and the bill template. Amounts are copied, so later payslip changes leave it alone.
pub fn new_month(data: &Data, ym: Ym) -> Vec<Entry> {
    let p = payslip(data, ym);
    let mut out = vec![Entry::new(EntryKind::Carry, "Carried over", None)];
    let mut adv = Entry::new(EntryKind::Income, "Advance", Some(p.advance));
    adv.due = Some(15);
    let mut rest = Entry::new(EntryKind::Income, "Salary", Some(p.rest));
    rest.due = Some(30);
    if p.advance != Money::ZERO {
        out.push(adv);
    }
    out.push(rest);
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
        let card_fixed = data.fixed.iter().filter(|f| f.active(ym)).map(|f| f.amount).sum();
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

