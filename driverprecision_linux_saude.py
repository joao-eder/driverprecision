"""
Saúde do PC no Linux: segurança, integridade do sistema, memória, bateria e rede.
Mesma interface do motor do Windows: diagnostico() só lê (sem senha), avaliar() é pura (testável),
REPAROS/REP_ID/executar() são as ações que o usuário dispara.

BIOS: só mostra a versão instalada. O programa não verifica, não baixa e não instala BIOS/firmware.
"""
from __future__ import annotations

import glob
import os
import re
import time
from pathlib import Path

import driverprecision as dp
import driverprecision_linux as lx

OK, ATENCAO, PROBLEMA, INFO = "OK", "ATENÇÃO", "PROBLEMA", "INFO"
EFI_SECUREBOOT = "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c"


# --------------------------------------------------------------------------- leitura (sem root)

def _secureboot() -> bool | None:
    if not os.path.isdir("/sys/firmware/efi"):
        return None  # BIOS antiga (legacy): não existe Inicialização Segura
    try:
        with open(EFI_SECUREBOOT, "rb") as f:
            b = f.read()
        return bool(b) and b[-1] == 1
    except OSError:
        out = lx.saida(["mokutil", "--sb-state"])
        return None if out is None else "enabled" in out.lower()


def _criptografado() -> bool | None:
    fonte = lx.saida(["findmnt", "-n", "-o", "SOURCE", "/"])
    if not fonte:
        return None
    fonte = fonte.split("[")[0]  # btrfs: /dev/x[/@]
    tipos = lx.saida(["lsblk", "-s", "-n", "-o", "TYPE", fonte])
    return None if tipos is None else "crypt" in tipos.split()


def _firewall() -> dict:
    if lx.tem("ufw"):
        txt = lx.ler("/etc/ufw/ufw.conf") or ""
        return {"nome": "ufw", "ligado": bool(re.search(r'^\s*ENABLED\s*=\s*"?yes"?\s*$', txt, re.M | re.I))}
    if lx.unidade_existe("firewalld.service"):
        return {"nome": "firewalld", "ligado": lx.systemctl_estado("firewalld.service")[1] == "active"}
    return {}


def _atualizacoes(fam: str) -> dict:
    d: dict = {}
    log = {"apt": "/var/log/dpkg.log", "dnf": "/var/log/dnf.rpm.log", "pacman": "/var/log/pacman.log"}.get(fam)
    if log and os.path.exists(log):
        d["dias"] = int((time.time() - os.path.getmtime(log)) // 86400)
    if fam == "apt":
        chk = "/usr/lib/update-notifier/apt-check"
        if os.path.exists(chk):
            rc, out, err = lx.cmd([chk], 120)
            m = re.match(r"^(\d+);(\d+)", (err or out).strip())
            if m:
                d["pendentes"], d["seguranca"] = int(m.group(1)), int(m.group(2))
        if "pendentes" not in d:
            out = lx.saida(["apt", "list", "--upgradable"], 120)
            if out is not None:
                d["pendentes"] = sum(1 for ln in out.splitlines() if "/" in ln and "[upgradable" in ln)
        aud = lx.saida(["dpkg", "--audit"], 60)
        d["pacotes_quebrados"] = bool(aud)
    elif fam == "dnf":
        rc, out, _ = lx.cmd(["dnf", "-q", "check-update"], 120)
        if rc in (0, 100):
            d["pendentes"] = sum(1 for ln in out.splitlines() if ln.strip() and not ln.startswith(" ")) if rc == 100 else 0
    elif fam == "pacman" and lx.tem("checkupdates"):
        rc, out, _ = lx.cmd(["checkupdates"], 120)
        if rc in (0, 2):
            d["pendentes"] = len([ln for ln in out.splitlines() if ln.strip()])
    d["reiniciar"] = os.path.exists("/var/run/reboot-required") or os.path.exists("/run/reboot-required")
    return d


def _discos() -> list[dict]:
    """Saúde SMART lida pelo udisks (o próprio sistema coleta como root; aqui só lemos)."""
    out = lx.saida(["udisksctl", "dump"], 30)
    if not out:
        return []
    discos: dict[str, dict] = {}
    atual = None
    iface = ""
    for ln in out.splitlines():
        m = re.match(r"^(/org/freedesktop/UDisks2/drives/\S+):$", ln)
        if m:
            atual = discos.setdefault(m.group(1), {})
            continue
        if not ln.startswith(" "):
            atual = None
            continue
        if atual is None:
            continue
        m = re.match(r"^  (org\.freedesktop\.UDisks2\.\S+):$", ln)
        if m:
            iface = m.group(1)
            continue
        m = re.match(r"^\s+(\w+):\s*(.*)$", ln)
        if not m:
            continue
        k, v = m.group(1), m.group(2).strip()
        if iface.endswith(".Drive") and k in ("Model", "Removable", "MediaRemovable", "Size", "RotationRate"):
            atual[k] = v
        elif iface.endswith(".Drive.Ata") and k in ("SmartFailing", "SmartEnabled", "SmartSupported"):
            atual[k] = v
        elif iface.endswith(".NVMe.Controller") and k in ("SmartCriticalWarning", "SmartUpdated"):
            atual[k] = v
    out_l = []
    for d in discos.values():
        if d.get("Removable") == "true" or d.get("MediaRemovable") == "true":
            continue
        nome = d.get("Model") or "disco"
        if "SmartFailing" in d and d.get("SmartEnabled", "true") == "true":
            out_l.append({"nome": nome, "saude": "Unhealthy" if d["SmartFailing"] == "true" else "Healthy"})
        elif "SmartCriticalWarning" in d and d.get("SmartUpdated", "0") not in ("0", ""):
            avisos = re.findall(r"[a-z_]+", d["SmartCriticalWarning"])
            out_l.append({"nome": nome, "saude": "Warning" if avisos else "Healthy", "avisos": avisos})
        else:
            out_l.append({"nome": nome, "saude": ""})
    return out_l


def _bateria() -> dict | None:
    bs = lx.baterias()
    if not bs:
        return None
    b = bs[0]

    def num(n):
        v = lx.ler(b / n)
        try:
            return int(v) if v else None
        except ValueError:
            return None
    cheio = num("energy_full") or num("charge_full")
    projeto = num("energy_full_design") or num("charge_full_design")
    return {"saude_pct": round(cheio / projeto * 100) if cheio and projeto else None, "ciclos": num("cycle_count"),
            "nivel": num("capacity"), "status": lx.ler(b / "status") or ""}


def _temperatura() -> float | None:
    """Temperatura do processador (°C)."""
    melhor = None
    for hw in glob.glob("/sys/class/hwmon/hwmon*"):
        nome = lx.ler(os.path.join(hw, "name")) or ""
        if nome not in ("coretemp", "k10temp", "zenpower", "cpu_thermal", "thinkpad", "acpitz"):
            continue
        for t in glob.glob(os.path.join(hw, "temp*_input")):
            try:
                v = int(lx.ler(t) or "0") / 1000
            except ValueError:
                continue
            if 0 < v < 130 and (nome != "acpitz" or melhor is None):
                melhor = max(melhor or 0, v)
    if melhor is None:
        for z in glob.glob("/sys/class/thermal/thermal_zone*"):
            if (lx.ler(os.path.join(z, "type")) or "") in ("x86_pkg_temp", "cpu-thermal", "acpitz"):
                try:
                    v = int(lx.ler(os.path.join(z, "temp")) or "0") / 1000
                except ValueError:
                    continue
                if 0 < v < 130:
                    melhor = max(melhor or 0, v)
    return round(melhor, 1) if melhor else None


def _meminfo() -> dict:
    d = {}
    for ln in (lx.ler("/proc/meminfo") or "").splitlines():
        m = re.match(r"^(\w+):\s+(\d+)", ln)
        if m:
            d[m.group(1)] = int(m.group(2))
    return d


def _autostart() -> list[str]:
    pasta = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "autostart"
    nomes = []
    for f in sorted(pasta.glob("*.desktop")):
        txt = lx.ler(f) or ""
        if re.search(r"^\s*(Hidden\s*=\s*true|X-GNOME-Autostart-enabled\s*=\s*false)", txt, re.M | re.I):
            continue
        m = re.search(r"^Name=(.+)$", txt, re.M)
        nomes.append(m.group(1).strip() if m else f.stem)
    return nomes


def _redes() -> list[dict]:
    out = lx.saida(["nmcli", "-t", "-f", "NAME,TYPE,DEVICE", "connection", "show", "--active"])
    if out is None:
        return []
    con = (lx.saida(["nmcli", "-t", "-f", "CONNECTIVITY", "general"]) or "").strip()
    redes = []
    for ln in out.splitlines():
        partes = re.split(r"(?<!\\):", ln)
        if len(partes) >= 2 and partes[1] not in ("loopback", "bridge", "tun") and "loopback" not in partes[1]:
            redes.append({"nome": partes[0].replace("\\:", ":"), "tipo": partes[1], "internet": con})
    return redes


def diagnostico() -> dict:
    fam = lx.familia()
    d: dict = {"distro": lx.distro(), "kernel": os.uname().release, "familia": fam}
    d["pc_fabricante"] = lx.dmi("sys_vendor")
    modelo = lx.dmi("product_name")
    versao = lx.dmi("product_version")
    if "lenovo" in d["pc_fabricante"].lower() and versao and not versao.lower().startswith("none"):
        modelo = versao  # Lenovo guarda o nome comercial (ex.: ThinkPad T490) em product_version
    d["pc_modelo"] = modelo
    d["bios_versao"], d["bios_fabricante"] = lx.dmi("bios_version"), lx.dmi("bios_vendor")
    data = lx.dmi("bios_date")
    m = re.match(r"^(\d{2})/(\d{2})/(\d{4})$", data)
    d["bios_data"] = f"{m.group(3)}-{m.group(1)}-{m.group(2)}" if m else data
    d["secureboot"] = _secureboot()
    d["tpm"] = os.path.exists("/sys/class/tpm/tpm0") if os.path.isdir("/sys/class/tpm") else None
    d["criptografia"] = _criptografado()
    d["firewall"] = _firewall()
    d.update({"atualizacoes": _atualizacoes(fam)})
    d["auto_atualizacoes"] = None
    if fam == "apt" and lx.instalado("unattended-upgrades", fam):
        import driverprecision_linux_otimiza as ot
        d["auto_atualizacoes"] = ot._apt_valor("APT::Periodic::Unattended-Upgrade") == "1"
    d["discos"] = _discos()
    try:
        st = os.statvfs("/")
        d["raiz_livre_gb"] = round(st.f_bavail * st.f_frsize / 2**30, 1)
        d["raiz_total_gb"] = round(st.f_blocks * st.f_frsize / 2**30, 1)
    except OSError:
        pass
    mi = _meminfo()
    if mi.get("MemTotal"):
        d["ram_gb"] = round(mi["MemTotal"] / 2**20, 1)
        d["ram_livre_gb"] = round(mi.get("MemAvailable", 0) / 2**20, 1)
        d["swap_gb"] = round(mi.get("SwapTotal", 0) / 2**20, 1)
    d["zram"] = "/dev/zram" in (lx.ler("/proc/swaps") or "")
    up = lx.ler("/proc/uptime")
    if up:
        d["uptime_h"] = round(float(up.split()[0]) / 3600, 1)
    rc, out, _ = lx.cmd(["systemctl", "--failed", "--no-legend", "--plain"])
    d["servicos_falha"] = [ln.split()[0] for ln in out.splitlines() if ln.strip()] if rc == 0 else None
    d["notebook"] = lx.tem_bateria()
    d["bateria"] = _bateria()
    d["temperatura"] = _temperatura()
    d["redes"] = _redes()
    if lx.unidade_existe("cups.service"):
        d["impressao"] = lx.systemctl_estado("cups.service")[1]
    d["inicializacao"] = _autostart()
    d["timeshift"] = lx.tem("timeshift")
    return d


def _lista(x) -> list:
    if x is None:
        return []
    return x if isinstance(x, list) else [x]


# --------------------------------------------------------------------------- avaliação (pura)

def avaliar(d: dict, amb: dict | None = None) -> list[dict]:
    """Itens da tela Saúde do PC, já com situação e dica. Função pura (testável sem Linux real)."""
    out: list[dict] = []
    fam = d.get("familia") or ""

    def item(grupo, iid, nome, st, detalhe, dica="", reparo=None, ajuste=None):
        out.append({"grupo": grupo, "id": iid, "nome": nome, "status": st, "detalhe": detalhe, "dica": dica,
                    "reparo": reparo, "ajuste": ajuste})

    # ------------------------------------------------ Segurança
    g = "Segurança"
    at = d.get("atualizacoes") or {}
    pend, seg = at.get("pendentes"), at.get("seguranca")
    if pend is None:
        item(g, "update", "Atualizações do sistema", INFO, "não foi possível conferir as atualizações pendentes")
    else:
        dias = at.get("dias")
        st = OK if pend <= 0 else (PROBLEMA if dias is not None and dias > 90 else ATENCAO)
        det = "tudo atualizado" if pend <= 0 else f"{pend} atualização(ões) pendente(s)" + \
            (f", {seg} de segurança" if seg else "") + (f"; última instalação há {dias} dias" if dias is not None and dias > 14 else "")
        item(g, "update", "Atualizações do sistema", st, det,
             "" if st == OK else "Abra o 'Atualizador de Programas' (Software Updater) e instale. Correções de segurança "
                                 "fecham brechas usadas por vírus e golpes.")
    if at.get("reiniciar"):
        item(g, "reiniciar", "Reinício pendente", ATENCAO, "atualizações esperando o PC reiniciar",
             "O kernel ou bibliotecas importantes foram atualizados: reinicie para passar a usar as versões corrigidas.")
    aa = d.get("auto_atualizacoes")
    if aa is not None:
        item(g, "auto_atualizacoes", "Atualizações de segurança automáticas", OK if aa else ATENCAO,
             "ligadas" if aa else "desligadas",
             "" if aa else "Ligue em Escritório > Segurança para as correções chegarem sozinhas.",
             ajuste=None if aa else "atualizacoes_auto")
    fw = d.get("firewall") or {}
    if fw:
        item(g, "firewall", "Firewall", OK if fw.get("ligado") else ATENCAO,
             f"{fw.get('nome')} " + ("ligado" if fw.get("ligado") else "desligado"),
             "" if fw.get("ligado") else "No Linux o risco é menor (quase nada fica aberto para a rede), mas em Wi-Fi "
                                         "público vale ligar. Ligue em Escritório > Segurança.",
             ajuste=None if fw.get("ligado") or fw.get("nome") != "ufw" else "firewall")
    else:
        item(g, "firewall", "Firewall", INFO, "nenhum firewall conhecido (ufw/firewalld) instalado")
    cr = d.get("criptografia")
    if cr is True:
        item(g, "criptografia", "Criptografia do disco", OK, "ligada (LUKS)",
             "Guarde a senha/chave de recuperação: sem ela não há como recuperar os dados.")
    elif cr is False:
        item(g, "criptografia", "Criptografia do disco", ATENCAO if d.get("notebook") else INFO, "desligada",
             "Em notebook, se ele for roubado os arquivos ficam legíveis. No Linux a criptografia (LUKS) só se liga ao "
             "instalar o sistema: marque 'Criptografar' na próxima instalação." if d.get("notebook") else "")
    if d.get("secureboot") is not None or d.get("tpm") is not None:
        partes = []
        if d.get("secureboot") is not None:
            partes.append("Inicialização Segura " + ("ligada" if d["secureboot"] else "desligada"))
        if d.get("tpm") is not None:
            partes.append("TPM " + ("presente" if d["tpm"] else "não encontrado"))
        item(g, "firmware", "Proteção na inicialização", OK if d.get("secureboot") else INFO, ", ".join(partes),
             "" if d.get("secureboot") else "A Inicialização Segura se liga no setup (BIOS/UEFI) do PC. Com placa NVIDIA "
                                            "e driver proprietário, ela exige cadastrar a chave (MOK) na instalação.")

    # ------------------------------------------------ BIOS (só a versão instalada)
    if d.get("bios_versao"):
        pc = " ".join(x for x in (d.get("pc_fabricante"), d.get("pc_modelo")) if x).strip() or "do seu PC"
        item("Sistema", "bios", "BIOS/UEFI instalada", INFO,
             " · ".join(x for x in (d["bios_versao"], d.get("bios_fabricante"), d.get("bios_data")) if x),
             f"O DriverPrecision não verifica, não baixa e não instala BIOS. Para saber se há versão nova, procure a página "
             f"de suporte do modelo ({pc}) no site oficial do fabricante e compare com a versão acima. Se for atualizar, "
             "use só o site oficial e deixe o notebook no carregador.")
    if d.get("distro"):
        item("Sistema", "distro", "Sistema", INFO, f"{d['distro']} · kernel {d.get('kernel') or '?'}")

    # ------------------------------------------------ Integridade
    g = "Integridade do sistema"
    item(g, "restauracao", "Pontos de restauração", OK if d.get("timeshift") else INFO,
         "Timeshift instalado" if d.get("timeshift") else "Timeshift não instalado",
         "Confira no Timeshift se as cópias automáticas estão agendadas." if d.get("timeshift") else
         "Sugestão: instale o Timeshift (loja de aplicativos) e agende cópias do sistema. É o 'voltar no tempo' quando "
         "uma atualização ou programa estraga o sistema. O DriverPrecision não muda isso; os ajustes dele têm Desfazer "
         "próprio.")
    for disco in _lista(d.get("discos")):
        s = disco.get("saude") or ""
        item(g, "disco_" + (disco.get("nome") or "?"), f"Disco {disco.get('nome') or ''}".strip(),
             OK if s == "Healthy" else (PROBLEMA if s in ("Unhealthy", "Warning") else INFO),
             {"Healthy": "saudável", "Warning": "com alerta (SMART): " + ", ".join(disco.get("avisos") or []),
              "Unhealthy": "com falha (SMART)"}.get(s, s or "sem dados de saúde (SMART)"),
             "" if s == "Healthy" else "Faça backup dos arquivos importantes AGORA e troque o disco."
             if s in ("Unhealthy", "Warning") else "")
    livre, total = d.get("raiz_livre_gb"), d.get("raiz_total_gb")
    if livre is not None and total:
        pct = livre / total * 100
        st = OK if pct >= 15 else (ATENCAO if pct >= 8 else PROBLEMA)
        item(g, "espaco", "Espaço livre no disco do sistema", st, f"{livre:.0f} GB livres de {total:.0f} GB ({pct:.0f}%)",
             "" if st == OK else "Com pouco espaço, as atualizações falham e o sistema fica lento. Use 'Limpar temporários' "
                                 "e apague downloads antigos.", reparo=None if st == OK else "temp")
    falhas = d.get("servicos_falha")
    if falhas is not None:
        item(g, "servicos", "Serviços do sistema", OK if not falhas else ATENCAO,
             "todos funcionando" if not falhas else f"{len(falhas)} com falha: " + ", ".join(falhas[:5]) +
             ("..." if len(falhas) > 5 else ""),
             "" if not falhas else "Algum serviço não conseguiu iniciar. Reinicie o PC; se continuar, veja os detalhes com "
                                   "'systemctl status <nome>' no terminal.")
    if fam == "apt" and at.get("pacotes_quebrados") is not None:
        q = at["pacotes_quebrados"]
        item(g, "pacotes", "Pacotes instalados", PROBLEMA if q else OK,
             "instalação interrompida ou com erro" if q else "íntegros",
             "Uma atualização foi interrompida no meio: use 'Reparar pacotes'." if q else "",
             reparo="pacotes" if q else None)

    # ------------------------------------------------ Memória e desempenho
    g = "Memória e desempenho"
    ram, livre_ram = d.get("ram_gb"), d.get("ram_livre_gb")
    if ram:
        uso = (1 - (livre_ram or 0) / ram) * 100
        st = OK if ram >= 15 else (ATENCAO if ram >= 7.5 else PROBLEMA)
        item(g, "ram", "Memória RAM", st, f"{ram:.0f} GB, {uso:.0f}% em uso agora",
             "" if st == OK else "Para muitas abas e planilhas, 8 GB é o mínimo e 16 GB o confortável. Memória é a "
                                 "melhoria mais barata para esse uso.")
        if not d.get("zram") and ram < 31:
            item(g, "zram", "Memória comprimida (zram)", INFO, "desligada",
                 "Com zram, muitas abas cabem na memória sem o PC 'congelar'. Ligue em Escritório > Memória.",
                 ajuste="zram")
    up = d.get("uptime_h")
    if up is not None:
        dias_l = up / 24
        item(g, "uptime", "Tempo ligado sem reiniciar", OK if dias_l < 7 else ATENCAO,
             f"{dias_l:.0f} dia(s)" if dias_l >= 1 else f"{up:.0f} hora(s)",
             "" if dias_l < 7 else "Reinicie: conclui atualizações do kernel e libera memória presa.")
    t = d.get("temperatura")
    if t is not None:
        item(g, "temperatura", "Temperatura do processador", OK if t < 85 else (ATENCAO if t < 95 else PROBLEMA),
             f"{t:.0f} °C agora",
             "" if t < 85 else "Muito quente: limpe a ventoinha e as saídas de ar e use o notebook sobre superfície dura. "
                               "Calor demais derruba o desempenho.")
    ini = _lista(d.get("inicializacao"))
    if ini:
        item(g, "inicializacao", "Programas que abrem com o sistema", OK if len(ini) <= 8 else ATENCAO,
             f"{len(ini)}: " + ", ".join(ini[:8]) + ("..." if len(ini) > 8 else ""),
             "" if len(ini) <= 8 else "Desative os que você não usa todo dia em 'Aplicativos de inicialização'.")
    bat = d.get("bateria")
    if bat and bat.get("saude_pct"):
        p = bat["saude_pct"]
        st = OK if p >= 70 else (ATENCAO if p >= 50 else PROBLEMA)
        item(g, "bateria", "Bateria", st, f"{p}% da capacidade original" +
             (f", {bat['ciclos']} ciclos" if bat.get("ciclos") else ""),
             "" if st == OK else "A bateria já perdeu boa parte da carga original; se o notebook desliga sozinho ou dura "
                                 "pouco, troque por uma original do fabricante.")

    # ------------------------------------------------ Rede
    g = "Rede"
    for r in _lista(d.get("redes")):
        con = (r.get("internet") or "").lower()
        net = con == "full"
        st = OK if net else (INFO if con in ("unknown", "") else ATENCAO)
        item(g, "rede_" + (r.get("nome") or "rede"), f"Conexão '{r.get('nome')}'", st,
             {"full": "com internet", "limited": "sem internet (rede local apenas)", "portal": "pede login (portal)",
              "none": "sem internet"}.get(con, "internet não verificada"),
             "" if st != ATENCAO else "Sem internet: tente 'Limpar DNS'; se continuar, 'Reiniciar rede'.",
             reparo="dns" if st == ATENCAO else None)
    imp = d.get("impressao")
    if imp:
        item(g, "impressao", "Serviço de impressão", OK if imp == "active" else INFO,
             "funcionando" if imp == "active" else "parado (liga sozinho ao imprimir)",
             "" if imp == "active" else "Se nada imprime, use 'Destravar impressão'.",
             reparo=None if imp == "active" else "impressao")

    # ------------------------------------------------ Ambiente
    if amb and amb.get("gerenciado"):
        item("Empresa", "ambiente", "PC gerenciado pela empresa", INFO, amb.get("descricao") or "",
             "Ajustes do sistema ficam bloqueados nas telas de ajustes, para o programa não brigar com a configuração "
             "da empresa.")
    return out


# --------------------------------------------------------------------------- reparos

REPAROS: list[dict] = [
    {"id": "dns", "nome": "Limpar DNS", "tempo": "segundos", "reboot": False,
     "desc": "Site ou sistema interno que 'não abre' mas abre no celular: costuma ser endereço velho guardado no PC."},
    {"id": "impressao", "nome": "Destravar impressão", "tempo": "segundos", "reboot": False,
     "desc": "Cancela a fila de impressão travada (documentos presos) e reinicia o serviço de impressão (CUPS)."},
    {"id": "temp", "nome": "Limpar temporários", "tempo": "até 1 minuto", "reboot": False,
     "desc": "Apaga miniaturas antigas, pacotes já instalados guardados pelo sistema e registros (logs) antigos. "
             "Não mexe em documentos, downloads, lixeira ou senhas."},
    {"id": "pacotes", "nome": "Reparar pacotes", "tempo": "1 a 10 minutos", "reboot": False,
     "desc": "Conclui uma atualização que foi interrompida no meio (falta de energia, PC desligado) e corrige "
             "dependências quebradas (dpkg --configure -a e apt -f install)."},
    {"id": "rede_reset", "nome": "Reiniciar rede", "tempo": "segundos", "reboot": False,
     "desc": "Reinicia o serviço de rede (NetworkManager): resolve Wi-Fi que conecta mas não navega. "
             "As redes e senhas salvas continuam."},
]
REP_ID = {r["id"]: r for r in REPAROS}


def _tamanho(p: Path) -> int:
    total = 0
    for raiz, _, arqs in os.walk(p):
        for a in arqs:
            try:
                total += os.lstat(os.path.join(raiz, a)).st_size
            except OSError:
                pass
    return total


def _limpa_miniaturas(dias: float = 30) -> tuple[int, int]:
    pasta = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "thumbnails"
    n = livres = 0
    limite = time.time() - dias * 86400
    for f in pasta.rglob("*.png"):
        try:
            st = f.lstat()
            if f.is_file() and st.st_mtime < limite:
                f.unlink()
                n += 1
                livres += st.st_size
        except OSError:
            pass
    return n, livres


def executar(rid: str) -> tuple[bool, bool, str]:
    """(deu certo, pede reinício, mensagem)."""
    raiz = lx.RAIZ
    fam = lx.familia()
    try:
        if rid == "dns":
            if not lx.tem("resolvectl"):
                return False, False, "este sistema não usa o systemd-resolved (resolvectl)"
            raiz.pedir("comando", id="dns_limpar")
            return True, False, "endereços guardados apagados"
        if rid == "impressao":
            if not lx.unidade_existe("cups.service"):
                return False, False, "o serviço de impressão (CUPS) não está instalado"
            raiz.pedir("comando", id="impressao_limpar")
            return True, False, "fila limpa e serviço de impressão reiniciado"
        if rid == "temp":
            n, livres = _limpa_miniaturas()
            partes = [f"{n} miniatura(s) antiga(s), {livres / 2**20:.0f} MB"]
            if fam == "apt":
                antes = _tamanho(Path("/var/cache/apt/archives"))
                raiz.pedir("comando", id="apt_limpar")
                partes.append(f"cache de pacotes {antes / 2**20:.0f} MB")
            if lx.tem("journalctl"):
                raiz.pedir("comando", id="diario_limpar")
                partes.append("registros antigos reduzidos a 300 MB")
            return True, False, "limpo: " + "; ".join(partes)
        if rid == "pacotes":
            if fam != "apt":
                return False, False, "disponível só no Ubuntu/Debian (apt)"
            raiz.pedir("comando", id="apt_reparar")
            return True, False, "pacotes conferidos e corrigidos"
        if rid == "rede_reset":
            if not lx.unidade_existe("NetworkManager.service"):
                return False, False, "o sistema não usa o NetworkManager"
            raiz.pedir("comando", id="rede_reiniciar")
            return True, False, "serviço de rede reiniciado (reconecta em alguns segundos)"
    except lx.SemPermissao as ex:
        return False, False, str(ex)
    except Exception as ex:
        dp.log(f"  {type(ex).__name__}: {ex}")
        return False, False, str(ex)[:300]
    return False, False, "reparo desconhecido"
