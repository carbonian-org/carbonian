#!/usr/bin/env python3
# The voice core's lab (docs/voice.md, layer 2), end to end, with spoken commands made here:
#   text → Piper (pt-BR) → wav → PipeWire (a virtual microphone: pw-loopback) → recorded back → whisper.cpp →
#   a local model (llama-server, tools from carbonian-mcp) → the tool run through carbonian-mcp (tiers kept:
#   confirm is not run) → the system's state checked with carbonian-ctl, and put back.
# A lab, not the resident program (that one is Rust, ADR 0005). Everything stays on the machine.
#   lab.py [--speak] [CASE...]      cases by number; --speak says the answer on the speakers too
# Needs ~/.cache/carbonian-voice: venv (piper-tts), models (the voice, whisper, the LLM), src/*/build.
import json, os, re, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

HOME = Path.home()
V = HOME / ".cache/carbonian-voice"
PIPER = [str(V / "venv/bin/piper"), "-m", str(V / "models/pt_BR-faber-medium.onnx")]
WHISPER = [str(V / "src/whisper.cpp/build/bin/whisper-cli"), "-m", str(V / "models/ggml-large-v3-turbo-q5_0.bin"), "-l", "pt", "-nt", "-np"]
LLM = os.environ.get("VOICE_LLM", "http://127.0.0.1:8091")
MCP = os.environ.get("VOICE_MCP", "carbonian-mcp")
SINK, MIC = "carbonian-voice-lab-in", "carbonian-voice-lab-mic"

SYSTEM = """Você é a voz do Carbonian, o sistema deste computador. A pessoa fala em português; o texto vem de um \
reconhecimento de voz e pode ter pequenos erros. Para agir ou consultar, chame uma ferramenta: nunca invente o \
estado do sistema. Use os argumentos exatamente como as ferramentas descrevem. Depois responda em uma frase curta, \
em português, para ser falada. Ferramentas com [tier: confirm] precisam do sim da pessoa: o sistema pergunta antes."""


def ctl(*a):
    return subprocess.run(["carbonian-ctl", *a], capture_output=True, text=True).stdout.strip()


def volume():
    return subprocess.run(["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"], capture_output=True, text=True).stdout.split()[1]


# each case: what is said, the tool expected, a check of the state after (None: the tool is the check),
# and how to put things back. state() is read before, so a check can compare.
CASES = [
    dict(say="Liga o modo não perturbe.", tool="ctl_dnd",
         state=lambda: ctl("dnd"), check=lambda before: ctl("dnd") == "ok on",
         restore=lambda before: ctl("dnd", before.split()[1])),
    dict(say="Ativa a luz noturna.", tool="ctl_night",
         state=lambda: ctl("night"), check=lambda before: ctl("night").startswith("ok on"),
         restore=lambda before: ctl("night", before.split()[1])),
    dict(say="Abre as configurações rápidas.", tool="ctl_quick",
         state=lambda: ctl("state"), check=lambda before: "quick=1" in ctl("state"),
         restore=lambda before: ctl("quick", "close")),
    dict(say="Coloca o volume em vinte por cento.", tool="audio",
         state=volume, check=lambda before: volume() == "0.20",
         restore=lambda before: subprocess.run(["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", before])),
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
    heard = hear(rec)
    t2 = time.time()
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
    if "restore" in c and before is not None:
        c["restore"](before)
    verdict = "OK " if ok_tool and ok_state else "FAIL"
    print(f"[{verdict}] {i}. disse: {c['say']}")
    print(f"       ouviu: {heard}")
    print(f"       chamou: {called[0] + ' ' + json.dumps(called[1], ensure_ascii=False) if called else '(nada)'}"
          f"{'  (confirm: não executado)' if c.get('confirm') and not ran else ''}")
    print(f"       resultado: {result[:140].replace(chr(10), ' | ')}")
    print(f"       resposta: {reply[:160]}")
    print(f"       tempos: voz+pipewire {t1 - t0:.1f}s, whisper {t2 - t1:.1f}s, modelo+ferramenta {t3 - t2:.1f}s")
    if say_out and reply:
        speak(reply, tmp)
    return verdict == "OK "


def main():
    args = sys.argv[1:]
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
