//! Payroll math. Expected values come from an independent implementation that matched real
//! payslips to the cent (2024-12 to 2026-11, a December with bonuses, a 13º slip).

use tirelire::money::Money;
use tirelire::tax;
use tirelire::ym::Ym;

fn m(s: &str) -> Money {
    Money::parse(s).unwrap()
}

#[test]
fn inss_bands_truncate_each_band() {
    assert_eq!(tax::inss(m("12345.67"), Ym::new(2026, 3)), m("988.07"));
    assert_eq!(tax::inss(m("9999.99"), Ym::new(2025, 6)), m("951.62"));
    assert_eq!(tax::inss(m("3000"), Ym::new(2025, 1)), m("253.40"));
    assert_eq!(tax::inss(m("5000"), Ym::new(2024, 8)), m("518.81"));
}

#[test]
fn irrf_picks_the_cheaper_model_with_dependants() {
    let ym = Ym::new(2026, 3);
    let inss = tax::inss(m("12345.67"), ym);
    assert_eq!(tax::irrf(m("12345.67"), inss, 2, ym), m("2110.33"));
    // The simplified discount wins on low pay.
    let ym = Ym::new(2025, 6);
    assert_eq!(tax::irrf(m("3000"), tax::inss(m("3000"), ym), 0, ym), Money::ZERO);
    assert_eq!(tax::irrf(m("9999.99"), m("951.62"), 1, ym), m("1527.43"));
}

#[test]
fn irrf_uses_the_old_table_before_may_2025() {
    let ym = Ym::new(2024, 8);
    assert_eq!(tax::irrf(m("5000"), m("518.81"), 1, ym), m("302.84"));
}

#[test]
fn irrf_2026_reduction_up_to_7350() {
    let ym = Ym::new(2026, 2);
    let inss = tax::inss(m("6000"), ym);
    assert_eq!(inss, m("641.50"));
    // 564.85 by the table, less 978.62 − 0.133145 × 6000 = 179.75.
    assert_eq!(tax::irrf(m("6000"), inss, 0, ym), m("385.10"));
    assert_eq!(tax::irrf(m("4800"), tax::inss(m("4800"), ym), 0, ym), Money::ZERO);
}

#[test]
fn bonus_pays_only_its_extra_irrf() {
    let ym = Ym::new(2026, 7);
    let inss = tax::inss(m("12345.67"), ym);
    assert_eq!(tax::bonus_net(m("10000"), m("12345.67"), inss, 2, ym), m("7250.00"));
}

#[test]
fn thirteenth_is_taxed_alone() {
    let t = tax::thirteenth(m("9999.99"), Some(m("4500")), 1, Ym::new(2025, 12));
    assert_eq!((t.inss, t.irrf, t.second), (m("951.62"), m("1527.43"), m("3020.94")));
    assert_eq!(tax::thirteenth(m("100.01"), None, 0, Ym::new(2025, 12)).first, m("50.01"));
}

#[test]
fn money_parses_both_decimal_marks() {
    assert_eq!(Money::parse("1.234,56"), Some(Money(123_456)));
    assert_eq!(Money::parse("1234.56"), Some(Money(123_456)));
    assert_eq!(Money::parse("R$ 12,5"), Some(Money(1250)));
    assert_eq!(Money::parse("-3"), Some(Money(-300)));
    assert_eq!(Money::parse("1.234"), Some(Money(123_400)));
    assert_eq!(Money::parse("abc"), None);
    assert_eq!(Money(123_456).plain(), "1.234,56");
    assert_eq!(Money(-5).to_file(), "-0.05");
}

#[test]
fn years_without_tables_are_known() {
    use tirelire::tax::{LAST_TABLE_YEAR, tables_missing};
    assert!(!tables_missing(Ym::new(LAST_TABLE_YEAR, 12)));
    assert!(tables_missing(Ym::new(LAST_TABLE_YEAR + 1, 1)));
}

#[test]
fn irrf_2027_follows_the_2026_law() {
    // No new law changes the monthly IRRF table or the Law 15.270/2025 reduction for 2027.
    use tirelire::tax::irrf;
    for taxable in [Money(300_000), Money(520_000), Money(650_000), Money(900_000)] {
        let inss = Money(40_000);
        assert_eq!(irrf(taxable, inss, 1, Ym::new(2027, 1)), irrf(taxable, inss, 1, Ym::new(2026, 12)));
    }
}
