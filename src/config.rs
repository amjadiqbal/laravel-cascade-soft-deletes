//! Typed options, and the `CascadeConfig` section that reads them from the environment.

use laravel::config::Section;

/// Which trashed children a restore brings back.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RestoreMode {
    /// Only children trashed by the same cascade as the parent (their `deleted_at` equals the
    /// parent's). Children deleted earlier on their own stay deleted.
    #[default]
    Matched,
    /// Every trashed child of a restored parent.
    All,
}

impl std::str::FromStr for RestoreMode {
    type Err = crate::CascadeError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "matched" | "" => Ok(Self::Matched),
            "all" => Ok(Self::All),
            other => Err(crate::CascadeError::Config(format!(
                "CASCADE_RESTORE must be `matched` or `all`, not `{other}`"
            ))),
        }
    }
}

/// How cascades run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Keys per page read and per `IN (..)` list written. Default 500.
    pub chunk_size: usize,
    /// The deepest level a cascade may reach before it fails. Default 64.
    pub max_depth: usize,
    /// Which trashed children a restore brings back. Default [`RestoreMode::Matched`].
    pub restore: RestoreMode,
    /// Whether operations dispatch [`events`](crate::events). Default `true`.
    pub events: bool,
    /// The database connection, or `None` for the default connection.
    pub connection: Option<String>,
    /// Who runs the operations, recorded in the audit event (such as `user:42`). Set it per call
    /// with [`Cascade::acting_as`](crate::Cascade::acting_as).
    pub actor: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            chunk_size: 500,
            max_depth: 64,
            restore: RestoreMode::Matched,
            events: true,
            connection: None,
            actor: None,
        }
    }
}

/// The package's config section. Every field has an environment variable:
///
/// | Variable | Default |
/// |---|---|
/// | `CASCADE_CHUNK_SIZE` | `500` |
/// | `CASCADE_MAX_DEPTH` | `64` |
/// | `CASCADE_RESTORE` | `matched` (or `all`) |
/// | `CASCADE_EVENTS` | `true` |
/// | `CASCADE_CONNECTION` | empty (the default connection) |
#[derive(Debug, Clone, Section)]
pub struct CascadeConfig {
    /// Keys per page read and per `IN (..)` list written.
    #[env("CASCADE_CHUNK_SIZE", default = 500)]
    pub chunk_size: usize,
    /// The deepest level a cascade may reach.
    #[env("CASCADE_MAX_DEPTH", default = 64)]
    pub max_depth: usize,
    /// `matched` or `all`.
    #[env("CASCADE_RESTORE", default = "matched")]
    pub restore: String,
    /// Whether operations dispatch events.
    #[env("CASCADE_EVENTS", default = true)]
    pub events: bool,
    /// A connection name; empty for the default connection.
    #[env("CASCADE_CONNECTION", default = "")]
    pub connection: String,
}

impl CascadeConfig {
    /// The options this section describes.
    ///
    /// # Errors
    ///
    /// Fails when `restore` is not `matched` or `all`, or a number is 0.
    pub fn options(&self) -> Result<Options, crate::CascadeError> {
        if self.chunk_size == 0 || self.max_depth == 0 {
            return Err(crate::CascadeError::Config(
                "CASCADE_CHUNK_SIZE and CASCADE_MAX_DEPTH must be above 0".into(),
            ));
        }
        Ok(Options {
            chunk_size: self.chunk_size,
            max_depth: self.max_depth,
            restore: self.restore.parse()?,
            events: self.events,
            connection: (!self.connection.trim().is_empty())
                .then(|| self.connection.trim().to_string()),
            actor: None,
        })
    }
}
