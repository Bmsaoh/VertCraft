//! Curva de velocidade do CapCutzinho: pontos de controle
//! (tempo em segundos, velocidade), interpolação suave, presets e o
//! mapa fonte <-> saída que a prévia, o áudio e a exportação dividem.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PontoCurva {
    pub tempo: f64,
    pub velocidade: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Curva {
    pub pontos: Vec<PontoCurva>,
    /// Pitch acompanha a velocidade (efeito fita) ou fica normal.
    pub pitch_acompanha: bool,
}

impl Default for Curva {
    fn default() -> Self {
        Self {
            pontos: vec![
                PontoCurva {
                    tempo: 0.0,
                    velocidade: 1.0,
                },
                PontoCurva {
                    tempo: 10.0,
                    velocidade: 1.0,
                },
            ],
            pitch_acompanha: false,
        }
    }
}

pub const VEL_MIN: f64 = 0.25;
pub const VEL_MAX: f64 = 4.0;

/// Menor distância entre dois pontos vizinhos, em segundos.
const PASSO_MIN: f64 = 0.001;
/// Teto de células do mapa de tempo. Também limita a expressão que vai
/// para o ffmpeg: o Windows aceita ~32 mil caracteres por comando.
const MAX_CELULAS: usize = 200;
/// Células por trecho em rampa: erro bem abaixo de um quadro de vídeo.
const CELULAS_POR_RAMPA: usize = 32;

impl Curva {
    /// Ordena, limita velocidades e garante um ponto em cada ponta.
    pub fn normalizada(mut self, duracao: f64) -> Self {
        let duracao = duracao.max(0.1);
        self.pontos
            .retain(|p| p.tempo.is_finite() && p.velocidade.is_finite());
        for p in &mut self.pontos {
            p.tempo = p.tempo.clamp(0.0, duracao);
            p.velocidade = p.velocidade.clamp(VEL_MIN, VEL_MAX);
        }
        self.pontos.sort_by(|a, b| a.tempo.total_cmp(&b.tempo));
        self.pontos
            .dedup_by(|a, b| (a.tempo - b.tempo).abs() < PASSO_MIN);
        if self.pontos.is_empty() {
            self.pontos.push(PontoCurva {
                tempo: 0.0,
                velocidade: 1.0,
            });
        }
        let primeiro = self.pontos[0];
        if primeiro.tempo < PASSO_MIN {
            self.pontos[0].tempo = 0.0;
        } else {
            self.pontos.insert(
                0,
                PontoCurva {
                    tempo: 0.0,
                    ..primeiro
                },
            );
        }
        let i = self.pontos.len() - 1;
        let ultimo = self.pontos[i];
        if i > 0 && ultimo.tempo > duracao - PASSO_MIN {
            self.pontos[i].tempo = duracao;
        } else {
            self.pontos.push(PontoCurva {
                tempo: duracao,
                ..ultimo
            });
        }
        self
    }

    /// Curva que não muda nada: tudo a 1x.
    pub fn neutra(&self) -> bool {
        self.pontos
            .iter()
            .all(|p| (p.velocidade - 1.0).abs() < 0.005)
    }

    /// Velocidade no instante `t`. Entre dois pontos a passagem é um "S"
    /// suave em escala de razão (de 0,5x a 2x o meio é 1x): é a forma
    /// desenhada no editor e a que soa uniforme quando o tom acompanha.
    pub fn velocidade_em(&self, t: f64) -> f64 {
        let pts = &self.pontos;
        let Some(primeiro) = pts.first() else {
            return 1.0;
        };
        if t <= primeiro.tempo {
            return primeiro.velocidade;
        }
        let i = pts.partition_point(|p| p.tempo < t);
        if i >= pts.len() {
            return pts[pts.len() - 1].velocidade;
        }
        let (a, b) = (pts[i - 1], pts[i]);
        let largura = (b.tempo - a.tempo).max(f64::EPSILON);
        let x = ((t - a.tempo) / largura).clamp(0.0, 1.0);
        let s = x * x * (3.0 - 2.0 * x);
        let razao = b.velocidade.max(VEL_MIN) / a.velocidade.max(VEL_MIN);
        a.velocidade * razao.powf(s)
    }

    /// Mapa fonte <-> saída desta curva.
    pub fn mapa(&self) -> MapaTempo {
        MapaTempo::novo(self)
    }

    /// Duração de saída prevista entre `inicio` e `fim` (segundos da
    /// origem). Para consultas repetidas, guarde o `mapa()`.
    pub fn duracao_saida(&self, inicio: f64, fim: f64) -> f64 {
        if fim <= inicio {
            return 0.0;
        }
        let mapa = self.mapa();
        mapa.saida_em(fim) - mapa.saida_em(inicio)
    }

    pub fn reta(duracao: f64) -> Self {
        Self {
            pontos: vec![
                PontoCurva {
                    tempo: 0.0,
                    velocidade: 1.0,
                },
                PontoCurva {
                    tempo: duracao.max(0.1),
                    velocidade: 1.0,
                },
            ],
            pitch_acompanha: false,
        }
    }

    /// Presets prontos como frações da duração: (nome, [(fração, vel)]).
    pub fn presets() -> &'static [(&'static str, &'static [(f64, f64)])] {
        // Pontos normalizados 0..1 (padrão Alight Motion).
        &[
            ("Normal", &[(0.0, 1.0), (1.0, 1.0)]),
            ("Rampa suave", &[(0.0, 0.5), (0.35, 1.0), (1.0, 1.5)]),
            (
                "Câmera lenta",
                &[(0.0, 1.5), (0.4, 0.4), (0.6, 0.4), (1.0, 1.5)],
            ),
            ("Acelera no fim", &[(0.0, 1.0), (0.7, 1.0), (1.0, 3.0)]),
            (
                "Pulso",
                &[(0.0, 1.0), (0.3, 2.5), (0.5, 0.6), (0.7, 2.5), (1.0, 1.0)],
            ),
            (
                "Impacto",
                &[
                    (0.0, 2.0),
                    (0.45, 2.0),
                    (0.55, 0.25),
                    (0.75, 1.0),
                    (1.0, 1.0),
                ],
            ),
            ("Vai e volta", &[(0.0, 0.5), (0.5, 2.0), (1.0, 0.5)]),
            (
                "Freia e dispara",
                &[(0.0, 1.0), (0.4, 0.25), (0.6, 0.25), (0.7, 3.0), (1.0, 3.0)],
            ),
        ]
    }

    pub fn de_preset(nome: &str, duracao: f64) -> Option<Self> {
        let (_, fracoes) = Self::presets().iter().find(|(n, _)| *n == nome)?;
        Some(
            Self {
                pontos: fracoes
                    .iter()
                    .map(|(f, v)| PontoCurva {
                        tempo: f * duracao.max(0.1),
                        velocidade: *v,
                    })
                    .collect(),
                pitch_acompanha: false,
            }
            .normalizada(duracao),
        )
    }

    /// Texto do CLI/core: "0:1,2.5:0.5,5:2" (tempo:velocidade).
    pub fn para_texto(&self) -> String {
        self.pontos
            .iter()
            .map(|p| format!("{:.3}:{:.3}", p.tempo, p.velocidade))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn de_texto(texto: &str) -> Result<Self, String> {
        let mut pontos = Vec::new();
        for parte in texto.split(',') {
            let (t, v) = parte
                .trim()
                .split_once(':')
                .ok_or_else(|| format!("Ponto de curva inválido: {parte}"))?;
            let tempo: f64 = t.trim().parse().map_err(|_| "Tempo da curva inválido.")?;
            let velocidade: f64 = v
                .trim()
                .parse()
                .map_err(|_| "Velocidade da curva inválida.")?;
            if !tempo.is_finite() || tempo < 0.0 || !(VEL_MIN..=VEL_MAX).contains(&velocidade) {
                return Err("Ponto da curva fora do intervalo (velocidade 0,25 a 4).".into());
            }
            pontos.push(PontoCurva { tempo, velocidade });
        }
        if pontos.len() < 2 {
            return Err("A curva precisa de pelo menos dois pontos.".into());
        }
        Ok(Self {
            pontos,
            pitch_acompanha: false,
        })
    }
}

/// Nó do mapa: instante na fonte, instante na saída e lentidão (1/v).
#[derive(Debug, Clone, Copy, PartialEq)]
struct No {
    fonte: f64,
    saida: f64,
    lentidao: f64,
}

/// Correspondência entre o tempo do arquivo e o tempo já acelerado.
///
/// A curva vira células em que a lentidão varia em linha reta, então a
/// ida e a volta têm fórmula fechada (uma parábola por célula). Prévia,
/// áudio e exportação consultam este mesmo mapa: não existe uma conta
/// para "ver" e outra para "exportar".
#[derive(Debug, Clone, PartialEq)]
pub struct MapaTempo {
    nos: Vec<No>,
}

impl MapaTempo {
    pub fn novo(curva: &Curva) -> Self {
        let pts = &curva.pontos;
        let mut tempos: Vec<f64> = Vec::new();
        if pts.len() > MAX_CELULAS {
            // Curva com pontos demais (só pela linha de comando): grade
            // uniforme, para a expressão do ffmpeg caber no comando.
            let (a, b) = (pts[0].tempo, pts[pts.len() - 1].tempo);
            tempos.extend((0..=MAX_CELULAS).map(|i| a + (b - a) * i as f64 / MAX_CELULAS as f64));
        } else if let Some(primeiro) = pts.first() {
            let rampa = |par: &[PontoCurva]| (par[0].velocidade - par[1].velocidade).abs() > 1e-6;
            let rampas = pts.windows(2).filter(|par| rampa(par)).count().max(1);
            let livres = MAX_CELULAS - (pts.len() - 1).min(MAX_CELULAS);
            let por_rampa = (1 + livres / rampas).min(CELULAS_POR_RAMPA);
            tempos.push(primeiro.tempo);
            for par in pts.windows(2) {
                let n = if rampa(par) { por_rampa } else { 1 };
                let (a, b) = (par[0].tempo, par[1].tempo);
                tempos.extend((1..=n).map(|i| a + (b - a) * i as f64 / n as f64));
            }
        } else {
            tempos.push(0.0);
        }
        let mut nos: Vec<No> = Vec::with_capacity(tempos.len());
        for fonte in tempos {
            let lentidao = 1.0 / curva.velocidade_em(fonte).clamp(VEL_MIN, VEL_MAX);
            let saida = match nos.last() {
                Some(n) if fonte <= n.fonte => continue,
                Some(n) => n.saida + (fonte - n.fonte) * (n.lentidao + lentidao) / 2.0,
                // Antes do primeiro ponto vale a velocidade dele.
                None => fonte * lentidao,
            };
            nos.push(No {
                fonte,
                saida,
                lentidao,
            });
        }
        Self { nos }
    }

    /// Célula `i` como (início, inclinação, meia-curvatura).
    fn celula(&self, i: usize) -> (No, f64) {
        let a = self.nos[i];
        let curvatura = match self.nos.get(i + 1) {
            Some(b) => (b.lentidao - a.lentidao) / (2.0 * (b.fonte - a.fonte)),
            None => 0.0,
        };
        (a, curvatura)
    }

    /// Segundos de saída no instante `fonte` do arquivo.
    pub fn saida_em(&self, fonte: f64) -> f64 {
        let i = self.nos.partition_point(|n| n.fonte <= fonte);
        if i == 0 {
            let a = self.nos[0];
            return a.saida + (fonte - a.fonte) * a.lentidao;
        }
        let (a, c) = self.celula(i - 1);
        let x = fonte - a.fonte;
        a.saida + x * (a.lentidao + c * x)
    }

    /// Instante do arquivo que aparece aos `saida` segundos de saída.
    pub fn fonte_em(&self, saida: f64) -> f64 {
        let i = self.nos.partition_point(|n| n.saida <= saida);
        if i == 0 {
            let a = self.nos[0];
            return a.fonte + (saida - a.saida) / a.lentidao;
        }
        let (a, c) = self.celula(i - 1);
        let y = saida - a.saida;
        // Raiz estável de c*x^2 + lentidao*x - y = 0.
        let delta = (a.lentidao * a.lentidao + 4.0 * c * y).max(0.0);
        a.fonte + 2.0 * y / (a.lentidao + delta.sqrt())
    }

    /// Velocidade efetiva no instante `fonte`.
    pub fn velocidade_em(&self, fonte: f64) -> f64 {
        let i = self.nos.partition_point(|n| n.fonte <= fonte);
        if i == 0 {
            return 1.0 / self.nos[0].lentidao;
        }
        let (a, c) = self.celula(i - 1);
        1.0 / (a.lentidao + 2.0 * c * (fonte - a.fonte))
    }

    /// Expressão do ffmpeg com o tempo de saída, em segundos, de um
    /// quadro no instante `T` contado a partir de `inicio`.
    pub fn expressao_ffmpeg(&self, inicio: f64, fim: f64) -> String {
        let zero = self.saida_em(inicio);
        let primeira = self
            .nos
            .partition_point(|n| n.fonte <= inicio)
            .saturating_sub(1);
        let folhas: Vec<(f64, String)> = (primeira..self.nos.len())
            .take_while(|&i| i == primeira || self.nos[i].fonte < fim)
            .map(|i| {
                let (a, c) = self.celula(i);
                let x0 = a.fonte - inicio;
                let x = format!("(T-({x0:.6}))");
                let mut folha = format!("{:.6}+{x}*{:.9}", a.saida - zero, a.lentidao);
                if c.abs() > 1e-12 {
                    folha.push_str(&format!("+{x}*{x}*({c:.12})"));
                }
                (x0, folha)
            })
            .collect();
        // Árvore equilibrada: 200 células dão só 8 níveis de `if`.
        fn arvore(folhas: &[(f64, String)]) -> String {
            if folhas.len() == 1 {
                return folhas[0].1.clone();
            }
            let meio = folhas.len() / 2;
            format!(
                "if(lt(T,{:.6}),{},{})",
                folhas[meio].0,
                arvore(&folhas[..meio]),
                arvore(&folhas[meio..])
            )
        }
        arvore(&folhas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curva(pontos: &[(f64, f64)]) -> Curva {
        Curva {
            pontos: pontos
                .iter()
                .map(|&(tempo, velocidade)| PontoCurva { tempo, velocidade })
                .collect(),
            pitch_acompanha: false,
        }
    }

    /// Integral de 1/v por força bruta: a referência dos testes.
    fn integral(c: &Curva, a: f64, b: f64) -> f64 {
        let n = 200_000;
        let h = (b - a) / n as f64;
        (0..n)
            .map(|i| h / c.velocidade_em(a + h * (i as f64 + 0.5)))
            .sum()
    }

    #[test]
    fn reta_mantem_duracao() {
        let c = Curva::reta(10.0);
        assert!(c.neutra());
        assert!((c.duracao_saida(0.0, 10.0) - 10.0).abs() < 1e-9);
        assert!((c.velocidade_em(5.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn dobro_de_velocidade_metade_do_tempo() {
        let c = curva(&[(0.0, 2.0), (10.0, 2.0)]);
        assert!((c.duracao_saida(0.0, 10.0) - 5.0).abs() < 1e-9);
        assert!((c.mapa().fonte_em(2.0) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn preset_e_texto_ida_e_volta() {
        let c = Curva::de_preset("Câmera lenta", 20.0).unwrap();
        assert!(c.duracao_saida(0.0, 20.0) > 14.0);
        let texto = c.para_texto();
        let volta = Curva::de_texto(&texto).unwrap();
        assert_eq!(volta.pontos.len(), c.pontos.len());
        assert!(Curva::de_texto("0:9").is_err());
        assert!(Curva::de_texto("lixo").is_err());
    }

    #[test]
    fn mapa_bate_com_a_curva_desenhada_em_todos_os_presets() {
        for (nome, _) in Curva::presets() {
            let c = Curva::de_preset(nome, 30.0).unwrap();
            let mapa = c.mapa();
            for t in [3.0, 11.7, 19.0, 30.0] {
                let erro = mapa.saida_em(t) - integral(&c, 0.0, t);
                assert!(erro.abs() < 0.012, "{nome} em {t}s: erro de {erro:.4}s");
            }
            for i in 0..=300 {
                let t = i as f64 / 10.0;
                let volta = mapa.fonte_em(mapa.saida_em(t));
                assert!((volta - t).abs() < 1e-7, "{nome}: {t} voltou {volta}");
                let (v, d) = (mapa.velocidade_em(t), c.velocidade_em(t));
                assert!((v / d - 1.0).abs() < 0.02, "{nome} em {t}: {v} x {d}");
            }
        }
    }

    #[test]
    fn normalizada_corrige_bagunca_sem_duplicar_as_pontas() {
        let c = curva(&[(9.0, 99.0), (f64::NAN, 1.0), (2.0, 0.0), (9.9996, 2.0)]).normalizada(10.0);
        let tempos: Vec<f64> = c.pontos.iter().map(|p| p.tempo).collect();
        assert_eq!(tempos, [0.0, 2.0, 9.0, 10.0]);
        assert_eq!(c.pontos[2].velocidade, VEL_MAX);
        assert_eq!(c.pontos[1].velocidade, VEL_MIN);
        let vazia = curva(&[]).normalizada(4.0);
        assert_eq!(vazia.pontos.len(), 2);
        assert!(vazia.neutra());
    }

    #[test]
    fn passagem_entre_pontos_e_simetrica_em_razao() {
        let c = curva(&[(0.0, 0.5), (10.0, 2.0)]);
        assert!((c.velocidade_em(5.0) - 1.0).abs() < 1e-9);
        assert!((c.velocidade_em(2.0) * c.velocidade_em(8.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn expressao_cabe_no_comando_do_windows() {
        let muitos: Vec<(f64, f64)> = (0..900)
            .map(|i| (i as f64, if i % 2 == 0 { 0.5 } else { 2.0 }))
            .collect();
        let poucos = curva(&[(0.0, 0.3), (5.0, 4.0), (9.0, 0.25), (20.0, 1.0)]);
        for c in [curva(&muitos), poucos] {
            let e = c.mapa().expressao_ffmpeg(1.0, 800.0);
            assert!(e.len() < 28_000, "{} caracteres", e.len());
            assert_eq!(e.matches('(').count(), e.matches(')').count());
        }
    }
}
