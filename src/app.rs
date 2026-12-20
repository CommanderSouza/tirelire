//! The application state and everything a key can do. Drawing is in `ui.rs`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use anyhow::Result;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};
use ratatui::widgets::TableState;

use crate::budget;
use crate::data::{Amount, Bill, Card, Data, Entry, EntryKind, Fixed, PayKind, PayRow, Vacation, trim_float};
use crate::date::Date;
use crate::form::{Field, FieldKind, Form, FormKey};
use crate::money::Money;
use crate::ym::Ym;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tab {
    Overview,
    Payslip,
    Card(String),
    /// One month at a time: `App::month`, changed with `[`/`]`.
    Month,
}

/// What a row of a list stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// A section heading (not selectable).
    Header(&'static str),
    Entry(usize),
    CardBill(String),
    Repay(String),
    Pay(usize),
    Bill(usize),
    Fixed(usize),
    Spend(usize),
    Month(Ym),
    /// A computed payroll payment, by its label.
    Payroll(String),
    Vacation(usize),
}

impl Target {
    pub fn is_header(&self) -> bool {
        matches!(self, Target::Header(_))
    }
}

/// What a form does when saved.
#[derive(Debug, Clone, PartialEq)]
pub enum Submit {
    Entry { ym: Ym, index: Option<usize> },
    Spend { ym: Ym, card: String, index: Option<usize> },
    Carry { ym: Ym },
    Bonus { ym: Ym, index: Option<usize> },
    Vacation { index: Option<usize> },
    Pay { index: Option<usize> },
    TemplateBill { index: Option<usize> },
    Card { name: Option<String> },
    Fixed { card: String, index: Option<usize> },
    Settings,
    NewMonth,
    Close { ym: Ym },
    Saving,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pending {
    DeleteEntry { ym: Ym, index: usize },
    DeletePay(usize),
    DeleteBill(usize),
    DeleteFixed(usize),
    DeleteCard(String),
    DeleteMonth(Ym),
    DeleteVacation(usize),
    CreateMonth(Ym),
    CopyPayslip(Ym),
    Reopen(Ym),
}

impl Pending {
    /// Deleting a card needs an explicit `y`: Enter cancels.
    pub fn explicit(&self) -> bool {
        matches!(self, Pending::DeleteCard(_))
    }
}

/// The warning shown before a card is deleted, from what `budget::card_removal` computed.
fn card_warning(card: &str, r: &budget::CardRemoval) -> String {
    let people = |v: &[(String, Money)]| v.iter().map(|(p, m)| format!("{p} {m}")).collect::<Vec<_>>().join(", ");
    let mut t = format!("Delete card {card:?}?\n\n");
    t += &format!(
        "Removed: {} fixed charge(s) (they stop in every month), and in the open months {} instalment(s) and {} spend line(s), {} of bills.\n",
        r.charges, r.instalments, r.spend_lines, r.bills
    );
    if r.repayments.is_empty() {
        t += "No repayment is lost.\n";
    } else {
        t += &format!("Repayments owed to you that disappear with them: {}.\n", people(&r.repayments));
    }
    if r.closed > 0 {
        t += &format!("{} closed month(s) are not changed and keep {} of bills", r.closed, r.closed_bills);
        if !r.closed_repayments.is_empty() {
            t += &format!(" and the repayments {}", people(&r.closed_repayments));
        }
        t += ".\n";
    }
    t + "\ny deletes, n or Enter cancels."
}

pub enum Overlay {
    None,
    Form(Form<Submit>),
    Confirm { message: String, action: Pending },
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Good,
    Bad,
}

/// A clickable region and the key it stands for.
#[derive(Debug, Clone)]
pub enum Click {
    Key(KeyCode),
    Tab(usize),
    Row { panel: usize, row: usize },
    Panel(usize),
}

pub struct App {
    pub dir: PathBuf,
    pub data: Data,
    undo: Vec<Data>,
    pub tab: Tab,
    /// The month the Month and card tabs show.
    pub month: Ym,
    pub focus: usize,
    pub tables: [TableState; 3],
    pub overlay: Overlay,
    pub filter: Option<String>,
    pub filtering: bool,
    pub notice: Option<(String, Tone)>,
    pub clicks: Vec<(Rect, Click)>,
    pub quit: bool,
    /// What the files on disk looked like when last read or written (time and size).
    stamps: BTreeMap<PathBuf, (SystemTime, u64)>,
    /// Why the folder could not be read; changes wait until it can be read again, so the
    /// unreadable files are never overwritten with older data.
    blocked: Option<String>,
}

const UNDO_DEPTH: usize = 50;

impl App {
    pub fn new(dir: PathBuf) -> Result<App> {
        let data = Data::load(&dir)?;
        let today = Ym::today();
        let (tab, month) = if data.months.contains_key(&today) {
            (Tab::Month, today)
        } else {
            data.months.keys().next_back().map(|m| (Tab::Month, *m)).unwrap_or((Tab::Overview, today))
        };
        let mut app = App {
            dir,
            data,
            undo: Vec::new(),
            tab,
            month,
            focus: 0,
            tables: [TableState::default(), TableState::default(), TableState::default()],
            overlay: Overlay::None,
            filter: None,
            filtering: false,
            notice: None,
            clicks: Vec::new(),
            quit: false,
            stamps: BTreeMap::new(),
            blocked: None,
        };
        app.stamps = app.scan();
        app.reset_selection();
        Ok(app)
    }

    // ------------------------------------------------------------------ files

    fn scan(&self) -> BTreeMap<PathBuf, (SystemTime, u64)> {
        let mut out = BTreeMap::new();
        let mut add = |p: PathBuf| {
            if let Ok(m) = std::fs::metadata(&p)
                && let Ok(t) = m.modified()
            {
                out.insert(p, (t, m.len()));
            }
        };
        for f in ["settings.csv", "payslip.csv", "bills.csv", "cards.csv", "fixed.csv", "vacations.csv", "savings.csv"] {
            add(self.dir.join(f));
        }
        if let Ok(rd) = std::fs::read_dir(self.dir.join(crate::data::MONTHS_DIR)) {
            for e in rd.flatten() {
                if e.path().extension().is_some_and(|x| x == "csv") {
                    add(e.path());
                }
            }
        }
        out
    }

    /// Reload when another program (Navette, the phone app) changed the files. Waits while a
    /// form or a question is open, since they point at rows of the data they were opened on.
    pub fn poll_files(&mut self) {
        if matches!(self.overlay, Overlay::Form(_) | Overlay::Confirm { .. }) {
            return;
        }
        if self.scan() != self.stamps {
            self.reload();
        }
    }

    /// Read the folder again. Returns false when it could not be read.
    fn reload(&mut self) -> bool {
        self.stamps = self.scan();
        match Data::load(&self.dir) {
            Ok(d) => {
                let was_blocked = self.blocked.take().is_some();
                if d != self.data {
                    self.data = d;
                    self.undo.clear();
                    self.fix_tab();
                    self.notify("Reloaded: the files changed on disk", Tone::Info);
                } else if was_blocked {
                    self.notify("The files can be read again", Tone::Good);
                }
                true
            }
            Err(e) => {
                let msg = format!("Could not read the files ({e:#}); changes wait until they can be read");
                self.blocked = Some(msg.clone());
                self.notify(msg, Tone::Bad);
                false
            }
        }
    }

    /// Whether a change may be saved now. When the files changed on disk since they were
    /// read, saving would overwrite the other program's change (or remove the months it
    /// created), so the folder is read again instead and the change is dropped.
    fn can_save(&mut self) -> bool {
        if self.scan() != self.stamps {
            if self.reload() {
                self.notify("The files changed on disk, so that change was not made; they are reloaded, please do it again", Tone::Bad);
            }
            return false;
        }
        if let Some(msg) = self.blocked.clone() {
            self.notify(msg, Tone::Bad);
            return false;
        }
        true
    }

    /// Apply a change: keep the old data for undo, then save. Returns false when the change
    /// was not made (see `can_save`).
    fn change(&mut self, f: impl FnOnce(&mut Data)) -> bool {
        if !self.can_save() {
            return false;
        }
        let before = self.data.clone();
        f(&mut self.data);
        if self.data == before {
            return true;
        }
        self.undo.push(before);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.save();
        true
    }

    fn save(&mut self) {
        // The stamps follow the disk either way: after a failed save the next change writes
        // every file that still differs.
        let result = self.data.save(&self.dir);
        self.stamps = self.scan();
        if let Err(e) = result {
            self.notify(format!("Could not save: {e:#}"), Tone::Bad);
        }
    }

    fn undo(&mut self) {
        if !self.undo.is_empty() && !self.can_save() {
            return;
        }
        match self.undo.pop() {
            Some(d) => {
                self.data = d;
                self.save();
                self.fix_tab();
                self.notify("Undone", Tone::Info);
            }
            None => self.notify("Nothing to undo", Tone::Info),
        }
    }

    pub fn notify(&mut self, text: impl Into<String>, tone: Tone) {
        self.notice = Some((text.into(), tone));
    }

    // ------------------------------------------------------------------ tabs

    pub fn tabs(&self) -> Vec<Tab> {
        let mut t = vec![Tab::Overview, Tab::Month, Tab::Payslip];
        t.extend(self.data.cards.iter().map(|c| Tab::Card(c.name.clone())));
        t
    }

    pub fn tab_label(t: &Tab) -> String {
        match t {
            Tab::Overview => "Overview".into(),
            Tab::Payslip => "Payslip".into(),
            Tab::Card(name) => name.clone(),
            Tab::Month => "Month".into(),
        }
    }

    fn set_tab(&mut self, t: Tab) {
        if t != self.tab {
            self.tab = t;
            self.focus = 0;
            self.filter = None;
            self.reset_selection();
        }
    }

    /// After a reload or undo the current tab may be gone.
    fn fix_tab(&mut self) {
        if !self.tabs().contains(&self.tab) {
            self.tab = Tab::Overview;
            self.focus = 0;
        }
        for p in 0..3 {
            self.clamp(p);
        }
    }

    fn step_tab(&mut self, step: i64) {
        let tabs = self.tabs();
        let i = tabs.iter().position(|t| *t == self.tab).unwrap_or(0) as i64;
        let n = tabs.len() as i64;
        self.set_tab(tabs[(i + step).rem_euclid(n) as usize].clone());
    }

    pub fn panels(&self) -> usize {
        match self.tab {
            Tab::Overview | Tab::Month => 1,
            Tab::Card(_) => 2,
            Tab::Payslip => 3,
        }
    }

    // ------------------------------------------------------------------ rows

    fn matches(&self, name: &str) -> bool {
        match &self.filter {
            Some(f) if !f.is_empty() => name.to_lowercase().contains(&f.to_lowercase()),
            _ => true,
        }
    }

    /// The selectable targets of a panel, in display order (headers included).
    pub fn targets(&self, panel: usize) -> Vec<Target> {
        let d = &self.data;
        match (&self.tab, panel) {
            (Tab::Overview, _) => self.overview_months().into_iter().map(Target::Month).collect(),
            (Tab::Payslip, 0) => (0..d.payslip.len()).filter(|&i| self.matches(&d.payslip[i].name)).map(Target::Pay).collect(),
            (Tab::Payslip, 1) => (0..d.bills.len()).filter(|&i| self.matches(&d.bills[i].name)).map(Target::Bill).collect(),
            (Tab::Payslip, _) => (0..d.vacations.len()).map(Target::Vacation).collect(),
            (Tab::Card(card), 0) => (0..d.fixed.len())
                .filter(|&i| d.fixed[i].card == *card && self.matches(&d.fixed[i].name))
                .map(Target::Fixed)
                .collect(),
            (Tab::Card(card), _) => d
                .months
                .get(&self.month)
                .map(|es| {
                    (0..es.len())
                        .filter(|&i| es[i].kind == EntryKind::Spend && es[i].card == *card && self.matches(&es[i].name))
                        .map(Target::Spend)
                        .collect()
                })
                .unwrap_or_default(),
            (Tab::Month, _) => self.month_targets(self.month),
        }
    }

    fn month_targets(&self, ym: Ym) -> Vec<Target> {
        let Some(entries) = self.data.months.get(&ym) else { return Vec::new() };
        let of = |k: EntryKind| -> Vec<Target> {
            (0..entries.len()).filter(|&i| entries[i].kind == k && self.matches(&entries[i].name)).map(Target::Entry).collect()
        };
        let mut income = of(EntryKind::Carry);
        let pay = budget::month_pay(&self.data, ym);
        for l in budget::pay_lines(&self.data, ym, &pay) {
            if self.matches(&l.label) {
                income.push(Target::Payroll(l.label));
            }
        }
        income.extend(of(EntryKind::Bonus));
        income.extend(of(EntryKind::Income));
        for r in budget::repayments(&self.data, ym, entries) {
            if self.matches(&r.person) {
                income.push(Target::Repay(r.person));
            }
        }
        let mut bills = of(EntryKind::Bill);
        for c in budget::card_bills(&self.data, ym, entries) {
            if c.total != Money::ZERO && self.matches(&c.card) {
                bills.push(Target::CardBill(c.card));
            }
        }
        let mut out = Vec::new();
        for (title, items) in [
            ("Income", income),
            ("Bills", bills),
            ("One-off payments", of(EntryKind::OneOff)),
            ("Maybe (not counted)", of(EntryKind::Maybe)),
        ] {
            if !items.is_empty() {
                out.push(Target::Header(title));
                out.extend(items);
            }
        }
        out
    }

    /// Created months, then plans up to a year after the current month.
    pub fn overview_months(&self) -> Vec<Ym> {
        let today = Ym::today();
        let first = self.data.months.keys().next().copied().unwrap_or(today).min(today);
        let last = today.plus(11).max(self.data.months.keys().next_back().copied().unwrap_or(today));
        (0..=first.until(last)).map(|i| first.plus(i)).collect()
    }

    fn selected(&self) -> Option<Target> {
        let t = self.targets(self.focus);
        self.tables[self.focus].selected().and_then(|i| t.get(i).cloned()).filter(|t| !t.is_header())
    }

    fn reset_selection(&mut self) {
        for p in 0..3 {
            self.tables[p] = TableState::default();
            let t = self.targets(p);
            let first = match self.tab {
                Tab::Overview => {
                    let today = Ym::today();
                    t.iter().position(|x| *x == Target::Month(today))
                }
                _ => None,
            }
            .or_else(|| t.iter().position(|x| !x.is_header()));
            self.tables[p].select(first);
        }
    }

    fn clamp(&mut self, panel: usize) {
        let t = self.targets(panel);
        let sel = self.tables[panel].selected().unwrap_or(0);
        if t.is_empty() {
            self.tables[panel].select(None);
            return;
        }
        let mut i = sel.min(t.len() - 1);
        while i > 0 && t[i].is_header() {
            i -= 1;
        }
        if t[i].is_header() {
            i = t.iter().position(|x| !x.is_header()).unwrap_or(0);
        }
        self.tables[panel].select(Some(i));
    }

    fn move_sel(&mut self, step: i64) {
        let t = self.targets(self.focus);
        let Some(start) = self.tables[self.focus].selected() else { return self.jump(false) };
        let (mut i, dir) = (start as i64, step.signum());
        for _ in 0..step.abs() {
            let mut j = i + dir;
            while j >= 0 && (j as usize) < t.len() && t[j as usize].is_header() {
                j += dir;
            }
            if j < 0 || j as usize >= t.len() {
                break;
            }
            i = j;
        }
        self.tables[self.focus].select(Some(i as usize));
    }

    fn jump(&mut self, end: bool) {
        let t = self.targets(self.focus);
        let pos = if end { t.iter().rposition(|x| !x.is_header()) } else { t.iter().position(|x| !x.is_header()) };
        self.tables[self.focus].select(pos);
    }

    // ------------------------------------------------------------------ keys

    pub fn key(&mut self, k: KeyEvent) {
        if !matches!(self.overlay, Overlay::None) {
            return self.overlay_key(k);
        }
        if self.filtering {
            match k.code {
                KeyCode::Esc => {
                    self.filtering = false;
                    self.filter = None;
                }
                KeyCode::Enter => self.filtering = false,
                KeyCode::Backspace => {
                    if let Some(f) = &mut self.filter {
                        f.pop();
                    }
                }
                KeyCode::Char(c) => self.filter.get_or_insert_default().push(c),
                _ => {}
            }
            self.clamp(self.focus);
            return;
        }
        self.notice = None;
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('c') if ctrl => self.quit = true,
            KeyCode::Char('?') | KeyCode::F(1) => self.overlay = Overlay::Help,
            KeyCode::Tab => self.step_tab(1),
            KeyCode::BackTab => self.step_tab(-1),
            KeyCode::Char(c @ '1'..='9') => {
                if let Some(t) = self.tabs().get(c as usize - '1' as usize) {
                    self.set_tab(t.clone());
                }
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::PageUp => self.move_sel(-10),
            KeyCode::PageDown => self.move_sel(10),
            KeyCode::Home => self.jump(false),
            KeyCode::End => self.jump(true),
            KeyCode::Right if self.panels() > 1 => self.focus = (self.focus + 1) % self.panels(),
            KeyCode::Left if self.panels() > 1 => self.focus = (self.focus + self.panels() - 1) % self.panels(),
            KeyCode::Char('[') => self.step_month(-1),
            KeyCode::Char(']') => self.step_month(1),
            KeyCode::Char('t') => self.this_month(),
            KeyCode::Char('l') => self.close_or_reopen(),
            KeyCode::Char('S') => self.saving_form(),
            KeyCode::Char('/') => {
                self.filtering = true;
                self.filter = Some(String::new());
            }
            KeyCode::Esc => self.filter = None,
            KeyCode::Char('u') => self.undo(),
            KeyCode::Char('n') => self.new_month_form(),
            KeyCode::Char('C') => self.card_form(None),
            KeyCode::Char('a') => self.add(),
            KeyCode::Enter | KeyCode::Char('e') => self.edit(),
            KeyCode::Char('d') | KeyCode::Delete => self.delete(),
            KeyCode::Char(' ') => self.toggle(),
            KeyCode::Char('b') => self.month_only(|a, ym| a.bonus_form(ym, None)),
            KeyCode::Char('v') => self.vacation_form(None),
            KeyCode::Char('p') => self.month_only(|a, ym| {
                a.overlay = Overlay::Confirm {
                    message: format!("Use the current payslip for {}?", ym.long()),
                    action: Pending::CopyPayslip(ym),
                }
            }),
            KeyCode::Char('c') => self.month_only(|a, ym| a.carry_form(ym)),
            KeyCode::Char('s') => self.settings_form(),
            KeyCode::Char('X') => self.delete_tab(),
            KeyCode::Char('E') => {
                if let Tab::Card(card) = self.tab.clone() {
                    self.card_form(Some(card));
                }
            }
            _ => {}
        }
    }

    /// The month of the Month tab, when it is created.
    fn created_month(&self) -> Option<Ym> {
        (self.tab == Tab::Month && self.data.months.contains_key(&self.month)).then_some(self.month)
    }

    fn month_only(&mut self, f: impl FnOnce(&mut App, Ym)) {
        match self.created_month() {
            Some(ym) if self.locked(ym) => {}
            Some(ym) => f(self, ym),
            None if self.tab == Tab::Month => self.ask_create(self.month),
            None => {}
        }
    }

    /// A closed month is read-only: say so and return true.
    fn locked(&mut self, ym: Ym) -> bool {
        let closed = budget::is_closed(&self.data, ym);
        if closed {
            self.notify(format!("{} is closed; l on the Month tab reopens it", ym.long()), Tone::Info);
        }
        closed
    }

    /// `l`: close the shown month (what goes to savings), or reopen it.
    fn close_or_reopen(&mut self) {
        let Some(ym) = self.created_month() else { return };
        if budget::is_closed(&self.data, ym) {
            self.overlay = Overlay::Confirm {
                message: format!("Reopen {}? Its figures follow the rules again and its savings go back.", ym.long()),
                action: Pending::Reopen(ym),
            };
            return;
        }
        let free = budget::all_totals(&self.data).remove(&ym).unwrap_or_default().free;
        let fields = vec![Field::new("To savings", FieldKind::Money { optional: true }, String::new())];
        self.open(format!("Close {} · FREE {free}; the rest carries over", ym.long()), fields, Submit::Close { ym });
    }

    /// `S`: put money into savings or take it out (a negative amount).
    fn saving_form(&mut self) {
        let fields = vec![
            Field::new("Month", FieldKind::Month, Ym::today().to_string()),
            Field::new("Amount", FieldKind::Money { optional: false }, String::new()),
            Field::new("Note", FieldKind::Text, String::new()),
        ];
        self.open(format!("Savings {} · negative takes money out", budget::savings_balance(&self.data)), fields, Submit::Saving);
    }

    fn ask_create(&mut self, ym: Ym) {
        self.overlay = Overlay::Confirm { message: format!("Create {}?", ym.long()), action: Pending::CreateMonth(ym) };
    }

    /// Show a month on the Month tab.
    fn open_month(&mut self, ym: Ym) {
        self.month = ym;
        self.set_tab(Tab::Month);
        self.filter = None;
        self.reset_selection();
    }

    /// `[`/`]`: the previous or next month on the Month and card tabs.
    fn step_month(&mut self, step: i64) {
        match self.tab {
            Tab::Card(_) => {
                self.month = self.month.plus(step);
                self.tables[1] = TableState::default();
                self.clamp(1);
            }
            Tab::Month => {
                self.month = self.month.plus(step);
                self.reset_selection();
            }
            _ => {}
        }
    }

    /// `t`: back to the current month; outside a card tab it opens the Month tab.
    fn this_month(&mut self) {
        let today = Ym::today();
        match self.tab {
            Tab::Card(_) => {
                self.month = today;
                self.tables[1] = TableState::default();
                self.clamp(1);
            }
            _ => self.open_month(today),
        }
    }

    pub fn mouse(&mut self, m: MouseEvent) {
        let pos = Position::new(m.column, m.row);
        let hit = self.clicks.iter().rev().find(|(r, _)| r.contains(pos)).map(|(_, c)| c.clone());
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Overlay::Help = self.overlay {
                    self.overlay = Overlay::None;
                    return;
                }
                match hit {
                    Some(Click::Key(code)) => self.key(KeyEvent::new(code, KeyModifiers::NONE)),
                    Some(Click::Tab(i)) if matches!(self.overlay, Overlay::None) => {
                        if let Some(t) = self.tabs().get(i) {
                            self.set_tab(t.clone());
                        }
                    }
                    Some(Click::Row { panel, row }) if matches!(self.overlay, Overlay::None) => {
                        self.focus = panel;
                        if self.targets(panel).get(row).is_some_and(|t| !t.is_header()) {
                            self.tables[panel].select(Some(row));
                        }
                    }
                    Some(Click::Panel(p)) if matches!(self.overlay, Overlay::None) => self.focus = p,
                    _ => {}
                }
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if matches!(self.overlay, Overlay::None) => {
                if let Some(Click::Row { panel, .. } | Click::Panel(panel)) = hit {
                    self.focus = panel;
                }
                self.move_sel(if m.kind == MouseEventKind::ScrollUp { -1 } else { 1 });
            }
            _ => {}
        }
    }

    fn overlay_key(&mut self, k: KeyEvent) {
        match &mut self.overlay {
            Overlay::None => {}
            Overlay::Help => self.overlay = Overlay::None,
            Overlay::Confirm { action, .. } => match k.code {
                KeyCode::Char('y') => {
                    let a = action.clone();
                    self.overlay = Overlay::None;
                    self.confirmed(a);
                }
                KeyCode::Enter if !action.explicit() => {
                    let a = action.clone();
                    self.overlay = Overlay::None;
                    self.confirmed(a);
                }
                KeyCode::Char('n') | KeyCode::Esc | KeyCode::Enter => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::Form(form) => {
                let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                match k.code {
                    KeyCode::Esc => self.overlay = Overlay::None,
                    KeyCode::Enter => {
                        if form.validate() {
                            let Overlay::Form(form) = std::mem::replace(&mut self.overlay, Overlay::None) else { unreachable!() };
                            if let Err(msg) = self.submit(&form) {
                                let mut form = form;
                                form.error = Some(msg);
                                self.overlay = Overlay::Form(form);
                            }
                        }
                    }
                    KeyCode::Up | KeyCode::BackTab => form.key(FormKey::Up),
                    KeyCode::Down | KeyCode::Tab => form.key(FormKey::Down),
                    KeyCode::Left => form.key(FormKey::Left),
                    KeyCode::Right => form.key(FormKey::Right),
                    KeyCode::Backspace => form.key(FormKey::Backspace),
                    KeyCode::Char('u') if ctrl => form.key(FormKey::Clear),
                    KeyCode::Char(c) => form.key(FormKey::Char(c)),
                    _ => {}
                }
            }
        }
    }

    // ------------------------------------------------------------------ actions

    fn add(&mut self) {
        match self.tab.clone() {
            Tab::Overview => self.new_month_form(),
            Tab::Payslip if self.focus == 0 => self.pay_form(None),
            Tab::Payslip if self.focus == 1 => self.bill_form(None),
            Tab::Payslip => self.vacation_form(None),
            Tab::Card(card) if self.focus == 0 => self.fixed_form(card, None),
            Tab::Card(_) if self.locked(self.month) => {}
            Tab::Card(card) => self.spend_form(card, None),
            Tab::Month => self.month_only(|a, ym| a.entry_form(ym, None)),
        }
    }

    fn edit(&mut self) {
        if self.tab == Tab::Month && self.created_month().is_none() {
            return self.ask_create(self.month);
        }
        if self.tab == Tab::Month && self.locked(self.month) {
            return;
        }
        let Some(t) = self.selected() else { return };
        match (self.tab.clone(), t) {
            (Tab::Overview, Target::Month(ym)) => {
                if self.data.months.contains_key(&ym) {
                    self.open_month(ym);
                } else {
                    self.ask_create(ym);
                }
            }
            (_, Target::Pay(i)) => self.pay_form(Some(i)),
            (_, Target::Bill(i)) => self.bill_form(Some(i)),
            (_, Target::Vacation(i)) => self.vacation_form(Some(i)),
            (Tab::Card(card), Target::Fixed(i)) => self.fixed_form(card, Some(i)),
            (Tab::Card(_), Target::Spend(_)) if self.locked(self.month) => {}
            (Tab::Card(card), Target::Spend(i)) => self.spend_form(card, Some(i)),
            (Tab::Month, Target::Entry(i)) => {
                let ym = self.month;
                match self.data.months[&ym][i].kind {
                    EntryKind::Carry => self.carry_form(ym),
                    EntryKind::Bonus => self.bonus_form(ym, Some(i)),
                    _ => self.entry_form(ym, Some(i)),
                }
            }
            (Tab::Month, Target::CardBill(card)) => self.set_tab(Tab::Card(card)),
            (Tab::Month, Target::Payroll(_)) => {
                self.notify("Payroll lines come from the payslip (Payslip tab, p to copy it here) and vacations (v)", Tone::Info)
            }
            (Tab::Month, Target::Repay(_)) => {
                self.notify("A repayment comes from card charges marked as owed; edit them on the card tab", Tone::Info)
            }
            _ => {}
        }
    }

    fn delete(&mut self) {
        let Some(t) = self.selected() else { return };
        if matches!(t, Target::Entry(_) | Target::Spend(_)) && self.locked(self.month) {
            return;
        }
        let (message, action) = match (&self.tab, t) {
            (Tab::Month, Target::Entry(i)) | (Tab::Card(_), Target::Spend(i)) => (
                format!("Delete {:?}?", self.data.months[&self.month][i].name),
                Pending::DeleteEntry { ym: self.month, index: i },
            ),
            (_, Target::Pay(i)) => (format!("Delete payslip line {:?}?", self.data.payslip[i].name), Pending::DeletePay(i)),
            (_, Target::Bill(i)) => (format!("Delete bill {:?} from the template?", self.data.bills[i].name), Pending::DeleteBill(i)),
            (_, Target::Fixed(i)) => (format!("Delete {:?}?", self.data.fixed[i].name), Pending::DeleteFixed(i)),
            (_, Target::Vacation(i)) => (format!("Delete the vacation from {}?", self.data.vacations[i].start.short()), Pending::DeleteVacation(i)),
            _ => return,
        };
        self.overlay = Overlay::Confirm { message, action };
    }

    /// `X`: delete the card or month of the current tab.
    fn delete_tab(&mut self) {
        let (message, action) = match &self.tab {
            Tab::Card(c) => (card_warning(c, &budget::card_removal(&self.data, c)), Pending::DeleteCard(c.clone())),
            Tab::Month if budget::is_closed(&self.data, self.month) => {
                self.locked(self.month);
                return;
            }
            Tab::Month if self.data.months.contains_key(&self.month) => {
                (format!("Delete {} and everything in it?", self.month.long()), Pending::DeleteMonth(self.month))
            }
            _ => return,
        };
        self.overlay = Overlay::Confirm { message, action };
    }

    fn confirmed(&mut self, p: Pending) {
        match p {
            Pending::DeleteEntry { ym, index } => {
                self.change(|d| {
                    if let Some(es) = d.months.get_mut(&ym) {
                        es.remove(index);
                    }
                });
            }
            Pending::DeletePay(i) => {
                self.change(|d| {
                    d.payslip.remove(i);
                });
            }
            Pending::DeleteBill(i) => {
                self.change(|d| {
                    d.bills.remove(i);
                });
            }
            Pending::DeleteFixed(i) => {
                self.change(|d| {
                    d.fixed.remove(i);
                });
            }
            Pending::DeleteCard(c) => {
                if self.change(|d| budget::remove_card(d, &c)) {
                    self.set_tab(Tab::Overview);
                }
            }
            Pending::DeleteMonth(ym) => {
                self.change(|d| {
                    d.months.remove(&ym);
                    d.pays.remove(&ym);
                });
                self.reset_selection();
            }
            Pending::DeleteVacation(i) => {
                self.change(|d| {
                    d.vacations.remove(i);
                });
            }
            Pending::CreateMonth(ym) => self.create_month(ym),
            Pending::Reopen(ym) => {
                if self.change(|d| budget::reopen(d, ym)) {
                    self.notify(format!("{} is open again", ym.long()), Tone::Info);
                }
            }
            Pending::CopyPayslip(ym) => {
                let rows = self.data.payslip.clone();
                if self.change(|d| {
                    d.pays.insert(ym, rows);
                }) {
                    self.notify(format!("{} now uses the current payslip", ym.long()), Tone::Good);
                }
            }
        }
        self.clamp(self.focus);
    }

    fn create_month(&mut self, ym: Ym) {
        if self.data.months.contains_key(&ym) {
            return self.open_month(ym);
        }
        let entries = budget::new_month(&self.data, ym);
        let rows = self.data.payslip.clone();
        if !self.change(|d| {
            d.months.insert(ym, entries);
            d.pays.insert(ym, rows);
        }) {
            return;
        }
        self.open_month(ym);
        self.notify(format!("Created {} from the payslip and the bill template", ym.long()), Tone::Good);
    }

    fn toggle(&mut self) {
        let Some(t) = self.selected() else { return };
        let Some(ym) = self.created_month() else { return };
        if self.locked(ym) {
            return;
        }
        let marker = |kind: EntryKind, name: String| {
            move |d: &mut Data| {
                let es = d.months.get_mut(&ym).expect("month exists");
                match es.iter_mut().find(|e| e.kind == kind && e.name == name) {
                    Some(e) => e.paid = !e.paid,
                    None => {
                        let mut e = Entry::new(kind, &name, None);
                        e.paid = true;
                        es.push(e);
                    }
                }
            }
        };
        match t {
            Target::Entry(i) => {
                self.change(|d| {
                    let e = &mut d.months.get_mut(&ym).expect("month exists")[i];
                    if e.kind != EntryKind::Carry {
                        e.paid = !e.paid;
                    }
                });
            }
            Target::CardBill(c) => {
                self.change(marker(EntryKind::CardBill, c));
            }
            Target::Repay(p) => {
                self.change(marker(EntryKind::Repay, p));
            }
            Target::Payroll(l) => {
                self.change(marker(EntryKind::Received, l));
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ forms

    fn open(&mut self, title: impl Into<String>, fields: Vec<Field>, submit: Submit) {
        self.overlay = Overlay::Form(Form::new(title, fields, submit));
    }

    fn entry_form(&mut self, ym: Ym, index: Option<usize>) {
        let e = index.map(|i| self.data.months[&ym][i].clone());
        let kind = e.as_ref().map(|e| e.kind.key()).unwrap_or("oneoff");
        let fields = vec![
            Field::new("Kind", FieldKind::Choice(vec!["income", "bill", "oneoff", "maybe"]), kind),
            Field::new("Name", FieldKind::Text, e.as_ref().map(|e| e.name.clone()).unwrap_or_default()),
            Field::new("Amount", FieldKind::Money { optional: false }, money_field(e.as_ref().and_then(|e| e.amount))),
            Field::new("Due day", FieldKind::Day, e.as_ref().and_then(|e| e.due).map(|d| d.to_string()).unwrap_or_default()),
        ];
        let title = if index.is_some() { format!("Edit · {}", ym.long()) } else { format!("Add to {}", ym.long()) };
        self.open(title, fields, Submit::Entry { ym, index });
    }

    fn spend_form(&mut self, card: String, index: Option<usize>) {
        let ym = self.month;
        let e = index.map(|i| self.data.months[&ym][i].clone());
        let fields = vec![
            Field::new("Name", FieldKind::Text, e.as_ref().map(|e| e.name.clone()).unwrap_or_default()),
            Field::new("Amount", FieldKind::Money { optional: false }, money_field(e.as_ref().and_then(|e| e.amount))),
            Field::new("Owed by", FieldKind::Text, e.as_ref().map(|e| e.owed_by.clone()).unwrap_or_default()),
            Field::new("Share %", FieldKind::Percent, e.as_ref().and_then(|e| e.share).map(trim_float).unwrap_or_default()),
        ];
        self.open(format!("{card} · spending in {}", ym.long()), fields, Submit::Spend { ym, card, index });
    }

    fn fixed_form(&mut self, card: String, index: Option<usize>) {
        let f = index.map(|i| self.data.fixed[i].clone());
        let fields = vec![
            Field::new("Name", FieldKind::Text, f.as_ref().map(|f| f.name.clone()).unwrap_or_default()),
            Field::new("Amount", FieldKind::Money { optional: false }, money_field(f.as_ref().map(|f| f.amount))),
            Field::new("First month", FieldKind::Month, f.as_ref().map(|f| f.start).unwrap_or(self.month).to_string()),
            Field::new("Instalments", FieldKind::Count, f.as_ref().and_then(|f| f.months).map(|m| m.to_string()).unwrap_or_default()),
            Field::new("Owed by", FieldKind::Text, f.as_ref().map(|f| f.owed_by.clone()).unwrap_or_default()),
            Field::new("Share %", FieldKind::Percent, f.as_ref().and_then(|f| f.share).map(trim_float).unwrap_or_default()),
            Field::new("Prepaid", FieldKind::Choice(vec!["no", "yes"]), if f.as_ref().is_some_and(|f| f.prepaid) { "yes" } else { "no" }),
        ];
        let title = format!("{card} · {} fixed charge", if index.is_some() { "edit" } else { "new" });
        self.open(title, fields, Submit::Fixed { card, index });
    }

    fn pay_form(&mut self, index: Option<usize>) {
        let p = index.map(|i| self.data.payslip[i].clone());
        let kinds: Vec<&'static str> = PayKind::ALL.iter().map(|k| k.key()).collect();
        let fields = vec![
            Field::new("Name", FieldKind::Text, p.as_ref().map(|p| p.name.clone()).unwrap_or_default()),
            Field::new("Kind", FieldKind::Choice(kinds), p.as_ref().map(|p| p.kind.key()).unwrap_or("deduction")),
            Field::new("Amount", FieldKind::AmountOrPercent, p.as_ref().and_then(|p| p.amount).map(amount_field).unwrap_or_default()),
        ];
        self.open("Payslip line", fields, Submit::Pay { index });
    }

    fn bill_form(&mut self, index: Option<usize>) {
        let b = index.map(|i| self.data.bills[i].clone());
        let fields = vec![
            Field::new("Name", FieldKind::Text, b.as_ref().map(|b| b.name.clone()).unwrap_or_default()),
            Field::new("Amount", FieldKind::Money { optional: false }, money_field(b.as_ref().map(|b| b.amount))),
            Field::new("Due day", FieldKind::Day, b.as_ref().and_then(|b| b.due).map(|d| d.to_string()).unwrap_or_default()),
        ];
        self.open("Monthly bill (template for new months)", fields, Submit::TemplateBill { index });
    }

    fn card_form(&mut self, name: Option<String>) {
        let c = name.as_ref().and_then(|n| self.data.cards.iter().find(|c| c.name == *n).cloned());
        let fields = vec![
            Field::new("Name", FieldKind::Text, c.as_ref().map(|c| c.name.clone()).unwrap_or_default()),
            Field::new("Due day", FieldKind::Day, c.as_ref().and_then(|c| c.due).map(|d| d.to_string()).unwrap_or_default()),
        ];
        self.open(if name.is_some() { "Edit card" } else { "New card" }, fields, Submit::Card { name });
    }

    fn carry_form(&mut self, ym: Ym) {
        let cur = self.data.months[&ym].iter().find(|e| e.kind == EntryKind::Carry).and_then(|e| e.amount);
        let fields = vec![Field::new("Amount", FieldKind::Money { optional: true }, money_field(cur))];
        self.open("Carried over (empty = last month's FREE)", fields, Submit::Carry { ym });
    }

    fn bonus_form(&mut self, ym: Ym, index: Option<usize>) {
        let e = index.map(|i| self.data.months[&ym][i].clone());
        let fields = vec![
            Field::new("Name", FieldKind::Text, e.as_ref().map(|e| e.name.clone()).unwrap_or_else(|| "Bonus".into())),
            Field::new("Gross", FieldKind::Money { optional: false }, money_field(e.as_ref().and_then(|e| e.amount))),
        ];
        self.open(format!("Bonus in {} (full value; its tax is taken with the salary)", ym.long()), fields, Submit::Bonus { ym, index });
    }

    fn vacation_form(&mut self, index: Option<usize>) {
        let v = index.map(|i| self.data.vacations[i].clone());
        let fields = vec![
            Field::new("First day", FieldKind::Date, v.as_ref().map(|v| v.start.to_string()).unwrap_or_default()),
            Field::new("Days", FieldKind::Count, v.as_ref().map(|v| v.days.to_string()).unwrap_or_else(|| "10".into())),
            Field::new("Days sold", FieldKind::Number, v.as_ref().map(|v| v.sold.to_string()).unwrap_or_default()),
            Field::new("13º 1st part", FieldKind::AmountOrPercent, v.as_ref().and_then(|v| v.advance13).map(amount_field).unwrap_or_default()),
        ];
        self.open(if index.is_some() { "Edit vacation" } else { "New vacation (13º 1st part: 50%, an amount, or empty)" }, fields, Submit::Vacation { index });
    }

    fn settings_form(&mut self) {
        let fields = vec![Field::new("Dependants", FieldKind::Number, self.data.settings.dependants.to_string())];
        self.open("Settings", fields, Submit::Settings);
    }

    fn new_month_form(&mut self) {
        let next = self.data.months.keys().next_back().map(|m| m.next()).unwrap_or_else(Ym::today);
        let fields = vec![Field::new("Month", FieldKind::Month, next.to_string())];
        self.open("New month (from the payslip and bill template)", fields, Submit::NewMonth);
    }

    fn submit(&mut self, f: &Form<Submit>) -> std::result::Result<(), String> {
        let money = |l: &str| Money::parse(f.get(l));
        let day = |l: &str| f.get(l).parse::<u8>().ok();
        let text = |l: &str| f.get(l).to_string();
        let pct = |l: &str| f.get(l).trim_end_matches('%').replace(',', ".").parse::<f64>().ok();
        match f.submit.clone() {
            Submit::Entry { ym, index } => {
                if text("Name").is_empty() {
                    return Err("Name: needed".into());
                }
                let kind = EntryKind::parse(f.get("Kind")).expect("choice");
                self.change(|d| {
                    let es = d.months.get_mut(&ym).expect("month exists");
                    let e = match index {
                        Some(i) => &mut es[i],
                        None => {
                            es.push(Entry::new(kind, "", None));
                            es.last_mut().expect("just pushed")
                        }
                    };
                    e.kind = kind;
                    e.name = text("Name");
                    e.amount = money("Amount");
                    e.due = day("Due day");
                });
            }
            Submit::Spend { ym, card, index } => {
                if text("Name").is_empty() {
                    return Err("Name: needed".into());
                }
                let fresh = budget::new_month(&self.data, ym);
                let created = !self.data.months.contains_key(&ym);
                let rows = self.data.payslip.clone();
                let done = self.change(|d| {
                    d.pays.entry(ym).or_insert(rows);
                    let es = d.months.entry(ym).or_insert(fresh);
                    let e = match index {
                        Some(i) => &mut es[i],
                        None => {
                            es.push(Entry::new(EntryKind::Spend, "", None));
                            es.last_mut().expect("just pushed")
                        }
                    };
                    e.name = text("Name");
                    e.amount = money("Amount");
                    e.card = card;
                    e.owed_by = text("Owed by");
                    e.share = pct("Share %");
                });
                if done && created {
                    self.notify(format!("Created {} for this spending", ym.long()), Tone::Good);
                }
            }
            Submit::Fixed { card, index } => {
                if text("Name").is_empty() {
                    return Err("Name: needed".into());
                }
                let item = Fixed {
                    card,
                    name: text("Name"),
                    amount: money("Amount").unwrap_or_default(),
                    start: Ym::parse(f.get("First month")).expect("validated"),
                    months: f.get("Instalments").parse().ok(),
                    owed_by: text("Owed by"),
                    share: pct("Share %"),
                    prepaid: f.get("Prepaid") == "yes",
                };
                self.change(|d| match index {
                    Some(i) => d.fixed[i] = item,
                    None => d.fixed.push(item),
                });
            }
            Submit::Pay { index } => {
                let kind = PayKind::parse(f.get("Kind")).expect("choice");
                let amount = Amount::parse(f.get("Amount"));
                if !kind.computed() && amount.is_none() {
                    return Err("Amount: needed for this kind".into());
                }
                let row = PayRow { name: text("Name"), kind, amount: if kind.computed() { None } else { amount } };
                self.change(|d| match index {
                    Some(i) => d.payslip[i] = row,
                    None => d.payslip.push(row),
                });
            }
            Submit::TemplateBill { index } => {
                if text("Name").is_empty() {
                    return Err("Name: needed".into());
                }
                let b = Bill { name: text("Name"), amount: money("Amount").unwrap_or_default(), due: day("Due day") };
                self.change(|d| match index {
                    Some(i) => d.bills[i] = b,
                    None => d.bills.push(b),
                });
            }
            Submit::Card { name } => {
                let new = text("Name");
                if new.is_empty() {
                    return Err("Name: needed".into());
                }
                if Some(&new) != name.as_ref() && self.data.cards.iter().any(|c| c.name == new) {
                    return Err("Name: a card with this name exists".into());
                }
                let due = day("Due day");
                let old = name.clone();
                let done = self.change(|d| match &old {
                    Some(old) => {
                        for c in d.cards.iter_mut().filter(|c| c.name == *old) {
                            c.name = new.clone();
                            c.due = due;
                        }
                        for f in d.fixed.iter_mut().filter(|f| f.card == *old) {
                            f.card = new.clone();
                        }
                        for e in d.months.values_mut().flatten() {
                            if e.card == *old {
                                e.card = new.clone();
                            }
                            // The paid mark, and the bill a closed month wrote down.
                            let bill = e.kind == EntryKind::CardBill || (e.kind == EntryKind::Frozen && e.of == "cardbill");
                            if bill && e.name == *old {
                                e.name = new.clone();
                            }
                        }
                    }
                    None => d.cards.push(Card { name: new.clone(), due }),
                });
                if done {
                    self.tab = Tab::Card(new);
                    self.focus = 0;
                    self.reset_selection();
                }
            }
            Submit::Carry { ym } => {
                let amount = money("Amount");
                self.change(|d| {
                    let es = d.months.get_mut(&ym).expect("month exists");
                    match es.iter_mut().find(|e| e.kind == EntryKind::Carry) {
                        Some(e) => e.amount = amount,
                        None => es.insert(0, Entry::new(EntryKind::Carry, "Carried over", amount)),
                    }
                });
            }
            Submit::Bonus { ym, index } => {
                let name = if text("Name").is_empty() { "Bonus".to_string() } else { text("Name") };
                let gross = money("Gross");
                let done = self.change(|d| {
                    let es = d.months.get_mut(&ym).expect("month exists");
                    match index {
                        Some(i) => {
                            es[i].name = name;
                            es[i].amount = gross;
                        }
                        None => es.push(Entry::new(EntryKind::Bonus, &name, gross)),
                    }
                });
                let pay = budget::month_pay(&self.data, ym);
                if let Some(b) = pay.bonuses.iter().find(|b| Some(b.gross) == gross).filter(|_| done) {
                    self.notify(format!("{}: gross {}, net {} (IRRF {})", b.name, b.gross, b.net, b.gross - b.net), Tone::Good);
                }
            }
            Submit::Vacation { index } => {
                let days: u32 = f.get("Days").parse().unwrap_or(0);
                let sold: u32 = f.get("Days sold").parse().unwrap_or(0);
                if !(5..=30).contains(&days) {
                    return Err("Days: a part has 5 to 30 days".into());
                }
                if sold > 10 {
                    return Err("Days sold: at most 10 (a third of 30)".into());
                }
                let v = Vacation {
                    start: Date::parse(f.get("First day")).expect("validated"),
                    days,
                    sold,
                    advance13: Amount::parse(f.get("13º 1st part")),
                };
                let clash = self.data.vacations.iter().enumerate().find(|(i, o)| {
                    Some(*i) != index && v.start <= o.end() && o.start <= v.end()
                });
                if let Some((_, o)) = clash {
                    return Err(format!("First day: overlaps the vacation from {} to {}", o.start.short(), o.end().short()));
                }
                if self.change(|d| {
                    match index {
                        Some(i) => d.vacations[i] = v,
                        None => d.vacations.push(v),
                    }
                    d.vacations.sort_by_key(|v| v.start);
                }) {
                        self.notify("Vacation saved: its pay and the shorter salary show in the months it touches", Tone::Good);
                }
            }
            Submit::Settings => {
                let n = f.get("Dependants").parse().unwrap_or(0);
                self.change(|d| d.settings.dependants = n);
            }
            Submit::NewMonth => self.create_month(Ym::parse(f.get("Month")).expect("validated")),
            Submit::Close { ym } => {
                let free = budget::all_totals(&self.data).remove(&ym).unwrap_or_default().free;
                let saved = money("To savings").unwrap_or_default();
                if saved < Money::ZERO {
                    return Err("To savings: not below zero".into());
                }
                if saved > free.max(Money::ZERO) {
                    return Err(format!("To savings: at most the FREE ({})", free.max(Money::ZERO)));
                }
                if self.change(|d| budget::close(d, ym, saved)) {
                    self.reset_selection();
                    self.notify(format!("{} closed: {saved} to savings, {} carries over", ym.long(), free - saved), Tone::Good);
                }
            }
            Submit::Saving => {
                let month = Ym::parse(f.get("Month")).expect("validated");
                let amount = money("Amount").unwrap_or_default();
                let note = text("Note");
                if self.change(|d| d.savings.push(crate::data::Saving { month, amount, note })) {
                    self.notify(format!("Savings now {}", budget::savings_balance(&self.data)), Tone::Good);
                }
            }
        }
        self.clamp(self.focus);
        Ok(())
    }
}

fn money_field(m: Option<Money>) -> String {
    m.map(|m| m.plain().replace('.', "")).unwrap_or_default()
}

fn amount_field(a: Amount) -> String {
    match a {
        Amount::Fixed(m) => money_field(Some(m)),
        Amount::Percent(_) => a.to_file(),
    }
}
