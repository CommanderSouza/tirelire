//! Another program (the sync tool, the phone app) changing the folder while Tirelire runs.
//! Everything runs in a scratch folder.

use std::fs;
use std::path::Path;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tirelire::app::{App, Overlay};
use tirelire::data::{Bill, Data, Entry, EntryKind};
use tirelire::money::Money;
use tirelire::ym::Ym;

fn press(app: &mut App, code: KeyCode) {
    app.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

/// A folder with the current month created, so the app opens on its Month tab.
fn folder() -> (tempfile::TempDir, Ym) {
    let dir = tempfile::tempdir().unwrap();
    let ym = Ym::today();
    let mut d = Data::default();
    d.bills.push(Bill { name: "Water".into(), amount: Money(10_000), due: Some(10) });
    d.months.insert(ym, vec![Entry::new(EntryKind::Carry, "Carried over", None)]);
    d.save(dir.path()).unwrap();
    (dir, ym)
}

/// `a` on the Month tab, then a one-off named `name`.
fn add_oneoff(app: &mut App, name: &str) {
    press(app, KeyCode::Char('a'));
    assert!(matches!(app.overlay, Overlay::Form(_)));
    press(app, KeyCode::Down);
    typed(app, name);
    press(app, KeyCode::Down);
    typed(app, "12,50");
    press(app, KeyCode::Enter);
}

fn names(app: &App, ym: Ym) -> Vec<String> {
    app.data.months[&ym].iter().map(|e| e.name.clone()).collect()
}

fn write_month(dir: &Path, ym: Ym, body: &str) {
    fs::write(dir.join(format!("months/{ym}.csv")), format!("kind,name,amount,due,paid,card,owed_by,share,pay\n{body}")).unwrap();
}

#[test]
fn a_change_never_overwrites_files_changed_on_disk() {
    let (dir, ym) = folder();
    let mut app = App::new(dir.path().to_path_buf()).unwrap();
    // The phone creates next month and changes the bill template before the app polls.
    write_month(dir.path(), ym.next(), "carry,Carried over,,,,,,,\n");
    fs::write(dir.path().join("bills.csv"), "name,amount,due\nWater,100.00,10\nPower,250.00,5\n").unwrap();

    add_oneoff(&mut app, "Doctor");
    assert!(dir.path().join(format!("months/{}.csv", ym.next())).exists(), "the new month file was removed");
    assert!(fs::read_to_string(dir.path().join("bills.csv")).unwrap().contains("Power"));
    assert!(!names(&app, ym).contains(&"Doctor".to_string()), "the change went through");
    assert!(app.data.months.contains_key(&ym.next()), "the folder was not reloaded");

    // Done again, it is saved next to the phone's changes.
    add_oneoff(&mut app, "Doctor");
    assert!(names(&app, ym).contains(&"Doctor".to_string()));
    let again = Data::load(dir.path()).unwrap();
    assert!(again.months.contains_key(&ym.next()));
    assert_eq!(again.bills.len(), 2);
    assert!(again.months[&ym].iter().any(|e| e.name == "Doctor" && e.amount == Some(Money(1250))));
}

#[test]
fn no_reload_under_an_open_form() {
    let (dir, ym) = folder();
    write_month(dir.path(), ym, "carry,Carried over,,,,,,,\noneoff,Gym,90.00,,,,,,\noneoff,Books,40.00,,,,,,\n");
    let mut app = App::new(dir.path().to_path_buf()).unwrap();
    // Open the edit form of the first one-off (Gym), then the phone removes it.
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay, Overlay::Form(_)));
    write_month(dir.path(), ym, "carry,Carried over,,,,,,,\noneoff,Books,40.00,,,,,,\n");
    app.poll_files();
    assert_eq!(names(&app, ym), ["Carried over", "Gym", "Books"], "reloaded under the form");
    // Saving the form must not write over Books (now the row the form pointed at).
    press(&mut app, KeyCode::Enter);
    assert_eq!(names(&app, ym), ["Carried over", "Books"]);
    let disk = Data::load(dir.path()).unwrap();
    assert_eq!(disk.months[&ym][1].name, "Books");
    assert_eq!(disk.months[&ym][1].amount, Some(Money(4000)));
}

#[test]
fn unreadable_files_are_left_alone() {
    let (dir, ym) = folder();
    let mut app = App::new(dir.path().to_path_buf()).unwrap();
    write_month(dir.path(), ym, "carry,Carried over,,,,,,,\nsomething-new,X,1.00,,,,,,\n");
    app.poll_files();
    add_oneoff(&mut app, "Doctor");
    assert!(fs::read_to_string(dir.path().join(format!("months/{ym}.csv"))).unwrap().contains("something-new"));
    press(&mut app, KeyCode::Char('u'));
    assert!(fs::read_to_string(dir.path().join(format!("months/{ym}.csv"))).unwrap().contains("something-new"));
    // Fixed on disk, it reloads and changes work again.
    write_month(dir.path(), ym, "carry,Carried over,,,,,,,\n");
    app.poll_files();
    add_oneoff(&mut app, "Doctor");
    assert!(Data::load(dir.path()).unwrap().months[&ym].iter().any(|e| e.name == "Doctor"));
}
