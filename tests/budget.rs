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
        prepaid: false,
    });
    d.fixed.push(Fixed {
        card: "Blue".into(),
        name: "Music".into(),
        amount: m("20"),
        start: Ym::new(2026, 1),
        months: None,
        owed_by: String::new(),
        share: None,
        prepaid: false,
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
    // No payslip set: payroll is zero, so In is the income line plus repayments.
    assert_eq!(t.pay, Money::ZERO);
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
fn prepaid_charges_leave_the_bill_but_keep_the_repayment() {
    let mut d = sample();
    d.fixed[0].prepaid = true;
    let dec = Ym::new(2026, 12);
    let bills = budget::card_bills(&d, dec, &d.months[&dec]);
    assert_eq!(bills[0].fixed, m("20"));
    let rep = budget::repayments(&d, dec, &d.months[&dec]);
    assert_eq!((rep[0].person.as_str(), rep[0].amount), ("Ana", m("50")));
}

#[test]
fn files_round_trip_and_only_changes_are_written() {
    let dir = tempfile::tempdir().unwrap();
    let d = sample();
    let first = d.save(dir.path()).unwrap();
    assert_eq!(first.len(), 9);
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
fn new_month_copies_the_template_and_payroll_is_computed() {
    let mut d = Data::default();
    d.payslip[0].amount = Some(tirelire::data::Amount::Fixed(m("5000")));
    d.bills.push(tirelire::data::Bill { name: "Water".into(), amount: m("100"), due: Some(5) });
    let ym = Ym::new(2026, 10);
    let e = budget::new_month(&d, ym);
    let kinds: Vec<_> = e.iter().map(|e| (e.kind, e.name.as_str(), e.amount)).collect();
    assert_eq!(kinds, vec![(EntryKind::Carry, "Carried over", None), (EntryKind::Bill, "Water", Some(m("100")))]);
    d.months.insert(ym, e);
    let pay = budget::month_pay(&d, ym);
    let lines: Vec<_> = budget::pay_lines(&d, ym, &pay).into_iter().map(|l| (l.label, l.amount)).collect();
    assert_eq!(lines, vec![("Advance".to_string(), m("2000")), ("Salary".to_string(), pay.end)]);
    let t = &budget::all_totals(&d)[&ym];
    assert_eq!(t.pay, m("2000") + pay.end);
    assert_eq!(t.free, t.pay - m("100"));
}

#[test]
fn a_closed_month_keeps_its_figures_and_saves_part_of_free() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = sample();
    let dec = Ym::new(2026, 12);
    let jan = Ym::new(2027, 1);
    let before = budget::all_totals(&d);
    budget::close(&mut d, dec, m("1000"));
    let all = budget::all_totals(&d);
    assert_eq!(all[&dec].free, before[&dec].free);
    assert_eq!(all[&dec].saved, Some(m("1000")));
    assert_eq!(all[&jan].carry, before[&dec].free - m("1000"));
    assert_eq!(budget::savings_balance(&d), m("1000"));

    // Later rule changes leave the closed month alone, after a round trip through the files.
    d.save(dir.path()).unwrap();
    let mut d = Data::load(dir.path()).unwrap();
    d.fixed[0].amount += m("500");
    d.payslip[0].amount = Some(tirelire::data::Amount::Fixed(m("1")));
    d.pays.clear();
    let after = budget::all_totals(&d);
    assert_eq!(after[&dec].free, before[&dec].free);
    assert_eq!(after[&dec].total_in, before[&dec].total_in);

    // Reopening brings the live figures and the full carry back.
    budget::reopen(&mut d, dec);
    let open = budget::all_totals(&d);
    assert_eq!(open[&dec].saved, None);
    assert_ne!(open[&dec].free, before[&dec].free);
    assert_eq!(open[&jan].carry, open[&dec].free);
    assert_eq!(budget::savings_balance(&d), Money::ZERO);
}

#[test]
fn saving_leaves_no_temporary_files_and_ignores_odd_month_names() {
    let dir = tempfile::tempdir().unwrap();
    let d = sample();
    d.save(dir.path()).unwrap();
    // A stray file whose name is not a canonical month is neither read nor removed.
    std::fs::write(dir.path().join("months/2026-7.csv"), "kind,name,amount\nincome,Stray,1.00\n").unwrap();
    let back = Data::load(dir.path()).unwrap();
    assert_eq!(back, d);
    back.save(dir.path()).unwrap();
    assert!(dir.path().join("months/2026-7.csv").exists());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .chain(std::fs::read_dir(dir.path().join("months")).unwrap())
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn deleting_a_card_removes_its_open_months_and_explains_it() {
    let mut d = sample();
    // Freeze January 2027 so it keeps its figures.
    let jan = Ym::new(2027, 1);
    let mut spend = Entry::new(EntryKind::Spend, "Old", Some(m("40")));
    spend.card = "Blue".into();
    spend.owed_by = "Bruno".into();
    d.months.get_mut(&jan).unwrap().push(spend);
    budget::close(&mut d, jan, m("0"));
    let closed_before = d.months[&jan].clone();
    let dec = Ym::new(2026, 12);
    let totals = budget::all_totals(&d);

    let r = budget::card_removal(&d, "Blue");
    assert_eq!(r.charges, 2);
    assert_eq!(r.spend_lines, 2);
    assert_eq!(r.instalments, 2); // Stove and Music in December
    assert_eq!(r.bills, m("500")); // 100 + 20 + 300 + 80
    // Ana's share of the Stove (50) and Bruno's Shoes (80) leave the open December.
    assert_eq!(r.repayments, vec![("Ana".to_string(), m("50")), ("Bruno".to_string(), m("80"))]);
    assert_eq!(r.closed, 1);
    assert_eq!(r.closed_bills, totals[&jan].cards);
    assert!(r.closed_repayments.iter().any(|(p, _)| p == "Bruno"));

    // The outcome matches the explanation.
    let before = totals[&dec].clone();
    budget::remove_card(&mut d, "Blue");
    let after = budget::all_totals(&d);
    assert_eq!(before.cards - after[&dec].cards, r.bills);
    assert_eq!(before.repayments - after[&dec].repayments, m("130"));
    assert_eq!(after[&dec].cards, Money::ZERO);
    assert!(d.months[&dec].iter().all(|e| e.card != "Blue"));
    assert_eq!(d.months[&jan], closed_before);
    assert_eq!(after[&jan].cards, totals[&jan].cards);
    assert_eq!(after[&jan].repayments, totals[&jan].repayments);
}
