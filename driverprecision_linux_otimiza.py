"""
Motor dos ajustes no Linux: telas "Otimização" (jogos) e "Escritório". Mesma interface do motor do Windows
(AJUSTES, POR_ID, do_perfil, listar, aplicar, desfazer, aplicados, ambiente, bloqueado).

Regras:
- O programa nunca edita arquivo do sistema: cria os PRÓPRIOS arquivos ("zz-driverprecision...", lidos por último para que o ajuste valha) nas pastas
  de configuração extra (conf.d). Desfazer apaga o arquivo e devolve o valor que estava antes.
- Antes de aplicar, o estado original de cada parte vai para um backup em JSON; aplicar duas vezes não
  sobrescreve o original. Se algo falhar no meio, o que já tinha sido feito é desfeito na hora.
- Cada ajuste descobre se serve para ESTE PC (notebook, Wi-Fi, GNOME, perfis de energia, pacotes...).

Partes ("faz"): arquivo, sysctl, gsettings, systemctl, pacote, perfil de energia, comando fixo.
Conferências ("checa"; se não houver, valem as partes): as mesmas, mais logind e NetworkManager (lidos dos
arquivos, então o estado já aparece certo antes de reiniciar).
"""
from __future__ import annotations

import json
import os
import time

import driverprecision as dp
import driverprecision_linux as lx

BACKUP = dp.BASE / "otimizacao_backup.json"
RAIZ = lx.RAIZ

LOGIND_TAMPA = "/etc/systemd/logind.conf.d/zz-driverprecision-tampa.conf"
LOGIND_BOTOES = "/etc/systemd/logind.conf.d/zz-driverprecision-botoes.conf"
SYSCTL_SPLIT = "/etc/sysctl.d/zz-driverprecision-split-lock.conf"
SYSCTL_MAP = "/etc/sysctl.d/zz-driverprecision-map-count.conf"
SYSCTL_ZRAM = "/etc/sysctl.d/zz-driverprecision-zram.conf"
# o NetworkManager lê conf.d em ordem alfabética e o último vence: "zz" fica depois do default-wifi-powersave-on.conf
NM_WIFI = "/etc/NetworkManager/conf.d/zz-driverprecision-wifi.conf"
UDEV_USB = "/etc/udev/rules.d/zz-driverprecision-usb.rules"
ZRAM_CONF = "/etc/systemd/zram-generator.conf.d/zz-driverprecision.conf"
APT_AUTO = "/etc/apt/apt.conf.d/zz-driverprecision-atualizacoes"
CHROME_POL = {"google-chrome": "/etc/opt/chrome/policies/managed/driverprecision.json",
              "chromium": "/etc/chromium/policies/managed/driverprecision.json",
              "chromium-browser": "/etc/chromium-browser/policies/managed/driverprecision.json"}

CAB = "# Criado pelo DriverPrecision. Para desfazer, use o programa (ou apague este arquivo).\n"
PWR = "org.gnome.settings-daemon.plugins.power"
MAP_COUNT = 1048576  # valor adotado por Ubuntu, Fedora e Arch (o SteamOS usa ainda mais)


# --------------------------------------------------------------------------- requisitos (cada PC)

def _gnome(*chaves: tuple[str, str]):
    """Requisito: sessão GNOME (ou derivada) com as chaves existentes."""
    def f() -> bool:
        return lx.desktop() in lx.GNOME_LIKE and lx.tem("gsettings") and all(lx.gs_tem(s, k) for s, k in chaves)
    return f


def _req_gnome() -> str:
    d = lx.desktop()
    if lx.usuario_via_sudo():
        return "abra o DriverPrecision sem sudo: esta é uma configuração do seu usuário"
    if d in lx.GNOME_LIKE:
        return "configuração não encontrada nesta versão do GNOME"
    return f"no {lx.nome_desktop()}, ajuste isso nas Configurações do sistema (este ajuste é para o GNOME)"


def _logind_vale() -> bool:
    """O logind decide sozinho? No KDE e no Xfce, o gerenciador de energia da área de trabalho assume os botões e a tampa."""
    return lx.desktop() not in ("kde", "xfce", "mate", "cinnamon", "lxqt")


def _req_logind() -> str:
    return f"no {lx.nome_desktop()}, a tampa e os botões são configurados em Configurações > Energia"


def _tem_chrome() -> list[str]:
    return [n for n in CHROME_POL if lx.tem(n) or os.path.exists(f"/opt/google/chrome/{n}") or
            (n == "google-chrome" and os.path.exists("/opt/google/chrome/chrome"))]


def _zram_ativo() -> bool:
    return "/dev/zram" in (lx.ler("/proc/swaps") or "")


def _pacote_zram() -> str:
    return {"apt": "systemd-zram-generator", "dnf": "zram-generator", "pacman": "zram-generator"}.get(lx.familia(), "")


def _req_zram() -> bool:
    return bool(_pacote_zram()) and (_zram_ativo() or lx.disponivel(_pacote_zram()) or lx.instalado(_pacote_zram()))


def _tem_ufw() -> bool:
    return lx.tem("ufw")


def _ufw_ligado() -> bool:
    txt = lx.ler("/etc/ufw/ufw.conf") or ""
    return any(ln.strip().lower() in ("enabled=yes", 'enabled="yes"') for ln in txt.splitlines())


# --------------------------------------------------------------------------- conteúdo dos arquivos

def _logind(**chaves: str) -> str:
    return CAB + "[Login]\n" + "".join(f"{k}={v}\n" for k, v in chaves.items())


def _sysctl_txt(pares: list[tuple[str, int]]) -> str:
    return CAB + "".join(f"{k} = {v}\n" for k, v in pares)


ZRAM_SYSCTL = [("vm.swappiness", 180), ("vm.page-cluster", 0), ("vm.watermark_boost_factor", 0),
               ("vm.watermark_scale_factor", 125)]
CHROME_JSON = json.dumps({"HighEfficiencyModeEnabled": True, "MemorySaverModeSavings": 1}, indent=2) + "\n"


# --------------------------------------------------------------------------- ajustes

ESC = ("escritorio",)
AMBOS = ("jogos", "escritorio")
CAT_ENERGIA = "Tampa, botões e tela"

AJUSTES: list[dict] = [
    # ---- Tampa, botões e tela
    {"id": "tampa_nada", "perfis": AMBOS, "cat": CAT_ENERGIA, "nome": "Fechar a tampa não suspende nem desliga",
     "risco": "baixo", "reboot": True,
     "aplica_se": lambda: lx.tem_bateria() and _logind_vale(),
     "requisito_fn": lambda: "só para notebook" if not lx.tem_bateria() else _req_logind(),
     # HandleLidSwitchDocked já vem "ignore"; conferir só as duas que mudam (senão um PC de fábrica apareceria "Parcial")
     "checa": [{"logind": "HandleLidSwitch", "valor": "ignore"}, {"logind": "HandleLidSwitchExternalPower", "valor": "ignore"}],
     "faz": [{"arquivo": LOGIND_TAMPA, "conteudo": _logind(HandleLidSwitch="ignore", HandleLidSwitchExternalPower="ignore",
                                                           HandleLidSwitchDocked="ignore")}],
     "desc": "Ao fechar ou baixar a tampa, o notebook continua ligado: programas, downloads, VPN, chamada e monitor externo "
             "seguem funcionando. Vale na bateria e na tomada. Para suspender, use o menu do sistema (canto superior direito). "
             "Passa a valer depois de reiniciar."},
    {"id": "botoes_nada", "perfis": AMBOS, "cat": CAT_ENERGIA, "nome": "Botão de energia e de suspensão não fazem nada",
     "risco": "baixo", "recomendado": False, "reboot": True,
     "aplica_se": lambda: _logind_vale(), "requisito_fn": _req_logind,
     "checa": [{"logind": "HandlePowerKey", "valor": "ignore"}, {"logind": "HandleSuspendKey", "valor": "ignore"},
               {"gs_se_gnome": (PWR, "power-button-action"), "valor": "'nothing'"}],
     "faz": [{"arquivo": LOGIND_BOTOES, "conteudo": _logind(HandlePowerKey="ignore", HandleSuspendKey="ignore",
                                                            HandleHibernateKey="ignore")},
             {"gs_se_gnome": (PWR, "power-button-action"), "valor": "'nothing'"}],
     "desc": "Um toque sem querer no botão de energia (ou na tecla de suspender) não derruba o jogo, a chamada ou o trabalho. "
             "Para desligar, use o menu do sistema. Se o PC travar, segurar o botão por uns 5 segundos continua desligando."},
    {"id": "tela_sempre", "perfis": AMBOS, "cat": CAT_ENERGIA, "nome": "Tela e PC nunca apagam nem suspendem sozinhos",
     "risco": "baixo", "recomendado": False,
     "aplica_se": _gnome(("org.gnome.desktop.session", "idle-delay"), (PWR, "sleep-inactive-ac-type"),
                         (PWR, "sleep-inactive-battery-type")),
     "requisito_fn": _req_gnome,
     "faz": [{"gs": ("org.gnome.desktop.session", "idle-delay"), "valor": "uint32 0"},
             {"gs": (PWR, "sleep-inactive-ac-type"), "valor": "'nothing'"},
             {"gs": (PWR, "sleep-inactive-battery-type"), "valor": "'nothing'"}],
     "desc": "Downloads, renderizações, partidas e chamadas não são interrompidos por inatividade, nem na bateria. "
             "Gasta mais energia, e a tela também deixa de bloquear sozinha: use Super + L para bloquear."},

    # ---- Energia e CPU
    {"id": "perfil_desempenho", "cat": "Energia e CPU", "nome": "Perfil de energia Desempenho", "risco": "baixo",
     "aplica_se": lambda: "performance" in lx.perfis_energia(),
     "requisito_fn": lambda: ("este PC não oferece o perfil Desempenho" if lx.tem("powerprofilesctl")
                              else "o sistema não usa perfis de energia (power-profiles-daemon)"),
     "faz": [{"perfil": "performance"}],
     "desc": "O processador e a placa de vídeo integrada trabalham na frequência mais alta, sem economizar. "
             "Mais FPS e menos travadinhas; na bateria, ela dura menos e o notebook esquenta mais. "
             "É o mesmo que escolher 'Desempenho' no menu de energia do sistema."},
    {"id": "split_lock", "cat": "Energia e CPU", "nome": "Sem freio de 'split lock' nos jogos do Windows", "risco": "baixo",
     "aplica_se": lambda: lx.sysctl_existe("kernel.split_lock_mitigate"),
     "requisito": "este processador ou kernel não tem esse freio",
     "faz": [{"sysctl": "kernel.split_lock_mitigate", "valor": 0},
             {"arquivo": SYSCTL_SPLIT, "conteudo": _sysctl_txt([("kernel.split_lock_mitigate", 0)])}],
     "desc": "Alguns jogos feitos para Windows (rodando pelo Proton/Wine) fazem um tipo de acesso à memória que o Linux "
             "'castiga' com pausas de propósito, causando quedas fortes de FPS. Tira esse castigo, como o Steam Deck faz. "
             "Só importa em PC compartilhado com programas maliciosos, o que não é o caso de um PC pessoal."},
    {"id": "max_map_count", "cat": "Energia e CPU", "nome": "Limite de memória mapeada alto (jogos grandes)", "risco": "baixo",
     "aplica_se": lambda: lx.sysctl_existe("vm.max_map_count"),
     "checa": [{"sysctl": "vm.max_map_count", "valor": MAP_COUNT, "minimo": True}],
     "faz": [{"sysctl": "vm.max_map_count", "valor": MAP_COUNT, "minimo": True},
             {"arquivo": SYSCTL_MAP, "conteudo": _sysctl_txt([("vm.max_map_count", MAP_COUNT)])}],
     "desc": "Jogos grandes (ex.: Counter-Strike 2, Hogwarts Legacy, DayZ, Star Citizen) fecham sozinhos ou nem abrem com o "
             "limite antigo de 65 mil. Sobe para 1 milhão, o valor que Ubuntu 24.04, Fedora e Arch já usam de fábrica."},

    # ---- Rede
    {"id": "wifi_power", "perfis": AMBOS, "cat": "Rede", "nome": "Desligar economia de energia do Wi-Fi", "risco": "baixo",
     "reboot": True, "aplica_se": lambda: lx.tem_wifi() and lx.tem_networkmanager(),
     "requisito_fn": lambda: "este PC não tem Wi-Fi" if not lx.tem_wifi() else "o sistema não usa o NetworkManager",
     "checa": [{"nm": ("connection", "wifi.powersave"), "valor": "2"}],
     "faz": [{"arquivo": NM_WIFI, "conteudo": CAB + "[connection]\nwifi.powersave = 2\n"},
             {"comando": "nm_recarregar", "opcional": True}],
     "desc": "Com a economia ligada (padrão do Ubuntu), a placa Wi-Fi 'cochila' entre um pacote e outro: o ping oscila e "
             "chamadas de vídeo engasgam. Gasta um pouco mais de bateria. Vale ao reconectar o Wi-Fi ou reiniciar."},

    # ---- Mouse e teclado
    {"id": "mouse_accel", "cat": "Mouse e teclado", "nome": "Desligar aceleração do mouse", "risco": "baixo",
     "aplica_se": _gnome(("org.gnome.desktop.peripherals.mouse", "accel-profile")), "requisito_fn": _req_gnome,
     "faz": [{"gs": ("org.gnome.desktop.peripherals.mouse", "accel-profile"), "valor": "'flat'"}],
     "desc": "A mira passa a andar exatamente o quanto você move o mouse, sem acelerar com movimentos rápidos. "
             "Essencial em jogos de tiro. Não muda o touchpad."},
    {"id": "usb_suspend", "perfis": AMBOS, "cat": "Mouse e teclado", "nome": "Não suspender portas USB", "risco": "baixo",
     "reboot": True,
     "faz": [{"arquivo": UDEV_USB, "conteudo": CAB + 'ACTION=="add", SUBSYSTEM=="usb", TEST=="power/control", '
                                                    'ATTR{power/control}="on"\n'},
             {"comando": "udev_recarregar", "opcional": True}],
     "desc": "O Linux pode desligar portas USB paradas para economizar. Isso causa mouse/teclado que 'acordam' atrasados, "
             "hub USB-C que some ou monitor do hub que volta errado. Vale depois de reiniciar (ou ao reconectar o aparelho)."},

    # ---- Sistema
    {"id": "animacoes", "perfis": AMBOS, "cat": "Sistema", "nome": "Animações da área de trabalho desligadas", "risco": "baixo",
     "recomendado": False,
     "aplica_se": _gnome(("org.gnome.desktop.interface", "enable-animations")), "requisito_fn": _req_gnome,
     "faz": [{"gs": ("org.gnome.desktop.interface", "enable-animations"), "valor": "false"}],
     "desc": "Janelas abrem e fecham na hora, sem efeito de zoom ou deslize. Em PC mais simples, a área de trabalho "
             "parece bem mais rápida."},

    # ---- Disco
    {"id": "trim", "perfis": AMBOS, "cat": "Disco", "nome": "Garantir TRIM semanal do SSD ligado", "risco": "baixo",
     "aplica_se": lambda: lx.tem_ssd() and lx.unidade_existe("fstrim.timer"),
     "requisito_fn": lambda: "este PC não tem SSD" if not lx.tem_ssd() else "o sistema não tem o fstrim.timer",
     "faz": [{"systemctl": "fstrim.timer"}],
     "desc": "Uma vez por semana o sistema avisa o SSD quais espaços estão livres. Sem isso o SSD fica mais lento com o "
             "tempo. Vem ligado no Ubuntu; alguns 'otimizadores' desligam."},

    # ---- Memória e muitas abas (Escritório)
    {"id": "zram", "perfis": ESC, "cat": "Memória e muitas abas", "nome": "Memória comprimida (zram) ligada", "risco": "baixo",
     "reboot": True, "aplica_se": _req_zram,
     "requisito_fn": lambda: "pacote zram-generator não disponível nesta distribuição",
     "checa": [{"zram": True}],
     "faz": [{"pacote": "zram"},
             {"arquivo": ZRAM_CONF, "conteudo": CAB + "[zram0]\nzram-size = min(ram / 2, 8192)\n"},
             {"arquivo": SYSCTL_ZRAM, "conteudo": _sysctl_txt(ZRAM_SYSCTL)}],
     "desc": "Cria uma área de troca comprimida dentro da própria memória (como Windows, macOS, Fedora e o Steam Deck fazem). "
             "Com muitas abas e planilhas abertas, o PC usa a compressão em vez do disco e não 'congela'. "
             "Instala o zram-generator do repositório oficial. Vale depois de reiniciar."},
    {"id": "oomd", "perfis": ESC, "cat": "Memória e muitas abas", "nome": "Proteção contra travamento por falta de memória",
     "risco": "baixo", "aplica_se": lambda: lx.unidade_existe("systemd-oomd.service"),
     "requisito": "o sistema não tem o systemd-oomd",
     "faz": [{"systemctl": "systemd-oomd.service"}],
     "desc": "Quando a memória acaba, o sistema fecha só o programa que está exagerando (normalmente uma aba ou app), "
             "em vez de o PC inteiro ficar parado por minutos. Vem ligado no Ubuntu 22.04 em diante."},

    # ---- Navegadores
    {"id": "chrome_memoria", "perfis": ESC, "cat": "Navegadores", "nome": "Chrome/Chromium: Economia de memória ligada",
     "risco": "baixo", "aplica_se": lambda: bool(_tem_chrome()), "requisito": "Google Chrome ou Chromium não instalado",
     "faz_fn": lambda: [{"arquivo": CHROME_POL[n], "conteudo": CHROME_JSON} for n in _tem_chrome()],
     "desc": "Abas paradas há algum tempo saem da memória e recarregam quando você clica nelas (nível equilibrado). "
             "Com muitas abas, o PC todo fica mais leve. Enquanto ativo, a opção fica travada nas configurações do navegador "
             "('gerenciado pela organização'); Desfazer devolve o controle. Vale ao reabrir o navegador. "
             "O Chromium instalado como snap não lê essa configuração."},

    # ---- Segurança
    {"id": "firewall", "perfis": ESC, "cat": "Segurança", "nome": "Firewall ligado (ufw)", "risco": "médio",
     "aplica_se": _tem_ufw, "requisito": "o ufw não está instalado",
     "faz": [{"ufw": True}],
     "desc": "Bloqueia conexões que chegam de fora (de outros PCs da rede ou da internet); o que você acessa continua "
             "normal. Vem desligado no Ubuntu. Se você compartilha pastas, usa o KDE Connect/GSConnect ou acessa este PC "
             "por SSH, isso para de funcionar até liberar a porta no ufw."},
    {"id": "atualizacoes_auto", "perfis": ESC, "cat": "Segurança", "nome": "Atualizações de segurança automáticas",
     "risco": "baixo", "aplica_se": lambda: lx.familia() == "apt" and lx.instalado("unattended-upgrades"),
     "requisito": "só no Ubuntu/Debian com o unattended-upgrades instalado",
     "checa": [{"apt": "APT::Periodic::Unattended-Upgrade", "valor": "1"},
               {"apt": "APT::Periodic::Update-Package-Lists", "valor": "1"}],
     "faz": [{"arquivo": APT_AUTO, "conteudo": CAB.replace("#", "//") + 'APT::Periodic::Update-Package-Lists "1";\n'
                                                                     'APT::Periodic::Unattended-Upgrade "1";\n'}],
     "desc": "Correções de segurança são baixadas e instaladas sozinhas todo dia, sem esperar você abrir o "
             "'Atualizações de Software'. Vem ligado no Ubuntu; alguns tutoriais mandam desligar."},
]

ORDEM_CATS = {"jogos": [CAT_ENERGIA, "Energia e CPU", "Rede", "Mouse e teclado", "Sistema", "Disco"],
              "escritorio": [CAT_ENERGIA, "Memória e muitas abas", "Navegadores", "Rede", "Segurança", "Sistema", "Disco",
                             "Mouse e teclado"]}
POR_ID = {a["id"]: a for a in AJUSTES}


# --------------------------------------------------------------------------- partes: conferir, guardar, aplicar, devolver

def _partes(a: dict) -> list[dict]:
    return a["faz_fn"]() if "faz_fn" in a else list(a.get("faz", []))


def _apt_valor(chave: str) -> str | None:
    out = lx.saida(["apt-config", "dump", chave])
    if out is None:
        return None
    for ln in out.splitlines():
        if ln.startswith(chave + " "):
            return ln.split(" ", 1)[1].strip().strip(";").strip('"')
    return None


def _ativo(p: dict) -> bool | None:
    """A parte já está como o ajuste quer? None = não se aplica a este PC (ex.: chave GNOME fora do GNOME)."""
    if "arquivo" in p:
        return lx.ler(p["arquivo"]) == p["conteudo"].strip()
    if "sysctl" in p:
        v = lx.sysctl_ler(p["sysctl"])
        if v is None:
            return None
        return v >= p["valor"] if p.get("minimo") else v == p["valor"]
    if "gs" in p or "gs_se_gnome" in p:
        s, k = p.get("gs") or p["gs_se_gnome"]
        if "gs_se_gnome" in p and not _gnome((s, k))():
            return None
        v = lx.gs_get(s, k)
        return None if v is None else v == p["valor"]
    if "logind" in p:
        return lx.logind_config().get(p["logind"]) == p["valor"]
    if "nm" in p:
        sec, chave = p["nm"]
        return lx.nm_config().get(sec, {}).get(chave, "").strip() == p["valor"]
    if "systemctl" in p:
        en, at = lx.systemctl_estado(p["systemctl"])
        return en == "enabled" and at == "active"
    if "pacote" in p:
        return lx.instalado(_pacote_zram()) if p["pacote"] == "zram" else lx.instalado(p["pacote"])
    if "perfil" in p:
        return lx.perfil_energia() == p["perfil"]
    if "ufw" in p:
        return _ufw_ligado()
    if "zram" in p:
        conf = lx.ler(ZRAM_CONF) is not None or os.path.exists("/etc/systemd/zram-generator.conf") or \
            os.path.exists("/usr/lib/systemd/zram-generator.conf")
        return _zram_ativo() or (lx.instalado(_pacote_zram()) and conf)
    if "apt" in p:
        return _apt_valor(p["apt"]) == p["valor"]
    return None  # comando: não tem estado


def estado(a: dict) -> str:
    checks = a.get("checa") or [p for p in _partes(a) if "comando" not in p]
    vals = [v for v in (_ativo(p) for p in checks) if v is not None]
    if not vals:
        return "N/A"
    if all(vals):
        return "ATIVO"
    return "PARCIAL" if any(vals) else "PADRÃO"


def _guardar(p: dict) -> dict:
    """Estado original de uma parte, para devolver exatamente depois."""
    if "arquivo" in p:
        return {"arquivo": p["arquivo"], "antes": lx.ler_bruto(p["arquivo"])}
    if "sysctl" in p:
        return {"sysctl": p["sysctl"], "antes": lx.sysctl_ler(p["sysctl"])}
    if "gs" in p or "gs_se_gnome" in p:
        s, k = p.get("gs") or p["gs_se_gnome"]
        if "gs_se_gnome" in p and not _gnome((s, k))():
            return {"nada": True}
        return {"gs": [s, k], "antes": lx.gs_get(s, k), "personalizado": lx.gs_personalizado(s, k)}
    if "systemctl" in p:
        en, at = lx.systemctl_estado(p["systemctl"])
        return {"systemctl": p["systemctl"], "habilitado": en == "enabled", "ativo": at == "active"}
    if "pacote" in p:
        nome = _pacote_zram() if p["pacote"] == "zram" else p["pacote"]
        return {"pacote": nome, "tinha": lx.instalado(nome)}
    if "perfil" in p:
        return {"perfil": lx.perfil_energia()}
    if "ufw" in p:
        return {"ufw": _ufw_ligado()}
    return {"nada": True}


def _aplicar_parte(p: dict) -> None:
    if "arquivo" in p:
        RAIZ.pedir("gravar", caminho=p["arquivo"], conteudo=p["conteudo"])
    elif "sysctl" in p:
        atual = lx.sysctl_ler(p["sysctl"])
        if atual is None:
            raise RuntimeError(f"{p['sysctl']} não existe neste kernel")
        if not (p.get("minimo") and atual >= p["valor"]) and atual != p["valor"]:
            RAIZ.pedir("sysctl", chave=p["sysctl"], valor=p["valor"])
    elif "gs" in p or "gs_se_gnome" in p:
        s, k = p.get("gs") or p["gs_se_gnome"]
        if "gs_se_gnome" in p and not _gnome((s, k))():
            return
        lx.gs_set(s, k, p["valor"])
        if lx.gs_get(s, k) != p["valor"]:
            raise RuntimeError(f"o GNOME não aceitou {k}")
    elif "systemctl" in p:
        RAIZ.pedir("systemctl", acao="enable --now", unidade=p["systemctl"])
    elif "pacote" in p:
        nome = _pacote_zram() if p["pacote"] == "zram" else p["pacote"]
        if not lx.instalado(nome):
            dp.log(f"  instalando {nome} (repositório oficial)...")
            RAIZ.pedir("pacotes", acao="instalar", nomes=[nome], gerenciador=lx.familia())
    elif "perfil" in p:
        lx.perfil_energia_definir(p["perfil"])
    elif "ufw" in p:
        if not _ufw_ligado():
            RAIZ.pedir("comando", id="ufw_ligar")
    elif "comando" in p:
        try:
            RAIZ.pedir("comando", id=p["comando"])
        except Exception as ex:
            if not p.get("opcional"):
                raise
            dp.log(f"  (passo opcional {p['comando']} sem efeito: {ex})")


def _devolver(o: dict) -> None:
    if "arquivo" in o:
        if o["antes"] is None:
            RAIZ.pedir("apagar", caminho=o["arquivo"])
        else:
            RAIZ.pedir("gravar", caminho=o["arquivo"], conteudo=o["antes"])
    elif "sysctl" in o:
        if o["antes"] is not None and lx.sysctl_ler(o["sysctl"]) != o["antes"]:
            RAIZ.pedir("sysctl", chave=o["sysctl"], valor=o["antes"])
    elif "gs" in o:
        s, k = o["gs"]
        if o.get("personalizado") is False:
            lx.gs_reset(s, k)
        elif o.get("antes") is not None:
            lx.gs_set(s, k, o["antes"])
    elif "systemctl" in o:
        if not o["habilitado"]:
            RAIZ.pedir("systemctl", acao="disable", unidade=o["systemctl"])
        if not o["ativo"]:
            RAIZ.pedir("systemctl", acao="stop", unidade=o["systemctl"])
    elif "pacote" in o:
        if not o["tinha"] and lx.instalado(o["pacote"]):
            RAIZ.pedir("pacotes", acao="remover", nomes=[o["pacote"]], gerenciador=lx.familia())
    elif "perfil" in o:
        if o["perfil"] and lx.perfil_energia() != o["perfil"]:
            lx.perfil_energia_definir(o["perfil"])
    elif "ufw" in o:
        if not o["ufw"] and _ufw_ligado():
            RAIZ.pedir("comando", id="ufw_desligar")


# --------------------------------------------------------------------------- backup

def _ler_backup() -> dict:
    try:
        d = json.loads(BACKUP.read_text(encoding="utf-8"))
        return d if isinstance(d, dict) else {}
    except (OSError, ValueError):
        return {}


def _salvar_backup(b: dict) -> None:
    BACKUP.parent.mkdir(parents=True, exist_ok=True)
    tmp = BACKUP.with_suffix(".tmp")
    tmp.write_text(json.dumps(b, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, BACKUP)


# --------------------------------------------------------------------------- PC de empresa e requisitos

def ambiente() -> dict:
    return lx.ambiente()


def controlado_pela_ti(a: dict) -> bool:
    """Em PC da empresa, o que mexe no sistema (não nas preferências do usuário) fica com a TI."""
    if a.get("ti") is not None:
        return bool(a["ti"])
    partes = a.get("faz") or (a["faz_fn"]() if "faz_fn" in a else [])
    return any(k in p for p in partes for k in ("arquivo", "sysctl", "systemctl", "pacote", "ufw"))


def bloqueado(a: dict) -> str:
    """Motivo pelo qual o ajuste não pode ser aplicado neste PC ('' = pode)."""
    if a.get("aplica_se") and not a["aplica_se"]():
        if a.get("requisito_fn"):
            return a["requisito_fn"]()
        return a.get("requisito", "não se aplica a este PC")
    amb = ambiente()
    if amb["gerenciado"] and controlado_pela_ti(a):
        return f"PC gerenciado pela empresa ({amb['descricao']}): a TI controla esta configuração"
    return ""


# --------------------------------------------------------------------------- aplicar / desfazer

def aplicar(aid: str) -> str:
    a = POR_ID[aid]
    motivo = bloqueado(a)
    if motivo:
        raise RuntimeError(motivo)
    partes = _partes(a)
    b = _ler_backup()
    primeira = aid not in b
    origs = [_guardar(p) for p in partes]
    if primeira:  # o original fica guardado ANTES de qualquer mudança
        b[aid] = origs
        _salvar_backup(b)
    feitas: list[dict] = []
    try:
        for p, o in zip(partes, origs):
            _aplicar_parte(p)
            feitas.append(o)
    except Exception:
        for o in reversed(feitas):  # volta o que já tinha mudado nesta tentativa
            try:
                _devolver(o)
            except Exception as ex2:
                dp.log(f"  não consegui voltar uma parte: {ex2}")
        if primeira:
            b = _ler_backup()
            b.pop(aid, None)
            _salvar_backup(b)
        raise
    _marca_reinicio(a)
    return "aplicado" + (" - reinicie para valer" if a.get("reboot") else "")


def desfazer(aid: str) -> str:
    a = POR_ID[aid]
    b = _ler_backup()
    origs = b.get(aid)
    if origs is None:
        return "nada a desfazer (não foi aplicado por este programa)"
    falhas = []
    for o in reversed(origs):
        try:
            _devolver(o)
        except Exception as ex:
            falhas.append(str(ex))
    if falhas:
        raise RuntimeError("não foi possível devolver tudo: " + "; ".join(falhas)[:300])
    b = _ler_backup()
    b.pop(aid, None)
    _salvar_backup(b)
    _marca_reinicio(a)
    return "restaurado ao valor original" + (" - reinicie para valer" if a.get("reboot") else "")


# --------------------------------------------------------------------------- reinício pendente

def _arq_reinicio():
    return BACKUP.with_name("otimizacao_reinicio.json")


def ligado_desde() -> float:
    return lx.ligado_desde()


def _marca_reinicio(a: dict) -> None:
    if not a.get("reboot"):
        return
    try:
        d = json.loads(_arq_reinicio().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        d = {}
    d[a["id"]] = time.time()
    try:
        _arq_reinicio().parent.mkdir(parents=True, exist_ok=True)
        _arq_reinicio().write_text(json.dumps(d), encoding="utf-8")
    except OSError:
        pass


def aguardando_reinicio() -> set[str]:
    try:
        d = json.loads(_arq_reinicio().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return set()
    desde = ligado_desde()
    return {k for k, quando in d.items() if quando > desde}


def aplicados() -> list[str]:
    return list(_ler_backup().keys())


def do_perfil(perfil: str | None) -> list[dict]:
    if perfil is None:
        return list(AJUSTES)
    lista = [a for a in AJUSTES if perfil in a.get("perfis", ("jogos",))]
    ordem = ORDEM_CATS.get(perfil, [])
    return sorted(lista, key=lambda a: ordem.index(a["cat"]) if a["cat"] in ordem else len(ordem))


def listar(perfil: str | None = None) -> list[dict]:
    out = []
    pend = aguardando_reinicio()
    nossos = aplicados()
    for a in do_perfil(perfil):
        try:
            bl = bloqueado(a)
        except Exception:
            bl = ""
        try:
            st = estado(a) if not bl or bl.startswith("PC gerenciado") else "N/A"
        except Exception:
            st = "N/A"
        out.append({"id": a["id"], "nome": a["nome"], "cat": a["cat"], "risco": a["risco"], "estado": st,
                    "desc": a["desc"], "reboot": a.get("reboot", False), "seguranca": a.get("seguranca", False),
                    "nosso": a["id"] in nossos, "reiniciar": a["id"] in pend, "bloqueado": bl,
                    "recomendado": a.get("recomendado", True)})
    return out
