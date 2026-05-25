<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import {
  NButton,
  NCard,
  NCheckbox,
  NForm,
  NFormItem,
  NInput,
  NInputNumber,
  NRadioButton,
  NRadioGroup,
  NSpace,
  NTag,
  NText,
  useMessage,
} from "naive-ui";
import { useAppearance } from "../composables/useAppearance";
import { api } from "../api";
import type { AppearanceMode, AppSettings, GatewayStatus, VaultStatus } from "../types";

const settings = reactive<AppSettings>({
  gateway_port: 8787,
  auto_start_gateway: true,
  bind_address: "127.0.0.1",
  appearance: "dark",
});

const gateway = ref<GatewayStatus | null>(null);
const vaultStatus = ref<VaultStatus>({
  locked: false,
  uses_master_password: false,
  ready: false,
});
const saving = ref(false);
const vaultBusy = ref(false);
const unlockPassword = ref("");
const newMasterPassword = ref("");
const confirmMasterPassword = ref("");
const currentMasterPassword = ref("");
const changeMasterPassword = ref("");
const confirmChangeMasterPassword = ref("");
const { appearance, setAppearance } = useAppearance();
const message = useMessage();

const appearanceOptions: { value: AppearanceMode; label: string }[] = [
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
  { value: "system", label: "跟随系统" },
];

async function refreshVaultStatus() {
  vaultStatus.value = await api.getVaultStatus();
}

async function refresh() {
  Object.assign(settings, await api.getSettings());
  appearance.value = settings.appearance;
  gateway.value = await api.getGatewayStatus();
  await refreshVaultStatus();
}

async function saveGatewaySettings() {
  saving.value = true;
  try {
    await api.updateSettings({ ...settings });
    message.success("Gateway 设置已保存。若 Gateway 正在运行，请重启以应用新端口。");
    gateway.value = await api.getGatewayStatus();
  } catch (err) {
    message.error(String(err));
  } finally {
    saving.value = false;
  }
}

async function onAppearanceChange(mode: AppearanceMode) {
  try {
    settings.appearance = mode;
    await setAppearance(mode);
    message.success("外观已更新");
  } catch (err) {
    message.error(String(err));
    await refresh();
  }
}

async function unlockVault() {
  if (!unlockPassword.value.trim()) {
    message.warning("请输入主密码");
    return;
  }
  vaultBusy.value = true;
  try {
    vaultStatus.value = await api.unlockVault(unlockPassword.value);
    unlockPassword.value = "";
    message.success("凭证库已解锁");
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
    message.success("主密码已设置，API Key 已迁移到 Stronghold 加密库");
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
  <NSpace vertical :size="16">
    <NCard title="外观" size="small">
      <NForm label-placement="left" label-width="72">
        <NFormItem label="主题">
          <NRadioGroup
            :value="appearance"
            name="appearance"
            @update:value="onAppearanceChange"
          >
            <NRadioButton
              v-for="option in appearanceOptions"
              :key="option.value"
              :value="option.value"
            >
              {{ option.label }}
            </NRadioButton>
          </NRadioGroup>
        </NFormItem>
      </NForm>
      <NText depth="3" style="font-size: 13px">
        外观设置会立即生效，并保存在应用配置中。
      </NText>
    </NCard>

    <NCard title="Gateway 设置" size="small">
      <NForm label-placement="top">
        <div class="settings-grid">
          <NFormItem label="绑定地址">
            <NInput v-model:value="settings.bind_address" />
          </NFormItem>
          <NFormItem label="端口">
            <NInputNumber
              v-model:value="settings.gateway_port"
              :min="1024"
              :max="65535"
              :show-button="false"
              style="width: 100%"
            />
          </NFormItem>
          <NFormItem label="启动选项" class="span-2">
            <NCheckbox v-model:checked="settings.auto_start_gateway">
              应用启动时自动启动 Gateway
            </NCheckbox>
          </NFormItem>
        </div>
        <NSpace vertical :size="8" style="margin-top: 4px">
          <NButton type="primary" :loading="saving" @click="saveGatewaySettings">
            保存设置
          </NButton>
          <NText depth="3" style="font-size: 13px">
            当前 Gateway URL：{{ gateway?.url ?? "—" }}
          </NText>
        </NSpace>
      </NForm>
    </NCard>

    <NCard title="安全与凭证" size="small">
      <NSpace vertical :size="12">
        <div class="vault-status-row">
          <NText>凭证库状态</NText>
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

        <NText depth="3" style="font-size: 13px">
          Provider API Key 使用 Stronghold 跨平台加密存储，不会写入配置文件。设置主密码后，每次启动应用需在此解锁后才能读写密钥。
        </NText>

        <template v-if="vaultStatus.uses_master_password && vaultStatus.locked">
          <NForm label-placement="top">
            <NFormItem label="主密码">
              <NInput
                v-model:value="unlockPassword"
                type="password"
                placeholder="输入主密码以解锁凭证库"
                @keyup.enter="unlockVault"
              />
            </NFormItem>
          </NForm>
          <NButton type="primary" :loading="vaultBusy" @click="unlockVault">
            解锁凭证库
          </NButton>
        </template>

        <template v-else-if="!vaultStatus.uses_master_password">
          <NForm label-placement="top">
            <div class="settings-grid">
              <NFormItem label="主密码">
                <NInput
                  v-model:value="newMasterPassword"
                  type="password"
                  placeholder="设置主密码"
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
          <NForm label-placement="top">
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
          <NSpace>
            <NButton type="primary" :loading="vaultBusy" @click="updateMasterPassword">
              更改主密码
            </NButton>
            <NButton :loading="vaultBusy" @click="lockVault">锁定凭证库</NButton>
          </NSpace>
        </template>
      </NSpace>
    </NCard>

    <NCard title="数据存储" size="small">
      <NText depth="3" style="font-size: 13px">
        Provider 配置（含 Base URL）保存在系统应用配置目录（<code>config.json</code>）。
        API Key 单独保存在 Stronghold 快照（<code>secrets.hold</code>），不会写入配置文件。
      </NText>
    </NCard>
  </NSpace>
</template>

<style scoped>
.settings-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 16px;
}

.settings-grid .span-2 {
  grid-column: span 2;
}

.vault-status-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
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
