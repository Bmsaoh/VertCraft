//! Motor da prévia: imagem e som de um vídeo, com pausa, busca e curva
//! de velocidade ao vivo.
//!
//! O relógio é o som: a posição na tela é a do quadro de áudio que está
//! saindo da caixa agora, já descontada a latência do dispositivo. A
//! imagem só segue esse número, então os dois não têm como se afastar.
//!
//! - Pausar só para de entregar som. O ffmpeg fica esperando com os
//!   pipes cheios, e retomar continua da amostra seguinte.
//! - Buscar troca de geração: processos novos partem do ponto pedido, e
//!   o que sobrou dos antigos é descartado.
//! - Mexer na curva muda o esticador em pleno voo; ouve-se a mudança em
//!   cerca de 0,15 s, o tamanho da fila.
//! - Sem dispositivo de áudio, um consumidor virtual puxa o som no ritmo
//!   do relógio de parede. O resto do caminho é o mesmo.

use crate::curva::{Curva, MapaTempo};
use crate::esticador::{Bloco, Esticador, TAXA};
use crate::exportar_curva::{alimentar_bytes, args_pcm};
use crate::sem_console;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

pub const PREVIEW_LARGURA_MAX: u32 = 854;
pub const PREVIEW_ALTURA_MAX: u32 = 480;
/// Teto de quadros por segundo da prévia.
const FPS_MAX: f64 = 60.0;
const FPS_MAX_PESADO: f64 = 30.0;
const TAXA_F: f64 = TAXA as f64;

/// Som pronto na fila, em quadros (0,15 s). Menos arrisca falhar; mais
/// demora a responder à curva.
const FILA_SOM: usize = 7200;
/// Imagens prontas na fila.
const FILA_IMAGEM: usize = 6;
/// Subida e descida do volume ao pausar e retomar (5 ms), sem estalo.
const RAMPA: usize = 240;
/// Quanto um dispositivo pode puxar além do tempo real. Um dispositivo
/// nulo engole tudo na hora e levaria a linha do tempo junto.
const FOLGA_DISPOSITIVO: f64 = 1.0;
/// Dispositivo real sem pedir som por este tempo está morto.
const SILENCIO_DISPOSITIVO: Duration = Duration::from_millis(600);
/// Espera máxima pela abertura do dispositivo e pela primeira imagem.
const ESPERA_SAIDA: Duration = Duration::from_secs(4);
const ESPERA_IMAGEM: Duration = Duration::from_secs(5);
/// Imagem atrasada além disto volta a decodificar perto do som.
const ATRASO_IMAGEM: f64 = 0.8;

#[derive(Debug, Clone)]
pub struct Quadro {
    pub largura: u32,
    pub altura: u32,
    pub rgba: Vec<u8>,
    /// Instante do quadro na linha do tempo do arquivo (segundos).
    pub tempo: f64,
}

/// Dimensões do preview respeitando o teto e a proporção (pares).
pub fn dimensoes_preview(largura: u32, altura: u32) -> (u32, u32) {
    encaixar(
        largura as f64,
        altura as f64,
        PREVIEW_LARGURA_MAX,
        PREVIEW_ALTURA_MAX,
    )
}

fn encaixar(largura: f64, altura: f64, teto_l: u32, teto_a: u32) -> (u32, u32) {
    if largura < 1.0 || altura < 1.0 {
        return (teto_l & !1, teto_a & !1);
    }
    let escala = (teto_l as f64 / largura)
        .min(teto_a as f64 / altura)
        .min(1.0);
    let par = |v: f64, teto: u32| ((((v * escala).round() as u32).max(2) + 1) & !1).min(teto);
    (par(largura, teto_l), par(altura, teto_a))
}

fn args_imagem(
    input: &Path,
    inicio: f64,
    (largura, altura): (u32, u32),
    fps: (u32, u32),
) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = ["-hide_banner", "-nostdin", "-v", "error", "-ss"]
        .map(Into::into)
        .to_vec();
    args.push(format!("{inicio:.6}").into());
    args.push("-i".into());
    args.push(input.as_os_str().into());
    let filtro = format!(
        "fps={}/{}:start_time=0,scale={largura}:{altura},setsar=1",
        fps.0, fps.1
    );
    for i in ["-map", "0:v:0", "-an", "-vf", &filtro] {
        args.push(i.into());
    }
    for i in ["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"] {
        args.push(i.into());
    }
    args
}

/// Quem está puxando o som.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Saida {
    /// Sem dispositivo: o consumidor virtual dita o ritmo.
    Virtual,
    /// O dispositivo está sendo aberto; a prévia espera por ele.
    Abrindo(Instant),
    Dispositivo,
}

/// O quadro de saída `quadro` toca o instante `fonte` do arquivo.
#[derive(Debug, Clone, Copy)]
struct Marca {
    quadro: u64,
    fonte: f64,
}

struct Estado {
    geracao: u64,
    lancada: Instant,
    tocando: bool,
    // Som
    fila: VecDeque<[i16; 2]>,
    marcas: VecDeque<Marca>,
    fonte_escrita: f64,
    escritos: u64,
    lidos: u64,
    som_pronto: bool,
    fim: bool,
    ganho: f32,
    /// Maior pedido do dispositivo, em quadros: a fila cresce com ele.
    maior_pedido: usize,
    // Relógio
    referencia: Option<(u64, Instant)>,
    /// Quadro em que o som recomeçou depois de um silêncio.
    piso: u64,
    /// Onde e quando este play começou, para medir o ritmo do
    /// dispositivo. Falta de som no meio não zera a medida.
    play: Option<(u64, Instant)>,
    parado: bool,
    ultima_posicao: f64,
    saida: Saida,
    ultimo_pedido: Instant,
    tique_virtual: Option<Instant>,
    // Imagem
    quadros: VecDeque<Quadro>,
    imagem_pronta: bool,
    imagem_acabou: Option<f64>,
    erro: Option<String>,
    // Configuração ao vivo
    versao: u64,
    curva: Option<Arc<Curva>>,
    mapa: Option<MapaTempo>,
    janela: (f64, f64),
}

impl Estado {
    fn alvo_fila(&self) -> usize {
        FILA_SOM.max(self.maior_pedido.min(TAXA as usize) * 2 + 2400)
    }

    fn pronto(&self) -> bool {
        self.som_pronto && self.imagem_pronta
    }

    /// Entrega som ao consumidor. `ouvido_em` é quando o primeiro quadro
    /// deste pedido chega à caixa de som.
    fn entregar(&mut self, destino: &mut [[f32; 2]], agora: Instant, ouvido_em: Instant) {
        destino.fill([0.0; 2]);
        self.maior_pedido = self.maior_pedido.max(destino.len());
        if !self.pronto() || (!self.tocando && self.ganho <= 0.0) {
            self.parado = true;
            return;
        }
        if self.parado {
            self.piso = self.lidos;
        }
        let (quadro, quando) = *self.play.get_or_insert((self.lidos, agora));
        let desde = agora.duration_since(quando).as_secs_f64();
        let teto = (desde * 1.02 + FOLGA_DISPOSITIVO) * TAXA_F;
        if (self.lidos - quadro) as f64 + destino.len() as f64 > teto {
            return;
        }
        let primeiro = self.lidos;
        let passo = 1.0 / RAMPA as f32;
        for par in destino.iter_mut() {
            self.ganho = if self.tocando {
                (self.ganho + passo).min(1.0)
            } else {
                self.ganho - passo
            };
            if self.ganho <= 0.0 {
                self.ganho = 0.0;
                break;
            }
            let Some(a) = self.fila.pop_front() else {
                break;
            };
            *par = a.map(|v| v as f32 / 32768.0 * self.ganho);
            self.lidos += 1;
        }
        if self.lidos > primeiro {
            self.referencia = Some((primeiro, ouvido_em));
            self.parado = false;
        }
        if self.fila.is_empty() && !self.fim {
            // Faltou som: a linha do tempo espera a fila encher de novo.
            self.som_pronto = false;
            self.parado = true;
            self.ganho = 0.0;
        }
        let antigo = self.lidos.saturating_sub(2 * TAXA as u64);
        while self.marcas.get(1).is_some_and(|m| m.quadro <= antigo) {
            self.marcas.pop_front();
        }
    }

    /// Instante do arquivo que está soando agora.
    fn posicao(&mut self, agora: Instant) -> f64 {
        let piso = self.piso as f64;
        let quadro = match self.referencia {
            None => piso,
            Some((q, quando)) => {
                let dt = match agora.checked_duration_since(quando) {
                    Some(d) => d.as_secs_f64(),
                    None => -quando.duration_since(agora).as_secs_f64(),
                };
                (q as f64 + dt * TAXA_F).clamp(piso, self.lidos as f64)
            }
        };
        // Pequenas variações na latência informada não fazem voltar.
        self.ultima_posicao = self.ultima_posicao.max(self.fonte_do_quadro(quadro));
        self.ultima_posicao
    }

    fn fonte_do_quadro(&self, quadro: f64) -> f64 {
        let i = self.marcas.partition_point(|m| m.quadro as f64 <= quadro);
        let Some(a) = self.marcas.get(i.saturating_sub(1)) else {
            return self.fonte_escrita;
        };
        let b = self.marcas.get(i).copied().unwrap_or(Marca {
            quadro: self.escritos,
            fonte: self.fonte_escrita,
        });
        let largura = b.quadro.saturating_sub(a.quadro) as f64;
        if largura == 0.0 {
            return a.fonte;
        }
        let x = ((quadro - a.quadro as f64) / largura).clamp(0.0, 1.0);
        a.fonte + (b.fonte - a.fonte) * x
    }

    fn terminou(&self) -> bool {
        self.fim && self.som_pronto && self.fila.is_empty()
    }

    fn nova_geracao(&mut self, fonte: f64) -> Vec<Quadro> {
        self.geracao += 1;
        self.lancada = Instant::now();
        self.fila.clear();
        self.marcas.clear();
        self.marcas.push_back(Marca { quadro: 0, fonte });
        self.fonte_escrita = fonte;
        self.ultima_posicao = fonte;
        self.escritos = 0;
        self.lidos = 0;
        self.piso = 0;
        self.play = None;
        self.parado = true;
        self.referencia = None;
        self.som_pronto = false;
        self.imagem_pronta = false;
        self.imagem_acabou = None;
        self.fim = false;
        self.ganho = 0.0;
        // Devolvidos para serem liberados fora da trava.
        self.quadros.drain(..).collect()
    }
}

/// Ponto de encontro entre decodificação, dispositivo de som e tela.
pub struct FluxoAudio {
    estado: Mutex<Estado>,
    mudou: Condvar,
}

impl FluxoAudio {
    fn novo(janela: (f64, f64)) -> Self {
        let agora = Instant::now();
        Self {
            estado: Mutex::new(Estado {
                geracao: 0,
                lancada: agora,
                tocando: true,
                fila: VecDeque::new(),
                marcas: VecDeque::new(),
                fonte_escrita: 0.0,
                escritos: 0,
                lidos: 0,
                som_pronto: false,
                fim: false,
                ganho: 0.0,
                maior_pedido: 0,
                referencia: None,
                piso: 0,
                play: None,
                parado: true,
                ultima_posicao: 0.0,
                saida: Saida::Virtual,
                ultimo_pedido: agora,
                tique_virtual: None,
                quadros: VecDeque::new(),
                imagem_pronta: false,
                imagem_acabou: None,
                erro: None,
                versao: 0,
                curva: None,
                mapa: None,
                janela,
            }),
            mudou: Condvar::new(),
        }
    }

    fn trava(&self) -> MutexGuard<'_, Estado> {
        // Um pânico em outra thread não pode derrubar o som: o estado
        // continua coerente porque cada mudança é curta e completa.
        self.estado.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Chamado pelo dispositivo de som: preenche `destino` (48 kHz) com
    /// o que deve tocar daqui a `latencia`. Pausado, entrega silêncio.
    pub fn consumir(&self, destino: &mut [[f32; 2]], latencia: Duration) {
        let agora = Instant::now();
        let mut e = self.trava();
        e.saida = Saida::Dispositivo;
        e.ultimo_pedido = agora;
        e.entregar(destino, agora, agora + latencia);
        drop(e);
        self.mudou.notify_all();
    }

    /// Avisa que um dispositivo está sendo aberto: a prévia segura a
    /// largada para o começo não tocar mudo.
    pub fn abrindo_saida(&self) {
        self.trava().saida = Saida::Abrindo(Instant::now());
    }

    /// Não há dispositivo: segue com o relógio de parede.
    pub fn sem_saida(&self) {
        self.trava().saida = Saida::Virtual;
    }

    /// Consumidor virtual. Devolve quanto dormir até a próxima volta.
    fn vigiar(&self) -> Duration {
        let agora = Instant::now();
        let mut e = self.trava();
        if !e.imagem_pronta && e.lancada.elapsed() > ESPERA_IMAGEM {
            e.imagem_pronta = true;
        }
        let assumir = match e.saida {
            Saida::Virtual => true,
            Saida::Abrindo(desde) => desde.elapsed() > ESPERA_SAIDA,
            Saida::Dispositivo => e.ultimo_pedido.elapsed() > SILENCIO_DISPOSITIVO,
        };
        if !assumir {
            e.tique_virtual = None;
            return Duration::from_millis(50);
        }
        let passou = e
            .tique_virtual
            .map_or(0.0, |t| agora.duration_since(t).as_secs_f64())
            .min(0.1);
        let n = (passou * TAXA_F) as usize;
        if n > 0 || e.tique_virtual.is_none() {
            e.tique_virtual = Some(agora);
        }
        let mut descarte = [[0.0f32; 2]; 4800];
        e.entregar(&mut descarte[..n], agora, agora);
        drop(e);
        self.mudou.notify_all();
        Duration::from_millis(5)
    }

    /// Guarda um bloco de som; espera espaço na fila. `false` quando a
    /// geração já foi trocada.
    fn guardar_som(&self, geracao: u64, bloco: &Bloco) -> bool {
        let mut e = self.trava();
        loop {
            if e.geracao != geracao {
                return false;
            }
            if e.fila.len() < e.alvo_fila() {
                break;
            }
            e = self.mudou.wait(e).unwrap_or_else(|p| p.into_inner());
        }
        let quadro = e.escritos;
        e.marcas.push_back(Marca {
            quadro,
            fonte: bloco.fonte_inicio,
        });
        e.fila
            .extend(bloco.pcm.chunks_exact(2).map(|p| [p[0], p[1]]));
        e.escritos += (bloco.pcm.len() / 2) as u64;
        e.fonte_escrita = bloco.fonte_fim;
        e.fim = false;
        if e.fila.len() * 3 >= e.alvo_fila() * 2 {
            e.som_pronto = true;
        }
        true
    }

    /// Marca o fim do som e espera a configuração mudar (o fim do corte
    /// pode ser puxado para frente) ou a geração acabar.
    fn esperar_apos_fim(&self, geracao: u64, versao: u64) -> bool {
        let mut e = self.trava();
        while e.geracao == geracao && e.versao == versao {
            if !e.fim {
                e.fim = true;
                e.som_pronto = true;
            }
            e = self.mudou.wait(e).unwrap_or_else(|p| p.into_inner());
        }
        e.geracao == geracao
    }

    /// Guarda uma imagem; espera espaço. Devolve a posição do som quando
    /// a imagem ficou para trás e é melhor recomeçar `folga` segundos
    /// adiante.
    fn guardar_imagem(&self, geracao: u64, quadro: Quadro, folga: f64) -> Result<Option<f64>, ()> {
        let mut e = self.trava();
        loop {
            if e.geracao != geracao {
                return Err(());
            }
            let agora = e.posicao(Instant::now());
            if e.imagem_pronta && agora - quadro.tempo > ATRASO_IMAGEM {
                let v = e.mapa.as_ref().map_or(1.0, |m| m.velocidade_em(agora));
                return Ok(Some(agora + folga * v));
            }
            if e.quadros.len() < FILA_IMAGEM {
                break;
            }
            // Com a janela minimizada ninguém tira imagens; o prazo
            // deixa a verificação de atraso rodar de tempos em tempos.
            e = self
                .mudou
                .wait_timeout(e, Duration::from_millis(250))
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        e.quadros.push_back(quadro);
        e.imagem_pronta = true;
        Ok(None)
    }

    fn imagem_acabou(&self, geracao: u64, ate: f64, erro: Option<String>) {
        let mut e = self.trava();
        if e.geracao == geracao {
            e.imagem_acabou = Some(ate);
            e.imagem_pronta = true;
            if erro.is_some() {
                e.erro = erro;
            }
            drop(e);
            self.mudou.notify_all();
        }
    }
}

/// Processos de uma geração, para matar todos ao buscar ou fechar.
#[derive(Default)]
struct Processos {
    cancelado: AtomicBool,
    filhos: Mutex<Vec<Child>>,
}

impl Processos {
    /// Inicia o ffmpeg e devolve a saída e as últimas linhas de erro.
    fn iniciar(
        &self,
        ffmpeg: &Path,
        args: &[std::ffi::OsString],
    ) -> Result<(ChildStdout, Arc<Mutex<String>>), String> {
        let mut filhos = self.filhos.lock().unwrap_or_else(|e| e.into_inner());
        if self.cancelado.load(Ordering::Acquire) {
            return Err(String::new());
        }
        let mut comando = Command::new(ffmpeg);
        sem_console(&mut comando);
        let mut filho = comando
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Não foi possível iniciar a prévia: {e}"))?;
        let erro = Arc::new(Mutex::new(String::new()));
        if let Some(stderr) = filho.stderr.take() {
            let erro = Arc::clone(&erro);
            std::thread::spawn(move || {
                for linha in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if let Ok(mut e) = erro.lock() {
                        *e = linha;
                    }
                }
            });
        }
        let saida = filho.stdout.take().ok_or("Prévia sem saída de dados.")?;
        filhos.push(filho);
        Ok((saida, erro))
    }

    /// Mata tudo já; a espera pelo fim dos processos sai da frente.
    fn encerrar(&self) {
        let mut filhos = self.filhos.lock().unwrap_or_else(|e| e.into_inner());
        self.cancelado.store(true, Ordering::Release);
        let mut filhos: Vec<Child> = filhos.drain(..).collect();
        for filho in &mut filhos {
            let _ = filho.kill();
        }
        if !filhos.is_empty() {
            std::thread::spawn(move || {
                for mut filho in filhos {
                    let _ = filho.wait();
                }
            });
        }
    }
}

/// O que as threads de uma geração precisam saber.
struct Geracao {
    numero: u64,
    fluxo: Arc<FluxoAudio>,
    processos: Arc<Processos>,
    ffmpeg: PathBuf,
    caminho: PathBuf,
    inicio: f64,
    duracao: Option<f64>,
    tem_audio: bool,
    tem_video: bool,
    tamanho: (u32, u32),
    fps: (u32, u32),
    #[cfg(test)]
    demora: Duration,
}

impl Geracao {
    fn decodificar_som(&self) {
        let mut versao = u64::MAX;
        let mut limite = f64::INFINITY;
        let mut esticador = Esticador::novo(self.inicio, None);
        let mut fonte = None;
        if self.tem_audio {
            let args = args_pcm(&self.caminho, self.inicio, None);
            match self.processos.iniciar(&self.ffmpeg, &args) {
                Ok((saida, _)) => fonte = Some(saida),
                Err(erro) if erro.is_empty() => return,
                Err(erro) => self.fluxo.trava().erro = Some(erro),
            }
        }
        if fonte.is_none() {
            esticador.encerrar();
        }
        let mut buf = vec![0u8; 1 << 15];
        let (mut resto, mut lidos) = (0usize, 0u64);
        loop {
            let mut acabou = None;
            {
                let e = self.fluxo.trava();
                if e.geracao != self.numero {
                    return;
                }
                if e.versao != versao {
                    versao = e.versao;
                    limite = e.janela.1;
                    let curva = e.curva.clone();
                    drop(e);
                    esticador.definir_curva(curva.as_deref());
                } else if self.duracao.is_none() && fonte.is_none() {
                    // Duração desconhecida: acaba quando os dois acabam.
                    acabou = e.imagem_acabou;
                }
            }
            let som_ate = self.inicio + (lidos / 4) as f64 / TAXA_F;
            let fim = limite
                .min(self.duracao.unwrap_or(f64::INFINITY))
                .min(acabou.map_or(f64::INFINITY, |v| v.max(som_ate)));
            if esticador.posicao() >= fim - 0.5 / TAXA_F {
                if !self.fluxo.esperar_apos_fim(self.numero, versao) {
                    return;
                }
                continue;
            }
            if let Some(mut bloco) = esticador.gerar() {
                if bloco.fonte_fim > fim {
                    let parte = (fim - bloco.fonte_inicio) / (bloco.fonte_fim - bloco.fonte_inicio);
                    let quadros = (bloco.pcm.len() / 2) as f64 * parte;
                    bloco.pcm.truncate(quadros.ceil() as usize * 2);
                    bloco.fonte_fim = fim;
                }
                if !self.fluxo.guardar_som(self.numero, &bloco) {
                    return;
                }
                continue;
            }
            match fonte.as_mut().map(|f| f.read(&mut buf[resto..])) {
                Some(Ok(n)) if n > 0 => {
                    lidos += n as u64;
                    resto = alimentar_bytes(&mut esticador, &mut buf, resto + n);
                }
                _ => {
                    fonte = None;
                    esticador.encerrar();
                }
            }
        }
    }

    fn decodificar_imagem(&self) {
        if !self.tem_video {
            return self.fluxo.imagem_acabou(self.numero, self.inicio, None);
        }
        let (largura, altura) = self.tamanho;
        let fps = self.fps.0 as f64 / self.fps.1 as f64;
        let mut inicio = self.inicio;
        let mut primeira_vez = true;
        loop {
            let abriu = Instant::now();
            let mut folga = 0.3;
            #[cfg(test)]
            std::thread::sleep(self.demora);
            let args = args_imagem(&self.caminho, inicio, self.tamanho, self.fps);
            let (mut saida, erro) = match self.processos.iniciar(&self.ffmpeg, &args) {
                Ok(par) => par,
                Err(erro) => {
                    let erro = Some(erro).filter(|e| !e.is_empty());
                    return self.fluxo.imagem_acabou(self.numero, inicio, erro);
                }
            };
            let mut indice = 0u64;
            let recomeco = loop {
                let mut rgba = vec![0u8; largura as usize * altura as usize * 4];
                if saida.read_exact(&mut rgba).is_err() {
                    let ate = inicio + indice as f64 / fps;
                    let erro = (indice == 0 && primeira_vez).then(|| {
                        let motivo = erro.lock().map(|e| e.clone()).unwrap_or_default();
                        format!("Não consegui decodificar este vídeo. {motivo}")
                            .trim_end()
                            .to_string()
                    });
                    return self.fluxo.imagem_acabou(self.numero, ate, erro);
                }
                let quadro = Quadro {
                    largura,
                    altura,
                    rgba,
                    tempo: inicio + indice as f64 / fps,
                };
                indice += 1;
                if indice == 1 {
                    // Recomeçar custa outra abertura. Com a máquina ocupada
                    // ou num link lento ela passa do atraso tolerado, e sem
                    // contar com isso a imagem chegaria tarde para sempre.
                    folga += (abriu.elapsed().as_secs_f64() * 1.5).min(15.0);
                }
                match self.fluxo.guardar_imagem(self.numero, quadro, folga) {
                    Err(()) => return,
                    // O computador não acompanhou: pula para perto do som.
                    // Só depois de meio segundo de imagem, para não ficar
                    // recomeçando sem nunca mostrar nada.
                    Ok(Some(adiante)) if indice as f64 > fps / 2.0 => break adiante,
                    Ok(_) => primeira_vez = false,
                }
            };
            drop(saida);
            inicio = match self.duracao {
                Some(d) => recomeco.min(d - 1.0 / fps).max(0.0),
                None => recomeco,
            };
        }
    }
}

/// Prévia aberta: a tela pede imagens com `quadro_devido` e o som sai
/// pelo `fluxo`.
pub struct SessaoPreview {
    pub caminho: PathBuf,
    pub duracao: Option<f64>,
    pub largura: u32,
    pub altura: u32,
    pub tem_audio: bool,
    pub tem_video: bool,
    fps: (u32, u32),
    ffmpeg: PathBuf,
    fluxo: Arc<FluxoAudio>,
    processos: Arc<Processos>,
    /// Busca pedida enquanto a anterior ainda não mostrou nada.
    busca_pendente: Option<f64>,
    /// Quanto cada abertura do vídeo demora a mais, para os testes.
    #[cfg(test)]
    demora: Duration,
}

impl SessaoPreview {
    pub fn abrir(caminho: &Path) -> Result<Self, String> {
        Self::abrir_com_teto(caminho, true)
    }

    /// `leve` = teto 854x480 (Prévia leve). Sem o teto, até 1920x1080,
    /// por conta e risco de quem desligou nas Configurações.
    pub fn abrir_com_teto(caminho: &Path, leve: bool) -> Result<Self, String> {
        let ffmpeg = crate::find_tool("ffmpeg").ok_or("Não encontrei o ffmpeg para a prévia.")?;
        let origem =
            crate::probe_streams(caminho).ok_or("Não consegui ler este arquivo de vídeo.")?;
        if !origem.tem_video && !origem.tem_audio {
            return Err("Não consegui ler este arquivo de vídeo.".into());
        }
        let largura = origem.largura as f64 * origem.aspecto_pixel;
        let (teto_l, teto_a) = if leve {
            (PREVIEW_LARGURA_MAX, PREVIEW_ALTURA_MAX)
        } else {
            (1920, 1080)
        };
        let (largura, altura) = encaixar(largura, origem.altura as f64, teto_l, teto_a);
        let pesado = !leve || origem.largura.min(origem.altura) > 1080;
        let teto = if pesado { FPS_MAX_PESADO } else { FPS_MAX };
        let fps = origem
            .fps
            .filter(|(n, d)| *n as f64 / *d as f64 <= teto + 0.01)
            .unwrap_or((teto as u32, 1));
        let duracao = origem.duracao;
        let fluxo = Arc::new(FluxoAudio::novo((0.0, f64::INFINITY)));
        let vigia: Weak<FluxoAudio> = Arc::downgrade(&fluxo);
        std::thread::spawn(move || {
            while let Some(fluxo) = vigia.upgrade() {
                let pausa = fluxo.vigiar();
                drop(fluxo);
                std::thread::sleep(pausa);
            }
        });
        let mut sessao = Self {
            caminho: caminho.to_path_buf(),
            duracao,
            largura,
            altura,
            tem_audio: origem.tem_audio,
            tem_video: origem.tem_video,
            fps,
            ffmpeg,
            fluxo,
            processos: Arc::default(),
            busca_pendente: None,
            #[cfg(test)]
            demora: Duration::ZERO,
        };
        sessao.lancar(0.0);
        Ok(sessao)
    }

    /// Por onde o dispositivo de som puxa o áudio.
    pub fn fluxo(&self) -> &Arc<FluxoAudio> {
        &self.fluxo
    }

    fn lancar(&mut self, inicio: f64) {
        self.processos.encerrar();
        self.processos = Arc::default();
        self.busca_pendente = None;
        let mut e = self.fluxo.trava();
        let velhos = e.nova_geracao(inicio);
        let numero = e.geracao;
        drop(e);
        drop(velhos);
        self.fluxo.mudou.notify_all();
        let geracao = Arc::new(Geracao {
            numero,
            fluxo: Arc::clone(&self.fluxo),
            processos: Arc::clone(&self.processos),
            ffmpeg: self.ffmpeg.clone(),
            caminho: self.caminho.clone(),
            inicio,
            duracao: self.duracao,
            tem_audio: self.tem_audio,
            tem_video: self.tem_video,
            tamanho: (self.largura, self.altura),
            fps: self.fps,
            #[cfg(test)]
            demora: self.demora,
        });
        let som = Arc::clone(&geracao);
        std::thread::spawn(move || som.decodificar_som());
        std::thread::spawn(move || geracao.decodificar_imagem());
    }

    /// Define (ou remove) a curva. Pode ser chamada a cada arrasto de um
    /// ponto, com o vídeo tocando: vale a partir do som que está na fila.
    pub fn definir_curva(&mut self, curva: Option<Curva>) {
        let curva = curva.filter(|c| !c.neutra()).map(Arc::new);
        let mut e = self.fluxo.trava();
        if e.curva != curva {
            e.mapa = curva.as_deref().map(Curva::mapa);
            e.curva = curva;
            e.versao += 1;
            drop(e);
            self.fluxo.mudou.notify_all();
        }
    }

    /// Limita a prévia ao trecho do corte: para no `fim` e recomeça do
    /// `inicio`.
    pub fn definir_janela(&mut self, inicio: f64, fim: f64) {
        let mut e = self.fluxo.trava();
        if e.janela != (inicio, fim) {
            e.janela = (inicio, fim);
            e.versao += 1;
            drop(e);
            self.fluxo.mudou.notify_all();
        }
    }

    /// Vai para `tempo` sem mudar se está tocando ou pausado.
    pub fn buscar(&mut self, tempo: f64) {
        let ultimo = 1.5 * self.fps.1 as f64 / self.fps.0 as f64;
        let teto = self
            .duracao
            .map_or(f64::INFINITY, |d| (d - ultimo).max(0.0));
        let tempo = tempo.clamp(0.0, teto);
        let e = self.fluxo.trava();
        let ocupada = !e.imagem_pronta && e.lancada.elapsed() < Duration::from_millis(1500);
        drop(e);
        if ocupada {
            // Arrastar a linha do tempo gera dezenas de buscas; só a
            // última importa quando a atual terminar de abrir.
            self.busca_pendente = Some(tempo);
        } else {
            self.lancar(tempo);
        }
    }

    pub fn tocar_em(&mut self, tempo: f64) {
        self.buscar(tempo);
        self.fluxo.trava().tocando = true;
    }

    pub fn pausar(&mut self) {
        let mut e = self.fluxo.trava();
        e.tocando = false;
        e.play = None;
    }

    /// Continua do ponto exato da pausa; no fim, recomeça.
    pub fn retomar(&mut self) {
        let (terminou, inicio) = {
            let e = self.fluxo.trava();
            (e.terminou(), e.janela.0)
        };
        if terminou {
            self.buscar(inicio);
        }
        self.fluxo.trava().tocando = true;
    }

    pub fn tocando(&self) -> bool {
        let e = self.fluxo.trava();
        e.tocando && (self.busca_pendente.is_some() || !e.terminou())
    }

    /// Tocando, mas ainda esperando a imagem e o som ficarem prontos.
    pub fn carregando(&self) -> bool {
        let e = self.fluxo.trava();
        e.tocando && !e.pronto()
    }

    /// Ainda há imagem de uma busca para chegar, mesmo pausado.
    pub fn esperando(&self) -> bool {
        let e = self.fluxo.trava();
        self.busca_pendente.is_some() || !e.imagem_pronta || (e.lidos == 0 && !e.quadros.is_empty())
    }

    /// Posição atual no arquivo, em segundos.
    pub fn tempo_atual(&self) -> f64 {
        self.busca_pendente
            .unwrap_or_else(|| self.fluxo.trava().posicao(Instant::now()))
    }

    /// Velocidade da curva na posição atual (1 sem curva).
    pub fn velocidade_atual(&self) -> f64 {
        let mut e = self.fluxo.trava();
        let agora = e.posicao(Instant::now());
        e.mapa.as_ref().map_or(1.0, |m| m.velocidade_em(agora))
    }

    pub fn terminou(&self) -> bool {
        self.busca_pendente.is_none() && self.fluxo.trava().terminou()
    }

    pub fn erro(&self) -> Option<String> {
        self.fluxo.trava().erro.clone()
    }

    /// Imagem que já deveria estar na tela, se houver uma nova. As que
    /// ficaram para trás são puladas.
    pub fn quadro_devido(&mut self) -> Option<Quadro> {
        if let Some(tempo) = self.busca_pendente {
            if self.fluxo.trava().imagem_pronta {
                self.lancar(tempo);
            }
        }
        let mut e = self.fluxo.trava();
        let agora = e.posicao(Instant::now()) + 0.002;
        let devidos = e.quadros.partition_point(|q| q.tempo <= agora);
        let mut tirados: Vec<Quadro> = e.quadros.drain(..devidos).collect();
        drop(e);
        if !tirados.is_empty() {
            self.fluxo.mudou.notify_all();
        }
        tirados.pop()
    }
}

impl Drop for SessaoPreview {
    fn drop(&mut self) {
        // Troca a geração para acordar e encerrar as threads.
        let velhos = self.fluxo.trava().nova_geracao(0.0);
        drop(velhos);
        self.fluxo.mudou.notify_all();
        self.processos.encerrar();
    }
}

/// Uma imagem do arquivo no instante `tempo`.
pub fn quadro_unico(caminho: &Path, tempo: f64, largura_max: u32) -> Option<Quadro> {
    let ffmpeg = crate::find_tool("ffmpeg")?;
    let origem = crate::probe_streams(caminho)?;
    quadro_em(&ffmpeg, caminho, &origem, tempo, largura_max)
}

/// Imagens espalhadas pela duração, entregues uma a uma. Para quando
/// `receber` devolve `false`.
pub fn miniaturas(
    caminho: &Path,
    quantas: usize,
    largura_max: u32,
    mut receber: impl FnMut(Quadro) -> bool,
) {
    let (Some(ffmpeg), Some(origem)) = (
        crate::find_tool("ffmpeg"),
        crate::probe_streams(caminho).filter(|s| s.tem_video),
    ) else {
        return;
    };
    let duracao = origem.duracao.unwrap_or(0.0);
    for i in 0..quantas {
        let tempo = duracao * (i as f64 + 0.5) / quantas as f64;
        let quadro = quadro_em(&ffmpeg, caminho, &origem, tempo, largura_max);
        if quadro.is_some_and(|q| !receber(q)) {
            return;
        }
    }
}

fn quadro_em(
    ffmpeg: &Path,
    caminho: &Path,
    origem: &crate::Streams,
    tempo: f64,
    largura_max: u32,
) -> Option<Quadro> {
    let largura = origem.largura as f64 * origem.aspecto_pixel;
    let (w, h) = encaixar(largura, origem.altura as f64, largura_max, !1);
    let mut cmd = Command::new(ffmpeg);
    sem_console(&mut cmd);
    let saida = cmd
        .args(["-hide_banner", "-nostdin", "-v", "error", "-ss"])
        .arg(format!("{tempo:.3}"))
        .arg("-i")
        .arg(caminho)
        .args(["-map", "0:v:0", "-frames:v", "1", "-vf"])
        .arg(format!("scale={w}:{h}"))
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    (saida.stdout.len() == w as usize * h as usize * 4).then_some(Quadro {
        largura: w,
        altura: h,
        rgba: saida.stdout,
        tempo,
    })
}

/// Forma de onda simplificada (picos por coluna) para a régua do editor.
pub fn forma_de_onda(caminho: &Path, colunas: usize) -> Vec<f32> {
    let Some(ffmpeg) = crate::find_tool("ffmpeg") else {
        return Vec::new();
    };
    let mut cmd = Command::new(ffmpeg);
    sem_console(&mut cmd);
    let Ok(mut filho) = cmd
        .args(["-hide_banner", "-nostdin", "-v", "error", "-i"])
        .arg(caminho)
        .args(["-map", "0:a:0", "-af", "aresample=8000:async=1:first_pts=0"])
        .args(["-ac", "1", "-f", "s16le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    // Um pico a cada 10 ms: um filme inteiro cabe em poucos megas.
    let mut picos: Vec<f32> = Vec::new();
    if let Some(saida) = filho.stdout.take() {
        let mut leitor = BufReader::with_capacity(1 << 16, saida);
        let mut trecho = [0u8; 160];
        while leitor.read_exact(&mut trecho).is_ok() {
            let pico = trecho
                .chunks_exact(2)
                .map(|p| i16::from_le_bytes([p[0], p[1]]).unsigned_abs())
                .max()
                .unwrap_or(0);
            picos.push(pico as f32 / 32768.0);
        }
    }
    let _ = filho.wait();
    let n = picos.len();
    if n == 0 || colunas == 0 {
        return Vec::new();
    }
    (0..colunas)
        .map(|i| {
            let de = (i * n / colunas).min(n - 1);
            let ate = ((i + 1) * n / colunas).clamp(de + 1, n);
            picos[de..ate].iter().copied().fold(0.0, f32::max)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curva::PontoCurva;

    /// Clipe com clarão branco e bipe de 1 kHz nos primeiros 0,1 s de
    /// cada segundo. Som em 44,1 kHz, como sai de muito celular.
    fn clipe(duracao: u32) -> Option<(tempfile::TempDir, PathBuf)> {
        let ffmpeg = crate::find_tool("ffmpeg")?;
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("clarão e bipe.mp4");
        let imagem = format!(
            "color=c=0x101010:s=320x240:r=30:d={duracao},\
             drawbox=c=white:t=fill:enable='lt(mod(t,1),0.1)'"
        );
        let som = format!("aevalsrc='0.8*sin(2*PI*1000*t)*lt(mod(t,1),0.1)':s=44100:d={duracao}");
        let status = Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "lavfi", "-i", &imagem, "-f", "lavfi", "-i", &som])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt"])
            .args(["yuv420p", "-c:a", "aac", "-b:a", "192k"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(status.success());
        Some((dir, video))
    }

    /// Limite para algo que tem de acontecer, por mais ocupada que a CPU
    /// esteja. Só estoura quando a prévia travou de verdade.
    const PRAZO: Duration = Duration::from_secs(30);

    /// Espera imagem e som ficarem prontos. Abrir o ffmpeg leva de 0,06 s
    /// a vários segundos conforme a CPU, e esse tempo não é o que os
    /// testes medem. O dispositivo conta como "abrindo" para o relógio
    /// virtual não tocar o começo antes da caixa simulada.
    fn esperar_pronta(sessao: &mut SessaoPreview) {
        let inicio = Instant::now();
        loop {
            sessao.fluxo().abrindo_saida();
            if sessao.busca_pendente.is_some() {
                sessao.quadro_devido();
            } else if sessao.fluxo().trava().pronto() {
                return;
            }
            assert!(inicio.elapsed() < PRAZO, "a prévia não abriu");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn abrir_pronta(video: &Path) -> SessaoPreview {
        let mut sessao = SessaoPreview::abrir(video).unwrap();
        esperar_pronta(&mut sessao);
        sessao
    }

    /// Dispositivo de som simulado: puxa 10 ms por vez em tempo real e
    /// anota em que instante do arquivo cada bipe e cada clarão saíram.
    struct Caixa {
        som: Vec<f32>,
        /// Quadros de som que a prévia entregou de verdade.
        entregues: u64,
        bipes: Vec<f64>,
        claroes: Vec<f64>,
        quieto: usize,
        claro: bool,
        imagens: u32,
        /// O dispositivo só pede mais som com uma imagem à espera na fila.
        /// Assim o teste não mede quanta CPU sobrou para o ffmpeg.
        espera_imagem: bool,
    }

    impl Caixa {
        fn nova() -> Self {
            Self {
                som: Vec::new(),
                entregues: 0,
                bipes: Vec::new(),
                claroes: Vec::new(),
                quieto: TAXA as usize,
                claro: false,
                imagens: 0,
                espera_imagem: true,
            }
        }

        /// Ouve até terem saído `segundos` de som de verdade.
        fn ouvir_som(&mut self, sessao: &mut SessaoPreview, segundos: f64) {
            let alvo = self.entregues + (segundos * TAXA_F) as u64;
            self.ouvir_ate(sessao, |caixa, _| caixa.entregues >= alvo);
        }

        /// Deixa o dispositivo pedindo por `segundos`, com ou sem som.
        fn ouvir(&mut self, sessao: &mut SessaoPreview, segundos: f64) {
            let alvo = self.som.len() + (segundos * TAXA_F) as usize;
            self.ouvir_ate(sessao, |caixa, _| caixa.som.len() >= alvo);
        }

        /// Espera o decodificador entregar a próxima imagem. Devolve quanto
        /// esperou, para o relógio do dispositivo descontar.
        fn esperar_imagem(&self, sessao: &SessaoPreview) -> Duration {
            let inicio = Instant::now();
            loop {
                let deve = {
                    let e = sessao.fluxo().trava();
                    e.quadros.is_empty() && e.imagem_acabou.is_none()
                };
                if !deve || !self.espera_imagem || sessao.busca_pendente.is_some() {
                    return inicio.elapsed();
                }
                sessao.fluxo().abrindo_saida();
                assert!(inicio.elapsed() < PRAZO, "a imagem não veio");
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        fn ouvir_ate(
            &mut self,
            sessao: &mut SessaoPreview,
            basta: impl Fn(&Self, &SessaoPreview) -> bool,
        ) {
            let mut comeco = Instant::now();
            let mut puxados = 0usize;
            while !basta(self, sessao) {
                comeco += self.esperar_imagem(sessao);
                assert!(
                    comeco.elapsed() < PRAZO,
                    "parou em {:.2}s com {:.2}s de som",
                    sessao.tempo_atual(),
                    self.entregues as f64 / TAXA_F
                );
                while puxados as f64 / TAXA_F > comeco.elapsed().as_secs_f64() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                let mut bloco = [[0.0f32; 2]; 480];
                let antes = sessao.fluxo().trava().lidos;
                sessao.fluxo().consumir(&mut bloco, Duration::ZERO);
                puxados += bloco.len();
                self.entregues += sessao.fluxo().trava().lidos - antes;
                let agora = sessao.tempo_atual();
                for (i, par) in bloco.iter().enumerate() {
                    self.som.push(par[0]);
                    if par[0].abs() > 0.2 {
                        if self.quieto > 4800 {
                            // `agora` é o começo do bloco (latência zero).
                            let v = sessao.velocidade_atual();
                            self.bipes.push(agora + i as f64 / TAXA_F * v);
                        }
                        self.quieto = 0;
                    } else {
                        self.quieto += 1;
                    }
                }
                if let Some(q) = imagem_conferida(sessao) {
                    let atraso = sessao.tempo_atual() - q.tempo;
                    let passo = 0.01 * sessao.velocidade_atual().max(1.0);
                    assert!(
                        !self.espera_imagem || atraso < 0.05 + passo,
                        "imagem de {:.3}s com {atraso:.3}s de atraso",
                        q.tempo
                    );
                    self.imagens += 1;
                    let claro = q.rgba[0] > 128;
                    if claro && !self.claro {
                        self.claroes.push(q.tempo);
                    }
                    self.claro = claro;
                }
            }
        }
    }

    /// A imagem da vez, que nunca pode ser adiantada nem mais velha que
    /// outra da fila cuja hora já chegou.
    fn imagem_conferida(sessao: &mut SessaoPreview) -> Option<Quadro> {
        let antes = sessao.tempo_atual();
        let mais_nova = {
            let e = sessao.fluxo().trava();
            let vencida = e.quadros.iter().rfind(|q| q.tempo <= antes);
            vencida.map(|q| q.tempo)
        };
        let q = sessao.quadro_devido()?;
        let agora = sessao.tempo_atual();
        assert!(
            mais_nova.is_none_or(|m| q.tempo >= m),
            "imagem de {:.3}s, com a de {mais_nova:?} já vencida",
            q.tempo
        );
        assert!(
            q.tempo < agora + 0.02,
            "imagem de {:.3}s antes da hora, em {agora:.3}s",
            q.tempo
        );
        Some(q)
    }

    fn longe_do_segundo(t: f64) -> f64 {
        (t - t.round()).abs()
    }

    #[test]
    fn som_e_imagem_juntos_por_varias_pausas_e_buscas() {
        let Some((_dir, video)) = clipe(20) else {
            return;
        };
        let mut sessao = abrir_pronta(&video);
        let mut caixa = Caixa::nova();
        for ciclo in 0..4 {
            caixa.ouvir_som(&mut sessao, 1.7);
            sessao.pausar();
            caixa.ouvir(&mut sessao, 0.05);
            let parado = sessao.tempo_atual();
            let antes = caixa.som.len();
            caixa.ouvir(&mut sessao, 0.3);
            assert!(
                caixa.som[antes..].iter().all(|a| *a == 0.0),
                "ciclo {ciclo}: saiu som depois da pausa"
            );
            assert_eq!(sessao.tempo_atual(), parado, "a linha do tempo andou");
            if ciclo == 1 {
                sessao.buscar(10.25);
                assert!(!sessao.tocando(), "buscar não pode dar play sozinho");
                assert!((sessao.tempo_atual() - 10.25).abs() < 1e-6);
            }
            esperar_pronta(&mut sessao);
            sessao.retomar();
        }
        caixa.ouvir_som(&mut sessao, 1.0);
        assert!(caixa.bipes.len() >= 5, "{:?}", caixa.bipes);
        assert!(caixa.claroes.len() >= 5, "{:?}", caixa.claroes);
        for b in &caixa.bipes {
            assert!(longe_do_segundo(*b) < 0.012, "bipe em {b:.3}");
        }
        for c in &caixa.claroes {
            assert!(longe_do_segundo(*c) < 0.045, "clarão em {c:.3}");
        }
    }

    /// Link lento ou computador ocupado: reabrir o vídeo demora mais que
    /// o atraso tolerado. A imagem tem de voltar, não reabrir para sempre.
    #[test]
    fn imagem_atrasada_volta_mesmo_com_abertura_lenta() {
        let Some((_dir, video)) = clipe(40) else {
            return;
        };
        let mut sessao = SessaoPreview::abrir(&video).unwrap();
        sessao.demora = Duration::from_millis(2500);
        sessao.buscar(0.0);
        esperar_pronta(&mut sessao);
        sessao.retomar();
        // O som corre dois segundos de uma vez: a imagem fica para trás.
        while sessao.tempo_atual() < 2.0 {
            let mut bloco = [[0.0f32; 2]; 480];
            sessao.fluxo().consumir(&mut bloco, Duration::ZERO);
        }
        let _ = sessao.quadro_devido();
        let mut caixa = Caixa::nova();
        caixa.espera_imagem = false;
        caixa.ouvir_ate(&mut sessao, |c, s| c.imagens > 20 || s.tempo_atual() > 28.0);
        assert!(
            caixa.imagens > 20,
            "{} imagens até {:.1}s",
            caixa.imagens,
            sessao.tempo_atual()
        );
    }

    /// O som depois de várias pausas é o mesmo som sem pausa nenhuma,
    /// amostra por amostra (fora dos 5 ms de rampa).
    #[test]
    fn pausar_nao_perde_nem_repete_uma_amostra() {
        let Some((_dir, video)) = clipe(6) else {
            return;
        };
        let tocar = |pausas: usize| {
            let mut sessao = SessaoPreview::abrir(&video).unwrap();
            let mut som = Vec::new();
            let mut proxima = 1;
            while som.len() < TAXA as usize * 3 {
                let mut bloco = [[0.0f32; 2]; 480];
                sessao.fluxo().consumir(&mut bloco, Duration::ZERO);
                let lidos = sessao.fluxo().trava().lidos as usize;
                let novos = lidos - som.len();
                som.extend(bloco[..novos].iter().map(|p| p[0]));
                if proxima <= pausas && som.len() > proxima * 22_000 {
                    proxima += 1;
                    sessao.pausar();
                    for _ in 0..3 {
                        let mut mudo = [[0.0f32; 2]; 480];
                        sessao.fluxo().consumir(&mut mudo, Duration::ZERO);
                        let lidos = sessao.fluxo().trava().lidos as usize;
                        let novos = lidos - som.len();
                        som.extend(mudo[..novos].iter().map(|p| p[0]));
                    }
                    sessao.retomar();
                }
                std::thread::sleep(Duration::from_millis(3));
            }
            som
        };
        let (inteiro, picado) = (tocar(0), tocar(5));
        let diferentes = inteiro
            .iter()
            .zip(&picado)
            .filter(|(a, b)| (**a - **b).abs() > 1e-4)
            .count();
        assert!(diferentes <= 5 * 2 * RAMPA, "{diferentes} amostras mudaram");
    }

    fn constante(v: f64, pitch_acompanha: bool) -> Curva {
        Curva {
            pontos: vec![
                PontoCurva {
                    tempo: 0.0,
                    velocidade: v,
                },
                PontoCurva {
                    tempo: 20.0,
                    velocidade: v,
                },
            ],
            pitch_acompanha,
        }
    }

    #[test]
    fn curva_ao_vivo_muda_ritmo_sem_salto_e_sem_buraco() {
        let Some((_dir, video)) = clipe(20) else {
            return;
        };
        let mut sessao = abrir_pronta(&video);
        let mut caixa = Caixa::nova();
        caixa.ouvir_som(&mut sessao, 1.0);
        for (v, pitch) in [(4.0, false), (0.25, true), (2.0, true), (0.5, false)] {
            let antes = sessao.tempo_atual();
            sessao.definir_curva(Some(constante(v, pitch)));
            assert!((sessao.tempo_atual() - antes).abs() < 0.02, "salto a {v}x");
            // A fila tem ~0,15 s do ritmo antigo; depois vale o novo.
            caixa.ouvir_som(&mut sessao, 0.3);
            assert!((sessao.velocidade_atual() - v).abs() < 1e-6);
            let (de, ouvidos) = (sessao.tempo_atual(), caixa.entregues);
            caixa.ouvir_som(&mut sessao, 1.2);
            let ouvidos = (caixa.entregues - ouvidos) as f64 / TAXA_F;
            let andou = (sessao.tempo_atual() - de) / ouvidos;
            assert!((andou / v - 1.0).abs() < 0.06, "a {v}x andou {andou:.2}x");
        }
        for b in &caixa.bipes {
            assert!(longe_do_segundo(*b) < 0.05, "bipe em {b:.3}");
        }
    }

    #[test]
    fn toca_ate_o_fim_do_corte_e_recomeca() {
        let Some((_dir, video)) = clipe(4) else {
            return;
        };
        let mut sessao = SessaoPreview::abrir(&video).unwrap();
        sessao.definir_janela(1.0, 2.0);
        sessao.tocar_em(1.0);
        esperar_pronta(&mut sessao);
        let mut caixa = Caixa::nova();
        // Os últimos 10 ms saem da fila antes de soarem.
        let ate_o_fim = |caixa: &mut Caixa, sessao: &mut SessaoPreview| {
            caixa.ouvir_ate(sessao, |_, s| s.terminou());
            caixa.ouvir(sessao, 0.05);
        };
        ate_o_fim(&mut caixa, &mut sessao);
        assert!(!sessao.tocando());
        let fim = sessao.tempo_atual();
        assert!((fim - 2.0).abs() < 0.001, "acabou em {fim:.4}");
        let ouvido = |c: &Caixa| c.entregues as f64 / TAXA_F;
        assert!((ouvido(&caixa) - 1.0).abs() < 0.001, "{}", ouvido(&caixa));
        // Esticar o corte depois do fim continua dali, sem reabrir nada.
        let geracao = sessao.fluxo().trava().geracao;
        sessao.definir_janela(1.0, 3.0);
        caixa.ouvir_ate(&mut sessao, |_, s| s.tempo_atual() > 2.3);
        ate_o_fim(&mut caixa, &mut sessao);
        assert_eq!(sessao.fluxo().trava().geracao, geracao);
        let fim = sessao.tempo_atual();
        assert!((fim - 3.0).abs() < 0.001, "acabou em {fim:.4}");
        // O resto do bloco cortado no primeiro fim (até 21 ms) não volta.
        let total = ouvido(&caixa);
        assert!((1.978..2.001).contains(&total), "saíram {total:.4}s");
        sessao.retomar();
        esperar_pronta(&mut sessao);
        caixa.ouvir_som(&mut sessao, 0.5);
        let t = sessao.tempo_atual();
        assert!((1.4..1.6).contains(&t), "recomeçou em {t:.2}");
    }

    /// Só som (música) e só imagem (GIF, gravação muda): as duas metades
    /// do player têm de andar, pausar e terminar sozinhas.
    #[test]
    fn toca_arquivo_so_com_som_e_so_com_imagem() {
        let Some((dir, video)) = clipe(2) else {
            return;
        };
        for (nome, tirar) in [("música.mp3", "-vn"), ("sem som.mp4", "-an")] {
            let arquivo = dir.path().join(nome);
            let ok = Command::new(crate::find_tool("ffmpeg").unwrap())
                .args(["-v", "error", "-i"])
                .arg(&video)
                .arg(tirar)
                .arg(&arquivo)
                .status()
                .unwrap();
            assert!(ok.success());
            let mut sessao = abrir_pronta(&arquivo);
            let mut caixa = Caixa::nova();
            caixa.ouvir_som(&mut sessao, 0.8);
            sessao.pausar();
            // O som some em 5 ms, para não estalar, e a posição vai junto.
            let ao_pausar = sessao.tempo_atual();
            caixa.ouvir(&mut sessao, 0.05);
            let parado = sessao.tempo_atual();
            assert!((0.0..0.02).contains(&(parado - ao_pausar)), "{nome}");
            caixa.ouvir(&mut sessao, 0.3);
            assert_eq!(sessao.tempo_atual(), parado, "{nome} andou pausado");
            sessao.retomar();
            caixa.ouvir_ate(&mut sessao, |_, s| s.terminou());
            caixa.ouvir(&mut sessao, 0.05);
            let fim = sessao.tempo_atual();
            assert!((1.95..2.15).contains(&fim), "{nome}: {fim:.2}");
            assert_eq!(caixa.bipes.is_empty(), tirar == "-an", "{nome}");
            assert_eq!(caixa.claroes.is_empty(), tirar == "-vn", "{nome}");
        }
    }

    #[test]
    fn sem_dispositivo_a_previa_anda_no_tempo_real() {
        let Some((_dir, video)) = clipe(40) else {
            return;
        };
        let mut sessao = SessaoPreview::abrir(&video).unwrap();
        let limite = Instant::now();
        while sessao.carregando() || sessao.tempo_atual() < 0.05 {
            assert!(limite.elapsed() < PRAZO, "não começou");
            std::thread::sleep(Duration::from_millis(5));
        }
        // O relógio é cobrado sempre. O ritmo das imagens também depende
        // da CPU que sobra: basta um trecho no ritmo certo.
        let comeco = Instant::now();
        let mut vistas = Vec::new();
        while vistas.last().is_none_or(|n| *n < 38) {
            assert!(
                comeco.elapsed() < PRAZO,
                "imagens a cada 1,5s: {vistas:?} {:?}",
                sessao.erro()
            );
            let (de, relogio) = (sessao.tempo_atual(), Instant::now());
            let mut imagens = 0;
            while relogio.elapsed().as_secs_f64() < 1.5 {
                imagens += imagem_conferida(&mut sessao).is_some() as usize;
                std::thread::sleep(Duration::from_millis(5));
            }
            let andou = sessao.tempo_atual() - de;
            let passou = relogio.elapsed().as_secs_f64();
            assert!(
                (andou - passou).abs() < 0.08,
                "andou {andou:.2}s em {passou:.2}s"
            );
            vistas.push(imagens);
        }
    }

    /// O dispositivo "null" do ALSA aceita tudo na hora e não toca nada.
    #[test]
    fn dispositivo_nulo_nao_dispara_a_linha_do_tempo() {
        let Some((_dir, video)) = clipe(10) else {
            return;
        };
        let sessao = SessaoPreview::abrir(&video).unwrap();
        let comeco = Instant::now();
        while comeco.elapsed().as_secs_f64() < 1.5 {
            let mut bloco = [[0.0f32; 2]; 1024];
            sessao.fluxo().consumir(&mut bloco, Duration::ZERO);
            std::thread::yield_now();
        }
        let t = sessao.tempo_atual();
        assert!(t < 1.5 + FOLGA_DISPOSITIVO + 0.1, "disparou para {t:.2}s");
    }

    #[test]
    fn dispositivo_que_morre_nao_congela_a_previa() {
        let Some((_dir, video)) = clipe(8) else {
            return;
        };
        let mut sessao = abrir_pronta(&video);
        Caixa::nova().ouvir_som(&mut sessao, 0.8);
        let (parado, quando) = (sessao.tempo_atual(), Instant::now());
        while sessao.tempo_atual() <= parado + 0.6 {
            assert!(quando.elapsed() < PRAZO, "congelou em {parado:.2}s");
            std::thread::sleep(Duration::from_millis(2));
        }
        // Só assume depois do silêncio, e não corre para compensar.
        let levou = quando.elapsed().as_secs_f64();
        assert!(levou > 1.15, "andou 0,6 s em {levou:.2}s");
    }

    /// O mesmo, sem relógio: quem decide é o tempo desde o último pedido.
    #[test]
    fn relogio_virtual_assume_no_prazo_e_nunca_antes() {
        let fluxo = FluxoAudio::novo((0.0, f64::INFINITY));
        let assume_apos = |ms: u64| {
            let mut e = fluxo.trava();
            e.saida = Saida::Dispositivo;
            e.tique_virtual = None;
            e.ultimo_pedido = Instant::now() - Duration::from_millis(ms);
            drop(e);
            fluxo.vigiar();
            let assumiu = fluxo.trava().tique_virtual.is_some();
            assumiu
        };
        assert!(!assume_apos(0));
        assert!(assume_apos(700), "demorou para notar o dispositivo morto");
    }

    #[test]
    fn arrastar_a_linha_do_tempo_termina_no_ultimo_ponto() {
        let Some((_dir, video)) = clipe(20) else {
            return;
        };
        let mut sessao = SessaoPreview::abrir(&video).unwrap();
        sessao.pausar();
        for i in 0..60 {
            sessao.buscar(i as f64 / 5.0);
            sessao.quadro_devido();
            std::thread::sleep(Duration::from_millis(4));
        }
        let limite = Instant::now();
        let ultimo = loop {
            if let Some(q) = sessao.quadro_devido() {
                if (q.tempo - 11.8).abs() < 0.04 {
                    break q.tempo;
                }
            }
            assert!(limite.elapsed() < PRAZO, "não chegou ao fim da busca");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!((sessao.tempo_atual() - ultimo).abs() < 0.04);
        assert!(!sessao.tocando());
    }

    #[test]
    fn arquivo_ruim_da_erro_legivel() {
        if crate::find_tool("ffmpeg").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let ruim = dir.path().join("quebrado.mp4");
        std::fs::write(&ruim, b"isto nao e um video").unwrap();
        let erro = SessaoPreview::abrir(&ruim).err().unwrap();
        assert!(erro.contains("Não consegui ler"), "{erro}");
    }

    #[test]
    fn teto_do_preview() {
        assert_eq!(dimensoes_preview(1920, 1080), (854, 480));
        assert_eq!(dimensoes_preview(3840, 2160), (854, 480));
        assert_eq!(dimensoes_preview(640, 480), (640, 480));
        assert_eq!(dimensoes_preview(1080, 1920), (270, 480));
    }
}
