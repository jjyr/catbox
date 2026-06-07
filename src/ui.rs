use crate::daemon::{self, DaemonRequest};
use crate::meow::{self, EmbeddedRuntime, RuntimeOwner};
use crate::profile::{Endpoint, Profile, Server, Store};
use crate::xray;
use anyhow::Result;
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
use std::io;
use std::time::Duration;

pub async fn run() -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_loop(&mut terminal).await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

async fn run_loop(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
    let store = Store::open_default()?;
    let mut selected = 0usize;
    let mut runtime: Option<EmbeddedRuntime> = None;
    let mut message = String::from("Enter/c connect  d disconnect  s ssh command  q quit");

    loop {
        let rows = load_rows(&store);
        if selected >= rows.len() && !rows.is_empty() {
            selected = rows.len() - 1;
        }

        terminal.draw(|frame| {
            let area = frame.area();
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(5),
                    Constraint::Length(4),
                ])
                .split(area);

            let title = Paragraph::new(Line::from(vec![
                Span::styled(
                    "catbox",
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw("  interactive proxy manager"),
            ]))
            .block(Block::default().borders(Borders::ALL));
            frame.render_widget(title, chunks[0]);

            let body = if rows.is_empty() {
                "No profiles yet.\n\nRun: catbox setup <ip>".to_string()
            } else {
                render_rows(&rows, selected, runtime.as_ref())
            };
            let list = Paragraph::new(body)
                .block(Block::default().title("Profiles").borders(Borders::ALL))
                .wrap(Wrap { trim: false });
            frame.render_widget(list, chunks[1]);

            let actions = Paragraph::new(message.as_str())
                .block(Block::default().title("Actions").borders(Borders::ALL))
                .wrap(Wrap { trim: false });
            frame.render_widget(actions, chunks[2]);
        })?;

        if !event::poll(Duration::from_millis(250))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => break,
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Down => {
                if selected + 1 < rows.len() {
                    selected += 1;
                }
            }
            KeyCode::Enter | KeyCode::Char('c') => {
                if let Some(row) = rows.get(selected) {
                    match connect_selected(&store, row, runtime.take()).await {
                        Ok(next_runtime) => {
                            let active = next_runtime.active();
                            message = format!(
                                "connected {} mixed={} pid={}",
                                row.profile.name, active.mixed_addr, active.owner_pid
                            );
                            runtime = Some(next_runtime);
                        }
                        Err(err) => {
                            message = format!("connect failed: {err}");
                            runtime = None;
                        }
                    }
                }
            }
            KeyCode::Char('d') => {
                if let Some(current) = runtime.take() {
                    match current.stop(&store).await {
                        Ok(active) => {
                            message = format!("disconnected pid={}", active.owner_pid);
                        }
                        Err(err) => {
                            message = format!("disconnect failed: {err}");
                        }
                    }
                } else {
                    message = String::from("no TUI-owned runtime");
                }
            }
            KeyCode::Char('s') => {
                if let Some(row) = rows.get(selected) {
                    message = format!(
                        "ssh -p {} {}@{}",
                        row.server.ssh_port, row.server.ssh_user, row.server.host
                    );
                }
            }
            _ => {}
        }
    }

    if let Some(current) = runtime.take() {
        let _ = current.stop(&store).await;
    }
    Ok(())
}

async fn connect_selected(
    store: &Store,
    row: &UiRow,
    previous: Option<EmbeddedRuntime>,
) -> Result<EmbeddedRuntime> {
    if let Some(current) = previous {
        current.stop(store).await?;
    }
    let _ = daemon::request(store, DaemonRequest::Disconnect { selector: None }).await;

    let yaml = meow::generate_config(&row.profile, &row.endpoint);
    let (meow_path, _) = store.write_generated(
        &row.profile,
        &row.server,
        &yaml,
        &xray::generate_config_json(&row.endpoint)?,
    )?;
    meow::validate_config_path(&meow_path).await?;
    let runtime = meow::start_runtime(
        &meow_path,
        store,
        &row.profile,
        &row.server.id,
        &row.endpoint,
        RuntimeOwner::Tui,
    )
    .await?;
    if let Err(err) = meow::wait_until_ready(runtime.active(), Duration::from_secs(5)).await {
        let _ = runtime.stop(store).await;
        return Err(err);
    }
    Ok(runtime)
}

fn render_rows(rows: &[UiRow], selected: usize, runtime: Option<&EmbeddedRuntime>) -> String {
    rows.iter()
        .enumerate()
        .map(|(idx, row)| {
            let marker = if idx == selected { ">" } else { " " };
            let local = runtime
                .and_then(|runtime| {
                    (runtime.active().endpoint_id == row.endpoint.id).then_some("running")
                })
                .unwrap_or("stopped");
            format!(
                "{} {:<18} {:<18} {:<12} remote={:<10} local={:<8} host={}:{}",
                marker,
                row.profile.name,
                row.server.name,
                row.endpoint.name,
                row.server.status.service,
                local,
                row.server.host,
                row.endpoint.vless.port
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone)]
struct UiRow {
    profile: Profile,
    server: Server,
    endpoint: Endpoint,
}

fn load_rows(store: &Store) -> Vec<UiRow> {
    let Ok(profiles) = store.load_profiles() else {
        return Vec::new();
    };
    profiles
        .into_iter()
        .flat_map(|(profile, _profile_path)| {
            profile.servers.clone().into_iter().flat_map(move |server| {
                let profile = profile.clone();
                server
                    .endpoints
                    .clone()
                    .into_iter()
                    .map(move |endpoint| UiRow {
                        profile: profile.clone(),
                        server: server.clone(),
                        endpoint,
                    })
            })
        })
        .collect()
}
