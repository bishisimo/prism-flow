import { ref } from "vue";
import type { ProviderTestResult } from "../types";

const testResults = ref<Record<string, ProviderTestResult>>({});

export function useProviderTestStore() {
  function setResult(id: string, result: ProviderTestResult) {
    testResults.value = { ...testResults.value, [id]: result };
  }

  function getResult(id: string): ProviderTestResult | undefined {
    return testResults.value[id];
  }

  return { testResults, setResult, getResult };
}
