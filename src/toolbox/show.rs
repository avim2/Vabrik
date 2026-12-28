// show_page: a chat that belongs to no project shows the owner something made to be looked at. The page is kept in every version
// (pages.rs), stands in the chat as a card, and opens on the PC and on the phone the way a project's page does. A project's chats
// have publish_page for it, whose pages belong to the project.
use super::{Answer, Here, Part, Tool};
use serde_json::Value;

pub const TOOL: Tool = Tool {
    name: "show_page",
    label: "Show a page",
    about: "Show the owner a page: a report, a comparison, a chart, a small tool. Not for a short answer. Give content (Markdown, or one whole HTML page that loads nothing from outside) or file. The same title again makes a new version.",
    parts: &[
        Part { name: "title", kind: "string", about: "its title", must: true, only: &[] },
        Part { name: "content", kind: "string", about: "the page itself", must: false, only: &[] },
        Part { name: "file", kind: "string", about: "or an HTML, SVG, Markdown or text file", must: false, only: &[] },
        Part { name: "about", kind: "string", about: "what it shows, in a line", must: false, only: &[] },
        Part { name: "change", kind: "string", about: "what is new in this version", must: false, only: &[] },
    ],
    writes: "a page in Vabrik",
    fits: |h: &Here| h.project.is_none(),
    run: |p: &Value, h: &Here| -> Result<Answer, String> { (h.show)(p) },
};
