//! O backup dos ajustes (`otimizacao_backup.json`), no formato do original.
//!
//! O arquivo é um objeto JSON com o id do ajuste e o estado original que o "Desfazer" devolve. O
//! formato é o mesmo do Python v1.6.1, para um PC que já usou o app antigo continuar podendo
//! desfazer: `reg` são listas `[raiz, caminho, nome, existe, tipo, valor]`, `pc` e `todos_planos`
//! guardam os valores do plano de energia, `ps` o texto do PowerShell e assim por diante.
//!
//! A ordem das chaves é preservada (o `serde_json` é compilado com `preserve_order`), como no
//! `dict` do Python: a lista de aplicados e a reaplicação de energia seguem a ordem de aplicação.

use serde_json::{json, Map, Value as Json};

use dp_core::windows::registro::Raiz;

/// O backup inteiro, na ordem em que os ajustes foram aplicados.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Backup {
    entradas: Vec<(String, Entrada)>,
}

impl Backup {
    pub fn vazio() -> Self {
        Self::default()
    }

    pub fn get(&self, id: &str) -> Option<&Entrada> {
        self.entradas
            .iter()
            .find(|(chave, _)| chave == id)
            .map(|(_, entrada)| entrada)
    }

    pub fn contem(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// Põe (ou substitui) o original de um ajuste, mantendo a posição se ele já existia.
    pub fn inserir(&mut self, id: String, entrada: Entrada) {
        match self.entradas.iter_mut().find(|(chave, _)| *chave == id) {
            Some((_, atual)) => *atual = entrada,
            None => self.entradas.push((id, entrada)),
        }
    }

    pub fn remover(&mut self, id: &str) {
        self.entradas.retain(|(chave, _)| chave != id);
    }

    /// Os ids na ordem do arquivo (`aplicados` no original).
    pub fn ids(&self) -> Vec<String> {
        self.entradas.iter().map(|(id, _)| id.clone()).collect()
    }

    pub fn esta_vazio(&self) -> bool {
        self.entradas.is_empty()
    }

    /// Lê o JSON do backup. `Err` é um texto do formato (`json: …` ou `formato`), que o motor
    /// transforma na mensagem do original.
    pub fn de_json(texto: &str) -> Result<Self, BackupInvalido> {
        let texto = if texto.trim().is_empty() { "{}" } else { texto };
        let raiz: Json =
            serde_json::from_str(texto).map_err(|e| BackupInvalido::Json(e.to_string()))?;
        let Json::Object(objeto) = raiz else {
            return Err(BackupInvalido::Formato);
        };
        let mut backup = Backup::vazio();
        for (id, valor) in objeto {
            let Json::Object(campos) = valor else {
                return Err(BackupInvalido::Formato);
            };
            backup.entradas.push((id, Entrada::de_campos(&campos)));
        }
        Ok(backup)
    }

    /// O JSON do backup, como o `json.dumps(b, ensure_ascii=False, indent=1)` do original (a
    /// indentação é de dois espaços: o formato é equivalente e o Python lê este arquivo).
    pub fn para_json(&self) -> String {
        let mut objeto = Map::new();
        for (id, entrada) in &self.entradas {
            objeto.insert(id.clone(), entrada.para_json());
        }
        serde_json::to_string_pretty(&Json::Object(objeto)).expect("backup serializável")
    }
}

/// Por que o backup não pôde ser lido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupInvalido {
    /// O texto não é JSON.
    Json(String),
    /// É JSON, mas não é um objeto de objetos.
    Formato,
}

/// O original de um ajuste.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entrada {
    /// `reg`: `[raiz, caminho, nome, existe, tipo, valor]`.
    pub reg: Option<Vec<RegOriginal>>,
    /// `ps`: o texto lido antes de aplicar.
    pub ps: Option<String>,
    /// `plano`: o GUID do plano de energia ativo antes.
    pub plano: Option<String>,
    /// `bcd`: nome do valor → valor anterior (`None` = não existia).
    pub bcd: Option<Vec<(String, Option<String>)>>,
    /// `hiber`: estava ligada?
    pub hiber: Option<bool>,
    /// `todos_planos`: `[plano, sub, setting, ac, dc]` por plano existente.
    pub todos_planos: Option<Vec<EnergiaOriginal>>,
    /// `pc`: `[plano, sub, setting, ac, dc]`.
    pub pc: Option<EnergiaOriginal>,
    /// `recarregar_plano`: reativar o plano depois de restaurar (backup de versões antigas).
    pub recarregar_plano: Option<bool>,
}

/// Um valor do registro guardado no backup.
#[derive(Debug, Clone, PartialEq)]
pub struct RegOriginal {
    pub raiz: Raiz,
    pub caminho: String,
    pub nome: String,
    pub existe: bool,
    /// `None` quando o valor não existia.
    pub tipo: Option<String>,
    pub valor: Json,
}

/// Uma configuração de energia guardada no backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnergiaOriginal {
    pub plano: String,
    pub sub: String,
    pub setting: String,
    pub ac: i64,
    pub dc: i64,
}

impl Entrada {
    fn de_campos(campos: &Map<String, Json>) -> Self {
        let reg = campos.get("reg").and_then(Json::as_array).map(|lista| {
            lista
                .iter()
                .filter_map(|item| {
                    let itens = item.as_array()?;
                    if itens.len() < 6 {
                        return None;
                    }
                    Some(RegOriginal {
                        raiz: Raiz::por_nome(itens[0].as_str()?)?,
                        caminho: itens[1].as_str()?.to_string(),
                        nome: itens[2].as_str()?.to_string(),
                        existe: itens[3].as_bool().unwrap_or(false),
                        tipo: itens[4].as_str().map(str::to_string),
                        valor: itens[5].clone(),
                    })
                })
                .collect()
        });
        let bcd = campos.get("bcd").and_then(Json::as_object).map(|mapa| {
            mapa.iter()
                .map(|(nome, valor)| (nome.clone(), valor.as_str().map(str::to_string)))
                .collect()
        });
        let energia = |valor: &Json| -> Option<EnergiaOriginal> {
            let itens = valor.as_array()?;
            if itens.len() < 5 {
                return None;
            }
            Some(EnergiaOriginal {
                plano: itens[0].as_str().unwrap_or_default().to_string(),
                sub: itens[1].as_str()?.to_string(),
                setting: itens[2].as_str()?.to_string(),
                ac: itens[3].as_i64()?,
                dc: itens[4].as_i64()?,
            })
        };
        Entrada {
            reg,
            ps: campos.get("ps").and_then(Json::as_str).map(str::to_string),
            plano: campos
                .get("plano")
                .and_then(Json::as_str)
                .map(str::to_string),
            bcd,
            hiber: campos.get("hiber").and_then(Json::as_bool),
            todos_planos: campos
                .get("todos_planos")
                .and_then(Json::as_array)
                .map(|lista| lista.iter().filter_map(energia).collect()),
            pc: campos.get("pc").and_then(energia),
            recarregar_plano: campos.get("recarregar_plano").and_then(Json::as_bool),
        }
    }

    fn para_json(&self) -> Json {
        let mut campos = Map::new();
        if let Some(ps) = &self.ps {
            campos.insert("ps".to_string(), Json::String(ps.clone()));
        }
        if let Some(reg) = &self.reg {
            let lista: Vec<Json> = reg
                .iter()
                .map(|r| json!([r.raiz.nome(), r.caminho, r.nome, r.existe, r.tipo, r.valor]))
                .collect();
            campos.insert("reg".to_string(), Json::Array(lista));
        }
        if let Some(plano) = &self.plano {
            campos.insert("plano".to_string(), Json::String(plano.clone()));
        }
        if let Some(bcd) = &self.bcd {
            let mut mapa = Map::new();
            for (nome, valor) in bcd {
                mapa.insert(nome.clone(), valor.clone().map_or(Json::Null, Json::String));
            }
            campos.insert("bcd".to_string(), Json::Object(mapa));
        }
        if let Some(hiber) = self.hiber {
            campos.insert("hiber".to_string(), Json::Bool(hiber));
        }
        if let Some(lista) = &self.todos_planos {
            let itens: Vec<Json> = lista.iter().map(energia_json).collect();
            campos.insert("todos_planos".to_string(), Json::Array(itens));
        }
        if let Some(pc) = &self.pc {
            campos.insert("pc".to_string(), energia_json(pc));
        }
        if let Some(recarregar) = self.recarregar_plano {
            campos.insert("recarregar_plano".to_string(), Json::Bool(recarregar));
        }
        Json::Object(campos)
    }
}

fn energia_json(e: &EnergiaOriginal) -> Json {
    json!([e.plano, e.sub, e.setting, e.ac, e.dc])
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_backup_vai_e_volta_com_as_chaves_do_python() {
        let texto = r#"{
 "mmcss": {"reg": [["HKLM", "SOFTWARE\\X", "A", true, "DWORD", 20],
                   ["HKCU", "Software\\Y", "B", false, null, null]]},
 "memcomp": {"ps": "False", "reg": [["HKLM", "S\\M", "PagingFiles", true, "MULTI_SZ", ["C:\\pagefile.sys"]]]},
 "core_parking": {"pc": ["381b4222-f694-41f0-9685-ff5bb260df2e", "sub", "setting", 10, 5]},
 "hibernacao": {"hiber": true},
 "botoes_nada": {"todos_planos": [["g1", "SUB", "SET", 0, 0], ["g2", "SUB", "SET", 1, 2]]},
 "vbs": {"bcd": {"disabledynamictick": null, "useplatformclock": "yes"}}
}"#;
        let backup = Backup::de_json(texto).unwrap();
        assert_eq!(
            backup.ids(),
            [
                "mmcss",
                "memcomp",
                "core_parking",
                "hibernacao",
                "botoes_nada",
                "vbs"
            ]
        );
        let mmcss = backup.get("mmcss").unwrap();
        assert_eq!(mmcss.reg.as_ref().unwrap()[0].valor, json!(20));
        assert!(!mmcss.reg.as_ref().unwrap()[1].existe);
        assert_eq!(
            backup.get("memcomp").unwrap().reg.as_ref().unwrap()[0]
                .tipo
                .as_deref(),
            Some("MULTI_SZ")
        );
        assert_eq!(
            backup.get("core_parking").unwrap().pc.as_ref().unwrap().ac,
            10
        );
        assert_eq!(backup.get("hibernacao").unwrap().hiber, Some(true));
        assert_eq!(
            backup
                .get("botoes_nada")
                .unwrap()
                .todos_planos
                .as_ref()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            backup.get("vbs").unwrap().bcd.as_ref().unwrap()[1],
            ("useplatformclock".to_string(), Some("yes".to_string()))
        );
        // a ordem e o conteúdo voltam iguais
        let de_volta = Backup::de_json(&backup.para_json()).unwrap();
        assert_eq!(de_volta, backup);
    }

    #[test]
    fn texto_vazio_e_backup_vazio_e_o_que_nao_e_objeto_e_recusado() {
        assert!(Backup::de_json("").unwrap().esta_vazio());
        assert!(Backup::de_json("   ").unwrap().esta_vazio());
        assert_eq!(Backup::de_json("{}").unwrap(), Backup::vazio());
        assert_eq!(
            Backup::de_json("[1, 2]").unwrap_err(),
            BackupInvalido::Formato
        );
        assert!(matches!(
            Backup::de_json("{isso não é json"),
            Err(BackupInvalido::Json(_))
        ));
        assert_eq!(
            Backup::de_json(r#"{"x": 1}"#).unwrap_err(),
            BackupInvalido::Formato
        );
    }

    #[test]
    fn inserir_substitui_mantendo_a_posicao_e_remover_tira() {
        let mut b = Backup::vazio();
        b.inserir("a".into(), Entrada::default());
        b.inserir("b".into(), Entrada::default());
        b.inserir(
            "a".into(),
            Entrada {
                hiber: Some(true),
                ..Entrada::default()
            },
        );
        assert_eq!(b.ids(), ["a", "b"]);
        assert_eq!(b.get("a").unwrap().hiber, Some(true));
        b.remover("a");
        assert_eq!(b.ids(), ["b"]);
        assert!(!b.contem("a") && b.contem("b"));
    }
}
