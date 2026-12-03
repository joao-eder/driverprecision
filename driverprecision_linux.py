"""
Base do DriverPrecision no Linux: leitura do sistema (sem root) e acesso de administrador.

Tudo aqui descobre o PC na hora (distribuição, área de trabalho, bateria, gerenciador de pacotes),
porque o programa serve para qualquer computador. O que precisa de root vai para o auxiliar
(driverprecision_linux_raiz), aberto uma única vez pelo pkexec.
"""
from __future__ import annotations

import configparser
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

import driverprecision as dp
import driverprecision_linux_raiz as raiz_mod

SYS = Path("/sys")
PROC = Path("/proc")
# além do PATH da sessão: o Ubuntu põe jogos em /usr/games (Steam, Lutris) e programas de admin em /usr/sbin;
# um atalho do menu nem sempre herda tudo isso
PASTAS_EXTRA = ["/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin", "/usr/games",
                "/usr/local/games", "/snap/bin", "/var/lib/flatpak/exports/bin"]


def onde(programa: str) -> str | None:
    """Caminho do programa (PATH da sessão + pastas padrão), ou None."""
    if os.path.isabs(programa):
        return programa if os.access(programa, os.X_OK) else None
    caminho = os.pathsep.join([os.environ.get("PATH", ""), *PASTAS_EXTRA,
                               str(Path.home() / ".local" / "bin")])
    return shutil.which(programa, path=caminho)


# --------------------------------------------------------------------------- comandos

def cmd(args: list[str], timeout: int = 60, env: dict | None = None) -> tuple[int, str, str]:
    """(código, saída, erros). Comando ausente = 127; tempo esgotado = 124. Nunca lança exceção."""
    exe = onde(args[0])
    if exe is None:
        return 127, "", f"{args[0]}: comando não encontrado"
    args = [exe, *args[1:]]
    e = dict(os.environ, LANG="C.UTF-8", LC_ALL="C.UTF-8")
    if env:
        e.update(env)
    try:
        r = subprocess.run(args, capture_output=True, text=True, errors="replace", timeout=timeout,
                           stdin=subprocess.DEVNULL, env=e)
    except subprocess.TimeoutExpired:
        return 124, "", "tempo esgotado"
    except OSError as ex:
        return 126, "", str(ex)
    return r.returncode, r.stdout or "", r.stderr or ""


def saida(args: list[str], timeout: int = 60) -> str | None:
    """Saída (sem espaços nas pontas) se o comando deu certo; None se falhou."""
    rc, out, _ = cmd(args, timeout)
    return out.strip() if rc == 0 else None


def ler(caminho: str | Path, padrao: str | None = None) -> str | None:
    try:
        return Path(caminho).read_text(encoding="utf-8", errors="replace").strip()
    except OSError:
        return padrao


def ler_bruto(caminho: str | Path) -> str | None:
    """Conteúdo exato (sem tirar espaços), ou None se o arquivo não existe/não dá para ler."""
    try:
        return Path(caminho).read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return None


def tem(programa: str) -> bool:
    return onde(programa) is not None


# --------------------------------------------------------------------------- o que é este PC

def os_release() -> dict:
    d = {}
    for arq in ("/etc/os-release", "/usr/lib/os-release"):
        txt = ler(arq)
        if txt:
            for ln in txt.splitlines():
                m = re.match(r'^([A-Z_]+)=(.*)$', ln.strip())
                if m:
                    d[m.group(1)] = m.group(2).strip().strip('"').strip("'")
            break
    return d


def distro() -> str:
    o = os_release()
    return o.get("PRETTY_NAME") or o.get("NAME") or "Linux"


def familia() -> str:
    """Gerenciador de pacotes do sistema: 'apt', 'dnf', 'pacman' ou '' (não suportado)."""
    o = os_release()
    ids = (o.get("ID", "") + " " + o.get("ID_LIKE", "")).lower().split()
    if any(i in ids for i in ("debian", "ubuntu")) and tem("apt-get") and tem("dpkg-query"):
        return "apt"
    if any(i in ids for i in ("fedora", "rhel", "centos")) and tem("dnf") and tem("rpm"):
        return "dnf"
    if "arch" in ids and tem("pacman"):
        return "pacman"
    for g, progs in (("apt", ("apt-get", "dpkg-query")), ("dnf", ("dnf", "rpm")), ("pacman", ("pacman",))):
        if all(tem(p) for p in progs):
            return g
    return ""


def eh_ubuntu() -> bool:
    o = os_release()
    return "ubuntu" in (o.get("ID", "") + " " + o.get("ID_LIKE", "")).lower()


def desktop() -> str:
    """Área de trabalho da sessão: 'gnome', 'kde', 'xfce', 'cinnamon', 'mate', 'lxqt', outro nome ou ''."""
    d = (os.environ.get("XDG_CURRENT_DESKTOP") or os.environ.get("DESKTOP_SESSION") or "").lower()
    for nome, chaves in (("kde", ("kde", "plasma")), ("cinnamon", ("cinnamon",)), ("mate", ("mate",)),
                         ("xfce", ("xfce",)), ("lxqt", ("lxqt",)), ("budgie", ("budgie",)),
                         ("pantheon", ("pantheon",)), ("cosmic", ("cosmic",)), ("gnome", ("gnome", "unity", "ubuntu"))):
        if any(c in d for c in chaves):
            return nome
    return d.split(":")[0]


NOME_DESKTOP = {"gnome": "GNOME", "kde": "KDE Plasma", "xfce": "Xfce", "cinnamon": "Cinnamon", "mate": "MATE",
                "lxqt": "LXQt", "budgie": "Budgie", "pantheon": "Pantheon", "cosmic": "COSMIC"}


def nome_desktop() -> str:
    d = desktop()
    return NOME_DESKTOP.get(d, d or "sua área de trabalho")


def sessao() -> str:
    """'wayland', 'x11' ou ''."""
    return (os.environ.get("XDG_SESSION_TYPE") or "").lower()


def baterias() -> list[Path]:
    """Baterias do próprio PC (ignora mouse, teclado e fone sem fio)."""
    out = []
    for p in sorted((SYS / "class" / "power_supply").glob("*")):
        if ler(p / "type") == "Battery" and (ler(p / "scope") or "System") != "Device":
            out.append(p)
    return out


def tem_bateria() -> bool:
    return bool(baterias())


def tem_wifi() -> bool:
    return any((SYS / "class" / "net").glob("*/wireless")) or any((SYS / "class" / "net").glob("*/phy80211"))


def tem_ssd() -> bool:
    for b in (SYS / "block").glob("*"):
        if re.match(r"(loop|ram|zram|dm-|md|sr|fd)", b.name):
            continue
        if ler(b / "queue" / "rotational") == "0":
            return True
    return False


def ligado_desde() -> float:
    """Momento (epoch) em que o Linux iniciou."""
    txt = ler(PROC / "stat") or ""
    m = re.search(r"^btime\s+(\d+)", txt, re.M)
    if m:
        return float(m.group(1))
    up = ler(PROC / "uptime")
    return time.time() - float(up.split()[0]) if up else 0.0


def dmi(campo: str) -> str:
    return ler(SYS / "class" / "dmi" / "id" / campo) or ""


def eh_root() -> bool:
    return os.geteuid() == 0


def usuario_via_sudo() -> bool:
    """Programa aberto com sudo/pkexec: as configurações do usuário (GNOME) não seriam as dele."""
    return eh_root() and bool(os.environ.get("SUDO_USER") or os.environ.get("PKEXEC_UID"))


# --------------------------------------------------------------------------- pacotes

def instalado(pacote: str, fam: str | None = None) -> bool:
    fam = fam if fam is not None else familia()
    if fam == "apt":
        r = saida(["dpkg-query", "-W", "-f=${db:Status-Abbrev}", pacote])
        return bool(r) and r.startswith("ii")
    if fam == "dnf":
        return cmd(["rpm", "-q", pacote])[0] == 0
    if fam == "pacman":
        return cmd(["pacman", "-Q", pacote])[0] == 0
    return False


def disponivel(pacote: str, fam: str | None = None) -> bool:
    """O pacote existe nos repositórios configurados?"""
    fam = fam if fam is not None else familia()
    if fam == "apt":
        out = saida(["apt-cache", "policy", pacote]) or ""
        m = re.search(r"Candidate:\s*(\S+)", out)
        return bool(m) and m.group(1) != "(none)"
    if fam == "dnf":
        return cmd(["dnf", "-q", "info", pacote], 120)[0] == 0
    if fam == "pacman":
        return cmd(["pacman", "-Si", pacote])[0] == 0
    return False


def arquiteturas_extras() -> list[str]:
    return (saida(["dpkg", "--print-foreign-architectures"]) or "").split()


# --------------------------------------------------------------------------- systemd

def systemctl_estado(unidade: str) -> tuple[str, str]:
    """(is-enabled, is-active). Unidade inexistente: ('not-found', 'inactive')."""
    _, en, _ = cmd(["systemctl", "is-enabled", unidade])
    _, at, _ = cmd(["systemctl", "is-active", unidade])
    en, at = en.strip() or "not-found", at.strip() or "inactive"
    return en, at


def unidade_existe(unidade: str) -> bool:
    rc, out, _ = cmd(["systemctl", "list-unit-files", "--no-legend", "--plain", unidade])
    return rc == 0 and unidade in out


LOGIND_PADRAO = {"HandleLidSwitch": "suspend", "HandleLidSwitchDocked": "ignore", "HandlePowerKey": "poweroff",
                 "HandleSuspendKey": "suspend", "HandleHibernateKey": "hibernate", "HandlePowerKeyLongPress": "ignore"}
PASTAS_LOGIND = ["/etc/systemd/logind.conf.d", "/run/systemd/logind.conf.d", "/usr/local/lib/systemd/logind.conf.d",
                 "/usr/lib/systemd/logind.conf.d", "/lib/systemd/logind.conf.d"]
PRINCIPAIS_LOGIND = ["/etc/systemd/logind.conf", "/run/systemd/logind.conf", "/usr/local/lib/systemd/logind.conf",
                     "/usr/lib/systemd/logind.conf", "/lib/systemd/logind.conf"]


def _arquivos_logind() -> list[str]:
    """Ordem do systemd: arquivo principal (o primeiro que existir) e depois os drop-ins em ordem alfabética do
    nome (o de /etc vence um de mesmo nome em /usr)."""
    principal = next((p for p in PRINCIPAIS_LOGIND if os.path.isfile(p)), None)
    drop: dict[str, str] = {}
    for pasta in reversed(PASTAS_LOGIND):  # /etc por último: sobrescreve mesmo nome
        for f in glob.glob(os.path.join(pasta, "*.conf")):
            drop[os.path.basename(f)] = f
    return ([principal] if principal else []) + [drop[n] for n in sorted(drop)]


def logind_config() -> dict[str, str]:
    """Configuração efetiva do logind, lida dos arquivos (vale a partir da próxima inicialização)."""
    d: dict[str, str] = {}
    for arq in _arquivos_logind():
        sec = ""
        for ln in (ler(arq) or "").splitlines():
            ln = ln.strip()
            if not ln or ln[0] in "#;":
                continue
            if ln.startswith("["):
                sec = ln.strip("[]").strip()
                continue
            if sec == "Login" and "=" in ln:
                k, v = ln.split("=", 1)
                d[k.strip()] = v.strip()
    efetiva = dict(LOGIND_PADRAO)
    efetiva.update({k: v for k, v in d.items() if v})
    if not d.get("HandleLidSwitchExternalPower"):
        efetiva["HandleLidSwitchExternalPower"] = efetiva["HandleLidSwitch"]
    return efetiva


def sysctl_ler(chave: str) -> int | None:
    v = ler(PROC / "sys" / chave.replace(".", "/"))
    try:
        return int(v.split()[0]) if v else None
    except ValueError:
        return None


def sysctl_existe(chave: str) -> bool:
    return (PROC / "sys" / chave.replace(".", "/")).exists()


def nm_config() -> dict[str, dict[str, str]]:
    """Configuração do NetworkManager já combinada (inclui conf.d), lida dos arquivos."""
    rc, out, _ = cmd(["NetworkManager", "--print-config"])
    if rc != 0:
        return {}
    cp = configparser.ConfigParser(interpolation=None, strict=False)
    try:
        cp.read_string(out)
    except configparser.Error:
        return {}
    return {s: dict(cp.items(s)) for s in cp.sections()}


def tem_networkmanager() -> bool:
    return tem("NetworkManager")


# --------------------------------------------------------------------------- GNOME (gsettings)

GNOME_LIKE = {"gnome", "budgie", "pantheon"}


def gs_tem(schema: str, chave: str) -> bool:
    out = saida(["gsettings", "list-keys", schema])
    return out is not None and chave in out.split()


def gs_get(schema: str, chave: str) -> str | None:
    return saida(["gsettings", "get", schema, chave])


def gs_set(schema: str, chave: str, valor: str) -> None:
    rc, _, err = cmd(["gsettings", "set", schema, chave, valor])
    if rc != 0:
        raise RuntimeError(f"gsettings não aceitou {schema} {chave}: {err.strip()[:160]}")


def gs_reset(schema: str, chave: str) -> None:
    rc, _, err = cmd(["gsettings", "reset", schema, chave])
    if rc != 0:
        raise RuntimeError(f"gsettings reset falhou: {err.strip()[:160]}")


def gs_personalizado(schema: str, chave: str) -> bool | None:
    """O usuário mudou esta chave (True) ou está no padrão (False)? None = não dá para saber (sem dconf)."""
    if not tem("dconf"):
        return None
    caminho = "/" + schema.replace(".", "/") + "/" + chave
    out = saida(["dconf", "read", caminho])
    return None if out is None else bool(out)


# --------------------------------------------------------------------------- energia

def perfis_energia() -> list[str]:
    out = saida(["powerprofilesctl", "list"])
    if out is None:
        return []
    return re.findall(r"^\*?\s*([a-z-]+):\s*$", out, re.M)


def perfil_energia() -> str | None:
    return saida(["powerprofilesctl", "get"])


def perfil_energia_definir(p: str) -> None:
    rc, _, err = cmd(["powerprofilesctl", "set", p])
    if rc != 0:
        raise RuntimeError(f"não foi possível mudar o perfil de energia: {err.strip()[:160]}")


# --------------------------------------------------------------------------- empresa

def ambiente() -> dict:
    """PC ligado a domínio da empresa (SSSD/Active Directory, Landscape): a TI cuida das configurações do sistema."""
    dominio = os.path.exists("/etc/sssd/sssd.conf") or bool(glob.glob("/etc/sssd/conf.d/*.conf"))
    landscape = os.path.exists("/etc/landscape/client.conf")
    partes = (["domínio da empresa (SSSD)"] if dominio else []) + (["Landscape"] if landscape else [])
    return {"dominio": dominio, "entra": False, "mdm": landscape, "nome_dominio": "",
            "gerenciado": bool(partes), "descricao": ", ".join(partes)}


# --------------------------------------------------------------------------- administrador (pkexec)

class SemPermissao(RuntimeError):
    """Senha cancelada/negada: as telas param o lote em vez de pedir a senha de novo a cada item."""
    parar_lote = True


def _comando_auxiliar() -> list[str]:
    if getattr(sys, "frozen", False):
        return [os.path.abspath(sys.executable), "--raiz"]
    return [os.path.abspath(sys.executable), "-I", os.path.abspath(raiz_mod.__file__)]


def _sudo_sem_senha() -> bool:
    return tem("sudo") and cmd(["sudo", "-n", "true"], 15)[0] == 0


def modo_admin() -> str:
    """'root' (já é root), 'pkexec', 'sudo' (sem senha) ou '' (não há como)."""
    if eh_root():
        return "root"
    if tem("pkexec"):
        return "pkexec"
    if _sudo_sem_senha():
        return "sudo"
    return ""


class Auxiliar:
    """Processo root aberto uma vez (uma senha) e reaproveitado até a janela fechar."""

    def __init__(self) -> None:
        self.proc: subprocess.Popen | None = None
        self.trava = threading.Lock()

    def _abrir(self) -> None:
        modo = modo_admin()
        if modo == "pkexec":
            args = [onde("pkexec") or "pkexec", *_comando_auxiliar()]
        elif modo == "sudo":
            args = [onde("sudo") or "sudo", "-n", *_comando_auxiliar()]
        else:
            raise SemPermissao("sem como pedir permissão de administrador (instale o pacote pkexec)")
        dp.log("Pedindo a senha de administrador...")
        self.proc = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                     text=True, encoding="utf-8", errors="replace", bufsize=1)
        assert self.proc.stdout is not None
        primeira = self.proc.stdout.readline()
        try:
            ok = json.loads(primeira).get("pronto") is True
        except ValueError:
            ok = False
        if not ok:
            rc = self.proc.wait(timeout=30)
            err = (self.proc.stderr.read() if self.proc.stderr else "").strip()
            self.proc = None
            if rc in (126, 127) and not err.startswith("Traceback"):
                raise SemPermissao("senha não confirmada: nada foi alterado")
            raise SemPermissao(f"o auxiliar de administrador não abriu (código {rc}): {err[-200:]}")

    def pedir(self, op: str, **campos) -> str:
        pedido = {"op": op, **campos}
        if eh_root():
            return raiz_mod.executar(pedido, lambda m: dp.log("  " + m))
        with self.trava:
            if self.proc is None or self.proc.poll() is not None:
                self._abrir()
            assert self.proc is not None and self.proc.stdin is not None and self.proc.stdout is not None
            try:
                self.proc.stdin.write(json.dumps(pedido, ensure_ascii=False) + "\n")
                self.proc.stdin.flush()
            except (BrokenPipeError, OSError):
                self.proc = None
                raise RuntimeError("o auxiliar de administrador fechou; tente de novo") from None
            while True:
                ln = self.proc.stdout.readline()
                if not ln:
                    self.proc = None
                    raise RuntimeError("o auxiliar de administrador fechou no meio do pedido")
                r = json.loads(ln)
                if "log" in r:
                    dp.log("  " + str(r["log"]))
                    continue
                if r.get("ok"):
                    return str(r.get("saida") or "")
                raise RuntimeError(str(r.get("erro") or "falha no auxiliar"))

    def fechar(self) -> None:
        if self.proc and self.proc.poll() is None:
            try:
                assert self.proc.stdin is not None
                self.proc.stdin.close()
                self.proc.wait(timeout=10)
            except Exception:
                self.proc.kill()
        self.proc = None


RAIZ = Auxiliar()


def pode_alterar() -> bool:
    return modo_admin() != ""


# --------------------------------------------------------------------------- utilidades da interface

def reiniciar() -> None:
    rc, _, err = cmd(["systemctl", "reboot"], 30)
    if rc != 0:
        raise RuntimeError(f"não foi possível reiniciar: {err.strip()[:160]}")


def abrir(caminho: str) -> None:
    for prog in ("xdg-open", "gio"):
        exe = onde(prog)
        if exe:
            subprocess.Popen([exe, "open", caminho] if prog == "gio" else [exe, caminho],
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            return
