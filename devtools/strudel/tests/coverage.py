#!/usr/bin/env python3
"""How much of Strudel's language this crate knows: every method of Strudel's Pattern (and the functions that make
patterns) asked of the parser by name; a name is known when the parser does not answer "is not a method/function I know".
  STRUDEL_JS=~/dev/strudel-tui python3 devtools/strudel/tests/coverage.py [--missing]
Not counted: the JavaScript API a text program never calls (INTERNAL). The audio and sample methods are counted: a
method that only sets how a sound is made is taken in and its value kept in the event (see lang.rs, AUDIO)."""
import json, os, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.environ.get("STRUDEL_BIN", os.path.join(HERE, "../../../target/debug/carbonian-strudel"))
JS = os.environ.get("STRUDEL_JS", os.path.expanduser("~/dev/strudel-tui"))

INTERNAL = set("""setSteps withSteps hasSteps withValue withState fmap appWhole appBoth appLeft appRight bindWhole bind join outerBind
outerJoin innerBind innerJoin resetJoin restartJoin squeezeJoin squeezeBind polyBind queryArc splitQueries withQuerySpan
withQuerySpanMaybe withQueryTime withHapSpan withHapTime withHaps withHap setContext withContext stripContext withLoc filterHaps
filterValues removeUndefineds onsetsOnly discreteOnly defragmentHaps firstCycle firstCycleValues showFirstCycle sortHapsByPart
asNumber onSchedule onTrigger log logValues drawLine unjoin into onTriggerTime stepJoin stepBind worklet FX hsla hsl tag func
keyDown whenKey""".split())

# the free functions that make patterns (the ones of core, mini and tonal a program calls)
FREE = """stack cat seq sequence slowcat fastcat timeCat timecat arrange silence pure polymeter polyrhythm run irand rand perlin choose
chooseIn chooseCycles randcat wchoose wchooseCycles wrandcat binary binaryN sine cosine saw isaw tri square sine2 cosine2 saw2 isaw2
tri2 square2 signal steady stackBy zip brand brandBy berlin rand2 randrun stepcat s_cat s_alt stepalt mouseX mouseY mousex mousey
id nothing""".split()


def run(src):
    r = subprocess.run([BIN, "query", src, "0", "2"], capture_output=True, text=True, timeout=20)
    return r.stdout, r.stderr


def method_known(n):
    for a in ["", "1", "2,1", '"1"', '"<1 2>"', "x=>x", "1,x=>x", '"c e"', "0,1", '"c4"', "1,2,x=>x", '"c e",x=>x']:
        if "is not a method I know" not in run(f'note("c e").{n}({a})')[1]:
            return True
    return False


def free_known(n):
    for src in [n, f"{n}()", f"{n}(1)", f'{n}("c e")', f"{n}(1,2)", f'{n}("c","e")', f"{n}(x=>x)", f'{n}([1,"c"],[1,"e"])',
                f'note({n})', f's("x").pan({n})', f'{n}(note("c"),note("e"))']:
        o, e = run(src)
        if "is not a function I know" not in e and "is not defined" not in e and "is not a method I know" not in e:
            return True
    return False


names = json.loads(subprocess.check_output(["node", "names.mjs"], cwd=JS, stderr=subprocess.DEVNULL).decode().strip().split("\n")[-1])["proto"]
import re
names = [n for n in names if n not in INTERNAL and not re.match(r"fmi?\d\d$", n) and not re.match(r"fme\d$", n)]
meth = {n: method_known(n) for n in names}
free = {n: free_known(n) for n in FREE}
mk, fk = sum(meth.values()), sum(free.values())
print(f"methods   {mk}/{len(meth)}  {100 * mk // len(meth)}%")
print(f"functions {fk}/{len(free)}  {100 * fk // len(free)}%")
if "--missing" in sys.argv:
    print("missing methods:", " ".join(n for n, v in meth.items() if not v))
    print("missing functions:", " ".join(n for n, v in free.items() if not v))
sys.exit(0 if mk == len(meth) and fk == len(free) else 1)
