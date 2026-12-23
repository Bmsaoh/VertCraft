//! Esticador de áudio da curva de velocidade.
//!
//! Recebe o PCM da fonte (48 kHz estéreo) e devolve o PCM já no ritmo da
//! curva, bloco a bloco. A prévia e a exportação usam este mesmo código:
//! o que se ouve no editor é o que sai no arquivo.
//!
//! - Tom acompanha: reamostragem com filtro sinc (efeito fita).
//! - Tom normal: WSOLA, janelas de Hann somadas e alinhadas pela
//!   semelhança da onda, para mudar o ritmo sem mudar o tom.

use crate::curva::{Curva, MapaTempo};
use std::sync::OnceLock;

pub const TAXA: u32 = 48_000;
const TAXA_F: f64 = TAXA as f64;

/// Metade da janela do WSOLA: 21 ms, cobre voz grave e música.
const SALTO: usize = 1024;
/// Quanto o WSOLA procura para cada lado do ponto ideal (13 ms).
const BUSCA: i64 = 640;
/// Passagem suave ao trocar de modo com o som tocando (10 ms).
const EMENDA: usize = 480;
/// Zeros do sinc de cada lado e resolução da tabela.
const LOBOS: usize = 16;
const PASSOS: usize = 512;
/// Fonte já lida que continua guardada, para o filtro e para a busca.
const MARGEM: i64 = 4096;

type Par = [f32; 2];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Modo {
    Direto,
    Fita,
    TomNormal,
}

/// Trecho de saída com o instante da fonte em que começa e termina.
pub struct Bloco {
    pub pcm: Vec<i16>,
    pub fonte_inicio: f64,
    pub fonte_fim: f64,
}

pub struct Esticador {
    entrada: Vec<Par>,
    /// Quadro da fonte (contado desde `origem`) em `entrada[0]`.
    base: i64,
    acabou: bool,
    /// Instante do arquivo do primeiro quadro recebido.
    origem: f64,
    mapa: Option<MapaTempo>,
    modo: Modo,
    /// Âncora da curva atual: posição de saída no mapa e quadros já
    /// gerados desde que ela entrou em vigor.
    ancora_saida: f64,
    gerados: u64,
    /// WSOLA: onde continuaria a última janela usada.
    continua: i64,
    /// Áudio do modo anterior, para emendar sem estalo.
    emenda: Vec<Par>,
}

fn tabela_sinc() -> &'static [f32] {
    static TABELA: OnceLock<Vec<f32>> = OnceLock::new();
    TABELA.get_or_init(|| {
        (0..=LOBOS * PASSOS + 1)
            .map(|i| {
                let x = i as f64 / PASSOS as f64;
                if x == 0.0 {
                    return 1.0;
                }
                let px = std::f64::consts::PI * x;
                let r = (x / LOBOS as f64).min(1.0) * std::f64::consts::PI;
                let blackman = 0.42 + 0.5 * r.cos() + 0.08 * (2.0 * r).cos();
                (px.sin() / px * blackman) as f32
            })
            .collect()
    })
}

fn janela() -> &'static [f32] {
    static JANELA: OnceLock<Vec<f32>> = OnceLock::new();
    // Metade que sobe da Hann; a que desce é 1 menos ela, então a soma
    // das duas janelas é sempre 1 e o volume não muda.
    JANELA.get_or_init(|| {
        (0..SALTO)
            .map(|i| {
                let x = (i as f64 + 0.5) / SALTO as f64;
                (0.5 - 0.5 * (std::f64::consts::PI * x).cos()) as f32
            })
            .collect()
    })
}

impl Esticador {
    /// `origem`: instante do arquivo do primeiro quadro de áudio.
    pub fn novo(origem: f64, curva: Option<&Curva>) -> Self {
        let mut novo = Self {
            entrada: Vec::new(),
            base: 0,
            acabou: false,
            origem,
            mapa: None,
            modo: Modo::Direto,
            ancora_saida: 0.0,
            gerados: 0,
            continua: 0,
            emenda: Vec::new(),
        };
        novo.aplicar(curva, 0.0);
        novo
    }

    fn aplicar(&mut self, curva: Option<&Curva>, quadro: f64) {
        let curva = curva.filter(|c| !c.neutra());
        self.modo = match curva {
            None => Modo::Direto,
            Some(c) if c.pitch_acompanha => Modo::Fita,
            Some(_) => Modo::TomNormal,
        };
        self.mapa = curva.map(Curva::mapa);
        let fonte = self.origem + quadro / TAXA_F;
        self.ancora_saida = match &self.mapa {
            Some(mapa) => mapa.saida_em(fonte),
            None => fonte,
        };
        self.gerados = 0;
    }

    /// Troca a curva sem parar o som: a nova vale do ponto em que a
    /// geração está, sem salto na fonte.
    pub fn definir_curva(&mut self, curva: Option<&Curva>) {
        let quadro = self.quadro_em(0);
        let anterior = self.modo;
        let mut cauda = Vec::new();
        if anterior == Modo::TomNormal {
            cauda.extend((0..EMENDA as i64).map(|i| self.amostra(self.continua + i)));
        } else if anterior == Modo::Fita {
            cauda.extend((0..EMENDA).map(|i| self.reamostrar(i)));
        }
        self.aplicar(curva, quadro);
        if self.modo == Modo::TomNormal && anterior != Modo::TomNormal {
            self.continua = quadro.round() as i64;
        }
        if self.modo != anterior {
            self.emenda = cauda;
        }
    }

    pub fn alimentar(&mut self, amostras: &[i16]) {
        self.entrada.extend(
            amostras
                .chunks_exact(2)
                .map(|p| [p[0] as f32 / 32768.0, p[1] as f32 / 32768.0]),
        );
    }

    /// A fonte acabou: o que faltar vira silêncio.
    pub fn encerrar(&mut self) {
        self.acabou = true;
    }

    /// Instante do arquivo do próximo quadro a gerar.
    pub fn posicao(&self) -> f64 {
        self.origem + self.quadro_em(0) / TAXA_F
    }

    /// Quadro da fonte (fracionário) que toca `adiante` quadros à frente.
    fn quadro_em(&self, adiante: usize) -> f64 {
        let saida = self.ancora_saida + (self.gerados + adiante as u64) as f64 / TAXA_F;
        let fonte = match &self.mapa {
            Some(mapa) => mapa.fonte_em(saida),
            None => saida,
        };
        (fonte - self.origem) * TAXA_F
    }

    fn amostra(&self, quadro: i64) -> Par {
        usize::try_from(quadro - self.base)
            .ok()
            .and_then(|i| self.entrada.get(i).copied())
            .unwrap_or([0.0; 2])
    }

    fn tem_ate(&self, quadro: i64) -> bool {
        self.acabou || quadro <= self.base + self.entrada.len() as i64
    }

    /// Próximo bloco de saída, ou `None` se falta entrada.
    pub fn gerar(&mut self) -> Option<Bloco> {
        let fonte_inicio = self.posicao();
        let mut bloco = match self.modo {
            Modo::Direto => self.gerar_direto()?,
            Modo::Fita => self.gerar_fita()?,
            Modo::TomNormal => self.gerar_tom_normal()?,
        };
        let emenda = std::mem::take(&mut self.emenda);
        let n = emenda.len().min(bloco.len());
        for (i, (novo, velho)) in bloco.iter_mut().zip(&emenda).enumerate() {
            let g = (i as f32 + 0.5) / n as f32;
            for c in 0..2 {
                novo[c] = velho[c] * (1.0 - g) + novo[c] * g;
            }
        }
        self.gerados += bloco.len() as u64;
        self.descartar_lidos();
        let pcm = bloco
            .iter()
            .flat_map(|par| par.map(|a| (a * 32768.0).round().clamp(-32768.0, 32767.0) as i16))
            .collect();
        Some(Bloco {
            pcm,
            fonte_inicio,
            fonte_fim: self.posicao(),
        })
    }

    fn gerar_direto(&self) -> Option<Vec<Par>> {
        let inicio = self.quadro_em(0).round() as i64;
        let fim = inicio + SALTO as i64;
        self.tem_ate(fim)
            .then(|| (inicio..fim).map(|q| self.amostra(q)).collect())
    }

    fn gerar_fita(&self) -> Option<Vec<Par>> {
        let alcance = (LOBOS as f64 * crate::curva::VEL_MAX * 1.1) as i64 + 2;
        let ultimo = self.quadro_em(SALTO).ceil() as i64;
        self.tem_ate(ultimo + alcance)
            .then(|| (0..SALTO).map(|i| self.reamostrar(i)).collect())
    }

    /// Valor da fonte no instante do quadro de saída, com o corte do
    /// filtro acompanhando a velocidade (sem chiado ao acelerar).
    fn reamostrar(&self, adiante: usize) -> Par {
        let centro = self.quadro_em(adiante);
        let velocidade = match &self.mapa {
            Some(mapa) => mapa.velocidade_em(self.origem + centro / TAXA_F),
            None => 1.0,
        };
        let corte = (0.96 / velocidade.max(1.0)) as f32;
        let alcance = LOBOS as f64 / corte as f64;
        let tabela = tabela_sinc();
        let (de, ate) = (
            (centro - alcance).ceil() as i64,
            (centro + alcance).floor() as i64,
        );
        let mut soma = [0.0f32; 2];
        for q in de..=ate {
            let x = (q as f64 - centro).abs() as f32 * corte * PASSOS as f32;
            let i = x as usize;
            let frac = x - i as f32;
            let Some(par) = tabela.get(i..i + 2) else {
                continue;
            };
            let peso = par[0] + (par[1] - par[0]) * frac;
            let a = self.amostra(q);
            soma[0] += a[0] * peso;
            soma[1] += a[1] * peso;
        }
        soma.map(|s| s * corte)
    }

    fn gerar_tom_normal(&mut self) -> Option<Vec<Par>> {
        let salto = SALTO as i64;
        // O centro da nova janela cai no instante certo da curva.
        let alvo = self.quadro_em(SALTO).round() as i64 - salto;
        if !self.tem_ate(alvo.max(self.continua) + BUSCA + 2 * salto) {
            return None;
        }
        let escolhido = self.mais_parecido(alvo);
        let sobe = janela();
        let bloco = (0..SALTO)
            .map(|i| {
                let velho = self.amostra(self.continua + i as i64);
                let novo = self.amostra(escolhido + i as i64);
                [
                    velho[0] * (1.0 - sobe[i]) + novo[0] * sobe[i],
                    velho[1] * (1.0 - sobe[i]) + novo[1] * sobe[i],
                ]
            })
            .collect();
        self.continua = escolhido + salto;
        Some(bloco)
    }

    /// Começo de janela, perto de `alvo`, cuja onda mais se parece com a
    /// continuação natural do que já está tocando.
    fn mais_parecido(&self, alvo: i64) -> i64 {
        let mono = |q: i64| {
            let a = self.amostra(q);
            a[0] + a[1]
        };
        let nota = |candidato: i64, passo: usize| {
            let (mut cruzada, mut ea, mut eb) = (0.0f32, 1e-6f32, 1e-6f32);
            for i in (0..SALTO as i64).step_by(passo) {
                let (a, b) = (mono(self.continua + i), mono(candidato + i));
                cruzada += a * b;
                ea += a * a;
                eb += b * b;
            }
            // Empate (silêncio, nota longa) fica com o mais perto do alvo.
            let longe = (candidato - alvo).abs() as f32 / BUSCA as f32;
            cruzada / (ea * eb).sqrt() - 0.02 * longe
        };
        let melhor = |candidatos: &mut dyn Iterator<Item = i64>, passo: usize| {
            candidatos
                .map(|c| (nota(c, passo), c))
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map_or(alvo, |(_, c)| c)
        };
        let natural = self.continua;
        let grosso = melhor(
            &mut (alvo - BUSCA..=alvo + BUSCA)
                .step_by(8)
                .chain(((natural - alvo).abs() <= BUSCA).then_some(natural)),
            8,
        );
        melhor(&mut (grosso - 7..=grosso + 7), 2)
    }

    fn descartar_lidos(&mut self) {
        let mut manter = self.quadro_em(0) as i64;
        if self.modo == Modo::TomNormal {
            manter = manter.min(self.continua);
        }
        let sobra = (manter - MARGEM - self.base).min(self.entrada.len() as i64);
        // Em lotes: tirar do começo do vetor move todo o resto.
        if sobra > 32_768 {
            self.entrada.drain(..sobra as usize);
            self.base += sobra;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curva::PontoCurva;

    fn constante(v: f64, pitch_acompanha: bool) -> Curva {
        rampa(v, v, pitch_acompanha)
    }

    fn rampa(a: f64, b: f64, pitch_acompanha: bool) -> Curva {
        Curva {
            pontos: vec![
                PontoCurva {
                    tempo: 0.0,
                    velocidade: a,
                },
                PontoCurva {
                    tempo: 10.0,
                    velocidade: b,
                },
            ],
            pitch_acompanha,
        }
    }

    fn tom(hz: f64, segundos: f64) -> Vec<i16> {
        (0..(segundos * TAXA_F) as usize)
            .flat_map(|i| {
                let a = (std::f64::consts::TAU * hz * i as f64 / TAXA_F).sin() * 16_000.0;
                [a as i16; 2]
            })
            .collect()
    }

    fn processar(fonte: &[i16], curva: Option<&Curva>, segundos: f64) -> Vec<i16> {
        let mut e = Esticador::novo(0.0, curva);
        let mut saida = Vec::new();
        for pedaco in fonte.chunks(3000) {
            e.alimentar(pedaco);
            while let Some(b) = e.gerar() {
                saida.extend(b.pcm);
            }
        }
        e.encerrar();
        while saida.len() < (segundos * TAXA_F) as usize * 2 {
            saida.extend(e.gerar().unwrap().pcm);
        }
        saida.truncate((segundos * TAXA_F) as usize * 2);
        saida
    }

    /// Frequência por cruzamentos de zero no miolo do sinal.
    fn frequencia(pcm: &[i16]) -> f64 {
        let esquerdo: Vec<i16> = pcm.iter().step_by(2).copied().collect();
        let miolo = &esquerdo[4800..esquerdo.len() - 4800];
        let subidas = miolo.windows(2).filter(|p| p[0] < 0 && p[1] >= 0).count();
        subidas as f64 / (miolo.len() as f64 / TAXA_F)
    }

    /// Maior degrau entre amostras vizinhas: estalo aparece aqui.
    fn maior_degrau(pcm: &[i16]) -> i32 {
        pcm.chunks_exact(2)
            .zip(pcm.chunks_exact(2).skip(1))
            .map(|(a, b)| (a[0] as i32 - b[0] as i32).abs())
            .max()
            .unwrap()
    }

    #[test]
    fn sem_curva_nao_altera_uma_amostra() {
        let fonte = tom(440.0, 1.0);
        assert_eq!(processar(&fonte, None, 1.0), fonte);
        let reta = Curva::reta(10.0);
        assert_eq!(processar(&fonte, Some(&reta), 1.0), fonte);
    }

    #[test]
    fn tom_acompanha_ou_fica_conforme_a_opcao() {
        let fonte = tom(440.0, 8.0);
        for v in [0.25f64, 0.5, 1.5, 2.0, 4.0] {
            let dura = (8.0 / v).min(4.0) - 0.2;
            let fita = frequencia(&processar(&fonte, Some(&constante(v, true)), dura));
            assert!((fita / (440.0 * v) - 1.0).abs() < 0.01, "{v}x fita: {fita}");
            let normal = frequencia(&processar(&fonte, Some(&constante(v, false)), dura));
            assert!((normal / 440.0 - 1.0).abs() < 0.01, "{v}x normal: {normal}");
        }
    }

    #[test]
    fn volume_nao_muda_e_nao_satura() {
        let fonte = tom(220.0, 8.0);
        for v in [0.4, 1.0, 1.7, 3.0] {
            for pitch in [false, true] {
                let saida = processar(&fonte, Some(&rampa(v, 1.2, pitch)), 2.0);
                let pico = saida[9600..].iter().map(|a| a.abs()).max().unwrap();
                assert!((15_000..=16_800).contains(&pico), "{v}x {pitch}: {pico}");
            }
        }
    }

    #[test]
    fn rampa_que_cruza_1x_nao_estala() {
        let fonte = tom(300.0, 10.0);
        for pitch in [false, true] {
            let saida = processar(&fonte, Some(&rampa(0.6, 1.6, pitch)), 8.0);
            // 300 Hz a 16000 de pico anda no máximo ~630 por amostra;
            // a 1,6x, ~1010.
            let degrau = maior_degrau(&saida);
            assert!(degrau < 1200, "pitch {pitch}: degrau de {degrau}");
        }
    }

    /// Estalos na fonte têm de sair no instante que o mapa prevê.
    #[test]
    fn eventos_caem_onde_o_mapa_diz() {
        let mut fonte = vec![0i16; 10 * TAXA as usize * 2];
        for s in 1..10 {
            for i in 0..2400 {
                let a = (std::f64::consts::TAU * 1000.0 * i as f64 / TAXA_F).sin() * 20_000.0;
                let q = s * TAXA as usize + i;
                fonte[q * 2] = a as i16;
                fonte[q * 2 + 1] = a as i16;
            }
        }
        for pitch in [false, true] {
            let curva = rampa(0.5, 3.0, pitch);
            let mapa = curva.mapa();
            let total = mapa.saida_em(10.0);
            let saida = processar(&fonte, Some(&curva), total);
            let mut achados = Vec::new();
            let mut silencio = TAXA as usize;
            for (i, par) in saida.chunks_exact(2).enumerate() {
                if par[0].unsigned_abs() > 4000 {
                    if silencio > 2400 {
                        achados.push(i as f64 / TAXA_F);
                    }
                    silencio = 0;
                } else {
                    silencio += 1;
                }
            }
            assert_eq!(achados.len(), 9, "pitch {pitch}: {achados:?}");
            for (s, achado) in (1..10).zip(achados) {
                let previsto = mapa.saida_em(s as f64);
                assert!(
                    (achado - previsto).abs() < 0.030,
                    "pitch {pitch}, evento {s}: {achado:.3} x {previsto:.3}"
                );
            }
        }
    }

    #[test]
    fn trocar_curva_tocando_continua_do_mesmo_ponto() {
        let mut e = Esticador::novo(5.0, None);
        e.alimentar(&tom(300.0, 9.0));
        let trocas = [
            Some(constante(2.0, false)),
            Some(constante(0.5, true)),
            Some(constante(3.0, true)),
            None,
            Some(constante(0.7, false)),
        ];
        let mut saida = Vec::new();
        let mut esperado = 5.0;
        for curva in &trocas {
            e.definir_curva(curva.as_ref());
            assert!((e.posicao() - esperado).abs() < 1e-6);
            for _ in 0..12 {
                let b = e.gerar().unwrap();
                assert!((b.fonte_inicio - esperado).abs() < 1e-6);
                esperado = b.fonte_fim;
                saida.extend(b.pcm);
            }
        }
        let degrau = maior_degrau(&saida);
        assert!(degrau < 2100, "estalo na troca: {degrau}");
    }
}
