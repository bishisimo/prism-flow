import { createApp } from "vue";
import App from "./App.vue";
import "./styles/global.css";
import "./styles/workbench.css";

function showFatalBootError(message: string) {
  const root = document.getElementById("app");
  if (!root) {
    return;
  }
  root.innerHTML = `
    <div class="boot-fatal">
      <div class="boot-card">
        <div class="boot-mark">PF</div>
        <div class="boot-title">Prism Flow 无法启动</div>
        <div class="boot-sub">${message}</div>
      </div>
    </div>
  `;
}

function clearBootFallback() {
  document.getElementById("boot-fallback")?.remove();
}

try {
  const app = createApp(App);
  app.config.errorHandler = (error, _instance, info) => {
    console.error("[vue]", info, error);
  };
  app.mount("#app");
  clearBootFallback();
} catch (error) {
  console.error("[boot]", error);
  showFatalBootError(error instanceof Error ? error.message : String(error));
}
