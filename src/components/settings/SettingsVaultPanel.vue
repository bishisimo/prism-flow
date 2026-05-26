<script setup lang="ts">
import { CSSProperties, onMounted, ref } from "vue";
import {
  NButton,
  NCheckbox,
  NForm,
  NFormItem,
  NInput,
  useMessage,
} from "naive-ui";
import { api } from "../../api";
import type { VaultStatus } from "../../types";

const emit = defineEmits<{
  updated: [status: VaultStatus];
}>();

const message = useMessage();
const vaultStatus = ref<VaultStatus>({
  locked: false,
  uses_master_password: false,
  ready: false,
});
const vaultBusy = ref(false);
const unlockPassword = ref("");
const rememberUnlockInKeychain = ref(false);
const disableMasterPasswordInput = ref("");
const newMasterPassword = ref("");
const confirmMasterPassword = ref("");
const currentMasterPassword = ref("");
const changeMasterPassword = ref("");
const confirmChangeMasterPassword = ref("");

const showInfo = ref(false);
const infoTooltipStyle = ref<CSSProperties>({});

function onInfoEnter(e: MouseEvent) {
  const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
  infoTooltipStyle.value = {
    position: "fixed",
    top: `${rect.bottom + 6}px`,
    left: `${rect.left + rect.width / 2}px`,
    transform: "translateX(-50%)",
  };
  showInfo.value = true;
}

function onInfoLeave() {
  showInfo.value = false;
}

async function refresh() {
  vaultStatus.value = await api.getVaultStatus();
  rememberUnlockInKeychain.value =
    vaultStatus.value.remember_unlock_in_keychain ?? false;
  emit("updated", vaultStatus.value);
}

async function unlockVault() {
  if (!unlockPassword.value.trim()) {
    message.warning("请输入主密码");
    return;
  }
  vaultBusy.value = true;
  try {
    vaultStatus.value = await api.unlockVault(
      unlockPassword.value,
      rememberUnlockInKeychain.value,
    );
    unlockPassword.value = "";
    message.success(
      rememberUnlockInKeychain.value
        ? "凭证库已解锁，下次启动将自动解锁"
        : "凭证库已解锁",
    );
    emit("updated", vaultStatus.value);
  } catch (err) {
    message.error(String(err));
  } finally {
    vaultBusy.value = false;
  }
}

async function disableMasterPassword() {
  if (!disableMasterPasswordInput.value.trim()) {
    message.warning("请输入当前主密码");
    return;
  }
  vaultBusy.value = true;
  try {
    vaultStatus.value = await api.disableVaultMasterPassword(
      disableMasterPasswordInput.value,
    );
    disableMasterPasswordInput.value = "";
    rememberUnlockInKeychain.value = false;
    message.success("已改回设备密钥模式，此后无需手动解锁");
    emit("updated", vaultStatus.value);
  } catch (err) {
    message.error(String(err));
  } finally {
    vaultBusy.value = false;
  }
}

async function lockVault() {
  vaultBusy.value = true;
  try {
    vaultStatus.value = await api.lockVault();
    message.success("凭证库已锁定");
    emit("updated", vaultStatus.value);
  } catch (err) {
    message.error(String(err));
  } finally {
    vaultBusy.value = false;
  }
}

async function setMasterPassword() {
  if (!newMasterPassword.value.trim()) {
    message.warning("请输入主密码");
    return;
  }
  if (newMasterPassword.value !== confirmMasterPassword.value) {
    message.warning("两次输入的主密码不一致");
    return;
  }
  vaultBusy.value = true;
  try {
    vaultStatus.value = await api.setVaultMasterPassword(newMasterPassword.value);
    newMasterPassword.value = "";
    confirmMasterPassword.value = "";
    message.success("主密码已设置");
    emit("updated", vaultStatus.value);
  } catch (err) {
    message.error(String(err));
  } finally {
    vaultBusy.value = false;
  }
}

async function updateMasterPassword() {
  if (!currentMasterPassword.value.trim() || !changeMasterPassword.value.trim()) {
    message.warning("请填写当前主密码和新主密码");
    return;
  }
  if (changeMasterPassword.value !== confirmChangeMasterPassword.value) {
    message.warning("两次输入的新主密码不一致");
    return;
  }
  vaultBusy.value = true;
  try {
    vaultStatus.value = await api.changeVaultMasterPassword(
      currentMasterPassword.value,
      changeMasterPassword.value,
    );
    currentMasterPassword.value = "";
    changeMasterPassword.value = "";
    confirmChangeMasterPassword.value = "";
    message.success("主密码已更新");
    emit("updated", vaultStatus.value);
  } catch (err) {
    message.error(String(err));
  } finally {
    vaultBusy.value = false;
  }
}

onMounted(refresh);

defineExpose({ refresh });
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">安全与凭证</h2>
      <p class="settings-panel-desc">
        API Key 加密存储；默认设备密钥自动解锁，主密码为可选项。
      </p>
    </header>

    <div class="vault-status-card" :class="{ locked: vaultStatus.locked }">
      <div class="status-card-left">
        <div class="status-indicator" :class="{ locked: vaultStatus.locked }">
          <svg v-if="!vaultStatus.locked" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 9.9-1"/></svg>
          <svg v-else xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>
        </div>
        <div class="status-card-info">
          <span class="status-card-state">
            {{ vaultStatus.locked ? "凭证库已锁定" : "凭证库已解锁" }}
          </span>
          <span class="status-card-mode">
            {{ vaultStatus.uses_master_password ? "主密码保护模式" : "设备密钥模式（自动解锁）" }}
          </span>
        </div>
      </div>
      <span class="info-trigger" @mouseenter="onInfoEnter" @mouseleave="onInfoLeave">
        <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>
      </span>
    </div>

    <Teleport to="body">
      <div
        v-if="showInfo"
        class="info-tooltip-fixed"
        :style="infoTooltipStyle"
      >
        API Key 保存在本机 Stronghold 快照，不会写入配置文件。
        启用主密码后，Gateway 在解锁前无法转发请求。
      </div>
    </Teleport>

    <!-- Locked: unlock form -->
    <section v-if="vaultStatus.uses_master_password && vaultStatus.locked" class="vault-section">
      <div class="section-header">
        <svg class="section-icon" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 18v3c0 .6.4 1 1 1h4v-3h3v-3h2l1.4-1.4a6.5 6.5 0 1 0-4-4Z"/><circle cx="16.5" cy="7.5" r=".5"/></svg>
        <span class="section-title">解锁凭证库</span>
      </div>
      <NForm label-placement="top" class="vault-form">
        <NFormItem label="主密码">
          <NInput
            v-model:value="unlockPassword"
            type="password"
            placeholder="输入主密码以解锁凭证库"
            @keyup.enter="unlockVault"
          />
        </NFormItem>
        <label class="checkbox-card">
          <NCheckbox v-model:checked="rememberUnlockInKeychain">
            记住主密码（存入本机钥匙串）
          </NCheckbox>
          <span class="checkbox-hint">下次启动应用时将自动解锁凭证库</span>
        </label>
      </NForm>
      <NButton type="primary" :loading="vaultBusy" @click="unlockVault">
        解锁凭证库
      </NButton>
    </section>

    <!-- Device key mode: optional set master password -->
    <section v-else-if="!vaultStatus.uses_master_password" class="vault-section">
      <div class="section-header">
        <svg class="section-icon" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21 2-2 2m-7.61 7.61a5.5 5.5 0 1 1-7.778 7.778 5.5 5.5 0 0 1 7.777-7.777zm0 0L15.5 7.5m0 0 3 3L22 7l-3-3m-3.5 3.5L19 4"/></svg>
        <span class="section-title">设置主密码（可选）</span>
      </div>
      <p class="section-desc">当前使用设备密钥自动保护，如需额外安全可设置主密码。</p>
      <NForm label-placement="top" class="vault-form">
        <div class="settings-grid">
          <NFormItem label="主密码">
            <NInput
              v-model:value="newMasterPassword"
              type="password"
              placeholder="仅在共用电脑时建议设置"
            />
          </NFormItem>
          <NFormItem label="确认主密码">
            <NInput
              v-model:value="confirmMasterPassword"
              type="password"
              placeholder="再次输入主密码"
            />
          </NFormItem>
        </div>
      </NForm>
      <NButton type="primary" :loading="vaultBusy" @click="setMasterPassword">
        设置主密码
      </NButton>
    </section>

    <!-- Master password mode: change/disable -->
    <template v-else>
      <section class="vault-section">
        <div class="section-header">
          <svg class="section-icon" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>
          <span class="section-title">更改主密码</span>
        </div>
        <NForm label-placement="top" class="vault-form">
          <div class="settings-grid">
            <NFormItem label="当前主密码">
              <NInput
                v-model:value="currentMasterPassword"
                type="password"
                placeholder="当前主密码"
              />
            </NFormItem>
            <NFormItem label="新主密码">
              <NInput
                v-model:value="changeMasterPassword"
                type="password"
                placeholder="新主密码"
              />
            </NFormItem>
            <NFormItem label="确认新主密码" class="span-2">
              <NInput
                v-model:value="confirmChangeMasterPassword"
                type="password"
                placeholder="再次输入新主密码"
              />
            </NFormItem>
          </div>
        </NForm>
        <div class="btn-row">
          <NButton type="primary" :loading="vaultBusy" @click="updateMasterPassword">
            更改主密码
          </NButton>
          <NButton :loading="vaultBusy" @click="lockVault">
            锁定凭证库
          </NButton>
        </div>
      </section>

      <section class="vault-section danger-section">
        <div class="section-header">
          <svg class="section-icon warn" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>
          <span class="section-title">改回设备密钥模式</span>
        </div>
        <p class="section-desc">移除主密码保护，此后无需手动解锁（仅限本机）。</p>
        <NForm label-placement="top" class="vault-form">
          <NFormItem label="验证当前主密码">
            <NInput
              v-model:value="disableMasterPasswordInput"
              type="password"
              placeholder="输入当前主密码"
            />
          </NFormItem>
        </NForm>
        <NButton :loading="vaultBusy" @click="disableMasterPassword">
          改回设备密钥（免解锁）
        </NButton>
      </section>
    </template>
  </div>
</template>

<style scoped>
.settings-panel-header {
  margin-bottom: 20px;
}

.settings-panel-title {
  font-size: 1.15rem;
  font-weight: 600;
  margin-bottom: 6px;
}

.settings-panel-desc {
  font-size: 13px;
  color: var(--text-muted);
  line-height: 1.5;
}

.vault-status-card {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 18px;
  border-radius: var(--radius);
  border: 1px solid color-mix(in srgb, var(--green) 30%, var(--border));
  background: var(--green-soft);
  margin-bottom: 20px;
  transition: background var(--transition), border-color var(--transition);
}

.vault-status-card.locked {
  border-color: color-mix(in srgb, var(--amber) 35%, var(--border));
  background: var(--amber-soft);
}

.status-card-left {
  display: flex;
  align-items: center;
  gap: 12px;
}

.status-indicator {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  border-radius: var(--radius-sm);
  background: color-mix(in srgb, var(--green) 18%, transparent);
  color: var(--green);
  flex-shrink: 0;
}

.status-indicator.locked {
  background: color-mix(in srgb, var(--amber) 18%, transparent);
  color: var(--amber);
}

.status-card-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.status-card-state {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
}

.status-card-mode {
  font-size: 12px;
  color: var(--text-muted);
}

.info-trigger {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 50%;
  color: var(--text-dim);
  cursor: help;
  transition: background var(--transition), color var(--transition);
  flex-shrink: 0;
}

.info-trigger:hover {
  background: var(--bg-hover);
  color: var(--text-muted);
}

.vault-section {
  padding: 16px 18px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg);
  margin-bottom: 16px;
}

.danger-section {
  border-color: color-mix(in srgb, var(--rose) 20%, var(--border-subtle));
  background: color-mix(in srgb, var(--rose-soft) 40%, var(--bg));
}

.section-header {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 12px;
}

.section-icon {
  color: var(--accent);
  opacity: 0.8;
}

.section-icon.warn {
  color: var(--rose);
}

.section-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
}

.section-desc {
  font-size: 12px;
  color: var(--text-dim);
  margin-bottom: 12px;
  line-height: 1.5;
}

.vault-form {
  margin-bottom: 12px;
}

.settings-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 16px;
}

.settings-grid .span-2 {
  grid-column: span 2;
}

.checkbox-card {
  display: flex;
  flex-direction: column;
  gap: 4px;
  cursor: pointer;
}

.checkbox-hint {
  font-size: 12px;
  color: var(--text-dim);
  padding-left: 24px;
  line-height: 1.4;
}

.btn-row {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}

@media (max-width: 720px) {
  .settings-grid {
    grid-template-columns: 1fr;
  }

  .settings-grid .span-2 {
    grid-column: span 1;
  }

  .vault-status-card {
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
  }

  .info-trigger {
    align-self: flex-end;
  }
}
</style>

<style>
.info-tooltip-fixed {
  width: 260px;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  background: var(--bg-panel);
  border: 1px solid var(--border);
  box-shadow: var(--shadow);
  color: var(--text-muted);
  font-size: 0.78rem;
  line-height: 1.55;
  z-index: 9999;
  pointer-events: none;
}
</style>
