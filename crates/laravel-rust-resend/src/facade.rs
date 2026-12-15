use std::sync::Arc;

use laravel::container::Container;

use crate::ResendClient;

/// The client accessor corresponding to PHP's `Resend\Laravel\Facades\Resend`.
///
/// ```no_run
/// # async fn example() -> laravel::Result<()> {
/// let client = laravel_rust_resend::Resend::client().await?;
/// let _emails = client.emails();
/// # Ok(())
/// # }
/// ```
pub struct Resend;

impl Resend {
    /// Resolves PHP's bound Resend client from the current Laravel application.
    pub async fn client() -> laravel::Result<Arc<ResendClient>> {
        laravel::resolve::<ResendClient>().await.map(Arc::from)
    }

    /// Resolves the same client using an explicit application container.
    pub async fn from_container(app: &Container) -> laravel::Result<Arc<ResendClient>> {
        app.resolve::<ResendClient>().await
    }
}
