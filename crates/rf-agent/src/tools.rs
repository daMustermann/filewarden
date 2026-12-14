//! What the assistant may do, as JSON Schema functions. Kept in one place: the
//! endpoints get these definitions, the panel shows them, and the training data
//! later uses the same names.

use rf_ai::ToolDef;
use serde_json::{json, Value};

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

fn s(desc: &str) -> Value {
    json!({ "type": "string", "description": desc })
}

fn n(desc: &str) -> Value {
    json!({ "type": "integer", "description": desc, "minimum": 1 })
}

/// The read-only tools, safe to run without asking.
pub fn read_tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "list_folder".into(),
            description: "List a folder. Returns names, kinds, sizes and the modified time. Paths are absolute or relative to the open folder.".into(),
            parameters: obj(
                json!({
                    "path": s("Folder to list. Empty: the open folder."),
                    "depth": json!({ "type": "integer", "description": "How many levels to walk, 1 to 3.", "minimum": 1, "maximum": 3 }),
                    "include_hidden": json!({ "type": "boolean", "description": "Also list dot-files and hidden items." }),
                    "limit": n("Most entries to return (1 to 500).")
                }),
                &[],
            ),
        },
        ToolDef {
            name: "find_files".into(),
            description: "Find files by name under a folder. `*` and `?` are wildcards; the match ignores case.".into(),
            parameters: obj(
                json!({
                    "pattern": s("Name pattern, for example *.pdf or invoice*."),
                    "path": s("Folder to search. Empty: the open folder."),
                    "max_depth": json!({ "type": "integer", "description": "How deep to search, 1 to 10.", "minimum": 1, "maximum": 10 }),
                    "limit": n("Most results (1 to 300).")
                }),
                &["pattern"],
            ),
        },
        ToolDef {
            name: "search_text".into(),
            description: "Search inside text files for a piece of text (case-insensitive). Binary files are skipped.".into(),
            parameters: obj(
                json!({
                    "pattern": s("The text to find."),
                    "path": s("Folder to search. Empty: the open folder."),
                    "glob": s("Only files whose name matches this pattern, for example *.md."),
                    "max_hits": n("Most hits (1 to 100).")
                }),
                &["pattern"],
            ),
        },
        ToolDef {
            name: "file_info".into(),
            description: "Everything known about one file: size, extension, real type from its first bytes, dates, preview kind.".into(),
            parameters: obj(json!({ "path": s("The file or folder.") }), &["path"]),
        },
        ToolDef {
            name: "read_text".into(),
            description: "Read the beginning of a text file. Use it for code, logs, notes, CSV and configuration.".into(),
            parameters: obj(
                json!({
                    "path": s("The text file."),
                    "max_bytes": json!({ "type": "integer", "description": "Most bytes to read, up to 262144.", "minimum": 1, "maximum": 262144 })
                }),
                &["path"],
            ),
        },
        ToolDef {
            name: "read_document".into(),
            description: "Read the text of an Office-family document: DOCX, XLSX, PPTX, ODT/ODS/ODP, RTF, HTML. PDF text is not supported; use preview for a PDF page.".into(),
            parameters: obj(
                json!({
                    "path": s("The document."),
                    "max_chars": json!({ "type": "integer", "description": "Most characters to return, up to 200000.", "minimum": 1, "maximum": 200000 })
                }),
                &["path"],
            ),
        },
        ToolDef {
            name: "read_image_text".into(),
            description: "Read the text in an image with Windows OCR: screenshots, scans, photos of pages. Nothing leaves the PC for this.".into(),
            parameters: obj(
                json!({
                    "path": s("The image (PNG, JPEG, TIFF and other common formats)."),
                    "max_chars": json!({ "type": "integer", "description": "Most characters to return, up to 200000.", "minimum": 1, "maximum": 200000 })
                }),
                &["path"],
            ),
        },
        ToolDef {
            name: "preview".into(),
            description: "Look at one item the way the preview pane does: a text excerpt, or the image itself when the endpoint can see images.".into(),
            parameters: obj(json!({ "path": s("The file to preview.") }), &["path"]),
        },
        ToolDef {
            name: "disk_usage".into(),
            description: "What takes space in a folder: the largest files and folders, with sizes.".into(),
            parameters: obj(
                json!({
                    "path": s("Folder to measure. Empty: the open folder."),
                    "limit": n("How many entries (1 to 50).")
                }),
                &[],
            ),
        },
        ToolDef {
            name: "recent_changes".into(),
            description: "Files changed in the last hours under a folder.".into(),
            parameters: obj(
                json!({
                    "path": s("Folder to look in. Empty: the open folder."),
                    "minutes": json!({ "type": "integer", "description": "How far back, 1 to 10080 minutes.", "minimum": 1, "maximum": 10080 }),
                    "limit": n("Most results (1 to 100).")
                }),
                &[],
            ),
        },
    ]
}

/// Tools that change something. They never run while the model is talking: each
/// call becomes a step of a plan, and the user applies the plan.
pub fn write_tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "create_folder".into(),
            description: "Plan a new folder.".into(),
            parameters: obj(json!({ "path": s("The folder to create.") }), &["path"]),
        },
        ToolDef {
            name: "rename".into(),
            description: "Plan to rename one file or folder in place. Give only the new name, not a path.".into(),
            parameters: obj(
                json!({
                    "path": s("The item to rename."),
                    "new_name": s("The new name, with its extension, without a path.")
                }),
                &["path", "new_name"],
            ),
        },
        ToolDef {
            name: "move".into(),
            description: "Plan to move items into a folder. Nothing is overwritten.".into(),
            parameters: obj(
                json!({
                    "paths": json!({ "type": "array", "items": { "type": "string" }, "description": "Items to move." }),
                    "dest": s("The destination folder.")
                }),
                &["paths", "dest"],
            ),
        },
        ToolDef {
            name: "copy".into(),
            description: "Plan to copy items into a folder. Nothing is overwritten.".into(),
            parameters: obj(
                json!({
                    "paths": json!({ "type": "array", "items": { "type": "string" }, "description": "Items to copy." }),
                    "dest": s("The destination folder.")
                }),
                &["paths", "dest"],
            ),
        },
        ToolDef {
            name: "trash".into(),
            description: "Plan to move items to the Recycle Bin. Use it instead of deleting.".into(),
            parameters: obj(
                json!({ "paths": json!({ "type": "array", "items": { "type": "string" }, "description": "Items to put in the Recycle Bin." }) }),
                &["paths"],
            ),
        },
        ToolDef {
            name: "write_text".into(),
            description: "Plan a new text file. Existing files are never overwritten.".into(),
            parameters: obj(
                json!({
                    "path": s("The new file."),
                    "content": s("The text to write.")
                }),
                &["path", "content"],
            ),
        },
    ]
}

pub fn all_tools() -> Vec<ToolDef> {
    let mut v = read_tools();
    v.extend(write_tools());
    v
}

pub fn is_write_tool(name: &str) -> bool {
    write_tools().iter().any(|t| t.name == name)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_tool_has_a_schema_and_a_unique_name() {
        let all = super::all_tools();
        let mut seen = std::collections::HashSet::new();
        for t in &all {
            assert!(seen.insert(t.name.clone()), "{} twice", t.name);
            assert_eq!(t.parameters["type"], "object");
            assert!(t.parameters["properties"].is_object());
            assert!(!t.description.is_empty());
        }
        assert_eq!(all.len(), 16);
        assert!(super::is_write_tool("trash"));
        assert!(!super::is_write_tool("list_folder"));
    }
}
