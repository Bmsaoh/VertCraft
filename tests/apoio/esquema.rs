//! Confere as respostas da CLI e do MCP contra os esquemas publicados.

use serde_json::Value;
use std::path::Path;

/// Confere `valor` contra a parte do JSON Schema que os contratos usam.
/// Palavra desconhecida derruba o teste, para nada passar sem conferir.
pub fn conferir(raiz: &Value, esquema: &Value, valor: &Value) -> Result<(), String> {
    let erro = |m: String| Err(format!("{m} em {valor}"));
    for (palavra, regra) in esquema.as_object().expect("esquema é objeto") {
        match palavra.as_str() {
            "$schema" | "title" | "$defs" | "required" => {}
            "$ref" => {
                let caminho = regra.as_str().unwrap().trim_start_matches('#');
                conferir(raiz, raiz.pointer(caminho).expect("$ref existe"), valor)?;
            }
            "const" if regra != valor => return erro(format!("esperava {regra}")),
            "enum" if !regra.as_array().unwrap().contains(valor) => {
                return erro(format!("fora de {regra}"))
            }
            "const" | "enum" => {}
            "type" => {
                let ok = match regra.as_str().unwrap() {
                    "object" => valor.is_object(),
                    "array" => valor.is_array(),
                    "string" => valor.is_string(),
                    "boolean" => valor.is_boolean(),
                    "null" => valor.is_null(),
                    "number" => valor.is_number(),
                    "integer" => valor.is_u64() || valor.is_i64(),
                    outro => panic!("tipo {outro}"),
                };
                if !ok {
                    return erro(format!("não é {regra}"));
                }
            }
            "minimum" => {
                if valor.as_f64().is_some_and(|v| v < regra.as_f64().unwrap()) {
                    return erro(format!("menor que {regra}"));
                }
            }
            "maximum" => {
                if valor.as_f64().is_some_and(|v| v > regra.as_f64().unwrap()) {
                    return erro(format!("maior que {regra}"));
                }
            }
            "minLength" => {
                if valor.as_str().is_some_and(|s| s.is_empty()) {
                    return erro("texto vazio".into());
                }
            }
            "items" => {
                for v in valor.as_array().into_iter().flatten() {
                    conferir(raiz, regra, v)?;
                }
            }
            "properties" => {
                for (nome, sub) in regra.as_object().unwrap() {
                    if let Some(v) = valor.get(nome) {
                        conferir(raiz, sub, v)?;
                    }
                }
            }
            "additionalProperties" => {
                let conhecidas = esquema["properties"].as_object().unwrap();
                let sobra = valor
                    .as_object()
                    .and_then(|o| o.keys().find(|k| !conhecidas.contains_key(*k)));
                if let Some(k) = sobra {
                    return erro(format!("campo a mais: {k}"));
                }
            }
            "anyOf" | "oneOf" => {
                let tentativas: Vec<_> = regra
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| conferir(raiz, s, valor))
                    .collect();
                let certas = tentativas.iter().filter(|t| t.is_ok()).count();
                if certas == 0 || (palavra == "oneOf" && certas > 1) {
                    let motivos: Vec<_> = tentativas.into_iter().filter_map(Result::err).collect();
                    return erro(format!("{certas} opções servem: {motivos:#?}"));
                }
            }
            outra => panic!("o validador não conhece {outra}"),
        }
    }
    for nome in esquema["required"].as_array().into_iter().flatten() {
        if valor.is_object() && valor.get(nome.as_str().unwrap()).is_none() {
            return erro(format!("falta {nome}"));
        }
    }
    Ok(())
}

pub fn esquema(nome: &str) -> Value {
    let pasta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/automacao");
    serde_json::from_str(&std::fs::read_to_string(pasta.join(nome)).unwrap()).unwrap()
}
