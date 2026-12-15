// The live strands: thin pen lines that move with the machine at work, through
// the same flow field as the answer traces. Listening, they gather toward the
// middle as you talk; speaking, ripples run outward with the voice; thinking,
// one slow strand draws itself. Nothing runs when nothing works.
import { flow } from './trace.js';

const STRANDS = 7;

export function setupLive(canvas, card, reduce) {
  let mode = null, raf = 0, last = 0;
  let level = 0, target = 0;          // eased loudness, and the latest heard
  let phase = 0, seed = 1.7, drawn = 0;
  let x = null, w = 0, h = 0;
  const pen = () => getComputedStyle(document.documentElement).getPropertyValue('--color-pen').trim();

  function size() {
    const r = canvas.getBoundingClientRect(), d = devicePixelRatio || 1;
    w = r.width; h = r.height;
    canvas.width = Math.round(w * d); canvas.height = Math.round(h * d);
    x = canvas.getContext('2d'); x.setTransform(d, 0, 0, d, 0, 0);
  }

  // one strand across the band; `k` its place among the others, -1..1
  function strand(k, i, spread, amp, outward, upto = 1) {
    const mid = h / 2;
    x.beginPath();
    for (let px = 0; px <= w * upto + 0.5; px += 4) {
      const u = px / w, ends = Math.sin(Math.PI * u) ** 0.7;       // strands meet at the edges
      // louder: tighter ripples; speaking, they leave the middle (smoothly, never a kink there)
      const tight = 1.2 + level * 2.4;
      const along = outward ? Math.hypot(px - w / 2, 24) * tight - phase * 110 + i * 40 : px * tight + phase * 40;
      const a = flow(along, i * 37 + phase * 14, seed + i * 0.31);
      const y = mid + k * spread * ends + Math.sin(a) * amp * ends;
      if (px) x.lineTo(px, y); else x.moveTo(px, y);
    }
    x.stroke();
  }

  function paint() {
    x.clearRect(0, 0, w, h);
    x.strokeStyle = pen(); x.lineWidth = 1; x.lineCap = 'round'; x.lineJoin = 'round';
    if (mode === 'think') {
      x.globalAlpha = 0.75 * Math.min(1, (1 - drawn) * 6);          // fades out at the end of each pass
      return strand(0, 0, 0, h * 0.28, false, Math.min(1, drawn * 1.25));
    }
    const room = h * 0.36;
    for (let i = 0; i < STRANDS; i++) {
      const k = (i - (STRANDS - 1) / 2) / ((STRANDS - 1) / 2);
      x.globalAlpha = 0.3 + 0.45 * (1 - Math.abs(k));
      if (mode === 'listen') strand(k, i, room * (1 - 0.8 * level), 2 + level * room * 0.9, false);
      else strand(k, i, room * (0.55 + 0.45 * level), 3 + level * room * 1.6, true);
    }
  }

  function frame(now) {
    const dt = Math.min(64, now - (last || now));
    last = now;
    target *= Math.exp(-dt / 500);                                   // no news: back to a gentle drift
    level += (target - level) * (1 - Math.exp(-dt / 110));
    phase += dt / 1000 * (mode === 'think' ? 0.25 : 0.35 + level * 2.2);
    if (mode === 'think') {
      drawn += dt / 4200;
      if (drawn >= 1) { drawn = 0; seed += 2.3; }
    }
    paint();
    raf = requestAnimationFrame(frame);
  }

  return {
    set(m) {
      if (m === mode) return;
      mode = m;
      cancelAnimationFrame(raf); raf = 0; last = 0;
      if (!m) { delete card.dataset.live; level = target = 0; return; }
      card.dataset.live = m;
      size();
      drawn = reduce ? 0.8 : 0;
      if (reduce) { level = 0.4; return paint(); }                  // held still: one quiet frame
      raf = requestAnimationFrame(frame);
    },
    level(v) { target = Math.max(target, v); },
  };
}
