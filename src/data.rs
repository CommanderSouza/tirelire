//! The data folder: plain CSV files, one table each. The format is documented in
//! `docs/FORMAT.md`; the Android app reads and writes the same files, so change both together.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::date::Date;
use crate::money::Money;
use crate::ym::Ym;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayKind {
    /// Base salary: taxable, pays INSS, the base for percentages.
    Salary,
    /// Other taxable pay (bank hours): pays INSS and IRRF.
    Earning,
    /// Pay without taxes (daycare and remote-work allowances).
    TaxFree,
    /// A deduction: fixed or a percentage of the salary.
    Deduction,
    /// Computed INSS.
    Inss,
    /// Computed IRRF.
    Irrf,
    /// The advance on the 15th, a percentage of the salary, paid apart.
    Advance,
}

impl PayKind {
    pub const ALL: [PayKind; 7] = [
        PayKind::Salary,
        PayKind::Earning,
        PayKind::TaxFree,
        PayKind::Deduction,
        PayKind::Inss,
        PayKind::Irrf,
        PayKind::Advance,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PayKind::Salary => "salary",
            PayKind::Earning => "earning",
            PayKind::TaxFree => "taxfree",
            PayKind::Deduction => "deduction",
            PayKind::Inss => "inss",
            PayKind::Irrf => "irrf",
            PayKind::Advance => "advance",
        }
    }

    pub fn parse(s: &str) -> Option<PayKind> {
        PayKind::ALL.into_iter().find(|k| k.key() == s.trim())
    }

    /// INSS and IRRF are computed, so they need no amount.
    pub fn computed(self) -> bool {
        matches!(self, PayKind::Inss | PayKind::Irrf)
    }
}

/// A fixed amount or a percentage of the salary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amount {
    Fixed(Money),
    Percent(f64),
}

impl Amount {
    pub fn parse(s: &str) -> Option<Amount> {
        let t = s.trim();
        if let Some(p) = t.strip_suffix('%') {
            return p.trim().replace(',', ".").parse::<f64>().ok().filter(|p| p.is_finite()).map(Amount::Percent);
        }
        Money::parse(t).map(Amount::Fixed)
    }

    pub fn to_file(self) -> String {
        match self {
            Amount::Fixed(m) => m.to_file(),
            Amount::Percent(p) => format!("{}%", trim_float(p)),
        }
    }

    pub fn of(self, salary: Money) -> Money {
        match self {
            Amount::Fixed(m) => m,
            Amount::Percent(p) => salary.times_round(p / 100.0),
        }
    }
}

pub fn trim_float(p: f64) -> String {
    let s = format!("{p:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub struct PayRow {
    pub name: String,
    pub kind: PayKind,
    pub amount: Option<Amount>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bill {
    pub name: String,
    pub amount: Money,
    pub due: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub name: String,
    pub due: Option<u8>,
}

/// A card charge that repeats into every month it covers: an instalment plan (`months` set)
/// or a subscription (`months` empty, no end).
#[derive(Debug, Clone, PartialEq)]
pub struct Fixed {
    pub card: String,
    pub name: String,
    pub amount: Money,
    pub start: Ym,
    pub months: Option<u32>,
    pub owed_by: String,
    /// Percentage the person owes; 100 when empty.
    pub share: Option<f64>,
    /// Paid off in advance: no longer on the card bill, but the person still pays back monthly.
    pub prepaid: bool,
}

impl Fixed {
    /// The instalment number in `ym` (1-based), if the charge covers that month.
    pub fn instalment(&self, ym: Ym) -> Option<u32> {
        let n = self.start.until(ym);
        if n < 0 {
            return None;
        }
        match self.months {
            Some(total) if n >= total as i64 => None,
            _ => Some(n as u32 + 1),
        }
    }

    pub fn active(&self, ym: Ym) -> bool {
        self.instalment(ym).is_some()
    }

    pub fn last(&self) -> Option<Ym> {
        self.months.map(|m| self.start.plus(m as i64 - 1))
    }
}

/// A vacation: `days` off from `start`, `sold` days sold back (abono pecuniário), and the 13º
/// 1st part paid with it (`advance13`: an amount, `50%` of the salary, or none).
#[derive(Debug, Clone, PartialEq)]
pub struct Vacation {
    pub start: Date,
    pub days: u32,
    pub sold: u32,
    pub advance13: Option<Amount>,
}

impl Vacation {
    /// Vacation pay comes two days before the vacation starts.
    pub fn pay_date(&self) -> Date {
        self.start.plus_days(-2)
    }

    pub fn days_in(&self, ym: Ym) -> u32 {
        self.start.overlap(self.days, ym)
    }

    pub fn end(&self) -> Date {
        self.start.plus_days(self.days as i64 - 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// Money left over from the previous month; no amount means "carry its FREE".
    Carry,
    Income,
    /// A recurring bill copied from the template.
    Bill,
    OneOff,
    /// Listed but left out of FREE.
    Maybe,
    /// The month's own spending on a card.
    Spend,
    /// Marks a card's bill as paid (the amount is computed).
    CardBill,
    /// Marks a person's repayment as received (the amount is computed).
    Repay,
    /// A bonus paid with the month's salary; the amount is the gross.
    Bonus,
    /// Marks a computed payroll line (Advance, Salary, Vacation pay, 13º) as received.
    Received,
    /// The month is closed; the amount is what went to savings.
    Close,
    /// A computed line written down when the month was closed; `of` says which.
    Frozen,
}

impl EntryKind {
    pub const ALL: [EntryKind; 12] = [
        EntryKind::Carry,
        EntryKind::Income,
        EntryKind::Bill,
        EntryKind::OneOff,
        EntryKind::Maybe,
        EntryKind::Spend,
        EntryKind::CardBill,
        EntryKind::Repay,
        EntryKind::Bonus,
        EntryKind::Received,
        EntryKind::Close,
        EntryKind::Frozen,
    ];

    pub fn key(self) -> &'static str {
        match self {
            EntryKind::Carry => "carry",
            EntryKind::Income => "income",
            EntryKind::Bill => "bill",
            EntryKind::OneOff => "oneoff",
            EntryKind::Maybe => "maybe",
            EntryKind::Spend => "spend",
            EntryKind::CardBill => "cardbill",
            EntryKind::Repay => "repay",
            EntryKind::Bonus => "bonus",
            EntryKind::Received => "received",
            EntryKind::Close => "close",
            EntryKind::Frozen => "frozen",
        }
    }

    pub fn parse(s: &str) -> Option<EntryKind> {
        EntryKind::ALL.into_iter().find(|k| k.key() == s.trim())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub kind: EntryKind,
    pub name: String,
    pub amount: Option<Money>,
    pub due: Option<u8>,
    pub paid: bool,
    pub card: String,
    pub owed_by: String,
    pub share: Option<f64>,
    /// For a frozen line, what it froze (`payroll`, `bonus`, `cardbill`, `repay`, `carry`);
    /// written in the `pay` column.
    pub of: String,
}

impl Entry {
    pub fn new(kind: EntryKind, name: &str, amount: Option<Money>) -> Entry {
        Entry {
            kind,
            name: name.to_string(),
            amount,
            due: None,
            paid: false,
            card: String::new(),
            owed_by: String::new(),
            share: None,
            of: String::new(),
        }
    }
}

/// Money put into or taken out of savings by hand (closing a month saves through its `close`
/// line instead).
#[derive(Debug, Clone, PartialEq)]
pub struct Saving {
    pub month: Ym,
    pub amount: Money,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    pub dependants: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Data {
    pub settings: Settings,
    pub payslip: Vec<PayRow>,
    pub bills: Vec<Bill>,
    pub cards: Vec<Card>,
    pub fixed: Vec<Fixed>,
    pub vacations: Vec<Vacation>,
    pub months: BTreeMap<Ym, Vec<Entry>>,
    /// Each month's own copy of the payslip, taken when the month is created.
    pub pays: BTreeMap<Ym, Vec<PayRow>>,
    pub savings: Vec<Saving>,
}

impl Default for Data {
    /// A new data folder: an empty payslip model with the computed rows in place.
    fn default() -> Data {
        let row = |name: &str, kind, amount| PayRow { name: name.into(), kind, amount };
        Data {
            settings: Settings::default(),
            payslip: vec![
                row("Salary", PayKind::Salary, Some(Amount::Fixed(Money::ZERO))),
                row("INSS", PayKind::Inss, None),
                row("IRRF", PayKind::Irrf, None),
                row("Advance", PayKind::Advance, Some(Amount::Percent(40.0))),
            ],
            bills: Vec::new(),
            cards: Vec::new(),
            fixed: Vec::new(),
            vacations: Vec::new(),
            months: BTreeMap::new(),
            pays: BTreeMap::new(),
            savings: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------------------
// CSV reading and writing

struct Table {
    header: Vec<String>,
    rows: Vec<csv::StringRecord>,
}

impl Table {
    fn read(path: &Path) -> Result<Option<Table>> {
        let file = match fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        let mut r = csv::ReaderBuilder::new().flexible(true).from_reader(file);
        let header = r.headers()?.iter().map(|h| h.trim().to_lowercase()).collect();
        let rows = r.records().collect::<std::result::Result<Vec<_>, _>>()
            .with_context(|| format!("reading {}", path.display()))?;
        Ok(Some(Table { header, rows }))
    }

    fn get<'a>(&self, row: &'a csv::StringRecord, col: &str) -> &'a str {
        self.header
            .iter()
            .position(|h| h == col)
            .and_then(|i| row.get(i))
            .map(str::trim)
            .unwrap_or("")
    }
}

fn opt_money(s: &str, what: &str) -> Result<Option<Money>> {
    if s.is_empty() {
        return Ok(None);
    }
    match Money::parse(s) {
        Some(m) => Ok(Some(m)),
        None => bail!("bad amount {s:?} in {what}"),
    }
}

fn opt_day(s: &str) -> Option<u8> {
    s.parse::<u8>().ok().filter(|d| (1..=31).contains(d))
}

fn opt_pct(s: &str) -> Option<f64> {
    s.trim_end_matches('%').replace(',', ".").parse::<f64>().ok().filter(|p| p.is_finite())
}

fn yes(s: &str) -> bool {
    matches!(s.to_lowercase().as_str(), "yes" | "y" | "true" | "1")
}

fn day_str(d: Option<u8>) -> String {
    d.map(|d| d.to_string()).unwrap_or_default()
}

fn pct_str(p: Option<f64>) -> String {
    p.map(trim_float).unwrap_or_default()
}

fn money_str(m: Option<Money>) -> String {
    m.map(Money::to_file).unwrap_or_default()
}

fn write_csv(header: &[&str], rows: Vec<Vec<String>>) -> String {
    let mut w = csv::WriterBuilder::new().terminator(csv::Terminator::Any(b'\n')).from_writer(Vec::new());
    w.write_record(header).expect("in-memory write");
    for r in rows {
        w.write_record(&r).expect("in-memory write");
    }
    String::from_utf8(w.into_inner().expect("in-memory flush")).expect("utf-8")
}

pub const MONTHS_DIR: &str = "months";

/// The month a file in `months/` holds: only canonical names (`2026-07`), so a stray
/// `2026-7.csv` is never read as a second copy of July.
fn month_of(stem: &str) -> Option<Ym> {
    Ym::parse(stem).filter(|ym| ym.to_string() == stem)
}

/// Replace `path` with `text` in one step: write a hidden temporary file next to it, flush it
/// to the disk, then rename it over the old file, so a crash or a sync never sees half a file.
fn write_atomic(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        // The rename itself is kept once the folder is flushed too.
        if let Some(parent) = path.parent()
            && let Ok(d) = fs::File::open(parent)
        {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.with_context(|| format!("writing {}", path.display()))
}

impl Data {
    pub fn load(dir: &Path) -> Result<Data> {
        let mut data = Data::default();
        if let Some(t) = Table::read(&dir.join("settings.csv"))? {
            for r in &t.rows {
                if t.get(r, "key") == "dependants" {
                    data.settings.dependants = t.get(r, "value").parse().unwrap_or(0);
                }
            }
        }
        if let Some(t) = Table::read(&dir.join("payslip.csv"))? {
            data.payslip = t
                .rows
                .iter()
                .map(|r| {
                    let kind = PayKind::parse(t.get(r, "kind"))
                        .with_context(|| format!("unknown payslip kind {:?}", t.get(r, "kind")))?;
                    let a = t.get(r, "amount");
                    let amount = if a.is_empty() {
                        None
                    } else {
                        Some(Amount::parse(a).with_context(|| format!("bad payslip amount {a:?}"))?)
                    };
                    Ok(PayRow { name: t.get(r, "name").to_string(), kind, amount })
                })
                .collect::<Result<_>>()?;
        }
        if let Some(t) = Table::read(&dir.join("bills.csv"))? {
            data.bills = t
                .rows
                .iter()
                .map(|r| {
                    Ok(Bill {
                        name: t.get(r, "name").to_string(),
                        amount: opt_money(t.get(r, "amount"), "bills.csv")?.unwrap_or_default(),
                        due: opt_day(t.get(r, "due")),
                    })
                })
                .collect::<Result<_>>()?;
        }
        if let Some(t) = Table::read(&dir.join("cards.csv"))? {
            data.cards = t
                .rows
                .iter()
                .map(|r| Card { name: t.get(r, "name").to_string(), due: opt_day(t.get(r, "due")) })
                .collect();
        }
        if let Some(t) = Table::read(&dir.join("fixed.csv"))? {
            data.fixed = t
                .rows
                .iter()
                .map(|r| {
                    let start = Ym::parse(t.get(r, "start"))
                        .with_context(|| format!("bad start month {:?} in fixed.csv", t.get(r, "start")))?;
                    Ok(Fixed {
                        card: t.get(r, "card").to_string(),
                        name: t.get(r, "name").to_string(),
                        amount: opt_money(t.get(r, "amount"), "fixed.csv")?.unwrap_or_default(),
                        start,
                        months: t.get(r, "months").parse().ok().filter(|m| *m > 0),
                        owed_by: t.get(r, "owed_by").to_string(),
                        share: opt_pct(t.get(r, "share")),
                        prepaid: yes(t.get(r, "prepaid")),
                    })
                })
                .collect::<Result<_>>()?;
        }
        if let Some(t) = Table::read(&dir.join("vacations.csv"))? {
            data.vacations = t
                .rows
                .iter()
                .map(|r| {
                    let start = Date::parse(t.get(r, "start"))
                        .with_context(|| format!("bad start date {:?} in vacations.csv", t.get(r, "start")))?;
                    let a = t.get(r, "advance13");
                    Ok(Vacation {
                        start,
                        days: t.get(r, "days").parse().unwrap_or(0),
                        sold: t.get(r, "sold").parse().unwrap_or(0),
                        advance13: if a.is_empty() { None } else { Some(Amount::parse(a).context("bad advance13 in vacations.csv")?) },
                    })
                })
                .collect::<Result<_>>()?;
        }
        if let Some(t) = Table::read(&dir.join("savings.csv"))? {
            data.savings = t
                .rows
                .iter()
                .map(|r| {
                    let month = Ym::parse(t.get(r, "month"))
                        .with_context(|| format!("bad month {:?} in savings.csv", t.get(r, "month")))?;
                    Ok(Saving {
                        month,
                        amount: opt_money(t.get(r, "amount"), "savings.csv")?.unwrap_or_default(),
                        note: t.get(r, "note").to_string(),
                    })
                })
                .collect::<Result<_>>()?;
        }
        let mdir = dir.join(MONTHS_DIR);
        if mdir.is_dir() {
            for e in fs::read_dir(&mdir)? {
                let path = e?.path();
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
                if path.extension().and_then(|s| s.to_str()) != Some("csv") {
                    continue;
                }
                let Some(ym) = month_of(stem) else { continue };
                // Gone between the listing and the read (a sync replacing it): skip it.
                let Some(t) = Table::read(&path)? else { continue };
                let what = format!("months/{stem}.csv");
                let mut pay = Vec::new();
                for r in t.rows.iter().filter(|r| t.get(r, "kind") == "pay") {
                    let kind = PayKind::parse(t.get(r, "pay"))
                        .with_context(|| format!("unknown pay kind {:?} in {what}", t.get(r, "pay")))?;
                    let a = t.get(r, "amount");
                    let amount = if a.is_empty() { None } else { Some(Amount::parse(a).with_context(|| format!("bad amount {a:?} in {what}"))?) };
                    pay.push(PayRow { name: t.get(r, "name").to_string(), kind, amount });
                }
                if !pay.is_empty() {
                    data.pays.insert(ym, pay);
                }
                let entries = t
                    .rows
                    .iter()
                    .filter(|r| t.get(r, "kind") != "pay")
                    .map(|r| {
                        let kind = EntryKind::parse(t.get(r, "kind"))
                            .with_context(|| format!("unknown kind {:?} in {what}", t.get(r, "kind")))?;
                        Ok(Entry {
                            kind,
                            name: t.get(r, "name").to_string(),
                            amount: opt_money(t.get(r, "amount"), &what)?,
                            due: opt_day(t.get(r, "due")),
                            paid: yes(t.get(r, "paid")),
                            card: t.get(r, "card").to_string(),
                            owed_by: t.get(r, "owed_by").to_string(),
                            share: opt_pct(t.get(r, "share")),
                            of: if kind == EntryKind::Frozen { t.get(r, "pay").to_string() } else { String::new() },
                        })
                    })
                    .collect::<Result<_>>()?;
                data.months.insert(ym, entries);
            }
        }
        Ok(data)
    }

    /// Every file of the folder with its full contents, relative to the folder.
    pub fn files(&self) -> Vec<(PathBuf, String)> {
        let mut out = vec![
            (
                "settings.csv".into(),
                write_csv(&["key", "value"], vec![vec!["dependants".into(), self.settings.dependants.to_string()]]),
            ),
            (
                "payslip.csv".into(),
                write_csv(
                    &["name", "kind", "amount"],
                    self.payslip
                        .iter()
                        .map(|p| vec![p.name.clone(), p.kind.key().into(), p.amount.map(Amount::to_file).unwrap_or_default()])
                        .collect(),
                ),
            ),
            (
                "bills.csv".into(),
                write_csv(
                    &["name", "amount", "due"],
                    self.bills.iter().map(|b| vec![b.name.clone(), b.amount.to_file(), day_str(b.due)]).collect(),
                ),
            ),
            (
                "cards.csv".into(),
                write_csv(&["name", "due"], self.cards.iter().map(|c| vec![c.name.clone(), day_str(c.due)]).collect()),
            ),
            (
                "fixed.csv".into(),
                write_csv(
                    &["card", "name", "amount", "start", "months", "owed_by", "share", "prepaid"],
                    self.fixed
                        .iter()
                        .map(|f| {
                            vec![
                                f.card.clone(),
                                f.name.clone(),
                                f.amount.to_file(),
                                f.start.to_string(),
                                f.months.map(|m| m.to_string()).unwrap_or_default(),
                                f.owed_by.clone(),
                                pct_str(f.share),
                                if f.prepaid { "yes".into() } else { String::new() },
                            ]
                        })
                        .collect(),
                ),
            ),
            (
                "vacations.csv".into(),
                write_csv(
                    &["start", "days", "sold", "advance13"],
                    self.vacations
                        .iter()
                        .map(|v| {
                            vec![
                                v.start.to_string(),
                                v.days.to_string(),
                                v.sold.to_string(),
                                v.advance13.map(Amount::to_file).unwrap_or_default(),
                            ]
                        })
                        .collect(),
                ),
            ),
            (
                "savings.csv".into(),
                write_csv(
                    &["month", "amount", "note"],
                    self.savings.iter().map(|s| vec![s.month.to_string(), s.amount.to_file(), s.note.clone()]).collect(),
                ),
            ),
        ];
        for (ym, entries) in &self.months {
            let pay_rows = self.pays.get(ym).into_iter().flatten().map(|p| {
                let mut row = vec![String::new(); 9];
                row[0] = "pay".into();
                row[1] = p.name.clone();
                row[2] = p.amount.map(Amount::to_file).unwrap_or_default();
                row[8] = p.kind.key().into();
                row
            });
            out.push((
                Path::new(MONTHS_DIR).join(format!("{ym}.csv")),
                write_csv(
                    &["kind", "name", "amount", "due", "paid", "card", "owed_by", "share", "pay"],
                    pay_rows.chain(entries
                        .iter()
                        .map(|e| {
                            vec![
                                e.kind.key().into(),
                                e.name.clone(),
                                money_str(e.amount),
                                day_str(e.due),
                                if e.paid { "yes".into() } else { String::new() },
                                e.card.clone(),
                                e.owed_by.clone(),
                                pct_str(e.share),
                                e.of.clone(),
                            ]
                        }))
                        .collect(),
                ),
            ));
        }
        out
    }

    /// Write the files whose contents changed, each atomically (temp file, then rename), so a
    /// sync never picks up half a file and unchanged files keep their times. Month files that
    /// are no longer in the data are removed. Returns the paths written or removed.
    pub fn save(&self, dir: &Path) -> Result<Vec<PathBuf>> {
        fs::create_dir_all(dir.join(MONTHS_DIR))?;
        let mut touched = Vec::new();
        let files = self.files();
        for (rel, text) in &files {
            let path = dir.join(rel);
            if fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
                continue;
            }
            write_atomic(&path, text)?;
            touched.push(path);
        }
        for e in fs::read_dir(dir.join(MONTHS_DIR))? {
            let path = e?.path();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            if path.extension().and_then(|s| s.to_str()) == Some("csv")
                && month_of(stem).is_some_and(|ym| !self.months.contains_key(&ym))
            {
                fs::remove_file(&path)?;
                touched.push(path);
            }
        }
        Ok(touched)
    }
}
