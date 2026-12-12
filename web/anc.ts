/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * ANC, run by the Ward-Beck Audio Tap (this repo's rust/, /api/anc): the ADG-40 generator and the ADR-40 receiver of
 * SMPTE ST 2110-40 ancillary data. Polled twice a second while the rack shows.
 */

import { ShownTimer } from '../../src/modules/visible-loop';

const DAEMON = 'http://localhost:8467';

export interface AncGen {
  enable: boolean; name: string; caption: string; song: string; text: string; art: boolean; art_names: string; cap_now: string; meta_now: string;
  rate: string; tc: boolean; cc: boolean; meta: boolean;
  group: string; port: number; frames: number; timecode: string; error: string; dest: string;
}
export interface AncDid { did: string; sdid: string; name: string; count: number; line: number; age_s: number }
export interface AncRx {
  enable: boolean; src: string; src_name: string; group: string; port: number; fps: number; packets: number; anc: number; pps: number;
  seq_gaps: number; parity_errors: number; checksum_errors: number; truncated: number; not_anc: number; cdp_bad: number;
  from: string; pt: number; age_s: number; timecode: string; caption: string; text: string; error: string; dids: AncDid[];
}
export interface AncSource { key: string; name: string; protocol: string }
export interface Anc { gen: AncGen; rx: AncRx; sources: AncSource[] }

export const fresh = (): Anc => ({
  gen: { enable: false, name: '', caption: '', song: '', text: '', art: false, art_names: '', cap_now: '', meta_now: '', rate: 'TC100 UTC', tc: true, cc: true, meta: true, group: '', port: 5040, frames: 0, timecode: '', error: '', dest: '' },
  rx: { enable: false, src: '', src_name: '', group: '', port: 5040, fps: 100, packets: 0, anc: 0, pps: 0, seq_gaps: 0, parity_errors: 0, checksum_errors: 0, truncated: 0, not_anc: 0, cdp_bad: 0, from: '', pt: 0, age_s: -1, timecode: '', caption: '', text: '', error: '', dids: [] },
  sources: [],
});

class AncState {
  a: Anc = fresh();
  online = false;
  private listeners = new Set<() => void>();
  private shape = '';
  private timer = new ShownTimer(500, () => void this.poll());
  private busy = false;

  onChange(cb: () => void): () => void { this.listeners.add(cb); return () => this.listeners.delete(cb); }
  private emit(): void { this.listeners.forEach((cb) => cb()); }
  watch(el: Element): void { this.timer.watch(el); }

  async poll(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    try {
      this.a = await (await fetch(`${DAEMON}/api/anc`, { cache: 'no-store' })).json();
      this.online = true;
    } catch {
      if (this.online) { this.online = false; this.a = fresh(); this.shape = ''; this.emit(); }
      return;
    } finally { this.busy = false; }
    const shape = JSON.stringify(this.a);
    if (shape !== this.shape) { this.shape = shape; this.emit(); }
  }

  /** Send a change to the generator or the receiver; shown at once. */
  set(change: { gen?: Partial<AncGen>; rx?: Partial<AncRx> & { clear?: boolean } }): void {
    if (!this.online) return;
    if (change.gen) Object.assign(this.a.gen, change.gen);
    if (change.rx) Object.assign(this.a.rx, change.rx);
    this.shape = '';
    this.emit();
    void fetch(`${DAEMON}/api/anc`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(change) })
      .then(async (r) => { if (r.ok) this.a = await r.json(); })
      .catch(() => {})
      .finally(() => { this.shape = ''; void this.poll(); });
  }
}

export const anc = new AncState();
