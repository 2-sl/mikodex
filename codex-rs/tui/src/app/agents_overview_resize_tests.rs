use super::*;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use ratatui::layout::Rect;
use ratatui::layout::Size;

fn mouse(kind: MouseEventKind, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column: 10,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn set_terminal_size(tui: &mut crate::Tui, size: Size) {
    tui.terminal = crate::tui::Terminal::with_screen_size_and_cursor_position_for_test(
        ratatui::backend::CrosstermBackend::new(std::io::stdout()),
        size,
        Default::default(),
    );
}

#[tokio::test]
async fn mikodex_docked_details_drag_clamps_height_and_finishes_on_release() -> anyhow::Result<()> {
    let mut app = make_test_app().await;
    let mut tui = crate::tui::test_support::make_test_tui()?;
    set_terminal_size(&mut tui, Size::new(/*width*/ 120, /*height*/ 40));
    {
        let mut view = app.agents_overview.view_state.lock().unwrap();
        view.details_divider_area = Some(Rect::new(
            /*x*/ 10, /*y*/ 20, /*width*/ 100, /*height*/ 1,
        ));
        view.docked_details_height = Some(12);
        view.docked_area_height = 40;
    }

    assert!(app.handle_agents_overview_details_mouse(
        &mut tui,
        mouse(MouseEventKind::Down(MouseButton::Left), 20),
    ));
    assert!(app.agents_overview.details_divider_drag.is_some());
    assert!(
        app.agents_overview
            .view_state
            .lock()
            .unwrap()
            .docked_details_resizing
    );

    assert!(app.handle_agents_overview_details_mouse(
        &mut tui,
        mouse(MouseEventKind::Drag(MouseButton::Left), 0),
    ));
    pretty_assertions::assert_eq!(
        app.agents_overview
            .view_state
            .lock()
            .unwrap()
            .docked_details_height,
        Some(27),
        "the list keeps at least twelve rows plus the divider",
    );

    assert!(app.handle_agents_overview_details_mouse(
        &mut tui,
        mouse(MouseEventKind::Drag(MouseButton::Left), 39),
    ));
    pretty_assertions::assert_eq!(
        app.agents_overview
            .view_state
            .lock()
            .unwrap()
            .docked_details_height,
        Some(8),
        "details keep their minimum height",
    );
    assert!(app.handle_agents_overview_details_mouse(
        &mut tui,
        mouse(MouseEventKind::Up(MouseButton::Left), 39),
    ));
    assert!(app.agents_overview.details_divider_drag.is_none());
    assert!(
        !app.agents_overview
            .view_state
            .lock()
            .unwrap()
            .docked_details_resizing
    );
    Ok(())
}

#[tokio::test]
async fn mikodex_docked_details_drag_cancels_after_viewport_resize() -> anyhow::Result<()> {
    let mut app = make_test_app().await;
    let mut tui = crate::tui::test_support::make_test_tui()?;
    set_terminal_size(&mut tui, Size::new(/*width*/ 120, /*height*/ 40));
    {
        let mut view = app.agents_overview.view_state.lock().unwrap();
        view.details_divider_area = Some(Rect::new(
            /*x*/ 10, /*y*/ 20, /*width*/ 100, /*height*/ 1,
        ));
        view.docked_details_height = Some(12);
        view.docked_area_height = 40;
    }
    assert!(app.handle_agents_overview_details_mouse(
        &mut tui,
        mouse(MouseEventKind::Down(MouseButton::Left), 20),
    ));

    let current: Rect = tui.prepare_draw_size()?.into();
    if let Some(drag) = &mut app.agents_overview.details_divider_drag {
        drag.screen = Rect::new(
            current.x,
            current.y,
            current.width.saturating_add(1),
            current.height,
        );
    }
    assert!(!app.handle_agents_overview_details_mouse(
        &mut tui,
        mouse(MouseEventKind::Drag(MouseButton::Left), 18),
    ));
    assert!(app.agents_overview.details_divider_drag.is_none());
    assert!(
        !app.agents_overview
            .view_state
            .lock()
            .unwrap()
            .docked_details_resizing
    );
    Ok(())
}
