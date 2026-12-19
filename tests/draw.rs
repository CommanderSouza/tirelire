//! Every tab and overlay draws at any terminal size without a panic.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tirelire::app::App;

fn press(app: &mut App, code: KeyCode) {
    app.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn draw_all_sizes(app: &mut App) {
    for (w, h) in [(1, 1), (8, 3), (20, 6), (40, 10), (60, 20), (80, 24), (200, 60)] {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| tirelire::ui::draw(f, app)).unwrap();
    }
}

#[test]
fn draws_at_any_size() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    // The shared test vectors give every kind of line.
    for e in std::fs::read_dir("testdata/data").unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            std::fs::create_dir_all(dir.path().join("data/months")).unwrap();
            for m in std::fs::read_dir(&p).unwrap() {
                let m = m.unwrap().path();
                std::fs::copy(&m, dir.path().join("data/months").join(m.file_name().unwrap())).unwrap();
            }
        } else {
            std::fs::copy(&p, dir.path().join("data").join(p.file_name().unwrap())).unwrap();
        }
    }
    let mut app = App::new(dir.path().join("data")).unwrap();
    let tabs = app.tabs().len();
    for _ in 0..tabs {
        draw_all_sizes(&mut app);
        for overlay in [KeyCode::Char('?'), KeyCode::Char('a'), KeyCode::Char('d'), KeyCode::Char('X'), KeyCode::Char('l')] {
            press(&mut app, overlay);
            draw_all_sizes(&mut app);
            press(&mut app, KeyCode::Esc);
        }
        press(&mut app, KeyCode::Tab);
    }
}
