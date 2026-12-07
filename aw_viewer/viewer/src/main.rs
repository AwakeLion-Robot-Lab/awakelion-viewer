mod app;
mod i18n;
mod state;
mod transport;
mod views;

use app::App;

fn main() {
    leptos::mount::mount_to_body(App);
}
