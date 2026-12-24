//! Soft deletes with cascading delete, restore and force delete for Laravel Rust.
//!
//! Build a [`Cascade`] graph of [`Table`]s, then call [`Cascade::delete`], [`Cascade::restore`],
//! [`Cascade::force_delete`] or [`Cascade::plan`] (a dry run). Every operation runs in one
//! transaction, reads its whole plan first, checks [`OnDelete::Restrict`] relations, then writes in
//! key chunks. See the README for the full guide and `llms.txt` for a one-page summary.
//!
//! ```no_run
//! # async fn demo() -> laravel::Result<()> {
//! use laravel_cascade_soft_deletes::{Cascade, Table};
//!
//! let cascade = Cascade::new()
//!     .table(Table::new("posts").has_many("comments", "post_id").pivot("post_tag", "post_id"))
//!     .table(Table::new("comments"))
//!     .table(Table::new("post_tag").hard().keyless());
//! let report = cascade.delete("posts", 42_i64).await?;
//! assert_eq!(report.rows("posts"), 1);
//! cascade.restore("posts", 42_i64).await?;
//! # Ok(()) }
//! ```
//!
//! Community port of `dyrynda/laravel-cascade-soft-deletes` (MIT, Michael Dyrynda), with features
//! of `askedio/laravel-soft-cascade` and `shiftonelabs/laravel-cascade-deletes`.
#![cfg_attr(docsrs, feature(doc_cfg))]

mod config;
pub mod events;
mod graph;
mod keys;
mod model;
mod provider;
mod report;
mod run;
pub mod testing;

pub use config::{CascadeConfig, Options, RestoreMode};
pub use graph::{Cascade, OnDelete, Relation, Table};
pub use keys::{KeyKind, Keys};
pub use model::{SoftDeletes, only_trashed, with_trashed, without_trashed};
pub use provider::CascadeServiceProvider;
pub use report::{Action, Blocked, Operation, Report, TableCount};
pub use run::Target;

/// What can go wrong. Every operation returns `laravel::Result`; get this back with
/// `error.downcast_ref::<CascadeError>()`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CascadeError {
    /// A relation or an operation names a table the graph doesn't declare.
    #[error("the cascade graph has no table `{0}`")]
    UnknownTable(String),
    /// A keyless table was given relations, or used as the start of an operation.
    #[error("table `{0}` has no key column, so it can't have relations or start an operation")]
    KeylessParent(String),
    /// A restore was asked of a table without a soft-delete column.
    #[error("table `{0}` is not soft-deletable")]
    NotSoftDeletable(String),
    /// The keys given are of another type than the table's key.
    #[error("the keys given for `{0}` are not of its key type")]
    KeyKindMismatch(String),
    /// A model's key is not an integer, text or UUID.
    #[error("unsupported key type: use an integer, text or UUID key")]
    UnsupportedKey,
    /// A restrict relation still has live rows.
    #[error("cannot delete from `{}`: {} live row(s) in `{}` (relation `{}`)", .0.parent, .0.rows, .0.child, .0.relation)]
    Restricted(Blocked),
    /// The cascade went deeper than `max_depth`.
    #[error("the cascade reached `{table}` at depth {depth}, deeper than the max depth")]
    TooDeep {
        /// The table reached.
        table: String,
        /// Its depth.
        depth: usize,
    },
    /// A config value is invalid.
    #[error("invalid config: {0}")]
    Config(String),
}
