//! Planning (read-only) and running cascades.

use std::collections::{HashMap, HashSet, VecDeque};

use laravel::db::{self, Builder, Condition, Value, Values, col};
use laravel::time::Timestamp;

use crate::CascadeError;
use crate::events::{CascadeAudited, CascadeDeleted, CascadeForceDeleted, CascadeRestored};
use crate::graph::{Cascade, OnDelete, Table};
use crate::keys::Keys;
use crate::report::{Action, Blocked, Operation, Report};

/// The rows an operation starts from.
#[derive(Debug)]
pub enum Target {
    /// Rows with these keys.
    Keys(Keys),
    /// Rows matching a condition, such as `col("user_id").eq(7)`.
    Filter(Box<Condition>),
}

impl From<Keys> for Target {
    fn from(keys: Keys) -> Self {
        Self::Keys(keys)
    }
}
impl From<Condition> for Target {
    fn from(condition: Condition) -> Self {
        Self::Filter(Box::new(condition))
    }
}
macro_rules! target_from {
    ($($t:ty => $variant:ident $conv:expr),+ $(,)?) => { $(
        impl From<$t> for Target {
            fn from(value: $t) -> Self { Self::Keys(Keys::$variant($conv(value))) }
        }
        impl From<$t> for Keys {
            fn from(value: $t) -> Self { Keys::$variant($conv(value)) }
        }
    )+ };
}
target_from!(
    i64 => Int (|v| vec![v]),
    Vec<i64> => Int (|v| v),
    &[i64] => Int (<[i64]>::to_vec),
    String => Text (|v| vec![v]),
    &str => Text (|v: &str| vec![v.to_string()]),
    Vec<String> => Text (|v| v),
    laravel::str::Uuid => Uuid (|v| vec![v]),
    Vec<laravel::str::Uuid> => Uuid (|v| v),
);

#[derive(Clone, Debug)]
enum Select {
    Keys(Keys),
    Parent {
        foreign_key: String,
        parent: Keys,
        morph: Option<(String, String)>,
        stamps: Option<Keys>,
    },
}

#[derive(Clone, Debug)]
struct Step {
    table: String,
    action: Action,
    select: Select,
}

struct Walk {
    steps: Vec<Step>,
    report: Report,
}

impl Cascade {
    /// The same graph, recording `actor` (such as `user:42`) in reports and the audit event.
    #[must_use]
    pub fn acting_as(&self, actor: impl Into<String>) -> Self {
        let mut cascade = self.clone();
        cascade.options.actor = Some(actor.into());
        cascade
    }

    fn query(&self, table: &str) -> Builder {
        match &self.options.connection {
            Some(connection) => db::table(table.to_string()).connection(connection.clone()),
            None => db::table(table.to_string()),
        }
    }

    /// Soft deletes the target rows of `table` and cascades to their relations, in one transaction.
    ///
    /// Rows already trashed are skipped. A restrict relation with live rows fails the whole
    /// operation with [`CascadeError::Restricted`] and writes nothing.
    ///
    /// # Errors
    ///
    /// Database errors and [`CascadeError`]s; nothing is written when it fails.
    pub async fn delete(&self, table: &str, target: impl Into<Target>) -> laravel::Result<Report> {
        self.run(Operation::Delete, table, target.into()).await
    }

    /// Restores the trashed target rows of `table` and the children trashed with them.
    ///
    /// # Errors
    ///
    /// Database errors and [`CascadeError`]s; nothing is written when it fails.
    pub async fn restore(&self, table: &str, target: impl Into<Target>) -> laravel::Result<Report> {
        self.run(Operation::Restore, table, target.into()).await
    }

    /// Deletes the target rows of `table` for good, trashed or not, children first.
    ///
    /// # Errors
    ///
    /// Database errors and [`CascadeError`]s; nothing is written when it fails.
    pub async fn force_delete(
        &self,
        table: &str,
        target: impl Into<Target>,
    ) -> laravel::Result<Report> {
        self.run(Operation::ForceDelete, table, target.into()).await
    }

    /// A dry run: what `operation` would touch, table by table, without writing anything.
    /// Restrict relations that would stop it are listed in [`Report::blocked`] instead of failing.
    ///
    /// # Errors
    ///
    /// Database errors and [`CascadeError`]s other than [`CascadeError::Restricted`].
    pub async fn plan(
        &self,
        operation: Operation,
        table: &str,
        target: impl Into<Target>,
    ) -> laravel::Result<Report> {
        let mut walk = self.walk(operation, table, target.into()).await?;
        walk.report.dry_run = true;
        Ok(walk.report)
    }

    async fn run(
        &self,
        operation: Operation,
        table: &str,
        target: Target,
    ) -> laravel::Result<Report> {
        self.validate()?;
        let work = async |_: &mut db::Transaction<'_>| -> laravel::Result<Report> {
            let walk = self.walk(operation, table, target).await?;
            if let Some(blocked) = walk.report.blocked.first() {
                return Err(CascadeError::Restricted(blocked.clone()).into());
            }
            let report = self.execute(walk).await?;
            if self.options.events {
                self.dispatch(&report).await?;
            }
            Ok(report)
        };
        match &self.options.connection {
            Some(connection) => db::connection(connection)?.transaction(work).await,
            None => db::transaction(work).await,
        }
    }

    async fn dispatch(&self, report: &Report) -> laravel::Result<()> {
        match report.operation {
            Operation::Delete => {
                CascadeDeleted {
                    report: report.clone(),
                }
                .dispatch()
                .await?
            }
            Operation::Restore => {
                CascadeRestored {
                    report: report.clone(),
                }
                .dispatch()
                .await?
            }
            Operation::ForceDelete => {
                CascadeForceDeleted {
                    report: report.clone(),
                }
                .dispatch()
                .await?
            }
        }
        CascadeAudited {
            report: report.clone(),
            at: Timestamp::now().to_string(),
        }
        .dispatch()
        .await?;
        Ok(())
    }

    /// The root rows, filtered to those the operation applies to.
    async fn roots(
        &self,
        operation: Operation,
        root: &Table,
        target: Target,
    ) -> laravel::Result<Keys> {
        let key = root
            .key
            .as_deref()
            .ok_or_else(|| CascadeError::KeylessParent(root.name.clone()))?;
        let state = |query: Builder| state_filter(query, operation, root);
        let mut found = Keys::empty(root.key_kind);
        match target {
            Target::Keys(keys) => {
                if keys.kind() != root.key_kind {
                    return Err(CascadeError::KeyKindMismatch(root.name.clone()).into());
                }
                for chunk in keys.chunks(self.options.chunk_size) {
                    let query = state(self.query(&root.name).filter(chunk.condition(key)));
                    found.extend(self.all_keys(&query, root).await?);
                }
            }
            Target::Filter(condition) => {
                let query = state(self.query(&root.name).filter(*condition));
                found.extend(self.all_keys(&query, root).await?);
            }
        }
        Ok(found)
    }

    async fn all_keys(&self, query: &Builder, table: &Table) -> laravel::Result<Keys> {
        let key = table
            .key
            .as_deref()
            .ok_or_else(|| CascadeError::KeylessParent(table.name.clone()))?;
        let mut all = Keys::empty(table.key_kind);
        let mut last: Option<Keys> = None;
        loop {
            let page = Keys::page(
                query,
                key,
                table.key_kind,
                last.as_ref(),
                self.options.chunk_size,
            )
            .await?;
            let done = page.len() < self.options.chunk_size;
            if page.is_empty() {
                break;
            }
            all.extend(page.clone());
            last = Some(page);
            if done {
                break;
            }
        }
        Ok(all)
    }

    async fn walk(
        &self,
        operation: Operation,
        table: &str,
        target: Target,
    ) -> laravel::Result<Walk> {
        let root = self.require(table)?;
        if operation == Operation::Restore && root.deleted_at.is_none() {
            return Err(CascadeError::NotSoftDeletable(root.name.clone()).into());
        }
        let root_keys = self.roots(operation, root, target).await?;
        let mut report = Report {
            operation,
            root: root.name.clone(),
            root_keys: root_keys.clone(),
            tables: Vec::new(),
            blocked: Vec::new(),
            dry_run: false,
            stamp: None,
            actor: self.options.actor.clone(),
        };
        let mut steps = Vec::new();
        if root_keys.is_empty() {
            return Ok(Walk { steps, report });
        }
        report.add(
            &root.name,
            self.root_action(operation, root),
            root_keys.len() as u64,
        );
        steps.push(Step {
            table: root.name.clone(),
            action: self.root_action(operation, root),
            select: Select::Keys(root_keys.clone()),
        });

        let mut seen: HashMap<String, HashSet<String>> = HashMap::new();
        let mut root_seen = root_keys.clone();
        root_seen.retain_unseen(seen.entry(root.name.clone()).or_default());

        // Each root chunk is walked on its own, so a matched restore compares children with the
        // soft-delete times of that chunk only and binds stay under the database's limit.
        for root_chunk in root_keys.chunks(self.options.chunk_size) {
            let mut queue = VecDeque::from([(root.name.clone(), root_chunk.clone(), 0_usize)]);
            while let Some((parent_name, parent_keys, depth)) = queue.pop_front() {
                let parent = self.require(&parent_name)?;
                for relation in &parent.relations {
                    let child = self.require(&relation.child)?;
                    for chunk in parent_keys.chunks(self.options.chunk_size) {
                        let mut base = self
                            .query(&child.name)
                            .filter(chunk.condition(&relation.foreign_key));
                        if let Some((column, value)) = &relation.morph {
                            base = base.filter(col(column).eq(value.clone()));
                        }
                        let action = match (operation, relation.on_delete) {
                            (_, OnDelete::Keep) => continue,
                            (Operation::Restore, OnDelete::Cascade)
                                if child.deleted_at.is_some() =>
                            {
                                Action::Restore
                            }
                            (Operation::Restore, _) => continue,
                            (_, OnDelete::Restrict) => {
                                let live = if operation == Operation::Delete {
                                    live_filter(base, child)
                                } else {
                                    base
                                };
                                let rows = live.count().await?;
                                if rows > 0 {
                                    report.blocked.push(Blocked {
                                        parent: parent.name.clone(),
                                        relation: relation.name.clone(),
                                        child: child.name.clone(),
                                        rows,
                                    });
                                }
                                continue;
                            }
                            (_, OnDelete::Nullify) => {
                                let rows = base.count().await?;
                                if rows > 0 {
                                    report.add(&child.name, Action::Nullify, rows);
                                    steps.push(Step {
                                        table: child.name.clone(),
                                        action: Action::Nullify,
                                        select: Select::Parent {
                                            foreign_key: relation.foreign_key.clone(),
                                            parent: chunk.clone(),
                                            morph: relation.morph.clone(),
                                            stamps: None,
                                        },
                                    });
                                }
                                continue;
                            }
                            (Operation::Delete, OnDelete::Cascade)
                                if child.deleted_at.is_some() =>
                            {
                                Action::SoftDelete
                            }
                            (_, OnDelete::Cascade) => Action::Delete,
                        };
                        let stamps = (action == Action::Restore
                            && self.options.restore == crate::RestoreMode::Matched)
                            .then(|| root_chunk.clone());
                        let query = match action {
                            Action::SoftDelete => live_filter(base, child),
                            Action::Restore => {
                                self.trashed_filter(base, child, root, stamps.as_ref())
                            }
                            _ => base,
                        };
                        if child.key.is_some() {
                            let mut keys = self.all_keys(&query, child).await?;
                            keys.retain_unseen(seen.entry(child.name.clone()).or_default());
                            if keys.is_empty() {
                                continue;
                            }
                            if depth + 1 > self.options.max_depth {
                                return Err(CascadeError::TooDeep {
                                    table: child.name.clone(),
                                    depth: depth + 1,
                                }
                                .into());
                            }
                            report.add(&child.name, action, keys.len() as u64);
                            steps.push(Step {
                                table: child.name.clone(),
                                action,
                                select: Select::Keys(keys.clone()),
                            });
                            if !child.relations.is_empty() {
                                queue.push_back((child.name.clone(), keys, depth + 1));
                            }
                        } else {
                            let rows = query.count().await?;
                            if rows > 0 {
                                report.add(&child.name, action, rows);
                                steps.push(Step {
                                    table: child.name.clone(),
                                    action,
                                    select: Select::Parent {
                                        foreign_key: relation.foreign_key.clone(),
                                        parent: chunk.clone(),
                                        morph: relation.morph.clone(),
                                        stamps,
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
        Ok(Walk { steps, report })
    }

    const fn root_action(&self, operation: Operation, root: &Table) -> Action {
        match operation {
            Operation::Delete if root.deleted_at.is_some() => Action::SoftDelete,
            Operation::Delete | Operation::ForceDelete => Action::Delete,
            Operation::Restore => Action::Restore,
        }
    }

    /// Trashed rows of `child`; with `stamps`, only those trashed at the same time as one of the
    /// root rows in `stamps`.
    fn trashed_filter(
        &self,
        query: Builder,
        child: &Table,
        root: &Table,
        stamps: Option<&Keys>,
    ) -> Builder {
        let Some(column) = child.deleted_at.as_deref() else {
            return query;
        };
        let query = query.filter(col(column).is_not_null());
        match (stamps, root.deleted_at.as_deref(), root.key.as_deref()) {
            (Some(stamps), Some(root_deleted), Some(root_key)) => {
                let times = self
                    .query(&root.name)
                    .select([root_deleted])
                    .filter(stamps.condition(root_key));
                query.filter(col(column).is_in(times))
            }
            _ => query,
        }
    }

    /// Writes the planned steps, deepest first, so children go before their parents.
    async fn execute(&self, walk: Walk) -> laravel::Result<Report> {
        let Walk { steps, mut report } = walk;
        let now = Timestamp::now();
        if report.operation == Operation::Delete {
            report.stamp = Some(now.to_string());
        }
        let root = self.require(&report.root)?;
        for step in steps.iter().rev() {
            let table = self.require(&step.table)?;
            let queries: Vec<Builder> = match &step.select {
                Select::Keys(keys) => {
                    let key = table
                        .key
                        .as_deref()
                        .ok_or_else(|| CascadeError::KeylessParent(table.name.clone()))?;
                    keys.chunks(self.options.chunk_size)
                        .into_iter()
                        .map(|chunk| self.query(&table.name).filter(chunk.condition(key)))
                        .collect()
                }
                Select::Parent {
                    foreign_key,
                    parent,
                    morph,
                    stamps,
                } => {
                    let mut query = self
                        .query(&table.name)
                        .filter(parent.condition(foreign_key));
                    if let Some((column, value)) = morph {
                        query = query.filter(col(column).eq(value.clone()));
                    }
                    if step.action == Action::Restore {
                        query = self.trashed_filter(query, table, root, stamps.as_ref());
                    }
                    vec![query]
                }
            };
            for query in queries {
                match step.action {
                    Action::SoftDelete => {
                        let column = table.deleted_at.as_deref().unwrap_or("deleted_at");
                        live_filter(query, table)
                            .update(Values::new().set(column, now))
                            .await?;
                    }
                    Action::Restore => {
                        let column = table.deleted_at.as_deref().unwrap_or("deleted_at");
                        query
                            .filter(col(column).is_not_null())
                            .update(Values::new().set(column, Value::Timestamp(None)))
                            .await?;
                    }
                    Action::Delete => {
                        query.delete().await?;
                    }
                    Action::Nullify => {
                        let Select::Parent { foreign_key, .. } = &step.select else {
                            continue;
                        };
                        query
                            .update(Values::new().set(foreign_key, db::raw!("NULL")))
                            .await?;
                    }
                }
            }
        }
        Ok(report)
    }
}

fn live_filter(query: Builder, table: &Table) -> Builder {
    match table.deleted_at.as_deref() {
        Some(column) => query.filter(col(column).is_null()),
        None => query,
    }
}

fn state_filter(query: Builder, operation: Operation, table: &Table) -> Builder {
    match (operation, table.deleted_at.as_deref()) {
        (Operation::Delete, _) => live_filter(query, table),
        (Operation::Restore, Some(column)) => query.filter(col(column).is_not_null()),
        _ => query,
    }
}
