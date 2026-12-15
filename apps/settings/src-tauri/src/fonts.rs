//! The fonts installed on the computer, for the family pickers.

/// Every family the system knows, sorted as the pickers show them.
#[tauri::command]
pub fn list_fonts() -> Vec<String> {
    norbanner_shell::user_fonts::all_installed()
}
