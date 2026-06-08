use crate::profile::{Profile, ResolvedEndpoint, Store, now_rfc3339};
use crate::remote::{RemoteDeploymentStatus, RemoteInstaller, SshTarget};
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
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row as TableRow, Table, Wrap};
use std::collections::HashSet;
use std::hash::Hash;
use std::io::{self, IsTerminal};
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
use tokio::net::TcpStream;
use tokio::sync::{Semaphore, mpsc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileAction {
    Start(String),
    Uninstall(String),
    Quit,
}

pub async fn profile_dashboard(store: &Store) -> Result<ProfileAction> {
    if !io::stdout().is_terminal() {
        bail!("profile dashboard requires a terminal");
    }

    let mut profiles = store
        .load_profiles()?
        .into_iter()
        .map(|(profile, _path)| profile)
        .collect::<Vec<_>>();
    if profiles.is_empty() {
        println!("no profiles found under {}", store.profiles_dir().display());
        return Ok(ProfileAction::Quit);
    }
    let mut rows = build_profile_rows(&profiles);

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_profile_list_loop(&mut terminal, &mut profiles, &mut rows).await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    save_profile_statuses(store, &mut profiles)?;
    result
}

async fn run_profile_list_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    profiles: &mut [Profile],
    rows: &mut [ProfileListRow],
) -> Result<ProfileAction> {
    let (tx, mut rx) = mpsc::channel(128);
    let mut selected = 0usize;
    let mut generation = 1u64;
    let mut pending = spawn_list_probes(rows, generation, tx.clone());

    loop {
        while let Ok(update) = rx.try_recv() {
            if update.generation() == generation {
                apply_list_update(profiles, rows, update);
                pending = pending.saturating_sub(1);
            }
        }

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

            let status = if pending == 0 {
                "up to date".to_string()
            } else {
                format!("{pending} checks pending")
            };
            let header = Paragraph::new(Line::from(vec![
                Span::styled(
                    "Profiles",
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("  {} profiles  {}", rows.len(), status)),
            ]))
            .block(Block::default().borders(Borders::ALL));
            frame.render_widget(header, chunks[0]);

            let table = render_profile_table(rows, selected);
            frame.render_widget(table, chunks[1]);

            let footer = Paragraph::new(
                "↑/↓ select    Enter start    u uninstall    r refresh    q/Esc quit",
            )
            .block(Block::default().borders(Borders::ALL));
            frame.render_widget(footer, chunks[2]);
        })?;

        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        match key.code {
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Down => {
                if selected + 1 < rows.len() {
                    selected += 1;
                }
            }
            KeyCode::Char('r') => {
                generation += 1;
                reset_profile_rows(rows);
                pending = spawn_list_probes(rows, generation, tx.clone());
            }
            KeyCode::Enter => return Ok(ProfileAction::Start(rows[selected].selector.clone())),
            KeyCode::Char('u') => {
                return Ok(ProfileAction::Uninstall(rows[selected].selector.clone()));
            }
            KeyCode::Esc | KeyCode::Char('q') => return Ok(ProfileAction::Quit),
            _ => {}
        }
    }
}

fn render_profile_table(rows: &[ProfileListRow], selected: usize) -> Table<'_> {
    let header = TableRow::new(vec![
        Cell::from("NAME"),
        Cell::from("ID"),
        Cell::from("HOST"),
        Cell::from("REMOTE"),
        Cell::from("SERVICE"),
        Cell::from("PING"),
    ])
    .style(
        Style::default()
            .fg(Color::Gray)
            .add_modifier(Modifier::BOLD),
    );

    let table_rows = rows.iter().enumerate().map(|(idx, row)| {
        let style = if idx == selected {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        TableRow::new(vec![
            Cell::from(row.name.clone()),
            Cell::from(row.short_id.clone()),
            Cell::from(row.host.clone()),
            Cell::from(status_span(&row.remote)),
            Cell::from(status_span(&row.service)),
            Cell::from(ping_span(&row.ping)),
        ])
        .style(style)
    });

    Table::new(
        table_rows,
        [
            Constraint::Length(24),
            Constraint::Length(8),
            Constraint::Length(18),
            Constraint::Length(16),
            Constraint::Length(12),
            Constraint::Length(10),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .title("Saved Profiles")
            .borders(Borders::ALL),
    )
}

fn status_span(value: &str) -> Span<'static> {
    let color = match value {
        "installed" | "running" => Color::Green,
        "checking..." | "ping..." => Color::Yellow,
        "mismatch" => Color::Magenta,
        "unknown" => Color::Red,
        _ => Color::Gray,
    };
    Span::styled(value.to_string(), Style::default().fg(color))
}

fn ping_span(value: &str) -> Span<'static> {
    let color = match value {
        "ping..." => Color::Yellow,
        "-" => Color::Gray,
        _ => Color::Green,
    };
    Span::styled(value.to_string(), Style::default().fg(color))
}

fn spawn_list_probes(
    rows: &[ProfileListRow],
    generation: u64,
    tx: mpsc::Sender<ListUpdate>,
) -> usize {
    let mut task_count = 0usize;

    let ping_keys = rows
        .iter()
        .filter_map(|row| row.ping_key.clone())
        .collect::<HashSet<_>>();
    for key in ping_keys {
        task_count += 1;
        let tx = tx.clone();
        tokio::spawn(async move {
            let ping_ms = tcp_ping_ms(&key.host, key.port).await;
            let _ = tx
                .send(ListUpdate::Ping {
                    generation,
                    key,
                    ping_ms,
                })
                .await;
        });
    }

    let host_keys = rows
        .iter()
        .map(|row| row.host_key.clone())
        .collect::<HashSet<_>>();
    let semaphore = Arc::new(Semaphore::new(8));
    for key in host_keys {
        task_count += 1;
        let tx = tx.clone();
        let semaphore = Arc::clone(&semaphore);
        tokio::spawn(async move {
            let result = match semaphore.acquire_owned().await {
                Ok(_permit) => {
                    let target = SshTarget {
                        user: key.user.clone(),
                        host: key.host.clone(),
                        port: key.port,
                    };
                    tokio::task::spawn_blocking(move || {
                        RemoteInstaller::new(target).deployment_status_quick()
                    })
                    .await
                    .map_err(|err| err.to_string())
                    .and_then(|result| result.map_err(|err| err.to_string()))
                }
                Err(err) => Err(err.to_string()),
            };
            let _ = tx
                .send(ListUpdate::Remote {
                    generation,
                    key,
                    result,
                })
                .await;
        });
    }

    task_count
}

fn apply_list_update(profiles: &mut [Profile], rows: &mut [ProfileListRow], update: ListUpdate) {
    match update {
        ListUpdate::Ping {
            key,
            ping_ms,
            generation: _,
        } => {
            for row in rows
                .iter_mut()
                .filter(|row| row.ping_key.as_ref() == Some(&key))
            {
                row.ping = format_ping(ping_ms);
                let server = &mut profiles[row.profile_index].servers[row.server_index];
                server.status.ping_ms = ping_ms;
                if let Ok(now) = now_rfc3339() {
                    server.status.last_checked_at = now;
                }
            }
        }
        ListUpdate::Remote {
            key,
            result,
            generation: _,
        } => {
            for row in rows.iter_mut().filter(|row| row.host_key == key) {
                let (remote, service) = remote_status_for_row(row, result.as_ref());
                row.remote = remote;
                row.service = service;

                let server = &mut profiles[row.profile_index].servers[row.server_index];
                server.status.install = row.remote.clone();
                server.status.service = row.service.clone();
                if let Ok(now) = now_rfc3339() {
                    server.status.last_checked_at = now;
                }
            }
        }
    }
}

fn remote_status_for_row(
    row: &ProfileListRow,
    result: Result<&RemoteDeploymentStatus, &String>,
) -> (String, String) {
    match result {
        Ok(deployment)
            if deployment.usable()
                && deployment.marker_profile_id.as_deref() == Some(row.profile_id.as_str())
                && deployment.marker_server_id.as_deref() == Some(row.server_id.as_str()) =>
        {
            ("installed".to_string(), "running".to_string())
        }
        Ok(deployment)
            if deployment.exists()
                && deployment.marker_profile_id.as_deref() == Some(row.profile_id.as_str())
                && deployment.marker_server_id.as_deref() == Some(row.server_id.as_str()) =>
        {
            (
                "installed".to_string(),
                if deployment.service_active {
                    "running".to_string()
                } else {
                    "stopped".to_string()
                },
            )
        }
        Ok(deployment) if deployment.exists() => {
            ("not-initialized".to_string(), "mismatch".to_string())
        }
        Ok(_) => ("not-initialized".to_string(), "stopped".to_string()),
        Err(_) => ("unknown".to_string(), "unknown".to_string()),
    }
}

fn reset_profile_rows(rows: &mut [ProfileListRow]) {
    for row in rows {
        row.remote = "checking...".to_string();
        row.service = "checking...".to_string();
        row.ping = if row.ping_key.is_some() {
            "ping...".to_string()
        } else {
            "-".to_string()
        };
    }
}

fn build_profile_rows(profiles: &[Profile]) -> Vec<ProfileListRow> {
    let mut rows = Vec::new();
    for (profile_index, profile) in profiles.iter().enumerate() {
        for (server_index, server) in profile.servers.iter().enumerate() {
            let endpoint = server.endpoints.first();
            rows.push(ProfileListRow {
                profile_index,
                server_index,
                profile_id: profile.id.clone(),
                server_id: server.id.clone(),
                name: profile.name.clone(),
                short_id: short_id(&profile.id),
                selector: endpoint
                    .map(|endpoint| endpoint.id.clone())
                    .unwrap_or_else(|| server.id.clone()),
                host: server.host.clone(),
                host_key: HostKey {
                    user: server.ssh_user.clone(),
                    host: server.host.clone(),
                    port: server.ssh_port,
                },
                ping_key: endpoint.map(|endpoint| PingKey {
                    host: server.host.clone(),
                    port: endpoint.vless.port,
                }),
                remote: "checking...".to_string(),
                service: "checking...".to_string(),
                ping: endpoint
                    .map(|_| "ping...".to_string())
                    .unwrap_or_else(|| "-".to_string()),
            });
        }
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.host.cmp(&b.host)));
    rows
}

fn save_profile_statuses(store: &Store, profiles: &mut [Profile]) -> Result<()> {
    for profile in profiles {
        store.save_profile(profile)?;
    }
    Ok(())
}

async fn tcp_ping_ms(host: &str, port: u16) -> Option<u64> {
    let addr = format!("{host}:{port}");
    let start = Instant::now();
    let result = tokio::time::timeout(Duration::from_secs(2), TcpStream::connect(addr)).await;
    match result {
        Ok(Ok(_)) => Some(start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64),
        _ => None,
    }
}

fn short_id(value: &str) -> String {
    value.chars().take(8).collect()
}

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

#[derive(Debug, Clone)]
struct ProfileListRow {
    profile_index: usize,
    server_index: usize,
    profile_id: String,
    server_id: String,
    name: String,
    short_id: String,
    selector: String,
    host: String,
    host_key: HostKey,
    ping_key: Option<PingKey>,
    remote: String,
    service: String,
    ping: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct HostKey {
    user: String,
    host: String,
    port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PingKey {
    host: String,
    port: u16,
}

#[derive(Debug)]
enum ListUpdate {
    Ping {
        generation: u64,
        key: PingKey,
        ping_ms: Option<u64>,
    },
    Remote {
        generation: u64,
        key: HostKey,
        result: Result<RemoteDeploymentStatus, String>,
    },
}

impl ListUpdate {
    fn generation(&self) -> u64 {
        match self {
            Self::Ping { generation, .. } | Self::Remote { generation, .. } => *generation,
        }
    }
}
