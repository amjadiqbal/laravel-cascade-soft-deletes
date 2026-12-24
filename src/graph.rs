//! The cascade graph: tables, their soft-delete columns, and the relations between them.

use std::collections::BTreeMap;

use laravel::model::Model;

use crate::config::Options;
use crate::keys::KeyKind;

/// What happens to a relation's rows when the parent is deleted or force deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnDelete {
    /// Delete the rows too: soft when their table is soft-deletable, hard otherwise. Restored with the
    /// parent.
    Cascade,
    /// Refuse the whole operation while live rows exist.
    Restrict,
    /// Set the foreign key to `NULL`.
    Nullify,
    /// Leave the rows alone.
    Keep,
}

/// One relation from a parent table to the child rows that point at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relation {
    /// The relation's name, used in reports. Defaults to the child table.
    pub name: String,
    /// The child table.
    pub child: String,
    /// The child column that holds the parent's key.
    pub foreign_key: String,
    /// For a polymorphic relation, the child's type column and the value that names this parent.
    pub morph: Option<(String, String)>,
    /// What happens to the rows.
    pub on_delete: OnDelete,
}

impl Relation {
    /// A relation from a parent to `child` rows whose `foreign_key` holds the parent's key.
    #[must_use]
    pub fn new(
        child: impl Into<String>,
        foreign_key: impl Into<String>,
        on_delete: OnDelete,
    ) -> Self {
        let child = child.into();
        Self {
            name: child.clone(),
            child,
            foreign_key: foreign_key.into(),
            morph: None,
            on_delete,
        }
    }

    /// Names the relation in reports, such as `comments`.
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Makes the relation polymorphic: only child rows whose `type_column` equals `type_value`.
    #[must_use]
    pub fn morph(mut self, type_column: impl Into<String>, type_value: impl Into<String>) -> Self {
        self.morph = Some((type_column.into(), type_value.into()));
        self
    }
}

/// A table in the cascade graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub(crate) name: String,
    pub(crate) key: Option<String>,
    pub(crate) key_kind: KeyKind,
    pub(crate) deleted_at: Option<String>,
    pub(crate) relations: Vec<Relation>,
}

impl Table {
    /// A soft-deletable table with an integer `id` key and a `deleted_at` column.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            key: Some("id".into()),
            key_kind: KeyKind::Int,
            deleted_at: Some("deleted_at".into()),
            relations: Vec::new(),
        }
    }

    /// The table of a Laravel Rust model, with the model's key column.
    #[must_use]
    pub fn model<M: Model>() -> Self {
        let mut table = Self::new(M::META.table);
        table.key = Some(M::META.key.name().to_string());
        table
    }

    /// A table whose rows are deleted for good (no soft-delete column), such as a pivot table.
    #[must_use]
    pub fn hard(mut self) -> Self {
        self.deleted_at = None;
        self
    }

    /// Uses `column` as the soft-delete column instead of `deleted_at`.
    #[must_use]
    pub fn deleted_at(mut self, column: impl Into<String>) -> Self {
        self.deleted_at = Some(column.into());
        self
    }

    /// Sets the key column and its type.
    #[must_use]
    pub fn key(mut self, column: impl Into<String>, kind: KeyKind) -> Self {
        self.key = Some(column.into());
        self.key_kind = kind;
        self
    }

    /// Sets the key's type, keeping its column.
    #[must_use]
    pub const fn key_kind(mut self, kind: KeyKind) -> Self {
        self.key_kind = kind;
        self
    }

    /// Marks the table as having no single key column, such as a pivot table. A keyless table
    /// can't have relations of its own.
    #[must_use]
    pub fn keyless(mut self) -> Self {
        self.key = None;
        self
    }

    /// Adds any relation.
    #[must_use]
    pub fn relation(mut self, relation: Relation) -> Self {
        self.relations.push(relation);
        self
    }

    /// Child rows of `child` (a has-many or has-one) are deleted and restored with this table.
    #[must_use]
    pub fn has_many(self, child: impl Into<String>, foreign_key: impl Into<String>) -> Self {
        self.relation(Relation::new(child, foreign_key, OnDelete::Cascade))
    }

    /// The same as [`Self::has_many`], for a has-one relation.
    #[must_use]
    pub fn has_one(self, child: impl Into<String>, foreign_key: impl Into<String>) -> Self {
        self.has_many(child, foreign_key)
    }

    /// Polymorphic children (a morph-many or morph-one): rows of `child` whose `type_column` is
    /// `type_value` and whose `id_column` holds this table's key.
    #[must_use]
    pub fn morph_many(
        self,
        child: impl Into<String>,
        type_column: impl Into<String>,
        id_column: impl Into<String>,
        type_value: impl Into<String>,
    ) -> Self {
        self.relation(
            Relation::new(child, id_column, OnDelete::Cascade).morph(type_column, type_value),
        )
    }

    /// Rows of the pivot table `pivot` (a belongs-to-many) whose `foreign_key` holds this table's
    /// key are detached (deleted, or soft deleted when the pivot table is soft-deletable). The
    /// related models themselves are never touched.
    #[must_use]
    pub fn pivot(self, pivot: impl Into<String>, foreign_key: impl Into<String>) -> Self {
        self.has_many(pivot, foreign_key)
    }

    /// Refuses to delete a row of this table while live `child` rows point at it.
    #[must_use]
    pub fn restrict(self, child: impl Into<String>, foreign_key: impl Into<String>) -> Self {
        self.relation(Relation::new(child, foreign_key, OnDelete::Restrict))
    }

    /// Sets `foreign_key` of `child` rows to `NULL` when a row of this table is deleted.
    #[must_use]
    pub fn nullify(self, child: impl Into<String>, foreign_key: impl Into<String>) -> Self {
        self.relation(Relation::new(child, foreign_key, OnDelete::Nullify))
    }

    /// The table's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The soft-delete column, or `None` for a hard table.
    #[must_use]
    pub fn deleted_at_column(&self) -> Option<&str> {
        self.deleted_at.as_deref()
    }

    /// The key column, or `None` for a keyless table.
    #[must_use]
    pub fn key_column(&self) -> Option<&str> {
        self.key.as_deref()
    }
}

/// A cascade graph and its options. Build it once, then soft delete, restore, force delete or plan
/// from any of its tables.
///
/// ```
/// use laravel_cascade_soft_deletes::{Cascade, Table};
///
/// let cascade = Cascade::new()
///     .table(Table::new("posts").has_many("comments", "post_id").pivot("post_tag", "post_id"))
///     .table(Table::new("comments"))
///     .table(Table::new("post_tag").hard().keyless());
/// assert!(cascade.validate().is_ok());
/// ```
#[derive(Clone, Debug, Default)]
pub struct Cascade {
    pub(crate) tables: BTreeMap<String, Table>,
    pub(crate) options: Options,
}

impl Cascade {
    /// An empty graph with default options.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a table, replacing an earlier one with the same name.
    #[must_use]
    pub fn table(mut self, table: Table) -> Self {
        self.tables.insert(table.name.clone(), table);
        self
    }

    /// Replaces the options.
    #[must_use]
    pub fn with_options(mut self, options: Options) -> Self {
        self.options = options;
        self
    }

    /// The options.
    #[must_use]
    pub const fn options(&self) -> &Options {
        &self.options
    }

    /// The options, to change.
    pub const fn options_mut(&mut self) -> &mut Options {
        &mut self.options
    }

    /// A table of the graph.
    #[must_use]
    pub fn get(&self, table: &str) -> Option<&Table> {
        self.tables.get(table)
    }

    /// Checks that every relation names a declared table and that keyless tables have no relations.
    ///
    /// # Errors
    ///
    /// Returns the first problem found.
    pub fn validate(&self) -> Result<(), crate::CascadeError> {
        for table in self.tables.values() {
            if table.key.is_none() && !table.relations.is_empty() {
                return Err(crate::CascadeError::KeylessParent(table.name.clone()));
            }
            for relation in &table.relations {
                if !self.tables.contains_key(&relation.child) {
                    return Err(crate::CascadeError::UnknownTable(relation.child.clone()));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn require(&self, table: &str) -> Result<&Table, crate::CascadeError> {
        self.tables
            .get(table)
            .ok_or_else(|| crate::CascadeError::UnknownTable(table.to_string()))
    }
}
