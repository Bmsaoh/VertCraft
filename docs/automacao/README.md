# VertCraft para agentes
## Entrega 2 · Contrato de integração v1

Este documento especifica os executáveis de produção. **O CLI ainda precisa ser implementado.** O ZIP de referência traz a GUI executável para Windows, código-fonte, o [manual para agentes](AGENTS.md), contratos JSON e uma [interface Rust compilável](agentes/contrato_core.rs). Os exemplos são dados fictícios de teste.

### 1. Distribuição e sintaxe

Um pacote para cada sistema e arquitetura. No Windows distribuir `vertcraft.exe` e `vertcraft-cli.exe` lado a lado com `ffmpeg.exe`, `ffprobe.exe`, `yt-dlp.exe`, licenças e `AGENTS.md`. No Linux, mesmos nomes sem `.exe` e com permissão de execução. O CLI é um binário de console, a GUI é um binário de janela. Nenhum depende de iniciar o outro. Os dois usam a mesma crate local. A descoberta de motores deve preferir o pacote e só então o PATH. Preservar a opção explícita de diretório da sessão para desenvolvimento.

Um processo corresponde a uma tarefa ou consulta. O chamador tem o controle de lotes. Uma invocação não lê a fila aberta da GUI. Os comandos e valores enumerados são ASCII minúsculo, a mensagem humana é pt-BR. Sem seleção implícita de entrada, diálogos, confirmação, leitura de stdin ou substituição de arquivos.

```text
vertcraft-cli convert  --input ARQ --to FMT --output-dir PASTA [opções de conversão]
vertcraft-cli download --url URL --to mp4|mp3 --output-dir PASTA
vertcraft-cli effect   --input ARQ --to FMT --output-dir PASTA [opções de efeito]
vertcraft-cli edit     --input VIDEO --to mp4 --output-dir PASTA [opções de edição]
vertcraft-cli formats  --kind image|video|audio
vertcraft-cli presets  --group quality|social|effect
vertcraft-cli check    --for convert|download|effect|edit|all
```

**Globais após qualquer comando** — `--json`, `--dry-run`, `--progress none|jsonl`. Sem `--json` o terminal imprime texto curto e mantém os mesmos códigos de saída. Progresso padrão `none`. Uma consulta aceita `--progress jsonl` e não produz eventos. Flag desconhecida, repetida ou sem valor falha com `INVALID_ARGUMENT`. Valores contendo espaços formam um argumento. Números usam ponto decimal, nunca vírgula. Não interpolar nomes em um shell.

**Simulação** — todos os sete comandos com `--dry-run` devolvem `type=plan`. Validar sintaxe, compatibilidade, extensão de entrada, presença e leitura de arquivos locais. Só consultar metadados do sistema de arquivos. Não abrir rede, executar motores, criar pasta, reservar nome ou escrever mídia. `engines` informa dependências e `network` indica necessidade na execução real. Em consultas, `format` e `candidate` são nulos. `check --dry-run` enumera o que verificaria. `check` sem simulação sonda versões de verdade. Em download, `candidate` é nulo até conhecer o título. Um nome simulado é previsão, nunca garantia.

#### Opções por operação

| Comando | Flags e regras |
|---|---|
| `convert` | `--quality high\|balanced\|light`, padrão `balanced`. `--strip-metadata` é opcional. `--social vertical\|square\|wide` só permite vídeo para vídeo. `--target-mib N` positivo e finito, só para vídeo MP4/MKV/MOV com duração conhecida. Não combinar com qualidade explícita. |
| `download` | Uma URL pública HTTP(S), sem credenciais, sem playlist, sem cookies implícitos. Melhor MP4 disponível com áudio ou extração MP3. Recusar saída incompatível. Nenhum prompt do yt-dlp. |
| `effect` | Pelo menos um entre `--preset nightcore\|daycore\|shitpost\|psychedelic`, `--speed 0.25..4`, `--pitch-st -12..12`, `--reverse` e `--audio-filter bass-boost\|muffled\|radio\|echo`. `--intensity 1..100` inteiro é obrigatório somente com `shitpost`. Um preset não aceita outro ajuste que redefina o mesmo parâmetro. |
| `edit` | Vídeo de entrada. `--start-ms` e `--end-ms` inteiros não negativos, fim absoluto maior que início. Omitir uma ponta usa o limite natural. `--cut fast\|precise` padrão `fast`, só com corte. `--mute` exclui `--replace-audio ARQ`. Esta aceita `--delay-ms 0..10000`, `--volume 0.05..2` e `--mix-original`. Defaults 0 ms, 1,0× e sem mistura. Ao menos uma transformação é obrigatória. |
| `formats` | Retorna as saídas para a classe informada. A disponibilidade real do codec depende do motor instalado. |
| `presets` | `quality` devolve high, balanced, light. `social` devolve vertical, square, wide. `effect` devolve nightcore, daycore, shitpost, psychedelic. |
| `check` | `convert`, `effect` e `edit` verificam FFmpeg e ffprobe. `download` e `all` incluem yt-dlp. Verificar executável e versão, sem atualizar ou usar rede. Falhar se faltar algum dos motores pedidos. |

**Matriz do kit** — imagem → png, jpg, webp, bmp, gif, mp4, webm. Vídeo → mp4, webm, mkv, mov, gif, mp3, m4a, wav. Áudio → mp3, wav, flac, ogg, m4a. A saída MP3 de vídeo extrai o som. GIF é entrada de imagem. GIF animado para vídeo segue a rota de imagem. Formatos reconhecidos por extensão como HEIC não garantem um decodificador. `effect` em v1 restringe-se a áudio → áudio e vídeo → mp4, webm, mkv, mov. Psicodélico e SHITPOST exigem vídeo. Efeitos de tom e filtros exigem uma faixa de áudio. Identificar faixas na sondagem real. Evitar ignorar opções silenciosamente.

**Receitas** — Nightcore = 1,25× e +4 semitons. Daycore = 0,85× e −3. Psicodélico = rotação de matiz de 90 graus/s, saturação 1,6. SHITPOST reutiliza o nível do kit. Presets sociais 9:16, 1:1 e 16:9 correspondem a 1080 × 1920, 1080 × 1080 e 1920 × 1080 com preenchimento desfocado no arquivo. O algoritmo para tamanho alvo usa margem de 3% e orçamento em 8192 kbits por MiB, como `bitrates_for_target`. A estimativa pode exceder o pedido. Medir bytes antes de publicar, comparar com `floor(N × 1048576)` e retornar `TARGET_EXCEEDED` se necessário.

**Comportamento de edição** — rápido tenta copiar fluxos compatíveis, início pode cair em quadro-chave. Preciso recodifica. Trocar áudio recodifica o vídeo no kit e pode encurtá-lo se a trilha for breve. Na v1 proposta, rejeitar uma combinação que não possa cumprir a duração pedida, ou completar a trilha com silêncio antes da publicação. Mistura reduz o som original para 15%. Adiantamento com atraso negativo fica fora da v1. Para editar e converter com efeito, concluir a primeira tarefa e usar o caminho retornado como nova entrada.

### 2. Respostas, eventos e falhas

`--json` produz **um objeto UTF-8 e uma quebra de linha em stdout**, inclusive em erro de parsing. O parser identifica `--json` antes de validar a operação. `command` pode ser nulo em erro de comando desconhecido. `v` é a versão do contrato. `dry_run` reflete a flag recebida. Sucesso tem `result`, erro tem `error`. O agente decide pelo código, sem interpretar texto. Quando houver, `detail` contém orientação técnica curta, sem URL assinada, tokens ou árvore de pastas pessoais.

[Schema do resultado](agentes/resultado.schema.json) · [Schema do evento](agentes/progresso.schema.json) · [Mapa de saída](agentes/saidas.json) · [Chamadas completas](AGENTS.md)

```json
{"v":1,"command":"convert","ok":true,"dry_run":false,"result":{"type":"file","path":"saida/serra.webp","format":"webp","bytes":84322}}
```

```json
{"v":1,"command":"edit","ok":false,"dry_run":true,"error":{"code":"CONFLICT","message":"Escolha entre remover o áudio e trocar a trilha.","detail":"--mute e --replace-audio são incompatíveis."}}
```

Com `--progress jsonl`, stderr contém somente eventos delimitados por LF. Consumir os dois pipes simultaneamente. A fração é local à fase, de 0 a 1, ou nula para total desconhecido. Fases possíveis são probe, download, encode, merge e publish. Uma nova faixa pode recomeçar em zero. Limitar a 10 eventos/s, preservando mudanças de fase. A resposta final e a saída 0 confirmam sucesso, mesmo que nenhum evento tenha chegado a 1.

```json
{"v":1,"event":"progress","command":"convert","phase":"encode","fraction":0.62}
```

| Saída | Códigos estáveis | Conduta |
|---|---|---|
| 0 | OK | Ler `result`. Em simulação não há arquivo. |
| 2 | INVALID_ARGUMENT, CONFLICT, UNSUPPORTED | Corrigir a chamada ou combinação. |
| 3 | ENGINE_MISSING, ENGINE_UNUSABLE | Conferir ferramentas com `check`. |
| 4 | INPUT_NOT_FOUND, INPUT_UNREADABLE | Confirmar origem e leitura. |
| 5 | OUTPUT_DENIED, NO_SPACE, PUBLISH_FAILED | Escolher outro destino gravável ou liberar espaço. |
| 6 | PROCESS_FAILED, TARGET_EXCEEDED | Consultar detalhe, codec e tamanho. |
| 7 | SOURCE_UNAVAILABLE, NETWORK_FAILED | Rever URL ou conectividade. Só a segunda admite nova tentativa automática limitada. |
| 8 | INTERNAL | Guardar diagnóstico sanitizado e encerrar. |
| 130 | CANCELLED | Interrupção cooperativa. Não retomar sem solicitação. |

Capturar Ctrl+C no Windows e SIGINT no Linux. Encaminhar cancelamento ao processo e seus filhos, aguardar término, remover só temporários próprios e emitir o erro final. Encerramento forçado pelo sistema pode impedir JSON. Nessa situação reportar estado indeterminado e conferir o destino antes de repetir. Se a publicação já foi confirmada, retornar sucesso e manter o arquivo.

### 3. Crate compartilhada

```text
workspace/
  crates/vertcraft-core/      tipos, catálogo, planejador, motores, publicação
  apps/vertcraft/             eframe, rfd, miniaturas, fila e preferências
  apps/vertcraft-cli/         argumentos, sinais, serialização e códigos de processo
  contracts/                  schemas, amostras e testes de compatibilidade
  AGENTS.md
```

Começar movendo o `src/lib.rs` existente para a crate de domínio. Separar `open_folder`, pasta padrão e persistência para a GUI. Reutilizar os testes antes de trocar os chamadores. [contrato_core.rs](agentes/contrato_core.rs) contém a interface pública independente de egui e do parser, com um consumidor `imagem_webp` e teste de cancelamento. É um contrato tipado, sem implementação de `Engine`. O adaptador concreto poderá reaproveitar `ConvertOptions`, `EditOptions` e `JobOutcome`.

| Fronteira | Responsabilidade |
|---|---|
| `Engine::formats`, `presets` e `check` | Catálogo comum e diagnóstico dos motores, com caminhos absolutos internos. |
| `Engine::plan(&Request)` | Validar origens e opções sem executar ferramentas. Retornar dependências e destino candidato. A simulação de consultas é resolvida pelo adaptador de CLI. |
| `Engine::run(Request, &Cancel, &mut dyn FnMut(Progress))` | Trabalho bloqueante em thread do consumidor. Sondar, validar streams, executar, publicar e retornar `Output` ou `Failure`. Validar novamente no início. |
| `Cancel::clone` e `cancel` | Um token por tarefa, clonado pelo botão ou tratador de sinal. `flag` adapta o sinal ao `Arc<AtomicBool>` atual. |
| `Progress` | Fase e fração opcional. GUI envia por canal e chama `request_repaint`. CLI serializa em stderr. Callback curto, sem operações de interface na thread do motor. |

**Publicação** — criar diretório privado na própria pasta de saída. Usar `-y` somente dentro dele. Sanear títulos do download. Se o nome final já existir, tentar `nome (1).ext`, `nome (2).ext` e assim por diante. Conferir e publicar sem substituição em uma única operação do sistema de arquivos. O protótipo usa `hard_link` seguido da limpeza do temporário. Em volume sem suporte, ele retorna erro. Para produção, prever alternativa exclusiva ou recusar com `PUBLISH_FAILED`. Somente verificar `exists` antes de escrever deixa uma corrida entre processos.

**Limites atuais** — o kit mata o processo imediato e usa uma sondagem síncrona de duração. O contrato de produção exige estender o cancelamento à sondagem e aos subprocessos do yt-dlp, usando grupos de processos no Linux e Job Objects no Windows. Não tratar texto de log como protocolo público. O protótipo mantém o núcleo antigo, com adaptador de fila e localização de motores.

### 4. Arquivo para agentes

[AGENTS.md](AGENTS.md) está pronto para acompanhar os binários quando o contrato for implementado. Os exemplos usam apenas pastas relativas, nomes inventados e domínio reservado. Validar todos os exemplos com os schemas, além de testar conflito de flags, colisão concorrente, falta de motor, ausência de som, perda de rede, Ctrl+C e sucesso sem progresso.

### 5. MCP depois da v1

Depois de estabilizar a saída do terminal, expor um servidor local por stdio usando a mesma crate. Começar por `vertcraft_formats`, `vertcraft_check` e `vertcraft_plan`. Depois adicionar `vertcraft_convert`, `vertcraft_effect`, `vertcraft_edit` e `vertcraft_download` com ferramentas tipadas, diretórios permitidos pelo host e rede explícita apenas para download. Manter `inputSchema` e `outputSchema` por ferramenta e devolver o envelope em `structuredContent` com representação textual compatível. Erro da operação marca `isError`. Propagar cancelamento ao mesmo token. Negociar a versão do protocolo e suas capacidades conforme a [especificação de ferramentas do MCP](https://modelcontextprotocol.io/specification/2025-06-18/server/tools). A v1 do VertCraft pode ser lançada sem um servidor residente.

