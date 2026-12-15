//! Power actions requested by the shell. Parked for now: they only log.

#[derive(Debug)]
pub enum PowerAction {
    Sleep,
    SetPlan { guid: String },
}

pub fn execute(action: PowerAction) {
    match action {
        PowerAction::Sleep => {
            // Later: release held virtual input, tell the shell, then
            // SetSuspendState(false, false, false).
            crate::log!("[power] sleep requested (not implemented yet)");
        }
        PowerAction::SetPlan { guid } => {
            crate::log!("[power] set plan {guid} requested (not implemented yet)");
        }
    }
}
