//! Saída de som das prévias.
//!
//! O dispositivo é quem manda: ele pede som e a `Fonte` responde. Nada
//! passa pela thread da interface, então uma janela lenta não pica o som.
//!
//! Tudo acontece numa thread própria: abrir o dispositivo pode levar um
//! segundo, e a tela não espera por isso. A mesma thread vigia o
//! dispositivo e abre outro se ele sumir (fone desconectado, servidor de
//! som reiniciado).
//!
//! No Linux a ordem é:
//! 1. PulseAudio pelo protocolo nativo, que o PipeWire também atende
//!    (`pipewire-pulse`). Não depende de plugin do ALSA: num Arch com
//!    PipeWire e sem `pipewire-alsa`, o "default" do ALSA nem existe, e
//!    era por isso que a prévia ficava muda.
//! 2. ALSA pelos nomes `pipewire`, `pulse` e `default`.
//! 3. Um player do sistema (`pw-cat`, `paplay`, `aplay`) por pipe.
//! 4. As placas do ALSA direto. O dispositivo `null` nunca entra: ele
//!    abre sem erro e não toca nada.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::FromSample;
use std::collections::VecDeque;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vertcraft::preview::FluxoAudio;

/// Taxa das amostras da fonte.
const TAXA: u32 = 48_000;
/// Dispositivo que abriu mas não pediu som neste prazo não serve.
const PRAZO_PRIMEIRO_PEDIDO: Duration = Duration::from_millis(1500);
/// Som já escrito no player externo além do que deveria ter tocado.
const ADIANTAMENTO_PLAYER: Duration = Duration::from_millis(60);
/// Atraso que pedimos ao player externo.
const LATENCIA_PLAYER: Duration = Duration::from_millis(80);

/// De onde o dispositivo tira o som.
pub trait Fonte: Send + Sync + 'static {
    /// Preenche `destino` (48 kHz estéreo) com o que toca em `latencia`.
    fn preencher(&self, destino: &mut [[f32; 2]], latencia: Duration);
    /// Um dispositivo está sendo aberto.
    fn abrindo(&self) {}
    /// Nenhum dispositivo abriu.
    fn sem_saida(&self) {}
}

impl Fonte for FluxoAudio {
    fn preencher(&self, destino: &mut [[f32; 2]], latencia: Duration) {
        self.consumir(destino, latencia);
    }
    fn abrindo(&self) {
        self.abrindo_saida();
    }
    fn sem_saida(&self) {
        FluxoAudio::sem_saida(self);
    }
}

/// Trecho curto já pronto na memória (prévia do tom).
#[derive(Default)]
pub struct Trecho(Mutex<VecDeque<[f32; 2]>>);

impl Trecho {
    /// Troca o que estava tocando por `amostras` (s16 estéreo 48 kHz).
    pub fn tocar(&self, amostras: &[i16]) {
        if let Ok(mut fila) = self.0.lock() {
            fila.clear();
            fila.extend(
                amostras
                    .chunks_exact(2)
                    .map(|p| [p[0] as f32 / 32768.0, p[1] as f32 / 32768.0]),
            );
        }
    }
}

impl Fonte for Trecho {
    fn preencher(&self, destino: &mut [[f32; 2]], _: Duration) {
        destino.fill([0.0; 2]);
        if let Ok(mut fila) = self.0.lock() {
            let n = fila.len().min(destino.len());
            for (d, a) in destino.iter_mut().zip(fila.drain(..n)) {
                *d = a;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Situacao {
    Abrindo,
    /// Tocando pela rota descrita.
    Tocando(String),
    /// Sem som; guarda o detalhe técnico para o diagnóstico.
    Muda(String),
}

pub struct SaidaAudio {
    volume: Arc<AtomicU32>,
    situacao: Arc<Mutex<Situacao>>,
    /// Fechar o canal encerra a thread do dispositivo.
    _parar: Sender<()>,
}

impl SaidaAudio {
    pub fn abrir(fonte: Arc<dyn Fonte>, volume: f32) -> Self {
        let (parar, fim) = channel();
        let volume = Arc::new(AtomicU32::new(volume.to_bits()));
        let situacao = Arc::new(Mutex::new(Situacao::Abrindo));
        fonte.abrindo();
        let (v, s) = (Arc::clone(&volume), Arc::clone(&situacao));
        std::thread::spawn(move || manter_aberta(fonte, v, s, fim));
        Self {
            volume,
            situacao,
            _parar: parar,
        }
    }

    pub fn definir_volume(&self, volume: f32) {
        self.volume
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn situacao(&self) -> Situacao {
        self.situacao
            .lock()
            .map(|s| s.clone())
            .unwrap_or(Situacao::Abrindo)
    }

    pub fn muda(&self) -> bool {
        matches!(self.situacao(), Situacao::Muda(_))
    }
}

/// Abre a melhor saída, vigia e reabre. Sem saída nenhuma, volta a
/// tentar de tempos em tempos: basta ligar o fone para o som voltar.
fn manter_aberta(
    fonte: Arc<dyn Fonte>,
    volume: Arc<AtomicU32>,
    situacao: Arc<Mutex<Situacao>>,
    fim: Receiver<()>,
) {
    let mudar = |nova: Situacao| {
        if let Ok(mut s) = situacao.lock() {
            if *s != nova {
                eprintln!("som da prévia: {nova:?}");
                *s = nova;
            }
        }
    };
    let mut espera = Duration::from_secs(2);
    loop {
        let erro = if std::env::var_os("VERTCRAFT_SEM_SOM").is_some() {
            "desligado por VERTCRAFT_SEM_SOM".to_string()
        } else {
            match tocar(&fonte, &volume, &fim, &mudar) {
                Fim::Fechada => return,
                Fim::Caiu => {
                    espera = Duration::from_secs(2);
                    continue;
                }
                Fim::NadaAbriu(erro) => erro,
            }
        };
        fonte.sem_saida();
        mudar(Situacao::Muda(erro));
        match fim.recv_timeout(espera) {
            Err(RecvTimeoutError::Timeout) => espera = (espera * 2).min(Duration::from_secs(30)),
            _ => return,
        }
    }
}

enum Fim {
    /// A prévia foi fechada.
    Fechada,
    /// O dispositivo tocava e parou.
    Caiu,
    NadaAbriu(String),
}

/// Ordem de tentativa. Menor primeiro; `None` nunca é usado.
fn prioridade_alsa(id: &str) -> Option<u8> {
    let nome = id.split(':').next().unwrap_or(id);
    match nome {
        "null" => None,
        "pipewire" => Some(0),
        "pulse" => Some(1),
        "default" => Some(2),
        // Daqui para baixo, só depois do player externo.
        "sysdefault" => Some(PLACA_DIRETA),
        "plughw" | "front" | "dmix" => Some(PLACA_DIRETA + 1),
        "hw" => Some(PLACA_DIRETA + 2),
        _ => Some(PLACA_DIRETA + 3),
    }
}
const PLACA_DIRETA: u8 = 10;

fn candidatos() -> Vec<(u8, String, cpal::Device)> {
    let mut lista: Vec<(u8, String, cpal::Device)> = Vec::new();
    for (ordem, id) in cpal::available_hosts().into_iter().enumerate() {
        let Ok(host) = cpal::host_from_id(id) else {
            continue;
        };
        let alsa = id.name().eq_ignore_ascii_case("alsa");
        if let Some(padrao) = host.default_output_device() {
            let nome = format!("{} (padrão)", id.name());
            // O padrão do ALSA disputa com os outros nomes dele.
            let nota = if alsa { 2 } else { 0 };
            lista.push((nota, nome, padrao));
        }
        let Ok(dispositivos) = host.output_devices() else {
            continue;
        };
        for d in dispositivos {
            let Ok(descricao) = d.description() else {
                continue;
            };
            let nota = if alsa {
                prioridade_alsa(descricao.driver().unwrap_or(descricao.name()))
            } else {
                Some(3 + ordem as u8)
            };
            if let Some(nota) = nota {
                lista.push((nota, format!("{}: {}", id.name(), descricao.name()), d));
            }
        }
    }
    lista.sort_by_key(|(nota, _, _)| *nota);
    lista
}

fn tocar(
    fonte: &Arc<dyn Fonte>,
    volume: &Arc<AtomicU32>,
    fim: &Receiver<()>,
    mudar: &dyn Fn(Situacao),
) -> Fim {
    let mut erro = "nenhum dispositivo de saída".to_string();
    let lista = candidatos();
    let corte = lista.partition_point(|(nota, _, _)| *nota < PLACA_DIRETA);
    let (servidor, placas) = lista.split_at(corte);
    if let Some(fim) = tocar_cpal(servidor, fonte, volume, fim, mudar, &mut erro) {
        return fim;
    }
    if cfg!(target_os = "linux") {
        for (nome, args) in PLAYERS {
            match tocar_por_player(nome, args, fonte, volume, fim, mudar) {
                Ok(fim) => return fim,
                Err(e) => erro = format!("{nome}: {e}"),
            }
        }
    }
    tocar_cpal(placas, fonte, volume, fim, mudar, &mut erro).unwrap_or(Fim::NadaAbriu(erro))
}

fn tocar_cpal(
    lista: &[(u8, String, cpal::Device)],
    fonte: &Arc<dyn Fonte>,
    volume: &Arc<AtomicU32>,
    fim: &Receiver<()>,
    mudar: &dyn Fn(Situacao),
    erro: &mut String,
) -> Option<Fim> {
    for (_, nome, dispositivo) in lista {
        let pedidos = Arc::new(AtomicU64::new(0));
        let fluxo = match abrir_dispositivo(dispositivo, fonte, volume, &pedidos) {
            Ok(fluxo) => fluxo,
            Err(e) => {
                *erro = format!("{nome}: {e}");
                continue;
            }
        };
        let aberto = Instant::now();
        while pedidos.load(Ordering::Relaxed) == 0 && aberto.elapsed() < PRAZO_PRIMEIRO_PEDIDO {
            match fim.recv_timeout(Duration::from_millis(20)) {
                Err(RecvTimeoutError::Timeout) => {}
                _ => return Some(Fim::Fechada),
            }
        }
        if pedidos.load(Ordering::Relaxed) == 0 {
            *erro = format!("{nome}: abriu e não pediu som");
            continue;
        }
        mudar(Situacao::Tocando(nome.clone()));
        let mut antes = 0;
        loop {
            match fim.recv_timeout(Duration::from_secs(1)) {
                Err(RecvTimeoutError::Timeout) => {}
                _ => return Some(Fim::Fechada),
            }
            let agora = pedidos.load(Ordering::Relaxed);
            if agora == antes {
                drop(fluxo);
                return Some(Fim::Caiu);
            }
            antes = agora;
        }
    }
    None
}

/// Converte 48 kHz para a taxa do dispositivo, com interpolação cúbica.
struct Conversor {
    passo: f64,
    pos: f64,
    /// Amostras já pedidas e ainda em uso; a interpolação olha quatro.
    entrada: Vec<[f32; 2]>,
}

impl Conversor {
    fn novo(taxa: u32) -> Self {
        Self {
            passo: TAXA as f64 / taxa.max(1) as f64,
            pos: 0.0,
            entrada: vec![[0.0; 2]; 3],
        }
    }

    fn preencher(&mut self, fonte: &dyn Fonte, quadros: usize, latencia: Duration) {
        let precisa = (self.pos + self.passo * quadros as f64) as usize + 4;
        let tem = self.entrada.len();
        if precisa > tem {
            self.entrada.resize(precisa, [0.0; 2]);
            fonte.preencher(&mut self.entrada[tem..], latencia);
        }
    }

    fn proximo(&mut self) -> [f32; 2] {
        let i = self.pos as usize;
        let x = (self.pos - i as f64) as f32;
        let p = |k: usize| self.entrada.get(i + k).copied().unwrap_or_default();
        self.pos += self.passo;
        let (a, b, c, d) = (p(0), p(1), p(2), p(3));
        if x == 0.0 {
            return b;
        }
        std::array::from_fn(|k| {
            let (a, b, c, d) = (a[k], b[k], c[k], d[k]);
            let m1 = (c - a) * 0.5;
            let m2 = (d - b) * 0.5;
            let c3 = 2.0 * (b - c) + m1 + m2;
            let c2 = -3.0 * (b - c) - 2.0 * m1 - m2;
            ((c3 * x + c2) * x + m1) * x + b
        })
    }

    fn terminar(&mut self) {
        let lidos = (self.pos as usize).min(self.entrada.len());
        self.pos -= lidos as f64;
        self.entrada.drain(..lidos);
    }
}

fn abrir_dispositivo(
    dispositivo: &cpal::Device,
    fonte: &Arc<dyn Fonte>,
    volume: &Arc<AtomicU32>,
    pedidos: &Arc<AtomicU64>,
) -> Result<cpal::Stream, String> {
    let suportada = dispositivo
        .default_output_config()
        .map_err(|e| e.to_string())?;
    let formato = suportada.sample_format();
    let mut config: cpal::StreamConfig = suportada.into();
    if cfg!(target_os = "linux") {
        // O tamanho padrão do PulseAudio e do ALSA pode passar de um
        // segundo: pausar e mexer na curva responderiam tarde.
        config.buffer_size = cpal::BufferSize::Fixed(config.sample_rate / 40);
    }
    let montar = |config| match formato {
        cpal::SampleFormat::I8 => montar::<i8>(dispositivo, config, fonte, volume, pedidos),
        cpal::SampleFormat::I16 => montar::<i16>(dispositivo, config, fonte, volume, pedidos),
        cpal::SampleFormat::I24 => montar::<cpal::I24>(dispositivo, config, fonte, volume, pedidos),
        cpal::SampleFormat::I32 => montar::<i32>(dispositivo, config, fonte, volume, pedidos),
        cpal::SampleFormat::U8 => montar::<u8>(dispositivo, config, fonte, volume, pedidos),
        cpal::SampleFormat::U16 => montar::<u16>(dispositivo, config, fonte, volume, pedidos),
        cpal::SampleFormat::U32 => montar::<u32>(dispositivo, config, fonte, volume, pedidos),
        cpal::SampleFormat::F32 => montar::<f32>(dispositivo, config, fonte, volume, pedidos),
        cpal::SampleFormat::F64 => montar::<f64>(dispositivo, config, fonte, volume, pedidos),
        outro => Err(format!("formato {outro:?} não suportado")),
    };
    montar(config).or_else(|e| {
        if config.buffer_size == cpal::BufferSize::Default {
            return Err(e);
        }
        config.buffer_size = cpal::BufferSize::Default;
        montar(config)
    })
}

fn montar<T>(
    dispositivo: &cpal::Device,
    config: cpal::StreamConfig,
    fonte: &Arc<dyn Fonte>,
    volume: &Arc<AtomicU32>,
    pedidos: &Arc<AtomicU64>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + FromSample<f32>,
{
    let (fonte, volume, pedidos) = (Arc::clone(fonte), Arc::clone(volume), Arc::clone(pedidos));
    let canais = config.channels.max(1) as usize;
    let mut conversor = Conversor::novo(config.sample_rate);
    let fluxo = dispositivo
        .build_output_stream(
            config,
            move |saida: &mut [T], info: &cpal::OutputCallbackInfo| {
                pedidos.fetch_add(1, Ordering::Relaxed);
                let instante = info.timestamp();
                let latencia = instante
                    .playback
                    .duration_since(instante.callback)
                    .min(Duration::from_secs(1));
                let volume = f32::from_bits(volume.load(Ordering::Relaxed));
                conversor.preencher(&*fonte, saida.len() / canais, latencia);
                for quadro in saida.chunks_mut(canais) {
                    let [e, d] = conversor.proximo().map(|a| (a * volume).clamp(-1.0, 1.0));
                    match quadro {
                        [mono] => *mono = T::from_sample((e + d) * 0.5),
                        [esquerda, direita, resto @ ..] => {
                            *esquerda = T::from_sample(e);
                            *direita = T::from_sample(d);
                            resto.fill(T::from_sample(0.0));
                        }
                        [] => {}
                    }
                }
                conversor.terminar();
            },
            // A vigia percebe a queda pela falta de pedidos, que vale
            // para qualquer sistema; aqui fica só o registro.
            |e| eprintln!("som da prévia: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    fluxo.play().map_err(|e| e.to_string())?;
    Ok(fluxo)
}

/// Players conhecidos, com os argumentos para PCM s16le 48 kHz estéreo
/// pela entrada padrão.
const PLAYERS: &[(&str, &[&str])] = &[
    (
        "pw-cat",
        &[
            "--playback",
            "--raw",
            "--latency=80ms",
            "--format=s16",
            "--rate=48000",
            "--channels=2",
            "-",
        ],
    ),
    // Antes do PipeWire 1.2 não existia `--raw`: "-" já era PCM cru.
    (
        "pw-cat",
        &[
            "--playback",
            "--latency=80ms",
            "--format=s16",
            "--rate=48000",
            "--channels=2",
            "-",
        ],
    ),
    (
        "paplay",
        &[
            "--raw",
            "--format=s16le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=80",
            "--client-name=VertCraft",
        ],
    ),
    (
        "aplay",
        &[
            "-q",
            "-t",
            "raw",
            "-f",
            "S16_LE",
            "-r",
            "48000",
            "-c",
            "2",
            "--buffer-time=80000",
            "-",
        ],
    ),
];

/// Player externo; morre junto com a prévia.
struct Player(Child);

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn tocar_por_player(
    nome: &str,
    args: &[&str],
    fonte: &Arc<dyn Fonte>,
    volume: &Arc<AtomicU32>,
    fim: &Receiver<()>,
    mudar: &dyn Fn(Situacao),
) -> Result<Fim, String> {
    let mut player = Player(
        Command::new(nome)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?,
    );
    let mut entrada = player.0.stdin.take().ok_or("sem entrada de dados")?;
    // Sem servidor de som o player sai na hora: melhor descobrir antes
    // de anunciar que há som.
    std::thread::sleep(Duration::from_millis(200));
    if let Ok(Some(status)) = player.0.try_wait() {
        return Err(format!("saiu com {status}"));
    }
    mudar(Situacao::Tocando(nome.to_string()));
    let mut comeco = Instant::now();
    let mut escritos = 0u64;
    let mut bloco = [[0.0f32; 2]; 480];
    loop {
        let devia = (comeco.elapsed() + ADIANTAMENTO_PLAYER).as_secs_f64() * TAXA as f64;
        if devia - escritos as f64 > TAXA as f64 {
            // O computador dormiu: não despeja o tempo perdido de uma vez.
            (comeco, escritos) = (Instant::now(), 0);
            continue;
        }
        while (escritos as f64) < devia {
            fonte.preencher(&mut bloco, ADIANTAMENTO_PLAYER + LATENCIA_PLAYER);
            let v = f32::from_bits(volume.load(Ordering::Relaxed));
            let bytes: Vec<u8> = bloco
                .iter()
                .flatten()
                .flat_map(|a| (((a * v).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
                .collect();
            if entrada.write_all(&bytes).is_err() {
                // Morreu sem tocar nem um segundo: não serve, passa para
                // o próximo. O critério é o áudio escrito, não o relógio:
                // com o computador ocupado, perceber a saída pode demorar
                // segundos mesmo quando o player nem abriu.
                if escritos < TAXA as u64 {
                    return Err("parou logo ao abrir".into());
                }
                return Ok(Fim::Caiu);
            }
            escritos += bloco.len() as u64;
        }
        if let Ok(Some(status)) = player.0.try_wait() {
            if escritos < TAXA as u64 {
                return Err(format!("saiu com {status}"));
            }
            return Ok(Fim::Caiu);
        }
        match fim.recv_timeout(Duration::from_millis(5)) {
            Err(RecvTimeoutError::Timeout) => {}
            _ => return Ok(Fim::Fechada),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seno contínuo que também conta quanto foi pedido.
    #[derive(Default)]
    struct Seno(Mutex<usize>);

    impl Fonte for Seno {
        fn preencher(&self, destino: &mut [[f32; 2]], _: Duration) {
            let mut n = self.0.lock().unwrap();
            for d in destino {
                *d = [(*n as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5; 2];
                *n += 1;
            }
        }
    }

    #[test]
    fn linux_prefere_servidor_de_som_e_nunca_o_null() {
        let ordem = ["pipewire", "pulse", "default", "sysdefault:CARD=PCH"];
        for par in ordem.windows(2) {
            assert!(prioridade_alsa(par[0]) < prioridade_alsa(par[1]));
        }
        assert!(prioridade_alsa("default").unwrap() < PLACA_DIRETA);
        for placa in ["hw:CARD=PCH,DEV=0", "surround51:CARD=PCH", "hdmi:CARD=HDMI"] {
            assert!(prioridade_alsa(placa).unwrap() >= PLACA_DIRETA);
        }
        assert_eq!(prioridade_alsa("null"), None);
    }

    /// A troca de taxa não estala entre um pedido e outro.
    #[test]
    fn conversor_e_continuo_entre_pedidos() {
        for taxa in [44_100, 48_000, 96_000] {
            let fonte = Seno::default();
            let mut conversor = Conversor::novo(taxa);
            let mut saida = Vec::new();
            for quadros in [441, 100, 1024, 7, 512, 480, 2000] {
                conversor.preencher(&fonte, quadros, Duration::ZERO);
                saida.extend((0..quadros).map(|_| conversor.proximo()[0]));
                conversor.terminar();
            }
            for (i, a) in saida.iter().enumerate().skip(8) {
                // Duas amostras de atraso, próprias da interpolação.
                let t = i as f32 / taxa as f32 - 2.0 / 48_000.0;
                let certo = (t * 440.0 * std::f32::consts::TAU).sin() * 0.5;
                assert!((a - certo).abs() < 0.002, "{taxa} Hz, {i}: {a} x {certo}");
            }
            let pedidos = *fonte.0.lock().unwrap() as f64;
            let certo = saida.len() as f64 * 48_000.0 / taxa as f64;
            assert!((pedidos - certo).abs() <= 2.0, "{taxa}: {pedidos}");
        }
    }

    /// A rota de player externo do Linux, exercitada em qualquer sistema
    /// com o ffmpeg no lugar do `pw-cat`: o que ele recebe tem de sair em
    /// tempo real e inteiro.
    #[test]
    fn player_externo_recebe_som_em_tempo_real() {
        let Some(ffmpeg) = vertcraft::find_tool("ffmpeg") else {
            return;
        };
        let pasta = tempfile::tempdir().unwrap();
        let arquivo = pasta.path().join("saida.raw");
        let args = [
            "-v",
            "error",
            "-f",
            "s16le",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-i",
            "pipe:0",
            "-f",
            "s16le",
            "-flush_packets",
            "1",
            arquivo.to_str().unwrap(),
        ];
        let fonte: Arc<dyn Fonte> = Arc::new(Seno::default());
        let volume = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let (parar, fim) = channel();
        let relogio = Instant::now();
        // O tempo conta do primeiro byte recebido: com o computador
        // ocupado, abrir o ffmpeg pode levar segundos.
        let saida = arquivo.clone();
        let ouvinte = std::thread::spawn(move || {
            let recebeu = || std::fs::metadata(&saida).is_ok_and(|m| m.len() > 0);
            while !recebeu() && relogio.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let abriu = Instant::now();
            std::thread::sleep(Duration::from_millis(1200));
            drop(parar);
            abriu
        });
        let ffmpeg = ffmpeg.to_string_lossy().into_owned();
        let resultado = tocar_por_player(&ffmpeg, &args, &fonte, &volume, &fim, &|_| {});
        assert!(matches!(resultado, Ok(Fim::Fechada)));
        let total = relogio.elapsed().as_secs_f64();
        let aberto = ouvinte.join().unwrap().elapsed().as_secs_f64();
        let pcm = std::fs::read(&arquivo).unwrap();
        let segundos = pcm.len() as f64 / 192_000.0;
        assert!(
            (aberto - 0.5..total).contains(&segundos),
            "{segundos:.2}s recebidos, aberto por {aberto:.2}s de {total:.2}s"
        );
        let pico = pcm
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]).unsigned_abs())
            .max();
        assert!(pico.is_some_and(|p| p > 15_000));
    }

    #[test]
    fn player_que_nao_existe_ou_sai_da_erro() {
        let fonte: Arc<dyn Fonte> = Arc::new(Seno::default());
        let volume = Arc::new(AtomicU32::new(0));
        let (_parar, fim) = channel();
        let nada = |_: Situacao| {};
        assert!(
            tocar_por_player("vertcraft-nao-existe", &[], &fonte, &volume, &fim, &nada).is_err()
        );
        if let Some(ffmpeg) = vertcraft::find_tool("ffmpeg") {
            let ffmpeg = ffmpeg.to_string_lossy().into_owned();
            let erro = tocar_por_player(&ffmpeg, &["-version"], &fonte, &volume, &fim, &nada);
            assert!(erro.is_err());
        }
    }

    /// Dispositivo de verdade, com volume zero: ou abre e pede som em
    /// tempo real, ou avisa que está mudo sem travar.
    #[test]
    fn dispositivo_real_abre_ou_avisa() {
        let fonte = Arc::new(Seno::default());
        let saida = SaidaAudio::abrir(fonte.clone(), 0.0);
        let limite = Instant::now();
        while saida.situacao() == Situacao::Abrindo {
            assert!(limite.elapsed().as_secs() < 20, "travou abrindo");
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Situacao::Tocando(rota) = saida.situacao() {
            let antes = *fonte.0.lock().unwrap();
            std::thread::sleep(Duration::from_millis(1000));
            let pediu = (*fonte.0.lock().unwrap() - antes) as f64 / 48_000.0;
            assert!((0.7..1.4).contains(&pediu), "{rota}: {pediu:.2}s em 1 s");
        } else {
            assert!(saida.muda());
        }
    }

    /// Mede o que sai de verdade na placa de som, gravando a própria
    /// saída do Windows. Toca baixinho e precisa de silêncio no resto do
    /// computador, por isso só roda a pedido:
    /// `cargo test -p vertcraft som_da_placa -- --ignored --nocapture`
    #[test]
    #[ignore = "toca na placa de som"]
    fn som_da_placa_acompanha_a_previa() {
        const VOLUME: f32 = 0.06;
        if !cfg!(windows) {
            return;
        }
        let ffmpeg = vertcraft::find_tool("ffmpeg").expect("precisa do ffmpeg");
        let pasta = tempfile::tempdir().unwrap();
        let video = pasta.path().join("bipes.mp4");
        // Tom contínuo baixo, e um bipe forte no começo de cada segundo.
        let som =
            "aevalsrc='0.1*sin(2*PI*300*t)+0.8*sin(2*PI*1000*t)*lt(mod(t,1),0.1)':d=14:s=48000";
        let ok = Command::new(ffmpeg)
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("color=c=teal:s=320x180:r=30:d=14")
            .args(["-f", "lavfi", "-i", som])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
            .arg(&video)
            .status();
        assert!(ok.unwrap().success());

        // Gravação da saída: (instante da primeira amostra, amostras).
        type Blocos = Vec<(Instant, Vec<f32>)>;
        let gravado: Arc<Mutex<Blocos>> = Arc::default();
        let placa = cpal::default_host().default_output_device().unwrap();
        let formato = placa.default_output_config().unwrap();
        let (taxa, canais) = (formato.sample_rate() as f64, formato.channels() as usize);
        let destino = gravado.clone();
        let gravador = placa
            .build_input_stream(
                formato.into(),
                move |dados: &[f32], _: &cpal::InputCallbackInfo| {
                    let mono: Vec<f32> = dados.chunks(canais).map(|q| q[0].abs()).collect();
                    let durou = Duration::from_secs_f64(mono.len() as f64 / taxa);
                    destino.lock().unwrap().push((Instant::now() - durou, mono));
                },
                |e| eprintln!("gravador: {e}"),
                None,
            )
            .unwrap();
        gravador.play().unwrap();

        let mut sessao = vertcraft::preview::SessaoPreview::abrir(&video).unwrap();
        let saida = SaidaAudio::abrir(sessao.fluxo().clone(), VOLUME);
        // Relógio da prévia: (instante real, posição, tocando).
        let mut relogio: Vec<(Instant, f64, bool)> = Vec::new();
        let mut andar = |s: &mut vertcraft::preview::SessaoPreview, parar: &dyn Fn(f64) -> bool| {
            let inicio = Instant::now();
            loop {
                let _ = s.quadro_devido();
                let t = s.tempo_atual();
                relogio.push((Instant::now(), t, s.tocando()));
                if parar(t) || inicio.elapsed().as_secs() > 8 {
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let mut pausas = Vec::new();
        for alvo in [2.04, 4.05, 6.03] {
            andar(&mut sessao, &|t| t >= alvo);
            pausas.push(Instant::now());
            sessao.pausar();
            let ate = Instant::now() + Duration::from_millis(600);
            andar(&mut sessao, &|_| Instant::now() >= ate);
            sessao.retomar();
        }
        sessao.buscar(8.5);
        andar(&mut sessao, &|t| (9.6..10.0).contains(&t));
        // Curva trocada com o vídeo tocando, de 4x para 0,25x.
        let constante = |velocidade| vertcraft::Curva {
            pontos: [0.0, 14.0]
                .map(|tempo| vertcraft::PontoCurva { tempo, velocidade })
                .to_vec(),
            pitch_acompanha: false,
        };
        let curva_de = Instant::now();
        sessao.definir_curva(Some(constante(4.0)));
        andar(&mut sessao, &|t| t >= 12.0);
        sessao.definir_curva(Some(constante(0.25)));
        let ate = Instant::now() + Duration::from_millis(1200);
        andar(&mut sessao, &|_| Instant::now() >= ate);
        let curva_ate = Instant::now();
        println!("saída: {:?}", saida.situacao());
        assert!(matches!(saida.situacao(), Situacao::Tocando(_)));
        drop(gravador);

        // Picos em janelas de 2 ms, com o instante real de cada uma.
        let janela = (taxa * 0.002) as usize;
        let picos: Vec<(Instant, f32)> = gravado
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(t, bloco)| {
                bloco.chunks(janela).enumerate().map(|(i, c)| {
                    let quando = *t + Duration::from_secs_f64((i * janela) as f64 / taxa);
                    (quando, c.iter().copied().fold(0.0, f32::max))
                })
            })
            .collect();
        let ha_som = 0.1 * VOLUME * 0.35;
        let bipe = 0.8 * VOLUME * 0.4;
        for pausa in &pausas {
            let sobra = picos
                .iter()
                .filter(|(t, p)| {
                    *p > ha_som && *t > *pausa && *t < *pausa + Duration::from_millis(500)
                })
                .map(|(t, _)| (*t - *pausa).as_millis())
                .max()
                .unwrap_or(0);
            println!("som depois da pausa: {sobra} ms");
            assert!(sobra <= 60, "{sobra} ms de som depois da pausa");
        }
        let mut ultimo: Option<Instant> = None;
        let mut medidos = 0;
        for (t, p) in &picos {
            if *p < bipe || *t > curva_de {
                continue;
            }
            let novo = ultimo.is_none_or(|u| *t - u > Duration::from_millis(300));
            ultimo = Some(*t);
            let k = relogio.partition_point(|(r, _, _)| r < t);
            let Some((_, posicao, true)) = relogio.get(k) else {
                continue;
            };
            // O bipe cortado por uma pausa continua no meio: não conta.
            if novo && posicao.fract() < 0.5 && posicao.fract() > 0.06 && *posicao < 8.0 {
                println!("bipe retomado no meio, em {posicao:.3}");
            } else if novo {
                let erro = (posicao - posicao.round()) * 1000.0;
                println!("bipe na posição {posicao:.3} ({erro:+.0} ms)");
                assert!(erro.abs() < 50.0, "som e prévia separados por {erro:.0} ms");
                medidos += 1;
            }
        }
        assert!(medidos >= 4, "só {medidos} bipes medidos");
        let mut buraco = 0.0f64;
        let mut com_som = curva_de;
        for (t, p) in picos
            .iter()
            .filter(|(t, _)| *t > curva_de && *t < curva_ate)
        {
            if *p > ha_som {
                com_som = *t;
            }
            buraco = buraco.max((*t - com_som).as_secs_f64());
        }
        println!(
            "maior silêncio ao trocar a curva: {:.0} ms",
            buraco * 1000.0
        );
        assert!(buraco < 0.15);
    }
}
