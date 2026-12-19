use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ratatui::crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use ratatui::crossterm::execute;
use tirelire::app::App;

const HELP: &str = "Tirelire, a terminal budget kept in plain CSV files.

Usage: tirelire [--data DIR]

The data folder is, in order: --data DIR, $TIRELIRE_DATA, the `data = DIR` line of
~/.config/tirelire/tirelire.conf, or ~/.local/share/tirelire.
Press ? inside for the keys.";

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None => PathBuf::from(p),
    }
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config"))
}

fn data_dir(arg: Option<String>) -> PathBuf {
    if let Some(a) = arg {
        return expand(&a);
    }
    if let Some(v) = std::env::var_os("TIRELIRE_DATA") {
        return expand(&v.to_string_lossy());
    }
    let conf = config_dir().join("tirelire/tirelire.conf");
    if let Ok(text) = std::fs::read_to_string(conf) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=')
                && k.trim() == "data"
            {
                return expand(v.trim());
            }
        }
    }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local/share")).join("tirelire")
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut data = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("tirelire {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--data" => data = Some(args.next().context("--data needs a folder")?),
            other => bail!("unknown argument {other:?} (see --help)"),
        }
    }
    let dir = data_dir(data);
    let mut app = App::new(dir.clone()).with_context(|| format!("loading {}", dir.display()))?;

    let mut terminal = ratatui::try_init().context("starting the terminal")?;
    // ratatui's hook gives the terminal back on a panic; mouse reporting is ours to turn off.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(std::io::stdout(), DisableMouseCapture);
        hook(info);
    }));
    let result = execute!(std::io::stdout(), EnableMouseCapture)
        .map_err(anyhow::Error::from)
        .and_then(|_| run(&mut terminal, &mut app));
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> Result<()> {
    let mut last_poll = Instant::now();
    while !app.quit {
        terminal.draw(|f| tirelire::ui::draw(f, app))?;
        if event::poll(Duration::from_millis(500))? {
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => app.key(k),
                Event::Mouse(m) => app.mouse(m),
                _ => {}
            }
        }
        if last_poll.elapsed() >= Duration::from_secs(2) {
            app.poll_files();
            last_poll = Instant::now();
        }
    }
    Ok(())
}
