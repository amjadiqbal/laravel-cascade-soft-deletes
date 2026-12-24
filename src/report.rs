//! What a cascade did, or would do.

use crate::keys::Keys;

/// The three operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// A soft delete, cascading to children.
    Delete,
    /// A restore of soft-deleted rows, cascading to children.
    Restore,
    /// A hard delete, children first.
    ForceDelete,
}

/// What a step does to its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Sets the soft-delete column.
    SoftDelete,
    /// Clears the soft-delete column.
    Restore,
    /// Deletes the rows for good.
    Delete,
    /// Sets the foreign key to `NULL`.
    Nullify,
}

/// Rows of one table that one action touched.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TableCount {
    /// The table.
    pub table: String,
    /// The action.
    pub action: Action,
    /// How many rows.
    pub rows: u64,
}

/// A restrict relation that stopped (or would stop) the operation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Blocked {
    /// The parent table being deleted.
    pub parent: String,
    /// The relation's name.
    pub relation: String,
    /// The child table.
    pub child: String,
    /// How many live child rows exist.
    pub rows: u64,
}

/// The result of an operation, or of a dry-run plan.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Report {
    /// The operation.
    pub operation: Operation,
    /// The table it started from.
    pub root: String,
    /// The root rows it started from (after skipping rows already in the target state).
    pub root_keys: Keys,
    /// Rows touched per table and action, in the order the tables were first reached.
    pub tables: Vec<TableCount>,
    /// Restrict relations that stopped it. Non-empty only in a dry-run plan; a real run fails
    /// instead.
    pub blocked: Vec<Blocked>,
    /// `true` for a plan, which wrote nothing.
    pub dry_run: bool,
    /// The soft-delete time a delete wrote, as RFC 3339 text.
    pub stamp: Option<String>,
    /// Who ran it, from [`Cascade::acting_as`](crate::Cascade::acting_as).
    pub actor: Option<String>,
}

impl Report {
    /// Rows touched across every table, the root included.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.tables.iter().map(|t| t.rows).sum()
    }

    /// Rows touched in `table`, by any action.
    #[must_use]
    pub fn rows(&self, table: &str) -> u64 {
        self.tables
            .iter()
            .filter(|t| t.table == table)
            .map(|t| t.rows)
            .sum()
    }

    /// Rows that `action` touched in `table`.
    #[must_use]
    pub fn rows_by(&self, table: &str, action: Action) -> u64 {
        self.tables
            .iter()
            .filter(|t| t.table == table && t.action == action)
            .map(|t| t.rows)
            .sum()
    }

    /// Whether the operation can run (no restrict relation stops it).
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        self.blocked.is_empty()
    }

    pub(crate) fn add(&mut self, table: &str, action: Action, rows: u64) {
        if let Some(entry) = self
            .tables
            .iter_mut()
            .find(|t| t.table == table && t.action == action)
        {
            entry.rows += rows;
        } else {
            self.tables.push(TableCount {
                table: table.to_string(),
                action,
                rows,
            });
        }
    }
}
