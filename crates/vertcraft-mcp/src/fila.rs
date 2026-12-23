//! Tarefas em segundo plano. Uma roda de cada vez, na ordem de chegada:
//! o ffmpeg já usa todos os núcleos, e duas juntas só atrasariam ambas.

use crate::{erro, invalido, protegido, resposta, rodar, valor, Acao, Falha, Passo, Resposta};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use vertcraft_core::contrato::{Cancel, Code, Failure};

/// Tarefas terminadas que o servidor lembra para responder o status.
const HISTORICO: usize = 100;

struct Tarefa {
    id: String,
    ferramenta: String,
    cancel: Cancel,
    comecou: Option<Instant>,
    /// Quanto durou, fixado quando termina.
    durou_ms: Option<u64>,
    passo: Option<Passo>,
    fim: Option<Resposta>,
}

impl Tarefa {
    fn situacao(&self) -> &'static str {
        match &self.fim {
            Some(Ok(_)) => "done",
            Some(Err(f)) if f.erro.code == Code::Cancelled => "cancelled",
            Some(Err(_)) => "failed",
            None if self.comecou.is_some() => "running",
            None => "queued",
        }
    }
    fn resumo(&self) -> Value {
        let decorrido = self.comecou.map(|c| c.elapsed().as_millis() as u64);
        let mut v = json!({
            "type": "job",
            "job_id": self.id,
            "tool": self.ferramenta,
            "status": self.situacao(),
            "phase": self.passo.map(|p| p.fase.id()),
            "fraction": self.passo.and_then(|p| p.fracao),
            "elapsed_ms": self.durou_ms.or(decorrido),
        });
        if let Some((i, total)) = self.passo.and_then(|p| p.tarefa) {
            v["job"] = json!(i);
            v["jobs"] = json!(total);
        }
        v
    }
    fn completa(&self) -> Value {
        let mut v = self.resumo();
        match &self.fim {
            None => {}
            Some(Ok(r)) => v["result"] = r.clone(),
            Some(Err(f)) => {
                v["error"] = valor(resposta::falha(&f.erro));
                if let Some(lote) = &f.lote {
                    v["result"] = lote.clone();
                }
            }
        }
        v
    }
}

type Tarefas = Arc<Mutex<Vec<Tarefa>>>;

pub struct Fila {
    tarefas: Tarefas,
    entrada: Mutex<Sender<(String, Acao, Cancel)>>,
    proxima: Mutex<u64>,
}

fn trancar<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn mudar(tarefas: &Tarefas, id: &str, f: impl FnOnce(&mut Tarefa)) {
    if let Some(t) = trancar(tarefas).iter_mut().find(|t| t.id == id) {
        f(t);
    }
}

fn cancelada() -> Resposta {
    Err(Falha::from(erro(Code::Cancelled, "Operação cancelada.")))
}

impl Fila {
    pub fn nova() -> Self {
        let tarefas = Tarefas::default();
        let (entrada, chegada) = channel::<(String, Acao, Cancel)>();
        let dela = tarefas.clone();
        std::thread::spawn(move || {
            for (id, acao, cancel) in chegada {
                if cancel.is_cancelled() {
                    continue;
                }
                mudar(&dela, &id, |t| t.comecou = Some(Instant::now()));
                let mut passo = |p| mudar(&dela, &id, |t| t.passo = Some(p));
                let fim = protegido(|| rodar(acao, &cancel, &mut passo));
                mudar(&dela, &id, |t| {
                    t.durou_ms = t.comecou.map(|c| c.elapsed().as_millis() as u64);
                    t.fim = Some(fim);
                });
            }
        });
        Self {
            tarefas,
            entrada: Mutex::new(entrada),
            proxima: Mutex::new(1),
        }
    }

    pub fn entrar(&self, ferramenta: &str, acao: Acao) -> Value {
        let id = {
            let mut n = trancar(&self.proxima);
            *n += 1;
            format!("job-{}", *n - 1)
        };
        let tarefa = Tarefa {
            id: id.clone(),
            ferramenta: ferramenta.into(),
            cancel: Cancel::default(),
            comecou: None,
            durou_ms: None,
            passo: None,
            fim: None,
        };
        let (resumo, cancel) = (tarefa.resumo(), tarefa.cancel.clone());
        let mut tarefas = trancar(&self.tarefas);
        let terminadas = tarefas.iter().filter(|t| t.fim.is_some()).count();
        if terminadas >= HISTORICO {
            if let Some(i) = tarefas.iter().position(|t| t.fim.is_some()) {
                tarefas.remove(i);
            }
        }
        tarefas.push(tarefa);
        drop(tarefas);
        let _ = trancar(&self.entrada).send((id, acao, cancel));
        resumo
    }

    pub fn listar(&self) -> Value {
        let jobs: Vec<_> = trancar(&self.tarefas).iter().map(Tarefa::resumo).collect();
        json!({"type": "jobs", "jobs": jobs})
    }

    pub fn descrever(&self, id: &str) -> Result<Value, Failure> {
        trancar(&self.tarefas)
            .iter()
            .find(|t| t.id == id)
            .map(Tarefa::completa)
            .ok_or_else(|| {
                invalido(format!("Tarefa desconhecida: {id}."))
                    .com_detalhe("As tarefas valem só enquanto este servidor está aberto.")
            })
    }

    /// Tarefa que não existe conta como terminada: não há o que esperar.
    pub fn terminou(&self, id: &str) -> bool {
        trancar(&self.tarefas)
            .iter()
            .all(|t| t.id != id || t.fim.is_some())
    }

    /// Pede para parar. Quem ainda não começou termina na hora.
    pub fn cancelar(&self, id: &str) -> Result<(), Failure> {
        self.descrever(id)?;
        mudar(&self.tarefas, id, |t| {
            t.cancel.cancel();
            if t.comecou.is_none() && t.fim.is_none() {
                t.fim = Some(cancelada());
            }
        });
        Ok(())
    }

    pub fn cancelar_todas(&self) {
        let ids: Vec<_> = trancar(&self.tarefas)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        for id in ids {
            let _ = self.cancelar(&id);
        }
    }

    pub fn vazia(&self) -> bool {
        trancar(&self.tarefas).iter().all(|t| t.fim.is_some())
    }
}
