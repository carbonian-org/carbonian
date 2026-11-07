// The JavaScript engine's answer, in the format of `carbonian-strudel query`: one line per event,
// "wholeBegin wholeEnd | partBegin partEnd | json" (needs the Strudel checkout, see diff.sh). Note names become MIDI
// numbers, as the Rust side has them.
import { evalScope, evaluate, noteToMidi } from '@strudel/core';
import { transpiler } from '@strudel/transpiler';
await evalScope(import('@strudel/core'), import('@strudel/mini'), import('@strudel/tonal'));
const [src, b, e] = process.argv.slice(2);
const isNote = (v) => typeof v === 'string' && /^[a-gA-G][#bsf]*-?\d*$/.test(v);
const norm = (v, key) => {
  if (Array.isArray(v)) return v;
  if (v && typeof v === 'object') return Object.fromEntries(Object.keys(v).sort().map((k) => [k, norm(v[k], k)]));
  if ((key === 'note' || key === undefined) && isNote(v)) return noteToMidi(v);
  return v;
};
const { pattern } = await evaluate(src, transpiler);
const f = (x) => x.toFraction();
const lines = pattern.queryArc(Number(b), Number(e)).map((h) => {
  const w = h.whole ? `${f(h.whole.begin)} ${f(h.whole.end)}` : '~';
  return `${w} | ${f(h.part.begin)} ${f(h.part.end)} | ${JSON.stringify(norm(h.value))}`;
});
lines.sort();
if (process.env.STRUDEL_STEPS) console.log(`steps: ${pattern._steps === undefined ? 'undef' : pattern._steps.toFraction()}`);
console.log(lines.join('\n'));
