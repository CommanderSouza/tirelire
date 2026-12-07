//! Month totals, card bills, repayments and the CSV files.

use tirelire::budget;
use tirelire::data::{Card, Data, Entry, EntryKind, Fixed};
use tirelire::money::Money;
use tirelire::ym::Ym;

fn m(s: &str) -> Money {
    Money::parse(s).unwrap()
}

fn sample() -> Data {
    let mut d = Data::default();
    d.cards.push(Card { name: "Blue".into(), due: Some(10) });
    d.fixed.push(Fixed {
        card: "Blue".into(),
        name: "Stove".into(),
        amount: m("100"),
        start: Ym::new(2026, 11),
        months: Some(3),
        owed_by: "Ana".into(),
        share: Some(50.0),
    });
    d.fixed.push(Fixed {
        card: "Blue".into(),
        name: "Music".into(),
        amount: m("20"),
        start: Ym::new(2026, 1),
        months: None,
        owed_by: String::new(),
        share: None,
    });
    let mut spend = Entry::new(EntryKind::Spend, "Groceries", Some(m("300")));
    spend.card = "Blue".into();
    let mut lent = Entry::new(EntryKind::Spend, "Shoes", Some(m("80")));
    lent.card = "Blue".into();
    lent.owed_by = "Bruno".into();
    let mut income = Entry::new(EntryKind::Income, "Salary", Some(m("5000")));
    income.paid = true;
    let dec = vec![
        Entry::new(EntryKind::Carry, "Carried over", Some(m("0"))),
        income,
        Entry::new(EntryKind::Bill, "Water", Some(m("100"))),
        Entry::new(EntryKind::OneOff, "Doctor", Some(m("250"))),
        Entry::new(EntryKind::Maybe, "Fans", Some(m("1650"))),
        spend,
        lent,
    ];
    d.months.insert(Ym::new(2026, 12), dec);
    d.months.insert(Ym::new(2027, 1), vec![Entry::new(EntryKind::Carry, "Carried over", None)]);
    d
}

#[test]
fn instalments_cover_only_their_months() {
    let d = sample();
    let stove = &d.fixed[0];
    assert_eq!(stove.instalment(Ym::new(2026, 10)), None);
    assert_eq!(stove.instalment(Ym::new(2027, 1)), Some(3));
    assert_eq!(stove.instalment(Ym::new(2027, 2)), None);
    assert_eq!(stove.last(), Some(Ym::new(2027, 1)));
    assert!(d.fixed[1].active(Ym::new(2030, 5)));
}

#[test]
fn month_totals_count_card_bills_and_repayments() {
    let d = sample();
    let dec = Ym::new(2026, 12);
    let bills = budget::card_bills(&d, dec, &d.months[&dec]);
    assert_eq!((bills[0].fixed, bills[0].spending, bills[0].total), (m("120"), m("380"), m("500")));
    let rep = budget::repayments(&d, dec, &d.months[&dec]);
    let owed: Vec<_> = rep.iter().map(|r| (r.person.as_str(), r.amount)).collect();
    assert_eq!(owed, vec![("Ana", m("50")), ("Bruno", m("80"))]);
    assert_eq!(rep[0].items[0].0, "Stove 2/3");

    let all = budget::all_totals(&d);
    let t = &all[&dec];
    assert_eq!(t.total_in, m("5130"));
    assert_eq!(t.total_out, m("850"));
    assert_eq!(t.free, m("4280"));
    assert_eq!(t.maybe, m("1650"));
    assert_eq!(t.unpaid, m("850"));
    // January carries December's FREE; its card bill is the fixed charges alone.
    let jan = &all[&Ym::new(2027, 1)];
    assert_eq!(jan.carry, m("4280"));
    assert_eq!(jan.total_out, m("120"));
    assert_eq!(jan.repayments, m("50"));
}

#[test]
fn files_round_trip_and_only_changes_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let d = sample();
    let first = d.save(dir.path()).unwrap();
    assert_eq!(first.len(), 7);
    assert_eq!(Data::load(dir.path()).unwrap(), d);
    assert!(d.save(dir.path()).unwrap().is_empty());

    let mut d2 = d.clone();
    d2.months.remove(&Ym::new(2027, 1));
    d2.months.get_mut(&Ym::new(2026, 12)).unwrap()[2].paid = true;
    let touched = d2.save(dir.path()).unwrap();
    assert_eq!(touched.len(), 2);
    assert!(!dir.path().join("months/2027-01.csv").exists());
    assert_eq!(Data::load(dir.path()).unwrap(), d2);
}

#[test]
fn new_month_copies_payslip_and_template() {
    let mut d = Data::default();
    d.payslip[0].amount = Some(tirelire::data::Amount::Fixed(m("5000")));
    d.bills.push(tirelire::data::Bill { name: "Water".into(), amount: m("100"), due: Some(5) });
    let e = budget::new_month(&d, Ym::new(2026, 12));
    let kinds: Vec<_> = e.iter().map(|e| (e.kind, e.name.as_str(), e.amount)).collect();
    let p = budget::payslip(&d, Ym::new(2026, 12));
    assert_eq!(p.advance, m("2000"));
    assert_eq!(
        kinds,
        vec![
            (EntryKind::Carry, "Carried over", None),
            (EntryKind::Income, "Advance", Some(m("2000"))),
            (EntryKind::Income, "Salary", Some(p.rest)),
            (EntryKind::Bill, "Water", Some(m("100"))),
        ]
    );
}
