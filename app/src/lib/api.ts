// Typed bridge to the Rust side. Shapes mirror compress-core / src-tauri serde output.

import { invoke } from "@tauri-apps/api/core";

export type OutputFormat = "same" | "jpeg" | "png" | "webp" | "avif";
/** What a job does; `compress` ignores bounds, `resize` ignores the quality setting. */
export type Mode = "both" | "compress" | "resize";
export type ConflictPolicy = "overwrite" | "skip" | "rename";
export type Preset = "light" | "balanced" | "aggressive";
/** `custom` = free quality value; stored explicitly (see settings.rs). */
export type PresetChoice = Preset | "custom";
export type Language = "auto" | "en" | "id";
export type SkipReason = "unsupported" | "animated" | "multi_page" | "exists" | "cancelled";

export const PRESET_QUALITY: Record<Preset, number> = {
  light: 85,
  balanced: 70,
  aggressive: 50,
};

export interface Resize {
  max_width?: number | null;
  max_height?: number | null;
}

/** Bounds for one input (file, or everything in a folder), replacing the job-wide ones. */
export interface ResizeOverride {
  path: string;
  resize: Resize;
}

export interface Options {
  mode: Mode;
  quality: number;
  output_format: OutputFormat;
  recursive: boolean;
  resize: Resize;
  keep_metadata: boolean;
  out_dir_name: string;
  on_conflict: ConflictPolicy;
  jobs?: number | null;
  avif_speed: number;
}

export interface Settings {
  options: Options;
  preset: PresetChoice;
  language: Language;
}

export type Outcome =
  | {
      status: "compressed";
      before: number;
      after: number;
      larger_than_source: boolean;
      resized: { from: [number, number]; to: [number, number] } | null;
    }
  | { status: "kept_original"; size: number }
  | { status: "skipped"; reason: SkipReason }
  | { status: "failed"; error: string };

export interface Summary {
  total: number;
  compressed: number;
  kept_original: number;
  skipped: number;
  failed: number;
  bytes_before: number;
  bytes_after: number;
  elapsed_ms: number;
  cancelled: boolean;
}

export type CoreEvent =
  | { event: "started"; total: number }
  | { event: "file_started"; index: number; source: string }
  | {
      event: "file_done";
      index: number;
      source: string;
      destination: string | null;
      outcome: Outcome;
    }
  | { event: "finished"; summary: Summary };

export interface PlannedItem {
  index: number;
  source: string;
  destination: string | null;
  size: number;
  skip: SkipReason | null;
}

export type JobMessage =
  | { kind: "input_error"; path: string; error: string }
  | { kind: "planned"; items: PlannedItem[] }
  | { kind: "core"; event: CoreEvent };

export interface IntegrationStatus {
  supported: boolean;
  installed: boolean;
  outdated: boolean;
  targets: string[];
}

export const JOB_EVENT = "job";
export const QUICK_BATCH_EVENT = "quick-batch";

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  startJob: (paths: string[], options: Options, resizeOverrides: ResizeOverride[]) =>
    invoke<void>("start_job", { paths, options, resizeOverrides }),
  cancelJob: () => invoke<void>("cancel_job"),
  isJobRunning: () => invoke<boolean>("is_job_running"),
  takeQuickBatch: () => invoke<string[]>("take_quick_batch"),
  showMainWindow: () => invoke<void>("show_main_window"),
  integrationStatus: () => invoke<IntegrationStatus>("integration_status"),
  integrationInstall: () => invoke<IntegrationStatus>("integration_install"),
  integrationUninstall: () => invoke<IntegrationStatus>("integration_uninstall"),
};

/** Writes to the backend log (visible with RUST_LOG=compress_images_app=debug). */
export function uiLog(level: "debug" | "warn" | "error", message: string): void {
  void invoke("log_from_ui", { level, message }).catch(() => {});
}

export function hasBounds(r: Resize | undefined): boolean {
  return r?.max_width != null || r?.max_height != null;
}

export function validBounds(r: Resize): boolean {
  return (r.max_width ?? 1) >= 1 && (r.max_height ?? 1) >= 1;
}

/** Value of a pixel input; empty or unparsable means "no limit". */
export function parsePixels(raw: string): number | null {
  const n = Number.parseInt(raw.trim(), 10);
  return Number.isNaN(n) ? null : n;
}

/// Mirrors `Options::validate` so the UI can explain problems before saving.
export function validateOptions(o: Options): "out_dir_name" | "resize" | null {
  const n = o.out_dir_name;
  if (!n || n === "." || n === ".." || /[\\/]/.test(n) || n.trim() !== n) return "out_dir_name";
  if (!validBounds(o.resize)) return "resize";
  return null;
}
