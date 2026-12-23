use super::App;
use super::panel_layout::PanelId;
use crate::app_event::AppEvent;
use crate::custom_terminal::Frame;
use crate::tui::{Tui, TuiEvent};
use codex_utils_pty::{ChildFds, ProcessHandle, TerminalSize};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, Paragraph, Widget};
use std::collections::HashMap;
use std::ffi::OsString;
#[cfg(windows)]
use std::path::PathBuf;

pub(super) struct PanelTerminal {
    session: ProcessHandle,
    parser: vt100::Parser,
    size: TerminalSize,
    exit_code: Option<i32>,
}

impl PanelTerminal {
    fn new(session: ProcessHandle) -> Self {
        Self {
            session,
            parser: vt100::Parser::new(24, 80, 2_000),
            size: TerminalSize::default(),
            exit_code: None,
        }
    }

    pub(super) fn process_output(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    pub(super) fn set_exit_code(&mut self, code: i32) {
        self.exit_code = Some(code);
    }

    pub(super) fn render(&mut self, id: u64, area: Rect, frame: &mut Frame<'_>, focused: bool) {
        let title = self.exit_code.map_or_else(
            || format!(" Terminal {id} "),
            |code| format!(" Terminal {id} ? exited {code} "),
        );
        let style = if focused {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let block = Block::bordered()
            .title(format!(" ⠿ {title} "))
            .border_style(style);
        let inner = block.inner(area);
        block.render(area, frame.buffer);
        if inner.is_empty() {
            return;
        }
        let size = TerminalSize {
            rows: inner.height.max(1),
            cols: inner.width.max(1),
        };
        if size != self.size {
            self.size = size;
            let visible = self.parser.screen().contents();
            self.parser = vt100::Parser::new(size.rows, size.cols, 2_000);
            self.parser.process(visible.as_bytes());
            let _ = self.session.resize(size);
        }
        Paragraph::new(self.parser.screen().contents()).render(inner, frame.buffer);
        if focused {
            let (row, column) = self.parser.screen().cursor_position();
            frame.set_cursor_position((
                inner
                    .x
                    .saturating_add(column)
                    .min(inner.right().saturating_sub(1)),
                inner
                    .y
                    .saturating_add(row)
                    .min(inner.bottom().saturating_sub(1)),
            ));
        }
    }

    fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.session.writer_sender().try_send(bytes);
        }
    }
}

impl App {
    pub(super) fn cleanup_custom_panels(&mut self) {
        let ids = self
            .local_settings
            .tui
            .sidebar
            .layout
            .as_deref()
            .and_then(|layout| super::panel_layout::panel_ids(layout).ok())
            .unwrap_or_default();
        let terminals = ids
            .iter()
            .filter_map(|id| match id {
                PanelId::Terminal(id) => Some(*id),
                _ => None,
            })
            .collect::<std::collections::HashSet<_>>();
        let sessions = ids
            .iter()
            .filter_map(|id| match id {
                PanelId::Session(id) => Some(*id),
                _ => None,
            })
            .collect::<std::collections::HashSet<_>>();
        self.dynamic_panels
            .panel_terminals
            .retain(|id, _| terminals.contains(id));
        self.dynamic_panels
            .pending_panel_terminals
            .retain(|id| terminals.contains(id));
        self.dynamic_panels
            .panel_terminal_errors
            .retain(|id, _| terminals.contains(id));
        self.dynamic_panels
            .panel_session_views
            .retain(|id, _| sessions.contains(id));
        self.dynamic_panels
            .panel_session_loads
            .retain(|id| sessions.contains(id));
        self.dynamic_panels
            .panel_session_errors
            .retain(|id, _| sessions.contains(id));
    }

    pub(super) async fn start_panel_terminal(&mut self, id: u64, tui: &mut Tui) {
        self.dynamic_panels.pending_panel_terminals.remove(&id);
        if self.dynamic_panels.panel_terminals.contains_key(&id) {
            return;
        }
        let (program, args) = shell_command();
        let cwd = self
            .runtime_working_directory_override
            .as_deref()
            .or(self.harness_overrides.cwd.as_deref())
            .unwrap_or(&self.launch_cwd);
        let env = panel_terminal_environment();
        let arg0 = None;
        let spawned = codex_utils_pty::spawn_pty_process(
            program,
            &args,
            cwd,
            &env,
            &arg0,
            TerminalSize::default(),
            ChildFds::Attached(&[]),
        )
        .await;
        let spawned = match spawned {
            Ok(spawned) => spawned,
            Err(error) => {
                self.dynamic_panels
                    .panel_terminal_errors
                    .insert(id, error.to_string());
                tui.frame_requester().schedule_frame();
                return;
            }
        };
        self.dynamic_panels.panel_terminal_errors.remove(&id);
        let codex_utils_pty::SpawnedProcess {
            session,
            stdout_rx,
            stderr_rx,
            exit_rx,
        } = spawned;
        let mut output_rx = codex_utils_pty::combine_output_receivers(stdout_rx, stderr_rx);
        let output_events = self.app_event_tx.clone();
        tokio::spawn(async move {
            loop {
                match output_rx.recv().await {
                    Ok(bytes) => output_events.send(AppEvent::PanelTerminalOutput { id, bytes }),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let exit_events = self.app_event_tx.clone();
        tokio::spawn(async move {
            if let Ok(code) = exit_rx.await {
                exit_events.send(AppEvent::PanelTerminalExited { id, code });
            }
        });
        self.dynamic_panels
            .panel_terminals
            .insert(id, PanelTerminal::new(session));
        tui.frame_requester().schedule_frame();
    }

    pub(super) fn handle_panel_terminal_event(&mut self, tui: &mut Tui, event: &TuiEvent) -> bool {
        let PanelId::Terminal(id) = self.focused_panel_id() else {
            return false;
        };
        match event {
            TuiEvent::Key(key)
                if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
            {
                if key.code == KeyCode::Tab
                    && key
                        .modifiers
                        .contains(KeyModifiers::CONTROL | KeyModifiers::SHIFT)
                {
                    self.focus_panel(PanelId::Main);
                    tui.frame_requester().schedule_frame();
                    return true;
                }
                let Some(bytes) = key_bytes(*key) else {
                    return true;
                };
                if let Some(terminal) = self.dynamic_panels.panel_terminals.get(&id) {
                    terminal.write(bytes);
                }
                true
            }
            TuiEvent::Paste(text) => {
                if let Some(terminal) = self.dynamic_panels.panel_terminals.get(&id) {
                    terminal.write(text.replace("\r\n", "\n").replace('\n', "\r").into_bytes());
                }
                true
            }
            _ => false,
        }
    }
}

fn panel_terminal_environment() -> HashMap<String, String> {
    let mut env = std::env::vars().collect::<HashMap<_, _>>();
    #[cfg(windows)]
    {
        env.retain(|name, _| !name.eq_ignore_ascii_case("TERM"));
        env.retain(|name, _| !name.eq_ignore_ascii_case("COLORTERM"));
    }
    env.insert("TERM".to_string(), "xterm-256color".to_string());
    env.insert("COLORTERM".to_string(), "truecolor".to_string());
    env
}

fn shell_command() -> (OsString, Vec<String>) {
    #[cfg(windows)]
    {
        let system_roots = ["SystemRoot", "WINDIR"]
            .into_iter()
            .filter_map(std::env::var_os)
            .collect::<Vec<_>>();
        (
            powershell_program_from_system_roots(system_roots),
            vec!["-NoLogo".to_string()],
        )
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var_os("SHELL").unwrap_or_else(|| OsString::from("/bin/sh"));
        (shell, vec!["-i".to_string()])
    }
}

#[cfg(windows)]
fn powershell_program_from_system_roots(roots: impl IntoIterator<Item = OsString>) -> OsString {
    roots
        .into_iter()
        .map(|root| {
            PathBuf::from(root)
                .join("System32")
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe")
        })
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| PathBuf::from("powershell.exe"))
        .into_os_string()
}

#[cfg(all(test, windows))]
mod powershell_tests {
    use super::{panel_terminal_environment, powershell_program_from_system_roots};
    use std::ffi::OsString;

    #[test]
    fn mikodex_panel_terminal_preserves_windows_environment() {
        let env = panel_terminal_environment();

        for key in ["SystemRoot", "WINDIR", "PATH", "TEMP", "TMP", "USERPROFILE"] {
            if let Ok(expected) = std::env::var(key) {
                let actual = env
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(key))
                    .map(|(_, value)| value);
                assert_eq!(
                    actual,
                    Some(&expected),
                    "environment variable {key} was lost"
                );
            }
        }
        assert_eq!(env.get("TERM").map(String::as_str), Some("xterm-256color"));
        assert_eq!(env.get("COLORTERM").map(String::as_str), Some("truecolor"));
    }

    #[test]
    fn mikodex_panel_terminal_resolves_powershell_from_system_root() {
        let root = tempfile::tempdir().expect("create temporary system root");
        let expected = root
            .path()
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        std::fs::create_dir_all(expected.parent().expect("PowerShell parent"))
            .expect("create PowerShell directory");
        std::fs::write(&expected, b"").expect("create PowerShell executable marker");

        let program =
            powershell_program_from_system_roots([root.path().as_os_str().to_os_string()]);

        assert_eq!(program, expected.into_os_string());
    }

    #[test]
    fn mikodex_panel_terminal_falls_back_when_powershell_is_not_in_system_root() {
        let root = tempfile::tempdir().expect("create temporary system root");

        let program =
            powershell_program_from_system_roots([root.path().as_os_str().to_os_string()]);

        assert_eq!(program, OsString::from("powershell.exe"));
    }
}

fn key_bytes(key: KeyEvent) -> Option<Vec<u8>> {
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let bytes = match key.code {
        KeyCode::Char(character) if control => {
            let code = match character.to_ascii_lowercase() {
                ' ' | '@' => 0,
                '[' => 27,
                '\\' => 28,
                ']' => 29,
                '^' => 30,
                '_' => 31,
                'a'..='z' => character.to_ascii_lowercase() as u8 - b'a' + 1,
                _ => return None,
            };
            vec![code]
        }
        KeyCode::Char(character) => character.to_string().into_bytes(),
        KeyCode::Enter => b"\r".to_vec(),
        KeyCode::Esc => b"\x1b".to_vec(),
        KeyCode::Backspace => b"\x7f".to_vec(),
        KeyCode::Tab => b"\t".to_vec(),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Up => b"\x1b[A".to_vec(),
        KeyCode::Down => b"\x1b[B".to_vec(),
        KeyCode::Right => b"\x1b[C".to_vec(),
        KeyCode::Left => b"\x1b[D".to_vec(),
        KeyCode::Home => b"\x1b[H".to_vec(),
        KeyCode::End => b"\x1b[F".to_vec(),
        KeyCode::PageUp => b"\x1b[5~".to_vec(),
        KeyCode::PageDown => b"\x1b[6~".to_vec(),
        KeyCode::Insert => b"\x1b[2~".to_vec(),
        KeyCode::Delete => b"\x1b[3~".to_vec(),
        KeyCode::F(number) => match number {
            1 => b"\x1bOP".to_vec(),
            2 => b"\x1bOQ".to_vec(),
            3 => b"\x1bOR".to_vec(),
            4 => b"\x1bOS".to_vec(),
            5 => b"\x1b[15~".to_vec(),
            6 => b"\x1b[17~".to_vec(),
            7 => b"\x1b[18~".to_vec(),
            8 => b"\x1b[19~".to_vec(),
            9 => b"\x1b[20~".to_vec(),
            10 => b"\x1b[21~".to_vec(),
            11 => b"\x1b[23~".to_vec(),
            12 => b"\x1b[24~".to_vec(),
            _ => return None,
        },
        _ => return None,
    };
    if alt {
        let mut prefixed = vec![0x1b];
        prefixed.extend(bytes);
        Some(prefixed)
    } else {
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mikodex_terminal_key_mapping_encodes_control_and_navigation_keys() {
        assert_eq!(
            key_bytes(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(vec![3])
        );
        assert_eq!(
            key_bytes(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            key_bytes(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT)),
            Some(b"\x1bx".to_vec())
        );
    }

    #[test]
    fn mikodex_terminal_parser_tracks_ansi_screen_output() {
        let mut parser = vt100::Parser::new(3, 20, 16);
        parser.process(b"\x1b[31mred\x1b[0m");
        assert!(parser.screen().contents().contains("red"));
    }
}
