# Roteiro para o que ainda não foi testado

O desenvolvimento desta parte foi feito no Windows. O código para Linux foi
verificado pelo compilador (`cargo check`), não executado. Estes roteiros dizem
o que rodar, o que esperar e o que anotar.

## Linux e Arch

Precisa de um computador com Linux, Rust estável, `ffmpeg`, `ffprobe` e `yt-dlp`
no PATH. No Arch, os pacotes são `ffmpeg` e `yt-dlp`.

1. `cargo test --workspace`. Esperado: tudo passa. Sem os motores, os testes com
   mídia terminam sem conferir nada: rode `vertcraft-cli check --for all` antes.
2. As suítes ao mesmo tempo, com o computador ocupado. É a condição que derrubava
   os testes de prévia. Anote o nome de qualquer teste que falhar.
3. Cancelar um lote: inicie `vertcraft-cli batch` com um vídeo longo e aperte
   Ctrl+C. Esperado: código 130, nenhum `ffmpeg` em `pgrep -a ffmpeg` e nenhuma
   pasta `.vertcraft-*` na saída.
4. Fechar o cliente MCP durante uma conversão. Esperado: o mesmo do item 3.
5. Pasta de saída em um volume sem hard link (pendrive exFAT, por exemplo).
   Esperado: o arquivo final sai, ou vem `PUBLISH_FAILED`; nunca um arquivo pela
   metade.
6. Interface em X11 e em Wayland: arrastar arquivos, colar link, "Apenas trecho",
   prévia com som. No Arch, conferir se o pacote abre e se a janela tem ícone.

Anote distribuição, versão do ffmpeg e do yt-dlp e a saída completa do que falhar.

## Sites reais

Só com mídia que você pode baixar: sua, de domínio público ou de licença aberta.
Sem cookies e sem conta: o VertCraft ignora a configuração pessoal do yt-dlp.

1. `vertcraft-cli probe --url LINK --json`. Anote `duration_secs` e `seekable`.
2. `vertcraft-cli download --url LINK --to mp4 --start-ms 43000 --end-ms 53000 --out saida --json`.
3. O mesmo com `--to mp3`.
4. Confira o primeiro quadro, o sincronismo do som e a duração.

| Situação | Esperado |
|---|---|
| `seekable: true` | Baixa só o trecho. O tráfego fica perto do tamanho dele. |
| `seekable: false` ou `null` | `CHOICE_REQUIRED`, sem baixar. |
| Site que pede conta ou bloqueia | `SOURCE_UNAVAILABLE`, com o motivo em `detail` e sem o endereço da mídia. |
| Sem rede | `NETWORK_FAILED`. |

## O que já tem evidência

| Caso | Onde |
|---|---|
| Fonte que pula, que não pula e que não acaba | servidor local dos testes, que conta os bytes enviados |
| HLS e DASH | servidor local, medição manual |
| Site real | archive.org, *Big Buck Bunny* (Blender Foundation, CC BY) |
| YouTube e redes sociais | não testado |
| Linux e Arch em execução | não testado |
