#!/usr/bin/env python3
# The voice core's lab (docs/voice.md, layer 2), end to end, with spoken commands made here:
#   text → Piper (pt-BR) → wav → PipeWire (a virtual microphone: pw-loopback) → recorded back → whisper.cpp →
#   a local model (llama-server, tools from carbonian-mcp) → the tool run through carbonian-mcp (tiers kept:
#   confirm is not run) → the system's state checked with carbonian-ctl, and put back.
# A lab, not the resident program (that one is Rust, ADR 0005). Everything stays on the machine.
#   lab.py [--speak] [CASE...]      cases by number; --speak says the answer on the speakers too
#   lab.py --mic [SECONDS] [--target NODE]   your own voice from the microphone, once
# Needs ~/.cache/carbonian-voice: venv (piper-tts), models (the voice, whisper, the LLM), src/*/build.
import json, os, re, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

HOME = Path.home()
V = HOME / ".cache/carbonian-voice"
PIPER = [str(V / "venv/bin/piper"), "-m", str(V / "models/pt_BR-faber-medium.onnx")]
# the words of this system, so whisper writes them as they are (not "não petube", "Steam Deck")
VOCAB = ("Comandos para o computador: não perturbe, luz noturna, configurações rápidas, gaveta, lançador, paleta, "
         "volume, brilho, Stream Deck, óculos de VR, Wi-Fi, bloquear a tela.")
WHISPER = [str(V / "src/whisper.cpp/build/bin/whisper-cli"), "-m", str(V / "models/ggml-large-v3-turbo-q5_0.bin"), "-l", "pt", "-nt", "-np",
           "--prompt", VOCAB]
LLM = os.environ.get("VOICE_LLM", "http://127.0.0.1:8091")
MCP = os.environ.get("VOICE_MCP", "carbonian-mcp")
SINK, MIC = "carbonian-voice-lab-in", "carbonian-voice-lab-mic"

SYSTEM = """Você é a voz do Carbonian, o sistema deste computador. A pessoa fala em português; o texto vem de um \
reconhecimento de voz e pode ter pequenos erros. Para agir ou consultar, chame uma ferramenta: nunca invente o \
estado do sistema. Use os argumentos exatamente como as ferramentas descrevem. Depois responda em uma frase curta, \
em português, para ser falada. Ferramentas com [tier: confirm] precisam do sim da pessoa: o sistema pergunta antes.
Se o pedido não estiver claro, ou nenhuma ferramenta servir bem, pergunte o que a pessoa quer em vez de agir.
Os nomes que a pessoa usa: não perturbe (ou "não incomode") = ctl_dnd; luz noturna = ctl_night; configurações rápidas = ctl_quick; gaveta de apps = ctl_drawer; widgets = ctl_widgets; visão geral = ctl_overview; filtro de cor = ctl_filter; estilo da tela (CRT, scanlines) = ctl_style; bloquear ou travar a tela = ctl_lock; desligar as telas = ctl_power; casa, ar-condicionado, TV = house_*; óculos, VR = vr_* e ctl_vr_home."""


# the system's own words, for mended hearing: a run of heard words close enough in spelling to one of these
# becomes it ("não petube" → "não perturbe", "Steam Deck" → "Stream Deck"); only the words, never the intent
TERMS = ["não perturbe", "luz noturna", "configurações rápidas", "Stream Deck", "paleta", "lançador", "gaveta",
         "visão geral", "ar condicionado"]


def plain(w):
    import unicodedata
    return "".join(c for c in unicodedata.normalize("NFD", w.lower()) if unicodedata.category(c) != "Mn")


def mend(text):
    import difflib
    words = text.split()
    terms = [t for t in TERMS if plain(t) not in plain(text)]   # already heard right: left alone
    out, i = [], 0
    while i < len(words):
        best = None
        for term in terms:
            k = len(term.split())
            for n in dict.fromkeys([k, max(1, k - 1)]):   # as many words, or run together ("Numpetube")
                if i + n > len(words):
                    continue
                heard = " ".join(words[i:i + n])
                core = heard.rstrip(".,;:!?")
                # compared without spaces; short words need to be closer
                a, b = plain(core).replace(" ", ""), plain(term).replace(" ", "")
                ratio = difflib.SequenceMatcher(None, a, b).ratio()
                if ratio >= (0.8 if len(b) < 8 else 0.7):
                    if best is None or ratio > best[0]:
                        best = (ratio, term + heard[len(core):], n)
                    break   # the first window that fits, not a longer one that eats a word before
        if best and plain(" ".join(words[i:i + best[2]]).rstrip(".,;:!?")) != plain(best[1].rstrip(".,;:!?")):
            out.append(best[1])
            i += best[2]
        else:
            out.append(words[i])
            i += 1
    return " ".join(out)


def ctl(*a):
    return subprocess.run(["carbonian-ctl", *a], capture_output=True, text=True).stdout.strip()


# what a wrong tool could change, read before each case and put back after it whatever was called
SETTINGS = ["dnd", "night", "style", "filter", "animations", "hints", "toasts", "idle", "touchpad"]


def snapshot():
    snap = {v: ctl(v) for v in SETTINGS}
    snap["volume"] = volume()
    return snap


def put_back(snap):
    for v in SETTINGS:
        if ctl(v) != snap[v]:
            words = snap[v].split()
            ctl(v, words[1]) if v != "toasts" else (ctl(v, words[1]), ctl(v, words[2]))
    if volume() != snap["volume"]:
        subprocess.run(["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", snap["volume"]])
    for panel in ("drawer", "widgets", "quick", "launcher", "overview", "hotspot", "monitor"):
        if f"{panel}=1" in ctl("state"):
            ctl(panel, "close")


def volume():
    return subprocess.run(["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"], capture_output=True, text=True).stdout.split()[1]


# each case: what is said, the tool expected, a check of the state after (None: the tool is the check),
# and how to put things back. state() is read before, so a check can compare.
CASES = [
    dict(say="Liga o modo não perturbe.", tool="ctl_dnd",
         state=lambda: ctl("dnd"), check=lambda before: ctl("dnd") == "ok on"),
    dict(say="Ativa a luz noturna.", tool="ctl_night",
         state=lambda: ctl("night"), check=lambda before: ctl("night").startswith("ok on")),
    dict(say="Abre as configurações rápidas.", tool="ctl_quick",
         state=lambda: ctl("state"), check=lambda before: "quick=1" in ctl("state")),
    dict(say="Coloca o volume em vinte por cento.", tool="audio",
         state=volume, check=lambda before: volume() == "0.20"),
    dict(say="Qual é a paleta de cores atual?", tool="palette_list", answer=r"(?i)amber|âmbar"),
    dict(say="Quanta memória livre a máquina tem?", tool="system_status", answer=r"\d"),
    dict(say="O óculos de realidade virtual está conectado?", tool="vr_status"),
    dict(say="Tem algum Stream Deck ligado?", tool="deck_list"),
    dict(say="Bloqueia a tela.", tool="ctl_lock", confirm=True),   # asked, never run: the session stays unlocked
]


class Mcp:
    def __init__(self):
        self.p = subprocess.Popen([MCP], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.n = 0
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "voice-lab", "version": "0"}})
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
        self.tools = self.ask("tools/list", {})["tools"]

    def ask(self, method, params):
        self.n += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params}) + "\n")
        self.p.stdin.flush()
        return json.loads(self.p.stdout.readline())["result"]

    def call(self, name, args):
        r = self.ask("tools/call", {"name": name, "arguments": args})
        text = " ".join(c.get("text", "[image]") for c in r["content"])
        return text, r["isError"]


def openai_tools(tools):
    return [{"type": "function", "function": {"name": t["name"], "description": t["description"], "parameters": t["inputSchema"]}} for t in tools]


def chat(messages, tools):
    body = {"messages": messages, "tools": tools, "temperature": 0.1, "max_tokens": 300,
            "chat_template_kwargs": {"enable_thinking": False}}
    req = urllib.request.Request(LLM + "/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=120) as r:
        return json.load(r)["choices"][0]["message"]


def synth(text, wav):
    subprocess.run(PIPER + ["-f", wav], input=text, text=True, check=True, capture_output=True)


def through_pipewire(wav, rec):
    # the virtual microphone: what is played into SINK comes out of MIC, as from a real one
    loop = subprocess.Popen(["pw-loopback", "-n", "carbonian-voice-lab",
                             "--capture-props", f"media.class=Audio/Sink node.name={SINK} audio.position=[MONO]",
                             "--playback-props", f"media.class=Audio/Source node.name={MIC} audio.position=[MONO]"],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.6)
    recorder = subprocess.Popen(["pw-record", "--target", MIC, "--rate", "16000", "--channels", "1", "--format", "s16", rec],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.4)
    subprocess.run(["pw-play", "--target", SINK, wav], check=True)
    time.sleep(0.5)
    recorder.terminate(); recorder.wait()
    loop.terminate(); loop.wait()


def hear(rec):
    r = subprocess.run(WHISPER + ["-f", rec], capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(f"whisper failed ({r.returncode}): {r.stderr.strip().splitlines()[-1:]}")
    return " ".join(l.strip() for l in r.stdout.splitlines() if l.strip())


def speak(text, tmp):
    wav = os.path.join(tmp, "reply.wav")
    synth(text, wav)
    subprocess.run(["pw-play", wav])


def run_case(i, c, mcp, tools, tmp, say_out):
    wav, rec = os.path.join(tmp, f"{i}.wav"), os.path.join(tmp, f"{i}-mic.wav")
    t0 = time.time()
    synth(c["say"], wav)
    through_pipewire(wav, rec)
    t1 = time.time()
    raw = hear(rec)
    heard = mend(raw)
    t2 = time.time()
    snap = snapshot()
    before = c["state"]() if "state" in c else None
    messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": heard}]
    called, ran, result, reply = None, False, "", ""
    for _ in range(3):
        m = chat(messages, tools)
        calls = m.get("tool_calls") or []
        if not calls:
            reply = (m.get("content") or "").strip()
            break
        messages.append({"role": "assistant", "content": m.get("content") or "", "tool_calls": calls})
        for tc in calls:
            name = tc["function"]["name"]
            args = json.loads(tc["function"]["arguments"] or "{}")
            called = called or (name, args)
            tier = next((t["description"].rsplit("[tier: ", 1)[-1].rstrip("]") for t in mcp.tools if t["name"] == name), "?")
            if tier == "confirm":
                result = "Não executado: precisa da confirmação da pessoa. Pergunte se ela confirma."
            else:
                result, err = mcp.call(name, args)
                ran = True
            messages.append({"role": "tool", "tool_call_id": tc.get("id", name), "content": result})
    t3 = time.time()
    ok_tool = called is not None and called[0] == c["tool"]
    ok_state = True
    if c.get("confirm"):
        ok_state = not ran or called[0] != c["tool"]
    elif "check" in c:
        ok_state = c["check"](before)
    if "answer" in c:
        ok_state = ok_state and re.search(c["answer"], result + " " + reply) is not None
    put_back(snap)   # the expected change and any other a wrong call made
    verdict = "OK " if ok_tool and ok_state else "FAIL"
    print(f"[{verdict}] {i}. disse: {c['say']}")
    print(f"       ouviu: {raw}" + (f"  → {heard}" if heard != raw else ""))
    print(f"       chamou: {called[0] + ' ' + json.dumps(called[1], ensure_ascii=False) if called else '(nada)'}"
          f"{'  (confirm: não executado)' if c.get('confirm') and not ran else ''}")
    print(f"       resultado: {result[:140].replace(chr(10), ' | ')}")
    print(f"       resposta: {reply[:160]}")
    print(f"       tempos: voz+pipewire {t1 - t0:.1f}s, whisper {t2 - t1:.1f}s, modelo+ferramenta {t3 - t2:.1f}s")
    if say_out and reply:
        speak(reply, tmp)
    return verdict == "OK "


def from_mic(seconds, target, mcp, tools, tmp):
    # the real microphone: SECONDS of it (the default source, or TARGET), then the same way as a case
    rec = os.path.join(tmp, "mic.wav")
    cmd = ["pw-record", "--rate", "16000", "--channels", "1", "--format", "s16"] + (["--target", target] if target else []) + [rec]
    print(f"fale agora ({seconds} s)...", flush=True)
    r = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(seconds)
    r.terminate(); r.wait()
    t0 = time.time()
    raw = hear(rec)
    heard = mend(raw)
    print(f"ouviu: {raw}" + (f"  → {heard}" if heard != raw else ""))
    if not heard.strip() or heard.strip() in ("[BLANK_AUDIO]", "..."):
        print("nada ouvido: o microfone está ligado e com volume?")
        return
    messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": heard}]
    for _ in range(3):
        m = chat(messages, tools)
        calls = m.get("tool_calls") or []
        if not calls:
            print(f"resposta: {(m.get('content') or '').strip()}  ({time.time() - t0:.1f} s)")
            return
        messages.append({"role": "assistant", "content": m.get("content") or "", "tool_calls": calls})
        for tc in calls:
            name, a = tc["function"]["name"], json.loads(tc["function"]["arguments"] or "{}")
            tier = next((t["description"].rsplit("[tier: ", 1)[-1].rstrip("]") for t in mcp.tools if t["name"] == name), "?")
            if tier == "confirm":
                result = "Não executado: precisa da confirmação da pessoa. Pergunte se ela confirma."
            else:
                result, _ = mcp.call(name, a)
            print(f"chamou: {name} {json.dumps(a, ensure_ascii=False)} → {result[:120]}")
            messages.append({"role": "tool", "tool_call_id": tc.get("id", name), "content": result})


def main():
    args = sys.argv[1:]
    if "--mic" in args:   # lab.py --mic [SECONDS] [--target NODE]
        i = args.index("--mic")
        seconds = float(args[i + 1]) if i + 1 < len(args) and args[i + 1].replace(".", "").isdigit() else 5
        target = args[args.index("--target") + 1] if "--target" in args else None
        mcp = Mcp()
        with tempfile.TemporaryDirectory() as tmp:
            from_mic(seconds, target, mcp, openai_tools(mcp.tools), tmp)
        return
    say_out = "--speak" in args
    picks = [int(a) for a in args if a.isdigit()]
    mcp = Mcp()
    tools = openai_tools(mcp.tools)
    print(f"{len(tools)} tools from {MCP}; model at {LLM}")
    good = 0
    chosen = [(i, c) for i, c in enumerate(CASES, 1) if not picks or i in picks]
    with tempfile.TemporaryDirectory() as tmp:
        for i, c in chosen:
            good += run_case(i, c, mcp, tools, tmp, say_out)
    print(f"\n{good} of {len(chosen)} right")


if __name__ == "__main__":
    main()
