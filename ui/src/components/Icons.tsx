import type { DeviceOs } from "../types";

interface IconProps {
  size?: number;
  className?: string;
}

export function OsIcon({ os, size = 18 }: { os: DeviceOs; size?: number }) {
  if (os === "windows") {
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 20 20"
        fill="none"
        aria-hidden="true"
      >
        <rect x="2.5" y="2.5" width="6.5" height="6.5" stroke="currentColor" strokeWidth="1.5" />
        <rect x="11" y="2.5" width="6.5" height="6.5" stroke="currentColor" strokeWidth="1.5" />
        <rect x="2.5" y="11" width="6.5" height="6.5" stroke="currentColor" strokeWidth="1.5" />
        <rect x="11" y="11" width="6.5" height="6.5" stroke="currentColor" strokeWidth="1.5" />
      </svg>
    );
  }
  if (os === "android" || os === "ios") {
    return (
      <svg
        width={size}
        height={size}
        viewBox="0 0 20 20"
        fill="none"
        aria-hidden="true"
      >
        <rect x="5" y="2" width="10" height="16" rx="1.5" stroke="currentColor" strokeWidth="1.5" />
        <line x1="8.5" y1="15" x2="11.5" y2="15" stroke="currentColor" strokeWidth="1.5" />
      </svg>
    );
  }
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      aria-hidden="true"
    >
      <rect x="2.5" y="3.5" width="15" height="10" stroke="currentColor" strokeWidth="1.5" />
      <line x1="6.5" y1="16.5" x2="13.5" y2="16.5" stroke="currentColor" strokeWidth="1.5" />
      <line x1="10" y1="13.5" x2="10" y2="16.5" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function FileIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <path d="M4.5 2.5h7.5L15.5 6v11.5h-11V2.5z" stroke="currentColor" strokeWidth="1.5" />
      <path d="M12 2.5V6h3.5" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function FolderIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <path
        d="M2.5 4.5h5.2l1.8 2H17.5v9.5h-15V4.5z"
        stroke="currentColor"
        strokeWidth="1.5"
      />
    </svg>
  );
}

export function TextClipboardIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <rect x="4" y="4" width="12" height="13.5" stroke="currentColor" strokeWidth="1.5" />
      <path d="M7.5 2.5h5v3h-5v-3z" stroke="currentColor" strokeWidth="1.5" />
      <line x1="7" y1="9.5" x2="13" y2="9.5" stroke="currentColor" strokeWidth="1.5" />
      <line x1="7" y1="12.5" x2="11.5" y2="12.5" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function ShieldCheckIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <path
        d="M10 2.5L16.5 5v4.8c0 3.7-2.6 6.4-6.5 7.7-3.9-1.3-6.5-4-6.5-7.7V5L10 2.5z"
        stroke="currentColor"
        strokeWidth="1.5"
      />
      <path d="M7.2 10.2l2 2 3.8-4" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function QrIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <rect x="2.5" y="2.5" width="5.5" height="5.5" stroke="currentColor" strokeWidth="1.5" />
      <rect x="12" y="2.5" width="5.5" height="5.5" stroke="currentColor" strokeWidth="1.5" />
      <rect x="2.5" y="12" width="5.5" height="5.5" stroke="currentColor" strokeWidth="1.5" />
      <rect x="12" y="12" width="2" height="2" fill="currentColor" />
      <rect x="15.5" y="12" width="2" height="2" fill="currentColor" />
      <rect x="12" y="15.5" width="2" height="2" fill="currentColor" />
      <rect x="15.5" y="15.5" width="2" height="2" fill="currentColor" />
    </svg>
  );
}

export function RefreshIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <path d="M16 10a6 6 0 1 1-1.6-4.1" stroke="currentColor" strokeWidth="1.5" />
      <path d="M16 3.5v3h-3" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function CloseIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <line x1="5" y1="5" x2="15" y2="15" stroke="currentColor" strokeWidth="1.5" />
      <line x1="15" y1="5" x2="5" y2="15" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function AlertIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <path d="M10 3L17.5 16.5h-15L10 3z" stroke="currentColor" strokeWidth="1.5" />
      <line x1="10" y1="8" x2="10" y2="12" stroke="currentColor" strokeWidth="1.5" />
      <rect x="9.25" y="13.5" width="1.5" height="1.5" fill="currentColor" />
    </svg>
  );
}

export function CopyIcon({ size = 15, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <rect x="7" y="7" width="9.5" height="9.5" stroke="currentColor" strokeWidth="1.5" />
      <path d="M13 7V3.5H3.5V13H7" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function SendIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <path d="M10 13.5V3.5" stroke="currentColor" strokeWidth="1.5" />
      <path d="M6.2 7.2L10 3.5l3.8 3.7" stroke="currentColor" strokeWidth="1.5" />
      <path d="M3.5 13v3.5h13V13" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function ReceiveIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <path d="M10 3.5v10" stroke="currentColor" strokeWidth="1.5" />
      <path d="M6.2 9.8L10 13.5l3.8-3.7" stroke="currentColor" strokeWidth="1.5" />
      <path d="M3.5 13v3.5h13V13" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function HistoryIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <circle cx="10" cy="10" r="6.8" stroke="currentColor" strokeWidth="1.5" />
      <path d="M10 6.2v4.1l2.8 1.6" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function SettingsIcon({ size = 16, className }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      fill="none"
      className={className}
      aria-hidden="true"
    >
      <line x1="3" y1="5.5" x2="17" y2="5.5" stroke="currentColor" strokeWidth="1.5" />
      <rect x="6" y="3.8" width="3.4" height="3.4" fill="var(--surface)" stroke="currentColor" strokeWidth="1.5" />
      <line x1="3" y1="10" x2="17" y2="10" stroke="currentColor" strokeWidth="1.5" />
      <rect x="11" y="8.3" width="3.4" height="3.4" fill="var(--surface)" stroke="currentColor" strokeWidth="1.5" />
      <line x1="3" y1="14.5" x2="17" y2="14.5" stroke="currentColor" strokeWidth="1.5" />
      <rect x="7.5" y="12.8" width="3.4" height="3.4" fill="var(--surface)" stroke="currentColor" strokeWidth="1.5" />
    </svg>
  );
}

export function ThemeIcon({ dark, size = 16 }: { dark: boolean; size?: number }) {
  if (dark) {
    return (
      <svg width={size} height={size} viewBox="0 0 20 20" fill="none" aria-hidden="true">
        <circle cx="10" cy="10" r="3.5" stroke="currentColor" strokeWidth="1.5" />
        <line x1="10" y1="2.5" x2="10" y2="4.5" stroke="currentColor" strokeWidth="1.5" />
        <line x1="10" y1="15.5" x2="10" y2="17.5" stroke="currentColor" strokeWidth="1.5" />
        <line x1="2.5" y1="10" x2="4.5" y2="10" stroke="currentColor" strokeWidth="1.5" />
        <line x1="15.5" y1="10" x2="17.5" y2="10" stroke="currentColor" strokeWidth="1.5" />
      </svg>
    );
  }
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" fill="none" aria-hidden="true">
      <path
        d="M15.8 12.2A6.2 6.2 0 0 1 7.8 4.2a6.5 6.5 0 1 0 8 8z"
        stroke="currentColor"
        strokeWidth="1.5"
      />
    </svg>
  );
}
