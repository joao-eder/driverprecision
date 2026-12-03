"""
Componentes que os jogos precisam no Linux (mesma interface do motor do Windows: verificar, instalar,
pendentes, COMPONENTES, POR_ID).

Jogos de qualquer lugar: Steam (com Proton para os jogos de Windows), Wine/Winetricks para qualquer instalador
.exe, Lutris (GOG, Epic, Battle.net, emuladores e jogos avulsos), Heroic e Bottles (Flathub).
Tudo vem dos repositórios oficiais da distribuição (apt, dnf ou pacman); Heroic e Bottles do Flathub, instalados
só para o seu usuário. Nada de script baixado de site qualquer.
"""
from __future__ import annotations

import glob
import os
import re
import subprocess
from pathlib import Path

import driverprecision as dp
import driverprecision_linux as lx

FLATHUB = "https://dl.flathub.org/repo/flathub.flatpakrepo"


# --------------------------------------------------------------------------- leitura

def _i386_ligado() -> bool:
    return "i386" in lx.arquiteturas_extras()


def _multilib_arch() -> bool:
    txt = lx.ler("/etc/pacman.conf") or ""
    return bool(re.search(r"^\[multilib\]", txt, re.M))


def _flatpaks() -> set[str]:
    out = lx.saida(["flatpak", "list", "--app", "--columns=application"]) if lx.tem("flatpak") else None
    return set((out or "").split())


def _gpus() -> list[dict]:
    """Placas de vídeo (PCI classe 0x03): fabricante e driver do kernel em uso."""
    out = []
    for dev in sorted(glob.glob("/sys/bus/pci/devices/*")):
        cls = lx.ler(os.path.join(dev, "class")) or ""
        if not cls.startswith("0x03"):
            continue
        ven = (lx.ler(os.path.join(dev, "vendor")) or "").lower()
        drv = os.path.basename(os.readlink(os.path.join(dev, "driver"))) if os.path.islink(os.path.join(dev, "driver")) else ""
        out.append({"vendor": {"0x8086": "intel", "0x1002": "amd", "0x10de": "nvidia"}.get(ven, ven), "driver": drv})
    return out


def _icds() -> list[str]:
    arqs = []
    for pasta in ("/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d", "/usr/local/share/vulkan/icd.d"):
        arqs += [os.path.basename(f) for f in glob.glob(os.path.join(pasta, "*.json"))]
    return arqs


def _versao(args: list[str]) -> str:
    out = lx.saida(args, 20) or ""
    return out.splitlines()[0].strip()[:60] if out else ""


# --------------------------------------------------------------------------- pacotes por distribuição

def _pkgs_vulkan(fam: str) -> list[str]:
    if fam == "apt":
        return ["mesa-vulkan-drivers"] + (["mesa-vulkan-drivers:i386"] if _i386_ligado() else [])
    if fam == "dnf":
        return ["mesa-vulkan-drivers", "vulkan-loader"]
    if fam == "pacman":
        vend = {g["vendor"] for g in _gpus()}
        p = ["vulkan-icd-loader"] + (["vulkan-intel"] if "intel" in vend else []) + (["vulkan-radeon"] if "amd" in vend else [])
        if _multilib_arch():
            p += ["lib32-vulkan-icd-loader"] + (["lib32-vulkan-intel"] if "intel" in vend else []) + \
                 (["lib32-vulkan-radeon"] if "amd" in vend else [])
        return p
    return []


PACOTES = {
    "steam": {"apt": ["steam-installer"], "pacman": ["steam"]},
    "wine": {"apt": ["wine", "wine64", "wine32:i386"], "dnf": ["wine"], "pacman": ["wine"]},
    "winetricks": {"apt": ["winetricks"], "dnf": ["winetricks"], "pacman": ["winetricks"]},
    "lutris": {"apt": ["lutris"], "dnf": ["lutris"], "pacman": ["lutris"]},
    "gamemode": {"apt": ["gamemode"], "dnf": ["gamemode"], "pacman": ["gamemode"]},
    "mangohud": {"apt": ["mangohud"], "dnf": ["mangohud"], "pacman": ["mangohud"]},
}
FLATPAK = {"heroic": "com.heroicgameslauncher.hgl", "bottles": "com.usebottles.bottles"}
# fora dos repositórios ligados (Debian sem 'contrib', Arch sem 'multilib', Fedora sem RPM Fusion): versão oficial no Flathub
ALTERNATIVA_FLATPAK = {"steam": "com.valvesoftware.Steam", "lutris": "net.lutris.Lutris"}
PRECISA_I386 = {"steam", "wine"}  # no Ubuntu/Debian, só instalam com a arquitetura de 32 bits ligada


def pacotes(cid: str, fam: str | None = None) -> list[str]:
    fam = fam if fam is not None else lx.familia()
    if cid == "vulkan":
        return _pkgs_vulkan(fam)
    p = list(PACOTES.get(cid, {}).get(fam, []))
    if cid in ALTERNATIVA_FLATPAK and p and not lx.disponivel(p[0], fam):
        return []  # fora dos repositórios ligados: vai pelo Flathub
    return p


def _fora_do_repositorio(cid: str, fam: str) -> list[str]:
    """Pacotes do componente que não existem nos repositórios ligados (os de 32 bits só existem depois de ligar o i386)."""
    return [n for n in pacotes(cid, fam) if not n.endswith(":i386") and not lx.disponivel(n, fam)]


# --------------------------------------------------------------------------- verificações

def _ck_i386():
    fam = lx.familia()
    if fam == "apt":
        return ("OK", "ligado") if _i386_ligado() else ("FALTA", "desligado")
    if fam == "pacman":
        return ("OK", "repositório multilib ligado") if _multilib_arch() else \
            ("INFO", "ligue o [multilib] em /etc/pacman.conf")
    return "OK", "já vem pronto nesta distribuição"


# prefixo do arquivo .json do driver Vulkan de cada fabricante (Mesa e drivers proprietários)
VK_ICD = {"intel": ("intel",), "amd": ("radeon", "amd"), "nvidia": ("nvidia", "nouveau")}
NOME_GPU = {"intel": "Intel", "amd": "AMD", "nvidia": "NVIDIA"}


def _ck_vulkan():
    icds = _icds()
    if not icds:
        return "FALTA", "nenhum driver Vulkan"
    gpus = [g for g in _gpus() if g["vendor"] in VK_ICD]
    vendors = [g["vendor"] for g in gpus]
    # placa NVIDIA com o driver da NVIDIA só funciona com o Vulkan da própria NVIDIA (o nouveau da Mesa não serve)
    sem = [g["vendor"] for g in gpus
           if not any(i.startswith(("nvidia",) if g.get("driver") == "nvidia" else VK_ICD[g["vendor"]]) for i in icds)]
    sem = list(dict.fromkeys(sem))
    if sem:
        return "FALTA", "sem Vulkan para a placa " + ", ".join(NOME_GPU[v] for v in sem)
    det = ", ".join(NOME_GPU[v] for v in dict.fromkeys(vendors)) if vendors else "instalado"
    if lx.familia() == "apt" and _i386_ligado() and not any(g["vendor"] == "nvidia" and g["driver"] == "nvidia"
                                                            for g in _gpus()):
        if not lx.instalado("mesa-vulkan-drivers:i386"):
            return "FALTA", "falta a versão 32 bits"
    return "OK", det


def _ck_steam():
    if lx.tem("steam") or "com.valvesoftware.Steam" in _flatpaks() or os.path.exists("/snap/bin/steam"):
        return "OK", "instalada"
    if not pacotes("steam", lx.familia()):
        return "FALTA", "não instalada (vai pelo Flathub)"
    return "FALTA", "não instalada"


def _ck_proton():
    pastas = []
    for base in ("~/.steam/steam", "~/.local/share/Steam", "~/.var/app/com.valvesoftware.Steam/data/Steam"):
        pastas += glob.glob(os.path.join(os.path.expanduser(base), "steamapps", "common", "Proton*"))
    if pastas:
        nomes = sorted({os.path.basename(p) for p in pastas})
        return "OK", ", ".join(nomes[-2:])
    return "INFO", "vem com a Steam"


def _ck_wine():
    if not lx.tem("wine"):
        return "FALTA", "não instalado"
    ver = _versao(["wine", "--version"])
    if lx.familia() == "apt" and not lx.instalado("wine32:i386"):
        return "FALTA", f"{ver} sem suporte a jogos 32 bits"
    return "OK", ver or "instalado"


def _ck_bin(prog: str, flatpak: str | None = None):
    def f():
        if lx.tem(prog) or (flatpak and flatpak in _flatpaks()):
            return "OK", "instalado"
        cid = next((k for k, v in ALTERNATIVA_FLATPAK.items() if v == flatpak), None)
        if cid and not pacotes(cid, lx.familia()):
            return "FALTA", "não instalado (vai pelo Flathub)"
        return "FALTA", "não instalado"
    return f


def _ck_flatpak(cid: str):
    def f():
        if FLATPAK[cid] in _flatpaks():
            return "OK", "instalado (Flatpak)"
        return "FALTA", "não instalado"
    return f


def _ck_video():
    gs = _gpus()
    if not gs:
        return "INFO", "placa de vídeo não identificada"
    partes = []
    st = "OK"
    for g in gs:
        nome = {"intel": "Intel", "amd": "AMD", "nvidia": "NVIDIA"}.get(g["vendor"], g["vendor"])
        partes.append(f"{nome} ({g['driver'] or 'sem driver'})")
        if g["vendor"] == "nvidia" and g["driver"] != "nvidia":
            st = "DESATUALIZADO"
        if not g["driver"]:
            st = "FALTA"
    return st, ", ".join(partes)


COMPONENTES: list[dict] = [
    {"id": "video", "grupo": "Base", "nome": "Driver de vídeo", "check": _ck_video, "tipo": "info",
     "desc": "Intel e AMD já vêm com o driver livre (Mesa), o melhor para jogos. Placa NVIDIA precisa do driver da "
             "NVIDIA: instale pela tela Drivers."},
    {"id": "i386", "grupo": "Base", "nome": "Suporte a programas de 32 bits", "check": _ck_i386, "ordem": 0,
     "desc": "A Steam e boa parte dos jogos de Windows (principalmente os mais antigos) são de 32 bits. Sem isso, "
             "Steam e Wine nem instalam. Não muda nada no resto do sistema."},
    {"id": "vulkan", "grupo": "Base", "nome": "Vulkan (DirectX dos jogos de Windows)", "check": _ck_vulkan, "ordem": 1,
     "desc": "O Proton e o Wine traduzem o DirectX dos jogos de Windows para Vulkan (DXVK/VKD3D). Sem o Vulkan, jogos "
             "de DirectX 9 a 12 não abrem ou ficam lentíssimos."},
    {"id": "steam", "grupo": "Lojas", "nome": "Steam", "check": _ck_steam, "ordem": 2,
     "desc": "Loja da Valve. Com o Proton (já incluso), roda a maioria dos jogos de Windows: veja a nota de cada jogo em "
             "protondb.com. Ao abrir pela primeira vez, a Steam mostra o contrato de uso dela."},
    {"id": "proton", "grupo": "Lojas", "nome": "Proton (jogos de Windows na Steam)", "check": _ck_proton, "tipo": "info",
     "desc": "Vem com a Steam. Para jogos sem selo de compatível: Steam > Configurações > Compatibilidade > "
             "'Ativar o Steam Play para todos os outros títulos'."},
    {"id": "wine", "grupo": "Qualquer jogo", "nome": "Wine (abre programas e jogos .exe)", "check": _ck_wine, "ordem": 3,
     "desc": "Roda instaladores e jogos de Windows fora da Steam, de qualquer origem: clique com o botão direito no "
             ".exe > Abrir com > Wine. Inclui o suporte a jogos de 32 bits."},
    {"id": "winetricks", "grupo": "Qualquer jogo", "nome": "Winetricks", "check": _ck_bin("winetricks"), "ordem": 4,
     "desc": "Instala dentro do Wine o que o jogo pedir (Visual C++, DirectX antigo, .NET, fontes), igual à tela "
             "Jogos do Windows."},
    {"id": "lutris", "grupo": "Qualquer jogo", "nome": "Lutris", "check": _ck_bin("lutris", "net.lutris.Lutris"), "ordem": 5,
     "desc": "Central de jogos: GOG, Epic, Battle.net, EA, Ubisoft, emuladores e qualquer jogo avulso (.exe) com "
             "a versão certa do Wine para cada um."},
    {"id": "gamemode", "grupo": "Desempenho", "nome": "GameMode", "check": _ck_bin("gamemoded"), "ordem": 6,
     "desc": "Enquanto o jogo roda, o processador vai para o máximo e o sistema dá prioridade a ele; ao fechar, volta "
             "tudo ao normal. Na Steam: opções de inicialização do jogo > gamemoderun %command%."},
    {"id": "mangohud", "grupo": "Desempenho", "nome": "MangoHud (FPS na tela)", "check": _ck_bin("mangohud"), "ordem": 7,
     "opcional": True,
     "desc": "Mostra FPS, uso e temperatura do processador e da placa de vídeo por cima do jogo. "
             "Na Steam: opções de inicialização > mangohud %command%."},
    {"id": "heroic", "grupo": "Lojas", "nome": "Heroic (Epic Games, GOG e Amazon)", "check": _ck_flatpak("heroic"), "ordem": 8,
     "opcional": True, "flatpak": True,
     "desc": "Abre os jogos que você tem na Epic Games (inclusive os grátis da semana), GOG e Amazon Prime Gaming. "
             "Instalado pelo Flathub só para o seu usuário."},
    {"id": "bottles", "grupo": "Qualquer jogo", "nome": "Bottles (programas de Windows organizados)",
     "check": _ck_flatpak("bottles"), "ordem": 9, "opcional": True, "flatpak": True,
     "desc": "Cria 'garrafas' separadas do Wine, uma para cada jogo ou programa, com tudo configurado. "
             "Instalado pelo Flathub só para o seu usuário."},
]
POR_ID = {c["id"]: c for c in COMPONENTES}


def _instalavel(c: dict, st: str) -> bool:
    if c.get("tipo") == "info" or st == "INFO":
        return False
    fam = lx.familia()
    if c["id"] == "i386":
        return fam == "apt"
    if c.get("flatpak"):
        return lx.tem("flatpak") or fam in ("apt", "dnf", "pacman")
    if c["id"] in ALTERNATIVA_FLATPAK and not pacotes(c["id"], fam):
        return lx.tem("flatpak") or fam in ("apt", "dnf", "pacman")  # pelo Flathub
    return bool(pacotes(c["id"], fam)) and not _fora_do_repositorio(c["id"], fam)


def verificar() -> list[dict]:
    out = []
    for c in COMPONENTES:
        try:
            st, det = c["check"]()
        except Exception as ex:
            st, det = "INFO", f"não foi possível verificar: {ex}"
        inst = st != "OK" and _instalavel(c, st)
        if st in ("FALTA", "DESATUALIZADO") and not inst and c.get("tipo") != "info":
            det += " · não está nos repositórios ligados desta distribuição"
        out.append({"id": c["id"], "nome": c["nome"] + ("  (Flatpak)" if c.get("flatpak") else ""), "grupo": c["grupo"],
                    "status": st, "detalhe": det, "desc": c["desc"], "opcional": c.get("opcional", False),
                    "instalavel": inst})
    return out


# --------------------------------------------------------------------------- instalação

def _rodar_usuario(args: list[str]) -> None:
    """Comando como o próprio usuário (Flatpak --user), com o andamento no log."""
    args = [lx.onde(args[0]) or args[0], *args[1:]]
    p = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                         errors="replace", env=dict(os.environ, LANG="C.UTF-8"))
    assert p.stdout is not None
    ultima = ""
    for ln in p.stdout:
        ln = ln.strip()
        if ln and "%" not in ln[-6:]:  # não poluir o log com a barra de progresso
            ultima = ln
            dp.log("  " + ln[:200])
    rc = p.wait()
    if rc != 0:
        raise RuntimeError(f"{' '.join(args[:3])} falhou (código {rc}): {ultima[:160]}")


def _garantir_flatpak() -> None:
    if not lx.tem("flatpak"):
        dp.log("  instalando o Flatpak (repositório oficial)...")
        lx.RAIZ.pedir("pacotes", acao="instalar", nomes=["flatpak"], gerenciador=lx.familia())
    _rodar_usuario(["flatpak", "remote-add", "--user", "--if-not-exists", "flathub", FLATHUB])


def _instalar_flatpak(app: str) -> None:
    _garantir_flatpak()
    _rodar_usuario(["flatpak", "install", "--user", "-y", "--noninteractive", "flathub", app])


def instalar_um(cid: str) -> tuple[bool, bool, str]:
    c = POR_ID[cid]
    fam = lx.familia()
    if c.get("tipo") == "info":
        return False, False, "não instalável por aqui"
    if cid == "i386":
        if fam != "apt":
            return False, False, "nesta distribuição, ligue o suporte a 32 bits pelo gerenciador de pacotes"
        if not _i386_ligado():
            lx.RAIZ.pedir("comando", id="i386_ligar")
        return _i386_ligado(), False, "suporte a 32 bits ligado"
    if c.get("flatpak"):
        _instalar_flatpak(FLATPAK[cid])
        return FLATPAK[cid] in _flatpaks(), False, "instalado pelo Flathub"
    nomes = pacotes(cid, fam)
    if cid in ALTERNATIVA_FLATPAK and not nomes:
        app = ALTERNATIVA_FLATPAK[cid]
        _instalar_flatpak(app)
        return app in _flatpaks(), False, "instalado pelo Flathub (não está nos repositórios ligados)"
    if not nomes or _fora_do_repositorio(cid, fam):
        return False, False, "pacote não disponível nos repositórios ligados desta distribuição"
    if fam == "apt" and (cid in PRECISA_I386 or any(n.endswith(":i386") for n in nomes)) and not _i386_ligado():
        dp.log("  ligando o suporte a 32 bits (necessário)...")
        lx.RAIZ.pedir("comando", id="i386_ligar")
        nomes = pacotes(cid, fam)
    lx.RAIZ.pedir("pacotes", acao="instalar", nomes=nomes, gerenciador=fam)
    st, det = c["check"]()
    return st == "OK", False, "instalado" if st == "OK" else f"instalado, mas a verificação diz: {det}"


def instalar(ids: list[str], progresso=None) -> dict:
    ids = sorted(ids, key=lambda i: POR_ID[i].get("ordem", 99))  # 32 bits antes de Steam/Wine
    res = {"ok": [], "falha": [], "reboot": False}
    for n, cid in enumerate(ids, 1):
        c = POR_ID[cid]
        if progresso:
            progresso(n, len(ids), c["nome"])
        dp.log(f"\n[{n}/{len(ids)}] {c['nome']}")
        try:
            ok, rb, msg = instalar_um(cid)
        except lx.SemPermissao as ex:
            ok, rb, msg = False, False, str(ex)
            dp.log("  FALHOU: " + msg)
            res["falha"].append((c["nome"], msg))
            for resto in ids[n:]:  # sem senha, nenhum dos próximos vai conseguir
                res["falha"].append((POR_ID[resto]["nome"], msg))
            break
        except Exception as ex:
            ok, rb, msg = False, False, str(ex)
        dp.log(("  OK: " if ok else "  FALHOU: ") + msg)
        res["ok" if ok else "falha"].append((c["nome"], msg))
        res["reboot"] = res["reboot"] or rb
    return res


def pendentes(itens: list[dict]) -> list[str]:
    """O que o botão 'Instalar o que falta' instala (opcionais ficam de fora)."""
    return [i["id"] for i in itens if i["status"] in ("FALTA", "DESATUALIZADO") and i["instalavel"] and not i["opcional"]]
