//! Source-backed Markdown search. Filesystem access is confined to workspace refresh.
mod cache;
mod context;
mod db;
mod graph;
mod parser;
mod search;
mod workspace;

pub use context::{Context, Expansion, Scope};
pub use parser::{Flavor, Span};
pub use search::{Case, Query, SearchLine};
pub use workspace::{Options, Stats, Workspace};
