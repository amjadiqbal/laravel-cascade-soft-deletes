//! Events the operations dispatch. Inside a transaction, listeners run only after it commits, so
//! a rolled-back cascade never reaches them.

use laravel::event::Event;

use crate::report::Report;

/// A soft-delete cascade finished.
#[derive(Clone, Debug, Event)]
pub struct CascadeDeleted {
    /// What it did.
    pub report: Report,
}

/// A restore cascade finished.
#[derive(Clone, Debug, Event)]
pub struct CascadeRestored {
    /// What it did.
    pub report: Report,
}

/// A force-delete cascade finished.
#[derive(Clone, Debug, Event)]
pub struct CascadeForceDeleted {
    /// What it did.
    pub report: Report,
}

/// Every operation, for an audit log: the same report, with the actor and the time.
#[derive(Clone, Debug, Event)]
pub struct CascadeAudited {
    /// What it did. `report.actor` names who did it.
    pub report: Report,
    /// When it ran, as RFC 3339 text.
    pub at: String,
}
