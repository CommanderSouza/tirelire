# Tirelire

A Noctalia terminal budget in Rust + ratatui, with Rossignol's look (see the Noctalia TUI
guide). The data is a folder of CSV files shared with a future Android app: `docs/FORMAT.md`
is the contract, and any change to the files or the arithmetic updates it in the same commit.

- `src/money.rs` cents; `src/ym.rs` months; `src/tax.rs` INSS/IRRF/bonus/13º (add the year's INSS
  bands and bump `LAST_TABLE_YEAR` each January; IRRF changes only by law); `src/payroll.rs` a month's pay with vacations, bonuses and the 13º;
  `src/date.rs` days; `src/data.rs` the CSV files; `src/budget.rs` payslip and month
  arithmetic; `src/app.rs` state and keys; `src/form.rs` the edit overlay; `src/ui.rs` drawing.
- Test: `cargo clippy --all-targets` and `cargo test`. `tests/vectors.rs` checks `testdata/` (shared with
  tirelire-android, see FORMAT.md); a rule change re-blesses it and copies it there. Tests never touch real data: run the
  app with `--data <scratch dir>`.
- Tax expectations in `tests/tax.rs` use made-up salaries; never put real payslip figures in
  this public repo.
- Package (Rust is not a pacman package, so mise's cargo is used): `git archive
  --prefix=tirelire-<ver>/ -o packaging/arch/tirelire-<ver>.tar.gz HEAD`, then
  `PKGDEST=$PWD/dist makepkg -D packaging/arch -Cfd`. Keep the versions in `Cargo.toml` and the
  PKGBUILD equal; `Cargo.lock` must be committed. Delete the tarball afterwards, and older
  packages in `dist/`.
