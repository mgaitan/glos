//! Source-backed Markdown search. Filesystem access is confined to workspace refresh.
mod cache;
mod context;
mod db;
mod graph;
mod navigation;
mod parser;
mod search;
mod workspace;

pub use context::{Context, ContextSize, Expansion, Scope};
pub use navigation::{Heading, Link, Location, Selector};
pub use parser::{Flavor, Span};
pub use search::{Case, Query, SearchKind, SearchLine};
pub use workspace::{Options, Stats, Workspace};
