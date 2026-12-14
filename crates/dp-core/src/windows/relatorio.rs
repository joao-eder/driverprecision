//! O estado do scan, o resumo do console e o relatório HTML — tudo texto puro.
//!
//! É o `scan()` do Python na parte que não fala com o sistema: junta o inventário e as fontes,
//! ordena, conta, monta as linhas do resumo e o HTML. Quem lê a máquina é o `dp-platform`
//! (`windows/scan.rs`), que preenche este [`Estado`].

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::Erro;

use super::drivers::{nv_de_windows, vcmp, Candidato, Dispositivo, Origem, Status, Tipo};
use super::inventario::Computador;

/// A data/hora local no formato que o Python usa (`datetime.now()`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DataHora {
    pub ano: i32,
    pub mes: u32,
    pub dia: u32,
    pub hora: u32,
    pub minuto: u32,
    pub segundo: u32,
}

impl DataHora {
    /// `datetime.now().isoformat(timespec="seconds")`.
    pub fn iso(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.ano, self.mes, self.dia, self.hora, self.minuto, self.segundo
        )
    }

    /// O sufixo do relatório (`%Y%m%d_%H%M`).
    pub fn nome(&self) -> String {
        format!(
            "{:04}{:02}{:02}_{:02}{:02}",
            self.ano, self.mes, self.dia, self.hora, self.minuto
        )
    }

    /// A data/hora a partir dos segundos desde 1970 em UTC (só para os testes e para os sistemas
    /// sem relógio local; no Windows o scan usa a hora local de verdade).
    pub fn de_epoch(segundos: f64) -> Self {
        let mut segundos = segundos as i64;
        let dias = segundos.div_euclid(86_400);
        segundos = segundos.rem_euclid(86_400);
        let (ano, mes, dia) = civil_de_dias(dias);
        DataHora {
            ano,
            mes,
            dia,
            hora: (segundos / 3600) as u32,
            minuto: (segundos % 3600 / 60) as u32,
            segundo: (segundos % 60) as u32,
        }
    }
}

/// Dias desde 1970-01-01 para a data civil (algoritmo de Howard Hinnant).
fn civil_de_dias(dias: i64) -> (i32, u32, u32) {
    let z = dias + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = if m <= 2 { y + 1 } else { y };
    (ano as i32, m as u32, d as u32)
}

/// Uma fonte consultada: o nome e o resultado que ela devolveu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fonte {
    pub nome: String,
    pub resultado: String,
}

/// Serializa `fontes` como o objeto `{"OEM": "..."}` do Python (na ordem da coleta).
fn serializa_fontes<S>(fontes: &[Fonte], s: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    use serde::ser::SerializeMap;
    let mut mapa = s.serialize_map(Some(fontes.len()))?;
    for f in fontes {
        mapa.serialize_entry(&f.nome, &f.resultado)?;
    }
    mapa.end()
}

/// Lê o objeto do Python e também a lista do primeiro formato do port.
fn le_fontes<'de, D>(d: D) -> Result<Vec<Fonte>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Forma {
        Mapa(BTreeMap<String, String>),
        Lista(Vec<Fonte>),
    }
    Ok(match Forma::deserialize(d)? {
        Forma::Mapa(m) => m
            .into_iter()
            .map(|(nome, resultado)| Fonte { nome, resultado })
            .collect(),
        Forma::Lista(l) => l,
    })
}

/// O `estado` que o `scan` grava no `ultimo_scan.json` e usa no relatório.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Estado {
    pub gerado: String,
    pub versao: String,
    #[serde(rename = "system")]
    pub computador: Computador,
    #[serde(serialize_with = "serializa_fontes", deserialize_with = "le_fontes")]
    pub fontes: Vec<Fonte>,
    pub devices: Vec<Dispositivo>,
    /// BIOS, firmware e pacotes do modelo que não casam Hardware ID.
    pub sistema: Vec<Candidato>,
    /// Os links de suporte do fabricante.
    pub links: Vec<(String, String)>,
    pub duracao_s: f64,
    pub relatorio: String,
}

impl Estado {
    /// A ordem de exibição de um status (`ORDEM` do Python).
    pub fn ordem(status: Status) -> u8 {
        match status {
            Status::SemDriver => 0,
            Status::Instalar => 1,
            Status::Substituir => 2,
            Status::Atualizar => 3,
            Status::Generico => 4,
            Status::Verificar => 5,
            Status::Ok => 6,
        }
    }

    /// As contagens por status, na ordem de exibição.
    pub fn contagem(&self) -> Vec<(Status, usize)> {
        let mut cont: BTreeMap<Status, usize> = BTreeMap::new();
        for d in &self.devices {
            *cont.entry(d.status).or_insert(0) += 1;
        }
        cont.into_iter().collect()
    }

    /// O nome do relatório (`relatorio_<computador>_<data>.html`).
    pub fn nome_do_relatorio(&self, agora: DataHora) -> String {
        let computador = if self.computador.computer.is_empty() {
            "pc"
        } else {
            self.computador.computer.as_str()
        };
        format!("relatorio_{computador}_{}.html", agora.nome())
    }
}

/// O resumo que o `scan` imprime no console, linha a linha (sem o log).
pub fn resumo_console(e: &Estado) -> Vec<String> {
    let mut linhas = Vec::new();
    let cont: Vec<String> = e
        .contagem()
        .into_iter()
        .map(|(st, n)| format!("{}: {n}", st.texto()))
        .collect();
    linhas.push(format!("Resumo: {}", cont.join(" | ")));
    for d in &e.devices {
        if matches!(
            d.status,
            Status::SemDriver
                | Status::Instalar
                | Status::Substituir
                | Status::Atualizar
                | Status::Generico
        ) {
            let b = d.melhor.and_then(|i| d.candidatos.get(i));
            let ver = d.versao.as_deref().unwrap_or("-");
            let nova = b
                .and_then(|c| c.versao.clone().or_else(|| c.versao_pacote.clone()))
                .unwrap_or_else(|| "-".to_string());
            let cid = b.map(|c| c.cid.as_str()).unwrap_or("");
            linhas.push(format!(
                "  [{:<10}] {:<55} {:>16} -> {:<16} {}",
                d.status.texto(),
                corta(&d.nome, 55),
                ver,
                nova,
                cid
            ));
        }
    }
    for s in &e.sistema {
        if s.status.as_deref() == Some("ATUALIZAR") {
            let versao = s
                .versao
                .clone()
                .or_else(|| s.versao_pacote.clone())
                .unwrap_or_default();
            linhas.push(format!(
                "  [FIRMWARE  ] {:<55} -> {}  {}",
                corta(&s.titulo, 55),
                versao,
                s.cid
            ));
        }
    }
    linhas
}

/// O `s[:n]` do Python (corta por caracteres, não por bytes).
fn corta(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// `float` formatado como o `str` do Python (2.0 continua "2.0").
fn numero_python(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

/// `html.escape(s, quote=True)`.
fn esc(s: &str) -> String {
    let mut saida = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => saida.push_str("&amp;"),
            '<' => saida.push_str("&lt;"),
            '>' => saida.push_str("&gt;"),
            '"' => saida.push_str("&quot;"),
            '\'' => saida.push_str("&#x27;"),
            outro => saida.push(outro),
        }
    }
    saida
}

/// O `_e` do Python: `None` vira vazio, o resto vira texto escapado.
fn esc_op<T: std::fmt::Display>(v: Option<T>) -> String {
    match v {
        Some(v) => esc(&v.to_string()),
        None => String::new(),
    }
}

fn e_str(v: &str) -> String {
    esc(v)
}

/// `relatorio_html`: o mesmo HTML do Python, com o estado já pronto.
pub fn relatorio_html(e: &Estado) -> String {
    let s = &e.computador;
    let cards: String = e
        .contagem()
        .into_iter()
        .map(|(st, n)| {
            format!(
                "<div class=\"card st-{}\"><b>{n}</b><span>{}</span></div>",
                e_str(&st.texto().replace(' ', "")),
                e_str(st.texto())
            )
        })
        .collect();
    let fontes: String = e
        .fontes
        .iter()
        .map(|f| {
            format!(
                "<li><b>{}</b>: {}</li>",
                e_str(&f.nome),
                e_str(&f.resultado)
            )
        })
        .collect();
    let links: String = e
        .links
        .iter()
        .map(|(t, u)| {
            format!(
                "<li><a href=\"{}\" target=\"_blank\" rel=\"noopener\">{}</a></li>",
                e_str(u),
                e_str(t)
            )
        })
        .collect();

    let linhas: String = e.devices.iter().map(linha_dispositivo).collect();
    let sist: String = e
        .sistema
        .iter()
        .map(|x| {
            let status = x.status.as_deref().unwrap_or("");
            let versao = x
                .versao
                .clone()
                .or_else(|| x.versao_pacote.clone())
                .unwrap_or_default();
            let url = x.url.as_deref().unwrap_or("");
            let notas = match x.readme.as_deref() {
                Some(r) if !r.is_empty() => format!(
                    " · <a href=\"{}\" target=_blank rel=noopener>notas</a>",
                    e_str(r)
                ),
                _ => String::new(),
            };
            format!(
                "<tr><td><span class=\"pill st-{}\">{}</span></td><td>{}<br>\
                 <span class=\"mut\">{}</span></td><td>{}<br>\
                 <span class=\"mut\">{}</span></td><td><a href=\"{}\" target=\"_blank\" rel=\"noopener\">pacote</a>{}\
                 <br><code>{}</code></td><td class=\"mut\">{}</td></tr>",
                e_str(status),
                e_str(status),
                e_str(&x.titulo),
                esc_op(x.categoria.as_ref()),
                e_str(&versao),
                esc_op(x.data.as_ref()),
                e_str(url),
                notas,
                e_str(&x.cid),
                esc_op(x.note.as_ref())
            )
        })
        .collect();

    let versao = e_str(&e.versao);
    let gerado = e_str(&e.gerado);
    let duracao = numero_python(e.duracao_s);
    format!(
        r#"<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Drivers - {computer}</title>
<style>
:root{{--bg:#f6f7f9;--fg:#1b1f24;--mut:#667085;--card:#fff;--line:#e3e6ea;--acc:#2457d6;
--red:#c62828;--ora:#d9730d;--yel:#a67c00;--grn:#2e7d32;--blu:#2457d6;--gry:#667085}}
@media (prefers-color-scheme:dark){{:root{{--bg:#121417;--fg:#e7e9ec;--mut:#98a2b3;--card:#1b1e22;--line:#2b3036;
--acc:#7aa2ff;--red:#ef6b6b;--ora:#f2994a;--yel:#e2c044;--grn:#5cc971;--blu:#7aa2ff;--gry:#98a2b3}}}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--fg);font:14px/1.45 "Segoe UI",system-ui,sans-serif}}
main{{max-width:1400px;margin:0 auto;padding:20px 16px}}h1{{font-size:22px;margin:0 0 4px}}h2{{font-size:16px;margin:28px 0 8px}}
.mut{{color:var(--mut);font-size:12px}}code{{font:11px Consolas,monospace;word-break:break-all}}a{{color:var(--acc)}}
.grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:12px}}
.box{{background:var(--card);border:1px solid var(--line);border-radius:8px;padding:12px 14px}}
.box ul{{margin:4px 0;padding-left:18px}}.cards{{display:flex;flex-wrap:wrap;gap:8px;margin:14px 0}}
.card{{background:var(--card);border:1px solid var(--line);border-left:4px solid var(--gry);border-radius:8px;padding:8px 14px;cursor:pointer;min-width:110px}}
.card b{{display:block;font-size:22px}}.card span{{font-size:12px;color:var(--mut)}}
.tw{{overflow-x:auto;background:var(--card);border:1px solid var(--line);border-radius:8px}}
table{{border-collapse:collapse;width:100%;min-width:900px}}th,td{{text-align:left;vertical-align:top;padding:8px 10px;border-bottom:1px solid var(--line)}}
th{{font-size:12px;color:var(--mut);font-weight:600}}.pill{{display:inline-block;font-size:11px;font-weight:700;padding:2px 8px;border-radius:10px;border:1px solid currentColor;white-space:nowrap}}
.st-SEMDRIVER{{color:var(--red);border-left-color:var(--red)}}.st-INSTALAR{{color:var(--red);border-left-color:var(--red)}}
.st-SUBSTITUIR{{color:var(--ora);border-left-color:var(--ora)}}.st-ATUALIZAR{{color:var(--blu);border-left-color:var(--blu)}}
.st-GENÉRICO{{color:var(--yel);border-left-color:var(--yel)}}.st-VERIFICAR{{color:var(--yel);border-left-color:var(--yel)}}
.st-OK{{color:var(--grn);border-left-color:var(--grn)}}tr.row{{color:var(--fg)}}
.src{{font-size:11px;font-weight:600;padding:1px 6px;border-radius:4px;background:var(--bg);border:1px solid var(--line)}}
.best{{margin-bottom:4px}}.alt{{border-top:1px dashed var(--line);padding-top:4px;margin-top:4px;font-size:12px}}
.warn{{font-size:12px;color:var(--ora);margin-top:4px}}details summary{{cursor:pointer;font-size:12px;color:var(--mut)}}
.flt{{margin:8px 0}}.flt label{{margin-right:12px;font-size:13px}}
</style></head><body><main>
<h1>Relatório de drivers — {mfr} {model}</h1>
<div class="mut">Gerado em {gerado} · DriverPrecision {versao} · {duracao} s</div>
<div class="grid" style="margin-top:14px">
<div class="box"><b>Sistema</b><ul><li>Fabricante/Modelo: {mfr} {model}</li>
<li>SKU: {sku} · Família: {family} {version}</li>
<li>Placa-mãe: {bbmfr} {bbproduct}</li><li>BIOS: {bios}</li>
<li>{os} {display} · build {build}.{ubr} · {arch}</li></ul></div>
<div class="box"><b>Fontes consultadas</b><ul>{fontes}</ul></div>
<div class="box"><b>Suporte do fabricante</b><ul>{links}</ul>
<div class="mut">Regras: 1) driver do fabricante DA PEÇA — o do fabricante do PC só quando o catálogo dele lista
esta peça exata (placa trocada usa o driver de quem a fabricou); 2) só versões estáveis (beta/preview/insider
descartados); 3) entre os válidos, a versão estável mais nova.</div></div>
</div>
<div class="cards">{cards}</div>
<div class="flt"><label><input type="checkbox" id="soAcao" checked> mostrar só o que exige ação</label></div>
<h2>Dispositivos</h2>
<div class="tw"><table><thead><tr><th>Status</th><th>Dispositivo</th><th>Instalado</th><th>Driver correto encontrado</th><th>Motivo</th></tr></thead>
<tbody id="tb">{linhas}</tbody></table></div>
<h2>BIOS, firmware e pacotes do modelo sem Hardware ID</h2>
<div class="tw"><table><thead><tr><th>Status</th><th>Pacote</th><th>Versão</th><th>Download</th><th>Obs.</th></tr></thead>
<tbody>{sist}</tbody></table></div>
<p class="mut">Baixar e validar: <code>driverprecision baixar &lt;ID&gt;</code> · Instalar: <code>driverprecision instalar &lt;ID&gt;</code> (admin).</p>
</main><script>
const cb=document.getElementById('soAcao');
function f(){{document.querySelectorAll('#tb tr').forEach(r=>{{r.style.display=(cb.checked&&r.dataset.st==='OK')?'none':''}})}}
cb.addEventListener('change',f);f();
document.querySelectorAll('.card').forEach(c=>c.addEventListener('click',()=>{{const st=c.querySelector('span').textContent;
cb.checked=false;document.querySelectorAll('#tb tr').forEach(r=>{{r.style.display=r.dataset.st===st?'':'none'}})}}));
</script></body></html>"#,
        computer = e_str(s.computer.as_str()),
        mfr = e_str(s.mfr.as_str()),
        model = e_str(s.model.as_str()),
        sku = e_str(s.sku.as_str()),
        family = e_str(s.family.as_str()),
        version = e_str(s.version.as_str()),
        bbmfr = e_str(s.bbmfr.as_str()),
        bbproduct = e_str(s.bbproduct.as_str()),
        bios = e_str(s.bios.as_str()),
        os = e_str(s.os.as_str()),
        display = e_str(s.display.as_str()),
        build = esc_op(Some(s.build)),
        ubr = esc_op(s.ubr),
        arch = e_str(s.arch.as_str()),
        gerado = gerado,
        versao = versao,
        duracao = duracao,
        fontes = fontes,
        links = if links.is_empty() {
            "<li class=\"mut\">—</li>".to_string()
        } else {
            links
        },
        cards = cards,
        linhas = linhas,
        sist = if sist.is_empty() {
            "<tr><td colspan=5 class=\"mut\">Nenhum.</td></tr>".to_string()
        } else {
            sist
        }
    )
}

fn cand_html(c: &Candidato, principal: bool) -> String {
    let classe = if principal { "best" } else { "alt" };
    let nivel = match c.nivel {
        super::drivers::Nivel::Exato => "HWID exato".to_string(),
        super::drivers::Nivel::Modelo => "modelo".to_string(),
        super::drivers::Nivel::Chip => "só chip".to_string(),
        super::drivers::Nivel::Fabricante => "fabricante".to_string(),
    };
    let link = match c.url.as_deref() {
        Some(u) if !u.is_empty() => format!(
            " <a href=\"{}\" target=\"_blank\" rel=\"noopener\">abrir</a>",
            e_str(u)
        ),
        _ => String::new(),
    };
    let prov = match c.provedor.as_deref() {
        Some(p) if !p.is_empty() && c.origem != Origem::Oem => {
            format!(" · driver de {}", e_str(p))
        }
        _ => String::new(),
    };
    let versao = c
        .versao
        .clone()
        .or_else(|| c.versao_pacote.clone())
        .unwrap_or_else(|| "?".to_string());
    format!(
        "<div class=\"{classe}\"><span class=\"src src-{src}\">{fonte}{prov}</span> \
         <b>{versao}</b> <span class=\"mut\">{data} · {nivel}</span><br>{titulo}{link}<br><code>{cid}</code></div>",
        classe = classe,
        src = e_str(c.origem.texto()),
        fonte = e_str(c.nome_fonte.as_str()),
        prov = prov,
        versao = e_str(&versao),
        data = esc_op(c.data.as_ref()),
        nivel = nivel,
        titulo = e_str(c.titulo.as_str()),
        link = link,
        cid = e_str(c.cid.as_str())
    )
}

fn linha_dispositivo(d: &Dispositivo) -> String {
    let alts: String = d
        .alternativas
        .iter()
        .filter_map(|&i| d.candidatos.get(i))
        .take(4)
        .map(|c| cand_html(c, false))
        .collect();
    let mut extra = String::new();
    if d.peca_fora_do_catalogo {
        let _ = write!(
            extra,
            "<div class=\"warn\">Peça não consta no catálogo do fabricante do PC (trocada ou opcional): \
             vale o driver do fabricante da peça ({}).</div>",
            e_str(&d.fabricante_peca)
        );
    }
    if d.instaveis > 0 {
        let _ = write!(
            extra,
            "<div class=\"mut\">{} versão(ões) beta/preview descartada(s).</div>",
            d.instaveis
        );
    }
    if let Some(i) = d.alt_nova {
        if let Some(c) = d.candidatos.get(i) {
            extra = format!(
                "<div class=\"warn\">Há versão mais nova fora do OEM ({}), não validada pelo fabricante do PC.</div>",
                esc_op(c.versao.as_ref())
            );
        }
    }
    let melhor = d
        .melhor
        .and_then(|i| d.candidatos.get(i))
        .map(|c| cand_html(c, true))
        .unwrap_or_else(|| "<span class=\"mut\">—</span>".to_string());
    let hwids: String = d
        .hwids
        .iter()
        .take(6)
        .map(|h| e_str(h))
        .collect::<Vec<_>>()
        .join("<br>");
    let peca = if d.fabricante_peca.is_empty() {
        String::new()
    } else {
        format!(" · peça: {}", e_str(&d.fabricante_peca))
    };
    let inbox = if d.inbox { " (inbox)" } else { "" };
    let detalhes = if alts.is_empty() {
        String::new()
    } else {
        format!(
            "<details><summary>{} outras fontes</summary>{alts}</details>",
            d.alternativas.len()
        )
    };
    format!(
        "<tr class=\"row st-{stkey}\" data-st=\"{st}\">\
         <td><span class=\"pill st-{stkey}\">{st}</span></td>\
         <td><b>{nome}</b><br><span class=\"mut\">{cls} · {mfr}{peca}</span>\
         <details><summary>Hardware IDs</summary><code>{hwids}</code></details></td>\
         <td>{ver}<br><span class=\"mut\">{data} · {prov}<br>{inf}{inbox}</span></td>\
         <td>{melhor}{extra}{detalhes}</td>\
         <td class=\"mut\">{motivo}</td></tr>",
        stkey = e_str(&d.status.texto().replace(' ', "")),
        st = e_str(d.status.texto()),
        nome = e_str(&d.nome),
        cls = e_str(&d.classe),
        mfr = e_str(&d.fabricante),
        peca = peca,
        hwids = hwids,
        ver = d
            .versao
            .as_deref()
            .map(e_str)
            .unwrap_or_else(|| "—".to_string()),
        data = esc_op(d.data.as_ref()),
        prov = esc_op(d.provedor.as_ref()),
        inf = esc_op(d.inf.as_ref()),
        inbox = inbox,
        melhor = melhor,
        extra = extra,
        detalhes = detalhes,
        motivo = e_str(&d.motivo)
    )
}

/// `recomendados`: o que o modo automático instala (driver confiável e versão comprovadamente
/// melhor). Devolve os índices (dispositivo, candidato) e marca o `alvo_id`.
pub fn recomendados(devs: &mut [Dispositivo]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (di, d) in devs.iter_mut().enumerate() {
        let Some(bi) = d.melhor else {
            continue;
        };
        let elegivel = match d.candidatos.get(bi) {
            Some(b) => b.tipo != Tipo::Firmware && b.manual.is_none(),
            None => false,
        };
        if !elegivel {
            continue;
        }
        if !matches!(
            d.status,
            Status::Instalar | Status::Substituir | Status::Atualizar
        ) {
            continue;
        }
        d.candidatos[bi].alvo_id = Some(d.id.clone());
        out.push((di, bi));
    }
    // Um pacote pode atender vários dispositivos: instala uma vez só.
    let mut vistos = std::collections::HashSet::new();
    out.retain(|&(di, bi)| vistos.insert(devs[di].candidatos[bi].cid.clone()));
    out
}

/// Um aviso de driver novo que só o site do fabricante entrega.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aviso {
    pub peca: String,
    pub versao: Option<String>,
    pub fabricante: Option<String>,
    pub pagina: String,
}

/// `avisos_site_fabricante`.
pub fn avisos_site_fabricante(devs: &[Dispositivo]) -> Vec<Aviso> {
    let mut out = Vec::new();
    for d in devs {
        if d.status != Status::Atualizar {
            continue;
        }
        let Some(b) = d.melhor.and_then(|i| d.candidatos.get(i)) else {
            continue;
        };
        let Some(pagina) = b.pagina.clone() else {
            continue;
        };
        out.push(Aviso {
            peca: d.nome.clone(),
            versao: b.amd_version.clone().or_else(|| b.versao.clone()),
            fabricante: b.provedor.clone(),
            pagina,
        });
    }
    out
}

/// `versao_instalada` para as fontes NVIDIA (o Windows mostra a versão com outros números).
pub fn versao_para_conferir(c: &Candidato, agora: &str) -> (bool, String) {
    let f = |v: &str| {
        if c.origem == Origem::Nvidia {
            nv_de_windows(Some(v))
        } else {
            v.to_string()
        }
    };
    let alvo = c.versao.clone().unwrap_or_default();
    (vcmp(Some(&f(agora)), Some(&f(&alvo))) == Some(0), alvo)
}

/// `achar_cands`: os candidatos do último scan pelos IDs (sem diferenciar caixa).
pub fn achar_cands(e: &Estado, ids: &[String]) -> Result<Vec<Candidato>, Erro> {
    let mut todos: Vec<Candidato> = Vec::new();
    for d in &e.devices {
        todos.extend(d.candidatos.iter().cloned());
    }
    todos.extend(e.sistema.iter().cloned());
    let mut out = Vec::new();
    for i in ids {
        let alvo = i.to_uppercase();
        let c = todos.iter().find(|c| c.cid.to_uppercase() == alvo);
        match c {
            Some(c) => out.push(c.clone()),
            None => return Err(Erro::novo(format!("ID não encontrado no último scan: {i}"))),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::drivers::{Nivel, Status};

    fn dev(nome: &str, status: Status) -> Dispositivo {
        Dispositivo {
            nome: nome.to_string(),
            status,
            ..Dispositivo::default()
        }
    }

    #[test]
    fn data_hora_como_o_python() {
        let d = DataHora::de_epoch(0.0);
        assert_eq!(d.iso(), "1970-01-01T00:00:00");
        assert_eq!(d.nome(), "19700101_0000");
        let d = DataHora::de_epoch(1_700_000_000.0);
        assert_eq!(d.iso(), "2023-11-14T22:13:20");
    }

    #[test]
    fn contagem_e_resumo_na_ordem_do_python() {
        let e = Estado {
            devices: vec![
                dev("A", Status::Ok),
                dev("B", Status::Atualizar),
                dev("C", Status::Ok),
            ],
            ..Estado::default()
        };
        let cont = e.contagem();
        assert_eq!(cont[0], (Status::Atualizar, 1));
        assert_eq!(cont[1], (Status::Ok, 2));
        let resumo = resumo_console(&e);
        assert!(resumo[0].starts_with("Resumo: ATUALIZAR: 1 | OK: 2"));
        assert!(resumo.iter().any(|l| l.contains("[ATUALIZAR ]")));
    }

    #[test]
    fn recomendados_so_o_que_e_seguro_e_sem_repetir() {
        let mut a = dev("a", Status::Atualizar);
        a.candidatos = vec![Candidato {
            cid: "X".into(),
            versao: Some("2".into()),
            ..Candidato::default()
        }];
        a.melhor = Some(0);
        a.id = "a".into();
        let mut b = dev("b", Status::Atualizar);
        b.candidatos = vec![Candidato {
            cid: "X".into(),
            versao: Some("2".into()),
            ..Candidato::default()
        }];
        b.melhor = Some(0);
        b.id = "b".into();
        let mut fw = dev("fw", Status::Atualizar);
        fw.candidatos = vec![Candidato {
            cid: "F".into(),
            tipo: Tipo::Firmware,
            ..Candidato::default()
        }];
        fw.melhor = Some(0);
        let mut devs = vec![a, b, fw];
        let rec = recomendados(&mut devs);
        assert_eq!(rec, vec![(0, 0)]);
        assert_eq!(devs[0].candidatos[0].alvo_id.as_deref(), Some("a"));
    }

    #[test]
    fn html_escapa_e_troca_none_por_vazio() {
        assert_eq!(esc("<a & 'b'>"), "&lt;a &amp; &#x27;b&#x27;&gt;");
        let mut d = dev("Placa <x>", Status::Ok);
        d.classe = "DISPLAY".into();
        d.fabricante = "ACME & Cia".into();
        let e = Estado {
            devices: vec![d],
            ..Estado::default()
        };
        let html = relatorio_html(&e);
        assert!(html.contains("Placa &lt;x&gt;"));
        assert!(html.contains("ACME &amp; Cia"));
        assert!(!html.contains("None"));
    }

    #[test]
    fn achar_cands_nao_diferencia_caixa() {
        let mut d = dev("a", Status::Atualizar);
        d.candidatos = vec![Candidato {
            cid: "LEN:abc".into(),
            titulo: "Driver".into(),
            nivel: Nivel::Exato,
            ..Candidato::default()
        }];
        let e = Estado {
            devices: vec![d],
            sistema: vec![Candidato {
                cid: "WU:123".into(),
                ..Candidato::default()
            }],
            ..Estado::default()
        };
        let cs = achar_cands(&e, &["len:ABC".into(), "wu:123".into()]).unwrap();
        assert_eq!(cs.len(), 2);
        assert!(achar_cands(&e, &["nada".into()]).is_err());
    }

    #[test]
    fn as_fontes_viram_objeto_no_json_e_voltam() {
        let e = Estado {
            fontes: vec![
                Fonte {
                    nome: "OEM LENOVO".into(),
                    resultado: "ok".into(),
                },
                Fonte {
                    nome: "Windows Update".into(),
                    resultado: "falhou: x".into(),
                },
            ],
            ..Estado::default()
        };
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.contains(r#""fontes":{"OEM LENOVO":"ok","Windows Update":"falhou: x"}"#));
        let lido: Estado = serde_json::from_str(&json).unwrap();
        assert_eq!(lido.fontes, e.fontes);
    }
}
