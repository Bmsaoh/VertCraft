# Changelog

## Não lançado

- Correção: com velocidade na fila, a imagem não atrasa mais em relação
  ao som conforme a versão do ffmpeg; a grade de quadros da origem é
  fixada depois do ajuste de velocidade.

## v0.4.3

- Edição e efeitos na mesma exportação: velocidade, tom, corte e trilha
  junto com os efeitos, em qualquer formato, com limite de tamanho em MB.
- Avisos de modificações na fila e no editor quando uma opção não vale
  para o formato escolhido.
- Correções: som simples em M4A/MP4/MKV/MOV não trava mais, tamanho
  ímpar e SHITPOST ímpar exportam, psicodélico sem aleatoriedade,
  atraso de trilha respeitado e GIF/social aplicando efeitos de imagem.
- 182 testes automatizados passando.

## v0.4.2

- Receitas rápidas por arquivo: até 10 MB, até 16 MB, vertical, GIF
  leve, só áudio, sem som, imagem leve, foto sem localização, áudio
  leve e volume nivelado.
- Tamanho antes e depois na linha pronta da fila.
- Baixar apenas um trecho de um link, com prévia e marcadores.
- Converter e Editar direto na linha do download concluído.
- Paridade para agentes na CLI e no MCP: receitas, trecho, inspeção,
  lote, progresso e cancelamento pelo mesmo núcleo da janela.

## v0.4.1

- Prévia: pausar e continuar no ponto exato, sem desvio ao retomar.
- Curva de velocidade ao vivo, sem silêncio ao trocar a curva.
- Editor rápido refeito, com gráfico maior e desfazer por gesto.
- Som da prévia no Arch/PipeWire falando direto com o pipewire-pulse.
- Atualização do portátil Windows e ícone corrigidos.

## v0.4.0 Aurora

- Prévia dentro do app, editor de curva de velocidade, reeditar tarefa
  concluída e atualização automática dentro do app.
- Núcleo compartilhado com CLI e servidor MCP para agentes.
- Novos formatos e efeitos, incluindo psicodélico progressivo.

## v0.3.0 Aurora

- Interface Aurora: tema escuro verde-menta e violeta, fonte Manrope,
  cartões e ícones desenhados e fila como protagonista.
- Configurações persistentes e atualização do yt-dlp na pasta do
  usuário.
- Especificação de automação para agentes em `docs/automacao/`.

Feito por Bmsao e FlawNesk.
