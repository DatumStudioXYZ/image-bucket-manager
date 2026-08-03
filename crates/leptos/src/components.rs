#![allow(clippy::must_use_candidate, clippy::needless_pass_by_value)]

use leptos::prelude::*;

#[component]
pub fn Image(
    base: String,
    #[prop(optional)] size: Option<String>,
    #[prop(optional)] format: Option<String>,
) -> impl IntoView {
    let client =
        use_context::<crate::client::ImageClient>().expect("ImageClient not provided via context");

    let alt_text = base.clone();
    let url = move || client.url(&base, size.as_deref(), format.as_deref());

    view! {
        <img src=url alt=alt_text />
    }
}

#[component]
pub fn ImageClientProvider(base_url: String, children: Children) -> impl IntoView {
    let client = crate::client::ImageClient::new(&base_url);
    provide_context(client);
    children()
}
