//! A month's pay as SiDi's payroll computes it, with vacation, bonuses and the 13º.
//!
//! Worked out from real payslips (2024-12 to 2026-11); the rules are in `docs/FORMAT.md`.
//! In short:
//!
//! - Vacation pay (days × salary/30, plus ⅓) is paid two days before the vacation starts, on
//!   its own receipt: INSS on the vacation pay alone, IRRF on it apart from the month.
//!   Sold days (abono pecuniário, up to 10) are paid with it, plus ⅓, with no INSS or IRRF.
//! - In each month the salary covers only the days worked (30 − vacation days in the month),
//!   and the advance on the 15th is its percentage of that.
//! - The month's INSS is computed on the worked salary plus the vacation pay for the days in
//!   that month, then split between them in proportion (truncated). The month whose payslip
//!   carries the vacation receipt gives back the receipt's INSS and charges the final one.
//! - The IRRF of the month uses the month's INSS less the vacation's share (the larger of the
//!   receipt's INSS and the final one when the receipt is in this month).
//! - Bonuses pay no INSS and are taxed with the month's salary.
//! - 13º: the 1st part (half the salary) comes with a vacation that asks for it, else in
//!   November; the 2nd part in December, taxed alone.

use crate::data::{Amount, PayKind, PayRow, Vacation};
use crate::date::Date;
use crate::money::Money;
use crate::tax;
use crate::ym::Ym;

#[derive(Debug, Clone, PartialEq)]
pub struct Receipt {
    pub start: Date,
    pub days: u32,
    pub sold: u32,
    /// Vacation days pay plus ⅓.
    pub gross: Money,
    pub inss: Money,
    pub irrf: Money,
    /// Sold days plus ⅓, tax-free.
    pub abono: Money,
    pub net: Money,
    /// The 13º 1st part paid with it.
    pub advance13: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BonusPay {
    pub name: String,
    pub gross: Money,
    /// What the bonus adds to the month after the extra IRRF it causes.
    pub net: Money,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MonthPay {
    pub salary: Money,
    pub vacation_days: u32,
    pub salary_worked: Money,
    pub earnings: Money,
    pub taxfree: Money,
    /// Vacation pay (with ⅓) for the vacation days in this month.
    pub vacation_month: Money,
    pub inss_total: Money,
    pub inss_salary: Money,
    pub inss_vacation: Money,
    /// IRRF of the month's payslip, bonuses included.
    pub irrf: Money,
    pub deductions: Vec<(String, Money)>,
    pub advance: Money,
    /// The end-of-month payment without bonuses.
    pub end: Money,
    pub bonuses: Vec<BonusPay>,
    /// Vacation pay received this month.
    pub receipts: Vec<Receipt>,
    /// 13º 1st part paid this month on its own (November, when no vacation carried it).
    pub thirteenth_first: Option<Money>,
    /// 13º 2nd part (December).
    pub thirteenth_second: Option<tax::Thirteenth>,
}

impl MonthPay {
    pub fn deductions_total(&self) -> Money {
        self.deductions.iter().map(|d| d.1).sum()
    }

    /// Everything received in the month from payroll.
    pub fn total(&self) -> Money {
        self.advance
            + self.end
            + self.bonuses.iter().map(|b| b.net).sum::<Money>()
            + self.receipts.iter().map(|r| r.net + r.advance13).sum::<Money>()
            + self.thirteenth_first.unwrap_or_default()
            + self.thirteenth_second.map(|t| t.second).unwrap_or_default()
    }
}

fn part(salary: Money, days: u32) -> Money {
    salary.times_round(days as f64 / 30.0)
}

fn with_third(pay: Money) -> Money {
    pay + pay.times_round(1.0 / 3.0)
}

/// The 13º 1st part a vacation brings, if it asks for one.
fn advance13(v: &Vacation, salary: Money) -> Money {
    match v.advance13 {
        Some(Amount::Fixed(m)) => m,
        Some(Amount::Percent(p)) => salary.times_round(p / 100.0),
        None => Money::ZERO,
    }
}

pub fn receipt(v: &Vacation, salary: Money, dependants: u32) -> Receipt {
    let gross = with_third(part(salary, v.days));
    let ym = v.pay_date().ym();
    let inss = tax::inss(gross, ym);
    let irrf = tax::irrf(gross, inss, dependants, ym);
    let abono = with_third(part(salary, v.sold));
    Receipt {
        start: v.start,
        days: v.days,
        sold: v.sold,
        gross,
        inss,
        irrf,
        abono,
        net: gross - inss - irrf + abono,
        advance13: advance13(v, salary),
    }
}

/// The pay of month `ym` from payslip `rows`, the vacations and the month's bonuses.
pub fn month_pay(rows: &[PayRow], dependants: u32, ym: Ym, vacations: &[Vacation], bonuses: &[(String, Money)]) -> MonthPay {
    let salary: Money = rows
        .iter()
        .filter(|r| r.kind == PayKind::Salary)
        .map(|r| r.amount.map(|a| a.of(Money::ZERO)).unwrap_or_default())
        .sum();
    let of = |kind: PayKind| -> Money {
        rows.iter().filter(|r| r.kind == kind).map(|r| r.amount.map(|a| a.of(salary)).unwrap_or_default()).sum()
    };
    let earnings = of(PayKind::Earning);
    let taxfree = of(PayKind::TaxFree);

    let vacation_days: u32 = vacations.iter().map(|v| v.days_in(ym)).sum::<u32>().min(30);
    let salary_worked = part(salary, 30 - vacation_days);
    let vacation_month: Money = vacations
        .iter()
        .map(|v| v.days_in(ym))
        .filter(|d| *d > 0)
        .map(|d| with_third(part(salary, d)))
        .sum();

    let receipts: Vec<Receipt> =
        vacations.iter().filter(|v| v.pay_date().ym() == ym).map(|v| receipt(v, salary, dependants)).collect();
    let receipt_inss: Money = receipts.iter().map(|r| r.inss).sum();

    let base = salary_worked + earnings + vacation_month;
    let inss_total = tax::inss(base, ym);
    let inss_vacation = if vacation_month > Money::ZERO && base > Money::ZERO {
        Money((inss_total.cents() as i128 * vacation_month.cents() as i128 / base.cents() as i128) as i64)
    } else {
        Money::ZERO
    };
    let inss_salary = inss_total - inss_vacation;
    let ir_inss = inss_total - if receipts.is_empty() { inss_vacation } else { receipt_inss.max(inss_vacation) };

    let deductions: Vec<(String, Money)> = rows
        .iter()
        .filter(|r| r.kind == PayKind::Deduction)
        .map(|r| (r.name.clone(), r.amount.map(|a| a.of(salary)).unwrap_or_default()))
        .collect();
    let deductions_total: Money = deductions.iter().map(|d| d.1).sum();
    let advance: Money = rows
        .iter()
        .filter(|r| r.kind == PayKind::Advance)
        .map(|r| r.amount.map(|a| a.of(salary_worked)).unwrap_or_default())
        .sum();

    let taxable = salary_worked + earnings;
    let end_with = |bonus: Money| -> (Money, Money) {
        let irrf = tax::irrf(taxable + bonus, ir_inss, dependants, ym);
        let end = taxable + taxfree + bonus - inss_salary - inss_vacation - irrf - deductions_total - advance
            + if receipts.is_empty() { Money::ZERO } else { receipt_inss };
        (end, irrf)
    };
    let (end, _) = end_with(Money::ZERO);
    let bonus_total: Money = bonuses.iter().map(|b| b.1).sum();
    let (end_all, irrf) = end_with(bonus_total);

    // Split what the bonuses add between them by their gross; the last takes the rounding.
    let added = end_all - end;
    let mut left = added;
    let bonuses: Vec<BonusPay> = bonuses
        .iter()
        .enumerate()
        .map(|(i, (name, gross))| {
            let net = if i + 1 == bonuses.len() || bonus_total == Money::ZERO {
                left
            } else {
                Money((added.cents() as i128 * gross.cents() as i128 / bonus_total.cents() as i128) as i64)
            };
            left -= net;
            BonusPay { name: name.clone(), gross: *gross, net }
        })
        .collect();

    let year_vacations13 = |year: i32| vacations.iter().filter(move |v| v.advance13.is_some() && v.pay_date().ym().year == year);
    let thirteenth_first = (ym.month == 11 && year_vacations13(ym.year).next().is_none()).then(|| salary.times_round(0.5));
    let thirteenth_second = (ym.month == 12).then(|| {
        let with_vacation: Money = year_vacations13(ym.year).map(|v| advance13(v, salary)).sum();
        let first = if year_vacations13(ym.year).next().is_some() { Some(with_vacation) } else { None };
        tax::thirteenth(salary, first, dependants, ym)
    });

    MonthPay {
        salary,
        vacation_days,
        salary_worked,
        earnings,
        taxfree,
        vacation_month,
        inss_total,
        inss_salary,
        inss_vacation,
        irrf,
        deductions,
        advance,
        end,
        bonuses,
        receipts,
        thirteenth_first,
        thirteenth_second,
    }
}
