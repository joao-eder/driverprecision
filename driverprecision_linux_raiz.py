"""
Auxiliar de administrador do DriverPrecision no Linux.

A janela roda como usuário comum. O que precisa de root passa por este processo, aberto UMA vez
pelo pkexec (a senha é pedida pela janela do próprio sistema). Ele só faz o que está nas listas abaixo:
- grava/apaga apenas os arquivos de ARQUIVOS (todos do próprio programa, "zz-driverprecision...");
- muda apenas as chaves de kernel de SYSCTL;
- usa systemctl só nas unidades de UNIDADES;
- instala/remove só os pacotes de PACOTES, dos repositórios oficiais já configurados no sistema;
- roda só os comandos fixos de COMANDOS.
Qualquer outro pedido é recusado. Só usa a biblioteca padrão do Python (roda com python -I).

Protocolo: uma linha JSON por pedido {"op": ..., ...}; respostas {"log": texto} (andamento)
e, no fim, {"ok": true, "saida": texto} ou {"ok": false, "erro": texto}.
"""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys

ARQUIVOS = {
    "/etc/systemd/logind.conf.d/zz-driverprecision-tampa.conf",
    "/etc/systemd/logind.conf.d/zz-driverprecision-botoes.conf",
    "/etc/sysctl.d/zz-driverprecision-split-lock.conf",
    "/etc/sysctl.d/zz-driverprecision-map-count.conf",
    "/etc/sysctl.d/zz-driverprecision-zram.conf",
    "/etc/NetworkManager/conf.d/zz-driverprecision-wifi.conf",
    "/etc/udev/rules.d/zz-driverprecision-usb.rules",
    "/etc/systemd/zram-generator.conf.d/zz-driverprecision.conf",
    "/etc/opt/chrome/policies/managed/driverprecision.json",
    "/etc/chromium/policies/managed/driverprecision.json",
    "/etc/chromium-browser/policies/managed/driverprecision.json",
    "/etc/apt/apt.conf.d/zz-driverprecision-atualizacoes",
}
# pastas que podem ser criadas para receber um desses arquivos (nunca apagadas)
PASTAS = {os.path.dirname(a) for a in ARQUIVOS}

SYSCTL = {"kernel.split_lock_mitigate", "vm.max_map_count", "vm.swappiness", "vm.page-cluster",
          "vm.watermark_boost_factor", "vm.watermark_scale_factor"}

UNIDADES = {"fstrim.timer", "systemd-oomd.service", "NetworkManager.service", "cups.service", "firewalld.service",
            "systemd-resolved.service"}
ACOES_SYSTEMCTL = {"enable", "disable", "start", "stop", "restart", "reload", "enable --now", "disable --now"}

# nomes exatos de pacotes dos repositórios oficiais (apt, dnf e pacman)
PACOTES = {
    # otimização
    "systemd-zram-generator", "zram-generator", "zram-generator-defaults",
    # jogos
    "steam-installer", "steam", "steam-devices",
    "mesa-vulkan-drivers", "mesa-vulkan-drivers:i386", "vulkan-intel", "vulkan-radeon", "lib32-vulkan-intel",
    "lib32-vulkan-radeon", "vulkan-icd-loader", "lib32-vulkan-icd-loader", "vulkan-loader", "vulkan-loader.i686",
    "mesa-vulkan-drivers.i686",
    "wine", "wine64", "wine32:i386", "winetricks", "lutris", "gamemode", "lib32-gamemode", "gamemode.i686",
    "libgamemode0:i386", "mangohud", "lib32-mangohud", "flatpak",
    # drivers (o pacote exato do driver NVIDIA é validado à parte, ver _pacote_driver)
    "ubuntu-drivers-common",
}
# drivers adicionais recomendados pelo ubuntu-drivers: nvidia-driver-XXX(-open|-server), bcmwl-kernel-source etc.
RX_DRIVER = re.compile(r"^(nvidia-driver-\d{3}(-open|-server|-server-open)?|bcmwl-kernel-source|broadcom-sta-dkms|"
                       r"firmware-b43-installer|intel-microcode|amd64-microcode)$")

# "?" no início: o passo pode falhar sem interromper (ex.: fila de impressão já vazia)
COMANDOS: dict[str, list[list[str]]] = {
    "udev_recarregar": [["udevadm", "control", "--reload"]],
    "nm_recarregar": [["systemctl", "reload", "NetworkManager.service"]],
    "systemd_recarregar": [["systemctl", "daemon-reload"]],
    "dns_limpar": [["resolvectl", "flush-caches"]],
    "ufw_ligar": [["ufw", "--force", "enable"]],
    "ufw_desligar": [["ufw", "disable"]],
    "i386_ligar": [["dpkg", "--add-architecture", "i386"], ["apt-get", "update"]],
    "apt_atualizar_lista": [["apt-get", "update"]],
    "apt_limpar": [["apt-get", "clean"]],
    "apt_reparar": [["dpkg", "--configure", "-a"], ["apt-get", "-f", "install", "-y"]],
    "diario_limpar": [["journalctl", "--vacuum-size=300M"]],
    "impressao_limpar": [["?cancel", "-a", "-x"], ["systemctl", "restart", "cups.service"]],
    "rede_reiniciar": [["systemctl", "restart", "NetworkManager.service"]],
}

AMBIENTE = {"PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin", "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8",
            "DEBIAN_FRONTEND": "noninteractive", "APT_LISTCHANGES_FRONTEND": "none", "NEEDRESTART_MODE": "a"}


class Recusado(Exception):
    pass


def _rodar(args: list[str], log, timeout: int = 3600) -> str:
    """Executa e repassa cada linha da saída para o log. Erro se o código de saída não for 0."""
    if shutil.which(args[0], path=AMBIENTE["PATH"]) is None:
        raise RuntimeError(f"comando não encontrado: {args[0]}")
    p = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         env=AMBIENTE, text=True, errors="replace")
    linhas = []
    assert p.stdout is not None
    for ln in p.stdout:
        ln = ln.rstrip()
        if ln:
            linhas.append(ln)
            log(ln)
    rc = p.wait(timeout=timeout)
    saida = "\n".join(linhas[-40:])
    if rc != 0:
        raise RuntimeError(f"{' '.join(args[:3])} terminou com código {rc}: " + (linhas[-1] if linhas else ""))
    return saida


def _gravar(caminho: str, conteudo: str) -> str:
    if caminho not in ARQUIVOS:
        raise Recusado(f"arquivo fora da lista permitida: {caminho}")
    pasta = os.path.dirname(caminho)
    os.makedirs(pasta, mode=0o755, exist_ok=True)
    tmp = caminho + ".dp-tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(conteudo)
        f.flush()
        os.fsync(f.fileno())
    os.chmod(tmp, 0o644)
    os.replace(tmp, caminho)
    return "gravado"


def _apagar(caminho: str) -> str:
    if caminho not in ARQUIVOS:
        raise Recusado(f"arquivo fora da lista permitida: {caminho}")
    try:
        os.remove(caminho)
        return "apagado"
    except FileNotFoundError:
        return "já não existia"


def _sysctl(chave: str, valor) -> str:
    if chave not in SYSCTL:
        raise Recusado(f"chave fora da lista permitida: {chave}")
    v = str(valor)
    if not re.fullmatch(r"-?\d{1,12}", v):
        raise Recusado("valor inválido")
    with open("/proc/sys/" + chave.replace(".", "/"), "w") as f:
        f.write(v)
    return "gravado"


def _systemctl(acao: str, unidade: str, log) -> str:
    if acao not in ACOES_SYSTEMCTL or unidade not in UNIDADES:
        raise Recusado(f"systemctl {acao} {unidade} não permitido")
    return _rodar(["systemctl", *acao.split(), unidade], log, 300)


def pacote_permitido(nome: str) -> bool:
    return nome in PACOTES or bool(RX_DRIVER.match(nome))


def _pacotes(acao: str, nomes: list[str], gerenciador: str, log) -> str:
    if acao not in ("instalar", "remover") or not nomes or not all(isinstance(n, str) and pacote_permitido(n) for n in nomes):
        raise Recusado(f"pacotes não permitidos: {nomes}")
    if gerenciador == "apt":
        lock = ["-o", "DPkg::Lock::Timeout=600"]
        if acao == "instalar":
            try:
                return _rodar(["apt-get", *lock, "install", "-y", *nomes], log)
            except RuntimeError:
                log("Atualizando a lista de pacotes e tentando de novo...")
                _rodar(["apt-get", *lock, "update"], log)
                return _rodar(["apt-get", *lock, "install", "-y", *nomes], log)
        # só remove o que o próprio programa instalou: purge apaga também a configuração que o pacote trouxe
        return _rodar(["apt-get", *lock, "purge", "-y", *nomes], log)
    if gerenciador == "dnf":
        return _rodar(["dnf", "install" if acao == "instalar" else "remove", "-y", *nomes], log)
    if gerenciador == "pacman":
        if acao == "instalar":
            return _rodar(["pacman", "-S", "--needed", "--noconfirm", *nomes], log)
        return _rodar(["pacman", "-Rn", "--noconfirm", *nomes], log)
    raise Recusado(f"gerenciador de pacotes não suportado: {gerenciador}")


RX_UBUNTU_DRIVER = re.compile(r"^nvidia:\d{3}(-open|-server|-server-open)?$")


def _driver_ubuntu(spec: str, log) -> str:
    """Driver NVIDIA pelo ubuntu-drivers: escolhe o módulo já assinado pela Canonical (funciona com Inicialização
    Segura). --no-oem: nunca adiciona repositório extra de fabricante."""
    if not RX_UBUNTU_DRIVER.match(spec):
        raise Recusado(f"driver não permitido: {spec}")
    return _rodar(["ubuntu-drivers", "install", "--no-oem", spec], log)


def _comando(cid: str, log) -> str:
    if cid not in COMANDOS:
        raise Recusado(f"comando não permitido: {cid}")
    saida = ""
    for c in COMANDOS[cid]:
        if c[0].startswith("?"):
            try:
                saida = _rodar([c[0][1:], *c[1:]], log)
            except RuntimeError as ex:
                log(f"  (sem efeito: {ex})")
        else:
            saida = _rodar(c, log)
    return saida


def executar(pedido: dict, log=lambda _m: None) -> str:
    """Executa um pedido já validado. Usado pelo processo auxiliar e direto quando o programa já é root."""
    op = pedido.get("op")
    if op == "gravar":
        return _gravar(str(pedido["caminho"]), str(pedido["conteudo"]))
    if op == "apagar":
        return _apagar(str(pedido["caminho"]))
    if op == "sysctl":
        return _sysctl(str(pedido["chave"]), pedido["valor"])
    if op == "systemctl":
        return _systemctl(str(pedido["acao"]), str(pedido["unidade"]), log)
    if op == "pacotes":
        return _pacotes(str(pedido["acao"]), list(pedido["nomes"]), str(pedido["gerenciador"]), log)
    if op == "driver_ubuntu":
        return _driver_ubuntu(str(pedido["spec"]), log)
    if op == "comando":
        return _comando(str(pedido["id"]), log)
    if op == "ping":
        return "ok"
    raise Recusado(f"operação desconhecida: {op}")


def servir(entrada=None, saida=None) -> int:
    """Laço do processo auxiliar: lê pedidos até a janela fechar (fim da entrada)."""
    entrada = entrada or sys.stdin
    saida = saida or sys.stdout
    if os.geteuid() != 0:
        print(json.dumps({"ok": False, "erro": "o auxiliar precisa rodar como root"}), file=saida, flush=True)
        return 1
    os.umask(0o022)

    def enviar(d: dict) -> None:
        saida.write(json.dumps(d, ensure_ascii=False) + "\n")
        saida.flush()

    enviar({"pronto": True})
    for linha in entrada:
        linha = linha.strip()
        if not linha:
            continue
        try:
            pedido = json.loads(linha)
            if not isinstance(pedido, dict):
                raise Recusado("pedido inválido")
            enviar({"ok": True, "saida": executar(pedido, lambda m: enviar({"log": m}))})
        except Recusado as ex:
            enviar({"ok": False, "erro": "recusado: " + str(ex)})
        except Exception as ex:
            enviar({"ok": False, "erro": f"{type(ex).__name__}: {ex}"[:600]})
    return 0


if __name__ == "__main__":
    sys.exit(servir())
