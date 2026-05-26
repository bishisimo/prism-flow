<script setup lang="ts">
import { CSSProperties, onMounted, ref } from "vue";
import {
  NButton,
  NCheckbox,
  NForm,
  NFormItem,
  NInput,
  NSpace,
  NTag,
  NText,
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

    <div class="vault-status-row">
      <div class="vault-status-label">
        <NText>凭证库状态</NText>
        <span class="info-trigger" @mouseenter="onInfoEnter" @mouseleave="onInfoLeave">
          <span class="info-icon">?</span>
        </span>
      </div>
      <NSpace :size="8">
        <NTag :type="vaultStatus.locked ? 'warning' : 'success'" size="small">
          {{ vaultStatus.locked ? "已锁定" : "已解锁" }}
        </NTag>
        <NTag v-if="vaultStatus.uses_master_password" size="small" type="info">
          已启用主密码
        </NTag>
        <NTag v-else size="small">设备密钥（自动解锁）</NTag>
      </NSpace>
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

    <template v-if="vaultStatus.uses_master_password && vaultStatus.locked">
      <NForm label-placement="top" class="vault-form">
        <NFormItem label="主密码">
          <NInput
            v-model:value="unlockPassword"
            type="password"
            placeholder="输入主密码以解锁凭证库"
            @keyup.enter="unlockVault"
          />
        </NFormItem>
        <NCheckbox v-model:checked="rememberUnlockInKeychain">
          记住主密码（存入本机钥匙串，下次启动自动解锁）
        </NCheckbox>
      </NForm>
      <NButton type="primary" :loading="vaultBusy" @click="unlockVault">
        解锁凭证库
      </NButton>
    </template>

    <template v-else-if="!vaultStatus.uses_master_password">
      <NForm label-placement="top" class="vault-form">
        <div class="settings-grid">
          <NFormItem label="主密码（可选）">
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
    </template>

    <template v-else>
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
      <NSpace vertical :size="12">
        <NSpace>
          <NButton type="primary" :loading="vaultBusy" @click="updateMasterPassword">
            更改主密码
          </NButton>
          <NButton :loading="vaultBusy" @click="lockVault">锁定凭证库</NButton>
        </NSpace>
        <NText depth="3" class="settings-hint">
          若不需要主密码，可改回设备密钥模式（本机自动解锁）：
        </NText>
        <div class="settings-grid">
          <NFormItem label="验证当前主密码">
            <NInput
              v-model:value="disableMasterPasswordInput"
              type="password"
              placeholder="输入当前主密码"
            />
          </NFormItem>
        </div>
        <NButton :loading="vaultBusy" @click="disableMasterPassword">
          改回设备密钥（免解锁）
        </NButton>
      </NSpace>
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

.settings-hint {
  font-size: 13px;
}

.vault-status-label {
  display: flex;
  align-items: center;
  gap: 6px;
}

.info-trigger {
  display: inline-flex;
  cursor: help;
}

.info-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 15px;
  height: 15px;
  border-radius: 50%;
  background: var(--text-dim);
  color: var(--bg);
  font-size: 0.6rem;
  font-weight: 700;
  line-height: 1;
  opacity: 0.6;
  transition: opacity var(--transition);
}

.info-trigger:hover .info-icon {
  opacity: 1;
}

.vault-status-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 12px;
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

@media (max-width: 720px) {
  .settings-grid {
    grid-template-columns: 1fr;
  }

  .settings-grid .span-2 {
    grid-column: span 1;
  }

  .vault-status-row {
    flex-direction: column;
    align-items: flex-start;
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
