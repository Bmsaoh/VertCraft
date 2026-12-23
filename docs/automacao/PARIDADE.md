# O que cada porta faz

Interface, CLI e MCP usam o mesmo núcleo (`vertcraft-core`). A mesma receita,
a mesma conversão e o mesmo trecho passam pelas mesmas funções:
`executor::converter`, `executor::baixar` e `receitas::ReceitaPronta`.

| Operação | Interface | CLI | MCP |
|---|---|---|---|
| Converter com formato, qualidade, preset social, tamanho alvo, ampliar, remover metadados | sim | `convert` | `vertcraft_convert` |
| Receitas prontas | cartões em Formato | `convert --recipe`, `recipes` | `recipe`, `vertcraft_recipes` |
| Vários arquivos | fila | `batch` | `vertcraft_batch` |
| Baixar link inteiro em MP4 ou MP3 | sim | `download` | `vertcraft_download` |
| Baixar só um trecho | "Apenas trecho" | `--start-ms`, `--end-ms` | `start_ms`, `end_ms` |
| Fonte que não deixa pular | aviso no painel antes de baixar | `CHOICE_REQUIRED`, depois `--allow-full-read` | `CHOICE_REQUIRED`, depois `allow_full_read` |
| Inspecionar arquivo | detalhes do item | `probe` | `vertcraft_probe` |
| Inspecionar link | "Analisar link" | `probe --url` | `vertcraft_probe` com `url` |
| Velocidade, tom, reverso, filtro, Nightcore, Daycore, SHITPOST, psicodélico | sim | `effect` | `vertcraft_effect` |
| Curva de velocidade | editor com prévia | `effect --curve` | `curve` |
| Cortar, tirar o som, trocar a trilha | sim | `edit` | `vertcraft_edit` |
| Progresso | barra por item | `--progress jsonl`, com `job` no lote | `notifications/progress` ou status |
| Cancelar | botão | Ctrl+C | `notifications/cancelled` ou `vertcraft_job_cancel` |
| Tarefa em segundo plano com status | a própria fila | não: um processo é uma tarefa | `background`, `vertcraft_job_status` |
| Planejar sem gravar | não | `--dry-run` | `dry_run` |
| Tamanho antes e depois | na linha do item | `--details`; sempre em receita, trecho e lote | `details` |
| Verificar atualização | sim, e instala | `update --check`, só verifica | `vertcraft_update_check`, só verifica |

## Só na interface

- Misturar efeito, qualidade e tamanho alvo no mesmo passo. Na CLI e no MCP são
  duas chamadas, a segunda sobre o resultado da primeira.
- Girar, espelhar, reduzir ruído, nitidez, piorar qualidade, cores girando,
  quadros por segundo, largura da imagem ou do GIF, altura do vídeo e taxa de
  som escolhidos à mão.
  A receita `light-gif` já traz largura e quadros; `even-volume` nivela o som.
- Corte, curva, efeitos, tamanho alvo e formato juntos na mesma exportação
  (`executor::exportar`), e trilha adiantada (atraso negativo). Na CLI e no MCP,
  curva com outro efeito continua respondendo `CONFLICT`: faça em duas chamadas.
- Prévia, reeditar uma tarefa e continuar em Converter ou Editar. Nas outras
  portas, o `path` de um resultado é a entrada da chamada seguinte.

A CLI e o MCP não enxergam a fila aberta na interface, e vice-versa.

## Como a igualdade é conferida

- `src/testes_paridade.rs` roda a fila real da interface e o motor da CLI e do
  MCP sobre os mesmos arquivos: as dez receitas, quatro conversões com opções e
  um trecho de link em MP4 e MP3. Os arquivos precisam ser iguais byte por byte.
- Duas exceções, com motivo medido. WebM e MKV levam um identificador sorteado,
  então a comparação é dos pacotes de som e imagem. Com teto de taxa (tamanho
  alvo), o x264 não repete os bytes nem quando o ffmpeg roda duas vezes o mesmo
  comando; ali valem codec, dimensões, duração e o limite de tamanho.
- `crates/vertcraft-cli/tests/esquema.rs` e `crates/vertcraft-mcp/tests/tarefas.rs`
  conferem as respostas reais contra os esquemas publicados, e os exemplos do
  [AGENTS.md](AGENTS.md) também.
