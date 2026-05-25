use std::sync::Arc;

use parking_lot::RwLock;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::gateway::GatewayHandle;
use crate::models::{
    AppSettings, ClaudeModelTier, GatewayStatus, ProjectProfile, Provider, ProviderProtocol,
    RequestLogEntry, ResolvedRoute, RouteContext, UpsertProjectProfilePayload,
};
use crate::router;
use crate::store::{ConfigStore, SecretStore};

fn sync_provider_key_hints(config: &mut crate::models::AppConfig) {
    if !SecretStore::is_vault_ready() {
        return;
    }
    for provider in &mut config.providers {
        provider.has_api_key = SecretStore::has_api_key(&provider.id);
    }
}
use crate::usage;

pub struct AppState {
    pub config: ConfigStore,
    pub gateway: GatewayHandle,
    pub app_handle: RwLock<Option<AppHandle>>,
}

impl AppState {
    pub fn new(config_path: std::path::PathBuf) -> AppResult<Self> {
        Ok(Self {
            config: ConfigStore::load(config_path)?,
            gateway: GatewayHandle::new(),
            app_handle: RwLock::new(None),
        })
    }

    pub fn set_app_handle(&self, handle: AppHandle) {
        *self.app_handle.write() = Some(handle);
    }

    pub fn emit_log(&self, entry: &RequestLogEntry) {
        if let Some(handle) = self.app_handle.read().as_ref() {
            let _ = handle.emit("gateway:request_completed", entry);
        }
    }

    pub fn settings(&self) -> AppSettings {
        self.config.read(|c| c.settings.clone())
    }

    pub fn gateway_status(&self) -> GatewayStatus {
        let settings = self.settings();
        let running = self.gateway.is_running();
        GatewayStatus {
            running,
            port: settings.gateway_port,
            bind_address: settings.bind_address.clone(),
            url: format!("http://{}:{}", settings.bind_address, settings.gateway_port),
        }
    }

    pub fn list_providers(&self) -> Vec<Provider> {
        let _ = self.config.write(|config| {
            sync_provider_key_hints(config);
            Ok(())
        });
        self.config.read(|c| c.providers.clone())
    }

    pub fn list_project_profiles(&self) -> Vec<ProjectProfile> {
        self.config.read(|c| c.project_profiles.clone())
    }

    pub fn manual_profile_id(&self) -> Option<String> {
        self.config.read(|c| c.manual_profile_id.clone())
    }

    pub fn get_provider(&self, id: &str) -> AppResult<Provider> {
        let _ = self.config.write(|config| {
            sync_provider_key_hints(config);
            Ok(())
        });
        self.config.read(|c| {
            c.providers
                .iter()
                .find(|p| p.id == id)
                .cloned()
                .ok_or_else(|| AppError::Message(format!("Provider not found: {id}")))
        })
    }

    pub fn resolve_provider(&self, provider_id: Option<&str>) -> AppResult<Provider> {
        self.config.read(|c| {
            let id = provider_id
                .map(str::to_string)
                .or_else(|| c.default_provider_id.clone())
                .ok_or_else(|| AppError::Message("No provider configured".into()))?;

            c.providers
                .iter()
                .find(|p| p.id == id && p.enabled)
                .cloned()
                .ok_or_else(|| AppError::Message(format!("Provider not available: {id}")))
        })
    }

    pub fn default_model(&self) -> String {
        self.config.read(|c| {
            if let Some(id) = &c.default_provider_id {
                if let Some(provider) = c.providers.iter().find(|p| p.id == *id) {
                    if provider.protocol == ProviderProtocol::AnthropicCompatible {
                        for tier in [
                            ClaudeModelTier::Default,
                            ClaudeModelTier::Sonnet,
                            ClaudeModelTier::Opus,
                            ClaudeModelTier::Haiku,
                        ] {
                            if let Some(model) = provider.models.iter().find(|m| {
                                m.tier.as_ref() == Some(&tier) && !m.id.is_empty()
                            }) {
                                return model.id.clone();
                            }
                        }
                    }
                    if let Some(model) = provider.models.first() {
                        return model.id.clone();
                    }
                }
            }
            "gpt-4o".to_string()
        })
    }

    pub fn resolve_route(
        &self,
        ctx: &RouteContext,
        requested_model: &str,
    ) -> AppResult<(ResolvedRoute, Provider)> {
        let default_model = self.default_model();
        let route = self.config.read(|c| {
            router::resolve_route(
                &c.project_profiles,
                &c.manual_profile_id,
                &c.default_provider_id,
                &default_model,
                ctx,
                requested_model,
            )
        })?;
        let provider = self.get_provider(&route.provider_id)?;
        Ok((route, provider))
    }

    pub fn provider_api_key(&self, provider_id: &str) -> AppResult<String> {
        SecretStore::get_api_key(provider_id)
    }

    pub fn map_model<'a>(&self, provider: &'a Provider, requested: &str) -> String {
        for model in &provider.models {
            if model.id == requested || model.aliases.iter().any(|a| a == requested) {
                return model.id.clone();
            }
            if let Some(tier) = &model.tier {
                if requested == tier.as_str() {
                    return model.id.clone();
                }
            }
        }
        requested.to_string()
    }

    pub fn upsert_project_profile(
        &self,
        payload: UpsertProjectProfilePayload,
    ) -> AppResult<ProjectProfile> {
        let profile_id = payload.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());

        self.config.write(|config| {
            let profile = ProjectProfile {
                id: profile_id.clone(),
                name: payload.name,
                match_rule: payload.match_rule,
                bindings: payload.bindings,
                enabled: payload.enabled,
            };

            if let Some(index) = config
                .project_profiles
                .iter()
                .position(|p| p.id == profile_id)
            {
                config.project_profiles[index] = profile.clone();
            } else {
                config.project_profiles.push(profile.clone());
            }

            Ok(profile)
        })
    }

    pub fn delete_project_profile(&self, id: &str) -> AppResult<()> {
        self.config.write(|config| {
            config.project_profiles.retain(|p| p.id != id);
            if config.manual_profile_id.as_deref() == Some(id) {
                config.manual_profile_id = None;
            }
            Ok(())
        })
    }

    pub fn set_manual_profile(&self, id: Option<String>) -> AppResult<()> {
        if let Some(profile_id) = id.as_deref() {
            let exists = self
                .config
                .read(|c| c.project_profiles.iter().any(|p| p.id == profile_id));
            if !exists {
                return Err(AppError::Message(format!(
                    "Project profile not found: {profile_id}"
                )));
            }
        }

        self.config.write(|config| {
            config.manual_profile_id = id;
            Ok(())
        })
    }

    pub fn append_log(&self, entry: RequestLogEntry) {
        let _ = self.config.write(|c| {
            c.push_log(entry.clone());
            Ok(())
        });
        self.emit_log(&entry);
    }

    pub fn request_logs(&self, limit: usize) -> Vec<RequestLogEntry> {
        self.config
            .read(|c| c.request_logs.iter().take(limit).cloned().collect())
    }

    pub fn usage_summary(&self) -> crate::models::UsageSummary {
        let logs = self.config.read(|c| c.request_logs.clone());
        usage::summarize_logs(&logs)
    }
}

pub type SharedState = Arc<AppState>;
