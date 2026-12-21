//! Brazilian payroll taxes (CLT): INSS and IRRF, as SiDi's payroll computes them.
//!
//! Checked to the cent against every payslip from 2024-12 to 2026-11, December 2025 (bonuses,
//! simplified model) and the 2024 13º slip. The rules:
//!
//! - INSS is progressive by band and each band is truncated to the cent, then summed.
//! - IRRF base (complete model) = taxable pay − INSS − R$189.59 per dependant. The simplified
//!   model takes a fixed discount instead. Payroll charges whichever tax is lower. The tax is
//!   truncated to the cent.
//! - From 2026 (Law 15.270/2025) a reduction applies when the taxable pay is at most R$7,350.
//! - Bonuses ("prêmios") pay no INSS and are added to the month's taxable pay.
//! - The 13º is taxed apart: INSS and IRRF on the 13º alone.
//!
//! Only INSS has yearly tables. Each January the first band follows the minimum wage (set by
//! decree) and the others the INPC, in a Portaria Interministerial MPS/MF. The IRRF table and
//! the 2026 reduction change only by a new law: as of 2026-12-21 none changes them for 2027
//! (Receita Federal's monthly table, Laws 11.482/2007 and 15.270/2025).

use crate::money::Money;
use crate::ym::Ym;

pub const DEPENDANT: Money = Money(18_959);

/// The last year whose INSS bands are in `inss_bands`. Later years use its bands until they
/// are added, and the app says so. IRRF needs no yearly table (see the module notes).
pub const LAST_TABLE_YEAR: i32 = 2026;

/// Whether month `ym` is computed with INSS bands of an earlier year.
pub fn tables_missing(ym: Ym) -> bool {
    ym.year > LAST_TABLE_YEAR
}

/// INSS bands: (upper limit, rate). Above the last limit nothing more is due.
fn inss_bands(ym: Ym) -> [(Money, f64); 4] {
    match ym.year {
        ..=2024 => [
            (Money(141_200), 0.075),
            (Money(266_668), 0.09),
            (Money(400_003), 0.12),
            (Money(778_602), 0.14),
        ],
        2025 => [
            (Money(151_800), 0.075),
            (Money(279_388), 0.09),
            (Money(419_083), 0.12),
            (Money(815_741), 0.14),
        ],
        _ => [
            (Money(162_100), 0.075),
            (Money(290_284), 0.09),
            (Money(435_427), 0.12),
            (Money(847_555), 0.14),
        ],
    }
}

pub fn inss(base: Money, ym: Ym) -> Money {
    let mut total = Money::ZERO;
    let mut low = Money::ZERO;
    for (high, rate) in inss_bands(ym) {
        if base > low {
            total += (base.min(high) - low).times_trunc(rate);
        }
        low = high;
    }
    total
}

struct IrTable {
    /// (upper limit, rate, deduction); the last bracket has no limit.
    brackets: [(Money, f64, Money); 5],
    simplified: Money,
}

fn ir_table(ym: Ym) -> IrTable {
    if ym < Ym::new(2025, 5) {
        IrTable {
            brackets: [
                (Money(225_920), 0.0, Money(0)),
                (Money(282_665), 0.075, Money(16_944)),
                (Money(375_105), 0.15, Money(38_144)),
                (Money(466_468), 0.225, Money(66_277)),
                (Money(i64::MAX), 0.275, Money(89_600)),
            ],
            simplified: Money(56_480),
        }
    } else {
        IrTable {
            brackets: [
                (Money(242_880), 0.0, Money(0)),
                (Money(282_665), 0.075, Money(18_216)),
                (Money(375_105), 0.15, Money(39_416)),
                (Money(466_468), 0.225, Money(67_549)),
                (Money(i64::MAX), 0.275, Money(90_873)),
            ],
            simplified: Money(60_720),
        }
    }
}

fn ir_on(base: Money, table: &IrTable) -> Money {
    for (limit, rate, deduction) in table.brackets {
        if base <= limit {
            return (base.times_trunc(rate) - deduction).max(Money::ZERO);
        }
    }
    Money::ZERO
}

/// The lower of the complete and simplified models, before any 2026 reduction.
fn ir_best(taxable: Money, inss: Money, dependants: u32, ym: Ym) -> Money {
    let t = ir_table(ym);
    let complete = ir_on(taxable - inss - Money(DEPENDANT.0 * dependants as i64), &t);
    let simplified = ir_on(taxable - t.simplified, &t);
    complete.min(simplified)
}

/// Law 15.270/2025, from January 2026: up to R$5,000 no tax; up to R$7,350 a falling
/// reduction. Not yet checked against a real payslip (none fall in that range).
fn reduction_2026(taxable: Money, tax: Money, ym: Ym) -> Money {
    if ym.year < 2026 {
        return Money::ZERO;
    }
    let r = if taxable <= Money(500_000) {
        tax
    } else if taxable <= Money(735_000) {
        Money(97_862) - taxable.times_round(0.133_145)
    } else {
        Money::ZERO
    };
    r.clamp(Money::ZERO, tax)
}

/// Monthly IRRF withheld on `taxable` pay with `inss` already computed.
pub fn irrf(taxable: Money, inss: Money, dependants: u32, ym: Ym) -> Money {
    let tax = ir_best(taxable, inss, dependants, ym);
    tax - reduction_2026(taxable, tax, ym)
}

/// The net of a bonus paid with the month's salary: no INSS, and the extra IRRF it causes.
pub fn bonus_net(bonus: Money, month_taxable: Money, month_inss: Money, dependants: u32, ym: Ym) -> Money {
    let before = irrf(month_taxable, month_inss, dependants, ym);
    let after = irrf(month_taxable + bonus, month_inss, dependants, ym);
    bonus - (after - before)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thirteenth {
    pub gross: Money,
    /// Paid mid-year (with the vacation), no deductions.
    pub first: Money,
    pub inss: Money,
    pub irrf: Money,
    /// Paid in December: gross − INSS − IRRF − first part.
    pub second: Money,
}

/// The 13º salary for a full year. `gross` is the December salary (plus averages, if any).
/// `first_paid` is the first part actually received; without it, half of `gross`.
pub fn thirteenth(gross: Money, first_paid: Option<Money>, dependants: u32, ym: Ym) -> Thirteenth {
    let first = first_paid.unwrap_or_else(|| gross.times_round(0.5));
    let inss = inss(gross, ym);
    let irrf = ir_best(gross, inss, dependants, ym);
    Thirteenth { gross, first, inss, irrf, second: gross - inss - irrf - first }
}
