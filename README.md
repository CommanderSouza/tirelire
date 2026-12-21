# Tirelire

Tirelire ("piggy bank") is a terminal budget for a salaried month in Brazil. It works out the
payslip (INSS and IRRF, with dependants), copies it and the monthly bills into each new month,
tracks credit cards, including instalments, subscriptions and the money people pay back for
their purchases on your card, and shows what is left. Everything lives in plain CSV files, so a
sync tool can share them with other devices.

![Tirelire](docs/screenshot.png)

## Features

- **Payslip**: salary, other pay, tax-free aids and deductions (fixed or a percentage of the
  salary). INSS and IRRF are computed as payroll does, including dependants, the simplified
  model and the 2026 reduction. Shows the net, the advance on the 15th, the rest at the end of
  the month and an estimate of the 13º.
- **Vacations**: one to three parts a year, with days sold back. Tirelire pays the vacation
  (plus ⅓) two days before it starts, shortens the salary of the months it covers, splits the
  INSS as payroll does, and pays the 13º 1st part with it when asked.
- **Bonuses and the 13º**: enter a bonus at its full value and the month's tax takes its
  cut; the 13º 2nd part appears in December by itself.
- **Months**: one Month tab shows a month at a time (`[` `]` move, `t` goes back to the
  current month). Income starts from the payslip, bills from a template, and each month
  keeps its own figures, so a raise changes only the months it applies to. Mark lines paid,
  add one-off payments and "maybe" purchases that stay out of the total, carry the previous
  month's leftover.
- **One tab per credit card**: fixed charges (instalments shown as 3/10, subscriptions) that
  repeat into every month they cover, and the month's own spending. The card bill appears in
  the month as one line.
- **Closing a month**: `l` asks how much of FREE goes to savings; the rest carries over. A
  closed month keeps its figures (payroll, card bills, repayments) even when the payslip, the
  tax tables or the cards change later, and stays read-only until reopened. `S` puts money
  into savings or takes it out; Overview shows the balance.
- **Repayments**: mark a card charge as owed by someone (whole or a share); their repayment
  is income in every month the charge covers.
- **Overview**: a year ahead, month by month, with planned months, the running balance and
  which instalment plans end when.
- Mouse support, `/` to filter, undo, and `?` for the keys.
- **Tax tables**: INSS bands change every January (the first band is the minimum wage, the
  others follow inflation). Until a year's bands are in, Tirelire uses the last year's and
  says so on the Payslip tab and in that year's months. The IRRF table and the 2026 reduction
  change only by law, so 2027 keeps 2026's.

## Use

```
tirelire [--data DIR]
```

The data folder is `--data DIR`, else `$TIRELIRE_DATA`, else the `data = DIR` line of
`~/.config/tirelire/tirelire.conf`, else `~/.local/share/tirelire`. The file format is in
[docs/FORMAT.md](docs/FORMAT.md).

Tirelire saves after every change and reloads when the files change on disk. When another program (the sync tool, the phone app) changed
the files since Tirelire read them, it reads them again instead of writing over them, and says
so; while the folder cannot be read, changes wait.

## Keys

The same keys everywhere; `?` shows them inside.

| Key | Does |
|---|---|
| `Tab` / `Shift-Tab`, `1`–`9` | switch tabs |
| `↑` `↓` / `j` `k`, `PgUp` `PgDn` `Home` `End` | move in a list |
| `←` `→` | switch panel |
| `[` `]` / `t` | month before / after / the current month |
| `/` | filter by name (`Enter` keeps it, `Esc` clears) |
| `a` | add here |
| `Enter` / `e` | edit (in Overview, open the month) |
| `d` / `Delete` | delete the line |
| `Space` | mark paid / received |
| `u` | undo the last change |
| `n` | new month from the payslip and the bill template |
| `c` | set the carried-over amount |
| `b` | add a bonus at its full value |
| `v` | add a vacation (1 to 3 parts) |
| `p` | use the current payslip in the shown month |
| `l` | close the month (part of FREE to savings) or reopen it |
| `X` | delete the shown month, or the card of the tab (a warning lists what goes; `y` confirms, Enter cancels) |
| `C` | new card |
| `E` | edit the card of the tab (name, due day) |
| `S` | put money into savings or take it out |
| `s` | dependants (IRRF) |
| `?` / `F1` | the keys |
| `q` / `Ctrl-C` | quit |

In a form: `↑` `↓` `Tab` `Shift-Tab` move between fields, `←` `→` `Space` change a choice,
`Backspace` deletes, `Ctrl-U` clears the field, `Enter` saves and `Esc` cancels. A question
takes `y` / `Enter` or `n` / `Esc`.

## Build

```
cargo build --release
```

An Arch package is in `packaging/arch/`.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

## Credits

Thanks to these open source projects:

- [ratatui](https://github.com/ratatui/ratatui) (MIT): the terminal interface.
- [crossterm](https://github.com/crossterm-rs/crossterm) (MIT): terminal input and output.
- [csv](https://github.com/BurntSushi/rust-csv) (MIT or Unlicense): reading and writing the data files.
- [anyhow](https://github.com/dtolnay/anyhow) and [unicode-width](https://github.com/unicode-rs/unicode-width) (MIT or Apache-2.0): errors and text width.
- [libc](https://github.com/rust-lang/libc) (MIT or Apache-2.0): the local time zone, for the current month.
- [Yututui](https://github.com/Ochichan/Yututui) by Ochichan (MIT): the look shared by the
  Noctalia terminal apps (tabs on the border, panels, the key bar) comes from it, by way of
  Rossignol.
