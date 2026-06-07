use crate::profile::{ResolvedEndpoint, Store};
use anyhow::{Result, bail};
use crossterm::event::{self, Event, KeyCode};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use std::io::{self, IsTerminal};
use std::time::Duration;

pub fn select_endpoint(store: &Store, title: &str) -> Result<ResolvedEndpoint> {
    if !io::stdout().is_terminal() {
        bail!("selector is required when stdout is not a terminal");
    }

    let candidates = load_candidates(store)?;
    if candidates.is_empty() {
        bail!("no profiles found under {}", store.profiles_dir().display());
    }

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_selector_loop(&mut terminal, title, &candidates);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

fn run_selector_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    title: &str,
    candidates: &[Candidate],
) -> Result<ResolvedEndpoint> {
    let mut selected = 0usize;

    loop {
        terminal.draw(|frame| {
            let area = frame.area();
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(5),
                    Constraint::Length(3),
                ])
                .split(area);

            let header = Paragraph::new(Line::from(vec![
                Span::styled(
                    title,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw("  select a profile"),
            ]))
            .block(Block::default().borders(Borders::ALL));
            frame.render_widget(header, chunks[0]);

            let body = render_candidates(candidates, selected);
            let list = Paragraph::new(body)
                .block(Block::default().title("Profiles").borders(Borders::ALL))
                .wrap(Wrap { trim: false });
            frame.render_widget(list, chunks[1]);

            let footer = Paragraph::new("↑/↓ select    Enter confirm    Esc/q cancel")
                .block(Block::default().borders(Borders::ALL));
            frame.render_widget(footer, chunks[2]);
        })?;

        if !event::poll(Duration::from_millis(250))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        match key.code {
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Down => {
                if selected + 1 < candidates.len() {
                    selected += 1;
                }
            }
            KeyCode::Enter => return Ok(candidates[selected].resolved.clone()),
            KeyCode::Esc | KeyCode::Char('q') => bail!("selection cancelled"),
            _ => {}
        }
    }
}

fn render_candidates(candidates: &[Candidate], selected: usize) -> String {
    let mut lines = vec![format!("  {:<24} {:<18} {:<8}", "NAME", "HOST IP", "PING")];
    lines.extend(candidates.iter().enumerate().map(|(idx, candidate)| {
        let marker = if idx == selected { ">" } else { " " };
        format!(
            "{marker} {:<24} {:<18} {:<8}",
            candidate.resolved.profile.name,
            candidate.resolved.server.host,
            format_ping(candidate.resolved.server.status.ping_ms)
        )
    }));
    lines.join("\n")
}

fn load_candidates(store: &Store) -> Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    for (profile, path) in store.load_profiles()? {
        for server in &profile.servers {
            for endpoint in &server.endpoints {
                candidates.push(Candidate {
                    resolved: ResolvedEndpoint {
                        profile: profile.clone(),
                        server: server.clone(),
                        endpoint: endpoint.clone(),
                        profile_path: path.clone(),
                    },
                });
            }
        }
    }
    candidates.sort_by(|a, b| {
        a.resolved
            .profile
            .name
            .cmp(&b.resolved.profile.name)
            .then_with(|| a.resolved.server.host.cmp(&b.resolved.server.host))
            .then_with(|| a.resolved.endpoint.name.cmp(&b.resolved.endpoint.name))
    });
    Ok(candidates)
}

fn format_ping(ping: Option<u64>) -> String {
    ping.map(|value| format!("{value}ms"))
        .unwrap_or_else(|| "-".to_string())
}

#[derive(Debug, Clone)]
struct Candidate {
    resolved: ResolvedEndpoint,
}
