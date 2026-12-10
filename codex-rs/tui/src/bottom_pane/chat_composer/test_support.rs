use super::ChatComposer;
use crate::app_event::AppEvent;
use crate::bottom_pane::AppEventSender;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::unbounded_channel;

pub(super) fn new_test_composer() -> (ChatComposer, UnboundedReceiver<AppEvent>) {
    let (tx, rx) = unbounded_channel::<AppEvent>();
    let sender = AppEventSender::new(tx);
    (
        ChatComposer::new(
            /*has_input_focus*/ true,
            sender,
            /*enhanced_keys_supported*/ false,
            "Ask Mikodex to do anything".to_string(),
            /*disable_paste_burst*/ false,
        ),
        rx,
    )
}
