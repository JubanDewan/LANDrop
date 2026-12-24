import type { DeviceOs, HistoryEntry } from "./types";

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  const kb = 1024;
  const mb = kb * 1024;
  const gb = mb * 1024;
  if (bytes >= gb) {
    return `${(bytes / gb).toFixed(2).replace(".", ",")} GB`;
  }
  if (bytes >= mb) {
    return `${(bytes / mb).toFixed(2).replace(".", ",")} MB`;
  }
  if (bytes >= kb) {
    return `${(bytes / kb).toFixed(1).replace(".", ",")} KB`;
  }
  return `${Math.round(bytes)} B`;
}

export function formatSpeed(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return "0.0 MB/s";
  const mb = bytesPerSec / (1024 * 1024);
  if (mb >= 0.1) {
    return `${mb.toFixed(1)} MB/s`;
  }
  const kb = bytesPerSec / 1024;
  return `${kb.toFixed(0)} KB/s`;
}

export function formatEta(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return "--:--";
  }
  const hrs = Math.floor(seconds / 3600);
  const mins = Math.floor((seconds % 3600) / 60);
  const secs = Math.floor(seconds % 60);
  const pad = (n: number) => String(n).padStart(2, "0");
  if (hrs > 0) {
    return `${pad(hrs)}:${pad(mins)}:${pad(secs)}`;
  }
  return `${pad(mins)}:${pad(secs)}`;
}

export function formatOsLabel(os: DeviceOs): string {
  switch (os) {
    case "windows":
      return "Windows";
    case "android":
      return "Android";
    case "macos":
      return "macOS";
    case "linux":
      return "Linux";
    case "ios":
      return "iOS";
    default:
      return "Perangkat";
  }
}

export function formatTimeShort(timestampMs: number): string {
  const d = new Date(timestampMs);
  return d.toLocaleTimeString("id-ID", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

export type HistoryGroupKey = "Hari Ini" | "Kemarin" | "Lebih Lama";

export function groupHistoryByDay(
  entries: HistoryEntry[]
): Array<{ label: HistoryGroupKey; items: HistoryEntry[] }> {
  const now = new Date();
  const startOfToday = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate()
  ).getTime();
  const startOfYesterday = startOfToday - 24 * 60 * 60 * 1000;

  const groups: Record<HistoryGroupKey, HistoryEntry[]> = {
    "Hari Ini": [],
    Kemarin: [],
    "Lebih Lama": [],
  };

  for (const entry of entries) {
    if (entry.timestamp_ms >= startOfToday) {
      groups["Hari Ini"].push(entry);
    } else if (entry.timestamp_ms >= startOfYesterday) {
      groups.Kemarin.push(entry);
    } else {
      groups["Lebih Lama"].push(entry);
    }
  }

  const order: HistoryGroupKey[] = ["Hari Ini", "Kemarin", "Lebih Lama"];
  return order
    .filter((k) => groups[k].length > 0)
    .map((label) => ({ label, items: groups[label] }));
}

export function extractUrls(text: string): string[] {
  const matches = text.match(/https?:\/\/[^\s)>"',;]+/gi);
  if (!matches) return [];
  return Array.from(new Set(matches.map((u) => u.replace(/\.+$/, ""))));
}
