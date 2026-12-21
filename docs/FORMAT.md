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
- Months are `YYYY-MM`, dates `YYYY-MM-DD`. Days are `1`–`31`. Empty means "not set".
- Yes/no columns hold `yes` or are empty.
- Percentages are plain numbers (`50`), meaning percent.
- Write a file whole: to a temporary file, then rename it over the old one. Write only files
  whose contents changed, so the sync moves as little as possible.
- Reload when a file changes on disk. Before saving, check that no file changed since it was
  read; if one did, read the folder again and drop the change rather than write over the other
  app's. Do not save while the folder cannot be read.
- Test vectors: `testdata/data` is a made-up folder in canonical form (written back, it does
  not change) and `testdata/expected.csv` holds what the terminal app computes from it. Both
  apps check them; after a deliberate rule change, regenerate them with
  `TIRELIRE_BLESS=1 cargo test --test vectors` and copy `testdata/` to the Android repo.

## Files

```
settings.csv
payslip.csv
bills.csv
cards.csv
fixed.csv
vacations.csv
savings.csv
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

Deleting a card removes, with the card: its `fixed.csv` rows, and in every open month its
`spend` lines and its `cardbill` mark. Nothing of it is left to count in an open month: no
bill and no repayment. Closed months are not changed (their `spend` lines stay and their
`frozen` bills and repayments keep their figures). Apps must warn first, computing from the
data what goes (fixed charges, instalments, spend lines, bill total, repayments per person) and
what stays in closed months, with cancel as the default.

### fixed.csv

Card charges that repeat. `card,name,amount,start,months,owed_by,share,prepaid`.

- `start`: the first month the charge is on the bill.
- `months`: the number of instalments; empty for a subscription with no end.
- The charge covers `start` to `start + months − 1`; in month M it is instalment
  `M − start + 1` of `months`.
- `owed_by`: a person who pays it back to the card owner; `share`: the percent they owe
  (empty = 100). Their repayment is income in every month the charge covers.
- `prepaid`: `yes` when the plan was paid off in advance. It is no longer on the card bill,
  but the person's repayment still comes every month it covers.

### vacations.csv

`start,days,sold,advance13`. One row per vacation part (up to three a year, at least 5
days each).

- `start`: the first day off. `days`: days off. `sold`: days sold back (abono pecuniário,
  up to 10).
- `advance13`: the 13º 1st part paid with this vacation: an amount, `50%` of the salary, or
  empty for none.

### savings.csv

`month,amount,note`. Money put into savings by hand (positive) or taken out (negative).
Closing a month saves through its `close` line, not here.

Savings = Σ the `close` amounts of all months + Σ `amount` here.

### months/YYYY-MM.csv

A month exists when its file exists. Only exact `YYYY-MM.csv` names count; other files in
`months/` are ignored. `kind,name,amount,due,paid,card,owed_by,share,pay`.

| kind | meaning |
|---|---|
| `carry` | money carried over; empty amount = the previous month's FREE less what it saved when closed (0 if that month does not exist) |
| `income` | money received |
| `bill` | a recurring bill (copied from the template) |
| `oneoff` | a one-off payment |
| `maybe` | a possible purchase; shown, not counted in FREE |
| `spend` | the month's own spending on `card`; `owed_by`/`share` as in fixed.csv |
| `cardbill` | marks the bill of card `name` as paid (`paid` = yes); amount empty |
| `repay` | marks the repayment of person `name` as received; amount empty |
| `pay` | the month's own copy of a payslip row: `name`, `amount`, and its kind in `pay` (as in payslip.csv) |
| `bonus` | a bonus paid with the month's salary; `amount` is the gross |
| `received` | marks the computed payroll line `name` as received; amount empty |
| `close` | the month is closed; `amount` is what went to savings (`0.00` for nothing) |
| `frozen` | a computed line written down when the month was closed; its sort in `pay` (see below) |

`paid` means paid for bills and one-offs, received for income and bonuses.

A new month starts with: its `pay` rows (a copy of payslip.csv), a `carry` with no amount,
and the template's bills. Copies, so later payslip or template changes do not alter existing
months. A month without `pay` rows uses payslip.csv.

### Closed months

A month with a `close` line is closed. Closing writes down every computed line as a `frozen`
line, with `name`, `amount`, `due` and `paid` as they were, and its sort in the `pay` column:

| `pay` | `name` | `amount` |
|---|---|---|
| `carry` | `Carried over` | the carry |
| `payroll` | the payroll line's name (`Advance`, `Salary`, ...) | its amount |
| `bonus` | the bonus's name, in the order of the `bonus` lines | its net |
| `cardbill` | the card (only cards with a bill) | the bill |
| `repay` | the person | the repayment |

A closed month takes its carry, payroll, bonus nets, card bills and repayments from its
`frozen` lines alone, so later changes to the payslip, tax tables, vacations, cards or the
previous month never change it. Its other lines (`pay`, `bonus`, `received`, `spend`,
`cardbill`, `repay`) stay in the file, unused while it is closed. A card bill's spending is
still the sum of its `spend` lines; its fixed part is the bill less that spending.

Apps do not change a closed month. Reopening removes its `close` and `frozen` lines, and with
them its savings. When closing, the amount saved is between 0 and FREE (0 when FREE is
negative); the rest carries over to the next month through its automatic carry.

Payroll lines are computed from the month's `pay` rows, the vacations and its `bonus` rows,
and are not stored. Their names, used by `received`: `Advance`, `Salary`, `13º 1st part`,
`13º 2nd part`, and `Vacation pay (N days from DD/MM/YYYY)`.

## Month arithmetic

- Card bill of card C in month M = its fixed charges covering M (not prepaid) + the `spend`
  lines of C in M.
- Repayments in M, per person = Σ (fixed charges covering M owed by them × share)
  + Σ (`spend` lines in M owed by them × share), rounded to the cent.
- In = carry + payroll + income + repayments.
- Out = bills + one-offs + card bills.
- FREE = In − Out. "Still to pay" = unpaid bills, one-offs and card bills.
- A closed month: the same sums, with its carry, payroll, bonus nets, card bills and
  repayments taken from its `frozen` lines.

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
  - The IRRF table and the reduction have no yearly update; they change only by law. 2027
    uses the same ones (no new law as of 2026-12-21). Only the INSS bands are added each year.
- **Bonuses** (prêmios): no INSS; added to the month's taxable pay. Net = bonus − (IRRF with
  it − IRRF without it).
- **13º**: 1st part = half the salary, no deductions, paid with a vacation that asks for it
  (`advance13`), else in November. 2nd part (December 20) = 13º − INSS on the 13º alone −
  IRRF on the 13º alone (same two models, no 2026 reduction) − 1st part.

### A month's payroll

Amounts that are a share of the salary are `salary × n / 30`, rounded to the cent; ⅓ is
rounded the same way.

- Vacation days in month M: the calendar days of each vacation that fall in M (at most 30).
  Worked salary = salary × (30 − vacation days) / 30.
- **Vacation pay** is paid two days before the start, in that day's month, on its own:
  gross = salary × days / 30 + ⅓; INSS = INSS table on the gross alone; IRRF on the gross
  alone (gross − its INSS − dependants, simplified alternative, 2026 reduction). Sold days:
  salary × sold / 30 + ⅓, no INSS or IRRF. Net = gross − INSS − IRRF + sold days pay, plus
  the 13º 1st part if it comes with it.
- Month INSS = INSS table on (worked salary + other taxable pay + vacation pay with ⅓ for
  the vacation days in M). Its vacation share = INSS × vacation part / that base, truncated;
  the rest is the salary's INSS.
- IRRF of the month: on worked salary + other taxable pay + bonuses, with the month's INSS
  less the vacation's share as deduction; that share is the larger of the receipt's INSS
  and the month's vacation share when the receipt is paid in M.
- Advance (15th) = its percentage of the worked salary. Percentage deductions and other pay
  use the full salary.
- End of month = worked salary + other pay + tax-free pay + bonuses − salary INSS − vacation
  share of INSS − IRRF − deductions − advance, plus the receipt's INSS when the receipt is
  paid in M (the payslip charges the final INSS instead).
- A bonus's net is what it adds to the end of month; several bonuses share it by gross.

Checked against SiDi payslips of 2026-08 to 2026-10 (a vacation split over two months, one
inside a month): the advance matches exactly, the rest within a few reais (overtime
averages, which Tirelire does not model).
