/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The face of the M5040C ANC closed captioner, the fourth module of the ANC rack (MOIP → ANC).
 *
 * Why: the user asked for it (user, 2026-12-14: "build a rust audio to closed captions", "voice to text recognition over
 * time"). The other modules of the rack are in index.ts, which draws this one beside them.
 *
 * - INPUT: the MXL flow that it listens to (new: the main bus, the sound of the main meters), and its level lamp.
 * - CAPTION: speech to text on or off. SEND: the captions to the network too (ST 2110-40).
 * - MODEL and LANGUAGE: lists. A larger model hears better and works harder.
 * - The state: OFF, DOWNLOAD 42%, LOADING, LISTENING, WRITING, or the fault.
 * - CAPTIONS: the rows of the last five minutes, newest at the foot, each with the time it was said. Lit green when it
 *   came back as ANC. A press on CLEAR takes them away.
 */
import type { ApiTarget } from '../../src/app/api-hover';
import { dotName, setDotName } from '../../src/views/xtm/lib/dot-name';
import { openDotMenu, dotMenuOpenFrom, closeDotMenu, type DotChoice } from '../../src/views/xtm/lib/dot-select';
import { racks } from '../../src/audio/engine/racks';
import { captions } from './captions';
import type { CaptionRow } from './api-types';

/** The characters of a screen, of a time, and of a caption row (a CEA-608 row). */
const COLS = 16, TC_COLS = 8, ROW_COLS = 32;
/** The main bus: the sound of the main meters, and the INPUT of a new M5040C. */
const MAIN_BUS = 'wbs-flow-master-stereo';
/** The rows that the list keeps in the page. */
const ROWS = 24;
/** The names of the languages. Why: the Tap gives Whisper's codes. */
const LANG: Record<string, string> = { en: 'ENGLISH', fr: 'FRANCAIS', es: 'ESPANOL', de: 'DEUTSCH', it: 'ITALIANO', pt: 'PORTUGUES', nl: 'NEDERLANDS', sv: 'SVENSKA', pl: 'POLSKI', uk: 'UKRAINIAN', ja: 'JAPANESE', zh: 'CHINESE' };

/** Escapes text for HTML. */
const esc = (v: unknown): string => String(v ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]!));
/** The last error of a POST. */
let failed = '';

/** Gives the state in words: [text, colour]. */
function stateText(): [string, 'red' | 'green' | 'yellow'] {
  const c = captions.c;
  if (!c) return ['NO TAP', 'red'];
  if (c.state === 'download') return [`DOWNLOAD ${Math.round(c.progress * 100)}%`, 'yellow'];
  if (c.state === 'error') return ['ERROR', 'red'];
  if (c.enable && !c.src) return ['PICK AN INPUT', 'yellow'];
  return [c.state.toUpperCase(), c.state === 'off' ? 'red' : c.state === 'loading' ? 'yellow' : 'green'];
}

/** Gives the HTML of one caption row: the time that it was said, and the words. */
const rowHtml = (r: CaptionRow): string => `<div class="anc-log-row acc-row" title="${esc(`${r.tc} UTC: ${r.text}${r.heard ? ` (received as ANC ${(r.heard - r.end).toFixed(1)} s after its last word)` : ' (not received as ANC)'}`)}">${dotName(r.tc, TC_COLS, '', r.heard ? 'green' : 'red')}${dotName(r.text, ROW_COLS, '', r.heard ? 'green' : 'red')}</div>`;

/**
 * Draws the rows into the list: a new row comes at the foot, an old one goes from the top, and the others stay.
 * The list follows the newest row, but not while the user looks at the older ones.
 *
 * Why: before, each update built every row again and the module jiggled (user, 2026-12-14: "this jiggles when new info
 * comes in"). captionsHtml leaves the list empty, so patchRack does not touch the rows.
 */
export function captionsRows(host: HTMLElement): void {
  const log = host.querySelector<HTMLElement>('.acc-log');
  if (!log) return;
  const rows = captions.c?.rows.slice(-ROWS) ?? [];
  const now = rows.map((r) => `${r.seq}|${r.heard > 0}|${r.text}`);
  const els = Array.from(log.children) as HTMLElement[];
  if (els.length === Math.max(1, now.length) && (now.length ? now.every((k, i) => els[i].dataset.accRow === k) : els[0].dataset.accRow === 'none')) return;
  const foot = log.scrollHeight - log.scrollTop - log.clientHeight < 8;
  const had = new Map(els.map((e) => [e.dataset.accRow!, e]));
  const keep = new Set(now.length ? now : ['none']);
  for (const e of els) if (!keep.has(e.dataset.accRow!)) e.remove();
  const make = (k: string, html: string): HTMLElement => {
    const t = document.createElement('template');
    t.innerHTML = html;
    const e = t.content.firstElementChild as HTMLElement;
    e.dataset.accRow = k;
    return e;
  };
  if (!now.length) { if (!had.has('none')) log.append(make('none', dotName('NO CAPTIONS', TC_COLS + ROW_COLS, '', 'red'))); return; }
  now.forEach((k, i) => {
    const e = had.get(k) ?? make(k, rowHtml(rows[i]));
    if (log.children[i] !== e) log.insertBefore(e, log.children[i] ?? null);
  });
  if (foot || !els.length) log.scrollTop = log.scrollHeight;
}

/** Gives the HTML of the M5040C. */
export function captionsHtml(): string {
  const c = captions.c;
  const key = (on: boolean, k: string, label: string, title: string) =>
    `<button type="button" class="wbs-key${on ? ' active' : ''}" data-acc="${k}" aria-pressed="${on}" title="${esc(title)}">${label}</button>`;
  const hears = !!c && c.enable && c.dbfs > -50;
  const fault = failed || c?.error || '';
  const live = !!c && c.enable && !!c.src && (c.state === 'listening' || c.state === 'writing');
  const [st, ink] = stateText();
  const model = c?.models.find((m) => m.size === c.size);
  const rows = c?.rows.length ?? 0;
  return `<section class="wbs-mod ir-mod anc-mod anc-acc" data-rack-units="3" style="--rack-units:3" aria-label="M5040C ANC closed captioner">
    <div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>M5040C</span></div>
    <div class="wbs-mod-does">CLOSED CAPTIONS</div>
    <div class="acc-set${c ? '' : ' ir-idle'}">
      <div class="wbs-mod-grp" data-title="INPUT"><div class="anc-row"><i class="anc-lamp${hears ? ' lit' : ''}" title="${c ? `${c.dbfs} dBFS` : ''}"></i>
        <span class="anc-screen" data-acc="src" role="button" tabindex="0" title="${esc(c ? `${c.src_label || c.src || 'No input'}: click to pick what it listens to` : '')}">${dotName(c ? c.src_label || c.src || 'NO INPUT' : 'NO TAP', COLS, '', hears ? 'green' : 'red')}</span></div></div>
      <div class="wbs-mod-grp" data-title="${st === 'OFF' ? 'SPEECH TO TEXT' : 'WHISPER'}"><div class="anc-row"><i class="anc-lamp${fault ? ' bad' : live ? ' lit' : ''}" title="${esc(fault || (c ? `${c.lag_s} s from the last word to the text${c.dropped ? `, ${c.dropped} phrases lost: take a smaller model` : ''}` : ''))}"></i>
        <span data-acc-state>${dotName(fault && c?.state !== 'download' ? fault : st, COLS, '', fault ? 'red' : ink)}</span></div></div>
      <div class="wbs-mod-grp" data-title="MODEL"><span class="anc-screen" data-acc="size" role="button" tabindex="0" title="A larger model hears better and works harder">${dotName(c ? `${c.size} ${model?.here ? '' : `${model?.mb} MB`}`.trim() : ' ', COLS, '', 'red')}</span></div>
      <div class="wbs-mod-grp" data-title="LANGUAGE"><span class="anc-screen" data-acc="lang" role="button" tabindex="0" title="The language that is spoken">${dotName(c ? LANG[c.lang] ?? c.lang : ' ', COLS, '', 'red')}</span></div>
      <div class="wbs-mod-grp"><div class="wbs-keys" style="--wbs-keys:1">${key(!!c?.enable, 'enable', 'CAPTION', c?.enable ? 'Writing what is said: press to stop' : `Write what is said, on this machine${model && !model.here ? `. The first time it downloads the model (${model.mb} MB)` : ''}`)}</div></div>
      <div class="wbs-mod-grp"><div class="wbs-keys" style="--wbs-keys:1">${key(!!c?.send, 'send', 'SEND', c?.refused || (c?.send ? `Sending ST 2110-40 to ${c.dest}: press to stop` : `Send the captions to the network too, ST 2110-40 to ${c?.dest ?? ''}`))}</div></div>
    </div>
    <div class="wbs-mod-grp anc-log acc-log${c ? '' : ' ir-idle'}" data-title="CAPTIONS UTC"></div>
    <div class="wbs-mod-grp${c ? '' : ' ir-idle'}"><div class="wbs-keys" style="--wbs-keys:1"><button type="button" class="wbs-key" data-acc="clear" title="Take the captions away, here and on the loudness chart"${rows ? '' : ' disabled'}>CLEAR</button></div></div>
  </section>`;
}

/** Sends a change and shows its error. */
function send(change: Parameters<typeof captions.set>[0], draw: () => void): void {
  void captions.set(change).then((e) => { failed = e; draw(); });
}

/** Handles a click on the M5040C. Gives true when it was one. */
export function captionsClick(e: Event, draw: () => void): boolean {
  const el = (e.target as HTMLElement).closest<HTMLElement>('[data-acc]');
  const c = captions.c;
  if (!el) return false;
  if (!c) return true;
  const k = el.dataset.acc!;
  // CAPTION with no INPUT takes the main bus. Why: else it says LISTENING and hears nothing (user, 2026-12-14).
  if (k === 'enable' && !c.enable && !c.src) { send({ enable: true, src: MAIN_BUS }, draw); return true; }
  if (k === 'enable' || k === 'send') { send({ [k]: !c[k] }, draw); return true; }
  if (k === 'clear') { send({ clear: true }, draw); return true; }
  e.preventDefault();
  if (dotMenuOpenFrom(el)) { closeDotMenu(); return true; }
  let choices: DotChoice[];
  if (k === 'src') {
    choices = [{ value: '', label: 'NO INPUT' }, ...racks.flows.filter((f) => f.id !== c.audio_flow)
      .map((f) => ({ value: f.id, label: `${f.label || f.id}${f.channels ? ` (${f.channels})` : ''}`, title: `${f.id} · ${f.rate / 1000} kHz` }))];
  } else if (k === 'size') {
    choices = c.models.map((m) => ({ value: m.size, label: `${m.size.toUpperCase()} ${m.mb} MB${m.here ? '' : ' DOWNLOAD'}`, title: m.here ? 'On this machine' : 'Downloaded from huggingface.co when CAPTION is on' }));
  } else {
    choices = c.langs.map((l) => ({ value: l, label: LANG[l] ?? l.toUpperCase() }));
  }
  const now = k === 'src' ? c.src : k === 'size' ? c.size : c.lang;
  openDotMenu(el, choices, now, (v) => send({ [k]: v }, draw), undefined, `M5040C ${k === 'src' ? 'input' : k === 'size' ? 'model' : 'language'}`);
  return true;
}

/** Gives the API call of an M5040C control, for the API hover. */
export function captionsApi(h: HTMLElement): ApiTarget | null {
  const k = h.dataset?.acc, c = captions.c;
  if (!k || !c) return null;
  const module = 'M5040C ANC closed captioner', does = 'Speech to text on this machine (Whisper): each row an ANC record with the time it was said (DID 50 / SDID 02) and CEA-608 (61 / 01)';
  const to = (control: string, value: string, range: string, body: unknown): ApiTarget => ({ module, does, control, value, range, method: 'POST', path: '/api/captions', body, read: `/api/captions → .${k}` } as ApiTarget);
  if (k === 'enable') return to('CAPTION', String(c.enable), 'true | false', { enable: !c.enable });
  if (k === 'send') return to('SEND', String(c.send), 'true | false', { send: !c.send });
  if (k === 'src') return to('INPUT', c.src, 'an MXL flow id; "" nothing', { src: c.src });
  if (k === 'size') return to('MODEL', c.size, 'tiny | base | small', { size: c.size });
  if (k === 'lang') return to('LANGUAGE', c.lang, c.langs.join(' | '), { lang: c.lang });
  return to('CLEAR', `${c.rows.length} rows`, 'true', { clear: true });
}

/** Writes only what moves between two draws. Why: the DOWNLOAD count goes on while a menu is open. */
export function captionsTick(host: HTMLElement): void {
  const el = host.querySelector('[data-acc-state] .dm-name');
  const [t, ink] = stateText();
  if (el && captions.c?.state === 'download') setDotName(el, t, COLS, ink);
}
