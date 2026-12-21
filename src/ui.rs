//! Drawing, in Rossignol's look: tabs on the main panel's top border, bordered panels, a
//! notice line and a clickable key bar at the bottom. Colors are ANSI roles, so the terminal's
//! Noctalia theme supplies them.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Cell, Clear, Paragraph, Row, Table};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Click, Overlay, Tab, Target, Tone};
use crate::budget;
use crate::data::{Amount, EntryKind, PayKind};
use crate::form::FieldKind;
use crate::money::Money;
use crate::payroll;
use crate::ym::Ym;

// Theme roles (see the TUI guide): blue accent, white quiet text, cyan selection, green good,
// yellow warning, red error.
fn accent() -> Style {
    Style::new().fg(Color::Blue)
}
fn muted() -> Style {
    Style::new().fg(Color::Gray)
}
fn good() -> Style {
    Style::new().fg(Color::Green)
}
fn warn() -> Style {
    Style::new().fg(Color::Yellow)
}
fn bad() -> Style {
    Style::new().fg(Color::Red)
}
fn selection() -> Style {
    Style::new().fg(Color::Black).bg(Color::Cyan)
}
fn signed(m: Money) -> Style {
    if m < Money::ZERO { bad() } else { good() }
}

const MARK: &str = "▌";

fn panel<'a>(title: impl Into<Line<'a>>, focused: bool) -> Block<'a> {
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(if focused { accent() } else { muted() })
        .title(title)
}

/// An amount with `R$` in a column of its own: the number is padded to a fixed width, so the
/// currency signs line up above each other.
fn amount_text(m: Money) -> String {
    format!("R$ {:>11}", m.plain())
}

fn amount_cell<'a>(m: Money, style: Style) -> Cell<'a> {
    Cell::from(Line::from(Span::styled(amount_text(m), style)).alignment(Alignment::Right))
}

fn right<'a>(text: String, style: Style) -> Cell<'a> {
    Cell::from(Line::from(Span::styled(text, style)).alignment(Alignment::Right))
}

pub fn draw(f: &mut Frame, app: &mut App) {
    app.clicks.clear();
    let area = f.area();
    let [main, notice, keys] =
        Layout::vertical([Constraint::Min(5), Constraint::Length(1), Constraint::Length(1)]).areas(area);

    let outer = Block::new().borders(Borders::ALL).border_style(accent());
    let inner = outer.inner(main);
    f.render_widget(outer, main);
    draw_tab_bar(f, app, main);

    match app.tab.clone() {
        Tab::Overview => draw_overview(f, app, inner),
        Tab::Payslip => draw_payslip(f, app, inner),
        Tab::Card(card) => draw_card(f, app, inner, &card),
        Tab::Month => {
            let ym = app.month;
            draw_month(f, app, inner, ym)
        }
    }

    draw_notice(f, app, notice);
    draw_keys(f, app, keys);

    match &app.overlay {
        Overlay::None => {}
        Overlay::Help => draw_help(f, area),
        Overlay::Confirm { message, .. } => {
            let message = message.clone();
            draw_confirm(f, app, area, &message)
        }
        Overlay::Form(_) => draw_form(f, app, area),
    }
}

/// App name at the left, tabs after it, live totals at the right, all on the top border.
fn draw_tab_bar(f: &mut Frame, app: &mut App, main: Rect) {
    let y = main.y;
    let mut x = main.x + 1;
    let max = main.right().saturating_sub(1);
    let name = " ¤ Tirelire ";
    f.render_widget(Span::styled(name, accent().add_modifier(Modifier::BOLD)), Rect::new(x, y, name.width() as u16, 1));
    x += name.width() as u16;

    let right = match &app.tab {
        Tab::Month => match budget::all_totals(&app.data).remove(&app.month) {
            Some(t) => Some(Line::from(vec![
                Span::styled(format!(" {} FREE ", app.month.short()), muted()),
                Span::styled(format!("{} ", t.free), signed(t.free)),
            ])),
            None => Some(Line::styled(format!(" {} ", app.month.short()), muted())),
        },
        Tab::Card(card) => {
            let ym = app.month;
            let empty = Vec::new();
            let entries = app.data.months.get(&ym).unwrap_or(&empty);
            let total = budget::card_bills(&app.data, ym, entries).into_iter().find(|b| b.card == *card).map(|b| b.total).unwrap_or_default();
            Some(Line::from(vec![Span::styled(format!(" Bill {} ", ym.short()), muted()), Span::styled(format!("{total} "), accent())]))
        }
        Tab::Payslip => {
            let p = payroll::month_pay(&app.data.payslip, app.data.settings.dependants, Ym::today(), &[], &[]);
            let net = p.advance + p.end;
            Some(Line::from(vec![Span::styled(" Net ", muted()), Span::styled(format!("{net} "), good())]))
        }
        Tab::Overview => {
            let s = budget::savings_balance(&app.data);
            Some(Line::from(vec![Span::styled(" Savings ", muted()), Span::styled(format!("{s} "), signed(s))]))
        }
    };
    let right_w = right.as_ref().map(|l| l.width() as u16).unwrap_or(0);
    let limit = max.saturating_sub(right_w + 1);

    // Keep the active tab visible: drop tabs from the front until it fits.
    let tabs = app.tabs();
    let active = tabs.iter().position(|t| *t == app.tab).unwrap_or(0);
    let widths: Vec<u16> = tabs.iter().enumerate().map(|(i, t)| format!(" {} {} ", i + 1, App::tab_label(t)).width() as u16 + 1).collect();
    let mut first = 0;
    while first < active && x + widths[first..=active].iter().sum::<u16>() > limit {
        first += 1;
    }
    if first > 0 {
        f.render_widget(Span::styled("…", muted()), Rect::new(x, y, 1, 1));
        x += 1;
    }
    for (i, t) in tabs.iter().enumerate().skip(first) {
        let label = if i < 9 { format!(" {} {} ", i + 1, App::tab_label(t)) } else { format!(" {} ", App::tab_label(t)) };
        let w = label.width() as u16;
        if x + w > limit {
            f.render_widget(Span::styled("…", muted()), Rect::new(x, y, 1, 1));
            break;
        }
        let style = if *t == app.tab { selection().add_modifier(Modifier::BOLD) } else { muted() };
        let r = Rect::new(x, y, w, 1);
        f.render_widget(Span::styled(label, style), r);
        app.clicks.push((r, Click::Tab(i)));
        x += w + 1;
    }
    if let Some(line) = right {
        f.render_widget(line, Rect::new(max.saturating_sub(right_w), y, right_w, 1));
    }
}

/// Render a table of rows in a panel and publish its click targets.
#[allow(clippy::too_many_arguments)]
fn draw_rows(f: &mut Frame, app: &mut App, area: Rect, panel_index: usize, block: Block, header: Option<Row>, rows: Vec<Row>, widths: &[Constraint]) {
    let inner = block.inner(area);
    app.clicks.push((area, Click::Panel(panel_index)));
    let has_header = header.is_some();
    let count = rows.len();
    let mut table = Table::new(rows, widths.to_vec())
        .block(block)
        .column_spacing(1)
        .row_highlight_style(if app.focus == panel_index { selection() } else { Style::new().add_modifier(Modifier::REVERSED) })
        .highlight_symbol(Span::styled(MARK, accent()));
    if let Some(h) = header {
        table = table.header(h.style(muted().add_modifier(Modifier::BOLD)));
    }
    f.render_stateful_widget(table, area, &mut app.tables[panel_index]);
    let top = inner.y + has_header as u16;
    let offset = app.tables[panel_index].offset();
    let visible = inner.height.saturating_sub(has_header as u16) as usize;
    for row in offset..count.min(offset + visible) {
        let r = Rect::new(inner.x, top + (row - offset) as u16, inner.width, 1);
        app.clicks.push((r, Click::Row { panel: panel_index, row }));
    }
    // A scroll thumb on the right border when the list is longer than the panel.
    if count > visible && visible > 0 && area.width > 2 {
        let track = visible as u16;
        let pos = (offset * (track as usize - 1) / (count - visible).max(1)) as u16;
        f.render_widget(Span::styled("┃", accent()), Rect::new(area.right() - 1, top + pos.min(track - 1), 1, 1));
    }
    if count == 0 {
        let msg = Paragraph::new(Line::styled("Empty. Press a to add.", muted())).alignment(Alignment::Center);
        f.render_widget(msg, Rect::new(inner.x, inner.y + inner.height / 2, inner.width, 1));
    }
}

fn header_row<'a>(text: &'a str) -> Row<'a> {
    Row::new(vec![Cell::from(""), Cell::from(Span::styled(text, accent().add_modifier(Modifier::BOLD)))])
}

fn status(paid: bool) -> Cell<'static> {
    if paid { Cell::from(Span::styled("✓", good())) } else { Cell::from(Span::styled("○", warn())) }
}

fn day(d: Option<u8>) -> Cell<'static> {
    right(d.map(|d| format!("{d:>2}")).unwrap_or_default(), muted())
}

fn draw_month(f: &mut Frame, app: &mut App, area: Rect, ym: Ym) {
    let Some(entries) = app.data.months.get(&ym).cloned() else {
        let title = Span::styled(format!(" ≡ {} ", ym.long()), accent());
        let lines = vec![
            Line::from(""),
            Line::from(format!(" {} is not created yet.", ym.long())),
            Line::styled(" a or Enter creates it from the payslip and the bill template.", muted()),
            Line::styled(" [ ] change the month, t goes back to the current one.", muted()),
        ];
        f.render_widget(Paragraph::new(lines).block(panel(title, true)), area);
        return;
    };
    let totals = budget::all_totals(&app.data).remove(&ym).unwrap_or_default();
    let cards = budget::card_bills(&app.data, ym, &entries);
    let pay = budget::month_pay(&app.data, ym);
    let lines_pay = budget::pay_lines(&app.data, ym, &pay);
    let repays = budget::repayments(&app.data, ym, &entries);
    let nets = budget::bonus_nets(&app.data, ym);
    let targets = app.targets(0);
    let rows: Vec<Row> = targets
        .iter()
        .map(|t| match t {
            Target::Header(title) => header_row(title),
            Target::Payroll(label) => {
                let l = lines_pay.iter().find(|l| l.label == *label).expect("listed");
                Row::new(vec![status(l.received), Cell::from(format!("⚙ {}", l.label)), day(l.due), amount_cell(l.amount, Style::new())])
            }
            Target::Entry(i) if entries[*i].kind == EntryKind::Bonus => {
                let e = &entries[*i];
                let nth = entries[..*i].iter().filter(|x| x.kind == EntryKind::Bonus).count();
                let net = nets.get(nth).copied().unwrap_or_default();
                let name = format!("★ {} (gross {})", e.name, e.amount.unwrap_or_default());
                Row::new(vec![status(e.paid), Cell::from(name), day(Some(30)), amount_cell(net, Style::new())])
            }
            Target::Entry(i) => {
                let e = &entries[*i];
                let carry = e.kind == EntryKind::Carry;
                let amount = if carry { totals.carry } else { e.amount.unwrap_or_default() };
                let name = if carry && e.amount.is_none() { format!("{} (auto)", e.name) } else { e.name.clone() };
                let mark = if carry || e.kind == EntryKind::Maybe { Cell::from(Span::styled("·", muted())) } else { status(e.paid) };
                Row::new(vec![mark, Cell::from(name), day(e.due), amount_cell(amount, Style::new())])
            }
            Target::CardBill(c) => {
                let b = cards.iter().find(|b| b.card == *c).expect("listed");
                Row::new(vec![status(b.paid), Cell::from(format!("▭ {} card", b.card)), day(b.due), amount_cell(b.total, Style::new())])
            }
            Target::Repay(p) => {
                let r = repays.iter().find(|r| r.person == *p).expect("listed");
                Row::new(vec![status(r.received), Cell::from(format!("↩ {} pays back", r.person)), day(None), amount_cell(r.amount, Style::new())])
            }
            _ => Row::new(vec![Cell::from("")]),
        })
        .collect();

    let [list, side] = Layout::horizontal([Constraint::Min(30), Constraint::Length(38)]).areas(area);
    let widths = [Constraint::Length(1), Constraint::Min(12), Constraint::Length(3), Constraint::Length(15)];
    let mut title = vec![Span::styled(format!(" ≡ {} ", ym.long()), accent())];
    if totals.saved.is_some() {
        title.push(Span::styled("closed ", warn()));
    }
    title.push(filter_span(app));
    let title = Line::from(title);
    draw_rows(f, app, list, 0, panel(title, true), None, rows, &widths);

    // Summary and details of the selected line.
    let sel = app.tables[0].selected().and_then(|i| targets.get(i).cloned());
    let mut lines = vec![
        kv("In", totals.total_in, Style::new()),
        kv("  carried over", totals.carry, muted()),
        kv("  payroll", totals.pay, muted()),
        kv("  other income", totals.income, muted()),
        kv("  paid back", totals.repayments, muted()),
        kv("Out", totals.total_out, Style::new()),
        kv("  bills", totals.bills, muted()),
        kv("  cards", totals.cards, muted()),
        kv("  one-offs", totals.oneoffs, muted()),
        Line::from(""),
        kv("FREE", totals.free, signed(totals.free).add_modifier(Modifier::BOLD)),
        kv("Still to pay", totals.unpaid, warn()),
    ];
    if let Some(saved) = totals.saved {
        lines.push(kv("To savings", saved, good()));
        lines.push(kv("Carries over", totals.left(), signed(totals.left())));
    }
    if totals.saved.is_none() && crate::tax::tables_missing(ym) {
        lines.push(Line::styled(format!("INSS uses the {} bands", crate::tax::LAST_TABLE_YEAR), warn()));
    }
    if totals.maybe != Money::ZERO {
        lines.push(kv("Maybe", totals.maybe, muted()));
        let after = totals.free - totals.maybe;
        lines.push(kv("FREE if bought", after, signed(after)));
    }
    let gap = |lines: &mut Vec<Line<'static>>, title: String| {
        lines.push(Line::from(""));
        lines.push(Line::styled(title, accent()));
    };
    match sel {
        Some(Target::Payroll(label)) if label == "Salary" || label == "Advance" => {
            gap(&mut lines, format!("Payslip ({} days worked)", 30 - pay.vacation_days));
            lines.push(kv("  salary", pay.salary_worked, muted()));
            if pay.earnings != Money::ZERO {
                lines.push(kv("  other pay", pay.earnings, muted()));
            }
            lines.push(kv("  tax-free", pay.taxfree, muted()));
            lines.push(kv("  INSS", -pay.inss_salary, muted()));
            if pay.inss_vacation != Money::ZERO {
                lines.push(kv("  INSS vacation", -pay.inss_vacation, muted()));
            }
            let bonus_gross: Money = pay.bonuses.iter().map(|b| b.gross).sum();
            let bonus_net: Money = pay.bonuses.iter().map(|b| b.net).sum();
            lines.push(kv("  IRRF", -(pay.irrf - (bonus_gross - bonus_net)), muted()));
            lines.push(kv("  deductions", -pay.deductions_total(), muted()));
            lines.push(kv("  advance (15th)", -pay.advance, muted()));
            if !pay.receipts.is_empty() {
                let back: Money = pay.receipts.iter().map(|r| r.inss).sum();
                lines.push(kv("  receipt INSS", back, muted()));
            }
        }
        Some(Target::Payroll(label)) if label.starts_with("Vacation") => {
            for r in &pay.receipts {
                gap(&mut lines, format!("Vacation, {} days", r.days));
                lines.push(kv("  pay + ⅓", r.gross, muted()));
                lines.push(kv("  INSS", -r.inss, muted()));
                lines.push(kv("  IRRF", -r.irrf, muted()));
                if r.abono != Money::ZERO {
                    lines.push(kv(&format!("  {} days sold", r.sold), r.abono, muted()));
                }
            }
        }
        Some(Target::Payroll(label)) if label == "13º 2nd part" => {
            if let Some(t) = pay.thirteenth_second {
                gap(&mut lines, "13º salary".into());
                lines.push(kv("  gross", t.gross, muted()));
                lines.push(kv("  INSS", -t.inss, muted()));
                lines.push(kv("  IRRF", -t.irrf, muted()));
                lines.push(kv("  1st part paid", -t.first, muted()));
            }
        }
        Some(Target::Entry(i)) if entries[i].kind == EntryKind::Bonus => {
            let e = &entries[i];
            if let Some(b) = pay.bonuses.iter().find(|b| b.name == e.name && Some(b.gross) == e.amount) {
                gap(&mut lines, b.name.clone());
                lines.push(kv("  gross", b.gross, muted()));
                lines.push(kv("  IRRF on it", -(b.gross - b.net), muted()));
                lines.push(kv("  net", b.net, muted()));
            }
        }
        Some(Target::CardBill(c)) => {
            let b = cards.iter().find(|b| b.card == c).expect("listed");
            lines.push(Line::from(""));
            lines.push(Line::styled(format!("{} card", b.card), accent()));
            lines.push(kv("  fixed", b.fixed, muted()));
            lines.push(kv("  spending", b.spending, muted()));
        }
        Some(Target::Repay(p)) => {
            let r = repays.iter().find(|r| r.person == p).expect("listed");
            lines.push(Line::from(""));
            lines.push(Line::styled(format!("{} owes for", r.person), accent()));
            for (name, m) in &r.items {
                lines.push(kv(&format!("  {name}"), *m, muted()));
            }
        }
        _ => {}
    }
    f.render_widget(Paragraph::new(lines).block(panel(Span::styled(" ⓘ Summary ", muted()), false)), side);
}

fn kv(label: &str, m: Money, style: Style) -> Line<'static> {
    let label = label.to_string();
    Line::from(vec![Span::styled(format!("{label:<17}"), if style == muted() { muted() } else { Style::new() }), Span::styled(format!("{:>18}", amount_text(m)), style)])
}

fn filter_span(app: &App) -> Span<'static> {
    match &app.filter {
        Some(f) if app.filtering || !f.is_empty() => Span::styled(format!(" / {f}{} ", if app.filtering { "▏" } else { "" }), warn()),
        _ => Span::raw(""),
    }
}

fn draw_card(f: &mut Frame, app: &mut App, area: Rect, card: &str) {
    let ym = app.month;
    let [left, right_area] = Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(area);
    let fixed_rows: Vec<Row> = app
        .targets(0)
        .iter()
        .map(|t| {
            let Target::Fixed(i) = t else { return Row::new(vec![Cell::from("")]) };
            let x = &app.data.fixed[*i];
            let (when, style) = match (x.instalment(ym), x.months) {
                (Some(n), Some(total)) if x.prepaid => (format!("{n}/{total} paid"), muted()),
                (Some(n), Some(total)) => (format!("{n}/{total}"), Style::new()),
                (Some(_), None) => ("monthly".into(), Style::new()),
                (None, _) if x.start > ym => (format!("from {}", x.start.short()), muted()),
                (None, _) => ("ended".into(), muted()),
            };
            let owed = if x.owed_by.is_empty() {
                String::new()
            } else {
                format!("↩ {}{}", x.owed_by, x.share.filter(|s| *s < 100.0).map(|s| format!(" {}%", crate::data::trim_float(s))).unwrap_or_default())
            };
            Row::new(vec![
                Cell::from(""),
                Cell::from(Span::styled(x.name.clone(), style)),
                right(when, muted()),
                Cell::from(Span::styled(owed, muted())),
                amount_cell(x.amount, style),
            ])
        })
        .collect();
    let widths = [Constraint::Length(0), Constraint::Min(10), Constraint::Length(12), Constraint::Length(12), Constraint::Length(14)];
    let title = Line::from(vec![Span::styled(" ↻ Fixed charges ", if app.focus == 0 { accent() } else { muted() }), filter_span(app)]);
    draw_rows(f, app, left, 0, panel(title, app.focus == 0), None, fixed_rows, &widths);

    let empty = Vec::new();
    let entries = app.data.months.get(&ym).cloned().unwrap_or(empty);
    let spend_rows: Vec<Row> = app
        .targets(1)
        .iter()
        .map(|t| {
            let Target::Spend(i) = t else { return Row::new(vec![Cell::from("")]) };
            let e = &entries[*i];
            let owed = if e.owed_by.is_empty() { String::new() } else { format!("↩ {}", e.owed_by) };
            Row::new(vec![Cell::from(""), Cell::from(e.name.clone()), Cell::from(Span::styled(owed, muted())), amount_cell(e.amount.unwrap_or_default(), Style::new())])
        })
        .collect();
    let bill = budget::card_bills(&app.data, ym, &entries).into_iter().find(|b| b.card == card);
    let spent = bill.as_ref().map(|b| b.spending).unwrap_or_default();
    let title = Line::from(vec![
        Span::styled(format!(" ≡ Spending · {} ", ym.long()), if app.focus == 1 { accent() } else { muted() }),
        Span::styled(format!("{spent} "), muted()),
    ]);
    let widths = [Constraint::Length(0), Constraint::Min(10), Constraint::Length(10), Constraint::Length(14)];
    draw_rows(f, app, right_area, 1, panel(title, app.focus == 1), None, spend_rows, &widths);
}

fn draw_payslip(f: &mut Frame, app: &mut App, area: Rect) {
    let ym = Ym::today();
    let deps = app.data.settings.dependants;
    let p = payroll::month_pay(&app.data.payslip, deps, ym, &[], &[]);
    let [left, right_area] = Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(area);
    let [list, summary] = Layout::vertical([Constraint::Min(5), Constraint::Length(12)]).areas(left);
    let [bills_area, vac_area] = Layout::vertical([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(right_area);

    let rows: Vec<Row> = app
        .targets(0)
        .iter()
        .map(|t| {
            let Target::Pay(i) = t else { return Row::new(vec![Cell::from("")]) };
            let row = &app.data.payslip[*i];
            let value = match row.kind {
                PayKind::Inss => p.inss_total,
                PayKind::Irrf => p.irrf,
                PayKind::Advance => p.advance,
                _ => row.amount.map(|a| a.of(p.salary)).unwrap_or_default(),
            };
            let how = match (row.kind, row.amount) {
                (PayKind::Inss | PayKind::Irrf, _) => "computed".to_string(),
                (_, Some(Amount::Percent(x))) => format!("{}% of salary", crate::data::trim_float(x)),
                _ => String::new(),
            };
            let sign = match row.kind {
                PayKind::Deduction | PayKind::Inss | PayKind::Irrf => bad(),
                PayKind::Advance => muted(),
                _ => good(),
            };
            Row::new(vec![
                Cell::from(""),
                Cell::from(row.name.clone()),
                Cell::from(Span::styled(row.kind.key(), muted())),
                Cell::from(Span::styled(how, muted())),
                amount_cell(value, sign),
            ])
        })
        .collect();
    let widths = [Constraint::Length(0), Constraint::Min(10), Constraint::Length(9), Constraint::Length(14), Constraint::Length(14)];
    let title = Line::from(vec![Span::styled(" ≡ Payslip model ", if app.focus == 0 { accent() } else { muted() }), filter_span(app)]);
    draw_rows(f, app, list, 0, panel(title, app.focus == 0), None, rows, &widths);

    let t13 = crate::tax::thirteenth(p.salary, None, deps, Ym::new(ym.year, 12));
    let gross = p.salary + p.earnings + p.taxfree;
    let lines = vec![
        kv("Gross", gross, Style::new()),
        kv("  INSS", -p.inss_total, bad()),
        kv("  IRRF", -p.irrf, bad()),
        kv("  deductions", -p.deductions_total(), bad()),
        kv("Net", p.advance + p.end, good().add_modifier(Modifier::BOLD)),
        kv("  15th advance", p.advance, muted()),
        kv("  end of month", p.end, muted()),
        Line::from(vec![Span::styled(format!("{:<17}", "Dependants"), Style::new()), Span::styled(format!("{:>18}", deps), accent())]),
        kv("13º 1st part", t13.first, muted()),
        kv("13º 2nd part", t13.second, muted()),
    ];
    let tables = if crate::tax::tables_missing(ym) {
        Span::styled(format!(" ⓘ A normal month, {} INSS bands (no {} bands yet) ", crate::tax::LAST_TABLE_YEAR, ym.year), warn())
    } else {
        Span::styled(format!(" ⓘ A normal month, {} tables ", ym.year), muted())
    };
    f.render_widget(Paragraph::new(lines).block(panel(tables, false)), summary);

    let bills: Vec<Row> = app
        .targets(1)
        .iter()
        .map(|t| {
            let Target::Bill(i) = t else { return Row::new(vec![Cell::from("")]) };
            let b = &app.data.bills[*i];
            Row::new(vec![Cell::from(""), Cell::from(b.name.clone()), day(b.due), amount_cell(b.amount, Style::new())])
        })
        .collect();
    let total: Money = app.data.bills.iter().map(|b| b.amount).sum();
    let title = Line::from(vec![
        Span::styled(" ↻ Monthly bills ", if app.focus == 1 { accent() } else { muted() }),
        Span::styled(format!("{total} "), muted()),
    ]);
    let widths = [Constraint::Length(0), Constraint::Min(10), Constraint::Length(3), Constraint::Length(14)];
    draw_rows(f, app, bills_area, 1, panel(title, app.focus == 1), None, bills, &widths);

    let vacs: Vec<Row> = app
        .targets(2)
        .iter()
        .map(|t| {
            let Target::Vacation(i) = t else { return Row::new(vec![Cell::from("")]) };
            let v = &app.data.vacations[*i];
            // Valued with the payslip of the month it was paid in, when that month exists.
            let rows = budget::pay_rows(&app.data, v.pay_date().ym());
            let salary = payroll::month_pay(rows, deps, v.pay_date().ym(), &[], &[]).salary;
            let r = payroll::receipt(v, salary, deps);
            let extra = match (v.sold, v.advance13.is_some()) {
                (0, false) => String::new(),
                (s, false) => format!("{s} sold"),
                (0, true) => "+13º".into(),
                (s, true) => format!("{s} sold +13º"),
            };
            Row::new(vec![
                Cell::from(""),
                Cell::from(format!("{} – {}", v.start.short(), v.end().short())),
                right(format!("{}d", v.days), muted()),
                Cell::from(Span::styled(extra, muted())),
                amount_cell(r.net, Style::new()),
            ])
        })
        .collect();
    let title = Span::styled(" ☀ Vacations ", if app.focus == 2 { accent() } else { muted() });
    let widths = [Constraint::Length(0), Constraint::Min(23), Constraint::Length(4), Constraint::Length(12), Constraint::Length(14)];
    draw_rows(f, app, vac_area, 2, panel(title, app.focus == 2), None, vacs, &widths);
}

fn draw_overview(f: &mut Frame, app: &mut App, area: Rect) {
    let months = app.overview_months();
    let first = months[0];
    let rows_data = budget::overview(&app.data, first, months.len());
    let today = Ym::today();
    let rows: Vec<Row> = rows_data
        .iter()
        .map(|r| {
            let dim = if r.planned { muted() } else { Style::new() };
            let label = format!("{}{}", r.ym.long(), if r.ym == today { " ◂" } else { "" });
            // The month's own result leaves out what was carried in; Balance keeps it.
            let income = r.totals.total_in - r.totals.carry;
            let result = income - r.totals.total_out;
            Row::new(vec![
                Cell::from(""),
                Cell::from(Span::styled(label, if r.ym == today { accent() } else { dim })),
                Cell::from(Span::styled(
                    if r.planned { "plan" } else if r.totals.saved.is_some() { "closed" } else { "" },
                    muted(),
                )),
                amount_cell(income, dim),
                amount_cell(r.totals.total_out, dim),
                amount_cell(result, signed(result)),
                amount_cell(r.totals.free, dim),
                amount_cell(r.card_fixed, muted()),
                Cell::from(Span::styled(if r.ending.is_empty() { String::new() } else { format!("ends: {}", r.ending.join(", ")) }, muted())),
            ])
        })
        .collect();
    let header = Row::new(vec![
        Cell::from(""),
        Cell::from("Month"),
        Cell::from(""),
        right("In".into(), Style::new()),
        right("Out".into(), Style::new()),
        right("Result".into(), Style::new()),
        right("Balance".into(), Style::new()),
        right("Card fixed".into(), Style::new()),
        Cell::from("Instalments ending"),
    ]);
    let widths = [
        Constraint::Length(0),
        Constraint::Length(11),
        Constraint::Length(6),
        Constraint::Length(15),
        Constraint::Length(15),
        Constraint::Length(15),
        Constraint::Length(15),
        Constraint::Length(14),
        Constraint::Min(10),
    ];
    draw_rows(f, app, area, 0, panel(Span::styled(" ◷ Months ", accent()), true), Some(header), rows, &widths);
}

fn draw_notice(f: &mut Frame, app: &App, area: Rect) {
    if let Some((text, tone)) = &app.notice {
        let style = match tone {
            Tone::Info => muted(),
            Tone::Good => good(),
            Tone::Bad => bad(),
        };
        f.render_widget(Paragraph::new(Line::styled(format!(" {text}"), style)), area);
    }
}

fn keys_for(app: &App) -> Vec<(&'static str, &'static str, KeyCode)> {
    if app.filtering {
        return vec![("Enter", "keep filter", KeyCode::Enter), ("Esc", "clear", KeyCode::Esc)];
    }
    let mut k = vec![("Tab", "next", KeyCode::Tab)];
    match app.tab {
        Tab::Overview => {
            k.push(("Enter", "open", KeyCode::Enter));
            k.push(("n", "new month", KeyCode::Char('n')));
            k.push(("C", "new card", KeyCode::Char('C')));
            k.push(("S", "savings", KeyCode::Char('S')));
        }
        Tab::Payslip => {
            k.push(("a", "add", KeyCode::Char('a')));
            k.push(("e", "edit", KeyCode::Char('e')));
            k.push(("d", "delete", KeyCode::Char('d')));
            k.push(("←→", "panel", KeyCode::Right));
            k.push(("v", "vacation", KeyCode::Char('v')));
            k.push(("s", "dependants", KeyCode::Char('s')));
        }
        Tab::Card(_) => {
            k.push(("a", "add", KeyCode::Char('a')));
            k.push(("e", "edit", KeyCode::Char('e')));
            k.push(("d", "delete", KeyCode::Char('d')));
            k.push(("←→", "panel", KeyCode::Right));
            k.push(("[ ]", "month", KeyCode::Char(']')));
            k.push(("t", "today", KeyCode::Char('t')));
            k.push(("E", "edit card", KeyCode::Char('E')));
        }
        Tab::Month if !app.data.months.contains_key(&app.month) => {
            k.push(("Enter", "create", KeyCode::Enter));
            k.push(("[ ]", "month", KeyCode::Char(']')));
            k.push(("t", "today", KeyCode::Char('t')));
        }
        Tab::Month if budget::is_closed(&app.data, app.month) => {
            k.push(("l", "reopen", KeyCode::Char('l')));
            k.push(("[ ]", "month", KeyCode::Char(']')));
            k.push(("t", "today", KeyCode::Char('t')));
        }
        Tab::Month => {
            k.push(("a", "add", KeyCode::Char('a')));
            k.push(("Space", "paid", KeyCode::Char(' ')));
            k.push(("e", "edit", KeyCode::Char('e')));
            k.push(("d", "delete", KeyCode::Char('d')));
            k.push(("b", "bonus", KeyCode::Char('b')));
            k.push(("v", "vacation", KeyCode::Char('v')));
            k.push(("l", "close", KeyCode::Char('l')));
            k.push(("[ ]", "month", KeyCode::Char(']')));
            k.push(("t", "today", KeyCode::Char('t')));
        }
    }
    k.push(("u", "undo", KeyCode::Char('u')));
    k.push(("/", "filter", KeyCode::Char('/')));
    k.push(("?", "help", KeyCode::Char('?')));
    k.push(("q", "quit", KeyCode::Char('q')));
    k
}

fn draw_keys(f: &mut Frame, app: &mut App, area: Rect) {
    let keys = keys_for(app);
    let total: u16 = keys.iter().map(|(k, a, _)| (k.width() + a.width() + 3) as u16).sum();
    let mut x = area.x + area.width.saturating_sub(total) / 2;
    for (key, action, code) in keys {
        let w = (key.width() + action.width() + 1) as u16;
        if x + w > area.right() {
            break;
        }
        let r = Rect::new(x, area.y, w, 1);
        let line = Line::from(vec![Span::styled(key, accent().add_modifier(Modifier::BOLD)), Span::styled(format!(" {action}"), muted())]);
        f.render_widget(line, r);
        app.clicks.push((r, Click::Key(code)));
        x += w + 2;
    }
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h)
}

type HelpGroup = (&'static str, &'static [(&'static str, &'static str)]);

const HELP_LEFT: [HelpGroup; 3] = [
    ("Move", &[
        ("Tab / Shift-Tab, 1-9", "tabs"),
        ("↑ ↓ / j k", "rows"),
        ("PgUp PgDn Home End", "jump"),
        ("← →", "switch panel"),
        ("[ ] / t", "month before / after / current"),
        ("/", "filter by name (Esc clears)"),
    ]),
    ("Edit", &[
        ("a", "add here"),
        ("Enter / e", "edit; in Overview, open the month"),
        ("d / Delete", "delete the line"),
        ("Space", "paid / received"),
        ("u", "undo the last change"),
    ]),
    ("Forms and questions", &[
        ("↑ ↓ Tab Shift-Tab", "fields"),
        ("← → Space", "change a choice"),
        ("Backspace / Ctrl-U", "delete / clear the field"),
        ("Enter / Esc", "save / cancel"),
        ("y / n", "answer a question"),
    ]),
];

const HELP_RIGHT: [HelpGroup; 2] = [
    ("Months", &[
        ("n", "new month from payslip and template"),
        ("c", "set the carried-over amount"),
        ("b", "add a bonus at its full value"),
        ("v", "add a vacation (1 to 3 parts)"),
        ("p", "use the current payslip here"),
        ("l", "close (FREE to savings) or reopen"),
        ("X", "delete the shown month or card"),
    ]),
    ("Setup", &[
        ("C", "new card"),
        ("E", "edit the tab's card (name, due day)"),
        ("S", "savings: put money in or take out"),
        ("s", "dependants (IRRF)"),
        ("? / F1", "these keys"),
        ("q / Ctrl-C", "quit"),
    ]),
];

fn help_lines(groups: &[HelpGroup]) -> (Vec<Line<'static>>, u16) {
    let key_w = groups.iter().flat_map(|(_, items)| items.iter()).map(|(k, _)| k.width()).max().unwrap_or(0) + 2;
    let mut lines = Vec::new();
    let mut width = 0;
    for (g, items) in groups {
        if !lines.is_empty() {
            lines.push(Line::from(""));
        }
        lines.push(Line::styled(*g, accent().add_modifier(Modifier::BOLD)));
        for (k, a) in *items {
            width = width.max(2 + key_w + a.width());
            lines.push(Line::from(vec![Span::styled(format!("  {k:<key_w$}"), warn()), Span::raw(*a)]));
        }
    }
    (lines, width as u16)
}

fn draw_help(f: &mut Frame, area: Rect) {
    let (left, lw) = help_lines(&HELP_LEFT);
    let (right, rw) = help_lines(&HELP_RIGHT);
    let block = panel(Span::styled(" ? Keys · any key closes ", accent()), true);
    // Side by side when the terminal is wide enough, else one after the other.
    if area.width >= lw + rw + 7 {
        let h = left.len().max(right.len()) as u16 + 2;
        let r = centered(area, lw + rw + 7, h);
        f.render_widget(Clear, r);
        let inner = block.inner(r);
        f.render_widget(block, r);
        let [a, b] = Layout::horizontal([Constraint::Length(lw + 3), Constraint::Min(0)]).areas(inner);
        f.render_widget(Paragraph::new(left), a);
        f.render_widget(Paragraph::new(right), b);
    } else {
        let mut lines = left;
        lines.push(Line::from(""));
        lines.extend(right);
        let r = centered(area, lw.max(rw) + 4, lines.len() as u16 + 2);
        f.render_widget(Clear, r);
        f.render_widget(Paragraph::new(lines).block(block), r);
    }
}

/// Break `text` into lines of at most `width` columns at spaces.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.width() + 1 + word.width() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn draw_confirm(f: &mut Frame, app: &mut App, area: Rect, message: &str) {
    let w = (message.split('\n').map(|l| l.width()).max().unwrap_or(0) as u16 + 4).clamp(30, 64);
    let text: Vec<String> = message
        .split('\n')
        .flat_map(|l| if l.is_empty() { vec![String::new()] } else { wrap(l, w.saturating_sub(4).max(1) as usize) })
        .collect();
    let r = centered(area, w, text.len() as u16 + 4);
    f.render_widget(Clear, r);
    let block = panel(Span::styled(" ⚠ Confirm ", warn()), true);
    let inner = block.inner(r);
    f.render_widget(block, r);
    if inner.width < 2 || inner.height < 1 {
        return;
    }
    let body = Rect::new(inner.x + 1, inner.y, inner.width - 1, inner.height.saturating_sub(2).max(1));
    f.render_widget(Paragraph::new(text.into_iter().map(Line::from).collect::<Vec<_>>()), body);
    let y = inner.bottom() - 1;
    let yes = Rect::new(inner.x + 1, y, 5, 1).intersection(inner);
    let no = Rect::new(inner.x + 8, y, 4, 1).intersection(inner);
    f.render_widget(Line::from(vec![Span::styled("y", accent().add_modifier(Modifier::BOLD)), Span::styled(" yes", muted())]), yes);
    f.render_widget(Line::from(vec![Span::styled("n", accent().add_modifier(Modifier::BOLD)), Span::styled(" no", muted())]), no);
    app.clicks.push((yes, Click::Key(KeyCode::Char('y'))));
    app.clicks.push((no, Click::Key(KeyCode::Char('n'))));
}

fn draw_form(f: &mut Frame, app: &mut App, area: Rect) {
    let Overlay::Form(form) = &app.overlay else { return };
    let h = form.fields.len() as u16 * 2 + 5;
    let r = centered(area, (form.title.width() as u16 + 6).max(64), h);
    f.render_widget(Clear, r);
    let block = panel(Span::styled(format!(" ✎ {} ", form.title), accent()), true);
    let inner = block.inner(r);
    f.render_widget(block, r);
    let mut lines = Vec::new();
    for (i, field) in form.fields.iter().enumerate() {
        let focused = i == form.focus;
        let value = match &field.kind {
            FieldKind::Choice(opts) => format!("‹ {} ›  {}/{}", field.value, field.choice() + 1, opts.len()),
            _ => format!("{}{}", field.value, if focused { "▏" } else { "" }),
        };
        lines.push(Line::from(vec![
            Span::styled(if focused { MARK } else { " " }, accent()),
            Span::styled(format!("{:<14}", field.label), if focused { accent() } else { muted() }),
            Span::styled(value, if focused { Style::new().add_modifier(Modifier::BOLD) } else { Style::new() }),
        ]));
        lines.push(Line::styled(if focused { format!("{:15}{}", "", field.hint()) } else { String::new() }, muted()));
    }
    match &form.error {
        Some(e) => lines.push(Line::styled(format!(" {e}"), bad())),
        None => lines.push(Line::from("")),
    }
    f.render_widget(Paragraph::new(lines), inner);
    let y = inner.bottom().saturating_sub(1);
    let save = Rect::new(inner.x + 1, y, 10, 1);
    let cancel = Rect::new(inner.x + 13, y, 10, 1);
    f.render_widget(Line::from(vec![Span::styled("Enter", accent().add_modifier(Modifier::BOLD)), Span::styled(" save", muted())]), save);
    f.render_widget(Line::from(vec![Span::styled("Esc", accent().add_modifier(Modifier::BOLD)), Span::styled(" cancel", muted())]), cancel);
    app.clicks.push((save, Click::Key(KeyCode::Enter)));
    app.clicks.push((cancel, Click::Key(KeyCode::Esc)));
}
