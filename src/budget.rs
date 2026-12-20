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

/// What a closed month saved: `Some` (maybe zero) when its `close` line exists.
pub fn saved(entries: &[Entry]) -> Option<Money> {
    entries.iter().find(|e| e.kind == EntryKind::Close).map(|e| e.amount.unwrap_or_default())
}

pub fn is_closed(data: &Data, ym: Ym) -> bool {
    data.months.get(&ym).is_some_and(|es| saved(es).is_some())
}

/// The frozen lines of one sort (`payroll`, `bonus`, `cardbill`, `repay`, `carry`).
fn frozen<'a>(entries: &'a [Entry], of: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
    entries.iter().filter(move |e| e.kind == EntryKind::Frozen && e.of == of)
}

pub fn pay_lines(data: &Data, ym: Ym, pay: &MonthPay) -> Vec<PayLine> {
    let entries = data.months.get(&ym).map(Vec::as_slice).unwrap_or(&[]);
    if saved(entries).is_some() {
        return frozen(entries, "payroll")
            .map(|e| PayLine { label: e.name.clone(), amount: e.amount.unwrap_or_default(), due: e.due, received: e.paid })
            .collect();
    }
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
    /// Closed months: what went to savings.
    pub saved: Option<Money>,
}

impl Totals {
    /// What the next month's automatic carry takes: FREE less what was saved.
    pub fn left(&self) -> Money {
        self.free - self.saved.unwrap_or_default()
    }
}

/// The net of each bonus line of month `ym`, in the order of its `bonus` lines.
pub fn bonus_nets(data: &Data, ym: Ym) -> Vec<Money> {
    let entries = data.months.get(&ym).map(Vec::as_slice).unwrap_or(&[]);
    if saved(entries).is_some() {
        return frozen(entries, "bonus").map(|e| e.amount.unwrap_or_default()).collect();
    }
    month_pay(data, ym).bonuses.iter().map(|b| b.net).collect()
}

/// Card bills for `ym`: each card's fixed charges that cover the month plus the month's own
/// spending on it. A closed month keeps the totals it had when it was closed.
pub fn card_bills(data: &Data, ym: Ym, entries: &[Entry]) -> Vec<CardBill> {
    let spending_of = |card: &str| -> Money {
        entries.iter().filter(|e| e.kind == EntryKind::Spend && e.card == card).map(|e| e.amount.unwrap_or_default()).sum()
    };
    if saved(entries).is_some() {
        return frozen(entries, "cardbill")
            .map(|e| {
                let total = e.amount.unwrap_or_default();
                let spending = spending_of(&e.name);
                CardBill { card: e.name.clone(), fixed: total - spending, spending, total, due: e.due, paid: e.paid }
            })
            .collect();
    }
    data.cards
        .iter()
        .map(|c| {
            let fixed: Money =
                data.fixed.iter().filter(|f| f.card == c.name && !f.prepaid && f.active(ym)).map(|f| f.amount).sum();
            let spending = spending_of(&c.name);
            let paid = entries.iter().any(|e| e.kind == EntryKind::CardBill && e.name == c.name && e.paid);
            CardBill { card: c.name.clone(), fixed, spending, total: fixed + spending, due: c.due, paid }
        })
        .collect()
}

fn share_of(amount: Money, share: Option<f64>) -> Money {
    amount.times_round(share.unwrap_or(100.0) / 100.0)
}

/// What people owe back in `ym`, for card charges they made on his card. A closed month keeps
/// the amounts it had when it was closed.
pub fn repayments(data: &Data, ym: Ym, entries: &[Entry]) -> Vec<Repayment> {
    let live = live_repayments(data, ym, entries);
    if saved(entries).is_none() {
        return live;
    }
    frozen(entries, "repay")
        .map(|e| Repayment {
            person: e.name.clone(),
            amount: e.amount.unwrap_or_default(),
            received: e.paid,
            items: live.iter().find(|r| r.person == e.name).map(|r| r.items.clone()).unwrap_or_default(),
        })
        .collect()
}

fn live_repayments(data: &Data, ym: Ym, entries: &[Entry]) -> Vec<Repayment> {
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
/// month's FREE, less what it saved when closed (0 for the first month).
pub fn all_totals(data: &Data) -> BTreeMap<Ym, Totals> {
    let mut out = BTreeMap::new();
    let mut prev: Option<(Ym, Money)> = None;
    for (&ym, entries) in &data.months {
        let carried = match prev {
            Some((p, free)) if p.next() == ym => free,
            _ => Money::ZERO,
        };
        let t = totals(data, ym, entries, carried);
        prev = Some((ym, t.left()));
        out.insert(ym, t);
    }
    out
}

pub fn totals(data: &Data, ym: Ym, entries: &[Entry], carried: Money) -> Totals {
    let saved = saved(entries);
    let frozen_sum = |of: &str| -> Money { frozen(entries, of).map(|e| e.amount.unwrap_or_default()).sum() };
    let pay = if saved.is_some() {
        frozen_sum("payroll") + frozen_sum("bonus")
    } else {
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
    let carry = if saved.is_some() {
        frozen_sum("carry")
    } else {
        entries.iter().find(|e| e.kind == EntryKind::Carry).map(|e| e.amount.unwrap_or(carried)).unwrap_or(Money::ZERO)
    };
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
        saved,
    }
}

/// Close month `ym`: write down its computed lines (payroll, bonus nets, card bills,
/// repayments, the carry) so later rule changes leave it alone, and put `saved` into savings.
pub fn close(data: &mut Data, ym: Ym, saved: Money) {
    if is_closed(data, ym) || !data.months.contains_key(&ym) {
        return;
    }
    let t = all_totals(data).remove(&ym).unwrap_or_default();
    let entries = data.months[&ym].clone();
    let pay = month_pay(data, ym);
    let line = |of: &str, name: &str, amount: Money, due: Option<u8>, paid: bool| {
        let mut e = Entry::new(EntryKind::Frozen, name, Some(amount));
        e.of = of.into();
        e.due = due;
        e.paid = paid;
        e
    };
    let mut add = vec![line("carry", "Carried over", t.carry, None, false)];
    for l in pay_lines(data, ym, &pay) {
        add.push(line("payroll", &l.label, l.amount, l.due, l.received));
    }
    let bonus_paid: Vec<bool> = entries.iter().filter(|e| e.kind == EntryKind::Bonus).map(|e| e.paid).collect();
    for (i, b) in pay.bonuses.iter().enumerate() {
        add.push(line("bonus", &b.name, b.net, Some(30), bonus_paid.get(i).copied().unwrap_or(false)));
    }
    for c in card_bills(data, ym, &entries).into_iter().filter(|c| c.total != Money::ZERO) {
        add.push(line("cardbill", &c.card, c.total, c.due, c.paid));
    }
    for r in repayments(data, ym, &entries) {
        add.push(line("repay", &r.person, r.amount, None, r.received));
    }
    add.push(Entry::new(EntryKind::Close, "Closed", Some(saved)));
    data.months.get_mut(&ym).expect("checked").extend(add);
}

/// Reopen a closed month: its figures follow the rules again and its savings go back.
pub fn reopen(data: &mut Data, ym: Ym) {
    if let Some(es) = data.months.get_mut(&ym) {
        es.retain(|e| !matches!(e.kind, EntryKind::Close | EntryKind::Frozen));
    }
}

/// What deleting a card changes, computed from the data by doing it on a copy.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CardRemoval {
    /// Fixed charges deleted (they also stop in future months).
    pub charges: usize,
    /// Open months that lose a card bill, with the instalments and spend lines in them.
    pub instalments: usize,
    pub spend_lines: usize,
    /// The bill amounts that disappear from the open months, summed.
    pub bills: Money,
    /// Repayments that disappear from the open months, per person.
    pub repayments: Vec<(String, Money)>,
    /// Closed months that still show this card in their frozen figures.
    pub closed: usize,
    /// What those closed months keep: the card's bills, and repayments by spend lines of the card.
    pub closed_bills: Money,
    pub closed_repayments: Vec<(String, Money)>,
}

/// The consequences of deleting card `name`: see `remove_card`.
pub fn card_removal(data: &Data, name: &str) -> CardRemoval {
    let mut after = data.clone();
    remove_card(&mut after, name);
    let mut out = CardRemoval { charges: data.fixed.iter().filter(|f| f.card == name).count(), ..Default::default() };
    let mut gone: BTreeMap<String, Money> = BTreeMap::new();
    let mut kept: BTreeMap<String, Money> = BTreeMap::new();
    for (&ym, entries) in &data.months {
        let spend: Vec<&Entry> = entries.iter().filter(|e| e.kind == EntryKind::Spend && e.card == name).collect();
        let before_rep = repayments(data, ym, entries);
        if saved(entries).is_some() {
            let bill = card_bills(data, ym, entries).into_iter().find(|c| c.card == name);
            if bill.is_some() || !spend.is_empty() {
                out.closed += 1;
            }
            out.closed_bills += bill.map(|c| c.total).unwrap_or_default();
            // A closed month keeps its frozen repayments; only those from this card's lines are named.
            for e in spend.iter().filter(|e| !e.owed_by.is_empty()) {
                *kept.entry(e.owed_by.clone()).or_default() += share_of(e.amount.unwrap_or_default(), e.share);
            }
            for f in data.fixed.iter().filter(|f| f.card == name && !f.owed_by.is_empty()) {
                if f.instalment(ym).is_some() {
                    *kept.entry(f.owed_by.clone()).or_default() += share_of(f.amount, f.share);
                }
            }
            continue;
        }
        let after_entries = &after.months[&ym];
        let bill_of = |d: &Data, es: &[Entry]| card_bills(d, ym, es).into_iter().find(|c| c.card == name);
        let bill = bill_of(data, entries);
        out.bills += bill.as_ref().map(|c| c.total).unwrap_or_default();
        out.instalments += data.fixed.iter().filter(|f| f.card == name && !f.prepaid && f.active(ym)).count();
        out.spend_lines += spend.len();
        let after_rep = repayments(&after, ym, after_entries);
        for r in before_rep {
            let left = after_rep.iter().find(|a| a.person == r.person).map(|a| a.amount).unwrap_or_default();
            if r.amount != left {
                *gone.entry(r.person).or_default() += r.amount - left;
            }
        }
    }
    out.repayments = gone.into_iter().collect();
    out.closed_repayments = kept.into_iter().filter(|(_, m)| *m != Money::ZERO).collect();
    out
}

/// Delete card `name` with everything of it in the open months: its fixed charges, its
/// `spend` lines and its `cardbill` mark, so no bill and no repayment of it is left. Closed
/// months are not changed (they keep their frozen figures and their lines).
pub fn remove_card(data: &mut Data, name: &str) {
    data.cards.retain(|c| c.name != name);
    data.fixed.retain(|f| f.card != name);
    for entries in data.months.values_mut() {
        if saved(entries).is_none() {
            entries.retain(|e| !(matches!(e.kind, EntryKind::Spend) && e.card == name || e.kind == EntryKind::CardBill && e.name == name));
        }
    }
}

/// Savings: what closed months saved plus the movements made by hand.
pub fn savings_balance(data: &Data) -> Money {
    let closes: Money = data.months.values().filter_map(|es| saved(es)).sum();
    closes + data.savings.iter().map(|s| s.amount).sum::<Money>()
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
    let mut prev_free: Option<Money> = created.get(&from.prev()).map(Totals::left);
    for i in 0..count as i64 {
        let ym = from.plus(i);
        let (planned, totals) = match (data.months.get(&ym), created.get(&ym)) {
            (Some(_), Some(t)) => (false, t.clone()),
            _ => {
                let entries = new_month(data, ym);
                (true, totals(data, ym, &entries, prev_free.unwrap_or(Money::ZERO)))
            }
        };
        prev_free = Some(totals.left());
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

