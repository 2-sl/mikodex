use crate::app_event::AppEvent;
use crate::app_event::TuiPreference;
use crate::chatwidget::tests::make_chatwidget_manual_with_sender;
use crate::empty_state_animation::EmptyStateAnimation;
use crate::slash_command::SlashCommand;
use codex_protocol::ThreadId;

#[tokio::test]
async fn mikodex_task_command_uses_current_thread_as_parent() {
    let (mut chat, _sender, mut events, _ops) = make_chatwidget_manual_with_sender().await;
    let parent_thread_id = ThreadId::new();
    chat.thread_id = Some(parent_thread_id);

    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Task,
        "Review the sidebar".to_string(),
        Vec::new(),
    );

    let event = events.try_recv().expect("child task request");
    assert!(matches!(
        event,
        AppEvent::CreateMikodexChildTask {
            parent_thread_id: event_parent,
            prompt,
        } if event_parent == parent_thread_id && prompt == "Review the sidebar"
    ));
}

#[tokio::test]
async fn mikodex_render_and_sidebar_commands_dispatch_saved_preferences() {
    let (mut chat, _sender, mut events, _ops) = make_chatwidget_manual_with_sender().await;
    while events.try_recv().is_ok() {}

    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Render,
        "table off".to_owned(),
        Vec::new(),
    );
    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Sidebar,
        "agent-command-center off".to_owned(),
        Vec::new(),
    );
    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Sidebar,
        "acc on".to_owned(),
        Vec::new(),
    );
    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Sidebar,
        "cl off".to_owned(),
        Vec::new(),
    );

    let emitted: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).collect();
    assert!(emitted.iter().any(|event| matches!(
        event,
        AppEvent::UpdateTuiPreference(TuiPreference::RenderTables(false))
    )));
    assert!(emitted.iter().any(|event| matches!(
        event,
        AppEvent::UpdateTuiPreference(TuiPreference::AgentCommandCenterSidebar(false))
    )));
    assert!(emitted.iter().any(|event| matches!(
        event,
        AppEvent::UpdateTuiPreference(TuiPreference::AgentCommandCenterSidebar(true))
    )));
    assert!(emitted.iter().any(|event| matches!(
        event,
        AppEvent::UpdateTuiPreference(TuiPreference::CommandListSidebar(false))
    )));
}

#[tokio::test]
async fn mikodex_background_command_toggle_persists() {
    let (mut chat, _sender, _events, _ops) = make_chatwidget_manual_with_sender().await;
    let home = chat.config.codex_home.clone();

    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Background,
        "off".to_owned(),
        Vec::new(),
    );
    assert!(!EmptyStateAnimation::for_home(home.as_path()).is_background_enabled());

    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Background,
        "on".to_owned(),
        Vec::new(),
    );
    assert!(EmptyStateAnimation::for_home(home.as_path()).is_background_enabled());
}

#[tokio::test]
async fn mikodex_panel_layout_command_normalizes_and_resets() {
    let (mut chat, _sender, mut events, _ops) = make_chatwidget_manual_with_sender().await;
    while events.try_recv().is_ok() {}

    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Layout,
        "set columns(acc:1,rows(main:2,side:1):3,cl:1)".to_owned(),
        Vec::new(),
    );
    let expected = "v1:columns(agent-command-center,rows(main:2,side-session):3,command-list)";
    assert!(events.try_recv().is_ok_and(|event| matches!(
        event,
        AppEvent::UpdateTuiPreference(TuiPreference::PanelLayout(layout))
            if layout == expected
    )));

    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Layout,
        "reset".to_owned(),
        Vec::new(),
    );
    assert!(events.try_recv().is_ok_and(|event| matches!(
        event,
        AppEvent::UpdateTuiPreference(TuiPreference::PanelLayout(layout))
            if layout.is_empty()
    )));

    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Layout,
        "set columns(acc,cl)".to_owned(),
        Vec::new(),
    );
    let mut emitted_layout_update = false;
    while let Ok(event) = events.try_recv() {
        emitted_layout_update |= matches!(
            event,
            AppEvent::UpdateTuiPreference(TuiPreference::PanelLayout(_))
        );
    }
    assert!(!emitted_layout_update);
}

#[tokio::test]
async fn mikodex_panel_layout_edit_command_opens_visual_editor() {
    let (mut chat, _sender, mut events, _ops) = make_chatwidget_manual_with_sender().await;
    while events.try_recv().is_ok() {}

    chat.handle_slash_command_with_args_dispatch(
        SlashCommand::Layout,
        "edit".to_owned(),
        Vec::new(),
    );

    assert!(
        events
            .try_recv()
            .is_ok_and(|event| matches!(event, AppEvent::OpenPanelLayoutEditor))
    );
}
