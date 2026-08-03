use leptos::prelude::*;

use crate::client::ImageClient;

/// Returns a derived signal that maps `base_name` to its public URL.
///
/// # Panics
///
/// Panics if no [`ImageClient`] is present in the context (i.e. the app is
/// not wrapped in an `<ImageClientProvider>`).
#[must_use]
pub fn use_image(base_name: Signal<String>) -> Signal<Option<String>> {
    let client = use_context::<ImageClient>()
        .expect("ImageClient not provided via context. Wrap your app in <ImageClientProvider>.");

    Signal::derive(move || {
        let name = base_name.get();
        if name.is_empty() {
            None
        } else {
            Some(client.url(&name, None, None))
        }
    })
}
