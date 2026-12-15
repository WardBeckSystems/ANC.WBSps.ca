/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The state of the ACC-40 closed captioner: the poll of GET /api/captions and the POSTs. The Ward-Beck Audio Tap runs
 * it (rust/captions in this repo): speech to text, each row a timed ANC record.
 *
 * Why a separate file: two parts of the XTM read it, the ACC-40 face (captions-face.ts) and the overlay of the
 * loudness chart (Loudness.WBSps.ca/web/dbfs/caption-marks.ts). One poll serves both, and only while one of them shows:
 * twice a second while the captioner is on, each 4 s while it is off.
 */
import { isShown } from '../../src/modules/visible-loop';
import { tapBase } from '../../src/core/tap-base';
import type { Captions, CaptionRow, CaptionsPost } from './api-types';

/** The time between two polls: the captioner on, off, and no Tap (or a Tap without it), in ms. */
const ON_MS = 500, OFF_MS = 4000, GONE_MS = 15000;

/** A row with the time when this page first saw its reception. Why: the overlay fades it in from then. */
export interface SeenRow extends CaptionRow { seenMs: number }

/** The last reply of the Tap, the poll and the listeners. */
class CaptionState {
  c: Captions | null = null;
  /** The rows received as ANC (all rows when this Tap has no MXL library), oldest first. */
  received: SeenRow[] = [];
  /** The Tap clock minus the browser clock, in ms. */
  private skewMs = 0;
  private seen = new Map<number, number>();
  private shownBy: Element[] = [];
  private listeners = new Set<() => void>();
  private shape = '';
  private timer = 0;
  private first = true;

  /** Adds a listener for a change of the state; gives the function that removes it. */
  onChange(cb: () => void): () => void { this.listeners.add(cb); return () => this.listeners.delete(cb); }

  /** Polls while `el` shows ("lazy off screen"). */
  watch(el: Element): void {
    this.shownBy.push(el);
    if (!this.timer) void this.tick();
  }

  /** One turn of the poll, and the next one. */
  private async tick(): Promise<void> {
    const on = this.shownBy.some((e) => isShown(e));
    if (on) await this.poll();
    this.timer = window.setTimeout(() => void this.tick(), !on || this.c?.enable ? ON_MS : this.c ? OFF_MS : GONE_MS);
  }

  /** Gets GET /api/captions once. */
  async poll(): Promise<void> {
    try {
      const r = await fetch(`${tapBase()}/api/captions`, { cache: 'no-store' });
      if (!r.ok) throw new Error(String(r.status));
      this.take(await r.json());
    } catch {
      if (this.c) { this.c = null; this.received = []; this.shape = ''; this.emit(); }
    }
  }

  /** Takes a reply. Why: the poll and each POST give one. */
  private take(c: Captions): void {
    const now = Date.now();
    this.c = c;
    this.skewMs = c.now_ms - now;
    const rows = c.rows.filter((r) => r.heard > 0 || !c.mxl);
    const seen = new Map<number, number>();
    // A row that was there before this page looked is not new: it does not fade in.
    for (const r of rows) seen.set(r.seq, this.seen.get(r.seq) ?? (this.first ? 0 : now));
    this.first = false;
    this.seen = seen;
    this.received = rows.map((r) => ({ ...r, seenMs: seen.get(r.seq)! }));
    const { now_ms: _now, ...rest } = c;
    const shape = JSON.stringify(rest);
    if (shape !== this.shape) { this.shape = shape; this.emit(); }
  }

  /** Calls each listener. */
  private emit(): void { this.listeners.forEach((cb) => cb()); }

  /** Gives a time of the Tap (unix seconds) on the browser's clock, in ms. Why: the chart places a row with it. */
  localMs(at: number): number { return at * 1000 - this.skewMs; }

  /** Sends a change; the face shows it when the Tap answers. Gives the error text, or ''. */
  async set(change: CaptionsPost): Promise<string> {
    try {
      const r = await fetch(`${tapBase()}/api/captions`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(change) });
      const j = await r.json();
      if (!r.ok || !Array.isArray(j.rows)) return String(j.error ?? r.status);
      this.take(j);
      window.clearTimeout(this.timer);
      this.timer = window.setTimeout(() => void this.tick(), ON_MS);
      return '';
    } catch { return 'NO TAP'; }
  }
}

/** The one state of the captioner. */
export const captions = new CaptionState();
