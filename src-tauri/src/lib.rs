mod cc_integration;
mod channel;
mod codex_integration;
mod commands;
mod debug_log;
mod diagnostics;
mod provider_test;
mod error;
mod gateway;
mod model_resolver;
mod models;
mod pricing;
mod router;
mod sessions;
mod state;
mod store;
mod tray;
mod usage;
mod util;

use std::sync::Arc;

use tauri::{Manager, RunEvent};
use tracing_subscriber::prelude::*;

use state::{AppState, SharedState};

/// Type-erased handle to reload the tracing filter at runtime.
pub(crate) trait FilterReloader: Send + Sync {
    fn reload_debug(&self, enabled: bool);
}

struct ReloadHandle {
    inner: tracing_subscriber::reload::Handle<
        tracing_subscriber::EnvFilter,
        tracing_subscriber::Registry,
    >,
    default_directives: String,
}

impl FilterReloader for ReloadHandle {
    fn reload_debug(&self, enabled: bool) {
        let directives = if enabled {
            format!("{},prism_flow=debug", self.default_directives)
        } else {
            self.default_directives.clone()
        };
        match tracing_subscriber::EnvFilter::try_new(&directives) {
            Ok(filter) => {
                if let Err(err) = self.inner.reload(filter) {
                    eprintln!("Failed to reload tracing filter: {err}");
                }
            }
            Err(err) => {
                eprintln!("Invalid tracing filter directives: {err}");
            }
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let default_directives =
        std::env::var("RUST_LOG").unwrap_or_else(|_| "prism_flow=info".to_string());
    let env_filter = tracing_subscriber::EnvFilter::try_new(&default_directives)
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("prism_flow=info"));

    let (filter, reload_handle) = tracing_subscriber::reload::Layer::new(env_filter);
    let filter_reloader: Arc<dyn FilterReloader> = Arc::new(ReloadHandle {
        inner: reload_handle,
        default_directives,
    });

    let debug_log_buffer = debug_log::DebugLogBuffer::new();

    tracing_subscriber::registry()
        .with(filter)
        .with(debug_log::DebugLogLayer::new(debug_log_buffer.clone()))
        .with(tracing_subscriber::fmt::layer())
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");

            store::SecretStore::init(&data_dir)?;

            if let Err(err) = store::SecretStore::try_keychain_auto_unlock() {
                tracing::warn!("Vault keychain auto-unlock skipped: {err}");
            }

            if store::SecretStore::needs_device_warm_up() {
                if let Err(err) = store::SecretStore::warm_up_device_vault() {
                    tracing::error!("Vault warm-up failed: {err}");
                }
            }

            let config_dir = app
                .path()
                .app_config_dir()
                .expect("failed to resolve app config dir");
            let config_path = config_dir.join("config.json");
            let db_path = data_dir.join("prism-flow.db");

            let state = AppState::new(config_path, db_path, filter_reloader, debug_log_buffer.clone())?;
            let shared = Arc::new(state);
            shared.set_app_handle(app.handle().clone());
            debug_log_buffer.set_app_handle(app.handle().clone());

            // 启动时应用调试日志设置
            if shared.settings().gateway_debug_log {
                shared.set_debug_log(true);
            }

            // 启动时自动归档过期请求详情（统计元数据保留）
            shared.run_archive();

            let auto_start = shared.settings().auto_start_gateway;
            app.manage(shared.clone());

            if let Err(err) = tray::setup(app.handle(), shared.clone()) {
                tracing::error!("Failed to initialize system tray: {err}");
            }

            if auto_start {
                let gateway_state = shared.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(err) = gateway_state.gateway.start(gateway_state.clone()).await {
                        tracing::error!("Failed to auto-start gateway: {err}");
                    } else {
                        gateway_state.notify_gateway_changed();
                    }
                });
            } else {
                tray::refresh(app.handle(), shared.as_ref());
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::get_gateway_status,
            commands::start_gateway,
            commands::stop_gateway,
            commands::get_settings,
            commands::update_settings,
            commands::get_debug_logs,
            commands::clear_debug_logs,
            commands::list_providers,
            commands::upsert_provider,
            commands::delete_provider,
            commands::set_default_provider,
            commands::test_provider,
            commands::test_provider_draft,
            commands::sync_provider_models,
            commands::list_provider_remote_models_draft,
            commands::get_provider_balance,
            commands::get_provider_balance_draft,
            commands::provider_supports_balance,
            commands::channel_default_base_url,
            commands::get_request_logs,
            commands::get_request_logs_grouped,
            commands::get_latest_test_logs,
            commands::get_request_log_detail,
            commands::get_client_setup,
            commands::get_default_provider_id,
            commands::resolve_route_preview,
            commands::list_project_profiles,
            commands::list_model_proxies,
            commands::list_client_model_maps,
            commands::upsert_client_model_map,
            commands::delete_client_model_map,
            commands::upsert_model_proxy,
            commands::delete_model_proxy,
            commands::get_proxy_client_aliases,
            commands::upsert_project_profile,
            commands::install_claude_code_integration,
            commands::confirm_claude_code_integration,
            commands::get_claude_code_integration_installed,
            commands::install_codex_integration,
            commands::confirm_codex_integration,
            commands::get_codex_integration_installed,
            commands::delete_project_profile,
            commands::set_manual_profile,
            commands::get_manual_profile_id,
            commands::run_gateway_self_check,
            commands::get_gateway_self_check_commands,
            commands::get_usage_summary,
            commands::recalculate_costs,
            commands::get_recalculate_preview,
            commands::list_client_session_overviews,
            commands::get_vault_status,
            commands::unlock_vault,
            commands::lock_vault,
            commands::disable_vault_master_password,
            commands::set_vault_master_password,
            commands::change_vault_master_password,
            commands::get_model_registry,
            commands::list_model_definitions,
            commands::upsert_model_definition,
            commands::auto_group_models,
            commands::delete_model_definition,
            commands::run_log_archive,
            commands::run_log_archive_before,
            commands::get_db_size,
            commands::get_db_size_breakdown,
            commands::compress_existing_details,
            commands::compress_existing_details_batch,
            commands::vacuum_db,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            match event {
                RunEvent::ExitRequested { api, .. } => {
                    if let Some(state) = app_handle.try_state::<SharedState>() {
                        if state.settings().close_to_tray {
                            api.prevent_exit();
                            if let Some(window) = app_handle.get_webview_window("main") {
                                tray::hide_main_window_to_tray(app_handle, &window);
                            }
                        }
                    }
                }
                RunEvent::Reopen { .. } => tray::on_reopen(app_handle),
                _ => {}
            }
        });
}
