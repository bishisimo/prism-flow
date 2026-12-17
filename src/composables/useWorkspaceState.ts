import { reactive } from "vue";
// UI context only. Records and credentials are always loaded from the backend.
export const sessionWorkspaceState = reactive({
  search: "",
  client: null as string | null,
  project: null as string | null,
  status: null as string | null,
  selected: null as string | null,
});
export const logWorkspaceState = reactive({
  search: "",
  client: null as string | null,
  provider: null as string | null,
  outcome: null as string | null,
  mode: "conversations" as "conversations" | "requests",
  selected: null as string | null,
  page: 1,
  period: "all",
  tab: "conversation" as "conversation" | "detail" | "raw",
});
