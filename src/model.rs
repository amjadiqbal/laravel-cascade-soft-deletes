//! Soft-delete methods on Laravel Rust models, and the trashed filters.

use laravel::db::{Condition, col};
use laravel::model::Model;

use crate::graph::Cascade;
use crate::keys::Keys;
use crate::report::{Operation, Report};

/// `deleted_at IS NULL`: live rows only. Add it to queries of soft-deletable tables.
#[must_use]
pub fn without_trashed() -> Condition {
    col("deleted_at").is_null()
}

/// `deleted_at IS NOT NULL`: trashed rows only.
#[must_use]
pub fn only_trashed() -> Condition {
    col("deleted_at").is_not_null()
}

/// No filter at all (both live and trashed rows), for symmetry with Laravel's `withTrashed`.
#[must_use]
pub fn with_trashed() -> Condition {
    col("deleted_at").is_null() | col("deleted_at").is_not_null()
}

/// Soft-delete methods for every model. The model's table must be in the cascade graph.
///
/// ```ignore
/// use laravel_cascade_soft_deletes::SoftDeletes;
///
/// let report = post.soft_delete(&cascade).await?;
/// post.restore(&cascade).await?;
/// ```
pub trait SoftDeletes: Model {
    /// The model's key, as [`Keys`].
    ///
    /// # Errors
    ///
    /// Fails for a key that isn't an integer, text or UUID.
    fn cascade_keys(&self) -> Result<Keys, crate::CascadeError> {
        let key = Self::META.key.name();
        let field = Self::META
            .columns
            .iter()
            .find(|field| field.name == key)
            .ok_or(crate::CascadeError::UnsupportedKey)?;
        Keys::from_value(&(field.value)(self))
    }

    /// Soft deletes the model's row and cascades.
    fn soft_delete(
        &self,
        cascade: &Cascade,
    ) -> impl Future<Output = laravel::Result<Report>> + Send {
        let keys = self.cascade_keys();
        async move { cascade.delete(Self::META.table, keys?).await }
    }

    /// Restores the model's row and the children trashed with it.
    fn restore(&self, cascade: &Cascade) -> impl Future<Output = laravel::Result<Report>> + Send {
        let keys = self.cascade_keys();
        async move { cascade.restore(Self::META.table, keys?).await }
    }

    /// Deletes the model's row and its cascade for good.
    fn force_delete(
        &self,
        cascade: &Cascade,
    ) -> impl Future<Output = laravel::Result<Report>> + Send {
        let keys = self.cascade_keys();
        async move { cascade.force_delete(Self::META.table, keys?).await }
    }

    /// A dry run of `operation` from this model.
    fn plan_cascade(
        &self,
        cascade: &Cascade,
        operation: Operation,
    ) -> impl Future<Output = laravel::Result<Report>> + Send {
        let keys = self.cascade_keys();
        async move { cascade.plan(operation, Self::META.table, keys?).await }
    }
}

impl<M: Model> SoftDeletes for M {}
