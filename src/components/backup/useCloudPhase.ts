import { useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface CloudProgress {
  operation: "backup" | "restore";
  phase: string;
}

export function useCloudPhase(operation: CloudProgress["operation"]) {
  const [phase, setPhase] = useState("");
  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    const subscription = listen<CloudProgress>("hisab-cloud-progress", ({ payload }) => {
      if (active && payload.operation === operation) setPhase(payload.phase);
    });
    void subscription.catch((error) => console.error("Cloud progress unavailable", error));
    return () => {
      active = false;
      void subscription.then((unsubscribe) => unsubscribe(), () => undefined);
    };
  }, [operation]);
  return phase;
}
