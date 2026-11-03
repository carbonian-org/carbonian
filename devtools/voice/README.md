# carbonian-voice

Carbonian's voice core, all on this machine (docs/voice.md, layer 2): a small box in a terminal with the
microphone's indicator and level, what it does (ouvindo, transcrevendo, pensando, falando), what it heard, the
tool it called and the answer, which Piper also says.

    microphone (pw-cat, 16 kHz) → voice detector → whisper-server → words mended toward the system's
    → llama-server (Qwen3 8B, carbonian-mcp's tools) → the tool (confirm: only after a spoken yes) → Piper

- **Listening.** Push to talk: space in the box, or `carbonian-voice talk` (a key of the shell, a deck key). `a`
  (or `carbonian-voice auto`) listens to everything said. It never listens while it thinks or speaks.
- **The agent's mute.** `carbonian-voice mute [on|off|toggle]`, a file (`~/.local/state/carbonian/voice-muted`):
  it holds with the box closed or restarted, and the Stream Deck's key 29 shows it (red while muted). For a
  meeting.
- **Servers.** whisper-server (8092) and llama-server (8091) are started when they do not answer, and stopped
  with the box; running ones are used as they are. Their builds and models live in `~/.cache/carbonian-voice`, made by
  `carbonian-voice-setup` (whisper.cpp and llama.cpp with Vulkan at pinned commits, Piper in a venv, the models
  checked by sha256; run again it does only what is missing; `--check` changes nothing).
- **Its own mode by voice.** "Fica sempre ouvindo", "só quando eu apertar", "fica mudo": the tool voz_modo,
  answered by the core itself (the model took "deixar sempre ativo" for the screens' idle before it had one).
- **A log.** `~/.cache/carbonian-voice/voice.log`: every event, and the level and state once a second.
- **Confirm.** A tool of the confirm tier is asked about, in the model's words, and run only on a spoken yes.
- **No memory yet.** Each utterance stands alone: with the last answers in its history Qwen3 8B stops calling
  tools and says it did what it did not. Known: "Desliga, não perturbe" (with the comma) can be taken as on.

`~/.config/carbonian/voice.conf` ("key value"): `home`, `mic` (a PipeWire node), `mode ptt|auto`,
`speak on|off`, `llm`, `whisper` (http://127.0.0.1:PORT), `llm-model`, `whisper-model`, `voice`, `piper`.
