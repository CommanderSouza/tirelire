//! Drawing, in Rossignol's look: tabs on the main panel's top border, bordered panels, a
//! notice line and a clickable key bar at the bottom. Colors are ANSI roles, so the terminal's
//! Noctalia theme supplies them.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Cell, Clear, Paragraph, Row, Table, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Click, Overlay, Tab, Target, Tone};
use crate::budget;
use crate::data::{Amount, EntryKind, PayKind};
use crate::form::FieldKind;
use crate::money::Money;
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

fn amount_cell<'a>(m: Money, style: Style) -> Cell<'a> {
    Cell::from(Line::from(Span::styled(m.plain(), style)).alignment(Alignment::Right))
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
        Tab::Month(ym) => draw_month(f, app, inner, ym),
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
        Tab::Month(ym) => {
            let t = budget::all_totals(&app.data).remove(ym).unwrap_or_default();
            Some(Line::from(vec![Span::styled(" FREE ", muted()), Span::styled(format!("{} ", t.free), signed(t.free))]))
        }
        Tab::Card(card) => {
            let ym = app.card_month;
            let empty = Vec::new();
            let entries = app.data.months.get(&ym).unwrap_or(&empty);
            let total = budget::card_bills(&app.data, ym, entries).into_iter().find(|b| b.card == *card).map(|b| b.total).unwrap_or_default();
            Some(Line::from(vec![Span::styled(format!(" Bill {} ", ym.short()), muted()), Span::styled(format!("{total} "), accent())]))
        }
        Tab::Payslip => {
            let p = budget::payslip(&app.data, Ym::today());
            Some(Line::from(vec![Span::styled(" Net ", muted()), Span::styled(format!("{} ", p.net), good())]))
        }
        Tab::Overview => None,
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
    let Some(entries) = app.data.months.get(&ym).cloned() else { return };
    let totals = budget::all_totals(&app.data).remove(&ym).unwrap_or_default();
    let cards = budget::card_bills(&app.data, ym, &entries);
    let repays = budget::repayments(&app.data, ym, &entries);
    let targets = app.targets(0);
    let rows: Vec<Row> = targets
        .iter()
        .map(|t| match t {
            Target::Header(title) => header_row(title),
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
    let widths = [Constraint::Length(1), Constraint::Min(12), Constraint::Length(3), Constraint::Length(12)];
    let title = Line::from(vec![Span::styled(format!(" ≡ {} ", ym.long()), accent()), filter_span(app)]);
    draw_rows(f, app, list, 0, panel(title, true), None, rows, &widths);

    // Summary and details of the selected line.
    let sel = app.tables[0].selected().and_then(|i| targets.get(i).cloned());
    let mut lines = vec![
        kv("In", totals.total_in, Style::new()),
        kv("  carried over", totals.carry, muted()),
        kv("  income", totals.income, muted()),
        kv("  paid back", totals.repayments, muted()),
        kv("Out", totals.total_out, Style::new()),
        kv("  bills", totals.bills, muted()),
        kv("  cards", totals.cards, muted()),
        kv("  one-offs", totals.oneoffs, muted()),
        Line::from(""),
        kv("FREE", totals.free, signed(totals.free).add_modifier(Modifier::BOLD)),
        kv("Still to pay", totals.unpaid, warn()),
    ];
    if totals.maybe != Money::ZERO {
        lines.push(kv("Maybe", totals.maybe, muted()));
        let after = totals.free - totals.maybe;
        lines.push(kv("FREE if bought", after, signed(after)));
    }
    match sel {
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
    Line::from(vec![Span::styled(format!("{label:<17}"), if style == muted() { muted() } else { Style::new() }), Span::styled(format!("{:>18}", m.plain()), style)])
}

fn filter_span(app: &App) -> Span<'static> {
    match &app.filter {
        Some(f) if app.filtering || !f.is_empty() => Span::styled(format!(" / {f}{} ", if app.filtering { "▏" } else { "" }), warn()),
        _ => Span::raw(""),
    }
}

fn draw_card(f: &mut Frame, app: &mut App, area: Rect, card: &str) {
    let ym = app.card_month;
    let [left, right_area] = Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(area);
    let fixed_rows: Vec<Row> = app
        .targets(0)
        .iter()
        .map(|t| {
            let Target::Fixed(i) = t else { return Row::new(vec![Cell::from("")]) };
            let x = &app.data.fixed[*i];
            let (when, style) = match (x.instalment(ym), x.months) {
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
    let widths = [Constraint::Length(0), Constraint::Min(10), Constraint::Length(9), Constraint::Length(12), Constraint::Length(11)];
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
        Span::styled(format!("{} ", spent.plain()), muted()),
    ]);
    let widths = [Constraint::Length(0), Constraint::Min(10), Constraint::Length(10), Constraint::Length(11)];
    draw_rows(f, app, right_area, 1, panel(title, app.focus == 1), None, spend_rows, &widths);
}

fn draw_payslip(f: &mut Frame, app: &mut App, area: Rect) {
    let ym = Ym::today();
    let p = budget::payslip(&app.data, ym);
    let [left, right_area] = Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(area);
    let [list, summary] = Layout::vertical([Constraint::Min(5), Constraint::Length(12)]).areas(left);

    let rows: Vec<Row> = app
        .targets(0)
        .iter()
        .map(|t| {
            let Target::Pay(i) = t else { return Row::new(vec![Cell::from("")]) };
            let row = &app.data.payslip[*i];
            let line = &p.lines[*i];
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
                amount_cell(line.amount, sign),
            ])
        })
        .collect();
    let widths = [Constraint::Length(0), Constraint::Min(10), Constraint::Length(9), Constraint::Length(14), Constraint::Length(11)];
    let title = Line::from(vec![Span::styled(" ≡ Payslip model ", if app.focus == 0 { accent() } else { muted() }), filter_span(app)]);
    draw_rows(f, app, list, 0, panel(title, app.focus == 0), None, rows, &widths);

    let t13 = crate::tax::thirteenth(p.salary, None, app.data.settings.dependants, Ym::new(ym.year, 12));
    let lines = vec![
        kv("Gross", p.gross, Style::new()),
        kv("  INSS", -p.inss, bad()),
        kv("  IRRF", -p.irrf, bad()),
        kv("  deductions", -p.deductions, bad()),
        kv("Net", p.net, good().add_modifier(Modifier::BOLD)),
        kv("  15th advance", p.advance, muted()),
        kv("  end of month", p.rest, muted()),
        Line::from(vec![Span::styled(format!("{:<17}", "Dependants"), Style::new()), Span::styled(format!("{:>18}", app.data.settings.dependants), accent())]),
        kv("13º 1st / 2nd", t13.first, muted()),
        kv("", t13.second, muted()),
    ];
    f.render_widget(Paragraph::new(lines).block(panel(Span::styled(format!(" ⓘ {} tables ", ym.year), muted()), false)), summary);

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
        Span::styled(format!("{} ", total.plain()), muted()),
    ]);
    let widths = [Constraint::Length(0), Constraint::Min(10), Constraint::Length(3), Constraint::Length(11)];
    draw_rows(f, app, right_area, 1, panel(title, app.focus == 1), None, bills, &widths);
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
                Cell::from(Span::styled(if r.planned { "plan" } else { "" }, muted())),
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
        Constraint::Length(4),
        Constraint::Length(12),
        Constraint::Length(12),
        Constraint::Length(12),
        Constraint::Length(12),
        Constraint::Length(11),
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
        }
        Tab::Payslip => {
            k.push(("a", "add", KeyCode::Char('a')));
            k.push(("e", "edit", KeyCode::Char('e')));
            k.push(("d", "delete", KeyCode::Char('d')));
            k.push(("←→", "panel", KeyCode::Right));
            k.push(("s", "dependants", KeyCode::Char('s')));
        }
        Tab::Card(_) => {
            k.push(("a", "add", KeyCode::Char('a')));
            k.push(("e", "edit", KeyCode::Char('e')));
            k.push(("d", "delete", KeyCode::Char('d')));
            k.push(("←→", "panel", KeyCode::Right));
            k.push(("[ ]", "month", KeyCode::Char(']')));
        }
        Tab::Month(_) => {
            k.push(("a", "add", KeyCode::Char('a')));
            k.push(("Space", "paid", KeyCode::Char(' ')));
            k.push(("e", "edit", KeyCode::Char('e')));
            k.push(("d", "delete", KeyCode::Char('d')));
            k.push(("b", "bonus", KeyCode::Char('b')));
            k.push(("t", "13º", KeyCode::Char('t')));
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

fn draw_help(f: &mut Frame, area: Rect) {
    let groups: [(&str, &[(&str, &str)]); 4] = [
        ("Move", &[("Tab / Shift-Tab, 1-9", "tabs"), ("↑ ↓ PgUp PgDn Home End", "rows"), ("← →", "switch panel"), ("[ ]", "previous / next month"), ("/", "filter by name, Esc clears")]),
        ("Edit", &[("a", "add here"), ("Enter / e", "edit (Enter on a month in Overview opens it)"), ("d", "delete the line"), ("Space", "paid / received"), ("u", "undo the last change")]),
        ("Months", &[("n", "new month from the payslip and template"), ("c", "set the carried-over amount"), ("b", "add a bonus (net of its IRRF)"), ("t", "add the 13º (1st or 2nd part)"), ("X", "delete this month or card")]),
        ("Setup", &[("C", "new card"), ("s", "dependants (IRRF)"), ("q", "quit")]),
    ];
    let mut lines = Vec::new();
    for (g, items) in groups {
        lines.push(Line::styled(g, accent().add_modifier(Modifier::BOLD)));
        for (k, a) in items {
            lines.push(Line::from(vec![Span::styled(format!("  {k:<24}"), warn()), Span::raw(*a)]));
        }
    }
    lines.push(Line::styled("Any key closes", muted()));
    let r = centered(area, 72, lines.len() as u16 + 2);
    f.render_widget(Clear, r);
    f.render_widget(Paragraph::new(lines).block(panel(Span::styled(" ? Keys ", accent()), true)), r);
}

fn draw_confirm(f: &mut Frame, app: &mut App, area: Rect, message: &str) {
    let r = centered(area, (message.width() as u16 + 6).max(30), 5);
    f.render_widget(Clear, r);
    let block = panel(Span::styled(" ⚠ Confirm ", warn()), true);
    let inner = block.inner(r);
    f.render_widget(block, r);
    f.render_widget(Paragraph::new(message.to_string()).wrap(Wrap { trim: true }), Rect::new(inner.x + 1, inner.y, inner.width - 1, 1));
    let yes = Rect::new(inner.x + 1, inner.y + 2, 5, 1);
    let no = Rect::new(inner.x + 8, inner.y + 2, 4, 1);
    f.render_widget(Line::from(vec![Span::styled("y", accent().add_modifier(Modifier::BOLD)), Span::styled(" yes", muted())]), yes);
    f.render_widget(Line::from(vec![Span::styled("n", accent().add_modifier(Modifier::BOLD)), Span::styled(" no", muted())]), no);
    app.clicks.push((yes, Click::Key(KeyCode::Char('y'))));
    app.clicks.push((no, Click::Key(KeyCode::Char('n'))));
}

fn draw_form(f: &mut Frame, app: &mut App, area: Rect) {
    let Overlay::Form(form) = &app.overlay else { return };
    let h = form.fields.len() as u16 * 2 + 5;
    let r = centered(area, 64, h);
    f.render_widget(Clear, r);
    let block = panel(Span::styled(format!(" ✎ {} ", form.title), accent()), true);
    let inner = block.inner(r);
    f.render_widget(block, r);
    let mut lines = Vec::new();
    for (i, field) in form.fields.iter().enumerate() {
        let focused = i == form.focus;
        let value = match &field.kind {
            FieldKind::Choice(opts) => opts
                .iter()
                .map(|o| if *o == field.value { format!("[{o}]") } else { format!(" {o} ") })
                .collect::<Vec<_>>()
                .join(""),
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
