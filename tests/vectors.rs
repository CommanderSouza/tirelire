//! Shared test vectors: a made-up data folder (`testdata/data`) and what this app computes
//! from it (`testdata/expected.csv`). The Android app copies both and must give the same
//! answers. After a deliberate change to the arithmetic, regenerate them with
//! `TIRELIRE_BLESS=1 cargo test --test vectors` and copy the folder to the Android repo.

use std::fs;
use std::path::Path;

use tirelire::budget;
use tirelire::data::Data;
use tirelire::ym::Ym;

const COLUMNS: &[&str] = &[
    "month", "planned", "carry", "pay", "income", "repayments", "in", "bills", "oneoffs", "cards", "out", "free",
    "maybe", "unpaid", "card_fixed", "ending", "salary_worked", "inss", "irrf", "advance", "end", "bonuses",
    "receipts", "thirteenth", "lines", "card_bills", "repaid", "saved", "savings",
];

fn expected(data: &Data) -> String {
    let mut w = csv::WriterBuilder::new().terminator(csv::Terminator::Any(b'\n')).from_writer(Vec::new());
    w.write_record(COLUMNS).unwrap();
    for row in budget::overview(data, Ym::new(2025, 3), 24) {
        let t = &row.totals;
        let pay = budget::month_pay(data, row.ym);
        let entries = data.months.get(&row.ym).cloned().unwrap_or_else(|| budget::new_month(data, row.ym));
        let lines: Vec<String> = budget::pay_lines(data, row.ym, &pay)
            .iter()
            .map(|l| format!("{}={}@{}{}", l.label, l.amount.to_file(), l.due.unwrap_or(0), if l.received { "+" } else { "" }))
            .collect();
        let bills: Vec<String> = budget::card_bills(data, row.ym, &entries)
            .iter()
            .map(|c| format!("{}={}+{}{}", c.card, c.fixed.to_file(), c.spending.to_file(), if c.paid { "+" } else { "" }))
            .collect();
        let repaid: Vec<String> = budget::repayments(data, row.ym, &entries)
            .iter()
            .map(|r| format!("{}={}{}", r.person, r.amount.to_file(), if r.received { "+" } else { "" }))
            .collect();
        let m = |x: tirelire::money::Money| x.to_file();
        w.write_record([
            row.ym.to_string(),
            if row.planned { "yes".into() } else { String::new() },
            m(t.carry),
            m(t.pay),
            m(t.income),
            m(t.repayments),
            m(t.total_in),
            m(t.bills),
            m(t.oneoffs),
            m(t.cards),
            m(t.total_out),
            m(t.free),
            m(t.maybe),
            m(t.unpaid),
            m(row.card_fixed),
            row.ending.join("; "),
            m(pay.salary_worked),
            format!("{}/{}/{}", m(pay.inss_total), m(pay.inss_salary), m(pay.inss_vacation)),
            m(pay.irrf),
            m(pay.advance),
            m(pay.end),
            budget::bonus_nets(data, row.ym).iter().map(|n| m(*n)).collect::<Vec<_>>().join("; "),
            pay.receipts
                .iter()
                .map(|r| format!("{}/{}/{}/{}/{}/{}", m(r.gross), m(r.inss), m(r.irrf), m(r.abono), m(r.net), m(r.advance13)))
                .collect::<Vec<_>>()
                .join("; "),
            match (pay.thirteenth_first, pay.thirteenth_second) {
                (Some(f), _) => format!("first={}", m(f)),
                (_, Some(s)) => format!("{}/{}/{}/{}/{}", m(s.gross), m(s.first), m(s.inss), m(s.irrf), m(s.second)),
                _ => String::new(),
            },
            lines.join("; "),
            bills.join("; "),
            repaid.join("; "),
            t.saved.map(m).unwrap_or_default(),
            m(budget::savings_balance(data)),
        ])
        .unwrap();
    }
    String::from_utf8(w.into_inner().unwrap()).unwrap()
}

#[test]
fn vectors() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata");
    let dir = root.join("data");
    let data = Data::load(&dir).expect("test data loads");
    let want = expected(&data);
    if std::env::var_os("TIRELIRE_BLESS").is_some() {
        data.save(&dir).unwrap();
        fs::write(root.join("expected.csv"), &want).unwrap();
        return;
    }
    // The folder is written in this app's own form, so writing it back changes nothing.
    for (rel, text) in data.files() {
        assert_eq!(fs::read_to_string(dir.join(&rel)).unwrap(), text, "{} is not in canonical form", rel.display());
    }
    assert_eq!(fs::read_to_string(root.join("expected.csv")).unwrap(), want);
}
