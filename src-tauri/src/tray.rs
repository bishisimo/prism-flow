use chrono::{Local, TimeZone};
use tauri::{
    menu::{CheckMenuItem, CheckMenuItemBuilder, IsMenuItem, Menu, MenuBuilder, MenuItemBuilder,
           SubmenuBuilder},
    tray::TrayIconBuilder,
    AppHandle, Manager, Runtime, WebviewWindow,
};

use crate::error::AppResult;
use crate::models::{UsageSummaryQuery, UsageTotals};
use crate::state::{AppState, SharedState};

pub const TRAY_ID: &str = "main-tray";

const ID_STATUS: &str = "tray_status";
const ID_GATEWAY_TOGGLE: &str = "gateway_toggle";
const ID_OPEN_APP: &str = "open_app";
const ID_QUIT: &str = "quit";
const ID_MANUAL_CLEAR: &str = "manual_profile_clear";
const ID_EMPTY_PROVIDERS: &str = "empty_providers";
const ID_EMPTY_PROFILES: &str = "empty_profiles";
const ID_USAGE_TODAY: &str = "tray_usage_today";
const ID_USAGE_TOTAL: &str = "tray_usage_total";

const PREFIX_DEFAULT_PROVIDER: &str = "default_provider:";
const PREFIX_MANUAL_PROFILE: &str = "manual_profile:";

pub fn setup(app: &AppHandle, state: SharedState) -> AppResult<()> {
    let menu = build_menu(app, state.as_ref())?;
    let tooltip = tray_tooltip(state.as_ref());

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| crate::error::AppError::Message("missing app icon".into()))?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event({
            let state = state.clone();
            move |app, event| {
                if let Err(err) = handle_menu_event(app, event.id.as_ref(), &state) {
                    tracing::error!("tray menu action failed: {err}");
                }
            }
        })
        .build(app)?;

    if let Some(window) = app.get_webview_window("main") {
        attach_close_to_tray(window, state);
    }

    Ok(())
}

pub fn refresh(app: &AppHandle, state: &AppState) {
    let Ok(menu) = build_menu(app, state) else {
        tracing::warn!("failed to build tray menu");
        return;
    };
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Err(err) = tray.set_menu(Some(menu)) {
            tracing::warn!("failed to update tray menu: {err}");
        }
        let _ = tray.set_tooltip(Some(tray_tooltip(state)));
    }
}

fn tray_tooltip(state: &AppState) -> String {
    let status = state.gateway_status();
    if status.running {
        format!("Prism Flow — Gateway 运行中 ({})", status.url)
    } else {
        "Prism Flow — Gateway 已停止".to_string()
    }
}

fn build_menu<R: Runtime>(app: &AppHandle<R>, state: &AppState) -> AppResult<Menu<R>> {
    let gateway = state.gateway_status();
    let default_provider_id = state.config.read(|c| c.default_provider_id.clone());
    let manual_profile_id = state.manual_profile_id();
    let providers: Vec<_> = state
        .list_providers()
        .into_iter()
        .filter(|p| p.enabled)
        .collect();
    let profiles: Vec<_> = state
        .list_project_profiles()
        .into_iter()
        .filter(|p| p.enabled)
        .collect();

    let status_label = if gateway.running {
        format!("Gateway：运行中 · {}", gateway.url)
    } else {
        "Gateway：已停止".to_string()
    };
    let status_item = MenuItemBuilder::with_id(ID_STATUS, status_label)
        .enabled(false)
        .build(app)?;

    let gateway_label = if gateway.running {
        "停止 Gateway"
    } else {
        "启动 Gateway"
    };
    let gateway_toggle = MenuItemBuilder::with_id(ID_GATEWAY_TOGGLE, gateway_label).build(app)?;

    let today_totals = state.usage_summary(today_usage_query()).totals;
    let all_totals = state.usage_summary(UsageSummaryQuery::default()).totals;
    let usage_today = MenuItemBuilder::with_id(ID_USAGE_TODAY, format_usage_line("今日", &today_totals))
        .enabled(false)
        .build(app)?;
    let usage_total = MenuItemBuilder::with_id(ID_USAGE_TOTAL, format_usage_line("累计", &all_totals))
        .enabled(false)
        .build(app)?;

    let mut provider_checks: Vec<CheckMenuItem<R>> = Vec::new();
    for provider in &providers {
        let checked = default_provider_id.as_deref() == Some(provider.id.as_str());
        let item = CheckMenuItemBuilder::with_id(
            format!("{PREFIX_DEFAULT_PROVIDER}{}", provider.id),
            &provider.name,
        )
        .checked(checked)
        .build(app)?;
        provider_checks.push(item);
    }

    let provider_submenu = if provider_checks.is_empty() {
        let empty = MenuItemBuilder::with_id(ID_EMPTY_PROVIDERS, "（无已启用 Provider）")
            .enabled(false)
            .build(app)?;
        SubmenuBuilder::new(app, "默认 Provider")
            .item(&empty)
            .build()?
    } else {
        let refs: Vec<&dyn IsMenuItem<R>> = provider_checks
            .iter()
            .map(|item| item as &dyn IsMenuItem<R>)
            .collect();
        SubmenuBuilder::new(app, "默认 Provider")
            .items(&refs)
            .build()?
    };

    let clear_manual = MenuItemBuilder::with_id(ID_MANUAL_CLEAR, "清除强制覆盖")
        .enabled(manual_profile_id.is_some())
        .build(app)?;

    let mut profile_checks: Vec<CheckMenuItem<R>> = Vec::new();
    for profile in &profiles {
        let checked = manual_profile_id.as_deref() == Some(profile.id.as_str());
        let item = CheckMenuItemBuilder::with_id(
            format!("{PREFIX_MANUAL_PROFILE}{}", profile.id),
            &profile.name,
        )
        .checked(checked)
        .build(app)?;
        profile_checks.push(item);
    }

    let profile_submenu = if profile_checks.is_empty() {
        let empty = MenuItemBuilder::with_id(ID_EMPTY_PROFILES, "（无已启用项目配置）")
            .enabled(false)
            .build(app)?;
        SubmenuBuilder::new(app, "强制 Profile")
            .item(&clear_manual)
            .separator()
            .item(&empty)
            .build()?
    } else {
        let refs: Vec<&dyn IsMenuItem<R>> = profile_checks
            .iter()
            .map(|item| item as &dyn IsMenuItem<R>)
            .collect();
        SubmenuBuilder::new(app, "强制 Profile")
            .item(&clear_manual)
            .separator()
            .items(&refs)
            .build()?
    };

    let open_item = MenuItemBuilder::with_id(ID_OPEN_APP, "打开 Prism Flow").build(app)?;
    let quit_item = MenuItemBuilder::with_id(ID_QUIT, "退出").build(app)?;

    Ok(MenuBuilder::new(app)
        .item(&status_item)
        .item(&gateway_toggle)
        .separator()
        .item(&usage_today)
        .item(&usage_total)
        .separator()
        .item(&provider_submenu)
        .item(&profile_submenu)
        .separator()
        .item(&open_item)
        .item(&quit_item)
        .build()?)
}

fn handle_menu_event(app: &AppHandle, id: &str, state: &SharedState) -> AppResult<()> {
    match id {
        ID_GATEWAY_TOGGLE => {
            let state = state.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = toggle_gateway(&state).await {
                    tracing::error!("tray gateway toggle failed: {err}");
                } else {
                    state.notify_gateway_changed();
                }
            });
        }
        ID_OPEN_APP => show_main_window(app),
        ID_QUIT => {
            let state = state.clone();
            tauri::async_runtime::spawn(async move {
                let _ = state.gateway.stop().await;
                std::process::exit(0);
            });
        }
        ID_MANUAL_CLEAR => {
            state.set_manual_profile(None)?;
        }
        id if id.starts_with(PREFIX_DEFAULT_PROVIDER) => {
            let provider_id = id.trim_start_matches(PREFIX_DEFAULT_PROVIDER);
            state.set_default_provider_id(provider_id)?;
        }
        id if id.starts_with(PREFIX_MANUAL_PROFILE) => {
            let profile_id = id.trim_start_matches(PREFIX_MANUAL_PROFILE);
            let next = if state.manual_profile_id().as_deref() == Some(profile_id) {
                None
            } else {
                Some(profile_id.to_string())
            };
            state.set_manual_profile(next)?;
        }
        ID_STATUS | ID_USAGE_TODAY | ID_USAGE_TOTAL | ID_EMPTY_PROVIDERS | ID_EMPTY_PROFILES => {}
        _ => tracing::debug!("unhandled tray menu id: {id}"),
    }
    Ok(())
}

async fn toggle_gateway(state: &SharedState) -> AppResult<()> {
    if state.gateway.is_running() {
        state.gateway.stop().await?;
    } else {
        state.gateway.start(state.clone()).await?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn set_dock_visible<R: Runtime>(app: &AppHandle<R>, visible: bool) {
    if let Err(err) = app.set_dock_visibility(visible) {
        tracing::warn!("failed to set dock visibility to {visible}: {err}");
    }
}

pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<SharedState>() {
        state.emit_gateway_status();
    }
    #[cfg(target_os = "macos")]
    set_dock_visible(app, true);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn hide_main_window_to_tray<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let _ = window.hide();
    #[cfg(target_os = "macos")]
    set_dock_visible(app, false);
}

fn attach_close_to_tray<R: Runtime>(window: WebviewWindow<R>, state: SharedState) {
    let app = window.app_handle().clone();
    window.clone().on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if state.settings().close_to_tray {
                api.prevent_close();
                hide_main_window_to_tray(&app, &window);
            }
        }
    });
}

pub fn on_reopen(app: &AppHandle) {
    show_main_window(app);
}

fn today_usage_query() -> UsageSummaryQuery {
    let now = Local::now();
    let date = now.date_naive();
    // 用当天第一/最后一秒构造查询范围；用 earliest/latest 处理夏令时歧义
    let start_dt = date
        .and_hms_opt(0, 0, 0)
        .and_then(|dt| Local.from_local_datetime(&dt).earliest())
        .unwrap_or(now)
        .to_utc();
    let end_dt = date
        .and_hms_opt(23, 59, 59)
        .and_then(|dt| Local.from_local_datetime(&dt).latest())
        .unwrap_or(now)
        .to_utc();
    UsageSummaryQuery {
        start: Some(start_dt.to_rfc3339()),
        end: Some(end_dt.to_rfc3339()),
        ..Default::default()
    }
}

fn format_usage_line(label: &str, totals: &UsageTotals) -> String {
    format!(
        "{label}：{} · {} tokens · {} 次",
        format_usd(totals.estimated_cost_usd),
        format_tokens(totals.total_tokens),
        totals.request_count,
    )
}

fn format_usd(usd: f64) -> String {
    if usd >= 100.0 {
        format!("${usd:.2}")
    } else if usd >= 1.0 {
        format!("${usd:.2}")
    } else if usd >= 0.01 {
        format!("${usd:.3}")
    } else if usd > 0.0 {
        format!("${usd:.4}")
    } else {
        "$0.00".to_string()
    }
}

fn format_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}K", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}
