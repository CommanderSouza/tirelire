# Tirelire data format

Tirelire keeps everything in one folder of CSV files. The terminal app and the Android app
read and write the same files (a sync tool such as Navette carries them between devices), so
both must follow this page. Change it together with both apps.

## General rules

- UTF-8, comma-separated, a header line first, `\n` line ends, standard CSV quoting.
- Columns are found by header name, so their order does not matter. Unknown columns and
  missing optional columns are allowed; an app must not fail on them.
- Amounts are plain decimals with a dot and two places: `1234.56`, `-12.00`. Apps show them
  as `R$ 1.234,56`.
- Months are `YYYY-MM`. Days are `1`–`31`. Empty means "not set".
- Yes/no columns hold `yes` or are empty.
- Percentages are plain numbers (`50`), meaning percent.
- Write a file whole: to a temporary file, then rename it over the old one. Write only files
  whose contents changed, so the sync moves as little as possible.
- Reload when a file changes on disk.

## Files

```
settings.csv
payslip.csv
bills.csv
cards.csv
fixed.csv
months/YYYY-MM.csv   one per month
```

### settings.csv

`key,value`. Keys: `dependants` (number of IRRF dependants).

### payslip.csv

The payslip model new months start from. `name,kind,amount`.

| kind | meaning | amount |
|---|---|---|
| `salary` | base salary; taxable; pays INSS | amount |
| `earning` | other taxable pay (bank hours) | amount or `N%` of the salary |
| `taxfree` | pay without taxes (daycare, remote-work aid) | amount or `N%` |
| `deduction` | taken from pay (pension, health co-pays) | amount or `N%` |
| `inss` | computed INSS | empty |
| `irrf` | computed IRRF | empty |
| `advance` | paid on the 15th, part of the net | `N%` of the salary or amount |

Net = salary + earnings + tax-free − INSS − IRRF − deductions. The advance comes on the
15th and the rest (net − advance) at the end of the month.

### bills.csv

The monthly bill template, copied into each new month. `name,amount,due`.

### cards.csv

`name,due`. The name identifies the card everywhere else.

### fixed.csv

Card charges that repeat. `card,name,amount,start,months,owed_by,share`.

- `start`: the first month the charge is on the bill.
- `months`: the number of instalments; empty for a subscription with no end.
- The charge covers `start` to `start + months − 1`; in month M it is instalment
  `M − start + 1` of `months`.
- `owed_by`: a person who pays it back to the card owner; `share`: the percent they owe
  (empty = 100). Their repayment is income in every month the charge covers.

### months/YYYY-MM.csv

A month exists when its file exists. `kind,name,amount,due,paid,card,owed_by,share`.

| kind | meaning |
|---|---|
| `carry` | money carried over; empty amount = the previous month's FREE (0 if that month does not exist) |
| `income` | money received |
| `bill` | a recurring bill (copied from the template) |
| `oneoff` | a one-off payment |
| `maybe` | a possible purchase; shown, not counted in FREE |
| `spend` | the month's own spending on `card`; `owed_by`/`share` as in fixed.csv |
| `cardbill` | marks the bill of card `name` as paid (`paid` = yes); amount empty |
| `repay` | marks the repayment of person `name` as received; amount empty |

`paid` means paid for bills and one-offs, received for income.

A new month starts with: a `carry` with no amount, `income` "Advance" (due 15) and
"Salary" (due 30) with the payslip's figures, and the template's bills. The amounts are
copied, so later payslip or template changes do not alter existing months.

## Month arithmetic

- Card bill of card C in month M = its fixed charges covering M + the `spend` lines of C in M.
- Repayments in M, per person = Σ (fixed charges covering M owed by them × share)
  + Σ (`spend` lines in M owed by them × share), rounded to the cent.
- In = carry + income + repayments.
- Out = bills + one-offs + card bills.
- FREE = In − Out. "Still to pay" = unpaid bills, one-offs and card bills.

## Payroll (Brazil, CLT)

Checked to the cent against real SiDi payslips (2024-12 to 2026-11, a December with
bonuses, a 13º slip).

- **INSS**: progressive bands; each band's part is truncated to the cent, then summed.
  2024: 1412.00 / 2666.68 / 4000.03 / 7786.02. 2025: 1518.00 / 2793.88 / 4190.83 / 8157.41.
  2026: 1621.00 / 2902.84 / 4354.27 / 8475.55. Rates 7.5 / 9 / 12 / 14 %; nothing above the
  last limit.
- **IRRF**: complete model base = taxable − INSS − 189.59 × dependants; simplified model
  base = taxable − discount. The lower tax is withheld. Tax = base × rate − deduction,
  truncated to the cent, never below zero.
  - Before 2025-05: exempt to 2259.20; 7.5 % to 2826.65 (−169.44); 15 % to 3751.05
    (−381.44); 22.5 % to 4664.68 (−662.77); 27.5 % above (−896.00). Simplified 564.80.
  - From 2025-05: exempt to 2428.80; 7.5 % to 2826.65 (−182.16); 15 % to 3751.05
    (−394.16); 22.5 % to 4664.68 (−675.49); 27.5 % above (−908.73). Simplified 607.20.
  - From 2026 (Law 15.270/2025), on the monthly withholding: taxable ≤ 5000.00 pays no tax;
    taxable ≤ 7350.00 has the tax reduced by 978.62 − 0.133145 × taxable (rounded to the
    cent, not below zero, not above the tax).
- **Bonuses** (prêmios): no INSS; added to the month's taxable pay. Net = bonus − (IRRF with
  it − IRRF without it).
- **13º**: 1st part = half the salary, no deductions. 2nd part (December) = 13º − INSS on the
  13º alone − IRRF on the 13º alone (same two models, no 2026 reduction) − 1st part.
