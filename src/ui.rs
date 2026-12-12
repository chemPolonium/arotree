use std::io;

use anyhow::{Context, Result};
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture};
use crossterm::{cursor, execute, terminal};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Layout, Margin, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
};
use ratatui::{Frame, Terminal};
use unicode_width::UnicodeWidthStr;

use crate::app::{
    App, Focus, LayoutMode, PaneMode, StatusKind, ViewMode, VisibleNode, format_num, truncate,
};
use crate::arxml::Node;
use crate::theme;

pub fn run(app: &mut App) -> Result<()> {
    terminal::enable_raw_mode().context("enable terminal raw mode")?;
    let mut stdout = io::stdout();
    execute!(stdout, terminal::EnterAlternateScreen, EnableMouseCapture)
        .context("enter alternate screen")?;

    let guard = TerminalGuard;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).context("initialise terminal")?;
    terminal.clear().context("clear terminal")?;

    let result = event_loop(&mut terminal, app);
    drop(guard);
    result
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            terminal::LeaveAlternateScreen,
            DisableMouseCapture,
            cursor::Show
        );
    }
}

fn event_loop(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, app: &mut App) -> Result<()> {
    loop {
        terminal
            .draw(|frame| draw(frame, app))
            .context("draw terminal")?;
        let event = event::read().context("read terminal event")?;
        app.on_event(event);
        if app.should_quit {
            break;
        }
    }
    Ok(())
}

fn draw(frame: &mut Frame, app: &mut App) {
    frame.render_widget(Block::default().style(theme::base()), frame.area());

    let filter_height = u16::from(app.filter_open);
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(filter_height),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .split(frame.area());

    let header_area = chunks[0];
    let filter_area = chunks[1];
    let main_area = chunks[2];
    let footer_area = chunks[3];

    let (tree_area, detail_area) = match app.pane_mode {
        PaneMode::TreeOnly => (main_area, Rect::default()),
        PaneMode::SourceOnly => (Rect::default(), main_area),
        PaneMode::Both => match app.layout {
            LayoutMode::Horizontal => {
                let areas: [Rect; 2] = Layout::horizontal([
                    Constraint::Percentage(app.tree_percent),
                    Constraint::Percentage(100 - app.tree_percent),
                ])
                .areas(main_area);
                (areas[0], areas[1])
            }
            LayoutMode::Vertical => {
                let areas: [Rect; 2] = Layout::vertical([
                    Constraint::Percentage(app.tree_percent),
                    Constraint::Percentage(100 - app.tree_percent),
                ])
                .areas(main_area);
                (areas[0], areas[1])
            }
        },
    };

    app.tree_area = tree_area;
    app.detail_area = detail_area;
    app.filter_area = filter_area;
    app.footer_area = footer_area;
    let new_tree_height = tree_area.height.saturating_sub(2) as usize;
    if app.tree_height != new_tree_height {
        // Only reveal the selection when the viewport size changes (startup,
        // resize, layout/filter toggles).  Plain scrolling keeps the viewport
        // where the user put it, even if the selected row moves out of view.
        app.tree_height = new_tree_height;
        app.ensure_selected_visible();
    }

    draw_header(frame, app, header_area);
    draw_filter(frame, app, filter_area);
    draw_tree(frame, app, tree_area);
    draw_detail(frame, app, detail_area);
    draw_footer(frame, app, footer_area);
    draw_popup(frame, app);
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    if area.height == 0 {
        return;
    }
    let stats = app.model.stats;
    let mut spans = vec![
        Span::styled(
            " arotree ",
            Style::default()
                .bg(theme::ACCENT)
                .fg(theme::BG)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            app.view.label(),
            theme::accent().add_modifier(Modifier::BOLD),
        ),
        Span::styled("   ", theme::faint()),
        Span::styled(
            format!("{} files", format_num(stats.documents)),
            theme::dim(),
        ),
        Span::styled("  ·  ", theme::faint()),
        Span::styled(
            format!("{} elements", format_num(stats.nodes)),
            theme::dim(),
        ),
        Span::styled("  ·  ", theme::faint()),
        Span::styled(
            format!("{} refs", format_num(stats.references)),
            theme::dim(),
        ),
    ];
    if stats.broken == 0 {
        spans.push(Span::styled(
            format!(" ({} broken)", format_num(0)),
            theme::green(),
        ));
    } else {
        spans.push(Span::styled(
            format!(" ({} broken)", format_num(stats.broken)),
            theme::red(),
        ));
    }

    let mut line = Line::from(spans);
    let right = format!("{}  ", app.title());
    let left_width = line_width(&line);
    let right_width = UnicodeWidthStr::width(right.as_str());
    if left_width + right_width < area.width as usize {
        let gap = area.width as usize - left_width - right_width;
        line.spans.push(Span::raw(" ".repeat(gap)));
        line.spans.push(Span::styled(right, theme::dim()));
    }

    frame.render_widget(Block::default().style(theme::panel()), area);
    frame.render_widget(Paragraph::new(line), area);
}

fn draw_filter(frame: &mut Frame, app: &App, area: Rect) {
    if !app.filter_open || area.height == 0 {
        return;
    }

    let focused = app.focus == Focus::Filter;
    let badge_style = if focused {
        Style::default()
            .bg(theme::YELLOW)
            .fg(theme::BG)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .bg(theme::FAINT)
            .fg(theme::BG)
            .add_modifier(Modifier::BOLD)
    };

    let mut spans = vec![Span::styled(" Filter ", badge_style)];
    if app.filter_query.is_empty() {
        spans.push(Span::styled(
            "type name, path, value or reference…",
            theme::faint(),
        ));
    } else {
        spans.push(Span::styled(app.filter_query.clone(), theme::FG));
    }

    let right = if app.filtering() {
        format!("{} matches  ", format_num(app.filter_matches.len()))
    } else {
        "Enter apply · Esc clear  ".to_string()
    };
    let mut line = Line::from(spans);
    let left_width = line_width(&line);
    let right_width = UnicodeWidthStr::width(right.as_str());
    if left_width + right_width < area.width as usize {
        let gap = area.width as usize - left_width - right_width;
        line.spans.push(Span::raw(" ".repeat(gap)));
        line.spans.push(Span::styled(
            right,
            if app.filtering() {
                theme::yellow()
            } else {
                theme::dim()
            },
        ));
    }

    frame.render_widget(Block::default().style(theme::panel()), area);
    frame.render_widget(Paragraph::new(line), area);

    if focused {
        let before: String = app.filter_query.chars().take(app.filter_cursor).collect();
        let x = area
            .x
            .saturating_add(8)
            .saturating_add(UnicodeWidthStr::width(before.as_str()) as u16)
            .min(area.right().saturating_sub(1));
        frame.set_cursor_position(Position::new(x, area.y));
    }
}

fn draw_tree(frame: &mut Frame, app: &App, area: Rect) {
    if area.height < 2 || area.width < 4 {
        return;
    }

    let focused = app.focus == Focus::Tree;
    let mut title = vec![
        Span::styled(" Structure ", theme::dim()),
        Span::styled(app.view.label(), theme::accent()),
        Span::raw(" "),
    ];
    if app.filtering() {
        title.push(Span::styled(
            format!("[{} matches]", format_num(app.filter_matches.len())),
            theme::yellow(),
        ));
    } else {
        title.push(Span::styled(
            format!("[{} visible]", format_num(app.visible.len())),
            theme::faint(),
        ));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::border(focused))
        .title(Line::from(title));

    let inner_width = area.width.saturating_sub(2) as usize;
    let inner_height = area.height.saturating_sub(2) as usize;

    if app.visible.is_empty() {
        let inner = area.inner(Margin {
            vertical: 1,
            horizontal: 1,
        });
        frame.render_widget(block, area);
        let message = if app.filtering() {
            format!("No matches for \"{}\"", app.filter_query)
        } else {
            "No elements".to_string()
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(message, theme::dim())))
                .alignment(Alignment::Center),
            inner,
        );
        return;
    }

    let start = app.offset.min(app.visible.len());
    let end = start.saturating_add(inner_height).min(app.visible.len());
    let mut lines = Vec::with_capacity(end.saturating_sub(start));
    for visible in &app.visible[start..end] {
        lines.push(tree_line(
            app,
            visible,
            visible.id == app.selected,
            inner_width,
        ));
    }

    let paragraph = Paragraph::new(Text::from(lines)).block(block);
    frame.render_widget(paragraph, area);

    if app.visible.len() > inner_height {
        let mut state = ScrollbarState::new(app.visible.len())
            .position(app.offset)
            .viewport_content_length(inner_height);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None),
            area.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            &mut state,
        );
    }
}

fn tree_line(app: &App, visible: &VisibleNode, selected: bool, width: usize) -> Line<'static> {
    let node = &app.model.nodes[visible.id];
    let mut spans = Vec::new();

    if visible.depth > 0 {
        spans.push(Span::raw("  ".repeat(visible.depth)));
    }

    if visible.has_children {
        let expanded = match app.view {
            ViewMode::Logical => app.expanded_logical.contains(&visible.id),
            ViewMode::Xml => app.expanded_xml.contains(&visible.id),
        };
        spans.push(Span::styled(
            if expanded { "▾ " } else { "▸ " },
            if selected {
                Style::default().fg(theme::ACCENT)
            } else {
                theme::faint()
            },
        ));
    } else {
        spans.push(Span::raw("  "));
    }

    if app.filtering() {
        if app.filter_matches.contains(&visible.id) {
            spans.push(Span::styled("◆ ", theme::yellow()));
        } else {
            spans.push(Span::raw("  "));
        }
    }

    spans.extend(node_spans(app, visible.id, node));

    let mut line = Line::from(spans);
    if selected {
        let used = line_width(&line);
        if width > used {
            line.spans.push(Span::raw(" ".repeat(width - used)));
        }
        line = line.style(theme::selected());
    }
    line
}

fn node_spans(app: &App, id: usize, node: &Node) -> Vec<Span<'static>> {
    let mut spans = Vec::new();

    if node.tag == "AUTOSAR" {
        spans.push(Span::styled(
            "AUTOSAR",
            theme::tag_style(&node.tag).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            format!("  ({})", app.model.docs[node.doc].title),
            theme::dim(),
        ));
        return spans;
    }

    spans.push(Span::styled(node.tag.clone(), theme::tag_style(&node.tag)));

    if let Some(ref_path) = &node.ref_path {
        let resolved = !app.model.targets(id).is_empty();
        let style = theme::reference_style(resolved);
        spans.push(Span::raw("  "));
        spans.push(Span::styled(if resolved { "→ " } else { "✗ " }, style));
        spans.push(Span::styled(ref_path.clone(), style));
        if let Some(&target) = app.model.targets(id).first() {
            let target_node = &app.model.nodes[target];
            if target_node.doc != node.doc {
                spans.push(Span::styled(
                    format!("  · {}", app.model.docs[target_node.doc].title),
                    theme::dim(),
                ));
            }
        }
        if let Some(dest) = &node.dest {
            spans.push(Span::styled(format!("  [{dest}]"), theme::faint()));
        }
        return spans;
    }

    if let Some(short_name) = &node.short_name {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(
            short_name.clone(),
            Style::default().fg(theme::FG).add_modifier(Modifier::BOLD),
        ));
    }

    if !node.text.is_empty() {
        spans.push(Span::styled(" = ", theme::faint()));
        spans.push(Span::styled(truncate(&node.text, 100), theme::green()));
    } else if app.view == ViewMode::Xml
        && let Some(uuid) = node.uuid()
    {
        spans.push(Span::styled(
            format!("  #{}", truncate(uuid, 8)),
            theme::faint(),
        ));
    }

    spans
}

fn draw_detail(frame: &mut Frame, app: &mut App, area: Rect) {
    if area.height < 2 || area.width < 4 {
        return;
    }

    let focused = app.focus == Focus::Detail;
    let node = &app.model.nodes[app.selected];
    let title = Line::from(vec![
        Span::styled(" Details ", theme::dim()),
        Span::styled(format!("[{}]", truncate(&node.tag, 40)), theme::faint()),
    ]);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::border(focused))
        .title(title);

    let text = app.build_detail_text();
    let inner_height = area.height.saturating_sub(2) as usize;
    let inner_width = area.width.saturating_sub(2) as usize;
    let line_count = text.lines.len();
    let max_width = text.lines.iter().map(line_width).max().unwrap_or(0);

    app.detail_line_count = line_count;
    app.detail_max_width = max_width;
    app.detail_scroll = app
        .detail_scroll
        .min(line_count.saturating_sub(inner_height));
    app.detail_hscroll = app
        .detail_hscroll
        .min(max_width.saturating_sub(inner_width));

    let paragraph = Paragraph::new(text).block(block).scroll((
        u16::try_from(app.detail_scroll).unwrap_or(u16::MAX),
        u16::try_from(app.detail_hscroll).unwrap_or(u16::MAX),
    ));
    frame.render_widget(paragraph, area);

    if line_count > inner_height {
        let mut state = ScrollbarState::new(line_count)
            .position(app.detail_scroll)
            .viewport_content_length(inner_height);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None),
            area.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            &mut state,
        );
    }
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    if area.height == 0 {
        return;
    }

    let mut spans = Vec::new();
    if let Some(status) = &app.status {
        let style = match status.kind {
            StatusKind::Info => theme::accent(),
            StatusKind::Ok => theme::green(),
            StatusKind::Error => theme::red(),
        };
        spans.push(Span::styled(" ", style));
        spans.push(Span::styled(status.text.clone(), style));
    } else {
        for (key, description) in [
            ("q", "quit"),
            ("?", "help"),
            ("f", "filter"),
            ("v", "view"),
            ("m", "panes"),
            ("r", "follow"),
            ("b", "back"),
            ("Tab", "focus"),
            ("i", "info"),
        ] {
            spans.push(Span::styled(
                format!(" {key} "),
                Style::default()
                    .fg(theme::ACCENT)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(description.to_string(), theme::dim()));
        }
    }

    let mut line = Line::from(spans);
    let right = app.selected_path();
    let left_width = line_width(&line);
    let right_width = UnicodeWidthStr::width(right.as_str());
    if !right.is_empty() && left_width + right_width + 2 < area.width as usize {
        let gap = area.width as usize - left_width - right_width - 2;
        line.spans.push(Span::raw(" ".repeat(gap)));
        line.spans.push(Span::styled(right, theme::faint()));
        line.spans.push(Span::raw(" "));
    }

    frame.render_widget(Block::default().style(theme::panel()), area);
    frame.render_widget(Paragraph::new(line), area);
}

fn draw_popup(frame: &mut Frame, app: &mut App) {
    let Some(popup) = app.popup.as_mut() else {
        return;
    };

    let area = centered_rect(frame.area(), 84, 84);
    if area.height < 3 || area.width < 8 {
        return;
    }
    frame.render_widget(Clear, area);

    let inner_height = area.height.saturating_sub(2) as usize;
    popup.viewport_height = inner_height;
    popup.scroll = popup.scroll.min(popup.max_scroll());
    let scroll = popup.scroll;

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme::ACCENT))
        .style(Style::default().bg(theme::POPUP_BG))
        .title(Line::from(vec![
            Span::raw(" "),
            Span::styled(popup.title, theme::accent().add_modifier(Modifier::BOLD)),
            Span::raw(" "),
        ]))
        .title_bottom(Line::from(Span::styled(
            " Esc close · ↑↓ scroll ",
            theme::dim(),
        )));

    let text = Text::from(popup.lines.clone());
    let paragraph = Paragraph::new(text)
        .block(block)
        .scroll((u16::try_from(scroll).unwrap_or(u16::MAX), 0));
    frame.render_widget(paragraph, area);

    if popup.lines.len() > inner_height {
        let mut state = ScrollbarState::new(popup.lines.len())
            .position(scroll)
            .viewport_content_length(inner_height);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None),
            area.inner(Margin {
                vertical: 1,
                horizontal: 0,
            }),
            &mut state,
        );
    }
}

fn centered_rect(area: Rect, percent_x: u16, percent_y: u16) -> Rect {
    let vertical = Layout::vertical([
        Constraint::Percentage((100 - percent_y) / 2),
        Constraint::Percentage(percent_y),
        Constraint::Percentage((100 - percent_y) / 2),
    ])
    .split(area);
    let horizontal = Layout::horizontal([
        Constraint::Percentage((100 - percent_x) / 2),
        Constraint::Percentage(percent_x),
        Constraint::Percentage((100 - percent_x) / 2),
    ])
    .split(vertical[1]);
    horizontal[1]
}

fn line_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{LayoutMode, ViewMode};
    use crate::arxml::load_paths;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;
    use std::path::PathBuf;

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/arxml/demo")
    }

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn render(terminal: &mut Terminal<TestBackend>, app: &mut App) {
        terminal.draw(|frame| draw(frame, app)).unwrap();
    }

    #[test]
    fn renders_tree_detail_filter_and_popups() {
        let loaded = load_paths(&[fixture()]).unwrap();
        let mut app = App::new(
            loaded.model,
            loaded.warnings,
            ViewMode::Logical,
            LayoutMode::Horizontal,
            45,
        );
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        render(&mut terminal, &mut app);

        for _ in 0..3 {
            app.on_event(key(KeyCode::Char('m')));
            render(&mut terminal, &mut app);
        }

        app.on_event(key(KeyCode::Char('v')));
        render(&mut terminal, &mut app);
        app.on_event(key(KeyCode::Char('v')));

        app.on_event(key(KeyCode::Tab));
        app.on_event(key(KeyCode::Down));
        render(&mut terminal, &mut app);

        app.on_event(key(KeyCode::Char('f')));
        for ch in "door".chars() {
            app.on_event(key(KeyCode::Char(ch)));
            render(&mut terminal, &mut app);
        }
        assert!(app.filtering());
        assert!(!app.filter_matches.is_empty());
        app.on_event(key(KeyCode::Enter));
        render(&mut terminal, &mut app);

        app.on_event(key(KeyCode::Char('?')));
        render(&mut terminal, &mut app);
        app.on_event(key(KeyCode::Esc));

        app.on_event(key(KeyCode::Char('i')));
        render(&mut terminal, &mut app);
        app.on_event(key(KeyCode::Esc));

        app.on_event(key(KeyCode::Esc));
        app.on_event(key(KeyCode::Char('q')));
        assert!(app.should_quit);
    }

    #[test]
    fn renders_in_small_terminal() {
        let loaded = load_paths(&[fixture()]).unwrap();
        let mut app = App::new(
            loaded.model,
            loaded.warnings,
            ViewMode::Logical,
            LayoutMode::Vertical,
            40,
        );
        let mut terminal = Terminal::new(TestBackend::new(30, 10)).unwrap();
        render(&mut terminal, &mut app);
        app.on_event(key(KeyCode::Char('f')));
        for ch in "x".chars() {
            app.on_event(key(KeyCode::Char(ch)));
            render(&mut terminal, &mut app);
        }
        app.on_event(key(KeyCode::Esc));
        render(&mut terminal, &mut app);
    }
}
