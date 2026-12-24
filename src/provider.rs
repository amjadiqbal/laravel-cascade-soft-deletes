//! The service provider.

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::config::CascadeConfig;
use crate::graph::Cascade;

/// Registers the [`CascadeConfig`] section and your [`Cascade`] graph as a service, configured
/// from the environment. Handlers then take `Inject<Cascade>`.
///
/// ```ignore
/// providers.add(CascadeServiceProvider::new(
///     Cascade::new().table(Table::new("posts").has_many("comments", "post_id")).table(Table::new("comments")),
/// ));
/// ```
#[derive(Debug, Clone)]
pub struct CascadeServiceProvider {
    cascade: Cascade,
}

impl CascadeServiceProvider {
    /// A provider for `cascade`.
    #[must_use]
    pub const fn new(cascade: Cascade) -> Self {
        Self { cascade }
    }
}

impl ServiceProvider for CascadeServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let mut cascade = self.cascade.clone();
        let section = app.config().section::<CascadeConfig>().clone();
        if let Ok(options) = section.options() {
            let actor = cascade.options.actor.take();
            cascade.options = options;
            cascade.options.actor = actor;
        }
        app.instance(cascade);
    }

    async fn boot(&self, _app: &laravel::container::Container) -> laravel::Result<()> {
        self.cascade.validate()?;
        let section = laravel::config().section::<CascadeConfig>().clone();
        section.options()?;
        Ok(())
    }
}
