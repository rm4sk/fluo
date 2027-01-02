export type Plan = { enabled: boolean; days: number; keep: number; screenshots: boolean };
export type BackupPreferences = {
  plan: Plan;
  needs_confirmation: boolean;
  custom: boolean;
  folder: string;
  last: string | null;
};
export type BackupRun = {
  enabled: boolean;
  deferred?: boolean;
  last?: string | null;
  created?: { path: string; retained_errors: number };
  error?: string;
};

export function backupProblem(reason: string, tr: (key: string) => string) {
  if (reason === "Недостаточно места для резервной копии. Освободите место на диске и повторите попытку.") return tr(reason);
  const known = /^Недостаточно места на диске\. Освободите ещё хотя бы (\d+) МиБ\.$/.exec(reason);
  return known ? tr("Недостаточно места на диске. Освободите ещё хотя бы {size} МиБ.").replace("{size}", known[1]) : reason;
}

export function validPlan(p: Plan) {
  return (
    Number.isInteger(p.days) &&
    p.days >= 1 &&
    p.days <= 365 &&
    Number.isInteger(p.keep) &&
    p.keep >= 1 &&
    p.keep <= 100
  );
}

export function backupDelay(run: BackupRun) {
  if (!run.enabled) return 0;
  return run.deferred ? 60_000 : 3_600_000;
}

// A pending IPC reply belongs to the profile that started it. Do not use it to
// re-arm an old schedule when the settings change or the library is restored.
export class BackupChecks {
  private timer?: number;
  private revision = 0;
  private run: () => Promise<BackupRun>;
  private report: (result: BackupRun) => void;
  private clock: Pick<Window, "clearTimeout" | "setTimeout">;

  constructor(run: () => Promise<BackupRun>, report: (result: BackupRun) => void, clock = window) {
    this.run = run;
    this.report = report;
    this.clock = clock;
  }
  stop() {
    this.revision++;
    this.clock.clearTimeout(this.timer);
    this.timer = undefined;
  }
  async refresh() {
    this.stop();
    const revision = this.revision;
    let result: BackupRun;
    try {
      result = await this.run();
    } catch (e) {
      result = { enabled: true, error: String(e) };
    }
    if (revision !== this.revision) return;
    this.report(result);
    const ms = backupDelay(result);
    if (ms > 0)
      this.timer = this.clock.setTimeout(() => {
        if (revision === this.revision) void this.refresh();
      }, ms);
  }
}
