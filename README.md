<div align="center">

<img src="assets/banner.png" alt="VertCraft — Drop. Convert. Done." width="100%">

**Conversor e downloader de mídia leve em Rust para Windows e Linux — agora com a interface Aurora.**
Converta imagens, GIFs, vídeos e áudios e baixe mídia colando um link —
tudo num app só, rápido e sem enrolação.

![Rust](https://img.shields.io/badge/Rust-000000?style=flat&logo=rust&logoColor=white)
![Windows 10/11](https://img.shields.io/badge/Windows_10%2F11-0078D6?style=flat&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?style=flat&logo=linux&logoColor=black)
![Versão](https://img.shields.io/badge/vers%C3%A3o-v0.4.3-2dd4a8?style=flat)
![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-green?style=flat)

<img src="docs/screenshot.png" alt="Interface do VertCraft com a fila de conversão" width="820">

</div>

---

## Novidades da v0.4.3

- **Edição e efeitos na mesma exportação**: velocidade, tom, corte e trilha junto com os efeitos, em qualquer formato, com limite de tamanho em MB.
- **Avisos de modificações** na fila e no editor quando uma opção não vale para o formato escolhido.
- Correções: som simples em M4A/MP4/MKV/MOV não trava mais, tamanho ímpar e SHITPOST ímpar exportam, psicodélico sem aleatoriedade, atraso de trilha respeitado e GIF/social aplicando efeitos de imagem.

## Novidades da v0.4.2

- **Receitas rápidas por arquivo**: até 10 MB, até 16 MB, vertical, GIF leve, só áudio, sem som, imagem leve, foto sem localização, áudio leve e volume nivelado, em "O que fazer", sem encher a tela principal.
- **Tamanho antes e depois** na linha pronta da fila, com aviso se passar do limite pedido.
- **Baixar apenas um trecho** de um link, com prévia, marcadores e campos de início/fim; inteiro segue o padrão.
- **Converter e Editar** direto na linha do download concluído.
- **Paridade para agentes**: receitas, trecho, inspeção, lote, progresso e cancelamento também na CLI e no MCP, pelo mesmo núcleo da janela.
- Correções: cancelar download encerra o yt-dlp de verdade, limite de tamanho não faz arquivo pequeno crescer, prévia volta mesmo com abertura lenta e o MCP não deixa motor órfão ao fechar.

## Novidades da v0.4.1

Correções da prévia e do editor rápido:

- **Pausar e continuar no ponto exato**, sem som sobrando depois da
  pausa e sem desvio ao retomar; o som que sai é o relógio e a imagem
  segue.
- **Curva de velocidade ao vivo**: trocar a curva tocando não dá mais
  silêncio, e a exportação usa o mesmo mapa de tempo da prévia, então
  o arquivo sai igual ao que você ouviu.
- **Editor rápido refeito**: gráfico maior, pontos com alvo de 44 px,
  tira de quadros com alças de corte, forma de onda, balão com números
  editáveis e desfazer por gesto. Cabe em janela de 900x600.
- **Som da prévia no Arch/PipeWire**: fala direto com o
  `pipewire-pulse`, sem depender do plugin ALSA.
- **Atualização do portátil Windows** corrigida, ícone certo no menu
  e na barra do Linux, e interruptores das Configurações salvos.

## Novidades da v0.4.0 Aurora

Uma update grande, tudo de uma vez:

- **Prévia dentro do app**: reprodutor próprio para vídeo, áudio, GIF e
  imagem (zoom e arrastar), com barra arrastável, volume e tela cheia.
  Prévia leve até 854x480 por padrão, desligável nas Configurações.
- **Editor rápido**: curva de velocidade que você ouve e vê enquanto
  desenha, com o mesmo resultado na exportação. Clique cria o ponto,
  arrastar molda, a lixeira do balão apaga. Tira de quadros, forma de
  onda, modelos prontos, ajuste numérico, desfazer/refazer, tom normal
  ou acompanhando a velocidade, e corte pelas alças da tira.
- **Edição e efeitos na mesma exportação**: gráfico, corte, som trocado,
  efeitos, limite de tamanho e formato saem juntos, sem comprimir duas
  vezes. Antes de exportar, a fila e o editor mostram o que vai entrar.
- **Editar e repetir**: qualquer item pronto ou que falhou volta com os
  mesmos ajustes sobre o arquivo original, sem apagar o resultado.
- **Atualização dentro do app**: avisa quando há versão nova, baixa,
  confere o SHA-256, instala ali e reinicia — sem baixar na mão.
  Desligável nas Configurações; pacotes de distro só avisam.
- **CLI e MCP para agentes e outros softwares**: `vertcraft-cli` e
  `vertcraft-mcp` (servidor MCP local por stdio) ao lado da GUI em
  todos os pacotes, sobre o mesmo núcleo, com `--json`, `--dry-run`,
  progresso e erros estruturados. Receitas prontas, trecho de link,
  lote e, no MCP, tarefas em segundo plano com status e cancelamento.
  Contrato em
  [`docs/automacao/`](docs/automacao/README.md).
- **Mais formatos e efeitos**: saída TIFF, AVIF e ICO (onde o motor
  suporta), psicodélico progressivo que distorce tela e áudio cada vez
  mais, cores girando simples, ampliar com qualidade (lanczos +
  nitidez, sem inventar detalhe) e prévia sonora do tom.

## O que é

O VertCraft junta, numa janela só, as tarefas de mídia que normalmente
pedem três ou quatro programas: converter foto, vídeo, GIF e áudio,
baixar mídia por link já no formato certo, aplicar efeitos rápidos e
cortar um vídeo sem abrir um editor completo.

Ele é um binário nativo pequeno em Rust, com interface em
[egui](https://github.com/emilk/egui), que delega o trabalho pesado
para dois motores consagrados rodando como processos separados:
**ffmpeg** (conversão) e **yt-dlp** (download). Conversão funciona
offline; só baixar por link e atualizar o yt-dlp precisam de internet.

## Downloads (v0.4.3)

| Sistema | Arquivo | Para quem |
|---|---|---|
| Windows 10/11 | `vertcraft-v0.4.3-windows-instalador.exe` | Instala na pasta do usuário, com atalho no menu Iniciar e desinstalador. Motores embutidos. |
| Windows 10/11 | `vertcraft-v0.4.3-windows-portatil.zip` | Portátil: extrair e abrir, sem instalar. Motores embutidos. |
| Linux (qualquer distro) | `vertcraft-v0.4.3-x86_64.AppImage` | Universal: um arquivo só, roda nos desktops em geral. |
| Linux (qualquer distro) | `vertcraft-v0.4.3-linux-portatil.tar.gz` | Portátil: extrair e executar, sem instalar. |
| Debian, Ubuntu e derivados | `vertcraft_0.4.3_amd64.deb` | Pacote do sistema, com dependências declaradas. |
| Fedora e derivados (RPM) | `vertcraft-0.4.3-1.x86_64.rpm` | Pacote do sistema, com dependências declaradas. |
| Arch e derivados | `vertcraft-0.4.3-1-x86_64.pkg.tar.zst` | Pacote do sistema, com dependências declaradas. |
| Linux x86_64 | `vertcraft-v0.4.3-linux-x86_64` | Só o binário, para quem prefere montar do seu jeito. |

No Windows, os motores (ffmpeg/ffprobe e yt-dlp) já vêm embutidos nos
dois pacotes. No Linux, eles vêm do sistema: os pacotes `.deb`, `.rpm`
e Arch declaram as dependências e o gerenciador instala junto; no
AppImage e no portátil, instale `ffmpeg` e `yt-dlp` pela sua distro
(veja [Requisitos](#requisitos)). Se faltar algum motor, o próprio app
avisa na tela e mostra o comando de instalação.

## Instalação

<details>
<summary><strong>Windows — instalador</strong></summary>

1. Baixe `vertcraft-v0.4.3-windows-instalador.exe` e execute.
2. Ele instala na pasta do seu usuário
   (`%LOCALAPPDATA%\Programs\VertCraft`), sem pedir administrador,
   cria atalho no menu Iniciar e na Área de Trabalho e registra o
   desinstalador.
3. O Windows SmartScreen pode avisar que o aplicativo não é
   reconhecido, porque o executável ainda não é assinado
   digitalmente. Clique em **Mais informações** e depois em
   **Executar assim mesmo**.

</details>

<details>
<summary><strong>Windows — portátil (zip)</strong></summary>

1. Baixe `vertcraft-v0.4.3-windows-portatil.zip` e extraia inteiro
   numa pasta gravável (Área de Trabalho, Documentos etc.). Não rode
   de dentro do zip.
2. Abra o `vertcraft.exe`. Não precisa instalar nada: ffmpeg, ffprobe
   e yt-dlp já estão na mesma pasta, como executáveis separados.
   Mantenha os arquivos juntos.
3. Vale o mesmo aviso do SmartScreen do instalador: **Mais
   informações** → **Executar assim mesmo**.

</details>

<details>
<summary><strong>Linux — AppImage (qualquer distro e desktop)</strong></summary>

```bash
chmod +x vertcraft-v0.4.3-x86_64.AppImage
./vertcraft-v0.4.3-x86_64.AppImage
```

O AppImage traz o app, o ícone e o arquivo `.desktop`. As bibliotecas
`libxkbcommon`, `libxkbcommon-x11` e `libasound` vão de reserva e só
são usadas quando o sistema não tem as dele. As bibliotecas gráficas ligadas ao
driver (OpenGL/EGL, X11, Wayland) e os motores ffmpeg/yt-dlp continuam
sendo os do sistema, como é o padrão em AppImage. Para integrar ao
menu de aplicativos, use o gerenciador de AppImages da sua distro
(por exemplo, o Shelly no Arch ou o Gear Lever).

</details>

<details>
<summary><strong>Linux — portátil (tar.gz, sem instalar)</strong></summary>

```bash
tar -xzf vertcraft-v0.4.3-linux-portatil.tar.gz
cd VertCraft
./vertcraft
```

`./criar-atalho.sh` põe o VertCraft no menu de aplicativos com o ícone
certo (`--remover` desfaz). Motores e bibliotecas gráficas são os do
sistema (veja [Requisitos](#requisitos)).

</details>

<details>
<summary><strong>Debian, Ubuntu e derivados (.deb)</strong></summary>

```bash
sudo apt install ./vertcraft_0.4.3_amd64.deb
```

O `apt` resolve as dependências declaradas (ffmpeg, yt-dlp e
bibliotecas gráficas). Depois é só abrir o VertCraft pelo menu de
aplicativos ou com o comando `vertcraft`.

</details>

<details>
<summary><strong>Fedora e derivados (.rpm)</strong></summary>

```bash
sudo dnf install ./vertcraft-0.4.3-1.x86_64.rpm
```

As dependências usam os nomes de pacote do Fedora. Em outras distros
RPM onde os nomes diferem (como o openSUSE), prefira o AppImage ou o
portátil.

</details>

<details>
<summary><strong>Arch e derivados (.pkg.tar.zst)</strong></summary>

```bash
sudo pacman -U vertcraft-0.4.3-1-x86_64.pkg.tar.zst
```

O `pacman` resolve as dependências declaradas (ffmpeg, yt-dlp e
bibliotecas gráficas). O `PKGBUILD` usado como referência fica na
pasta `packaging/` do repositório.

</details>

## Como usar

### Converter

Arraste os arquivos para a janela, use **Adicionar arquivos** (Ctrl+O)
ou copie no gerenciador de arquivos e cole com Ctrl+V. O VertCraft detecta o tipo de cada item automaticamente e
você escolhe o formato de saída por item — ou aplica um formato para
a fila inteira de uma vez.

- **O que fazer**: clicar na saída de um item mostra primeiro o
  objetivo, só com o que serve para aquele tipo: até 10 MB, até 16 MB,
  vertical, GIF leve, só o áudio, sem som, imagem leve, volume nivelado.
  Vale só para o arquivo escolhido; em **Formato**, para a fila inteira.
  Quando termina, a linha mostra o tamanho antes e depois.
- Presets de qualidade **Alta**, **Equilibrado** e **Leve** (arquivo
  menor), com opções avançadas: redimensionar imagem, altura do
  vídeo, FPS, largura do GIF e bitrate de áudio.
- Fila única com progresso real, cancelamento de verdade (mata o
  processo e remove o arquivo parcial), tentar de novo e erro legível,
  com o log escondido em "Detalhes do erro".
- Pasta de saída configurável, nunca sobrescreve (o arquivo novo ganha
  sufixo) e nomes com espaço e acento funcionam.
- **Comprimir para tamanho alvo** (ex.: máximo 10 MB), com presets por
  destino como Discord e WhatsApp — o bitrate é calculado pela
  duração do vídeo.
- **Remover metadados** (EXIF/GPS) com uma opção.
- **Presets sociais** 9:16, 1:1 e 16:9 com fundo borrado.
- Normalizar volume (loudnorm), girar e espelhar.
- Configurações persistem entre aberturas; tema escuro.

### Baixar por link

Na aba **Baixar por link**, cole a URL (Ctrl+V), veja **título,
duração e qualidades reais** antes de baixar e escolha **vídeo
(MP4)** ou **só áudio (MP3)**. O download usa o yt-dlp por baixo dos
panos, com progresso e cancelamento, um link por vez, salvando na
mesma pasta de saída. O botão **Atualizar yt-dlp** atualiza uma cópia
na pasta do usuário (`%LOCALAPPDATA%\VertCraft` no Windows,
`~/.local/share/vertcraft` no Linux), nunca na pasta do programa.

**Apenas trecho** abre uma prévia pequena com dois marcadores e campos
de início e fim, e baixa só aquela parte, sem refazer o vídeo. Quando a
fonte não deixa pular para um ponto, o programa avisa antes que vai ler
desde o começo e oferece baixar inteiro. Com o download pronto,
**Converter** e **Editar** ficam na própria linha.

### Efeitos

Na seção **Efeitos** da aba Converter, aplicados aos itens da fila:

- **Velocidade** de 0.25x a 4x em vídeo e áudio.
- **Pitch** em semitons, independente da velocidade.
- **Reverso** em áudio e vídeo.
- **Filtros de áudio**: bass boost, abafado (debaixo d'água), rádio
  antigo, eco e os presets nightcore/daycore.
- **SHITPOST**: destrói a qualidade de propósito, estilo meme. Quanto
  maior a intensidade, menor a resolução/fps/bitrate, mais artefato
  visível na imagem e áudio mais estourado. Em 0, fica desligado.
- **Piorar qualidade** como controle separado, reduzir ruído, nitidez,
  cores girando e psicodélico progressivo.

Vídeo com edição também recebe os efeitos. A linha dele na fila resume
o que vai entrar, como **Edição + efeitos + até 10 MB**; passe o mouse
para ver a lista completa. O resumo só cita o que o formato escolhido
leva: em GIF, por exemplo, não aparecem efeitos de som.

### Editor rápido (curva de velocidade)

O botão **Editor rápido** abre o vídeo com a curva embaixo:

<img src="docs/editor.png" alt="Editor rápido com a curva de velocidade" width="820">

- **Clique** no gráfico cria um ponto e já deixa arrastar. Para cima
  acelera (até 4x), para baixo freia (até 0,25x).
- O ponto selecionado mostra um **balão** com velocidade e instante:
  arraste ou digite os números, ou apague na lixeira. Delete e o botão
  direito também apagam.
- Os pontos grudam de leve em 1x e na agulha; **Shift** solta. A roda do
  mouse amplia o tempo e **Ver tudo** volta.
- As **alças** da tira de quadros cortam o começo e o fim.
- Espaço toca e pausa, Ctrl+Z desfaz, Ctrl+Y refaz.

Tudo toca na hora, e a exportação usa a mesma conta de tempo e o mesmo
processamento de som da prévia. Os efeitos da fila entram na exportação,
mas não na prévia: o topo do editor avisa quais são, em **Também entra**.

O vídeo editado sai em MP4, ou no formato escolhido na linha dele.

### Edição rápida

Na seção **Edição rápida** da aba Converter, sem timeline e sem tela
de exportação separada — o resultado entra na mesma fila:

- **Cortar** o vídeo informando início e fim em segundos. O corte
  rápido, sem reencode, é o padrão e encaixa no keyframe mais
  próximo; o corte preciso, com reencode, é opcional. Com efeitos,
  limite de tamanho ou outro formato, o vídeo é refeito e o corte
  sai preciso.
- **Mutar** o áudio com um botão.
- **Trocar o áudio** por outro arquivo, com atraso de sincronia,
  volume e opção de manter o áudio original baixo por baixo.

## Formatos suportados

| Entrada | Saídas |
|---|---|
| Imagem (PNG, JPG, WebP, BMP, GIF, TIFF, AVIF, ICO, HEIC/HEIF) | PNG, JPG, WebP, BMP, GIF, TIFF, AVIF, ICO |
| Vídeo (MP4, WebM, MKV, MOV) | MP4, WebM, MKV, MOV, GIF animado, MP3/M4A/WAV (extração de áudio) |
| Áudio (MP3, WAV, FLAC, OGG, M4A) | MP3, WAV, FLAC, OGG, M4A |
| GIF animado | MP4, WebM e os formatos de imagem acima |

HEIC/HEIF só existe na entrada e depende de o ffmpeg suportar HEVC. A
saída em AVIF aparece quando o ffmpeg instalado tem um codificador AV1.

## Requisitos

| Ferramenta | Windows | Linux (Debian/Ubuntu) | Linux (Arch) |
|---|---|---|---|
| ffmpeg | embutido nos pacotes | `sudo apt install ffmpeg` | `sudo pacman -S ffmpeg` |
| yt-dlp | embutido nos pacotes | `sudo apt install yt-dlp` | `sudo pacman -S yt-dlp` |

Fora dos pacotes Windows, o VertCraft procura ffmpeg e yt-dlp nesta
ordem: pasta do usuário (só o yt-dlp atualizado), ao lado do
executável e depois o PATH do sistema.

### Bibliotecas gráficas (Linux)

A interface usa bibliotecas gráficas do sistema (X11/Wayland, OpenGL e
xkbcommon). Num desktop Linux comum elas já estão instaladas, mas numa
instalação mínima ou VM enxuta podem faltar. Nesse caso o VertCraft
tenta o X11 e depois o vídeo por software e, se nada abrir, diz o
motivo. Instale com:

```bash
# Debian/Ubuntu
sudo apt install libxkbcommon0 libxkbcommon-x11-0 libgl1 libegl1 \
  libwayland-client0 libx11-xcb1 libxcursor1 libxi6

# Arch
sudo pacman -S --needed libxkbcommon libxkbcommon-x11 mesa wayland libx11 libxcursor libxi
```

Os pacotes `.deb`, `.rpm` e Arch já declaram essas dependências.

### Se algo não funcionar no Linux

- **Prévia sem som**: o VertCraft fala direto com o PipeWire ou o
  PulseAudio, e só depois tenta o ALSA. No PipeWire é preciso o serviço
  `pipewire-pulse` (Arch: `sudo pacman -S pipewire-pulse`). Aberto pelo
  terminal, o app escreve qual saída usou ou por que nenhuma abriu.
- **O seletor de arquivos não abre**: instale o `xdg-desktop-portal` com
  o módulo do seu ambiente (`-gtk`, `-kde`, `-gnome`, `-hyprland`), ou o
  `zenity`.
- **Arrastar arquivos no Wayland** ainda não funciona. Copie e cole com
  Ctrl+V, ou abra com `VERTCRAFT_X11=1`.
- **Janela com defeito de vídeo**: `LIBGL_ALWAYS_SOFTWARE=1 vertcraft`
  testa sem a placa de vídeo.

## Limitações conhecidas

- Ampliar usa lanczos com nitidez: aumenta o tamanho, não inventa
  detalhe.
- A biblioteca de janelas ainda não recebe arquivos arrastados no
  Wayland (cole com Ctrl+V).
- Reverso de vídeo longo consome bastante memória.
- No Linux, ffmpeg e yt-dlp ainda não vêm embutidos: são os do
  sistema. No Windows, já vêm nos pacotes.
- Os executáveis ainda não são assinados digitalmente, então o
  SmartScreen do Windows avisa na primeira execução.
- A prévia do trecho usa a rede: num vídeo curto, baixar inteiro pode
  gastar menos. Alguns sites não tocam nela, e os tempos são digitados.
- Download é um link por vez; playlist inteira, legenda embutida e
  aceleração por GPU ficam para depois.

## Roteiro

- [x] Conversor com arrastar-e-soltar, fila, progresso e cancelamento
- [x] Download por link com prévia (título/duração/qualidades)
- [x] Tamanho alvo, remover metadados, presets sociais, loudnorm,
      girar/espelhar, HEIC de entrada
- [x] Efeitos (velocidade, pitch, reverso, filtros, SHITPOST) e
      edição rápida (cortar, mutar, trocar áudio)
- [x] Pacotes para Windows (instalador e portátil, motores embutidos)
      e Linux (AppImage, portátil, .deb, .rpm e Arch)
- [x] Saída de imagem em TIFF, AVIF e ICO
- [x] Prévia de pitch integrada e prévia tocando na edição rápida
- [x] Psicodélico progressivo e ampliar com qualidade
- [x] Núcleo reutilizável + CLI e MCP, para automação e uso por IA
- [x] Curva de velocidade ao vivo, igual à exportação
- [x] Receitas, trecho de link, sonda e lote na CLI e no MCP, com o
      mesmo resultado da interface
- [ ] Histórico de conversões e downloads
- [ ] Receitas personalizadas salvas, iguais na interface, na CLI e no MCP
- [ ] Remover fundo de imagem, GIF e vídeo, com o motor baixado à parte
      para não pesar no pacote
- [ ] Skill oficial para agentes, sobre o contrato de `docs/automacao/`
- [ ] Preparar material para FilmCraft, Remotion, HyperFrames, Premiere
      e After Effects: formatos, nomes e pastas que cada um espera

Fora da v1, no roteiro: extrair frame, renomear em lote, pasta
vigiada, menu de contexto do sistema, legenda, juntar vídeos,
transcrição e PDF. Editor com timeline também fica
para depois. A ideia é um preparador de mídias leve, para pessoas e
agentes, não virar um editor completo.

## Desenvolvimento

Pré-requisito: [Rust](https://rustup.rs) estável.

```bash
git clone https://github.com/Bmsaoh/VertCraft.git
cd VertCraft
cargo run --release
cargo test --release --workspace
```

Os testes usam o ffmpeg do PATH com amostras geradas na hora: conversão
real, prévia (pausar, continuar, buscar, ir até o fim), curva ao vivo
comparada com a exportação, gestos no gráfico e a troca de versão do
portátil. Em máquina sem placa de som, use `VERTCRAFT_SEM_SOM=1`. O
teste que grava a própria saída de som do Windows roda só a pedido:

```bash
cargo test -p vertcraft som_da_placa -- --ignored --nocapture
```

No Linux, compilar pede também `libasound2-dev` (Debian/Ubuntu),
`alsa-lib-devel` (Fedora) ou `alsa-lib` (Arch).

Para gerar o binário de distribuição sem embutir caminhos da máquina
de build:

```bash
RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$PWD=/vertcraft" \
  cargo build --release --locked --workspace
```

A pasta `packaging/` guarda o arquivo `.desktop`, o `PKGBUILD` do
Arch, o script do instalador Windows (NSIS), o `AppRun` do AppImage, o
atalho do portátil Linux e o gerador da arte (ícone, banner e social
preview em `assets/`).

## Licença

MIT — veja [LICENSE](LICENSE). O ffmpeg embutido nos pacotes Windows
é um executável separado, sob GPLv3, com a licença e a origem
incluídas no pacote; o yt-dlp é Unlicense.

Feito por Bmsao e FlawNesk.
