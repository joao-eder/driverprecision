"""
Tela Drivers no Linux (mesma interface do driverprecision.py: scan, recomendados, avisos_site_fabricante,
instalar_lista).

No Linux, quase todo driver já vem dentro do kernel. O que a tela faz:
- confere, peça por peça, se o kernel está usando um driver para ela (e qual);
- aponta peças importantes sem driver e firmware que o kernel não conseguiu carregar;
- oferece os drivers adicionais que a própria distribuição recomenda (Ubuntu: ubuntu-drivers, ex.: NVIDIA),
  sempre do repositório oficial e com o módulo assinado. Nunca BIOS/firmware de placa-mãe.
"""
from __future__ import annotations

import datetime as dt
import glob
import html
import json
import os
import re

import driverprecision as dp
import driverprecision_linux as lx

# classes PCI em que "sem driver" é problema de verdade (as demais, como pontes, funcionam sem driver próprio)
CLASSES_IMPORTANTES = {"01": "Armazenamento", "02": "Rede", "03": "Vídeo", "04": "Som/multimídia", "0c03": "USB",
                       "0d": "Sem fio", "0280": "Wi-Fi"}
NOME_CLASSE = {"00": "Dispositivo", "01": "Armazenamento", "02": "Rede", "03": "Vídeo", "04": "Multimídia",
               "05": "Memória", "06": "Ponte", "07": "Comunicação", "08": "Sistema", "09": "Entrada", "0c": "Barramento",
               "0d": "Sem fio", "10": "Criptografia", "11": "Sinais/sensores"}
# interfaces USB que precisam de driver do kernel (leitor de digital e afins usam programa, não driver do kernel)
USB_IMPORTANTES = {"01": "Áudio", "02": "Comunicação", "03": "Teclado/mouse", "08": "Armazenamento", "0a": "Comunicação",
                   "0e": "Câmera", "e0": "Bluetooth/sem fio"}


def _udev(caminho: str) -> dict:
    out = lx.saida(["udevadm", "info", "-q", "property", "-p", caminho], 10) or ""
    return dict(ln.split("=", 1) for ln in out.splitlines() if "=" in ln)


def _driver(dev: str) -> str:
    link = os.path.join(dev, "driver")
    return os.path.basename(os.readlink(link)) if os.path.islink(link) else ""


def _versao_modulo(modulo: str) -> str:
    v = lx.ler(f"/sys/module/{modulo}/version")
    return v or ""


def _pci() -> list[dict]:
    out = []
    for dev in sorted(glob.glob("/sys/bus/pci/devices/*")):
        cls = (lx.ler(os.path.join(dev, "class")) or "0x000000")[2:]
        ven = (lx.ler(os.path.join(dev, "vendor")) or "0x0000")[2:]
        did = (lx.ler(os.path.join(dev, "device")) or "0x0000")[2:]
        u = _udev(dev)
        fab = u.get("ID_VENDOR_FROM_DATABASE", "")
        mod = u.get("ID_MODEL_FROM_DATABASE", "")
        nome = " ".join(x for x in (re.sub(r"\s+(Corporation|Corp\.|Inc\.|Co\., Ltd\.?)$", "", fab), mod) if x) or \
            f"{NOME_CLASSE.get(cls[:2], 'Dispositivo')} PCI {ven}:{did}"
        drv = _driver(dev)
        importante = cls[:2] in CLASSES_IMPORTANTES or cls[:4] in CLASSES_IMPORTANTES
        out.append({"bus": "PCI", "id": f"PCI\\VEN_{ven.upper()}&DEV_{did.upper()}", "name": nome, "classe": cls,
                    "tipo": CLASSES_IMPORTANTES.get(cls[:4]) or NOME_CLASSE.get(cls[:2], "Dispositivo"),
                    "driver": drv, "ver": _versao_modulo(drv) if drv else "", "importante": importante,
                    "caminho": os.path.basename(dev), "vendor": ven, "modalias": lx.ler(os.path.join(dev, "modalias")) or ""})
    return out


def _usb() -> list[dict]:
    """Aparelhos USB com interface que precisa de driver do kernel (hubs ficam de fora)."""
    aparelhos: dict[str, dict] = {}
    for itf in sorted(glob.glob("/sys/bus/usb/devices/*:*")):
        cls = (lx.ler(os.path.join(itf, "bInterfaceClass")) or "").lower()
        if cls not in USB_IMPORTANTES:
            continue
        pai = os.path.dirname(os.path.realpath(itf))
        chave = os.path.basename(pai)
        ven = lx.ler(os.path.join(pai, "idVendor")) or "0000"
        prod = lx.ler(os.path.join(pai, "idProduct")) or "0000"
        nome = " ".join(x for x in (lx.ler(os.path.join(pai, "manufacturer")), lx.ler(os.path.join(pai, "product"))) if x) \
            or f"{USB_IMPORTANTES[cls]} USB {ven}:{prod}"
        d = aparelhos.setdefault(chave, {"bus": "USB", "id": f"USB\\VID_{ven.upper()}&PID_{prod.upper()}", "name": nome,
                                         "tipo": USB_IMPORTANTES[cls], "drivers": set(), "sem": 0, "importante": True,
                                         "caminho": chave, "vendor": ven})
        drv = _driver(itf)
        if drv:
            d["drivers"].add(drv)
        else:
            d["sem"] += 1
    out = []
    for d in aparelhos.values():
        drvs = sorted(d.pop("drivers"))
        sem = d.pop("sem")
        d["driver"] = ", ".join(drvs) if drvs else ""
        d["ver"] = ""
        d["parcial"] = bool(drvs) and sem > 0
        out.append(d)
    return out


def _firmware_faltando() -> list[str]:
    """Firmware que o kernel pediu e não achou nesta inicialização (precisa estar no grupo adm; senão, vazio)."""
    rc, out, _ = lx.cmd(["journalctl", "-k", "-b", "--no-pager", "-q", "-o", "cat"], 30)
    if rc != 0:
        return []
    achados = re.findall(r"Direct firmware load for (\S+) failed|firmware: failed to load (\S+)", out)
    return sorted({a or b for a, b in achados})


def _ubuntu_drivers() -> list[dict]:
    """Drivers adicionais recomendados pelo próprio Ubuntu (ubuntu-drivers devices)."""
    if not lx.tem("ubuntu-drivers"):
        return []
    rc, out, _ = lx.cmd(["ubuntu-drivers", "devices"], 120)
    if rc != 0:
        return []
    recs = []
    bloco: dict = {}
    for ln in out.splitlines() + ["== fim =="]:
        if ln.startswith("=="):
            if bloco.get("rec"):
                recs.append(bloco)
            bloco = {"sys": ln.strip("= ").strip()}
            continue
        m = re.match(r"^(\w+)\s*:\s*(.*)$", ln.strip())
        if not m:
            continue
        k, v = m.group(1), m.group(2)
        if k in ("vendor", "model", "modalias"):
            bloco[k] = v
        elif k == "driver" and "recommended" in v and "builtin" not in v:
            pkg = v.split(" - ")[0].strip()
            if not pkg.endswith(("-server", "-server-open")):
                bloco["rec"] = pkg
    return recs


def _candidato(rec: dict) -> dict | None:
    pkg = rec["rec"]
    m = re.match(r"^nvidia-driver-(\d{3})(-open)?$", pkg)
    cand = lx.saida(["apt-cache", "policy", pkg]) or ""
    mv = re.search(r"Candidate:\s*(\S+)", cand)
    versao = mv.group(1) if mv and mv.group(1) != "(none)" else ""
    if m:
        return {"cid": f"UBUNTU:{pkg}", "title": f"Driver NVIDIA {m.group(1)}" + (" (aberto)" if m.group(2) else ""),
                "version": versao.split("-")[0] or m.group(1), "pkg_version": versao, "source": "Ubuntu",
                "source_name": "Ubuntu", "provider": "NVIDIA", "spec": f"nvidia:{m.group(1)}{m.group(2) or ''}",
                "pacote": pkg, "reboot": True}
    import driverprecision_linux_raiz as raiz
    if raiz.pacote_permitido(pkg):
        return {"cid": f"UBUNTU:{pkg}", "title": pkg, "version": versao.split("-")[0], "pkg_version": versao,
                "source": "Ubuntu", "source_name": "Ubuntu", "provider": rec.get("vendor", ""), "pacote": pkg,
                "reboot": True}
    return None


def scan(args=None) -> dict:
    dp.log("[1/3] Lendo as peças do computador...")
    devs = _pci() + _usb()
    dp.log(f"  {len(devs)} peça(s) encontradas")
    dp.log("[2/3] Conferindo drivers e firmware...")
    fw = _firmware_faltando()
    for d in devs:
        if d["driver"] and not d.get("parcial"):
            d["status"] = "OK"
            d["detalhe"] = f"driver {d['driver']} em uso"
        elif d["driver"]:
            d["status"] = "OK"
            d["detalhe"] = f"driver {d['driver']} em uso (parte do aparelho usa programa próprio)"
        elif d["importante"]:
            d["status"] = "SEM DRIVER"
            d["detalhe"] = "nenhum driver do kernel em uso"
        else:
            d["status"] = "OK"
            d["detalhe"] = "não precisa de driver próprio"
    recs = []
    if lx.eh_ubuntu():
        dp.log("[3/3] Consultando os drivers adicionais recomendados pelo Ubuntu...")
        for r in _ubuntu_drivers():
            c = _candidato(r)
            if not c:
                continue
            if lx.instalado(c["pacote"], "apt"):
                continue
            alvo = next((d for d in devs if d.get("modalias") and d["modalias"] == r.get("modalias")), None)
            if alvo is None:
                alvo = next((d for d in devs if d["bus"] == "PCI" and d["vendor"] == "10de" and c["provider"] == "NVIDIA"), None)
            if alvo is None:
                continue
            alvo["status"] = "ATUALIZAR"
            alvo["melhor"] = c
            alvo["detalhe"] = f"recomendado: {c['title']}"
            recs.append(c)
    else:
        dp.log("[3/3] Drivers adicionais: o assistente automático existe só no Ubuntu e derivados")
        for d in devs:
            if d["bus"] == "PCI" and d["vendor"] == "10de" and d["driver"] in ("nouveau", ""):
                d["status"] = "VERIFICAR"
                d["detalhe"] = "placa NVIDIA sem o driver da NVIDIA: instale pelo gerenciador de drivers da sua distribuição"
    o = lx.os_release()
    sistema = {"mfr": lx.dmi("sys_vendor"), "model": lx.dmi("product_version") if "lenovo" in lx.dmi("sys_vendor").lower()
               else lx.dmi("product_name"), "os": f"{o.get('PRETTY_NAME', 'Linux')} · kernel {os.uname().release}"}
    e = {"system": sistema, "devices": devs, "firmware_faltando": fw, "gerado": dt.datetime.now().isoformat(timespec="seconds")}
    e["relatorio"] = _relatorio(e)
    try:
        dp.STATE.parent.mkdir(parents=True, exist_ok=True)
        dp.STATE.write_text(json.dumps(e, ensure_ascii=False, indent=1, default=str), encoding="utf-8")
    except OSError:
        pass
    ok = sum(1 for d in devs if d["status"] == "OK")
    dp.log(f"Pronto: {ok} de {len(devs)} peça(s) com driver em dia, {len(recs)} driver(s) adicional(is) recomendado(s).")
    return e


def recomendados(e: dict) -> list[tuple[dict, dict]]:
    return [(d, d["melhor"]) for d in e["devices"] if d.get("status") == "ATUALIZAR" and d.get("melhor")]


def avisos_site_fabricante(e: dict) -> list[dict]:
    return []  # no Linux nada é baixado de site de fabricante: só repositório oficial


def instalar_lista(cs: list[dict], progresso=None) -> dict:
    res = {"ok": [], "falha": [], "reboot": False}
    for n, c in enumerate(cs, 1):
        if progresso:
            progresso(n, len(cs), c)
        dp.log(f"\n[{n}/{len(cs)}] {c['title']}")
        try:
            if c.get("spec"):
                lx.RAIZ.pedir("driver_ubuntu", spec=c["spec"])
            else:
                lx.RAIZ.pedir("pacotes", acao="instalar", nomes=[c["pacote"]], gerenciador="apt")
            if not lx.instalado(c["pacote"], "apt"):
                raise RuntimeError("o pacote não ficou instalado")
            res["ok"].append(c)
            res["reboot"] = res["reboot"] or c.get("reboot", False)
            dp.log("  OK")
        except Exception as ex:
            dp.log(f"  FALHOU: {ex}")
            res["falha"].append((c, str(ex)[:200]))
            if isinstance(ex, lx.SemPermissao):
                for resto in cs[n:]:
                    res["falha"].append((resto, str(ex)))
                break
    return res


# --------------------------------------------------------------------------- relatório

def _relatorio(e: dict) -> str:
    linhas = []
    for d in sorted(e["devices"], key=lambda d: ({"SEM DRIVER": 0, "VERIFICAR": 1, "ATUALIZAR": 2}.get(d["status"], 3),
                                                   d["bus"], d["tipo"])):
        cor = {"SEM DRIVER": "#e5484d", "VERIFICAR": "#f5a524", "ATUALIZAR": "#3b82f6"}.get(d["status"], "#8b949e")
        linhas.append(f"<tr><td>{html.escape(d['bus'])}</td><td>{html.escape(d['tipo'])}</td>"
                      f"<td>{html.escape(d['name'])}<br><small>{html.escape(d['id'])}</small></td>"
                      f"<td style='color:{cor}'>{html.escape(d['status'])}</td><td>{html.escape(d['detalhe'])}</td></tr>")
    fw = "".join(f"<li><code>{html.escape(f)}</code></li>" for f in e.get("firmware_faltando") or [])
    s = e["system"]
    doc = f"""<!doctype html><html lang="pt-BR"><head><meta charset="utf-8"><title>DriverPrecision - relatório</title>
<style>body{{font-family:system-ui,sans-serif;background:#0d1117;color:#e6edf3;margin:24px}}table{{border-collapse:collapse;width:100%}}
td,th{{border-bottom:1px solid #30363d;padding:6px 8px;text-align:left;vertical-align:top}}small{{color:#8b949e}}</style></head><body>
<h1>Drivers do computador</h1><p>{html.escape(' '.join(x for x in (s.get('mfr'), s.get('model')) if x))} · {html.escape(s['os'])}
· gerado em {html.escape(e['gerado'])}</p>
<p>No Linux os drivers vêm com o kernel e são atualizados junto com o sistema (Atualizador de Programas).
BIOS/firmware da placa-mãe não é verificado nem instalado por este programa.</p>
<table><tr><th>Barramento</th><th>Tipo</th><th>Peça</th><th>Situação</th><th>Detalhe</th></tr>{''.join(linhas)}</table>
{('<h2>Firmware que o kernel não encontrou</h2><p>Atualize o sistema (pacote linux-firmware); se continuar, '
  'procure o nome abaixo no fórum da sua distribuição.</p><ul>' + fw + '</ul>') if fw else ''}
</body></html>"""
    try:
        dp.OUT.mkdir(parents=True, exist_ok=True)
        p = dp.OUT / "relatorio_drivers.html"
        p.write_text(doc, encoding="utf-8")
        return str(p)
    except OSError:
        return ""
