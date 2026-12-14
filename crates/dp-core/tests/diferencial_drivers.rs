//! Vetores diferenciais gerados pelo `driverprecision.py` (Python 3.12.3, v1.6.1).
//!
//! O gerador ficou fora do repositório (o CI não aceita `.py` novo); a receita está no cabeçalho
//! do arquivo de vetores. Cada caso é a entrada e a saída do Python, e o teste exige a mesma
//! saída aqui: é a garantia de que o port não mudou nenhuma decisão dos drivers.
//!
//! Para regerar: importe `driverprecision.py`, chame as funções puras e `avaliar` nos mesmos
//! casos e grave o JSON em `tests/vetores/drivers.json`. O Python é a referência (D-18).

use dp_core::windows::drivers::*;
use serde_json::Value;

fn texto(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn esp_nome(e: Especificidade) -> &'static str {
    match e {
        Especificidade::Exato => "exato",
        Especificidade::Chip => "chip",
    }
}

fn valor_json<T: serde::Serialize>(v: T) -> Value {
    serde_json::to_value(v).expect("serializa")
}

#[test]
fn vetores_diferenciais_do_python() {
    let dados: Value =
        serde_json::from_str(include_str!("vetores/drivers.json")).expect("JSON de vetores");

    // ---- versões
    for caso in dados["versoes"].as_array().unwrap() {
        if let Some(v) = caso.get("v") {
            let v = texto(v);
            assert_eq!(
                vtuple(Some(v)),
                listas(caso["vtuple"].as_array().unwrap()),
                "vtuple {v}"
            );
            assert_eq!(
                nv_de_windows(Some(v)),
                texto(&caso["nv"]),
                "nv_de_windows {v}"
            );
            assert_eq!(
                limpa_ver(Some(v), None),
                texto(&caso["limpa_none"]),
                "limpa_ver {v}"
            );
            for par in caso["limpa"].as_array().into_iter().flatten() {
                let inst = texto(&par[0]);
                assert_eq!(
                    limpa_ver(Some(v), Some(inst)),
                    texto(&par[1]),
                    "limpa_ver {v} / {inst}"
                );
            }
        }
        if let Some(par) = caso.get("vcmp") {
            let a = par[0].as_str();
            let b = par[1].as_str();
            let esperado = par[2].as_i64().map(|x| x as i32);
            assert_eq!(vcmp(a, b), esperado, "vcmp {a:?} {b:?}");
        }
        if let Some(par) = caso.get("windows_de_nv") {
            let nv = texto(&par[0]);
            assert_eq!(
                windows_de_nv(nv, "32.0"),
                texto(&par[1]),
                "windows_de_nv {nv}"
            );
        }
    }

    // ---- especificidade e classes
    for caso in dados["especificidade"].as_array().unwrap() {
        let id = texto(&caso["id"]);
        assert_eq!(
            esp_nome(especificidade(id)),
            texto(&caso["esp"]),
            "especificidade {id}"
        );
    }
    for caso in dados["especificidade_pacote"].as_array().unwrap() {
        let id = texto(&caso["id"]);
        assert_eq!(
            esp_nome(especificidade_pacote(id)),
            texto(&caso["esp"]),
            "especificidade_pacote {id}"
        );
    }
    for caso in dados["classe"].as_array().unwrap() {
        let ids: Vec<String> = caso["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| texto(x).to_string())
            .collect();
        assert_eq!(
            classe_pelos_ids(&ids),
            texto(&caso["classe"]),
            "classe {ids:?}"
        );
    }

    // ---- fabricante do chip
    for caso in dados["fabricante_peca"].as_array().unwrap() {
        let d = Dispositivo {
            hwids: caso["hwids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| texto(x).to_string())
                .collect(),
            ..Dispositivo::default()
        };
        let esperado = caso["fabricante"].as_str();
        assert_eq!(
            fabricante_peca(&d).map(|p| p.nome),
            esperado,
            "fabricante_peca {:?}",
            d.hwids
        );
    }

    // ---- estabilidade
    for caso in dados["estavel"].as_array().unwrap() {
        let c: Candidato = serde_json::from_value(caso["cand"].clone()).expect("candidato");
        assert_eq!(
            estavel(&c),
            caso["estavel"].as_bool().unwrap(),
            "estavel {:?}",
            c.titulo
        );
    }

    // ---- fabricante do PC e links
    for caso in dados["fabricante"].as_array().unwrap() {
        let s: Sistema = serde_json::from_value(caso["sistema"].clone()).expect("sistema");
        assert_eq!(
            fabricante(&s),
            texto(&caso["chave"]),
            "fabricante {:?}",
            caso["sistema"]
        );
    }
    for caso in dados["links"].as_array().unwrap() {
        let s: Sistema = serde_json::from_value(caso["sistema"].clone()).expect("sistema");
        let esperado: Vec<(String, String)> = caso["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|par| (texto(&par[0]).to_string(), texto(&par[1]).to_string()))
            .collect();
        assert_eq!(links_oem(&s), esperado, "links {:?}", caso["sistema"]);
    }

    // ---- AMD e NVIDIA
    for caso in dados["amd_sku"].as_array().unwrap() {
        let d = Dispositivo {
            hwids: caso["hwids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| texto(x).to_string())
                .collect(),
            ..Dispositivo::default()
        };
        assert_eq!(amd_sku(&d), texto(&caso["sku"]));
    }
    for caso in dados["nv_norm"].as_array().unwrap() {
        assert_eq!(nv_norm(texto(&caso["nome"])), texto(&caso["norm"]));
    }
    let series: Vec<(String, String)> = dados["nv_series"]
        .as_array()
        .unwrap()
        .iter()
        .map(|par| (texto(&par[0]).to_string(), texto(&par[1]).to_string()))
        .collect();
    let produtos = &dados["nv_produtos"];
    for caso in dados["nv_produto"].as_array().unwrap() {
        let nome = texto(&caso["nome"]);
        let notebook = caso["notebook"].as_bool().unwrap();
        let esperado = caso["esperado"].as_array().map(|v| {
            (
                texto(&v[0]).to_string(),
                texto(&v[1]).to_string(),
                texto(&v[2]).to_string(),
            )
        });
        let obtido = nv_produto(nome, notebook, &series, |psid| {
            produtos
                .get(psid)
                .and_then(Value::as_array)
                .map(|lista| {
                    lista
                        .iter()
                        .map(|par| (texto(&par[0]).to_string(), texto(&par[1]).to_string()))
                        .collect()
                })
                .unwrap_or_default()
        });
        assert_eq!(obtido, esperado, "nv_produto {nome} notebook={notebook}");
    }

    // ---- avaliar
    for (i, caso) in dados["avaliar"].as_array().unwrap().iter().enumerate() {
        let mut d: Dispositivo = serde_json::from_value(caso["dev"].clone())
            .unwrap_or_else(|e| panic!("caso {i} inválido: {e}"));
        avaliar(&mut d);
        let saida = &caso["saida"];

        assert_eq!(
            texto(&valor_json(d.status)),
            texto(&saida["status"]),
            "caso {i} status"
        );
        assert_eq!(d.motivo, texto(&saida["motivo"]), "caso {i} motivo");
        let melhor = saida["melhor"].as_u64().map(|x| x as usize);
        assert_eq!(d.melhor, melhor, "caso {i} melhor");
        let alternativas: Vec<usize> = saida["alternativas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as usize)
            .collect();
        assert_eq!(d.alternativas, alternativas, "caso {i} alternativas");
        assert_eq!(
            d.instaveis,
            saida["instaveis"].as_u64().unwrap() as usize,
            "caso {i} instaveis"
        );
        assert_eq!(
            d.fabricante_peca,
            texto(&saida["fabricante_peca"]),
            "caso {i} fabricante_peca"
        );
        assert_eq!(
            d.peca_fora_do_catalogo,
            saida["peca_fora_do_catalogo"].as_bool().unwrap(),
            "caso {i} peca_fora_do_catalogo"
        );
        assert_eq!(
            d.alt_nova,
            saida["alt_nova"].as_u64().map(|x| x as usize),
            "caso {i} alt_nova"
        );

        let cands = saida["cands"].as_array().unwrap();
        assert_eq!(
            d.candidatos.len(),
            cands.len(),
            "caso {i} número de candidatos"
        );
        for (j, esperado) in cands.iter().enumerate() {
            let c = &d.candidatos[j];
            assert_eq!(
                texto(&valor_json(c.origem)),
                texto(&esperado["source"]),
                "caso {i} cand {j} source"
            );
            assert_eq!(
                c.versao.as_deref(),
                esperado["version"].as_str(),
                "caso {i} cand {j} version"
            );
            assert_eq!(
                texto(&valor_json(c.nivel)),
                texto(&esperado["level"]),
                "caso {i} cand {j} level"
            );
            assert_eq!(
                c.confianca,
                esperado["confianca"].as_u64().map(|x| x as u8),
                "caso {i} cand {j} confianca"
            );
            assert_eq!(
                c.voltar_versao,
                esperado["voltar_versao"].as_bool().unwrap(),
                "caso {i} cand {j} voltar_versao"
            );
            assert_eq!(
                texto(&valor_json(c.tipo)),
                texto(&esperado["kind"]),
                "caso {i} cand {j} kind"
            );
        }
    }
}

fn listas(v: &[Value]) -> Vec<i64> {
    v.iter().map(|x| x.as_i64().unwrap()).collect()
}
