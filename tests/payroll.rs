//! Vacation, bonus and 13º payroll. Expected values come from an independent implementation of
//! the rules in docs/FORMAT.md; made-up salaries only.

use tirelire::data::{Amount, PayKind, PayRow, Vacation};
use tirelire::date::Date;
use tirelire::money::Money;
use tirelire::payroll::month_pay;
use tirelire::ym::Ym;

fn m(s: &str) -> Money {
    Money::parse(s).unwrap()
}

fn rows() -> Vec<PayRow> {
    let r = |n: &str, kind, a| PayRow { name: n.into(), kind, amount: Some(a) };
    vec![
        r("Salary", PayKind::Salary, Amount::Fixed(m("9000"))),
        r("Aid", PayKind::TaxFree, Amount::Fixed(m("500"))),
        r("Health", PayKind::Deduction, Amount::Fixed(m("100"))),
        r("Pension", PayKind::Deduction, Amount::Percent(5.0)),
        r("Advance", PayKind::Advance, Amount::Percent(40.0)),
    ]
}

fn vacation() -> Vacation {
    Vacation { start: Date::new(2026, 3, 10), days: 10, sold: 5, advance13: None }
}

#[test]
fn vacation_receipt_and_the_shorter_month() {
    let p = month_pay(&rows(), 1, Ym::new(2026, 3), &[vacation()], &[]);
    let r = &p.receipts[0];
    assert_eq!((r.gross, r.inss, r.irrf, r.abono, r.net), (m("4000"), m("368.58"), m("0"), m("2000"), m("5631.42")));
    assert_eq!((p.vacation_days, p.salary_worked, p.advance), (10, m("6000"), m("2400")));
    assert_eq!((p.inss_total, p.inss_salary, p.inss_vacation), (m("988.07"), m("592.85"), m("395.22")));
    assert_eq!((p.irrf, p.end), (m("346.34"), m("2584.17")));
}

#[test]
fn vacation_across_months_and_paid_early() {
    // Starts on the 1st: paid in the previous month; 20 days in May, 5 in June.
    let v = Vacation { start: Date::new(2026, 5, 1), days: 25, sold: 0, advance13: Some(Amount::Percent(50.0)) };
    assert_eq!(v.pay_date(), Date::new(2026, 4, 29));
    let april = month_pay(&rows(), 1, Ym::new(2026, 4), std::slice::from_ref(&v), &[]);
    assert_eq!((april.receipts.len(), april.receipts[0].advance13, april.vacation_days), (1, m("4500"), 0));
    let may = month_pay(&rows(), 1, Ym::new(2026, 5), std::slice::from_ref(&v), &[]);
    assert_eq!((may.vacation_days, may.salary_worked), (25, m("1500")));
    let june = month_pay(&rows(), 1, Ym::new(2026, 6), std::slice::from_ref(&v), &[]);
    assert_eq!(june.vacation_days, 0);
    let july = Vacation { start: Date::new(2026, 7, 25), days: 10, sold: 0, advance13: None };
    assert_eq!((july.days_in(Ym::new(2026, 7)), july.days_in(Ym::new(2026, 8))), (7, 3));
    // The 13º 1st part came with the vacation: none in November, and December subtracts it.
    assert_eq!(month_pay(&rows(), 1, Ym::new(2026, 11), std::slice::from_ref(&v), &[]).thirteenth_first, None);
    let dec = month_pay(&rows(), 1, Ym::new(2026, 12), &[v], &[]);
    assert_eq!(dec.thirteenth_second.unwrap().first, m("4500"));
}

#[test]
fn bonus_is_taxed_with_the_salary() {
    let p = month_pay(&rows(), 1, Ym::new(2026, 4), &[], &[("Prize".into(), m("5000"))]);
    assert_eq!(p.end, m("3119.52"));
    assert_eq!(p.bonuses[0].net, m("3625.00"));
    assert_eq!(p.total(), p.advance + m("3119.52") + m("3625.00"));
}

#[test]
fn thirteenth_first_part_in_november_without_a_vacation() {
    let nov = month_pay(&rows(), 1, Ym::new(2026, 11), &[], &[]);
    assert_eq!(nov.thirteenth_first, Some(m("4500")));
    let dec = month_pay(&rows(), 1, Ym::new(2026, 12), &[], &[]);
    let t = dec.thirteenth_second.unwrap();
    assert_eq!(t.first, m("4500"));
    assert_eq!(t.second, t.gross - t.inss - t.irrf - t.first);
}
