mod cc_integration;
mod codex_integration;
mod commands;
mod diagnostics;
mod provider_test;
mod error;
mod gateway;
mod models;
mod pricing;
mod router;
mod sessions;
mod state;
mod store;
mod usage;

use std::sync::Arc;

use tauri::Manager;

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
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

            let state = AppState::new(config_path, db_path)?;
            let shared = Arc::new(state);
            shared.set_app_handle(app.handle().clone());

            // 启动时自动归档过期日志
            shared.run_archive();

            let auto_start = shared.settings().auto_start_gateway;
            app.manage(shared.clone());

            if auto_start {
                let gateway_state = shared.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(err) = gateway_state.gateway.start(gateway_state.clone()).await {
                        tracing::error!("Failed to auto-start gateway: {err}");
                    }
                });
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
            commands::list_providers,
            commands::upsert_provider,
            commands::delete_provider,
            commands::set_default_provider,
            commands::test_provider,
            commands::test_provider_draft,
            commands::get_request_logs,
            commands::get_latest_test_logs,
            commands::get_request_log_detail,
            commands::get_client_setup,
            commands::get_default_provider_id,
            commands::resolve_route_preview,
            commands::list_project_profiles,
            commands::upsert_project_profile,
            commands::install_claude_code_integration,
            commands::get_claude_code_integration_installed,
            commands::install_codex_integration,
            commands::get_codex_integration_installed,
            commands::delete_project_profile,
            commands::set_manual_profile,
            commands::get_manual_profile_id,
            commands::run_gateway_self_check,
            commands::get_gateway_self_check_commands,
            commands::get_usage_summary,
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
            commands::delete_model_definition,
            commands::run_log_archive,
            commands::run_log_archive_before,
            commands::get_db_size,
            commands::get_db_size_breakdown,
            commands::compress_existing_details,
            commands::compress_existing_details_batch,
            commands::vacuum_db,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
