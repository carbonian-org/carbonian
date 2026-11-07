// The JavaScript engine's answer, in the format of `carbonian-strudel query`: one line per event,
// "wholeBegin wholeEnd | partBegin partEnd | json" (needs the Strudel checkout, see diff.sh).
import { evalScope, evaluate } from '@strudel/core';
import { transpiler } from '@strudel/transpiler';
await evalScope(import('@strudel/core'), import('@strudel/mini'), import('@strudel/tonal'));
const [src, b, e] = process.argv.slice(2);
const sortKeys = (v) => (v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sortKeys(v[k])])) : v);
const { pattern } = await evaluate(src, transpiler);
const f = (x) => x.toFraction();
const lines = pattern.queryArc(Number(b), Number(e)).map((h) => {
  const w = h.whole ? `${f(h.whole.begin)} ${f(h.whole.end)}` : '~';
  return `${w} | ${f(h.part.begin)} ${f(h.part.end)} | ${JSON.stringify(sortKeys(h.value))}`;
});
lines.sort();
console.log(lines.join('\n'));
