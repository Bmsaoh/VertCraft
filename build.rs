//! Embute o ícone oficial (V solto mint e roxo, assets/vertcraft.ico)
//! no executável Windows: Explorer, atalhos e barra de tarefas leem o
//! recurso ICON do próprio .exe. Pelo MSVC usa o rc.exe do SDK do
//! Windows; pelo GNU, o windres. Sem nenhum dos dois, avisa e segue:
//! o build nunca quebra por causa do ícone.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/vertcraft.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let alvo = std::env::var("TARGET").unwrap_or_default();
    if !alvo.contains("windows") {
        return;
    }
    let raiz = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = raiz.join("assets/vertcraft.ico");
    let saida = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc = saida.join("vertcraft.rc");
    let caminho = ico.display().to_string().replace('\\', "/");
    if std::fs::write(&rc, format!("1 ICON \"{caminho}\"\n")).is_err() {
        println!("cargo:warning=não consegui gerar o .rc do ícone");
        return;
    }
    if alvo.contains("msvc") {
        let recurso = saida.join("vertcraft.res");
        for compilador in compiladores_do_sdk() {
            let ok = Command::new(compilador)
                .arg("/nologo")
                .arg("/fo")
                .arg(&recurso)
                .arg(&rc)
                .stdout(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if ok && recurso.is_file() {
                println!("cargo:rustc-link-arg-bins={}", recurso.display());
                return;
            }
        }
        println!("cargo:warning=rc.exe não encontrado; executável Windows sem ícone embutido");
        return;
    }
    let objeto = saida.join("vertcraft-icon.o");
    let candidatos = [
        std::env::var("WINDRES").unwrap_or_default(),
        "x86_64-w64-mingw32-windres".into(),
        "llvm-windres".into(),
        "llvm-windres-23".into(),
        "windres".into(),
    ];
    for candidato in candidatos.iter().filter(|c| !c.is_empty()) {
        let ok = Command::new(candidato)
            .arg(&rc)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&objeto)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && objeto.is_file() {
            println!("cargo:rustc-link-arg={}", objeto.display());
            return;
        }
    }
    println!("cargo:warning=windres não encontrado; executável Windows sem ícone embutido");
}

/// `RC` do ambiente, depois os rc.exe do SDK (o mais novo primeiro) e,
/// por último, o que estiver no PATH.
fn compiladores_do_sdk() -> Vec<PathBuf> {
    let mut lista: Vec<PathBuf> = std::env::var_os("RC")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    for raiz in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(raiz) = std::env::var_os(raiz) else {
            continue;
        };
        let bin = PathBuf::from(raiz).join("Windows Kits/10/bin");
        let mut versoes: Vec<PathBuf> = std::fs::read_dir(bin)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("x64/rc.exe"))
            .filter(|p| p.is_file())
            .collect();
        versoes.sort();
        lista.extend(versoes.into_iter().rev());
    }
    lista.push("rc.exe".into());
    lista
}
