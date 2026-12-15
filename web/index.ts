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
 *
 * ADC-40, the ANC chat room (ANC.WBSps.ca#1): me and five talkers, other people (owner, 2026-12-14: "each seat is set
 * by an ANC address, or by a pointer to a flow to read, and shows that person's lines"; "every line is typed"; a line
 * goes on the wire as ANC metadata, its SENDER, SEQ, TIME, NAME and TEXT fields).
 * - CHAT: the room on (lit: it sends my presence and listens on the seats). Saying a line turns it on.
 * - MXL: each talker's lines also written as an MXL data flow (video/smpte291): mine and each network seat's. Its
 *   lamp is green while it writes, and dark when libmxl is not loaded (the room then works over the network alone).
 * - SEAT: a setting ring (BACK / NEXT, a click on its screen gives the list): ME, then SEAT 2 … 6. It picks the row
 *   that ADDRESS shows. A click on a row picks it too; the picked row glows.
 * - ADDRESS: the picked seat's address on a red screen: '<group>:<port>' (an ANC address) or 'MXL:<flow id>' (a
 *   pointer to a flow), and on the second row the person it keeps ('/<sender>', else ANY TALKER). A click opens the
 *   dot keyboard to type it; ENTER sets the seat, an empty address or NONE empties it. On ME it shows my own address
 *   in green, the one to give the other people.
 * - Row 1 (me): my name on yellow, my last line. A click on the line opens the dot keyboard to type a line; ENTER
 *   says it at once. A click on the name opens the keyboard to rename me.
 * - Rows 2-6 (the talkers): each talker's name on yellow, a lamp (lit when a line came in the last few seconds) and
 *   the last line. A click on the name types the seat's label. A click on the row gives the list: NONE, TYPE AN
 *   ADDRESS, THIS TAP, an ST 2110-40 stream that Discovery heard, an MXL data flow on this machine.
 * - Under the rows: the transcript, oldest first: each line's time (the sender's TIME, as TC100 UTC), who and what.
 *   The Tap logs every line.
 */

import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { dotName, dotRow, twoLines } from '../../src/views/xtm/lib/dot-name';
import { openDotMenu, dotMenuOpenFrom, closeDotMenu, type DotChoice } from '../../src/views/xtm/lib/dot-select';
import { openDotKeyboard } from '../../src/views/xtm/lib/dot-keyboard';
import { stepHtml, paintStep, stepScreenClick, type StepOpt } from '../../src/views/xtm/lib/dot-step';
import { patchRack } from '../../src/modules/rack-patch';
import { racks } from '../../src/audio/engine/racks';
import { captionsHtml, captionsClick, captionsApi, captionsTick, captionsRows } from './captions-face';
import { captions } from './captions';
import { anc, say, setSeat, SEATS, type ChatSeat } from './anc';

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
/** The value of TYPE AN ADDRESS in a seat's list. Why: it opens the keyboard instead of setting a source. */
const TYPE = '#type';
/** The characters of a name on the room's yellow labels. Why: a user label is 8 characters (yellow-user-labels). */
const NAME_COLS = 8;
/** The characters of a line on a room row. */
const LINE_COLS = 20;
/** The characters that the keyboard takes for a line: two rows of the transcript. */
const LINE_MAX = 40;
/** The seconds that a seat's lamp stays lit after a line. */
const LIT_S = 5;
/** The transcript lines that the face shows. */
const LOG_ROWS = 12;
/** The characters of an address on the keyboard: an MXL flow id (36) with 'MXL:' and '/<sender>'. */
const ADDR_MAX = 52;
/** The characters of a row of the ADDRESS screen: an ANC address with its port, or most of an MXL flow id. */
const ADDR_COLS = 24;
/** The row of the room that SEAT and ADDRESS show: 0 = me, 1-5 = the talkers' seats. Why: the face's own choice, not the Tap's. */
let picked = 0;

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

/** Gives one row of the room: the lamp, the yellow name and the last line. The picked row glows. Why: chatHtml() draws six of them. */
function seatRow(i: number, name: string, line: string, lit: boolean, live: boolean, title: string): string {
  const me = i === 0;
  const nameAttrs = me ? ' data-anc-me="name" role="button" tabindex="0" title="My name: click to rename"' : ` data-anc-seat-name="${i - 1}" role="button" tabindex="0" title="Seat ${i + 1}'s label: click to type it"`;
  return `<div class="anc-seat${me ? ' anc-me' : ''}${i === picked ? ' anc-picked' : ''}" ${me ? 'data-anc-pick="0"' : `data-anc-seat="${i - 1}" role="button" tabindex="0"`} title="${esc(title)}">
    <i class="anc-lamp anc-seat-lamp${lit ? ' lit' : ''}"></i>
    <span class="anc-screen anc-seat-name"${nameAttrs}>${dotName(name || (me ? 'ME' : '—'), NAME_COLS, '', 'yellow')}</span>
    <span class="anc-screen anc-seat-line"${me ? ' data-anc-me="line" role="button" tabindex="0" title="Click to type a line"' : ''}>${dotName(line || ' ', LINE_COLS, '', lit || (me && live) ? 'green' : 'red')}</span>
  </div>`;
}

/** Gives the two rows of an address: the place (group:port, MXL:<flow id>, THIS TAP) and the person ('/<sender>' → ANY TALKER when none). */
function addrRows(addr: string): [string, string] {
  if (!addr) return ['NONE', ''];
  const m = /^(.*)\/([0-9A-Fa-f]{1,8})$/.exec(addr);
  const [base, who] = m ? [m[1]!, m[2]!.toUpperCase().padStart(8, '0')] : [addr, ''];
  const place = base === OWN ? 'THIS TAP' : base.replace(/^mxl:/i, 'MXL:').toUpperCase();
  return [place, who ? `/${who}` : 'ANY TALKER'];
}

/** The SEAT ring's states: ME, then SEAT 2 … 6 with each seat's name on the second row. Why: paintStep and the list read it. */
function seatOpts(): StepOpt[] {
  const c = anc.a.chat;
  return [
    ['0', 'ME', `Me, ${c.name}: my address ${c.addr}`, ['ME', c.name.slice(0, 8)]],
    ...c.seats.map((s, i): StepOpt => [String(i + 1), `SEAT ${i + 2}`, s.addr ? `${s.shown || 'TALKER'} · ${s.addr}` : 'empty', [`SEAT ${i + 2}`, (s.kind ? s.shown || 'TALKER' : 'EMPTY').slice(0, 8)]]),
  ];
}

/** Gives the HTML of the ADC-40. Why: render() draws it from the last reply. */
function chatHtml(): string {
  const c = anc.a.chat, on = anc.online;
  const idle = on ? '' : ' ir-idle';
  const live = on && c.enable && !c.error && !c.refused;
  const meLit = live && c.lines.some((l) => l.seat === 0 && Date.now() / 1000 - l.at < LIT_S);
  const where = (s: ChatSeat) => s.kind === 'mxl' ? `MXL ${s.mxl_flow || s.src.slice(4)}` : `${s.group}:${s.port}${s.mxl_flow ? `, written to MXL ${s.mxl_flow}` : ''}`;
  const seatTitle = (s: ChatSeat, i: number) => !s.kind ? `Seat ${i + 2}: empty, click to set it by an address or a pick`
    : `${s.shown || s.src_name || s.group} (${s.addr}; ${where(s)}), ${s.lines} lines${s.error ? `, ${s.error}` : ''}: click to set another talker`;
  const rows = [
    seatRow(0, on ? c.name : 'NO TAP', c.line, meLit, live, `Me, ${c.name}: my address ${c.addr || '-'}, sending to ${c.dest || 'the room'}`),
    ...c.seats.map((s, i) => seatRow(i + 1, s.kind ? s.shown || 'TALKER' : '', s.last_line, c.enable && s.line_age_s >= 0 && s.line_age_s < LIT_S, live, seatTitle(s, i))),
  ].join('');
  // Oldest first, each line with its time (the sender's TIME as TC100 UTC, to the second) and its sender.
  const log = c.lines.slice(-LOG_ROWS).map((l) => {
    const who = (l.name || '?').slice(0, NAME_COLS);
    const ink = l.seat === 0 ? 'green' : 'red';
    return `<div class="anc-log-row" title="${esc(`${l.tc} UTC, ${l.name} (sender ${l.sender}, line ${l.seq}): ${l.text}`)}">${dotName(l.tc.slice(0, 8), 8, '', ink)}${dotName(`${who}:${l.text}`, NAME_COLS + LINE_COLS, '', ink)}</div>`;
  }).join('');
  // ADDRESS: the picked seat's address, or mine (green) on ME.
  const ps = picked > 0 ? c.seats[picked - 1] : undefined;
  const [a1, a2] = picked === 0 ? addrRows(on ? c.addr : '') : addrRows(ps?.addr ?? '');
  const addrInk = picked === 0 ? (live ? 'green' : 'red') : ps?.kind && ps.line_age_s >= 0 && ps.line_age_s < LIT_S ? 'green' : 'red';
  const addrTitle = picked === 0 ? `My ANC address, ${c.addr}: give it to the other people, to type into one of their seats`
    : `Seat ${picked + 1}'s address${ps?.addr ? `, ${ps.addr}` : ': none'}: click to type an ANC address (group:port) or a flow (MXL:<flow id>), then /<sender> to keep one person`;
  const why = c.refused ? c.refused : c.error;
  const mxlTitle = !c.mxl_loaded ? `MXL: no libmxl in this Tap${c.mxl_error ? ` (${c.mxl_error})` : ''}, the room works over the network alone`
    : c.mxl_error ? `MXL: ${c.mxl_error}` : c.mxl_on ? `Writing each talker's lines as MXL data flows${c.mxl_flow ? `, mine ${c.mxl_flow}` : ''}, ${c.mxl_grains} grains: press to stop` : 'Write each talker\'s lines as MXL data flows (video/smpte291)';
  return `<section class="wbs-mod ir-mod anc-mod anc-chat" data-rack-units="3" style="--rack-units:3" aria-label="ADC-40 ANC chat room">
    <div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>ADC-40</span></div>
    <div class="wbs-mod-does">ANC CHAT</div>
    <div class="wbs-mod-grp${idle}">
      <div class="anc-row"><i class="anc-lamp${live ? ' lit' : why ? ' bad' : ''}" title="${esc(why || (live ? `in the room: ${c.sent} packets sent to ${c.dest}` : 'out of the room'))}"></i>
        ${key(c.enable, 'data-anc-chat="enable"', 'CHAT', c.enable ? 'In the room: press to leave' : 'Join the room: send my presence and listen to the five seats')}</div>
      <div class="anc-row"><i class="anc-lamp${c.mxl_on && c.enable && !c.mxl_error ? ' lit' : c.mxl && c.mxl_error ? ' bad' : ''}" title="${esc(mxlTitle)}"></i>
        ${key(c.mxl_on, 'data-anc-chat="mxl"', 'MXL', mxlTitle, on && !c.mxl_loaded)}</div>
    </div>
    <div class="anc-seat-set${idle}">${stepHtml('SEAT', 'anc-seat', 'ADC-40 seat')}
      <div class="wbs-mod-grp" data-title="ADDRESS">
        <span class="anc-screen anc-two" ${picked === 0 ? '' : 'data-anc-addr role="button" tabindex="0" '}title="${esc(addrTitle)}">${dotName(a1, ADDR_COLS, '', addrInk)}${dotName(a2 || ' ', ADDR_COLS, '', addrInk)}</span>
      </div>
    </div>
    <div class="wbs-mod-grp anc-seats${idle}" data-title="ROOM">${rows}</div>
    <div class="wbs-mod-grp anc-log${idle}" data-title="TRANSCRIPT">${log || dotName('NO LINES', NAME_COLS + LINE_COLS, '', 'red')}</div>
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
    captions.onChange(() => { captionsTick(this.el); this.render(); });
    captions.watch(this.el);
    racks.watch(this.el); // The flows for the ACC-40's INPUT.
    this.render();
    this.el.addEventListener('click', (e) => this.click(e));
    this.el.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && (e.target as HTMLElement).matches('[role="button"]')) this.click(e); });
    registerApiHover((el) => this.apiOf(el));
    return this;
  }

  /**
   * Draws the rack: only what changed (patchRack), so the modules keep still (user, 2026-12-14: "this jiggles").
   * It waits while a menu, a keyboard or a typed box is open. Why: a redraw must not close them.
   */
  private render(): void {
    if (document.querySelector('.dm-menu, .dm-kbd') || this.el.querySelector('.anc-type')) return;
    captionsRows(this.el);
    if (!patchRack(this.el, `<div class="wbs-bay ir-bay anc-bay">${genHtml()}${rxHtml()}${chatHtml()}${captionsHtml()}</div>`)) return;
    captionsRows(this.el); // A module that was made new has an empty list.
    const ring = this.el.querySelector('.anc-chat .dm-step');
    if (ring) paintStep(ring, seatOpts(), String(picked), (v) => ({ 'anc-pick': v }), picked === 0 ? anc.online && anc.a.chat.enable : !!anc.a.chat.seats[picked - 1]?.kind);
    const talk = this.el.querySelector<HTMLElement>('.anc-chat .anc-log');
    if (talk) talk.scrollTop = talk.scrollHeight;
  }

  /** Handles a click or a key on a key, a screen or SOURCE. Why: each control of the face acts through it. */
  private click(e: Event): void {
    if (captionsClick(e, () => this.render())) return;
    if (!anc.online) return;
    const t = e.target as HTMLElement;
    const g = anc.a.gen;
    if (t.closest('.anc-type')) return;
    // SEAT: the ring's screen gives the list; BACK, NEXT and a pick go through data-anc-pick.
    if (stepScreenClick(e, () => seatOpts(), (_g, v) => ({ 'anc-pick': v }))) return;
    const pick = t.closest<HTMLElement>('[data-anc-pick]');
    if (pick && !t.closest('[data-anc-me]')) { picked = +pick.dataset.ancPick!; this.render(); return; }
    if (t.closest('[data-anc-addr]') && picked > 0) { this.typeAddr(picked - 1); return; }
    const label = t.closest<HTMLElement>('[data-anc-seat-name]');
    if (label) {
      const i = +label.dataset.ancSeatName!;
      picked = i + 1;
      openDotKeyboard({ title: `SEAT ${i + 2} NAME`, value: anc.a.chat.seats[i]?.name ?? '', max: NAME_COLS * 2, done: (name) => setSeat(i, { name }) });
      return;
    }
    const gk = t.closest<HTMLElement>('[data-anc-gen]')?.dataset.ancGen as 'enable' | 'tc' | 'cc' | 'meta' | 'meters' | 'art' | undefined;
    if (gk) { anc.set({ gen: { [gk]: !g[gk] } }); return; }
    if (t.closest('[data-anc-rx="enable"]')) { anc.set({ rx: { enable: !anc.a.rx.enable } }); return; }
    if (t.closest('[data-anc-clear]')) { anc.set({ rx: { clear: true } }); return; }
    if (t.closest('[data-anc-chat="enable"]')) { anc.set({ chat: { enable: !anc.a.chat.enable } }); return; }
    if (t.closest('[data-anc-chat="mxl"]')) { anc.set({ chat: { mxl: !anc.a.chat.mxl } }); return; }
    const me = t.closest<HTMLElement>('[data-anc-me]')?.dataset.ancMe;
    if (me === 'line') {
      openDotKeyboard({ title: 'SAY', value: '', max: LINE_MAX, done: (line) => say(line) });
      return;
    }
    if (me === 'name') {
      openDotKeyboard({ title: 'MY NAME', value: anc.a.chat.name, max: NAME_COLS * 2, done: (name) => { if (name) anc.set({ chat: { name } }); else this.render(); } });
      return;
    }
    const seat = t.closest<HTMLElement>('[data-anc-seat]');
    if (seat) {
      e.preventDefault();
      if (dotMenuOpenFrom(seat)) { closeDotMenu(); return; }
      const i = +seat.dataset.ancSeat!;
      const s = anc.a.chat.seats[i];
      if (picked !== i + 1) { picked = i + 1; this.render(); }
      const row = this.el.querySelector<HTMLElement>(`[data-anc-seat="${i}"]`) ?? seat;
      const choices: DotChoice[] = [
        { value: '', label: 'NONE', title: 'An empty seat' },
        { value: TYPE, label: 'TYPE AN ADDRESS', title: 'Type an ANC address (group:port) or a flow (MXL:<flow id>) on the dot keyboard, then /<sender> to keep one person' },
        { value: OWN, label: 'THIS TAP', title: 'This Tap\'s own room: a test on one box' },
        ...anc.a.sources.map((x) => ({ value: x.key, label: x.name, title: `${x.protocol} · ${x.key}` })),
        ...(anc.a.chat.mxl_sources ?? []).map((x) => ({ value: x.key, label: `MXL ${x.name}`, title: `An MXL data flow on this machine · ${x.key.slice(4)}` })),
      ];
      openDotMenu(row, choices, s?.src ?? '', (v) => { if (v === TYPE) this.typeAddr(i); else setSeat(i, { src: v }); }, undefined, `ADC-40 seat ${i + 2}`);
      return;
    }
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
   * Opens the dot keyboard on seat `i`'s address; ENTER sets the seat by it (empty or NONE: an empty seat).
   *
   * Why: the owner (2026-12-14): each seat is set by an ANC address or a pointer to a flow to read.
   */
  private typeAddr(i: number): void {
    const s = anc.a.chat.seats[i];
    const others = anc.a.chat.seats.map((x) => x.addr.toUpperCase()).filter(Boolean);
    openDotKeyboard({ title: `SEAT ${i + 2} ADDRESS`, value: s?.addr ?? '', max: ADDR_MAX, words: others, done: (addr) => setSeat(i, { addr: addr || 'NONE' }) });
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
      box.replaceWith(screen); // patchRack writes into the screen that was there.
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
    const acc = captionsApi(h);
    if (acc) return acc;
    const g = anc.a.gen, r = anc.a.rx;
    const gen = 'ADG-40 ANC generator', rxm = 'ADR-40 ANC receiver';
    const gdoes = 'SMPTE ST 2110-40 ancillary data out: TC100 UTC timecode (the TCG\'s), CEA-608 captions, metadata (typed, else the song), moving ASCII art';
    const rdoes = 'SMPTE ST 2110-40 ancillary data in: what each DID / SDID carries, and its errors';
    const c = anc.a.chat;
    const cm = 'ADC-40 ANC chat room', cdoes = 'Me and five talkers: each typed line an ST 2110-40 ANC packet (DID 50 / SDID 02) of metadata fields (SENDER, SEQ, TIME, NAME, TEXT), and an MXL data flow grain (video/smpte291), every line logged';
    if (h.dataset?.ancChat === 'enable') return { module: cm, does: cdoes, control: 'CHAT', value: String(c.enable), range: 'true | false', method: 'POST', path: '/api/anc', body: { chat: { enable: !c.enable } }, read: '/api/anc → .chat.enable' };
    if (h.dataset?.ancChat === 'mxl') return { module: cm, does: cdoes, control: 'MXL', value: String(c.mxl), range: 'true | false', method: 'POST', path: '/api/anc', body: { chat: { mxl: !c.mxl } }, read: '/api/anc → .chat.mxl_on' };
    if (h.dataset?.ancMe === 'line') return { module: cm, does: cdoes, control: 'SAY', value: c.line, range: 'UTF-8, up to 255 bytes with my name', method: 'POST', path: '/api/anc', body: { chat: { line: '<text>' } }, read: '/api/anc → .chat.lines' };
    if (h.dataset?.ancMe === 'name') return { module: cm, does: cdoes, control: 'MY NAME', value: c.name, range: 'up to 32 bytes', method: 'POST', path: '/api/anc', body: { chat: { name: c.name } }, read: '/api/anc → .chat.name' };
    if (h.dataset?.ancAddr !== undefined && picked > 0) {
      const i = picked - 1;
      const seats: unknown[] = Array.from({ length: SEATS }, () => null);
      seats[i] = { addr: c.seats[i]?.addr || '239.40.7.2:5040/<sender>' };
      return { module: cm, does: cdoes, control: `SEAT ${i + 2} ADDRESS`, value: c.seats[i]?.addr ?? '', range: "'<group>[:<port>]' or 'mxl:<flow id>' or '@own' or 'NONE', then '/<sender>' (8 hex digits) to keep one person", method: 'POST', path: '/api/anc', body: { chat: { seats } }, read: `/api/anc → .chat.seats[${i}].addr` };
    }
    if (h.dataset?.ancSeatName !== undefined) {
      const i = +h.dataset.ancSeatName;
      const seats: unknown[] = Array.from({ length: SEATS }, () => null);
      seats[i] = { name: c.seats[i]?.name || '<label>' };
      return { module: cm, does: cdoes, control: `SEAT ${i + 2} NAME`, value: c.seats[i]?.name ?? '', range: 'up to 32 bytes; empty = the name the talker sends', method: 'POST', path: '/api/anc', body: { chat: { seats } }, read: `/api/anc → .chat.seats[${i}].name` };
    }
    if (h.dataset?.ancSeat !== undefined) {
      const i = +h.dataset.ancSeat;
      const seats: unknown[] = Array.from({ length: SEATS }, () => null);
      seats[i] = { src: c.seats[i]?.src || '<key>' };
      return { module: cm, does: cdoes, control: `SEAT ${i + 2}`, value: c.seats[i]?.src || c.seats[i]?.group || '', range: "a Discovery key (.sources), '@own', 'mxl:<flow id>' (.chat.mxl_sources), '' (empty), or group + port", method: 'POST', path: '/api/anc', body: { chat: { seats } }, read: `/api/anc → .chat.seats[${i}]` };
    }
    const gk = h.dataset?.ancGen;
    if (gk) return { module: gen, does: gdoes, control: gk.toUpperCase(), value: String(g[gk as 'enable']), range: 'true | false', method: 'POST', path: '/api/anc', body: { gen: { [gk]: !g[gk as 'enable'] } }, read: `/api/anc → .gen.${gk}` };
    if (h.dataset?.ancEdit === 'caption') return { module: gen, does: gdoes, control: 'CAPTION', value: g.caption, range: 'up to 32 characters', method: 'POST', path: '/api/anc', body: { gen: { caption: g.caption } }, read: '/api/anc → .gen.caption' };
    if (h.dataset?.ancEdit === 'text') return { module: gen, does: gdoes, control: 'METADATA', value: g.text, range: 'up to 255 characters; empty = the song', method: 'POST', path: '/api/anc', body: { gen: { text: g.text } }, read: '/api/anc → .gen.text' };
    if (h.dataset?.ancRx === 'enable') return { module: rxm, does: rdoes, control: 'RECEIVE', value: String(r.enable), range: 'true | false', method: 'POST', path: '/api/anc', body: { rx: { enable: !r.enable } }, read: '/api/anc → .rx.enable' };
    if (h.dataset?.ancSrc !== undefined) return { module: rxm, does: rdoes, control: 'SOURCE', value: r.src || `${r.group}:${r.port}`, range: 'a Discovery key (.sources), or group + port', method: 'POST', path: '/api/anc', body: { rx: { src: r.src || '<key>' } }, read: '/api/anc → .rx.src' };
    return null;
  }
}
