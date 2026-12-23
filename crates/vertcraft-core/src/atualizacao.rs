//! Auto-update dentro do app, sem egui: comparar versão, ler o
//! manifesto/release, conferir SHA-256 antes de executar qualquer
//! coisa e trocar o arquivo do formato certo. Nada de token embutido:
//! a fonte é a release pública ou um manifesto público separado
//! (decisão de lançamento dos donos). Pacotes de distro só avisam.

use std::path::{Path, PathBuf};

pub const VERSAO_ATUAL: &str = env!("CARGO_PKG_VERSION");

/// Compara versões "1.2.3" (com ou sem v na frente).
pub fn versao_maior(nova: &str, atual: &str) -> bool {
    fn partes(v: &str) -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split(['.', '-'])
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    }
    let (a, b) = (partes(nova), partes(atual));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReleaseInfo {
    pub versao: String,
    pub notas: String,
    /// (nome do asset, url de download)
    pub assets: Vec<(String, String)>,
    /// URL do SHA256SUMS.txt, quando a release traz um.
    pub sha256sums_url: Option<String>,
    /// Hashes por asset vindos do manifesto latest.json, quando houver.
    pub hashes: Vec<(String, String)>,
}

fn campo_json_texto(json: &str, campo: &str) -> Option<String> {
    let agulha = format!("\"{campo}\"");
    let pos = json.find(&agulha)? + agulha.len();
    let resto = json[pos..].trim_start().strip_prefix(':')?.trim_start();
    let resto = resto.strip_prefix('"')?;
    let mut saida = String::new();
    let mut chars = resto.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(saida),
            '\\' => match chars.next() {
                Some('n') => saida.push('\n'),
                Some('t') => saida.push('\t'),
                Some('r') => {}
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    if let Ok(codigo) = u32::from_str_radix(&hex, 16) {
                        if (0xD800..0xDC00).contains(&codigo) {
                            // Par substituto: consome o \uXXXX seguinte.
                            let mut resto = chars.clone();
                            if resto.next() == Some('\\') && resto.next() == Some('u') {
                                let hex2: String = resto.by_ref().take(4).collect();
                                if let Ok(baixo) = u32::from_str_radix(&hex2, 16) {
                                    let combinado =
                                        0x10000 + ((codigo - 0xD800) << 10) + (baixo - 0xDC00);
                                    if let Some(c) = char::from_u32(combinado) {
                                        saida.push(c);
                                        chars = resto;
                                        continue;
                                    }
                                }
                            }
                        } else if let Some(c) = char::from_u32(codigo) {
                            saida.push(c);
                        }
                    }
                }
                Some(outro) => saida.push(outro),
                None => break,
            },
            outro => saida.push(outro),
        }
    }
    None
}

/// Lê a resposta da API de releases do GitHub (release mais recente)
/// ou um manifesto público no mesmo formato de campos. Parse mínimo,
/// sem dependência: tag_name, name/body e pares name/browser_download_url.
pub fn ler_release_json(json: &str) -> Option<ReleaseInfo> {
    let tag = campo_json_texto(json, "tag_name")?;
    let versao = tag.trim_start_matches('v').to_string();
    let notas = campo_json_texto(json, "body")
        .or_else(|| campo_json_texto(json, "name"))
        .unwrap_or_default();
    let mut assets = Vec::new();
    let mut resto = json;
    while let Some(pos) = resto.find("\"browser_download_url\"") {
        let antes = &resto[..pos];
        let url = campo_json_texto(&resto[pos..], "browser_download_url")?;
        // O nome do asset é o último "name" antes da URL no mesmo objeto.
        let nome = antes
            .rfind("\"name\"")
            .and_then(|n| campo_json_texto(&antes[n..], "name"))
            .unwrap_or_default();
        if !nome.is_empty() {
            assets.push((nome, url));
        }
        resto = &resto[pos + 22..];
    }
    let sha256sums_url = assets
        .iter()
        .find(|(n, _)| n == "SHA256SUMS.txt")
        .map(|(_, u)| u.clone());
    Some(ReleaseInfo {
        versao,
        notas,
        assets,
        sha256sums_url,
        hashes: Vec::new(),
    })
}

/// Extrai o hash esperado de um asset do texto do SHA256SUMS.txt.
pub fn hash_esperado(sums: &str, asset: &str) -> Option<String> {
    for linha in sums.lines() {
        let mut partes = linha.split_whitespace();
        let (Some(hash), Some(nome)) = (partes.next(), partes.next()) else {
            continue;
        };
        if nome.trim_start_matches('*') == asset && hash.len() == 64 {
            return Some(hash.to_lowercase());
        }
    }
    None
}

// SHA-256 próprio (FIPS 180-4), para conferir o download sem trazer
// dependência nova só para isso. Conferido contra vetores conhecidos.
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256_hex(dados: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bits = (dados.len() as u64) * 8;
    let mut msg = dados.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for bloco in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                bloco[i * 4],
                bloco[i * 4 + 1],
                bloco[i * 4 + 2],
                bloco[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (i, v) in [a, b, c, d, e, f, g, hh].iter().enumerate() {
            h[i] = h[i].wrapping_add(*v);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

/// Confere o arquivo baixado contra o hash publicado. Hash errado ou
/// arquivo ilegível = false, e nada é executado.
pub fn conferir_arquivo(caminho: &Path, hash_esperado: &str) -> bool {
    match std::fs::read(caminho) {
        Ok(dados) => sha256_hex(&dados) == hash_esperado.to_lowercase(),
        Err(_) => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatoInstalacao {
    /// AppImage: baixar ao lado, tornar executável, relançar dele.
    AppImage,
    /// Instalador Windows: baixar e rodar em modo silencioso (/S).
    InstaladorWindows,
    /// Portátil: trocar arquivos com processo ajudante.
    Portatil,
    /// .deb/.rpm/Arch/binário de pacote: só avisar, quem manda é o
    /// gerenciador de pacotes.
    PacoteSistema,
    /// Só o executável, sem o resto do pacote ao lado: só avisar, para
    /// não espalhar os arquivos do portátil numa pasta qualquer.
    Avulso,
}

impl FormatoInstalacao {
    pub fn pode_atualizar_sozinho(&self) -> bool {
        !matches!(
            self,
            FormatoInstalacao::PacoteSistema | FormatoInstalacao::Avulso
        )
    }
    /// Nome do asset da release para este formato, nesta plataforma.
    pub fn asset_esperado(&self, versao: &str) -> Option<String> {
        match self {
            FormatoInstalacao::AppImage => Some(format!("vertcraft-v{versao}-x86_64.AppImage")),
            FormatoInstalacao::InstaladorWindows => {
                Some(format!("vertcraft-v{versao}-windows-instalador.exe"))
            }
            FormatoInstalacao::Portatil => {
                if cfg!(windows) {
                    Some(format!("vertcraft-v{versao}-windows-portatil.zip"))
                } else {
                    Some(format!("vertcraft-v{versao}-linux-portatil.tar.gz"))
                }
            }
            FormatoInstalacao::PacoteSistema | FormatoInstalacao::Avulso => None,
        }
    }
}

/// Detecta como o app está rodando: AppImage montado, desinstalador ao
/// lado do exe, caminho de sistema (pacote da distro) ou portátil.
pub fn detectar_formato() -> FormatoInstalacao {
    let Ok(exe) = std::env::current_exe() else {
        return FormatoInstalacao::Avulso;
    };
    let montagem = std::env::var_os("APPIMAGE")
        .and(std::env::var_os("APPDIR"))
        .map(PathBuf::from);
    formato_de(&exe, montagem.as_deref())
}

fn formato_de(exe: &Path, montagem: Option<&Path>) -> FormatoInstalacao {
    // As variáveis passam para os programas filhos: um portátil aberto
    // pelo terminal de outro AppImage não é um AppImage.
    if montagem.is_some_and(|m| exe.starts_with(m)) {
        return FormatoInstalacao::AppImage;
    }
    let Some(dir) = exe.parent() else {
        return FormatoInstalacao::Avulso;
    };
    // `Desinstalar.exe` é o que o packaging/vertcraft.nsi grava.
    if dir.join("Desinstalar.exe").exists() {
        return FormatoInstalacao::InstaladorWindows;
    }
    if exe.starts_with("/usr") || exe.starts_with("/opt") {
        return FormatoInstalacao::PacoteSistema;
    }
    let cli = format!("vertcraft-cli{}", std::env::consts::EXE_SUFFIX);
    if dir.join(cli).exists() {
        FormatoInstalacao::Portatil
    } else {
        FormatoInstalacao::Avulso
    }
}

/// Põe o AppImage novo no lugar do atual, com o mesmo nome: atalhos e
/// menus que apontam para ele abrem a versão nova. O atual, ainda em
/// uso, vira `.anterior` ao lado. Devolve o caminho a relançar.
pub fn preparar_appimage_novo(baixado: &Path, atual: &Path) -> Result<PathBuf, String> {
    let ao_lado = |fim: &str| {
        let mut nome = atual.as_os_str().to_owned();
        nome.push(fim);
        PathBuf::from(nome)
    };
    let (novo, anterior) = (ao_lado(".novo"), ao_lado(".anterior"));
    let trocar = || -> std::io::Result<()> {
        std::fs::copy(baixado, &novo)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&novo, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(atual, &anterior)?;
        std::fs::rename(&novo, atual).inspect_err(|_| {
            let _ = std::fs::rename(&anterior, atual);
        })
    };
    trocar().map_err(|e| {
        let _ = std::fs::remove_file(&novo);
        format!("Não foi possível gravar ao lado do AppImage atual: {e}")
    })?;
    let _ = std::fs::remove_file(baixado);
    Ok(atual.to_path_buf())
}

/// Solta o ajudante que espera o processo `pid` fechar, instala o pacote
/// (ZIP ou instalador no Windows, tar.gz no Linux) na pasta de `exe` e
/// abre o programa de novo. Se algo falhar, a versão antiga volta.
pub fn trocar_quando_fechar(pacote: &Path, exe: &Path, pid: u32) -> Result<(), String> {
    let pasta = exe.parent().ok_or("Não achei a pasta do programa.")?;
    #[cfg(windows)]
    let mut comando = {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(include_str!("trocar.ps1"))
            .env("VERTCRAFT_PID", pid.to_string())
            .env("VERTCRAFT_PACOTE", pacote)
            .env("VERTCRAFT_PASTA", pasta)
            .env("VERTCRAFT_EXE", exe)
            .creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut comando = {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", include_str!("trocar.sh"), "vertcraft"])
            .arg(pid.to_string())
            .args([pacote, pasta, exe]);
        c
    };
    comando
        .stdin(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Não consegui preparar a troca: {e}"))
}

/// URL da API de releases. Com o repo privado ela responde 404 sem
/// autenticação — por isso o auto-update só liga de verdade com repo
/// público ou manifesto público, decisão dos donos no lançamento.
/// `VERTCRAFT_UPDATE_URL` permite apontar para o manifesto escolhido
/// (e para o servidor de mentira dos testes).
pub fn url_de_verificacao() -> String {
    // Fonte principal: manifesto latest.json da release mais recente,
    // servido pela CDN sem o limite de 60 pedidos/hora da API.
    // VERTCRAFT_UPDATE_URL aponta para outro manifesto (testes,
    // manifesto público separado).
    std::env::var("VERTCRAFT_UPDATE_URL").unwrap_or_else(|_| {
        "https://github.com/Bmsaoh/VertCraft/releases/latest/download/latest.json".to_string()
    })
}

pub fn url_api_reserva() -> String {
    "https://api.github.com/repos/Bmsaoh/VertCraft/releases/latest".to_string()
}

/// Lê o manifesto latest.json gerado no CI da release:
/// {"versao":"0.4.0","notas":"...","assets":[{"nome":"...","url":"...","sha256":"..."}]}
/// Aceita também version/name no lugar de versao/nome.
pub fn ler_manifesto_json(json: &str) -> Option<ReleaseInfo> {
    let versao = campo_json_texto(json, "versao")
        .or_else(|| campo_json_texto(json, "version"))?
        .trim_start_matches('v')
        .to_string();
    let notas = campo_json_texto(json, "notas").unwrap_or_default();
    let mut assets = Vec::new();
    let mut hashes = Vec::new();
    let mut resto = json;
    while let Some(pos) = resto.find("\"url\"") {
        let antes = &resto[..pos];
        let url = campo_json_texto(&resto[pos..], "url")?;
        let nome = antes
            .rfind("\"nome\"")
            .and_then(|n| campo_json_texto(&antes[n..], "nome"))
            .or_else(|| {
                antes
                    .rfind("\"name\"")
                    .and_then(|n| campo_json_texto(&antes[n..], "name"))
            })
            .unwrap_or_default();
        if !nome.is_empty() {
            if let Some(hash) = campo_json_texto(&resto[pos..], "sha256") {
                if hash.len() == 64 {
                    hashes.push((nome.clone(), hash.to_lowercase()));
                }
            }
            assets.push((nome, url));
        }
        resto = &resto[pos + 5..];
    }
    let sha256sums_url = assets
        .iter()
        .find(|(n, _)| n == "SHA256SUMS.txt")
        .map(|(_, u)| u.clone());
    Some(ReleaseInfo {
        versao,
        notas,
        assets,
        sha256sums_url,
        hashes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_versoes() {
        assert!(versao_maior("0.4.0", "0.3.0"));
        assert!(versao_maior("v1.0.0", "0.9.9"));
        assert!(!versao_maior("0.3.0", "0.3.0"));
        assert!(!versao_maior("0.2.9", "0.3.0"));
    }

    #[test]
    fn sha256_vetores_conhecidos() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let longo = vec![b'a'; 100_000];
        assert_eq!(
            sha256_hex(&longo),
            "6d1cf22d7cc09b085dfc25ee1a1f3ae0265804c607bc2074ad253bcc82fd81ee"
        );
    }

    #[test]
    fn le_release_e_hash() {
        let json = r#"{"tag_name":"v0.4.0","name":"VertCraft v0.4.0","body":"Novidades","assets":[{"name":"vertcraft-v0.4.0-x86_64.AppImage","browser_download_url":"https://example.invalid/app.AppImage"},{"name":"SHA256SUMS.txt","browser_download_url":"https://example.invalid/SHA256SUMS.txt"}]}"#;
        let r = ler_release_json(json).unwrap();
        assert_eq!(r.versao, "0.4.0");
        assert_eq!(r.assets.len(), 2);
        assert!(r.sha256sums_url.is_some());
        let sums = "abc123  vertcraft-v0.4.0-x86_64.AppImage\n";
        assert!(hash_esperado(sums, "vertcraft-v0.4.0-x86_64.AppImage").is_none()); // curto demais
        let hash = "a".repeat(64);
        let sums = format!("{hash}  vertcraft-v0.4.0-x86_64.AppImage\n");
        assert_eq!(
            hash_esperado(&sums, "vertcraft-v0.4.0-x86_64.AppImage"),
            Some(hash)
        );
    }

    #[test]
    fn manifesto_decodifica_unicode() {
        let json = r#"{"versao":"0.4.1","notas":"Vers\u00e3o de mentira","assets":[]}"#;
        let release = ler_manifesto_json(json).unwrap();
        assert_eq!(release.notas, "Versão de mentira");
    }

    #[test]
    fn formato_pelo_que_esta_ao_lado_do_programa() {
        use FormatoInstalacao::*;
        let pasta = tempfile::tempdir().unwrap();
        let sufixo = std::env::consts::EXE_SUFFIX;
        let exe = pasta.path().join(format!("vertcraft{sufixo}"));
        assert_eq!(formato_de(&exe, None), Avulso);
        std::fs::write(pasta.path().join(format!("vertcraft-cli{sufixo}")), b"x").unwrap();
        assert_eq!(formato_de(&exe, None), Portatil);
        // APPIMAGE herdado de outro programa não engana.
        assert_eq!(formato_de(&exe, Some(Path::new("/tmp/.mount_x"))), Portatil);
        assert_eq!(formato_de(&exe, Some(pasta.path())), AppImage);
        std::fs::write(pasta.path().join("Desinstalar.exe"), b"x").unwrap();
        assert_eq!(formato_de(&exe, None), InstaladorWindows);
        let sistema = Path::new("/usr/bin/vertcraft");
        assert_eq!(formato_de(sistema, None), PacoteSistema);
    }

    #[test]
    fn appimage_novo_fica_no_lugar_do_atual() {
        let pasta = tempfile::tempdir().unwrap();
        let atual = pasta.path().join("Vert Craft ação.AppImage");
        let baixado = pasta.path().join("vertcraft-v9.9.9-x86_64.AppImage");
        std::fs::write(&atual, b"velho").unwrap();
        std::fs::write(&baixado, b"novo").unwrap();
        assert_eq!(preparar_appimage_novo(&baixado, &atual).unwrap(), atual);
        assert_eq!(std::fs::read(&atual).unwrap(), b"novo");
        let anterior = pasta.path().join("Vert Craft ação.AppImage.anterior");
        assert_eq!(std::fs::read(anterior).unwrap(), b"velho");
        // Download sumiu: o atual continua lá.
        assert!(preparar_appimage_novo(&baixado, &atual).is_err());
        assert_eq!(std::fs::read(&atual).unwrap(), b"novo");
        assert_eq!(std::fs::read_dir(pasta.path()).unwrap().count(), 2);
    }

    /// Troca de verdade, com o ajudante do sistema, numa pasta com tudo
    /// que quebrava o comando antigo: espaço, acento, aspa e colchete.
    #[test]
    fn portatil_e_trocado_pelo_pacote_novo() {
        let base = tempfile::tempdir().unwrap();
        let pasta = base.path().join("caixa d'água [1] ação");
        let origem = base.path().join("VertCraft");
        std::fs::create_dir_all(&pasta).unwrap();
        std::fs::create_dir_all(&origem).unwrap();
        // O "programa" novo precisa rodar e sair sozinho.
        let (nome, tar_modo, pacote) = if cfg!(windows) {
            ("vertcraft.exe", "-acf", "novo pacote.zip")
        } else {
            ("vertcraft", "-czf", "novo pacote.tar.gz")
        };
        if cfg!(windows) {
            let raiz = std::env::var("SystemRoot").unwrap();
            let inofensivo = Path::new(&raiz).join("System32/hostname.exe");
            std::fs::copy(inofensivo, origem.join(nome)).unwrap();
        } else {
            std::fs::write(origem.join(nome), "#!/bin/sh\ntouch \"$0.rodou\"\n").unwrap();
        }
        std::fs::write(origem.join("LEIA-ME.txt"), b"novo").unwrap();
        // O tar do Windows (bsdtar) também escreve ZIP.
        let tar = if cfg!(windows) {
            PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32/tar.exe")
        } else {
            "tar".into()
        };
        let pacote = base.path().join(pacote);
        let ok = std::process::Command::new(tar)
            .arg(tar_modo)
            .arg(&pacote)
            .arg("-C")
            .arg(base.path())
            .arg("VertCraft")
            .status()
            .unwrap();
        assert!(ok.success());
        let exe = pasta.join(nome);
        let trocar_e_esperar = |pacote: &Path| {
            // Um processo que já terminou: não há o que esperar.
            trocar_quando_fechar(pacote, &exe, 0x7FFF_FFF0).unwrap();
            let limite = std::time::Instant::now() + std::time::Duration::from_secs(40);
            while pacote.exists() && std::time::Instant::now() < limite {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert!(!pacote.exists(), "o ajudante não terminou");
        };

        // Pacote estragado: a versão antiga fica inteira.
        std::fs::write(&exe, b"velho").unwrap();
        std::fs::write(pasta.join("LEIA-ME.txt"), b"velho").unwrap();
        let ruim = base.path().join(format!(
            "ruim-{}",
            pacote.file_name().unwrap().to_str().unwrap()
        ));
        std::fs::write(&ruim, b"isto nao e um pacote").unwrap();
        trocar_e_esperar(&ruim);
        assert_eq!(std::fs::read(&exe).unwrap(), b"velho");

        trocar_e_esperar(&pacote);
        assert_eq!(std::fs::read(pasta.join("LEIA-ME.txt")).unwrap(), b"novo");
        assert_eq!(
            std::fs::read(&exe).unwrap(),
            std::fs::read(origem.join(nome)).unwrap()
        );
        let sobras: Vec<_> = std::fs::read_dir(&pasta)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.contains("antigo") || n.contains("atualizacao") || n == "VertCraft")
            .collect();
        assert!(sobras.is_empty(), "{sobras:?}");
    }

    #[test]
    fn formato_e_asset() {
        assert!(FormatoInstalacao::AppImage.pode_atualizar_sozinho());
        assert!(!FormatoInstalacao::PacoteSistema.pode_atualizar_sozinho());
        assert_eq!(
            FormatoInstalacao::AppImage.asset_esperado("0.4.0").unwrap(),
            "vertcraft-v0.4.0-x86_64.AppImage"
        );
    }
}

/// Busca a release mais recente (ou manifesto) pela rede. Offline ou
/// repo privado sem acesso = erro legível; quem chama decide calar.
fn garantir_provider_tls() {
    use std::sync::Once;
    static UMA_VEZ: Once = Once::new();
    UMA_VEZ.call_once(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Lê um texto pequeno (lista de hashes) pela rede.
pub fn ler_texto(url: &str) -> Result<String, String> {
    garantir_provider_tls();
    ureq::get(url)
        .header("User-Agent", "VertCraft")
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| format!("Não consegui ler {url}: {e}"))
}

pub fn buscar_release() -> Result<ReleaseInfo, String> {
    garantir_provider_tls();
    // Manifesto latest.json primeiro; API de releases só como reserva.
    let urls = [url_de_verificacao(), url_api_reserva()];
    let mut ultimo_erro = String::new();
    for url in urls {
        match ureq::get(&url)
            .header("User-Agent", "VertCraft")
            .header("Accept", "application/vnd.github+json")
            .call()
        {
            Ok(mut resposta) => match resposta.body_mut().read_to_string() {
                Ok(texto) => {
                    if let Some(info) =
                        ler_manifesto_json(&texto).or_else(|| ler_release_json(&texto))
                    {
                        return Ok(info);
                    }
                    ultimo_erro = "Resposta de atualização inesperada.".into();
                }
                Err(e) => ultimo_erro = format!("Resposta de atualização ilegível: {e}"),
            },
            Err(e) => ultimo_erro = format!("Não foi possível verificar atualizações: {e}"),
        }
    }
    Err(ultimo_erro)
}

/// Baixa um arquivo com progresso 0..1 e cancelamento cooperativo.
/// Grava em `.parcial` e só renomeia no fim: download interrompido
/// nunca vira executável.
pub fn baixar(
    url: &str,
    destino: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    mut progresso: impl FnMut(f32),
) -> Result<(), String> {
    garantir_provider_tls();
    use std::io::{Read, Write};
    let mut resposta = ureq::get(url)
        .header("User-Agent", "VertCraft")
        .call()
        .map_err(|e| format!("Download da atualização falhou: {e}"))?;
    let total = resposta
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let parcial = destino.with_extension("parcial");
    if let Some(pasta) = destino.parent() {
        std::fs::create_dir_all(pasta)
            .map_err(|e| format!("Sem permissão para gravar a atualização: {e}"))?;
    }
    let mut arquivo = std::fs::File::create(&parcial)
        .map_err(|e| format!("Sem permissão para gravar a atualização: {e}"))?;
    let mut leitor = resposta.body_mut().as_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut feito = 0u64;
    loop {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = std::fs::remove_file(&parcial);
            return Err("Atualização cancelada.".into());
        }
        match leitor.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                arquivo
                    .write_all(&buf[..n])
                    .map_err(|e| format!("Falha ao gravar a atualização: {e}"))?;
                feito += n as u64;
                if let Some(total) = total.filter(|t| *t > 0) {
                    progresso((feito as f32 / total as f32).clamp(0.0, 1.0));
                }
            }
            Err(e) => {
                let _ = std::fs::remove_file(&parcial);
                return Err(format!("Download da atualização interrompido: {e}"));
            }
        }
    }
    drop(arquivo);
    std::fs::rename(&parcial, destino)
        .map_err(|e| format!("Não foi possível concluir a atualização: {e}"))?;
    progresso(1.0);
    Ok(())
}

/// Baixa o asset do formato e confere o SHA-256 publicado antes de
/// devolver o caminho. Hash adulterado = arquivo descartado, erro.
pub fn baixar_asset_conferido(
    release: &ReleaseInfo,
    formato: FormatoInstalacao,
    pasta: &Path,
    cancel: &std::sync::atomic::AtomicBool,
    progresso: impl FnMut(f32),
) -> Result<PathBuf, String> {
    garantir_provider_tls();
    let nome = formato
        .asset_esperado(&release.versao)
        .ok_or("Este formato atualiza pelo gerenciador de pacotes.")?;
    let url = release
        .assets
        .iter()
        .find(|(n, _)| *n == nome)
        .map(|(_, u)| u.clone())
        .ok_or_else(|| format!("A release não traz o arquivo {nome}."))?;
    let esperado = match release.hashes.iter().find(|(n, _)| *n == nome) {
        Some((_, hash)) => hash.clone(),
        None => {
            let sums_url = release
                .sha256sums_url
                .clone()
                .ok_or("A release não traz hashes; atualização recusada.")?;
            let mut resposta = ureq::get(&sums_url)
                .header("User-Agent", "VertCraft")
                .call()
                .map_err(|e| format!("Não foi possível ler os hashes da release: {e}"))?;
            let sums = resposta
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("Hashes da release ilegíveis: {e}"))?;
            hash_esperado(&sums, &nome)
                .ok_or("O arquivo não está no SHA256SUMS.txt; atualização recusada.")?
        }
    };
    let destino = pasta.join(&nome);
    baixar(&url, &destino, cancel, progresso)?;
    if !conferir_arquivo(&destino, &esperado) {
        let _ = std::fs::remove_file(&destino);
        return Err("O arquivo baixado não bate com o hash publicado e foi descartado.".into());
    }
    Ok(destino)
}
