// The core: an utterance → whisper-server (text) → the words mended toward the system's own → the local model with
// carbonian-mcp's tools → the tools run (read and change at once; confirm only after a spoken yes) → the answer,
// shown in the box and said by Piper. Each utterance stands alone (no memory yet: see understand).
use crate::audio::{Heard, Shared, wav};
use crate::http;
use crate::mcp::Mcp;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub enum Event {
    State(&'static str),
    Heard(String),
    Tool(String),
    Reply(String),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub llm: String,
    pub whisper: String,
    pub piper: Vec<String>,
    pub speak: bool,
}

pub const VOCAB: &str = "Comandos para o computador: não perturbe, luz noturna, configurações rápidas, gaveta, lançador, \
paleta, volume, brilho, Stream Deck, óculos de VR, Wi-Fi, bloquear a tela.";

const SYSTEM: &str = "Você é a voz do Carbonian, o sistema deste computador. A pessoa fala em português; o texto vem de um \
reconhecimento de voz e pode ter pequenos erros. Para agir ou consultar, chame uma ferramenta: nunca invente o estado do \
sistema, e nunca diga que fez algo sem ter chamado a ferramenta que faz. Use os argumentos exatamente como as ferramentas \
descrevem. Depois responda em uma frase curta e natural, em \
português, para ser falada (sem listas, sem markdown, números por extenso quando curtos). Ferramentas com [tier: confirm] \
precisam do sim da pessoa: o sistema pergunta antes. Se o pedido não estiver claro, ou nenhuma ferramenta servir bem, \
pergunte o que a pessoa quer em vez de agir. Os nomes que a pessoa usa: não perturbe (ou \"não incomode\") = ctl_dnd; luz \
noturna = ctl_night; configurações rápidas = ctl_quick; gaveta de apps = ctl_drawer; widgets = ctl_widgets; visão geral = \
ctl_overview; filtro de cor = ctl_filter; estilo da tela (CRT, scanlines) = ctl_style; bloquear ou travar a tela = \
ctl_lock; desligar as telas = ctl_power; casa, ar-condicionado, TV = house_*; óculos, VR = vr_* e ctl_vr_home; como você mesma escuta (sempre, \
só apertando, mudo) = voz_modo; ctl_idle é o descanso da tela, não você.";

// the system's words, for mended hearing ("não petube" → "não perturbe", "Steam Deck" → "Stream Deck")
const TERMS: [&str; 10] = ["não perturbe", "luz noturna", "configurações rápidas", "Stream Deck", "paleta", "lançador",
    "gaveta", "visão geral", "ar condicionado", "widgets"];

fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

// 2 × the longest common subsequence over both lengths (difflib's ratio, nearly): letters kept in order count,
// so "numpetube" is close to "naoperturbe" though a letter went and two changed
fn similar(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row = vec![0usize; b.len() + 1];
    for ca in &a {
        let mut prev = 0;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = if ca == cb { prev + 1 } else { row[j + 1].max(row[j]) };
            prev = cur;
        }
    }
    2.0 * row[b.len()] as f32 / (a.len() + b.len()).max(1) as f32
}

pub fn mend(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let whole = plain(text);
    let terms: Vec<&str> = TERMS.iter().copied().filter(|t| !whole.contains(&plain(t))).collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut best: Option<(f32, String, usize)> = None;
        for term in &terms {
            let k = term.split_whitespace().count();
            for n in [k, k.saturating_sub(1).max(1)] {
                if i + n > words.len() {
                    continue;
                }
                let heard = words[i..i + n].join(" ");
                let core = heard.trim_end_matches(['.', ',', ';', ':', '!', '?']);
                let b = plain(term);
                let r = similar(&plain(core), &b);
                let n_b = b.chars().count();
                if r >= if n_b < 8 { 0.8 } else if n_b < 10 { 0.7 } else { 0.62 } {
                    if best.as_ref().is_none_or(|x| r > x.0) {
                        best = Some((r, format!("{term}{}", &heard[core.len()..]), n));
                    }
                    break;
                }
            }
        }
        if let Some((_, w, n)) = best {
            out.push(w);
            i += n;
        } else {
            out.push(words[i].to_string());
            i += 1;
        }
    }
    out.join(" ")
}

fn yes(text: &str) -> bool {
    let t = plain(text);
    ["sim", "confirm", "pode", "isso", "claro", "manda", "ok", "fazer", "faca"].iter().any(|w| t.starts_with(w) || t.contains(&format!("{w}.")))
}

#[derive(Debug)]
struct Pending {
    messages: Vec<Value>,
    call_id: String,
    name: String,
    args: Value,
}

#[derive(Debug)]
pub struct Core {
    cfg: Config,
    mcp: Mcp,
    tools: Vec<Value>,
    pending: Option<Pending>,
    shared: Arc<Shared>,
    ui: Sender<Event>,
    mute: fn(bool),
}

impl Core {
    pub fn new(cfg: Config, mcp: Mcp, shared: Arc<Shared>, ui: Sender<Event>, mute: fn(bool)) -> Core {
        let mut tools: Vec<Value> = mcp.tools.iter().map(|t| t.openai.clone()).collect();
        // the voice's own setting, answered here (not an MCP tool): "fica sempre ouvindo", "fica mudo"
        tools.push(json!({"type": "function", "function": {"name": "voz_modo",
            "description": "How this voice listens: always (escutar sempre, sem apertar), push (só quando a pessoa aperta para falar), mute (surda: numa reunião). Only for the voice itself, not for the screen or idle.",
            "parameters": {"type": "object", "properties": {"modo": {"type": "string", "enum": ["always", "push", "mute"]}}, "required": ["modo"]}}}));
        Core { cfg, mcp, tools, pending: None, shared, ui, mute }
    }

    fn tell(&self, e: Event) {
        let _ = self.ui.send(e);
    }

    fn transcribe(&self, samples: &[i16]) -> Result<String, String> {
        let (ct, body) = http::multipart(&[("response_format", "json"), ("language", "pt"), ("prompt", VOCAB), ("temperature", "0")], ("file", "voz.wav", &wav(samples)));
        let (status, out) = http::request("POST", &format!("{}/inference", self.cfg.whisper), &ct, &body, Duration::from_secs(30))?;
        if status != 200 {
            return Err(format!("whisper-server: {status}"));
        }
        let v: Value = serde_json::from_slice(&out).map_err(|e| e.to_string())?;
        let t = v["text"].as_str().unwrap_or_default().trim().to_string();
        // what whisper writes for silence or noise
        let noise = t.is_empty() || t.starts_with('[') || t.starts_with('(') || t == "..." || plain(&t).trim_matches('.').is_empty();
        Ok(if noise { String::new() } else { t })
    }

    fn chat(&self, messages: &[Value]) -> Result<Value, String> {
        // tool_choice "required" is not kept by llama-server with Qwen3 (it wanders off in text): auto
        let body = json!({"messages": messages, "tools": self.tools, "temperature": 0.1, "max_tokens": 300,
            "chat_template_kwargs": {"enable_thinking": false}});
        let r = http::post_json(&format!("{}/v1/chat/completions", self.cfg.llm), &body, Duration::from_secs(120))?;
        Ok(r["choices"][0]["message"].clone())
    }

    // the model's turns until it answers in words; a confirm tool stops it and asks
    fn converse(&mut self, mut messages: Vec<Value>) -> Result<String, String> {
        for _ in 0..5 {
            let m = self.chat(&messages)?;
            let calls = m["tool_calls"].as_array().cloned().unwrap_or_default();
            if calls.is_empty() {
                return Ok(m["content"].as_str().unwrap_or_default().trim().to_string());
            }
            messages.push(json!({"role": "assistant", "content": m["content"].as_str().unwrap_or_default(), "tool_calls": calls}));
            for (k, tc) in calls.iter().enumerate() {
                let name = tc["function"]["name"].as_str().unwrap_or_default().to_string();
                let args: Value = serde_json::from_str(tc["function"]["arguments"].as_str().unwrap_or("{}")).unwrap_or(json!({}));
                let id = tc["id"].as_str().unwrap_or(&name).to_string();
                let tool = self.mcp.tool(&name);
                if tool.is_some_and(|t| t.tier == "confirm") {
                    let title = tool.map_or(name.clone(), |t| t.title.clone());
                    self.tell(Event::Tool(format!("{name} {args} — espera o sim")));
                    // the calls after this one are dropped: one question at a time
                    let _ = k;
                    self.pending = Some(Pending { messages: messages.clone(), call_id: id.clone(), name, args });
                    // the question in the model's own words, with no tools to call
                    let mut ask = messages;
                    ask.push(json!({"role": "tool", "tool_call_id": id, "content": "Ainda não feito: precisa do sim da pessoa. Pergunte, numa frase curta, se ela confirma."}));
                    let body = json!({"messages": ask, "temperature": 0.1, "max_tokens": 60, "chat_template_kwargs": {"enable_thinking": false}});
                    let q = http::post_json(&format!("{}/v1/chat/completions", self.cfg.llm), &body, Duration::from_secs(60))
                        .ok()
                        .and_then(|r| r["choices"][0]["message"]["content"].as_str().map(|t| t.trim().to_string()))
                        .filter(|t| !t.is_empty() && !t.contains("</think>"))
                        .unwrap_or_else(|| format!("Confirma ({title})? Diga sim ou não."));
                    return Ok(q);
                }
                let (result, err) = if name == "voz_modo" { (self.voice_mode(&args), false) } else { self.mcp.call(&name, &args) };
                self.tell(Event::Tool(format!("{name} {args} → {}{}", if err { "erro: " } else { "" }, result.chars().take(80).collect::<String>())));
                messages.push(json!({"role": "tool", "tool_call_id": id, "content": result}));
            }
        }
        Err("the model went on calling tools".into())
    }

    fn voice_mode(&self, args: &Value) -> String {
        match args["modo"].as_str() {
            Some("always") => {
                self.shared.auto.store(true, Ordering::Relaxed);
                "ok: escutando sempre".into()
            }
            Some("push") => {
                self.shared.auto.store(false, Ordering::Relaxed);
                "ok: só quando apertar para falar".into()
            }
            Some("mute") => {
                (self.mute)(true);
                "ok: mudo (carbonian-voice mute off, ou a tecla do Stream Deck, para voltar)".into()
            }
            _ => "modo: always, push ou mute".into(),
        }
    }

    fn understand(&mut self, heard: &str) -> Result<String, String> {
        if let Some(p) = self.pending.take() {
            let mut messages = p.messages;
            let result = if yes(heard) {
                let (r, err) = self.mcp.call(&p.name, &p.args);
                self.tell(Event::Tool(format!("{} {} → {}{}", p.name, p.args, if err { "erro: " } else { "" }, r.chars().take(80).collect::<String>())));
                r
            } else {
                self.tell(Event::Tool(format!("{} — não confirmado", p.name)));
                "A pessoa não confirmou: nada foi feito.".to_string()
            };
            messages.push(json!({"role": "tool", "tool_call_id": p.call_id, "content": result}));
            return self.converse(messages);
        }
        // each utterance on its own: with the last answers in the history the model stops calling tools and
        // says what it did before ("modo ligado") without doing it; a memory that keeps that from happening is
        // for later (docs/voice.md)
        let mut messages = vec![json!({"role": "system", "content": SYSTEM})];
        messages.push(json!({"role": "user", "content": heard}));
        self.converse(messages)
    }

    fn speak(&self, text: &str) {
        if !self.cfg.speak || text.is_empty() || self.cfg.piper.is_empty() {
            return;
        }
        let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
        let file = format!("{dir}/carbonian-voice-reply.wav");
        let mut cmd = std::process::Command::new(&self.cfg.piper[0]);
        cmd.args(&self.cfg.piper[1..]).args(["-f", &file]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        let Ok(mut child) = cmd.spawn() else {
            self.tell(Event::Error("piper did not start".into()));
            return;
        };
        if let Some(mut i) = child.stdin.take() {
            use std::io::Write;
            let _ = i.write_all(text.as_bytes());
        }
        if child.wait().is_ok_and(|s| s.success()) {
            self.tell(Event::State("falando"));
            let _ = std::process::Command::new("pw-play").arg(&file).status();
        }
        let _ = std::fs::remove_file(&file);
    }

    fn utterance(&mut self, samples: &[i16]) {
        self.tell(Event::State("transcrevendo"));
        let t0 = Instant::now();
        let heard = match self.transcribe(samples) {
            Ok(t) if t.is_empty() => {
                self.tell(Event::State("pronto"));
                return;
            }
            Ok(t) => mend(&t),
            Err(e) => {
                self.tell(Event::Error(e));
                return;
            }
        };
        self.tell(Event::Heard(heard.clone()));
        self.tell(Event::State("pensando"));
        match self.understand(&heard) {
            Ok(reply) => {
                self.tell(Event::Reply(format!("{reply}  ({:.1} s)", t0.elapsed().as_secs_f32())));
                self.speak(&reply);
                if self.pending.is_some() {
                    self.shared.armed.store(true, Ordering::Relaxed);   // the yes or no comes next
                }
            }
            Err(e) => self.tell(Event::Error(e)),
        }
    }

    pub fn run(mut self, heard: &Receiver<Heard>) {
        for h in heard {
            match h {
                Heard::Utterance(u) => {
                    self.shared.busy.store(true, Ordering::Relaxed);
                    self.utterance(&u);
                    self.shared.busy.store(false, Ordering::Relaxed);
                    self.tell(Event::State("pronto"));
                }
                Heard::Nothing => {
                    if self.pending.take().is_some() {
                        self.tell(Event::Reply("Sem resposta: não fiz nada.".into()));
                    }
                    self.tell(Event::State("pronto"));
                }
                Heard::Failed(e) => self.tell(Event::Error(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mends_what_was_misheard() {
        assert_eq!(mend("Liga o modo, não petube."), "Liga o modo, não perturbe.");
        assert_eq!(mend("Liga o modo num petube."), "Liga o modo não perturbe.");
        assert_eq!(mend("Tem algum Steam Deck ligado?"), "Tem algum Stream Deck ligado?");
        assert_eq!(mend("Liga o modo NumP-Tube."), "Liga o modo não perturbe.");
        assert_eq!(mend("Abre as configurações rápidas."), "Abre as configurações rápidas.");
        assert_eq!(mend("Abre a pasta"), "Abre a pasta");
        assert_eq!(mend("Não pode ser agora"), "Não pode ser agora");
        assert_eq!(mend("liga o ar condicionado"), "liga o ar condicionado");
    }

    #[test]
    fn hears_a_yes() {
        assert!(yes("Sim."));
        assert!(yes("Pode sim"));
        assert!(yes("Confirmo"));
        assert!(!yes("Não."));
        assert!(!yes("Deixa pra lá"));
    }
}
