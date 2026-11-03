# The OS as tools, and a voice on top

Three layers. Each works without the next: the first is useful to Claude Code today, the second needs no
network, and the third only reaches out when asked.

## 1. carbonian-mcp: the system as MCP tools (done)

`devtools/mcp`, package `carbonian-mcp` (see its README and carbonian-mcp(1)).

- One source of truth for the shell: `carbonian-ctl describe` prints the table of `shell/src/ctl-verbs.h`
  (verb, arguments, help, tier, what it does with no argument) as JSON, without a running shell.
  `tests/ctl-verbs.sh` fails when `ctl.c` answers a verb the table lacks, or the other way. The server makes
  a `ctl_*` tool of every verb that is not internal, so a new verb is a new tool with no change here.
- System utilities next to it, chosen, each a tool with typed arguments (never a shell line): status,
  volume, network, brightness, palette, notification, apps, files, 3D models, VR status, screenshot, manual
  pages, suspend, and the house (carbonian-home: air conditioners, TVs, scenes). Reboot and power off are deliberately absent.
- Each carbonian package can declare its command line as tools in `/usr/share/carbonian/mcp/<package>.json`
  (a template of the argv and the JSON Schema of its input); only what is installed is offered, and
  `carbonian_packages` tells the model what the machine has.
- Tiers: `read`, `change` (the same tool undoes it), `confirm` (a person's yes first). In MCP they are the
  annotations `readOnlyHint` and `destructiveHint`, so a client's own permission prompt applies.
- Resources: the state, windows, capabilities, the verb table, and every carbonian manual page.

## 2. carbonian-voice: a local voice core (next)

The resident core is `devtools/voice` (carbonian-voice: a box with the microphone's indicator, push to talk
or auto, the agent's mute on a Stream Deck key). Tried end to end first in `devtools/voice-lab` (Piper → PipeWire → whisper.cpp → Qwen3 8B → carbonian-mcp): 9 of 9
spoken commands right on the PC, about 1.5 s from the end of speech to the tool's answer.

A resident Rust program (ADR 0005), all on the machine:

    mic (PipeWire) → VAD → whisper.cpp (pt-BR) → local LLM with tool calls → carbonian-mcp tools
                                                              ↓
                                         speech (Piper, pt-BR) and a toast / the tmux bar

- **Listening.** Push to talk first (a key of the shell, held), a wake word later. Audio is captured only
  while the key is held or after the wake word; nothing is kept on disk.
- **Speech to text.** whisper.cpp on the GPU (small or medium model, Portuguese). The PC has an
  RTX 3070 Ti with 8 GB: whisper and a 7–8B model at Q4 fit together.
- **The brain.** `llama-server` (llama.cpp) with an open model that does tool calls well (a Qwen-class 7–8B),
  given the tools of carbonian-mcp as they are listed (the same JSON schemas). The voice core is the MCP
  client: it starts carbonian-mcp and relays the calls.
- **Tiers enforced here.** `read` runs; `change` runs and is said back ("volume at 40"); `confirm` is asked
  out loud and needs a spoken yes (or the key) before the call is made.
- **Answers.** Short, spoken with Piper (a pt-BR voice), and shown as a toast.
- **Smaller machines.** The same core with a smaller model (or whisper only and fixed phrases) on the Dell
  and the ARM ports; the tools are the same everywhere.

## 3. Handing work to Claude (later)

What the local model should not do (code, a long task, research) it hands on, saying so first:

- `claude -p "<task>" --output-format stream-json` in the project's directory as a background job, or a
  message to a Claude session already running; the voice core follows the stream and says the outcome in
  a sentence, with a notification that opens the result.
- That session keeps its own permissions; the voice core never raises them, and the local model never
  writes code itself.
- Only this step leaves the machine, and only when the person asked for it.

Later still: memory of the conversation, the voice inside the VR home (the headset's microphone), and the
voice core as a tool of Claude's in turn (say this aloud, ask the person).
