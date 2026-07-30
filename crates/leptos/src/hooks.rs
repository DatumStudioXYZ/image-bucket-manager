use leptos::prelude::*;

use crate::client::ImageClient;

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
