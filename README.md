<div align="center">

<img src="assets/banner.png" alt="VertCraft — Drop. Convert. Done." width="100%">

**Conversor e downloader de mídia leve em Rust para Windows e Linux — agora com a interface Aurora.**
Converta imagens, GIFs, vídeos e áudios e baixe mídia colando um link —
tudo num app só, rápido e sem enrolação.

![Rust](https://img.shields.io/badge/Rust-000000?style=flat&logo=rust&logoColor=white)
![Windows 10/11](https://img.shields.io/badge/Windows_10%2F11-0078D6?style=flat&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?style=flat&logo=linux&logoColor=black)
![Versão](https://img.shields.io/badge/vers%C3%A3o-v0.3.0-2dd4a8?style=flat)
![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-green?style=flat)

<img src="docs/screenshot.png" alt="Interface do VertCraft com a fila de conversão" width="820">

</div>

---

## Novidades da v0.3.0 Aurora

- Interface nova Aurora: tema escuro verde-menta e violeta, fonte
  Manrope, cartões e ícones desenhados, fila como protagonista e
  cabeçalho que encolhe quando a fila enche.
- Configurações persistentes (pasta de saída, qualidade, somente
  áudio, remover metadados e pasta de motores opcional) e botão para
  atualizar o yt-dlp na cópia da pasta do usuário.
- Especificação de automação para agentes e integração em
  [`docs/automacao/`](docs/automacao/README.md): contrato do core,
  schemas JSON e códigos de saída. O CLI em si é o próximo passo.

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

## Downloads (v0.3.0)

| Sistema | Arquivo | Para quem |
|---|---|---|
| Windows 10/11 | `vertcraft-v0.3.0-windows-instalador.exe` | Instala na pasta do usuário, com atalho no menu Iniciar e desinstalador. Motores embutidos. |
| Windows 10/11 | `vertcraft-v0.3.0-windows-portatil.zip` | Portátil: extrair e abrir, sem instalar. Motores embutidos. |
| Linux (qualquer distro) | `vertcraft-v0.3.0-x86_64.AppImage` | Universal: um arquivo só, roda nos desktops em geral. |
| Linux (qualquer distro) | `vertcraft-v0.3.0-linux-portatil.tar.gz` | Portátil: extrair e executar, sem instalar. |
| Debian, Ubuntu e derivados | `vertcraft_0.3.0_amd64.deb` | Pacote do sistema, com dependências declaradas. |
| Fedora e derivados (RPM) | `vertcraft-0.3.0-1.x86_64.rpm` | Pacote do sistema, com dependências declaradas. |
| Arch e derivados | `vertcraft-0.3.0-1-x86_64.pkg.tar.zst` | Pacote do sistema, com dependências declaradas. |
| Linux x86_64 | `vertcraft-v0.3.0-linux-x86_64` | Só o binário, para quem prefere montar do seu jeito. |

No Windows, os motores (ffmpeg/ffprobe e yt-dlp) já vêm embutidos nos
dois pacotes. No Linux, eles vêm do sistema: os pacotes `.deb`, `.rpm`
e Arch declaram as dependências e o gerenciador instala junto; no
AppImage e no portátil, instale `ffmpeg` e `yt-dlp` pela sua distro
(veja [Requisitos](#requisitos)). Se faltar algum motor, o próprio app
avisa na tela e mostra o comando de instalação.

## Instalação

<details>
<summary><strong>Windows — instalador</strong></summary>

1. Baixe `vertcraft-v0.3.0-windows-instalador.exe` e execute.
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

1. Baixe `vertcraft-v0.3.0-windows-portatil.zip` e extraia inteiro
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
chmod +x vertcraft-v0.3.0-x86_64.AppImage
./vertcraft-v0.3.0-x86_64.AppImage
```

O AppImage traz o app, o ícone, o arquivo `.desktop` e as bibliotecas
`libxkbcommon`/`libxkbcommon-x11`. As bibliotecas gráficas ligadas ao
driver (OpenGL/EGL, X11, Wayland) e os motores ffmpeg/yt-dlp continuam
sendo os do sistema, como é o padrão em AppImage. Para integrar ao
menu de aplicativos, use o gerenciador de AppImages da sua distro
(por exemplo, o Shelly no Arch ou o Gear Lever).

</details>

<details>
<summary><strong>Linux — portátil (tar.gz, sem instalar)</strong></summary>

```bash
tar -xzf vertcraft-v0.3.0-linux-portatil.tar.gz
cd VertCraft
./vertcraft
```

O `LEIA-ME.txt` dentro do pacote explica como, opcionalmente, colocar
o atalho no menu de aplicativos. Motores e bibliotecas gráficas são
os do sistema (veja [Requisitos](#requisitos)).

</details>

<details>
<summary><strong>Debian, Ubuntu e derivados (.deb)</strong></summary>

```bash
sudo apt install ./vertcraft_0.3.0_amd64.deb
```

O `apt` resolve as dependências declaradas (ffmpeg, yt-dlp e
bibliotecas gráficas). Depois é só abrir o VertCraft pelo menu de
aplicativos ou com o comando `vertcraft`.

</details>

<details>
<summary><strong>Fedora e derivados (.rpm)</strong></summary>

```bash
sudo dnf install ./vertcraft-0.3.0-1.x86_64.rpm
```

As dependências usam os nomes de pacote do Fedora. Em outras distros
RPM onde os nomes diferem (como o openSUSE), prefira o AppImage ou o
portátil.

</details>

<details>
<summary><strong>Arch e derivados (.pkg.tar.zst)</strong></summary>

```bash
sudo pacman -U vertcraft-0.3.0-1-x86_64.pkg.tar.zst
```

O `pacman` resolve as dependências declaradas (ffmpeg, yt-dlp e
bibliotecas gráficas). O `PKGBUILD` usado como referência fica na
pasta `packaging/` do repositório.

</details>

## Como usar

### Converter

Arraste os arquivos para a janela (ou use **Escolher arquivos** /
Ctrl+O). O VertCraft detecta o tipo de cada item automaticamente e
você escolhe o formato de saída por item — ou aplica um formato para
a fila inteira de uma vez.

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
- **Piorar qualidade** como controle separado, reduzir ruído, nitidez
  e psicodélico simples (matiz girando).

### Edição rápida

Na seção **Edição rápida** da aba Converter, sem timeline e sem tela
de exportação separada — o resultado entra na mesma fila:

- **Cortar** o vídeo informando início e fim em segundos. O corte
  rápido, sem reencode, é o padrão e encaixa no keyframe mais
  próximo; o corte preciso, com reencode, é opcional.
- **Mutar** o áudio com um botão.
- **Trocar o áudio** por outro arquivo, com atraso de sincronia,
  volume e opção de manter o áudio original baixo por baixo.

## Formatos suportados

| Entrada | Saídas |
|---|---|
| Imagem (PNG, JPG, WebP, BMP, GIF, TIFF, AVIF, ICO, HEIC/HEIF) | PNG, JPG, WebP, BMP, GIF |
| Vídeo (MP4, WebM, MKV, MOV) | MP4, WebM, MKV, MOV, GIF animado, MP3/M4A/WAV (extração de áudio) |
| Áudio (MP3, WAV, FLAC, OGG, M4A) | MP3, WAV, FLAC, OGG, M4A |
| GIF animado | MP4, WebM e os formatos de imagem acima |

Precisão importante: TIFF, AVIF, ICO e HEIC/HEIF são aceitos **na
entrada**; a **saída** nesses formatos ainda não existe. HEIC/HEIF de
entrada depende de o ffmpeg suportar HEVC.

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
instalação mínima ou VM enxuta podem faltar — nesse caso o app nem
abre e o terminal mostra um erro citando `libxkbcommon-x11`. Instale
com:

```bash
# Debian/Ubuntu
sudo apt install libxkbcommon0 libxkbcommon-x11-0 libgl1 libwayland-client0

# Arch
sudo pacman -S libxkbcommon libxkbcommon-x11 mesa wayland
```

Os pacotes `.deb`, `.rpm` e Arch já declaram essas dependências; o
AppImage embute a dupla `libxkbcommon`/`libxkbcommon-x11`.

## Limitações conhecidas

- Saída de imagem em TIFF, AVIF e ICO ainda não existe (a entrada já
  aceita).
- O psicodélico completo, que distorce tela e áudio progressivamente,
  e o upscale de verdade ficam para a v1.1. Hoje há o psicodélico
  simples, de matiz girando.
- Reverso de vídeo longo consome bastante memória.
- No Linux, ffmpeg e yt-dlp ainda não vêm embutidos: são os do
  sistema. No Windows, já vêm nos pacotes.
- Os executáveis ainda não são assinados digitalmente, então o
  SmartScreen do Windows avisa na primeira execução.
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
- [ ] Saída de imagem em TIFF, AVIF e ICO
- [ ] Prévia de pitch integrada e prévia tocando na edição rápida
- [ ] Psicodélico progressivo completo e upscale (v1.1)
- [ ] Núcleo reutilizável + CLI, para automação e uso por IA
- [ ] Histórico de conversões e downloads

Fora da v1, no roteiro: extrair frame, renomear em lote, pasta
vigiada, menu de contexto do sistema, legenda, juntar vídeos,
transcrição, remover fundo e PDF. Editor com timeline também fica
para depois — a ideia é praticidade, não virar um editor completo.

## Desenvolvimento

Pré-requisito: [Rust](https://rustup.rs) estável.

```bash
git clone https://github.com/Bmsaoh/VertCraft.git
cd VertCraft
cargo run --release
cargo test --release
```

São 27 testes: unitários (detecção de tipo, montagem dos comandos do
ffmpeg/yt-dlp, parse de progresso) e de conversão real com amostras
sintéticas geradas na hora, incluindo cancelamento no meio da
conversão.

Para gerar o binário de distribuição sem embutir caminhos da máquina
de build:

```bash
RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$PWD=/vertcraft" \
  cargo build --release
```

A pasta `packaging/` guarda o arquivo `.desktop`, o `PKGBUILD` do
Arch, o script do instalador Windows (NSIS) e o gerador da arte
(ícone, banner e social preview em `assets/`).

## Licença

MIT — veja [LICENSE](LICENSE). O ffmpeg embutido nos pacotes Windows
é um executável separado, sob GPLv3, com a licença e a origem
incluídas no pacote; o yt-dlp é Unlicense.

Feito por Bmsao e FlawNesk.
