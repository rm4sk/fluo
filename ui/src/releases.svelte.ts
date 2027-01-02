import { invoke } from "@tauri-apps/api/core";

type Release = { version: string; newer: boolean; title: string; notes: string };
type Preferences = { enabled: boolean; last_check: string | null; skipped: string | null };
type Change = { startup: boolean } | { skip: string | null };

class Releases {
  preferences = $state.raw<Preferences>();
  result = $state.raw<Release | null>();
  checking = $state(false);
  saving = $state(false);
  issue = $state("");
  notice = $state("");
  private generation = 0;
  private timer?: number;

  async configure(change?: Change) {
    if (this.saving) return;
    const generation = this.generation;
    this.saving = true;
    this.issue = "";
    try {
      const current = await invoke<Preferences>("release_preferences", { change: change ?? null });
      if (generation !== this.generation) return;
      this.preferences = current;
      if (!current.enabled || current.skipped === this.notice) this.notice = "";
    } catch (e) {
      if (generation === this.generation) this.issue = String(e);
    } finally {
      if (generation === this.generation) this.saving = false;
    }
  }

  async check(startup = false) {
    if (this.checking || this.saving) return;
    const generation = this.generation;
    this.checking = true;
    if (!startup) {
      this.issue = "";
      this.result = undefined;
    }
    try {
      const release = await invoke<Release | null>("check_official_release", { startup });
      if (generation !== this.generation) return;
      if (!startup || release) this.result = release;
      if (startup && release?.newer) this.notice = release.version;
      await this.configure();
    } catch (e) {
      if (!startup && generation === this.generation) this.issue = String(e);
    } finally {
      if (generation === this.generation) this.checking = false;
    }
  }

  start() {
    this.timer = window.setTimeout(() => void this.check(true), 20_000);
  }

  reset() {
    window.clearTimeout(this.timer);
    this.generation++;
    this.checking = this.saving = false;
    this.notice = this.issue = "";
    this.preferences = this.result = undefined;
  }
}

export const releases = new Releases();
