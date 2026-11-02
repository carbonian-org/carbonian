# voice-lab

The voice core's pipeline end to end, with spoken commands made by the lab itself (docs/voice.md, layer 2):
Piper says the command → PipeWire carries it through a virtual microphone (pw-loopback) → whisper.cpp
hears it → a local model (llama-server) picks a carbonian-mcp tool → the tool runs (confirm-tier tools are
asked, not run) → the state is checked with carbonian-ctl and put back. A lab, not the resident program.

Set up once (in ~/.cache/carbonian-voice; whisper.cpp and llama.cpp with Vulkan, apt: glslc libvulkan-dev):

    git clone --depth 1 https://github.com/ggml-org/whisper.cpp src/whisper.cpp
    git clone --depth 1 https://github.com/ggml-org/llama.cpp src/llama.cpp
    cmake -S src/whisper.cpp -B src/whisper.cpp/build -DGGML_VULKAN=ON && cmake --build src/whisper.cpp/build -j --target whisper-cli
    cmake -S src/llama.cpp -B src/llama.cpp/build -DGGML_VULKAN=ON -DLLAMA_CURL=OFF && cmake --build src/llama.cpp/build -j --target llama-server
    python3 -m venv venv && venv/bin/pip install piper-tts
    models/: pt_BR-faber-medium.onnx(.json) (rhasspy/piper-voices), ggml-large-v3-turbo-q5_0.bin, Qwen3-8B-Q4_K_M.gguf

Run (8 GB of VRAM: one slot and 10k of context leave room for whisper):

    llama-server -m models/Qwen3-8B-Q4_K_M.gguf --port 8091 -ngl 99 -c 10240 --parallel 1 -b 1024 -ub 512 -fa on -ctk q8_0 -ctv q8_0 --jinja
    devtools/voice-lab/lab.py [--speak] [CASE...]

What the lab learnt, for the resident core:

- the voice's own words mended before the model (`mend`: a heard run of words close in spelling to a term of the
  system becomes it: "não petube" → "não perturbe", "Steam Deck" → "Stream Deck"); Piper's faber voice
  swallows the r of "perturbe", and the model took the "tube" for the CRT style;
- a glossary of the Portuguese names of the tools in the system prompt, and "ask when unclear";
- whisper's prompt with the same terms;
- every setting read before a case and put back after it, so a wrong call leaves nothing changed.

First run on the PC (RTX 3070 Ti, 2 Nov 2026): 9 of 9 right (twice in a row after the mending above). Whisper 0.6–1.0 s a command, the model and the
tool 0.5–1 s (3.8 s for the first, the 7.4k tokens of the tools' prompt; cached after).
