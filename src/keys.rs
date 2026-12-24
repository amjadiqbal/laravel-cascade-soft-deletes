//! Row keys of any common type, kept together for one table.

use std::collections::HashSet;
use std::fmt;

use laravel::db::{Builder, Condition, Value, col};
use laravel::str::Uuid;

/// The type of a table's key column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    /// An integer key (`id BIGINT`), the default.
    Int,
    /// A text key, such as a ULID or a slug.
    Text,
    /// A UUID key, native on PostgreSQL and text on MySQL and SQLite.
    Uuid,
}

/// The keys of some rows of one table.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", content = "keys", rename_all = "snake_case")]
pub enum Keys {
    /// Integer keys.
    Int(Vec<i64>),
    /// Text keys.
    Text(Vec<String>),
    /// UUID keys.
    Uuid(Vec<Uuid>),
}

impl Keys {
    /// No keys of the given kind.
    #[must_use]
    pub const fn empty(kind: KeyKind) -> Self {
        match kind {
            KeyKind::Int => Self::Int(Vec::new()),
            KeyKind::Text => Self::Text(Vec::new()),
            KeyKind::Uuid => Self::Uuid(Vec::new()),
        }
    }

    /// The kind of these keys.
    #[must_use]
    pub const fn kind(&self) -> KeyKind {
        match self {
            Self::Int(_) => KeyKind::Int,
            Self::Text(_) => KeyKind::Text,
            Self::Uuid(_) => KeyKind::Uuid,
        }
    }

    /// How many keys there are.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Int(keys) => keys.len(),
            Self::Text(keys) => keys.len(),
            Self::Uuid(keys) => keys.len(),
        }
    }

    /// Whether there are no keys.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The keys as display strings, for reports and the cycle guard.
    #[must_use]
    pub fn strings(&self) -> Vec<String> {
        match self {
            Self::Int(keys) => keys.iter().map(ToString::to_string).collect(),
            Self::Text(keys) => keys.clone(),
            Self::Uuid(keys) => keys.iter().map(ToString::to_string).collect(),
        }
    }

    /// Splits the keys into pieces of at most `size` keys.
    #[must_use]
    pub fn chunks(&self, size: usize) -> Vec<Self> {
        let size = size.max(1);
        match self {
            Self::Int(keys) => keys.chunks(size).map(|c| Self::Int(c.to_vec())).collect(),
            Self::Text(keys) => keys.chunks(size).map(|c| Self::Text(c.to_vec())).collect(),
            Self::Uuid(keys) => keys.chunks(size).map(|c| Self::Uuid(c.to_vec())).collect(),
        }
    }

    /// `column IN (keys)`.
    #[must_use]
    pub fn condition(&self, column: &str) -> Condition {
        match self {
            Self::Int(keys) => col(column).is_in(keys.clone()),
            Self::Text(keys) => col(column).is_in(keys.clone()),
            Self::Uuid(keys) => col(column).is_in(keys.clone()),
        }
    }

    /// Appends `other`'s keys. Keys of another kind are ignored.
    pub fn extend(&mut self, other: Self) {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => a.extend(b),
            (Self::Text(a), Self::Text(b)) => a.extend(b),
            (Self::Uuid(a), Self::Uuid(b)) => a.extend(b),
            _ => {}
        }
    }

    /// Keeps only keys not yet in `seen`, and adds them to it.
    pub(crate) fn retain_unseen(&mut self, seen: &mut HashSet<String>) {
        match self {
            Self::Int(keys) => keys.retain(|k| seen.insert(k.to_string())),
            Self::Text(keys) => keys.retain(|k| seen.insert(k.clone())),
            Self::Uuid(keys) => keys.retain(|k| seen.insert(k.to_string())),
        }
    }

    /// Reads the keys from a model's key value.
    ///
    /// # Errors
    ///
    /// Fails for a key type other than an integer, text or UUID.
    pub fn from_value(value: &Value<'_>) -> Result<Self, crate::CascadeError> {
        Ok(match value {
            Value::BigInteger(Some(v)) => Self::Int(vec![*v]),
            Value::Integer(Some(v)) => Self::Int(vec![i64::from(*v)]),
            Value::SmallInteger(Some(v)) => Self::Int(vec![i64::from(*v)]),
            Value::UnsignedInteger(Some(v)) => Self::Int(vec![
                i64::try_from(*v).map_err(|_| crate::CascadeError::UnsupportedKey)?,
            ]),
            Value::Text(Some(v)) => Self::Text(vec![v.to_string()]),
            Value::Ulid(Some(v)) => Self::Text(vec![v.to_string()]),
            Value::Uuid(Some(v)) => Self::Uuid(vec![*v]),
            _ => return Err(crate::CascadeError::UnsupportedKey),
        })
    }

    /// Reads one page of keys: rows of `query` with a key after `after`, in key order.
    pub(crate) async fn page(
        query: &Builder,
        key: &str,
        kind: KeyKind,
        after: Option<&Self>,
        size: usize,
    ) -> laravel::Result<Self> {
        let size = u64::try_from(size).unwrap_or(u64::MAX);
        let mut query = query.clone().order_by(key).limit(size);
        match (kind, after) {
            (KeyKind::Int, Some(Self::Int(last))) if !last.is_empty() => {
                query = query.filter(col(key).gt(last[last.len() - 1]));
            }
            (KeyKind::Text, Some(Self::Text(last))) if !last.is_empty() => {
                query = query.filter(col(key).gt(last[last.len() - 1].clone()));
            }
            (KeyKind::Uuid, Some(Self::Uuid(last))) if !last.is_empty() => {
                query = query.filter(col(key).gt(last[last.len() - 1]));
            }
            _ => {}
        }
        Ok(match kind {
            KeyKind::Int => Self::Int(query.pluck::<i64>(key).await?),
            KeyKind::Text => Self::Text(query.pluck::<String>(key).await?),
            KeyKind::Uuid => Self::Uuid(query.pluck::<Uuid>(key).await?),
        })
    }
}

impl fmt::Display for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}]", self.strings().join(", "))
    }
}
