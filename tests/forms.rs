//! Forms driven by keys, in a scratch folder.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tirelire::app::{App, Overlay};
use tirelire::data::{Data, Vacation};
use tirelire::date::Date;

fn press(app: &mut App, code: KeyCode) {
    app.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn form_error(app: &App) -> Option<String> {
    match &app.overlay {
        Overlay::Form(f) => f.error.clone(),
        _ => None,
    }
}

fn app_with(data: Data) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    data.save(dir.path()).unwrap();
    let app = App::new(dir.path().to_path_buf()).unwrap();
    (dir, app)
}

#[test]
fn settings_save_with_no_dependants() {
    let mut d = Data::default();
    d.settings.dependants = 2;
    let (_dir, mut app) = app_with(d);
    press(&mut app, KeyCode::Char('s'));
    press(&mut app, KeyCode::Backspace);
    typed(&mut app, "0");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::None), "{:?}", form_error(&app));
    assert_eq!(app.data.settings.dependants, 0);
}

fn vacation(start: &str, days: u32) -> Vacation {
    Vacation { start: Date::parse(start).unwrap(), days, sold: 0, advance13: None }
}

#[test]
fn a_vacation_without_sold_days_can_be_edited() {
    let mut d = Data::default();
    d.vacations.push(vacation("2026-08-03", 10));
    let (_dir, mut app) = app_with(d);
    press(&mut app, KeyCode::Char('2')); // Month
    press(&mut app, KeyCode::Char('3')); // Payslip
    press(&mut app, KeyCode::Left); // the vacations panel
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::Form(_)));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    typed(&mut app, "15");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::None), "{:?}", form_error(&app));
    assert_eq!(app.data.vacations[0].days, 15);
}

#[test]
fn vacations_may_not_overlap() {
    let mut d = Data::default();
    d.vacations.push(vacation("2026-08-03", 10));
    let (_dir, mut app) = app_with(d);
    press(&mut app, KeyCode::Char('v'));
    typed(&mut app, "2026-08-10");
    press(&mut app, KeyCode::Enter);
    assert!(form_error(&app).is_some_and(|e| e.contains("03/08/2026")), "{:?}", form_error(&app));
    assert_eq!(app.data.vacations.len(), 1);
    // Right after it is fine.
    for _ in 0..10 {
        press(&mut app, KeyCode::Backspace);
    }
    typed(&mut app, "2026-08-13");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::None), "{:?}", form_error(&app));
    assert_eq!(app.data.vacations.len(), 2);
}

#[test]
fn percentages_must_be_numbers() {
    assert!(tirelire::data::Amount::parse("nan%").is_none());
    assert!(tirelire::data::Amount::parse("inf%").is_none());
    assert!(tirelire::data::Amount::parse("50%").is_some());
}
