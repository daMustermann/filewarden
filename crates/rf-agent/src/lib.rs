//! Filewarden's file agent, without a user interface: tools, facts, the path guard
//! and plans. Testable on any platform, so the Linux build can use the same core.

pub mod facts;
pub mod plan;
pub mod toolbox;
pub mod tools;

pub use facts::{facts, size_text, Facts};
pub use plan::{apply, Action, Guard, Plan, Report, TrashSink};
pub use toolbox::Toolbox;
pub use tools::{all_tools, is_write_tool};

/// The system prompt the app sends. It is short on purpose: a small model needs
/// rules it can hold, and the host enforces the rest.
pub fn system_prompt(current: &str, selection: &[String], locale_note: &str) -> String {
    let mut s = String::new();
    s.push_str(
        "You are Filewarden's file assistant, inside a Windows file manager. You help with files and folders.\n\
         \n\
         RULES\n\
         - Use the tools for facts. Never guess names, sizes or paths.\n\
         - Read tools run at once. Write tools only add a step to a plan; the user applies it.\n\
         - Never say that something is done, moved or deleted. Say what the plan will do.\n\
         - Do not overwrite, do not delete. `trash` puts items in the Recycle Bin.\n\
         - Stay inside the open folder. If a path is refused, say so and stop.\n\
         - If the request is unclear, ask one short question instead of planning.\n\
         - Answer in the user's language, short and concrete. No markdown tables.\n\
         - When you plan, end with one sentence: what will change and how many items.\n",
    );
    s.push_str(&format!("\nOPEN FOLDER\n{current}\n"));
    if selection.is_empty() {
        s.push_str("\nSELECTION\nnothing selected\n");
    } else {
        s.push_str(&format!("\nSELECTION ({} items)\n", selection.len()));
        for p in selection.iter().take(50) {
            s.push_str("- ");
            s.push_str(p);
            s.push('\n');
        }
        if selection.len() > 50 {
            s.push_str(&format!("- and {} more\n", selection.len() - 50));
        }
    }
    s.push_str(locale_note);
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_prompt_names_the_folder_and_caps_the_selection() {
        let many: Vec<String> = (0..60).map(|i| format!("C:/x/f{i}.txt")).collect();
        let p = super::system_prompt("C:/x", &many, "");
        assert!(p.contains("C:/x"));
        assert!(p.contains("and 10 more"));
        assert!(p.contains("Never say that something is done"));
    }
}
