//! Assertions for your tests.

use laravel::db::{self, col};

use crate::graph::Cascade;
use crate::keys::Keys;
use crate::report::{Action, Report};

async fn counts(cascade: &Cascade, table: &str, keys: &Keys) -> laravel::Result<(u64, u64)> {
    let table = cascade.require(table)?;
    let key = table
        .key_column()
        .ok_or_else(|| crate::CascadeError::KeylessParent(table.name().to_string()))?;
    let column = table
        .deleted_at_column()
        .ok_or_else(|| crate::CascadeError::NotSoftDeletable(table.name().to_string()))?;
    let base = || match &cascade.options().connection {
        Some(c) => db::table(table.name().to_string()).connection(c.clone()),
        None => db::table(table.name().to_string()),
    };
    let trashed = base()
        .filter(keys.condition(key))
        .filter(col(column).is_not_null())
        .count()
        .await?;
    let live = base()
        .filter(keys.condition(key))
        .filter(col(column).is_null())
        .count()
        .await?;
    Ok((trashed, live))
}

/// Asserts every row of `table` with `keys` exists and is trashed.
///
/// # Panics
///
/// When a row is live or missing.
pub async fn assert_trashed(
    cascade: &Cascade,
    table: &str,
    keys: impl Into<Keys>,
) -> laravel::Result<()> {
    let keys = keys.into();
    let (trashed, _) = counts(cascade, table, &keys).await?;
    assert_eq!(
        trashed,
        keys.len() as u64,
        "expected {keys} in `{table}` to be trashed, {trashed} are"
    );
    Ok(())
}

/// Asserts every row of `table` with `keys` exists and is live.
///
/// # Panics
///
/// When a row is trashed or missing.
pub async fn assert_not_trashed(
    cascade: &Cascade,
    table: &str,
    keys: impl Into<Keys>,
) -> laravel::Result<()> {
    let keys = keys.into();
    let (_, live) = counts(cascade, table, &keys).await?;
    assert_eq!(
        live,
        keys.len() as u64,
        "expected {keys} in `{table}` to be live, {live} are"
    );
    Ok(())
}

/// Asserts no row of `table` with `keys` exists, trashed or not.
///
/// # Panics
///
/// When a row exists.
pub async fn assert_missing(
    cascade: &Cascade,
    table: &str,
    keys: impl Into<Keys>,
) -> laravel::Result<()> {
    let keys = keys.into();
    let table_def = cascade.require(table)?;
    let key = table_def
        .key_column()
        .ok_or_else(|| crate::CascadeError::KeylessParent(table.to_string()))?;
    let query = match &cascade.options().connection {
        Some(c) => db::table(table.to_string()).connection(c.clone()),
        None => db::table(table.to_string()),
    };
    let found = query.filter(keys.condition(key)).count().await?;
    assert_eq!(
        found, 0,
        "expected {keys} to be missing from `{table}`, {found} exist"
    );
    Ok(())
}

/// Asserts a report (or a dry-run plan) touched exactly `rows` rows of `table` with `action`.
///
/// # Panics
///
/// When the count differs.
pub fn assert_touched(report: &Report, table: &str, action: Action, rows: u64) {
    let got = report.rows_by(table, action);
    assert_eq!(
        got, rows,
        "expected {rows} {action:?} row(s) in `{table}`, the report has {got}: {report:#?}"
    );
}
