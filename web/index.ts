/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The face of the ANC rack (MOIP → ANC): the ADG-40 generator and the ADR-40 receiver, and their clicks.
 *
 * The user asked for it (user, 2026-12-11: "an AnC data receiver module … and an anc data generator that
 * generates a meta data payload over SMPTE ST 2110-40 payloads … make two new modules").
 *
 * ADG-40, the generator:
 * - SEND: sends one ST 2110-40 packet each frame (lit: it sends). Discovery announces it over SAP.
 * - TC, CC, META, METERS, ART: what it carries: ATC timecode, CEA-608 captions, the metadata. METERS puts the L and R
 *   of the main meters in place of the caption and the metadata (user, 2026-12-12: "that should be a button called
 *   meters"). ART puts random moving ASCII art there (user, 2026-12-12: "a bunch of randome moving asci art as well").
 * - TC100 UTC: the timecode. It is always the TCG's (user, 2026-12-11: "this should always be the UTC 100 from the tcg").
 * - CAPTION, METADATA: what goes out. Click (tap) one to type into a box in its place (user, 2026-12-12: "in the
 *   caption and meta data I would like to be able to type into a box"). ENTER or a click elsewhere keeps the text.
 *   Escape keeps the old text. An empty METADATA sends the song that plays (user, 2026-12-11).
 *
 * ADR-40, the receiver:
 * - SOURCE: the stream that it takes: an ST 2110-40 stream that Discovery heard, or this Tap's own ADG-40. A click
 *   shows the list.
 * - RECEIVE: joins the stream. The lamp is green while packets come, and red on errors.
 * - TIMECODE, CAPTION, METADATA: what came.
 * - DID SDID: each DID / SDID that came, with its count. Its lamp is lit while it comes.
 * - SEQ, PAR, SUM: sequence gaps, parity errors and checksum errors.
 */

import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { dotName, dotRow, twoLines } from '../../src/views/xtm/lib/dot-name';
import { openDotMenu, dotMenuOpenFrom, closeDotMenu, type DotChoice } from '../../src/views/xtm/lib/dot-select';
import { anc } from './anc';

/** Escapes text for HTML. Why: names and captions come from the network. */
const esc = (v: unknown): string =>
  String(v ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]!));
/** The characters in a screen row. Why: the screens and art.rs use 16 columns. */
const COLS = 16;
/** Gives a caption or the metadata as two rows of the screen. Why: both screens show two rows. */
const two = (text: string): string => `<span class="anc-two">${rows(text).map((t) => (art(text) ? dotRow(t, COLS, 'yellow') : dotName(t || ' ', COLS, '', 'yellow'))).join('')}</span>`;
/** Tells if the text is an ART frame: two rows of 16 together, with spaces in the picture (art.rs). Why: art must not wrap at spaces. */
const art = (t: string): boolean => t.length === 2 * COLS && /\s{2}/.test(t);
/** Gives the two rows of a text: an ART frame cut at 16, else the text wrapped at words. Why: two() draws these rows. */
const rows = (t: string): [string, string] => (art(t) ? [t.slice(0, COLS), t.slice(COLS)] : twoLines(t, COLS));
/** The screens that take typed text: the field, its limit, the text when empty. Why: type() makes the box from it. */
const TYPED = { caption: { max: 32, empty: 'NONE' }, text: { max: 255, empty: 'THE SONG' } } as const;
/** A field that takes typed text. */
type Typed = keyof typeof TYPED;
/** The value of this Tap's own generator in the SOURCE list. Why: it has no Discovery key. */
const OWN = '@own';

/** Gives the HTML of a latching key. Why: each key of both modules has the same markup. */
function key(on: boolean, data: string, label: string, title: string, disabled = false): string {
  return `<button type="button" class="wbs-key${on ? ' active' : ''}" ${data} aria-pressed="${on}" title="${esc(title)}"${disabled ? ' disabled' : ''}>${label}</button>`;
}

/** Gives the HTML of the ADG-40. Why: render() draws it from the last reply. */
function genHtml(): string {
  const g = anc.a.gen, on = anc.online;
  const idle = on ? '' : ' ir-idle';
  const live = on && g.enable && !g.error;
  const tc = !on ? 'NO TAP' : g.enable && g.tc ? g.timecode || '--:--:--:--' : 'OFF';
  return `<section class="wbs-mod ir-mod anc-mod anc-gen" data-rack-units="2" style="--rack-units:2" aria-label="ADG-40 ANC generator">
    <div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>ADG-40</span></div>
    <div class="wbs-mod-does">ANC GENERATOR</div>
    <div class="wbs-mod-grp${idle}">
      <div class="anc-row"><i class="anc-lamp${live ? ' lit' : g.error ? ' bad' : ''}" title="${esc(g.error || (live ? `sending to ${g.dest}` : 'not sending'))}"></i>
        ${key(g.enable, 'data-anc-gen="enable"', 'SEND', g.enable ? `Sending ST 2110-40 to ${g.dest}, ${g.frames} frames: press to stop` : 'Send ST 2110-40 ancillary data, one packet a frame, announced over SAP')}</div>
    </div>
    <div class="wbs-mod-grp${idle}"><div class="wbs-keys" style="--wbs-keys:5">
      ${key(g.tc, 'data-anc-gen="tc"', 'TC', 'ATC timecode (ST 12-2, DID 60 / 60, line 9)')}
      ${key(g.cc, 'data-anc-gen="cc"', 'CC', 'CEA-608 captions in a CEA-708 CDP (DID 61 / 01, line 10)')}
      ${key(g.meta, 'data-anc-gen="meta"', 'META', 'The metadata: as typed, else the song playing (DID 50 / 01, line 11)')}
      ${key(g.meters, 'data-anc-gen="meters"', 'METERS', g.meters ? 'The L and R of the main meters in place of the caption and the metadata: press for the typed ones' : 'The L and R of the main meters (3 dB a block, −42…0 dBFS) in place of the caption and the metadata')}
      ${key(g.art, 'data-anc-gen="art"', 'ART', g.art ? 'Dancing ASCII in place of the caption and the metadata: press for the typed ones' : 'A string of dancing ASCII that moves around, in place of the caption and the metadata')}
    </div></div>
    <div class="wbs-mod-grp${idle}" data-title="TC100 UTC" title="TC100 UTC, the TCG's: ATC (DID 60 / 60, line 9), 100 packets a second">${dotName(tc, COLS, '', live && g.tc ? 'green' : 'red')}</div>
    <div class="wbs-mod-grp${idle}" data-title="CAPTION">
      <span class="anc-screen" data-anc-edit="caption" role="button" tabindex="0" title="${esc(`${g.caption || 'No caption'}: click to type the caption`)}">${two((g.art || g.meters) && g.cap_now ? g.cap_now : g.caption || 'NONE')}</span>
    </div>
    <div class="wbs-mod-grp${idle}" data-title="METADATA">
      <span class="anc-screen" data-anc-edit="text" role="button" tabindex="0" title="${esc(g.text ? `${g.text}: click to type the metadata` : g.song ? `${g.song}: the song playing, sent as metadata; click to type your own` : 'No song playing: click to type the metadata')}">${two((g.art || g.meters) && g.meta_now ? g.meta_now : g.text || g.song || 'NO SONG')}</span>
    </div>
  </section>`;
}

/** Gives the HTML of the ADR-40. Why: render() draws it from the last reply. */
function rxHtml(): string {
  const r = anc.a.rx, on = anc.online;
  const idle = on ? '' : ' ir-idle';
  const coming = on && r.enable && r.age_s >= 0 && r.age_s < 1.5;
  const errors = r.seq_gaps + r.parity_errors + r.checksum_errors + r.truncated + r.cdp_bad;
  const srcName = !on ? 'NO TAP' : r.src ? r.src_name || r.src : isOwn() ? 'ADG-40' : r.group ? `${r.group}` : 'NO SOURCE';
  const lampTitle = !r.enable ? 'not receiving' : coming ? `${r.pps} packets a second from ${r.from} (PT ${r.pt})${errors ? `, ${errors} errors` : ''}` : r.error || `nothing from ${r.group}:${r.port}`;
  const dids = r.dids.map((d) => {
    const lit = d.age_s >= 0 && d.age_s < 1.5;
    return `<div class="anc-did" title="${esc(`DID ${d.did} SDID ${d.sdid}: ${d.name}, line ${d.line}, ${d.count} packets`)}"><i class="anc-lamp${lit ? ' lit' : ''}"></i>${dotName(`${d.did.slice(2)}${d.sdid.slice(2)} ${d.name}`, COLS, '', lit ? 'green' : 'red')}</div>`;
  }).join('');
  const err = (n: number, label: string, title: string) => `<span class="anc-err${n ? ' bad' : ''}" title="${esc(`${title}: ${n}`)}"><i class="anc-lamp${n ? ' bad' : ''}"></i>${label}</span>`;
  return `<section class="wbs-mod ir-mod anc-mod anc-rx" data-rack-units="2" style="--rack-units:2" aria-label="ADR-40 ANC receiver">
    <div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>ADR-40</span></div>
    <div class="wbs-mod-does">ANC RECEIVER</div>
    <div class="wbs-mod-grp${idle}" data-title="SOURCE">
      <span class="anc-screen" data-anc-src role="button" tabindex="0" title="${esc(`${srcName} (${r.group}:${r.port}): click to pick an ST 2110-40 stream`)}">${dotName(srcName, COLS, '', coming ? 'green' : 'red')}</span>
    </div>
    <div class="wbs-mod-grp${idle}">
      <div class="anc-row"><i class="anc-lamp${coming ? (errors ? ' bad' : ' lit') : ''}" title="${esc(lampTitle)}"></i>
        ${key(r.enable, 'data-anc-rx="enable"', 'RECEIVE', r.enable ? 'Receiving: press to leave the stream' : 'Join the stream and read its ancillary data')}</div>
    </div>
    <div class="wbs-mod-grp${idle}" data-title="TIMECODE">${dotName(r.timecode || '--:--:--:--', COLS, '', coming && r.timecode ? 'green' : 'red')}</div>
    <div class="wbs-mod-grp${idle}" data-title="CAPTION">${two(r.caption)}</div>
    <div class="wbs-mod-grp${idle}" data-title="METADATA">${two(r.text)}</div>
    <div class="wbs-mod-grp anc-dids${idle}" data-title="DID SDID">${dids || dotName('NONE', COLS, '', 'red')}</div>
    <div class="wbs-mod-grp${idle}" data-title="ERRORS"><div class="anc-errs" data-anc-clear role="button" tabindex="0" title="Sequence gaps, parity and checksum errors: click to clear">
      ${err(r.seq_gaps, 'SEQ', 'RTP sequence gaps')}${err(r.parity_errors, 'PAR', 'parity errors (10-bit words)')}${err(r.checksum_errors + r.cdp_bad + r.truncated, 'SUM', 'checksum errors, bad CDPs, short payloads')}
    </div></div>
  </section>`;
}

/** Tells if the receiver takes this Tap's own generator. Why: SOURCE then shows ADG-40, not a group. */
function isOwn(): boolean {
  const { gen, rx } = anc.a;
  return !rx.src && ((rx.group === gen.group && rx.port === gen.port) || (rx.group === '127.0.0.1' && rx.port === gen.port));
}

/**
 * The ANC rack in the XTM: draws the two modules and handles their clicks.
 *
 * Why: the XTM mounts it on MOIP → ANC.
 */
export class AncView {
  constructor(private el: HTMLElement) {}

  /** Starts the poll, draws the rack and adds the click, key and API hover handlers. Why: the XTM calls it once. */
  build(): this {
    anc.onChange(() => this.render());
    anc.watch(this.el);
    this.render();
    this.el.addEventListener('click', (e) => this.click(e));
    this.el.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && (e.target as HTMLElement).matches('[role="button"]')) this.click(e); });
    registerApiHover((el) => this.apiOf(el));
    return this;
  }

  /** Draws the rack. It waits while a menu, a keyboard or a typed box is open. Why: a redraw must not close them. */
  private render(): void {
    if (document.querySelector('.dm-menu, .dm-kbd') || this.el.querySelector('.anc-type')) return;
    this.el.innerHTML = `<div class="wbs-bay ir-bay anc-bay">${genHtml()}${rxHtml()}</div>`;
  }

  /** Handles a click or a key on a key, a screen or SOURCE. Why: each control of the face acts through it. */
  private click(e: Event): void {
    if (!anc.online) return;
    const t = e.target as HTMLElement;
    const g = anc.a.gen;
    if (t.closest('.anc-type')) return;
    const gk = t.closest<HTMLElement>('[data-anc-gen]')?.dataset.ancGen as 'enable' | 'tc' | 'cc' | 'meta' | 'meters' | 'art' | undefined;
    if (gk) { anc.set({ gen: { [gk]: !g[gk] } }); return; }
    if (t.closest('[data-anc-rx="enable"]')) { anc.set({ rx: { enable: !anc.a.rx.enable } }); return; }
    if (t.closest('[data-anc-clear]')) { anc.set({ rx: { clear: true } }); return; }
    const edit = t.closest<HTMLElement>('[data-anc-edit]');
    if (edit) { this.type(edit, edit.dataset.ancEdit as Typed); return; }
    const src = t.closest<HTMLElement>('[data-anc-src]');
    if (src) {
      e.preventDefault();
      if (dotMenuOpenFrom(src)) { closeDotMenu(); return; }
      const r = anc.a.rx;
      const choices: DotChoice[] = [
        { value: OWN, label: 'ADG-40 (THIS TAP)', title: `${g.group}:${g.port}` },
        ...anc.a.sources.map((s) => ({ value: s.key, label: s.name, title: `${s.protocol} · ${s.key}` })),
      ];
      openDotMenu(src, choices, r.src || (isOwn() ? OWN : ''), (v) => {
        if (v === OWN) anc.set({ rx: { group: g.group, port: g.port, enable: true } });
        else anc.set({ rx: { src: v, enable: true } });
      }, undefined, 'ADR-40 source');
    }
  }

  /**
   * Puts a box to type in, in the place of the screen. On a touch screen, the on-screen keyboard comes up.
   * ENTER or a click elsewhere keeps the text.
   *
   * Why: the user asked to type the caption and the metadata into a box (user, 2026-12-12).
   */
  private type(screen: HTMLElement, field: Typed): void {
    const box = document.createElement('input');
    box.type = 'text';
    box.className = 'anc-type';
    box.maxLength = TYPED[field].max;
    box.value = anc.a.gen[field] ?? '';
    box.placeholder = TYPED[field].empty;
    box.spellcheck = false;
    box.autocomplete = 'off';
    box.setAttribute('enterkeyhint', 'done');
    box.setAttribute('aria-label', field === 'caption' ? 'ADG-40 caption' : 'ADG-40 metadata (empty: the song)');
    let done = false;
    const finish = (keep: boolean) => {
      if (done) return;
      done = true;
      const v = box.value;
      box.remove();
      if (keep && v !== (anc.a.gen[field] ?? '')) anc.set({ gen: { [field]: v } }); else this.render();
    };
    box.addEventListener('keydown', (e) => {
      e.stopPropagation();
      if (e.key === 'Enter') finish(true);
      else if (e.key === 'Escape') finish(false);
    });
    box.addEventListener('blur', () => finish(true));
    screen.replaceWith(box);
    box.focus();
    box.select();
  }

  /** Gives the API call of the control under the pointer, or null. Why: the API hover shows it (src/app/api-hover). */
  private apiOf(el: Element): ApiTarget | null {
    if (!this.el.contains(el)) return null;
    const h = el as HTMLElement;
    const g = anc.a.gen, r = anc.a.rx;
    const gen = 'ADG-40 ANC generator', rxm = 'ADR-40 ANC receiver';
    const gdoes = 'SMPTE ST 2110-40 ancillary data out: TC100 UTC timecode (the TCG\'s), CEA-608 captions, metadata (typed, else the song), moving ASCII art';
    const rdoes = 'SMPTE ST 2110-40 ancillary data in: what each DID / SDID carries, and its errors';
    const gk = h.dataset?.ancGen;
    if (gk) return { module: gen, does: gdoes, control: gk.toUpperCase(), value: String(g[gk as 'enable']), range: 'true | false', method: 'POST', path: '/api/anc', body: { gen: { [gk]: !g[gk as 'enable'] } }, read: `/api/anc → .gen.${gk}` };
    if (h.dataset?.ancEdit === 'caption') return { module: gen, does: gdoes, control: 'CAPTION', value: g.caption, range: 'up to 32 characters', method: 'POST', path: '/api/anc', body: { gen: { caption: g.caption } }, read: '/api/anc → .gen.caption' };
    if (h.dataset?.ancEdit === 'text') return { module: gen, does: gdoes, control: 'METADATA', value: g.text, range: 'up to 255 characters; empty = the song', method: 'POST', path: '/api/anc', body: { gen: { text: g.text } }, read: '/api/anc → .gen.text' };
    if (h.dataset?.ancRx === 'enable') return { module: rxm, does: rdoes, control: 'RECEIVE', value: String(r.enable), range: 'true | false', method: 'POST', path: '/api/anc', body: { rx: { enable: !r.enable } }, read: '/api/anc → .rx.enable' };
    if (h.dataset?.ancSrc !== undefined) return { module: rxm, does: rdoes, control: 'SOURCE', value: r.src || `${r.group}:${r.port}`, range: 'a Discovery key (.sources), or group + port', method: 'POST', path: '/api/anc', body: { rx: { src: r.src || '<key>' } }, read: '/api/anc → .rx.src' };
    return null;
  }
}
