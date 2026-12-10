// After a crash: offer to report it. Nothing is sent by KernTeX itself; the
// button opens a pre-filled GitHub issue the user can read and edit first.
import { api, isTauri, openUrl } from "./api";
import { crashReportUrl } from "./about";
import { toast } from "./toasts.svelte";

export async function checkCrashReport() {
  if (!isTauri) return;
  const report = await api.takeCrashReport().catch(() => null);
  if (!report) return;
  toast(
    {
      kind: "warning",
      source: "KernTeX",
      title: "KernTeX closed unexpectedly last time",
      body: "A crash report was saved on this computer. Reporting it helps fix the cause — you see everything before it's sent.",
      action: { label: "Report problem", run: () => void openUrl(crashReportUrl(report.text)) },
    },
    0,
  );
}
