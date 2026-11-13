mod command_config;
pub(crate) mod database_config;
mod lifecycle_config;
pub(crate) mod mimo_config;
mod plugin_config;
mod service_config;

pub(crate) fn run() {
    let builder = tauri::Builder::default();
    let builder = plugin_config::configure(builder);
    let builder = lifecycle_config::configure(builder);
    let builder = builder.setup(service_config::initialize);
    command_config::configure(builder)
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
