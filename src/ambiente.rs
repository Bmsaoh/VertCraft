//! O que vem antes da janela: ambiente limpo para os motores, escolha
//! entre Wayland e X11 e uma explicação legível quando nada abre.

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

/// A janela chegou a existir. Depois disso, um erro não é de abertura.
static ABRIU: AtomicBool = AtomicBool::new(false);

pub fn janela_aberta() {
    ABRIU.store(true, Ordering::Relaxed);
}

fn definida(nome: &str) -> bool {
    std::env::var_os(nome).is_some_and(|v| !v.is_empty())
}

/// Chamar no começo de `main`, antes de existir qualquer thread.
pub fn preparar() {
    if !cfg!(target_os = "linux") {
        return;
    }
    // O AppImage empresta bibliotecas por LD_LIBRARY_PATH. O carregador já
    // leu a variável; deixá-la ali só faria o ffmpeg, o yt-dlp e o
    // gerenciador de arquivos do sistema abrirem as bibliotecas erradas.
    if let Some(original) = std::env::var_os("VERTCRAFT_LD_ORIGINAL") {
        if original.is_empty() {
            std::env::remove_var("LD_LIBRARY_PATH");
        } else {
            std::env::set_var("LD_LIBRARY_PATH", original);
        }
    }
    if definida("VERTCRAFT_X11") && definida("DISPLAY") {
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::remove_var("WAYLAND_SOCKET");
    }
}

fn wayland() -> bool {
    cfg!(target_os = "linux") && (definida("WAYLAND_DISPLAY") || definida("WAYLAND_SOCKET"))
}

/// A biblioteca de janelas ainda não recebe arquivos soltos no Wayland.
pub fn recebe_arrastados() -> bool {
    !wayland()
}

/// Variável a ligar na próxima tentativa, quando a janela não abre:
/// primeiro sai do Wayland, depois troca a placa de vídeo pelo Mesa.
fn proxima_tentativa(wayland: bool, x11: bool, sem_placa: bool) -> Option<&'static str> {
    if wayland && x11 {
        Some("VERTCRAFT_X11")
    } else if !sem_placa {
        Some("LIBGL_ALWAYS_SOFTWARE")
    } else {
        None
    }
}

/// Recomeça o programa com a próxima opção. Só volta se não der.
#[cfg(target_os = "linux")]
fn tentar_de_novo(erro: &str) {
    use std::os::unix::process::CommandExt;
    let Some(variavel) = proxima_tentativa(
        wayland(),
        definida("DISPLAY"),
        definida("LIBGL_ALWAYS_SOFTWARE"),
    ) else {
        return;
    };
    eprintln!("a janela não abriu ({erro}); tentando com {variavel}=1");
    // No AppImage quem prepara as bibliotecas é o AppRun.
    let programa = std::env::var_os("APPDIR")
        .map(|d| std::path::PathBuf::from(d).join("AppRun"))
        .filter(|p| p.is_file())
        .or_else(|| std::env::current_exe().ok());
    if let Some(programa) = programa {
        let falha = std::process::Command::new(programa)
            .args(std::env::args_os().skip(1))
            .env(variavel, "1")
            .exec();
        eprintln!("não consegui recomeçar: {falha}");
    }
}

#[cfg(not(target_os = "linux"))]
fn tentar_de_novo(_: &str) {
    let _ = proxima_tentativa;
}

const AJUDA: &str = if cfg!(target_os = "linux") {
    "Confira o driver de vídeo (OpenGL 2.0 ou mais novo) e as bibliotecas da \
     janela. No Arch:\nsudo pacman -S --needed mesa libx11 libxcursor libxi \
     libxkbcommon-x11\nNo Debian e no Ubuntu:\nsudo apt install libgl1 libegl1 \
     libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0"
} else {
    "O driver de vídeo precisa oferecer OpenGL 2.0 ou mais novo. Atualize o \
     driver da placa. Em máquina virtual ou acesso remoto, tente abrir direto \
     no computador."
};

/// Roda a janela até ela fechar. Se ela nem chegar a abrir, tenta as
/// alternativas do sistema e, no fim, diz o que falta em vez de sumir.
pub fn rodar(janela: impl FnOnce() -> eframe::Result) -> ExitCode {
    // Faltar uma biblioteca do teclado ou do X11 dá pânico, não erro.
    let erro = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(janela)) {
        Ok(Ok(())) => return ExitCode::SUCCESS,
        Ok(Err(e)) => e.to_string(),
        Err(panico) if ABRIU.load(Ordering::Relaxed) => std::panic::resume_unwind(panico),
        Err(panico) => panico
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panico.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "falha desconhecida".into()),
    };
    if !ABRIU.load(Ordering::Relaxed) {
        tentar_de_novo(&erro);
    }
    let texto = format!("O VertCraft não conseguiu abrir a janela.\n\n{AJUDA}\n\nDetalhe: {erro}");
    eprintln!("{texto}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("VertCraft")
        .set_description(texto)
        .show();
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tentativas_acabam_e_nao_se_repetem() {
        // Wayland com X11 do lado: X11, depois Mesa, depois desiste.
        assert_eq!(proxima_tentativa(true, true, false), Some("VERTCRAFT_X11"));
        assert_eq!(
            proxima_tentativa(false, true, false),
            Some("LIBGL_ALWAYS_SOFTWARE")
        );
        assert_eq!(proxima_tentativa(false, true, true), None);
        // Wayland puro.
        assert_eq!(
            proxima_tentativa(true, false, false),
            Some("LIBGL_ALWAYS_SOFTWARE")
        );
        assert_eq!(proxima_tentativa(true, false, true), None);
    }
}
