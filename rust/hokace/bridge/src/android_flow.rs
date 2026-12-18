//! Process-held [`hokace_core::android_host::AutomaticFlow`] state for Android, reached through
//! `RustWorkerBridge.flow`.

use std::sync::{LazyLock, Mutex};

use hokace_core::android_host::{AndroidPlatform, FlowState, dispatch_flow};

use crate::android_worker::AndroidDevice;

/// Held across ticks in this process. Recovers cleanly from a panic by resetting in-memory state.
static FLOW: LazyLock<Mutex<FlowState>> = LazyLock::new(Mutex::default);

/// Run one JSON command against the process [`hokace_core::android_host::AutomaticFlow`] and
/// return the JSON response.
pub fn handle(command: &str) -> Result<String, String> {
    let mut state = match FLOW.lock() {
        Ok(state) => state,
        Err(poisoned) => {
            let mut state = poisoned.into_inner();
            *state = FlowState::default();
            FLOW.clear_poison();
            state
        }
    };
    let device = AndroidDevice;
    let files_dir = device.files_dir().map_err(|error| error.to_string())?;
    let platform = AndroidPlatform::new(files_dir.clone(), &device);
    dispatch_flow(files_dir, &platform, &mut state, command).map(|response| response.to_string())
}
