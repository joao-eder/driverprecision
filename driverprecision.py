#!/usr/bin/env python3
"""
DriverPrecision - identifica o hardware e localiza o driver CORRETO para cada dispositivo.

Fontes, em ordem de confiança:
  1. Catálogo oficial do fabricante do computador (Lenovo, Dell, HP), filtrado pelo
     modelo exato (MT / SystemSKU / Platform ID), pelo Windows instalado e pelo Hardware ID.
  2. Windows Update (API do Windows Update Agent): drivers publicados pelo fabricante do
     dispositivo que o próprio Windows casou com o Hardware ID desta máquina.
  3. Microsoft Update Catalog, consultado pelo Hardware ID mais específico do dispositivo
     (com SUBSYS / VID&PID). Resultado só por VEN&DEV (chip genérico) NÃO é recomendado.

Só Python 3 (stdlib) + ferramentas nativas do Windows (PowerShell, expand.exe, pnputil).

Uso:
  python driverprecision.py scan                 # somente leitura: inventário + busca + relatório
  python driverprecision.py baixar ID [ID ...]   # baixa e valida hash/assinatura (não instala)
  python driverprecision.py instalar ID [ID ...] # instala (admin, confirmação, ponto de restauração)
"""

from __future__ import annotations

import argparse
import base64
import concurrent.futures as cf
import contextlib
import contextvars
import datetime as dt
import fnmatch
import hashlib
import html
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

VERSION = "1.6.1"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) DriverPrecision/" + VERSION
BASE = Path(os.environ.get("LOCALAPPDATA", Path.home())) / "DriverPrecision"
CACHE = BASE / "cache"
OUT = Path.cwd() / "DriverPrecision_saida"
STATE = OUT / "ultimo_scan.json"
SYS32 = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"

# Barramentos físicos (dispositivos reais). Software/ROOT só entra se estiver com erro.
PHYS_BUS = {
    "PCI",
    "USB",
    "HDAUDIO",
    "INTELAUDIO",
    "ACPI",
    "HID",
    "SD",
    "UEFI",
    "BTH",
    "USBPRINT",
    "WSDPRINT",
    "BTHLE",
    "BTHLEDEVICE",
    "BTHHFENUM",
    "BTHENUM",
    "DISPLAY",
    "SCSI",
    "NVME",
    "USBSTOR",
    "MEDIA",
}
# Classes onde um driver genérico (inbox) significa perda de função/desempenho.
CLASSES_CRITICAS = {
    "DISPLAY",
    "NET",
    "MEDIA",
    "BLUETOOTH",
    "CAMERA",
    "IMAGE",
    "BIOMETRIC",
    "SMARTCARDREADER",
    "SDHOST",
    "SENSOR",
    "MTD",
    "SCSIADAPTER",
}
# Classes de hardware padronizadas: o driver de classe do Windows É o driver correto
# (o fabricante não publica outro). Verificado nos Hardware IDs e Compatible IDs.
CLASS_DRIVER_OK = [
    re.compile(p, re.I)
    for p in (
        r"^USB\\CLASS_",
        r"^USB\\COMPOSITE",
        r"^USB\\ROOT_HUB",
        r"^HID\\",
        r"^HID_DEVICE",
        r"^PCI\\CC_06",
        r"^PCI\\CC_0C03",
        r"^PCI\\CC_0108",
        r"^PCI\\CC_0106",
        r"^PCI\\CC_0500",
        r"^ACPI\\(VEN_)?PNP",
        r"^ACPI\\(VEN_)?ACPI",
        r"^\*PNP",
        r"^ACPI\\(VEN_MSFT|MSFT)",
        r"^ACPI\\(FIXEDBUTTON|THERMALZONE|GENUINEINTEL|AUTHENTICAMD)",
        r"^ACPI\\VEN_(GENUINEINTEL|AUTHENTICAMD)",
        r"^SCSI\\DISK",
        r"^USBSTOR\\",
        r"^DISPLAY\\",
        r"^MONITOR\\",
    )
]


def driver_de_classe(d: dict) -> bool:
    return any(p.match(i) for i in d["hwids"] + d["compat"] for p in CLASS_DRIVER_OK)


PRIORIDADE = {"OEM": 0, "NV": 1, "AMD": 1, "WU": 1, "CAT": 2}

# --------------------------------------------------------------------------- utilidades


NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)  # sem janelas piscando na interface gráfica
_LOG_FN = contextvars.ContextVar("driverprecision_logger", default=None)
TRABALHO_SISTEMA = threading.RLock()  # uma alteração no sistema por vez (instalação, reparo, ajuste)


class OperacaoEmAndamento(RuntimeError):
    """Outra instalação/reparo/ajuste está rodando neste processo; espere acabar para não misturar backups."""


@contextlib.contextmanager
def trabalho_exclusivo():
    """Serializa mutações do sistema entre as abas. Na mesma thread é reentrante (lotes já dentro do trava)."""
    if not TRABALHO_SISTEMA.acquire(blocking=False):
        raise OperacaoEmAndamento("outra instalação, reparo ou ajuste já está em andamento; espere terminar")
    try:
        yield
    finally:
        TRABALHO_SISTEMA.release()


def trabalho_em_curso() -> bool:
    """True enquanto alguma thread altera o sistema (instalação, reparo, ajuste)."""
    if TRABALHO_SISTEMA.acquire(blocking=False):
        TRABALHO_SISTEMA.release()
        return False
    return True


_TRABALHOS: set[int] = set()
_TRABALHOS_LOCK = threading.Lock()


@contextlib.contextmanager
def trabalho_gui():
    """Marca a thread de trabalho da interface como ativa; o fechamento da janela consulta antes de sair."""
    with _TRABALHOS_LOCK:
        _TRABALHOS.add(threading.get_ident())
    try:
        yield
    finally:
        with _TRABALHOS_LOCK:
            _TRABALHOS.discard(threading.get_ident())


def trabalhos_ativos() -> int:
    with _TRABALHOS_LOCK:
        return len(_TRABALHOS)


def erro_texto(ex: BaseException) -> str:
    """Mensagem para a tela: erros do programa já são texto pronto; os outros ganham o tipo na frente."""
    return str(ex) if isinstance(ex, RuntimeError) else f"{type(ex).__name__}: {ex}"


def set_logger(fn) -> None:
    """Redireciona o log somente da thread/operação atual e dos workers que ela criar."""
    _LOG_FN.set(fn)


def log(msg: str) -> None:
    fn = _LOG_FN.get()
    if fn:
        fn(msg)
    elif sys.stdout:
        print(msg, flush=True)


def _no_contexto(fn, *a):
    """Envolve uma tarefa de pool com o contexto de quem agendou (inclui o logger da operação).

    O contexto é copiado aqui, na thread que agenda; devolve a função que o pool deve executar."""
    ctx = contextvars.copy_context()
    return lambda: ctx.run(fn, *a)


def _map_no_contexto(ex, fn, itens):
    """ex.map em que cada tarefa roda no pool com o contexto de quem agendou. Devolve os resultados do fn."""
    return ex.map(lambda t: t(), [_no_contexto(fn, i) for i in itens])


def _gravar_atomico(caminho: Path, dados: bytes) -> None:
    """Escreve e publica o arquivo inteiro; uma queda não deixa um JSON/XML pela metade."""
    caminho.parent.mkdir(parents=True, exist_ok=True)
    tmp = None
    try:
        with tempfile.NamedTemporaryFile(
            dir=caminho.parent, prefix=caminho.name + ".", suffix=".tmp", delete=False
        ) as f:
            tmp = Path(f.name)
            f.write(dados)
            f.flush()
            os.fsync(f.fileno())
        tmp.replace(caminho)
    finally:
        if tmp is not None:
            tmp.unlink(missing_ok=True)


def _texto_atomico(caminho: Path, texto: str, encoding: str = "utf-8") -> None:
    _gravar_atomico(caminho, texto.encode(encoding))


def _url_valida(url: str) -> str:
    """Só HTTPS, sem credenciais; file://, http:// e URLs malformadas são recusados."""
    try:
        p = urllib.parse.urlsplit(url)
        _ = p.port  # força a validação da porta
    except ValueError as ex:
        raise ValueError("URL inválida") from ex
    if p.scheme.lower() != "https" or not p.hostname or p.username is not None or p.password is not None:
        raise ValueError("são permitidas somente URLs HTTPS sem credenciais")
    if any(ord(c) < 32 for c in url):
        raise ValueError("URL contém caracteres de controle")
    return url


def _xml_seguro(dados: bytes, origem: str, max_mb: int = 64) -> ET.Element:
    """Interpreta XML dos catálogos dos fabricantes. Recusa documento com DTD/entidades (bomba de expansão)
    e acima do tamanho esperado; os catálogos são dados simples, sem precisar de DTD."""
    if len(dados) > max_mb << 20:
        raise RuntimeError(f"XML de {origem} maior que o esperado ({len(dados) / 1e6:.0f} MB)")
    if re.search(rb"<!\s*(DOCTYPE|ENTITY)", dados, re.I):
        raise RuntimeError(f"XML de {origem} com DTD/entidades, recusado")
    # sem DTD não há entidades externas; entrada limitada e de origem conhecida
    return ET.fromstring(dados)  # nosec B314


def _no_dominio(url: str, *dominios: str) -> bool:
    """True se a URL é HTTPS e o host é um dos domínios ou um subdomínio dele
    (www.nvidia.com sim; xnvidia.com ou evil-amd.com não)."""
    try:
        p = urllib.parse.urlsplit(url)
    except ValueError:
        return False
    h = (p.hostname or "").lower().rstrip(".")
    return p.scheme == "https" and any(h == d or h.endswith("." + d) for d in dominios)


class _RedirecionamentoSeguro(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        _url_valida(newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def urlopen_seguro(url: str, timeout: int = 60, data: bytes | None = None, headers: dict | None = None):
    req = urllib.request.Request(_url_valida(url), data=data, headers=headers or {"User-Agent": UA})
    return urllib.request.build_opener(_RedirecionamentoSeguro).open(req, timeout=timeout)


def vtuple(v: str | None) -> tuple:
    if not v:
        return ()
    nums = [int(x) for x in re.findall(r"\d+", str(v))[:4]]
    while nums and nums[-1] == 0 and len(nums) > 1:
        nums.pop()
    return tuple(nums)


def vcmp(a: str | None, b: str | None) -> int | None:
    ta, tb = vtuple(a), vtuple(b)
    if not ta or not tb:
        return None
    n = max(len(ta), len(tb))
    ta, tb = ta + (0,) * (n - len(ta)), tb + (0,) * (n - len(tb))
    return (ta > tb) - (ta < tb)


def limpa_ver(v: str | None, instalada: str | None = None) -> str:
    """Normaliza versões de catálogo: 'a^b' (faixa Lenovo) -> a; 'x/y/z' -> a de mesma família da instalada."""
    if not v:
        return ""
    partes = [p.split("^")[0].strip() for p in re.split(r"[/,;]", v) if p.strip()]
    partes = [p for p in partes if vtuple(p)]
    if not partes:
        return v
    ti = vtuple(instalada)
    if ti:
        for p in partes:
            if vtuple(p)[:1] == ti[:1]:
                return p
    return partes[0]


def http_get(url: str, timeout: int = 60, data: bytes | None = None, headers: dict | None = None) -> bytes:
    h = {"User-Agent": UA}
    h.update(headers or {})
    last: Exception | None = None
    for tentativa in range(3):
        try:
            with urlopen_seguro(url, timeout=timeout, data=data, headers=h) as r:
                return r.read()
        except urllib.error.HTTPError as e:
            if e.code == 404:
                raise
            last = e
        except Exception as e:  # rede instável: tenta de novo
            last = e
        if tentativa < 2:
            time.sleep(1.5 * (tentativa + 1))
    if last is not None:
        raise last
    raise RuntimeError(f"Não foi possível baixar {url}")


def cached(url: str, name: str, ttl_h: float = 24, timeout: int = 90) -> bytes:
    CACHE.mkdir(parents=True, exist_ok=True)
    p = CACHE / name
    if p.exists() and time.time() - p.stat().st_mtime < ttl_h * 3600:
        return p.read_bytes()
    b = http_get(url, timeout=timeout)
    _gravar_atomico(p, b)
    return b


def expand_cab(cab: Path, dest: Path) -> list[Path]:
    dest.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [str(SYS32 / "expand.exe"), "-F:*", str(cab), str(dest)],
        capture_output=True,
        check=False,
        creationflags=NO_WINDOW,
    )
    return [p for p in dest.rglob("*") if p.is_file()]


def cab_xml(url: str, name: str, ttl_h: float = 24) -> bytes:
    """Baixa um .cab (com cache), extrai e devolve o XML de dentro."""
    raw = cached(url, name, ttl_h, timeout=180)
    cab = CACHE / name
    dest = CACHE / (name + "_x")
    xmlp = dest / "conteudo.xml"
    if xmlp.exists() and xmlp.stat().st_mtime >= cab.stat().st_mtime:
        return xmlp.read_bytes()
    if dest.exists():
        shutil.rmtree(dest, ignore_errors=True)
    files = expand_cab(cab, dest)
    if not files:
        raise RuntimeError(f"não consegui extrair {name}")
    data = max(files, key=lambda p: p.stat().st_size).read_bytes()
    xmlp.write_bytes(data)
    _ = raw
    return data


def powershell(script: str, timeout: int = 600) -> str:
    pre = "$ProgressPreference='SilentlyContinue';[Console]::OutputEncoding=[Text.Encoding]::UTF8;"
    enc = base64.b64encode((pre + script).encode("utf-16-le")).decode()
    # Aberto a partir do PowerShell 7, o PSModulePath herdado faz o Windows PowerShell 5.1 carregar módulos
    # incompatíveis (Get-AuthenticodeSignature e outros falham). Sem a variável, o 5.1 usa os módulos dele.
    env = {k: v for k, v in os.environ.items() if k.upper() != "PSMODULEPATH"}
    r = subprocess.run(
        [
            str(SYS32 / "WindowsPowerShell" / "v1.0" / "powershell.exe"),
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            enc,
        ],
        capture_output=True,
        timeout=timeout,
        creationflags=NO_WINDOW,
        env=env,
    )
    out = r.stdout.decode("utf-8", "replace").strip()
    if r.returncode != 0:
        detalhe = _erro_ps(r.stderr.decode("utf-8", "replace")) or f"código de saída {r.returncode}"
        raise RuntimeError(detalhe)
    return out


def _erro_ps(err: str) -> str:
    """Erro do PowerShell em texto legível (ele devolve XML 'CLIXML' quando a saída é capturada)."""
    if "CLIXML" in err:
        partes = re.findall(r'<S S="Error">(.*?)</S>', err, re.S)
        err = "".join(partes).replace("_x000D__x000A_", " ")
        err = html.unescape(re.sub(r"\s+", " ", err))
    return err.strip()[:600]


def _dec(b: bytes | None) -> str:
    """Saída de programas do Windows: UTF-8 quando dá, senão a página do console (cp850 em PT-BR). Nunca falha."""
    if not b:
        return ""
    if b.count(b"\x00") > len(b) // 4:  # sfc e alguns utilitários escrevem em UTF-16 quando redirecionados
        return b.decode("utf-16-le", "replace").replace("\x00", "")
    try:
        return b.decode("utf-8")
    except UnicodeDecodeError:
        return b.decode("cp850", "replace")


def recurso(nome: str) -> Path:
    """Arquivo da pasta assets (logo, ícone), tanto rodando do código quanto de dentro do .exe."""
    base = Path(getattr(sys, "_MEIPASS", Path(__file__).resolve().parent))
    return base / "assets" / nome


def is_admin() -> bool:
    try:
        import ctypes

        return bool(ctypes.windll.shell32.IsUserAnAdmin())
    except Exception:
        return False


def sha256_file(p: Path) -> str:
    h = hashlib.sha256()
    with p.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest().upper()


def md5_file(p: Path) -> str:
    # é o hash que o catálogo da Dell publica; a autenticidade do arquivo vem da assinatura Authenticode
    h = hashlib.md5(usedforsecurity=False)
    with p.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest().upper()


def id_match(dev_ids: list[str], pkg_id: str) -> str | None:
    """Casa um ID do pacote com os Hardware IDs do dispositivo (aceita curinga '*')."""
    pid = pkg_id.strip().upper()
    if not pid:
        return None
    for d in dev_ids:
        if d == pid or (("*" in pid or "?" in pid) and fnmatch.fnmatchcase(d, pid)):
            return d
    if "\\" not in pid:
        # Lenovo usa IDs sem barramento (ex.: VEN_10EC&DEV_0257): casa como trecho completo
        rx = re.compile(r"[\\&]" + re.escape(pid) + r"(&|$)")
        for d in dev_ids:
            if rx.search(d):
                return d
    return None


def especificidade(hwid: str) -> str:
    """'exato' = identifica o produto/placa (SUBSYS, VID&PID, ID ACPI do fabricante)."""
    u = hwid.upper()
    if u.startswith(("PCI\\", "HDAUDIO\\", "INTELAUDIO\\")):
        return "exato" if "SUBSYS_" in u else "chip"
    if u.startswith(("USB\\", "HID\\", "BTH")):
        return "exato" if (("VID_" in u and "PID_" in u) or ("VEN_" in u and "DEV_" in u)) else "chip"
    if u.startswith("ACPI\\"):
        return "chip" if re.match(r"ACPI\\(PNP|ACPI)", u) else "exato"
    return "chip"


def especificidade_pacote(pkg_id: str) -> str:
    """Especificidade do ID como o FABRICANTE DO PC o listou (o casamento com o aparelho sempre devolve o ID longo).
    Pacote que cita só o chip (VEN&DEV, sem SUBSYS) não comprova que a placa instalada é a original do modelo."""
    u = pkg_id.strip().upper().rstrip("*")
    if "\\" not in u:  # Lenovo às vezes lista sem barramento
        u = ("USB\\" if "VID_" in u else "PCI\\") + u
    return especificidade(u)


# --------------------------------------------------------------------------- fabricante da peça (não do PC)

# PCI/HDAUDIO (VEN_), USB (VID_) e ACPI: quem fabricou o chip, e como ele assina o driver ("provider")
FABRICANTES_PECA = {
    "Intel": ({"8086", "8087"}, {"INT", "INTC"}, r"\bintel\b"),
    "Realtek": ({"10EC", "0BDA"}, {"RTK", "RTL"}, r"realtek"),
    "AMD": ({"1022", "1002"}, {"AMDI", "AMD", "ATI"}, r"advanced micro devices|\bamd\b|\bati\b"),
    "NVIDIA": ({"10DE"}, {"NVDA"}, r"nvidia"),
    "Qualcomm": ({"168C", "17CB", "0CF3", "1969"}, {"QCOM"}, r"qualcomm|atheros|killer|rivet"),
    "MediaTek": ({"14C3", "0E8D", "1814"}, {"MTK"}, r"mediatek|ralink"),
    "Broadcom": ({"14E4", "0A5C"}, {"BCM"}, r"broadcom"),
    "Synaptics": ({"06CB", "138A", "14F1"}, {"SYNA"}, r"synaptics|conexant|validity"),
    "ELAN": ({"04F3"}, {"ELAN"}, r"\belan\b"),
    "Goodix": ({"27C6"}, {"GDIX"}, r"goodix"),
    "Cirrus Logic": ({"1013"}, {"CLSA"}, r"cirrus"),
    "ASMedia": ({"1B21"}, set(), r"asmedia"),
    "Renesas": ({"1912"}, set(), r"renesas"),
    "Marvell": ({"11AB", "1B4B"}, set(), r"marvell"),
    # periféricos (USB): impressoras, webcams, controles, mouses, adaptadores
    "Microsoft": ({"045E"}, set(), r"microsoft"),
    "Logitech": ({"046D"}, set(), r"logitech"),
    "HP": ({"03F0"}, set(), r"\bhp\b|hewlett"),
    "Epson": ({"04B8"}, set(), r"epson|seiko"),
    "Canon": ({"04A9"}, set(), r"canon"),
    "Brother": ({"04F9"}, set(), r"brother"),
    "Samsung": ({"04E8", "144D"}, set(), r"samsung"),
    "Sony": ({"054C"}, set(), r"\bsony\b"),
    "Lenovo": ({"17EF"}, set(), r"lenovo"),
    "Dell": ({"413C"}, set(), r"\bdell\b"),
    "Apple": ({"05AC"}, set(), r"\bapple\b"),
    "Google": ({"18D1"}, set(), r"google"),
    "Razer": ({"1532"}, set(), r"razer"),
    "Corsair": ({"1B1C", "0FD9"}, set(), r"corsair|elgato"),
    "SteelSeries": ({"1038"}, set(), r"steelseries"),
    "Wacom": ({"056A"}, set(), r"wacom"),
    "Xerox": ({"0924"}, set(), r"xerox"),
    "Lexmark": ({"043D"}, set(), r"lexmark"),
    "Ricoh": ({"05CA"}, set(), r"ricoh"),
    "Kyocera": ({"0482"}, set(), r"kyocera"),
    "Zebra": ({"0A5F"}, set(), r"zebra"),
    "DisplayLink": ({"17E9"}, set(), r"displaylink|synaptics"),
    "ASIX": ({"0B95"}, set(), r"\basix\b"),
    "Silicon Labs": ({"10C4"}, set(), r"silicon lab"),
    "FTDI": ({"0403"}, set(), r"ftdi|future technology"),
    "Prolific": ({"067B"}, set(), r"prolific"),
    "WCH": ({"1A86"}, set(), r"\bwch\b|qinheng"),
    "Thrustmaster": ({"044F"}, set(), r"thrustmaster|guillemot"),
    "Fanatec": ({"0EB7"}, set(), r"fanatec|endor"),
    "8BitDo": ({"2DC8"}, set(), r"8bitdo"),
    "Huawei": ({"12D1"}, set(), r"huawei"),
    "Xiaomi": ({"2717"}, set(), r"xiaomi"),
    "Motorola": ({"22B8"}, set(), r"motorola"),
    "Garmin": ({"091E"}, set(), r"garmin"),
    "SanDisk": ({"0781"}, set(), r"sandisk|western digital"),
    "ASUS": ({"0B05", "1043"}, {"ASUS", "ATK"}, r"asus"),
    "Acer": ({"0502", "1025"}, set(), r"\bacer\b"),
    "MSI": ({"1462", "0DB0"}, {"MSI"}, r"micro-star|\bmsi\b"),
    "Gigabyte": ({"1458"}, set(), r"gigabyte"),
    "Kingston": ({"0951"}, set(), r"kingston"),
    "JMicron": ({"152D"}, set(), r"jmicron"),
    "Genesys Logic": ({"05E3"}, set(), r"genesys"),
}
# como cada fabricante de PC assina pacotes que ele mesmo publica no Windows Update/Catálogo
PROVEDOR_OEM = {
    "lenovo": r"lenovo",
    "dell": r"\bdell\b|alienware",
    "hp": r"\bhp\b|hewlett",
    "asus": r"asus",
    "acer": r"\bacer\b",
    "msi": r"micro-star|\bmsi\b",
    "gigabyte": r"gigabyte",
    "samsung": r"samsung",
    "microsoft": r"microsoft",
    "avell": r"avell",
    "positivo": r"positivo",
}


def fabricante_peca(d: dict) -> tuple[str, str] | None:
    """(nome, regex do provider) de quem fabricou o chip desta peça, pelos Hardware IDs."""
    for h in d.get("hwids", []):
        m = re.search(r"(?:\\|&)(?:VEN|VID)_([0-9A-F]{4})", h)
        if m:
            for nome, (ids, _, rx) in FABRICANTES_PECA.items():
                if m.group(1) in ids:
                    return nome, rx
            return None
        m = re.match(r"ACPI\\(?:VEN_)?([A-Z]{3,4})", h)
        if m:
            for nome, (_, acpi, rx) in FABRICANTES_PECA.items():
                if any(m.group(1).startswith(a) for a in acpi):
                    return nome, rx
            return None
    return None


# só versões finais: nada de beta, alpha, preview, insider ou release candidate
NAO_ESTAVEL = re.compile(
    r"\b(beta|alpha|preview|pre-?release|insider|early access|release candidate|rc\d*|eap)\b", re.I
)


def estavel(c: dict) -> bool:
    texto = " ".join(
        str(c.get(k) or "") for k in ("title", "pkg_version", "version", "category", "products", "classif")
    )
    return not NAO_ESTAVEL.search(texto)


# --------------------------------------------------------------------------- inventário

PS_INVENTARIO = r"""
$ErrorActionPreference='SilentlyContinue'
$cs=Get-CimInstance Win32_ComputerSystem; $bios=Get-CimInstance Win32_BIOS
$os=Get-CimInstance Win32_OperatingSystem; $bb=Get-CimInstance Win32_BaseBoard
$prod=Get-CimInstance Win32_ComputerSystemProduct
$cv=Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$drv=@{}
Get-CimInstance Win32_PnPSignedDriver | Where-Object { $_.DeviceID } | ForEach-Object { $drv[$_.DeviceID]=$_ }
$devs=Get-CimInstance Win32_PnPEntity | ForEach-Object {
  $d=$drv[$_.DeviceID]
  [pscustomobject]@{
    id=$_.DeviceID; name=$_.Name; cls=$_.PNPClass; mfr=$_.Manufacturer
    hwids=@($_.HardwareID); compat=@($_.CompatibleID); err=[int]$_.ConfigManagerErrorCode
    present=$_.Present; ver=$d.DriverVersion
    date=$(if($d.DriverDate){$d.DriverDate.ToString('yyyy-MM-dd')}else{$null})
    provider=$d.DriverProviderName; inf=$d.InfName; signer=$d.Signer; devname=$d.DeviceName
  }
}
[pscustomobject]@{
  system=[pscustomobject]@{
    mfr=$cs.Manufacturer; model=$cs.Model; sku=$cs.SystemSKUNumber; family=$cs.SystemFamily
    version=$prod.Version; serial=$bios.SerialNumber; bios=$bios.SMBIOSBIOSVersion
    biosmajor=$bios.SystemBiosMajorVersion; biosminor=$bios.SystemBiosMinorVersion
    bbmfr=$bb.Manufacturer; bbproduct=$bb.Product
    os=$os.Caption; build=[int]$os.BuildNumber; ubr=$cv.UBR; display=$cv.DisplayVersion
    arch=$env:PROCESSOR_ARCHITECTURE; computer=$env:COMPUTERNAME
    notebook=[bool](Get-CimInstance Win32_Battery)
  }
  devices=@($devs)
} | ConvertTo-Json -Depth 5 -Compress
"""


def inventario() -> tuple[dict, list[dict]]:
    data = json.loads(powershell(PS_INVENTARIO))
    sysinfo = data["system"]
    devs = []
    for d in data["devices"]:
        did = d.get("id") or ""
        bus = did.split("\\")[0].upper()
        if d.get("present") is False:
            continue
        hw = [h.upper() for h in (d.get("hwids") or []) if h]
        if bus not in PHYS_BUS and not d.get("err"):
            continue
        if not hw and not d.get("err"):
            continue
        d["hwids"] = hw
        d["compat"] = [c.upper() for c in (d.get("compat") or []) if c]
        # IDs usados no casamento: Hardware IDs + Compatible IDs que ainda identificam o
        # fabricante/chip (VEN&DEV, VID&PID). IDs só de classe (PCI\CC_, USB\CLASS_) ficam fora.
        d["mids"] = hw + [c for c in d["compat"] if re.search(r"(VEN|VID)_[0-9A-Z]{3,4}", c) and c not in hw]
        d["bus"] = bus
        d["name"] = d.get("name") or d.get("devname") or did
        d["cls"] = (d.get("cls") or "").upper() or classe_pelos_ids(hw + d["compat"])
        if not d.get("name") or d["name"] == did:  # sem driver o Windows não dá nome: monta um legível
            fab = fabricante_peca({"hwids": hw})
            d["name"] = f"{NOME_CLASSE.get(d['cls'], 'Dispositivo')} {fab[0] if fab else ''} (sem driver)".replace(
                "  ", " "
            )
        inf = (d.get("inf") or "").lower()
        d["inbox"] = bool(inf) and not inf.startswith("oem")
        d["sem_driver"] = d.get("err") in (1, 18, 28, 31, 37, 39, 52) or not inf
        d["cands"] = []
        devs.append(d)
    return sysinfo, devs


# classe do aparelho pelos IDs de classe (USB/PCI), para quando ele está sem driver e o Windows não informa
_CLASSE_POR_ID = [
    (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_E0", "BLUETOOTH"),
    (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_0E", "CAMERA"),
    (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_07", "PRINTER"),
    (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_01", "MEDIA"),
    (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_03", "HIDCLASS"),
    (r"USB\\(COMPAT_VID_[0-9A-F]{4}&)?CLASS_02", "NET"),
    (r"PCI\\.*CC_02", "NET"),
    (r"PCI\\.*CC_03", "DISPLAY"),
    (r"PCI\\.*CC_040[13]", "MEDIA"),
    (r"PCI\\.*CC_01", "SCSIADAPTER"),
    (r"HDAUDIO\\", "MEDIA"),
]
NOME_CLASSE = {
    "BLUETOOTH": "Bluetooth",
    "CAMERA": "Câmera",
    "PRINTER": "Impressora",
    "MEDIA": "Áudio",
    "HIDCLASS": "Dispositivo de entrada",
    "NET": "Placa de rede",
    "DISPLAY": "Placa de vídeo",
    "SCSIADAPTER": "Controlador de disco",
}


def classe_pelos_ids(ids: list[str]) -> str:
    for rx, cls in _CLASSE_POR_ID:
        if any(re.match(rx, i, re.I) for i in ids):
            return cls
    return ""


def win_major(sysinfo: dict) -> int:
    return 11 if int(sysinfo.get("build") or 0) >= 22000 else 10


def x64(sysinfo: dict) -> bool:
    return (sysinfo.get("arch") or "").upper() in ("AMD64", "X64")


# --------------------------------------------------------------------------- fonte: Lenovo


def _txt(el, path, default=""):
    x = el.find(path)
    return (x.text or "").strip() if x is not None and x.text else default


def fonte_lenovo(sysinfo: dict, devs: list[dict], sistema: list[dict]) -> str:
    model = (sysinfo.get("model") or "").strip().upper()
    mt = model[:4]
    if not re.fullmatch(r"[0-9A-Z]{4}", mt):
        return "modelo sem Machine Type reconhecível"
    wins = ["Win11", "Win10"] if win_major(sysinfo) == 11 else ["Win10"]
    cat = None
    for w in wins:
        try:
            cat = cached(f"https://download.lenovo.com/catalog/{mt}_{w}.xml", f"lenovo_{mt}_{w}.xml")
            osu = w
            break
        except urllib.error.HTTPError:
            continue
    if cat is None:
        return f"Lenovo não publica catálogo para MT {mt} (linha consumer?)"
    root = _xml_seguro(cat, "Lenovo")
    pkgs = [
        (
            p.findtext("location"),
            p.findtext("category"),
            _txt(p, "checksum"),
        )
        for p in root.findall("package")
    ]

    def baixa(item):
        loc, catg, chk = item
        b = cached(loc, "lenovo_pkg_" + loc.rsplit("/", 1)[-1], 72)
        if chk and hashlib.sha256(b).hexdigest().lower() != chk.lower():
            CACHE.joinpath("lenovo_pkg_" + loc.rsplit("/", 1)[-1]).unlink(missing_ok=True)
            b = http_get(loc)
            if hashlib.sha256(b).hexdigest().lower() != chk.lower():
                raise RuntimeError("checksum do descritor não confere: " + loc)
        return loc, catg, b

    with cf.ThreadPoolExecutor(8) as ex:
        res = list(_map_no_contexto(ex, lambda i: _safe(baixa, i), pkgs))
    n = 0
    for r in res:
        if not r:
            continue
        loc, catg, b = r
        try:
            p = _xml_seguro(re.sub(rb"<\?pcdDescriptor[^>]*\?>", b"", b.lstrip(b"\xef\xbb\xbf")), f"Lenovo {loc}")
        except ET.ParseError:
            continue
        pid = p.get("id")
        title = _txt(p, "Title/Desc")
        pver = p.get("version")
        rel = _txt(p, "ReleaseDate")
        base = loc.rsplit("/", 1)[0]
        inst = p.find("Files/Installer/File")
        fname = _txt(inst, "Name") if inst is not None else ""
        cand_base = {
            "cid": f"LEN:{pid}",
            "source": "OEM",
            "source_name": f"Lenovo ({mt}, {osu})",
            "title": title,
            "pkg_version": pver,
            "date": rel,
            "category": catg,
            "url": f"{base}/{fname}" if fname else "",
            "file": fname,
            "sha256": _txt(inst, "CRC").upper() if inst is not None else "",
            "size": int(_txt(inst, "Size", "0") or 0) if inst is not None else 0,
            "extract": _txt(p, "ExtractCommand"),
            "install": _txt(p, "Install/Cmdline"),
            "install_rc": (p.find("Install").get("rc") if p.find("Install") is not None else "0") or "0",  # type: ignore[union-attr]
            "readme": f"{base}/{_txt(p, 'Files/Readme/File/Name')}" if p.find("Files/Readme/File") is not None else "",
            "kind": "firmware" if re.search(r"BIOS|Firmware", catg or "", re.I) else "driver",
        }
        # Reboot type 1/4/5 = o instalador reinicia ou desliga o PC por conta própria: nunca no automático
        rb = p.find("Reboot")
        if rb is not None and (rb.get("type") or "") in ("1", "4", "5"):
            cand_base["manual"] = "o instalador da Lenovo reinicia o PC sozinho; instale à parte, com tudo salvo"
        # IDs de hardware do pacote e versão do driver que ele instala
        drv_ver: dict[str, str] = {}
        ids: set[str] = set()
        for drvel in p.iter("_Driver"):
            hid = _txt(drvel, "HardwareID").upper()
            if hid:
                ids.add(hid)
                drv_ver[hid] = _txt(drvel, "Version").rstrip("^")
        for pn in p.iter("_PnPID"):
            if pn.text:
                ids.add(pn.text.strip().upper())
        if not ids:
            continue  # pacote sem Hardware ID (BIOS, firmware, utilitário): BIOS o usuário confere por conta própria
        for d in devs:
            hits = [(h, i) for i in ids for h in [id_match(d["mids"], i)] if h]
            if not hits:
                continue
            # o ID mais específico do aparelho que o pacote cobre
            hits.sort(key=lambda x: (len(x[0]), bool(drv_ver.get(x[1]))), reverse=True)
            hit, key = hits[0]
            v = drv_ver.get(key) or next((drv_ver[i] for _, i in hits if drv_ver.get(i)), "")
            d["cands"].append(
                dict(
                    cand_base,
                    version=limpa_ver(v or pver, d.get("ver")),
                    version_is_pkg=not v,
                    match_id=hit,
                    level=("exato" if especificidade_pacote(key) == "exato" else "chip")
                    if hit in d["hwids"]
                    else "modelo",
                )
            )
            n += 1
    return f"ok - {len(pkgs)} pacotes do modelo, {n} associações"


def _safe(fn, *a):
    try:
        return fn(*a)
    except Exception as e:
        log(f"   aviso: {e}")
        return None


# --------------------------------------------------------------------------- fonte: Dell

DELL_OS = {11: ("W21P4", "W11TM"), 10: ("W10P4", "WT64A")}


def fonte_dell(sysinfo: dict, devs: list[dict], sistema: list[dict]) -> str:
    sku = (sysinfo.get("sku") or "").strip().upper()
    if not re.fullmatch(r"[0-9A-F]{4}", sku):
        return f"SystemSKU '{sku}' não é um System ID Dell"
    xml = cab_xml("https://downloads.dell.com/catalog/CatalogPC.cab", "dell_CatalogPC.cab", 24)
    root = _xml_seguro(xml, "Dell")
    oscodes = DELL_OS[win_major(sysinfo)]
    n = tot = 0
    for sc in root.iter("SoftwareComponent"):
        if not any((m.get("systemID") or "").upper() == sku for m in sc.iter("Model")):
            continue
        if not any(o.get("osCode") in oscodes for o in sc.iter("OperatingSystem")):
            continue
        ct = sc.find("ComponentType")
        ctype = ct.get("value") if ct is not None else ""
        if ctype not in ("DRVR", "BIOS", "FRMW"):
            continue
        tot += 1
        name = (sc.findtext("Name/Display") or "").strip()
        catg = (sc.findtext("Category/Display") or "").strip()
        rel = sc.get("releaseDate") or ""
        with contextlib.suppress(ValueError):
            rel = dt.datetime.strptime(rel, "%B %d, %Y").strftime("%Y-%m-%d")
        path = sc.get("path") or ""
        cand_base = {
            "cid": f"DELL:{sc.get('releaseID')}",
            "source": "OEM",
            "source_name": f"Dell (SKU {sku})",
            "title": name,
            "pkg_version": f"{sc.get('vendorVersion')} ({sc.get('dellVersion')})",
            "version": sc.get("vendorVersion"),
            "date": rel,
            "category": catg,
            "url": f"https://downloads.dell.com/{path}",
            "file": path.rsplit("/", 1)[-1],
            "md5": (sc.get("hashMD5") or "").upper(),
            "size": int(sc.get("size") or 0),
            "kind": "firmware" if ctype in ("BIOS", "FRMW") else "driver",
            "readme": (sc.find("ImportantInfo").get("URL") if sc.find("ImportantInfo") is not None else ""),  # type: ignore[union-attr]
        }
        pcis = []
        for pi in sc.iter("PCIInfo"):
            ven, dev = (pi.get("vendorID") or "").upper(), (pi.get("deviceID") or "").upper()
            sv, sd = (pi.get("subVendorID") or "").upper(), (pi.get("subDeviceID") or "").upper()
            if ven and dev:
                pcis.append(f"PCI\\VEN_{ven}&DEV_{dev}" + (f"&SUBSYS_{sd}{sv}" if sv and sd else ""))
        if ctype in ("BIOS", "FRMW"):
            continue  # BIOS/firmware: o programa não consulta nem baixa (o usuário confere por conta própria)
        casou = False
        for d in devs:
            for pid in pcis:
                hit = id_match(d["mids"], pid)
                if hit:
                    d["cands"].append(dict(cand_base, match_id=hit, level="exato" if "SUBSYS" in pid else "modelo"))
                    casou = True
                    n += 1
                    break
        if not casou and not pcis:
            # Dell não informa HWID para este pacote: aplicável ao modelo, conferir pelo nome
            sistema.append(
                dict(
                    cand_base,
                    match_id=f"modelo {sku}",
                    level="modelo",
                    status="VERIFICAR",
                    note="Dell não publica Hardware ID deste pacote; compare pelo nome",
                )
            )
    return f"ok - {tot} pacotes para o SKU {sku}, {n} associações"


# --------------------------------------------------------------------------- fonte: HP


def fonte_hp(sysinfo: dict, devs: list[dict], sistema: list[dict]) -> str:
    plat = (sysinfo.get("bbproduct") or "").strip().upper()
    if not re.fullmatch(r"[0-9A-F]{4}", plat):
        return f"BaseBoard '{plat}' não é um Platform ID HP"
    pl = cab_xml("https://hpia.hpcloud.hp.com/ref/platformList.cab", "hp_platformList.cab", 72)
    root = _xml_seguro(pl, "HP")
    alvo = None
    for p in root.iter("Platform"):
        ids = [s.strip().upper() for s in (p.findtext("SystemID") or "").split(",")]
        if plat in ids:
            alvo = p
            break
    if alvo is None:
        return f"Platform ID {plat} não consta na lista da HP"
    w11 = win_major(sysinfo) == 11
    disp = (sysinfo.get("display") or "").upper()
    oss = []
    for o in alvo.findall("OS"):
        if (o.findtext("IsWindows11") == "true") != w11 or o.findtext("OSArchitecture") != "64":
            continue
        oss.append(
            (
                (o.findtext("OSReleaseIdDisplay") or "").upper() == disp,
                int(o.findtext("OSBuildId") or 0),
                o.findtext("OSVersion"),
                o.findtext("OSReleaseIdFilename"),
            )
        )
    if not oss:
        return f"HP não tem referência de Windows {11 if w11 else 10} para {plat}"
    oss.sort(reverse=True)
    pl_low = plat.lower()
    ref = None
    # a lista da HP às vezes cita versões cujo arquivo de referência não existe: tenta em ordem
    for _, _, osv, rid in oss:
        for r_ in dict.fromkeys([rid, (rid or "").lower(), (rid or "").upper()]):
            url = f"https://hpia.hpcloud.hp.com/ref/{pl_low}/{pl_low}_64_{osv}.{r_}.cab"
            try:
                ref = _xml_seguro(cab_xml(url, f"hp_{pl_low}_{osv}.{r_}.cab", 24), "HP")
                rid = r_
                break
            except urllib.error.HTTPError:
                continue
        if ref is not None:
            break
    if ref is None:
        return f"HP não publica arquivo de referência para {plat} neste Windows"
    sp = {}
    for ui in ref.findall("Solutions/UpdateInfo"):
        sp[ui.findtext("Id")] = ui
    modelo = alvo.findtext("ProductName") or plat
    n = 0
    vistos = set()

    def cand(ui, spid):
        catg = ui.findtext("Category") or ""
        return {
            "cid": f"HP:{spid}",
            "source": "OEM",
            "source_name": f"HP ({modelo}, {osv}.{rid})",
            "title": ui.findtext("Name"),
            "pkg_version": ui.findtext("Version"),
            "version": ui.findtext("Version"),
            "version_is_pkg": True,
            "date": ui.findtext("DateReleased"),
            "category": catg,
            "url": "https://" + (ui.findtext("Url") or "").split("://")[-1],
            "file": (ui.findtext("Url") or "").rsplit("/", 1)[-1],
            "sha256": (ui.findtext("SHA256") or "").upper(),
            "size": int(ui.findtext("Size") or 0),
            "readme": "https://" + (ui.findtext("ReleaseNotesUrl") or "").split("://")[-1],
            "kind": "firmware" if re.search(r"BIOS|Firmware", catg, re.I) else "driver",
        }

    for dv in ref.iter("Device"):
        hid = (dv.findtext("HardwareId") or "").strip().upper()
        if not hid:  # algumas referências só trazem DeviceId (ID + instância)
            hid = "\\".join((dv.findtext("DeviceId") or "").strip().upper().split("\\")[:2])
        refs = [u.get("IdRef") for u in dv.findall("Solutions/UpdateInfo")]
        if not hid or not refs:
            continue
        for d in devs:
            hit = id_match(d["mids"], hid)
            if not hit:
                continue
            for r in refs:
                if r in sp and (d["id"], r) not in vistos:
                    vistos.add((d["id"], r))
                    nivel = (
                        "exato" if especificidade(hit) == "exato" and especificidade_pacote(hid) == "exato" else "chip"
                    )
                    d["cands"].append(dict(cand(sp[r], r), match_id=hit, level=nivel))
                    n += 1
    return f"ok - {len(sp)} softpaqs na referência {osv}.{rid}, {n} associações"


# --------------------------------------------------------------------------- fonte: NVIDIA (site oficial)
# O site nvidia.com/drivers usa por trás dois serviços: a lista de produtos (lookupValueSearch) e a busca de driver
# (DriverManualLookup), que informa versão, se é WHQL/beta e o link oficial. Não são documentados pela NVIDIA:
# se mudarem, esta fonte falha sozinha e o programa segue com o Windows Update e o Catálogo.

NV_LISTA = "https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID={tipo}&ParentID={pai}"
NV_BUSCA = (
    "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php"
    "?func=DriverManualLookup&psid={psid}&pfid={pfid}&osID={osid}&languageCode=1033&beta=0&isWHQL=1"
    "&dch=1&upCRD=0&sort1=0&numberOfResults=1"
)
NV_OS = {11: 135, 10: 57}  # Windows 11 / Windows 10 64 bits


def eh_nvidia(d: dict) -> bool:
    return d.get("cls") == "DISPLAY" and any(re.search(r"\\VEN_10DE&", h) for h in d.get("hwids", []))


def nv_de_windows(v: str | None) -> str:
    """Versão do Windows (32.0.15.6636) -> versão da NVIDIA (566.36). Já no formato NVIDIA, devolve igual."""
    p = list(re.findall(r"\d+", v or ""))
    if len(p) == 2:
        return f"{int(p[0])}.{p[1]}"
    if len(p) < 4:
        return v or ""
    dig = p[2][-1] + p[3].zfill(4)  # 15.6636 -> "5" + "6636"
    return f"{int(dig[:3])}.{dig[3:]}"


def windows_de_nv(nv: str, prefixo: str = "32.0") -> str:
    """566.36 -> 32.0.15.6636 (o prefixo não muda a comparação: comparamos pelo número da NVIDIA)."""
    a, b = (nv.split(".") + ["0"])[:2]
    dig = a.zfill(3) + b.zfill(2)[:2]
    return f"{prefixo}.1{dig[0]}.{dig[1:]}"


def _nv_norm(nome: str) -> str:
    n = re.sub(r"\(r\)|\(tm\)|®|™|nvidia", " ", (nome or "").lower())
    n = re.sub(r"\bwith max-q design\b|\bmax-q\b", " ", n)
    return re.sub(r"\s+", " ", n).strip()


def _nv_lista(tipo: int, pai: int | str = "") -> list[tuple[str, str]]:
    xml = cached(NV_LISTA.format(tipo=tipo, pai=pai), f"nv_lista_{tipo}_{pai}.xml", 24 * 7, timeout=40)
    raiz = _xml_seguro(xml, "NVIDIA")
    return [(_txt(v, "Name"), _txt(v, "Value")) for v in raiz.iter("LookupValue") if _txt(v, "Value")]


def nv_produto(nome: str, notebook: bool) -> tuple[str, str, str] | None:
    """(psid, pfid, nome do produto) na lista oficial da NVIDIA, preferindo a série de notebook em notebook."""
    alvo = _nv_norm(nome)
    alvos = (
        [alvo]
        + ([alvo + " laptop gpu"] if notebook and "laptop" not in alvo else [])
        + ([alvo.replace(" laptop gpu", "")] if "laptop gpu" in alvo else [])
    )
    series = [s for s in _nv_lista(2, 1) if re.search(r"geforce|titan", s[0], re.I)]
    series.sort(key=lambda s: ("notebook" in s[0].lower()) != notebook)  # a do tipo do PC primeiro
    for _nome_serie, psid in series:
        try:
            produtos = _nv_lista(3, psid)
        except Exception:  # uma série que falha não impede as outras
            produtos = []
        for nome_prod, pfid in produtos:
            if _nv_norm(nome_prod) in alvos:
                return psid, pfid, nome_prod
    return None


def nv_driver(psid: str, pfid: str, osid: int) -> dict | None:
    t = http_get(NV_BUSCA.format(psid=psid, pfid=pfid, osid=osid), timeout=40).decode("utf-8", "replace")
    j = json.loads(t)
    for item in j.get("IDS") or []:
        info = item.get("downloadInfo") or {}
        if str(info.get("Success", "1")) != "1" or not info.get("DownloadURL"):
            continue
        return {
            "versao": str(info.get("Version") or ""),
            "url": info["DownloadURL"],
            "nome": urllib.parse.unquote(info.get("Name") or ""),
            "beta": str(info.get("IsBeta", "0")) == "1",
            "whql": str(info.get("IsWHQL", "1")) == "1",
            "data": str(info.get("ReleaseDateTime") or "")[:40],
            "tamanho": str(info.get("DownloadURLFileSize") or ""),
            "id": str(info.get("ID") or ""),
        }
    return None


def fonte_nvidia(sysinfo: dict, devs: list[dict]) -> str:
    achados = []
    for d in devs:
        if not eh_nvidia(d):
            continue
        prod = nv_produto(d.get("name") or "", bool(sysinfo.get("notebook")))
        if not prod:
            achados.append(f"{d.get('name')}: produto não encontrado na lista da NVIDIA")
            continue
        psid, pfid, nome_prod = prod
        info = nv_driver(psid, pfid, NV_OS[win_major(sysinfo)])
        if not info or info["beta"] or not info["whql"] or not re.fullmatch(r"\d{3}\.\d{2}", info["versao"]):
            achados.append(f"{nome_prod}: sem driver WHQL estável")
            continue
        if not _no_dominio(info["url"], "nvidia.com"):
            achados.append(f"{nome_prod}: link fora do domínio da NVIDIA, ignorado")
            continue
        prefixo = ".".join((d.get("ver") or "32.0").split(".")[:2])
        d["cands"].append(
            {
                "cid": f"NV:{info['id'] or info['versao']}",
                "source": "NV",
                "source_name": "NVIDIA (site oficial)",
                "title": f"NVIDIA {info['nome'] or 'Game Ready Driver'} {info['versao']} ({nome_prod})",
                "version": windows_de_nv(info["versao"], prefixo),
                "nv_version": info["versao"],
                "date": info["data"],
                "provider": "NVIDIA",
                "match_id": d["hwids"][0] if d["hwids"] else "",
                "level": "fabricante",
                "kind": "driver",
                "url": info["url"],
                "file": info["url"].rsplit("/", 1)[-1],
                "signer": "NVIDIA",
                "category": "Display",
                "size": 0,
            }
        )
        achados.append(f"{nome_prod}: {info['versao']}")
    return "ok - " + "; ".join(achados) if achados else "ok - nenhuma placa NVIDIA"


# --------------------------------------------------------------------------- fonte: AMD (site oficial)
# A AMD publica, para o instalador do Adrenalin, um version.json que aponta para os detalhes de cada pacote WHQL
# (versão, link, notas e a lista de chips aceitos no formato DEV-REV). Beta fica num arquivo separado e não é usado.

AMD_VERSAO = "https://drivers.amd.com/drivers/installer/json/version.json"


def eh_amd_video(d: dict) -> bool:
    return d.get("cls") == "DISPLAY" and any(re.search(r"\\VEN_1002&", h) for h in d.get("hwids", []))


def amd_sku(d: dict) -> str:
    """'1636-C7' a partir de PCI\\VEN_1002&DEV_1636&...&REV_C7."""
    for h in d.get("hwids", []):
        m = re.search(r"VEN_1002&DEV_([0-9A-F]{4}).*&REV_([0-9A-F]{2})", h)
        if m:
            return f"{m.group(1)}-{m.group(2)}"
    return ""


def amd_pacotes() -> list[dict]:
    """Pacotes WHQL publicados pela AMD (podem ser vários: linha atual e linhas de placas mais antigas)."""
    idx = json.loads(cached(AMD_VERSAO, "amd_version.json", 12, timeout=40).decode("utf-8-sig"))
    urls = [
        v["url"]
        for k, v in idx.items()
        if isinstance(v, dict)
        and v.get("url")
        and re.search(r"whql", k, re.I)
        and not re.search(r"beta", k, re.I)
        and re.search(r"consumer", k, re.I)
    ]
    out, vistos = [], set()
    for u in dict.fromkeys(urls):
        if not _no_dominio(u, "amd.com", "ati.com"):
            continue
        nome = "amd_" + hashlib.sha1(u.encode(), usedforsecurity=False).hexdigest()[:12] + ".json"  # só nomeia o cache
        dados = json.loads(cached(u, nome, 12, timeout=40).decode("utf-8-sig"))
        for p in dados if isinstance(dados, list) else [dados]:
            if p.get("fullbuild") and p["fullbuild"] not in vistos:
                vistos.add(p["fullbuild"])
                out.append(p)
    return out


def amd_versao_instalada(instance_id: str) -> str:
    """Versão de lançamento da AMD gravada pelo driver instalado (mesmo formato do site: 26.20.29.02-...)."""
    ps = (
        "$k=(Get-PnpDeviceProperty -InstanceId '"
        + instance_id.replace("'", "''")
        + "' -KeyName DEVPKEY_Device_Driver).Data;"
        '(Get-ItemProperty "HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Class\\$k" -ErrorAction Stop).ReleaseVersion'
    )
    try:
        return powershell(ps, 60).strip().splitlines()[-1].strip()
    except Exception:
        return ""


def _amd_num(v: str) -> tuple:
    return vtuple((v or "").split("-")[0])


def fonte_amd(sysinfo: dict, devs: list[dict]) -> str:
    pacotes = amd_pacotes()
    achados = []
    for d in devs:
        if not eh_amd_video(d):
            continue
        sku = amd_sku(d)
        aceitos = [
            p
            for p in pacotes
            if sku
            and sku in (p.get("skus") or [])
            and estavel({"title": p.get("edition"), "version": p.get("externalbuildversion")})
        ]
        if not aceitos:
            achados.append(f"{d.get('name')} ({sku or 'sem ID'}): não consta na lista de placas do Adrenalin WHQL")
            continue
        p = max(aceitos, key=lambda p: _amd_num(p.get("internalbuildversion") or ""))
        url = p["fullbuild"]
        if not _no_dominio(url, "amd.com", "ati.com"):
            achados.append(f"{d.get('name')}: link fora do domínio da AMD, ignorado")
            continue
        d["amd_release"] = amd_versao_instalada(d["id"]) if d.get("id") else ""
        d["cands"].append(
            {
                "cid": f"AMD:{p.get('externalbuildversion')}",
                "source": "AMD",
                "source_name": "AMD (site oficial)",
                "title": f"{p.get('edition') or 'AMD Software: Adrenalin Edition'} {p.get('externalbuildversion')}",
                "version": (p.get("internalbuildversion") or "").split("-")[0],
                "amd_version": p.get("externalbuildversion"),
                "date": p.get("releasedate"),
                "provider": "Advanced Micro Devices",
                "match_id": sku,
                "level": "fabricante",
                "kind": "driver",
                "url": url,
                "file": url.rsplit("/", 1)[-1],
                "signer": "Advanced Micro Devices",
                "readme": p.get("releasenotes") or "",
                "category": "Display",
                # a AMD só entrega o instalador para quem baixa pelo site dela (download direto devolve uma página):
                # o programa avisa e abre a página oficial; não baixa nem instala
                "manual": "a AMD só libera o download pelo site dela: use o botão 'Abrir site da AMD'",
                "pagina": p.get("releasenotes") or "https://www.amd.com/en/support/download/drivers.html",
                "size": int(float(p.get("fullbuildfilesize") or 0) * 1e6),
            }
        )
        achados.append(
            f"{d.get('name')} ({sku}): Adrenalin {p.get('externalbuildversion')}"
            + ("" if d["amd_release"] else " (versão instalada não informada pelo driver: não comparado)")
        )
    return "ok - " + "; ".join(achados) if achados else "ok - nenhuma placa AMD"


# --------------------------------------------------------------------------- fonte: Windows Update

PS_WU = r"""
$ErrorActionPreference='Stop'
$s=New-Object -ComObject Microsoft.Update.Session
$q=$s.CreateUpdateSearcher()
$mu=(New-Object -ComObject Microsoft.Update.ServiceManager).Services | Where-Object { $_.ServiceID -eq '7971f918-a847-4430-9279-4a52d1efe18d' }
if($mu){ $q.ServerSelection=3; $q.ServiceID=$mu.ServiceID }
$r=$q.Search("IsInstalled=0 and Type='Driver' and IsHidden=0")
@($r.Updates | ForEach-Object {
  [pscustomobject]@{ id=$_.Identity.UpdateID; title=$_.Title; hwid=$_.DriverHardwareID
    mfr=$_.DriverManufacturer; provider=$_.DriverProvider; model=$_.DriverModel; cls=$_.DriverClass
    date=$(if($_.DriverVerDate){$_.DriverVerDate.ToString('yyyy-MM-dd')}else{$null})
    size=[int64]$_.MaxDownloadSize }
}) | ConvertTo-Json -Depth 3 -Compress
"""


def fonte_wu(sysinfo: dict, devs: list[dict]) -> str:
    out = powershell(PS_WU, timeout=900)
    if not out:
        return "ok - nenhum driver pendente"
    itens = json.loads(out)
    if isinstance(itens, dict):
        itens = [itens]
    n = 0
    for u in itens:
        hid = (u.get("hwid") or "").upper()
        prov = u.get("provider") or u.get("mfr") or ""
        vm = re.findall(r"\d+(?:\.\d+){2,3}", u.get("title") or "")
        for d in devs:
            hit = id_match(d["mids"], hid)
            if hit:
                d["cands"].append(
                    {
                        "cid": f"WU:{u['id']}",
                        "source": "WU",
                        "source_name": "Windows Update",
                        "title": u.get("title"),
                        "version": vm[-1] if vm else "",
                        "date": u.get("date"),
                        "provider": prov,
                        "match_id": hit,
                        "level": especificidade(hit),
                        "size": u.get("size") or 0,
                        "kind": "driver",
                        "category": u.get("cls"),
                        "url": f"https://www.catalog.update.microsoft.com/Search.aspx?q={urllib.parse.quote(hid)}",
                    }
                )
                n += 1
    return f"ok - {len(itens)} drivers oferecidos, {n} associados a dispositivos"


# --------------------------------------------------------------------------- fonte: MS Update Catalog

CAT_SEARCH = "https://www.catalog.update.microsoft.com/Search.aspx?q="
ROW = re.compile(r'<tr id="([0-9a-f-]{36})_R\d+".*?</tr>', re.S | re.I)


def _cell(row: str, uid: str, c: int) -> str:
    m = re.search(rf'id="{uid}_C{c}_R\d+"[^>]*>(.*?)</td>', row, re.S)
    return html.unescape(re.sub(r"<[^>]+>", " ", m.group(1))).strip() if m else ""


def catalogo_busca(q: str) -> list[dict]:
    key = hashlib.sha1(q.encode(), usedforsecurity=False).hexdigest()[:16]  # só nomeia o cache
    b = cached(CAT_SEARCH + urllib.parse.quote(q), f"mucat_{key}.html", 24, timeout=45)
    t = b.decode("utf-8", "replace")
    rows = []
    for m in ROW.finditer(t):
        uid, row = m.group(1), m.group(0)
        size = re.search(rf'id="{uid}_originalSize">(\d+)<', row)
        rows.append(
            {
                "id": uid,
                "title": re.sub(r"\s+", " ", _cell(row, uid, 1)),
                "products": re.sub(r"\s+", " ", _cell(row, uid, 2)),
                "classif": _cell(row, uid, 3),
                "date": _cell(row, uid, 4),
                "version": _cell(row, uid, 5),
                "size": int(size.group(1)) if size else 0,
            }
        )
    return rows


def catalogo_detalhe(uid: str) -> dict:
    """Página oficial do update: lista 'Supported Hardware IDs', provedor e versão reais."""
    b = cached(
        f"https://www.catalog.update.microsoft.com/ScopedViewInline.aspx?updateid={uid}",
        f"mucat_det_{uid}.html",
        24 * 7,
        timeout=45,
    )
    t = b.decode("utf-8", "replace")
    hw = set()
    i = t.find('id="driverhwIDs"')
    if i >= 0:
        j = t.find("</div>\r\n            </div>", i)
        bloco = t[i : j if j > 0 else i + 2_000_000]
        hw = {
            html.unescape(x).strip().upper()
            for x in re.findall(r'<div style="padding-bottom: 0.3em;">\s*(.*?)\s*</div>', bloco, re.S)
        }
    txt = re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", " ", t)))

    def campo(rot):
        m = re.search(rot + r":\s*(.*?)\s+(?:Driver |Version|More information|Support Url|Company)", txt)
        return m.group(1).strip() if m else ""

    ver = re.search(r"Driver Provider:.*?Version:\s*(\S+)", txt)
    return {
        "hwids": hw,
        "provider": campo("Driver Provider"),
        "manufacturer": campo("Driver Manufacturer"),
        "model": campo("Driver Model"),
        "version": ver.group(1) if ver else "",
    }


def _alvo_catalogo(d: dict) -> bool:
    if d["sem_driver"] and d["hwids"]:
        return True  # aparelho conectado sem driver (impressora, webcam, controle...): procura em qualquer barramento
    if d["bus"] not in {"PCI", "USB", "HDAUDIO", "INTELAUDIO", "ACPI", "BTH", "SD", "HID"}:
        return False
    if any(c["source"] == "OEM" and c.get("level") == "exato" for c in d["cands"]):
        return False  # o fabricante do PC já validou ESTA peça; só pelo chip não basta (a placa pode ter sido trocada)
    if d["inbox"] and driver_de_classe(d):
        return False
    return not d["inbox"] or d["cls"] in CLASSES_CRITICAS or d["bus"] in ("PCI", "ACPI", "HDAUDIO", "INTELAUDIO")


def fonte_catalogo(sysinfo: dict, devs: list[dict], limite: int = 150) -> str:
    alvo = [d for d in devs if _alvo_catalogo(d)]
    w = win_major(sysinfo)
    stats = {"buscas": 0, "rejeitados": 0, "aceitos": 0}

    def busca_dev(d):
        tentados = 0
        meus = set(d["hwids"])
        for hid in d["hwids"]:
            if tentados >= 3 or stats["buscas"] >= limite:
                break
            if hid.count("&") == 0 and d["bus"] in ("PCI", "HDAUDIO", "INTELAUDIO"):
                break
            tentados += 1
            stats["buscas"] += 1
            rows = _safe(catalogo_busca, hid) or []
            ok = []
            for r in rows:
                txt = (r["title"] + " " + r["products"]).upper()
                if x64(sysinfo) and "ARM64" in txt and "X64" not in txt and "AMD64" not in txt:
                    continue
                if f"WINDOWS {w}" in txt:
                    r["os_score"] = 2
                elif "WINDOWS 10" in txt or "WINDOWS 11" in txt:
                    r["os_score"] = 1
                else:
                    continue
                if not vtuple(r["version"]) or r["version"].lower() == "n/a":
                    vm = re.findall(r"\d+(?:\.\d+){2,3}", r["title"])
                    r["version"] = vm[-1] if vm else ""
                ok.append(r)
            ok.sort(key=lambda r: (r["os_score"], vtuple(r["version"])), reverse=True)
            aceitos = 0
            for r in ok[:6]:
                det = _safe(catalogo_detalhe, r["id"])
                if not det:
                    continue
                # a busca do Catalog é textual: só aceita se o Hardware ID do aparelho
                # estiver literalmente na lista oficial do pacote
                casados = [h for h in d["mids"] if h in det["hwids"]] if det["hwids"] else []
                if not casados or re.fullmatch(r"microsoft( corporation)?", det["provider"], re.I):
                    stats["rejeitados"] += 1
                    continue
                m = casados[0]
                aceitos += 1
                stats["aceitos"] += 1
                d["cands"].append(
                    {
                        "cid": f"CAT:{r['id']}",
                        "source": "CAT",
                        "source_name": "Microsoft Update Catalog",
                        "title": r["title"],
                        "version": det["version"] or r["version"],
                        "date": r["date"],
                        "size": r["size"],
                        "match_id": m,
                        "level": especificidade(m),
                        "kind": "driver",
                        "category": r["classif"],
                        "products": r["products"],
                        "uid": r["id"],
                        "provider": det["provider"],
                        "model": det["model"],
                        "url": f"https://www.catalog.update.microsoft.com/ScopedViewInline.aspx?updateid={r['id']}",
                    }
                )
                if aceitos >= 2:
                    break
            if aceitos:
                return
        _ = meus

    with cf.ThreadPoolExecutor(6) as ex:
        list(_map_no_contexto(ex, busca_dev, alvo))
    return (
        f"ok - {len(alvo)} dispositivos, {stats['buscas']} buscas; {stats['aceitos']} pacotes confirmados "
        f"pela lista oficial de Hardware IDs, {stats['rejeitados']} rejeitados (ID não confere ou genérico Microsoft)"
    )


# --------------------------------------------------------------------------- análise


# Peças em que o pacote do fabricante do PC é só o driver do fabricante da peça repassado (e atrasado):
# vale a versão estável mais nova entre os dois. Nas demais (áudio, chipset, disco, térmico, touchpad, câmera...)
# o fabricante do PC adapta o driver ao modelo e a versão validada por ele vence.
CLASSES_MAIS_NOVA_DA_PECA = {"NET", "BLUETOOTH", "DISPLAY"}
# peças em que o driver genérico do fabricante da peça perde ajustes do modelo e vale VOLTAR para o validado pelo PC
# (chipset, disco e térmico ficam de fora: trocar para versão mais antiga ali é arriscado)
CLASSES_VALIDADA_PELO_PC = {"MEDIA", "AUDIOENDPOINT"}


def _formato_comparavel(d: dict):
    """NVIDIA: compara pelo número da NVIDIA (566.36), não pelo prefixo do Windows (31.0 x 32.0), que muda com o WDDM."""
    return nv_de_windows if eh_nvidia(d) else (lambda v: v)


def _versao_comparavel(d: dict):
    f = _formato_comparavel(d)
    return lambda v: vtuple(f(v))


def _nivel_confianca(c: dict, peca: tuple[str, str] | None, pc_oem: str) -> int | None:
    """0 = fabricante do PC validou ESTA peça (ID exato no catálogo dele); 1 = driver do fabricante da peça;
    2 = fabricante do PC só pelo chip (a placa pode ter sido trocada); None = não serve."""
    if c["source"] == "OEM":
        return 0 if c.get("level") == "exato" else 2
    prov = c.get("provider") or ""
    if re.fullmatch(r"microsoft( corporation)?", prov.strip(), re.I) and not (peca and peca[0] == "Microsoft"):
        return None  # genérico (a não ser que a peça seja da própria Microsoft: controle Xbox, Surface...)
    if peca is None:  # fabricante do chip desconhecido: vale a regra de antes (ID exato)
        return 1
    if re.search(peca[1], prov, re.I):
        return 1
    if pc_oem and re.search(PROVEDOR_OEM.get(pc_oem, "$^"), prov, re.I):
        return 2  # pacote do fabricante do PC publicado na Microsoft, para este mesmo ID
    return None  # terceiro que reempacota driver de outro fabricante: não


def eh_firmware(d: dict) -> bool:
    """Firmware do sistema (UEFI/BIOS, Thunderbolt, EC...): o Windows Update o oferece como 'driver', mas é firmware."""
    return (
        d.get("bus") == "UEFI"
        or d.get("cls") == "FIRMWARE"
        or any(
            re.search(r"\bfirmware\b", f"{c.get('category')} {c.get('title')}", re.I) and c["source"] != "OEM"
            for c in d["cands"]
        )
    )


def _avaliar_firmware(d: dict) -> None:
    """BIOS/firmware do sistema: o programa não verifica atualização, não baixa e não instala (decisão do usuário:
    é sensível). A versão instalada aparece na Saúde do PC, e a pessoa confere no site do fabricante."""
    for c in d["cands"]:
        c["kind"] = "firmware"
    d["melhor"], d["alternativas"], d["instaveis"] = None, list(d["cands"]), 0
    d["status"] = "OK"
    d["motivo"] = "firmware/BIOS: o programa não verifica nem instala; veja a versão na Saúde do PC"


def avaliar(d: dict) -> None:
    if eh_firmware(d):
        _avaliar_firmware(d)
        return
    amd = [c for c in d["cands"] if c["source"] == "AMD"]
    if amd:
        rel = d.get("amd_release") or ""
        c = amd[0]
        if rel and _amd_num(c["version"]) > _amd_num(rel):
            # o site da AMD tem Adrenalin estável mais novo, e esta placa está na lista oficial dele: ele é o escolhido
            d["melhor"], d["alternativas"], d["instaveis"] = c, [x for x in d["cands"] if x is not c], 0
            d["fabricante_peca"], d["status"] = "AMD", "ATUALIZAR"
            d["motivo"] = (
                f"Adrenalin instalado {rel.split('-')[0]} → {c['amd_version']} ({c['version']}) disponível no site da AMD; "
                "baixe e instale pela página oficial (botão 'Abrir site da AMD')"
            )
            d["alt_nova"] = None
            return
        d["cands"] = [x for x in d["cands"] if x["source"] != "AMD"]  # não é mais novo (ou não dá para comparar)
    peca = fabricante_peca(d)
    d["fabricante_peca"] = peca[0] if peca else ""
    pc_oem = d.get("pc_oem") or ""
    validos, d["instaveis"] = [], 0
    for c in d["cands"]:
        if c["source"] == "CAT" and c["level"] != "exato":
            continue
        if not estavel(c):  # só versões finais
            d["instaveis"] += 1
            continue
        n = _nivel_confianca(c, peca, pc_oem)
        if n == 0 and d.get("cls") in CLASSES_MAIS_NOVA_DA_PECA:
            n = 1  # Wi-Fi, Bluetooth, rede e vídeo: concorre de igual com o driver do fabricante da peça
        if n is not None:
            c["confianca"] = n
            validos.append(c)
    # 1º quem garante que o driver é DESTA peça; dentro do mesmo nível, a versão estável mais nova
    # (pacote sem versão informada só vence se nenhum outro tiver versão: "sem versão" não é "a mais nova")
    vt = _versao_comparavel(d)
    validos.sort(
        key=lambda c: (
            c["confianca"],
            not vt(c.get("version")),
            tuple(-x for x in vt(c.get("version"))),
            PRIORIDADE[c["source"]],
        )
    )
    d["melhor"] = validos[0] if validos else None
    d["peca_fora_do_catalogo"] = bool(
        peca
        and pc_oem
        and d.get("oem_consultado")
        and d["bus"] in ("PCI", "USB", "HDAUDIO", "BTH")
        and not any(c["source"] == "OEM" and c.get("level") == "exato" for c in d["cands"])
    )
    d["alternativas"] = [c for c in d["cands"] if c is not d["melhor"]]
    atual = d.get("ver")
    b = d["melhor"]
    if d["sem_driver"]:
        d["status"] = "INSTALAR" if b else "SEM DRIVER"
        d["motivo"] = f"erro {d.get('err')} no Gerenciador de Dispositivos" if d.get("err") else "sem driver instalado"
        if d["bus"] in ("ROOT", "SWD") and not b:
            d["motivo"] += (
                " - componente de software do Windows (não é hardware); resolve por Windows Update/Recursos opcionais"
            )
    elif b is None:
        if d["inbox"] and d["cls"] in CLASSES_CRITICAS and not driver_de_classe(d):
            d["status"] = "GENÉRICO"
            d["motivo"] = "driver inbox da Microsoft e nenhuma fonte publica driver específico para este Hardware ID"
        else:
            d["status"] = "OK"
            d["motivo"] = (
                "driver de classe do Windows (correto para este tipo de dispositivo)"
                if d["inbox"]
                else "nenhuma versão mais nova nas fontes"
            )
    else:
        c = vcmp(*map(_formato_comparavel(d), (b.get("version"), atual)))
        if d["inbox"]:
            d["status"] = "SUBSTITUIR"
            d["motivo"] = "driver genérico (inbox) em uso; existe driver específico para este hardware"
        elif c is None:
            d["status"] = "VERIFICAR"
            d["motivo"] = "fonte não informa versão comparável"
        elif c > 0 and b.get("version_is_pkg"):
            d["status"] = "VERIFICAR"
            d["motivo"] = (
                f"fabricante informa só a versão do pacote ({b.get('version')}), não a do driver "
                f"({atual}); confira nas notas antes de instalar"
            )
        elif c > 0:
            d["status"] = "ATUALIZAR"
            d["motivo"] = f"{atual} → {b.get('version')}"
            if b["source"] != "OEM" and d.get("peca_fora_do_catalogo"):
                d["motivo"] += (
                    f" (peça não consta no catálogo do fabricante do PC — trocada ou opcional; "
                    f"driver do fabricante da peça, {d['fabricante_peca']})"
                )
        elif (
            c < 0
            and b["source"] == "OEM"
            and b.get("level") == "exato"
            and not b.get("version_is_pkg")
            and d.get("cls") in CLASSES_VALIDADA_PELO_PC
        ):
            # caso típico: o Windows Update pôs o driver genérico do fabricante da peça (Realtek) por cima do
            # adaptado pelo fabricante do PC; perde-se a afinação de alto-falante, microfone, Dolby, detecção do fone
            d["status"] = "SUBSTITUIR"
            d["motivo"] = (
                f"instalado {atual} é o genérico do fabricante da peça; para {NOME_CLASSE.get(d['cls'], 'esta peça')} "
                f"o certo é o adaptado pelo fabricante do PC ({b.get('version')})"
            )
            b["voltar_versao"] = True
        else:
            d["status"] = "OK"
            d["motivo"] = "instalado é igual ou mais novo que o da fonte"
    # alternativa mais nova não validada pelo OEM
    if b and b["source"] == "OEM":
        fc = _formato_comparavel(d)
        mais_novo = [
            a
            for a in d["alternativas"]
            if a["source"] != "OEM"
            and a.get("level") in ("exato", "fabricante")
            and vcmp(fc(a.get("version")), fc(b.get("version"))) == 1
        ]
        d["alt_nova"] = max(mais_novo, key=lambda a: vtuple(fc(a.get("version"))), default=None)


ORDEM = {"SEM DRIVER": 0, "INSTALAR": 1, "SUBSTITUIR": 2, "ATUALIZAR": 3, "GENÉRICO": 4, "VERIFICAR": 5, "OK": 6}


def fabricante(sysinfo: dict) -> str:
    m = (sysinfo.get("mfr") or "").upper()
    if "LENOVO" in m:
        return "lenovo"
    if "DELL" in m or "ALIENWARE" in m:
        return "dell"
    if m.startswith("HP") or "HEWLETT" in m:
        return "hp"
    for chave, rx in (
        ("asus", r"ASUS"),
        ("acer", r"ACER"),
        ("msi", r"MICRO-STAR|\bMSI\b"),
        ("gigabyte", r"GIGABYTE"),
        ("samsung", r"SAMSUNG"),
        ("microsoft", r"MICROSOFT CORPORATION"),
        ("avell", r"AVELL"),
        ("positivo", r"POSITIVO"),
    ):
        if re.search(rx, m):
            return chave  # sem catálogo público: só serve para reconhecer pacotes da própria marca no Catálogo
    return ""


CATALOGOS_OEM = {"lenovo": "fonte_lenovo", "dell": "fonte_dell", "hp": "fonte_hp"}
OEM_COM_DRIVERS = set(CATALOGOS_OEM)  # catálogos que listam drivers por Hardware ID


def links_oem(sysinfo: dict) -> list[tuple[str, str]]:
    f = fabricante(sysinfo)
    links = []
    if f == "lenovo":
        links.append(
            (
                "Suporte Lenovo do modelo",
                f"https://pcsupport.lenovo.com/products/{(sysinfo.get('model') or '')[:4]}/downloads",
            )
        )
    elif f == "dell":
        links.append(
            (
                "Suporte Dell (pela etiqueta)",
                "https://www.dell.com/support/home/product-support/servicetag/"
                + urllib.parse.quote((sysinfo.get("serial") or "").strip())
                + "/drivers",
            )
        )
    elif f == "hp":
        links.append(("Suporte HP", "https://support.hp.com/drivers"))
    else:
        bb = f"{sysinfo.get('bbmfr') or ''} {sysinfo.get('bbproduct') or ''}".strip()
        if bb:
            links.append(
                (
                    f"Placa-mãe: {bb} (busque no site do fabricante da placa)",
                    "https://www.google.com/search?q=" + urllib.parse.quote(bb + " drivers support"),
                )
            )
    return links


def scan(args) -> dict:
    t0 = time.time()
    OUT.mkdir(parents=True, exist_ok=True)
    log("[1/5] Lendo hardware (WMI/PnP)...")
    sysinfo, devs = inventario()
    log(
        f"      {sysinfo.get('mfr')} {sysinfo.get('model')} | SKU {sysinfo.get('sku')} | placa {sysinfo.get('bbproduct')}"
        f" | BIOS {sysinfo.get('bios')} | {sysinfo.get('os')} build {sysinfo.get('build')}.{sysinfo.get('ubr')}"
    )
    log(f"      {len(devs)} dispositivos físicos")
    fontes = {}
    sistema: list[dict] = []
    f = fabricante(sysinfo)
    log("[2/5] Catálogo oficial do fabricante...")
    if f in CATALOGOS_OEM and not args.sem_oem:
        fn = globals()[CATALOGOS_OEM[f]]
        try:
            fontes["OEM " + f.upper()] = fn(sysinfo, devs, sistema)
        except Exception as e:
            fontes["OEM " + f.upper()] = f"falhou: {e}"
    else:
        fontes["OEM"] = (
            "fabricante sem catálogo público (PC montado ou marca não suportada) - usando WU e Catálogo por Hardware ID"
        )
    log("      " + list(fontes.values())[-1])
    log("[3/5] Windows Update (só busca, nada é instalado)...")
    if not args.sem_wu:
        try:
            fontes["Windows Update"] = fonte_wu(sysinfo, devs)
        except Exception as e:
            fontes["Windows Update"] = f"falhou: {str(e)[:200]}"
        log("      " + fontes["Windows Update"])
    if not getattr(args, "sem_fabricantes", False) and any(eh_amd_video(d) for d in devs):
        log("      Site oficial da AMD (Adrenalin WHQL)...")
        try:
            fontes["AMD (site oficial)"] = fonte_amd(sysinfo, devs)
        except Exception as e:
            fontes["AMD (site oficial)"] = f"falhou: {str(e)[:200]}"
        log("      " + fontes["AMD (site oficial)"])
    if not getattr(args, "sem_fabricantes", False) and any(eh_nvidia(d) for d in devs):
        log("      Site oficial da NVIDIA (Game Ready WHQL)...")
        try:
            fontes["NVIDIA (site oficial)"] = fonte_nvidia(sysinfo, devs)
        except Exception as e:
            fontes["NVIDIA (site oficial)"] = f"falhou: {str(e)[:200]}"
        log("      " + fontes["NVIDIA (site oficial)"])
    log("[4/5] Microsoft Update Catalog por Hardware ID...")
    if not args.sem_catalogo:
        try:
            fontes["MS Update Catalog"] = fonte_catalogo(sysinfo, devs)
        except Exception as e:
            fontes["MS Update Catalog"] = f"falhou: {e}"
        log("      " + fontes["MS Update Catalog"])
    log("[5/5] Analisando...")
    oem_ok = f in OEM_COM_DRIVERS and any(k.startswith("OEM ") and str(v).startswith("ok") for k, v in fontes.items())
    for d in devs:
        d["pc_oem"], d["oem_consultado"] = f, oem_ok
        avaliar(d)
    devs.sort(key=lambda d: (ORDEM[d["status"]], d["cls"], d["name"]))
    estado = {
        "gerado": dt.datetime.now().isoformat(timespec="seconds"),
        "versao": VERSION,
        "system": sysinfo,
        "fontes": fontes,
        "devices": devs,
        "sistema": sistema,
        "links": links_oem(sysinfo),
        "duracao_s": round(time.time() - t0, 1),
    }
    OUT.mkdir(parents=True, exist_ok=True)
    rel = OUT / f"relatorio_{(sysinfo.get('computer') or 'pc')}_{dt.datetime.now():%Y%m%d_%H%M}.html"
    estado["relatorio"] = str(rel)
    _texto_atomico(STATE, json.dumps(estado, ensure_ascii=False, indent=1, default=str))
    _texto_atomico(rel, relatorio_html(estado))
    resumo_console(estado)
    log(f"\nRelatório: {rel}\nEstado:    {STATE}")
    if not args.nao_abrir:
        os.startfile(rel)  # type: ignore[attr-defined]
    return estado


def resumo_console(e: dict) -> None:
    cont: dict[str, int] = {}
    for d in e["devices"]:
        cont[d["status"]] = cont.get(d["status"], 0) + 1
    log("\nResumo: " + " | ".join(f"{k}: {v}" for k, v in sorted(cont.items(), key=lambda x: ORDEM[x[0]])))
    acao = [d for d in e["devices"] if d["status"] in ("SEM DRIVER", "INSTALAR", "SUBSTITUIR", "ATUALIZAR", "GENÉRICO")]
    for d in acao:
        b = d.get("melhor")
        log(
            f"  [{d['status']:<10}] {d['name'][:55]:<55} {d.get('ver') or '-':>16} -> "
            f"{(b or {}).get('version') or '-':<16} {(b or {}).get('cid', '')}"
        )
    for s in e["sistema"]:
        if s.get("status") == "ATUALIZAR":
            log(f"  [FIRMWARE  ] {s['title'][:55]:<55} -> {s.get('version')}  {s['cid']}")


# --------------------------------------------------------------------------- relatório HTML


def _e(x) -> str:
    return html.escape(str(x if x is not None else ""))


def relatorio_html(e: dict) -> str:
    s = e["system"]
    cont: dict[str, int] = {}
    for d in e["devices"]:
        cont[d["status"]] = cont.get(d["status"], 0) + 1
    cards = "".join(
        f'<div class="card st-{_e(k).replace(" ", "")}"><b>{v}</b><span>{_e(k)}</span></div>'
        for k, v in sorted(cont.items(), key=lambda x: ORDEM[x[0]])
    )
    fontes = "".join(f"<li><b>{_e(k)}</b>: {_e(v)}</li>" for k, v in e["fontes"].items())
    links = "".join(f'<li><a href="{_e(u)}" target="_blank" rel="noopener">{_e(t)}</a></li>' for t, u in e["links"])

    def cand_html(c, principal=False):
        if not c:
            return '<span class="mut">—</span>'
        lvl = {"exato": "HWID exato", "modelo": "modelo", "chip": "só chip"}.get(c.get("level"), c.get("level"))
        link = f' <a href="{_e(c.get("url"))}" target="_blank" rel="noopener">abrir</a>' if c.get("url") else ""
        prov = f" · driver de {_e(c['provider'])}" if c.get("provider") and c["source"] != "OEM" else ""
        return (
            f'<div class="{"best" if principal else "alt"}"><span class="src src-{_e(c["source"])}">{_e(c["source_name"])}{prov}</span> '
            f'<b>{_e(c.get("version") or c.get("pkg_version") or "?")}</b> <span class="mut">{_e(c.get("date"))} · {_e(lvl)}</span><br>'
            f"{_e(c.get('title'))}{link}<br><code>{_e(c['cid'])}</code></div>"
        )

    linhas = []
    for d in e["devices"]:
        alts = d.get("alternativas") or []
        alt_html = "".join(cand_html(a) for a in alts[:4])
        extra = ""
        if d.get("peca_fora_do_catalogo"):
            extra += (
                f'<div class="warn">Peça não consta no catálogo do fabricante do PC (trocada ou opcional): '
                f"vale o driver do fabricante da peça ({_e(d.get('fabricante_peca'))}).</div>"
            )
        if d.get("instaveis"):
            extra += f'<div class="mut">{d["instaveis"]} versão(ões) beta/preview descartada(s).</div>'
        if d.get("alt_nova"):
            extra = f'<div class="warn">Há versão mais nova fora do OEM ({_e(d["alt_nova"]["version"])}), não validada pelo fabricante do PC.</div>'
        linhas.append(
            f'<tr class="row st-{_e(d["status"]).replace(" ", "")}" data-st="{_e(d["status"])}">'
            f'<td><span class="pill st-{_e(d["status"]).replace(" ", "")}">{_e(d["status"])}</span></td>'
            f'<td><b>{_e(d["name"])}</b><br><span class="mut">{_e(d["cls"])} · {_e(d.get("mfr"))}'
            f"{' · peça: ' + _e(d['fabricante_peca']) if d.get('fabricante_peca') else ''}</span>"
            f"<details><summary>Hardware IDs</summary><code>{'<br>'.join(_e(h) for h in d['hwids'][:6])}</code></details></td>"
            f'<td>{_e(d.get("ver") or "—")}<br><span class="mut">{_e(d.get("date"))} · {_e(d.get("provider"))}<br>{_e(d.get("inf"))}'
            f"{' (inbox)' if d.get('inbox') else ''}</span></td>"
            f"<td>{cand_html(d.get('melhor'), True)}{extra}"
            f"{'<details><summary>' + str(len(alts)) + ' outras fontes</summary>' + alt_html + '</details>' if alts else ''}</td>"
            f'<td class="mut">{_e(d.get("motivo"))}</td></tr>'
        )
    sist = "".join(
        f'<tr><td><span class="pill st-{_e(x.get("status"))}">{_e(x.get("status"))}</span></td><td>{_e(x["title"])}<br>'
        f'<span class="mut">{_e(x.get("category"))}</span></td><td>{_e(x.get("version") or x.get("pkg_version"))}<br>'
        f'<span class="mut">{_e(x.get("date"))}</span></td><td><a href="{_e(x.get("url"))}" target="_blank" rel="noopener">pacote</a>'
        f"{' · <a href=' + chr(34) + _e(x.get('readme')) + chr(34) + ' target=_blank rel=noopener>notas</a>' if x.get('readme') else ''}"
        f'<br><code>{_e(x["cid"])}</code></td><td class="mut">{_e(x.get("note"))}</td></tr>'
        for x in e["sistema"]
    )
    return f"""<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>Drivers - {_e(s.get("computer"))}</title>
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
<h1>Relatório de drivers — {_e(s.get("mfr"))} {_e(s.get("model"))}</h1>
<div class="mut">Gerado em {_e(e["gerado"])} · DriverPrecision {_e(e["versao"])} · {e["duracao_s"]} s</div>
<div class="grid" style="margin-top:14px">
<div class="box"><b>Sistema</b><ul><li>Fabricante/Modelo: {_e(s.get("mfr"))} {_e(s.get("model"))}</li>
<li>SKU: {_e(s.get("sku"))} · Família: {_e(s.get("family"))} {_e(s.get("version"))}</li>
<li>Placa-mãe: {_e(s.get("bbmfr"))} {_e(s.get("bbproduct"))}</li><li>BIOS: {_e(s.get("bios"))}</li>
<li>{_e(s.get("os"))} {_e(s.get("display"))} · build {_e(s.get("build"))}.{_e(s.get("ubr"))} · {_e(s.get("arch"))}</li></ul></div>
<div class="box"><b>Fontes consultadas</b><ul>{fontes}</ul></div>
<div class="box"><b>Suporte do fabricante</b><ul>{links or '<li class="mut">—</li>'}</ul>
<div class="mut">Regras: 1) driver do fabricante DA PEÇA — o do fabricante do PC só quando o catálogo dele lista
esta peça exata (placa trocada usa o driver de quem a fabricou); 2) só versões estáveis (beta/preview/insider
descartados); 3) entre os válidos, a versão estável mais nova.</div></div>
</div>
<div class="cards">{cards}</div>
<div class="flt"><label><input type="checkbox" id="soAcao" checked> mostrar só o que exige ação</label></div>
<h2>Dispositivos</h2>
<div class="tw"><table><thead><tr><th>Status</th><th>Dispositivo</th><th>Instalado</th><th>Driver correto encontrado</th><th>Motivo</th></tr></thead>
<tbody id="tb">{"".join(linhas)}</tbody></table></div>
<h2>BIOS, firmware e pacotes do modelo sem Hardware ID</h2>
<div class="tw"><table><thead><tr><th>Status</th><th>Pacote</th><th>Versão</th><th>Download</th><th>Obs.</th></tr></thead>
<tbody>{sist or '<tr><td colspan=5 class="mut">Nenhum.</td></tr>'}</tbody></table></div>
<p class="mut">Baixar e validar: <code>python driverprecision.py baixar &lt;ID&gt;</code> · Instalar: <code>python driverprecision.py instalar &lt;ID&gt;</code> (admin).</p>
</main><script>
const cb=document.getElementById('soAcao');
function f(){{document.querySelectorAll('#tb tr').forEach(r=>{{r.style.display=(cb.checked&&r.dataset.st==='OK')?'none':''}})}}
cb.addEventListener('change',f);f();
document.querySelectorAll('.card').forEach(c=>c.addEventListener('click',()=>{{const st=c.querySelector('span').textContent;
cb.checked=false;document.querySelectorAll('#tb tr').forEach(r=>{{r.style.display=r.dataset.st===st?'':'none'}})}}));
</script></body></html>"""


# --------------------------------------------------------------------------- baixar / instalar


def carregar_estado() -> dict:
    if not STATE.exists():
        sys.exit("Rode 'scan' primeiro (não há ultimo_scan.json nesta pasta).")
    return json.loads(STATE.read_text(encoding="utf-8"))


def achar_cands(e: dict, ids: list[str]) -> list[dict]:
    todos: dict[str, dict] = {}
    for d in e["devices"]:
        for c in d["cands"]:
            todos.setdefault(c["cid"].upper(), c)
    for c in e["sistema"]:
        todos.setdefault(c["cid"].upper(), c)
    out = []
    for i in ids:
        c = todos.get(i.upper())
        if not c:
            sys.exit(f"ID não encontrado no último scan: {i}")
        out.append(c)
    return out


def assinatura(p: Path) -> tuple[str, str]:
    ps = (
        f"$s=Get-AuthenticodeSignature -LiteralPath '{str(p).replace(chr(39), chr(39) * 2)}';"
        "[pscustomobject]@{st=[string]$s.Status;sub=$s.SignerCertificate.Subject}|ConvertTo-Json -Compress"
    )
    r = json.loads(powershell(ps, 120))
    return r.get("st") or "", r.get("sub") or ""


def url_download_catalogo(uid: str) -> str:
    body = urllib.parse.urlencode(
        {"updateIDs": json.dumps([{"size": 0, "languages": "", "uidInfo": uid, "updateID": uid}])}
    ).encode()
    t = http_get(
        "https://www.catalog.update.microsoft.com/DownloadDialog.aspx",
        data=body,
        headers={"Content-Type": "application/x-www-form-urlencoded"},
    ).decode("utf-8", "replace")
    urls = re.findall(r"\.url\s*=\s*'([^']+)'", t)
    if not urls:
        raise RuntimeError("Catálogo não retornou link de download")
    return urls[0]


def baixar_um(c: dict) -> Path | None:
    if c.get("kind") == "firmware":  # BIOS/firmware: só aviso; nem o download é feito pelo programa
        raise RuntimeError("BIOS/firmware não é baixado nem instalado pelo programa: use a página do fabricante")
    if c["source"] == "WU":
        log(f"  {c['cid']}: Windows Update baixa e valida sozinho na instalação.")
        return None
    url = url_download_catalogo(c["uid"]) if c["source"] == "CAT" else c["url"]
    dest = OUT / "drivers" / re.sub(r"[^\w.-]", "_", c["cid"])
    dest.mkdir(parents=True, exist_ok=True)
    nome = c.get("file") or url.rsplit("/", 1)[-1].split("?")[0]
    if not nome or nome in (".", "..") or re.search(r"[/\\]", nome) or re.match(r"^[A-Za-z]:", nome):
        raise RuntimeError("catálogo não informa um nome de arquivo válido")
    arq = dest / nome
    if arq.resolve().parent != dest.resolve() or arq.is_symlink():
        raise RuntimeError("caminho do download fora da pasta de destino")
    if not arq.exists():
        log(f"  baixando {url}")
        tmp = arq.with_suffix(arq.suffix + ".part")
        with urlopen_seguro(url, timeout=120, headers={"User-Agent": UA}) as r, tmp.open("wb") as f:
            shutil.copyfileobj(r, f, 1 << 20)
        tmp.replace(arq)
    if c.get("sha256"):
        h = sha256_file(arq)
        if h != c["sha256"].upper():
            arq.unlink()
            raise RuntimeError(f"SHA-256 não confere ({h}) - arquivo apagado")
        log("  SHA-256 confere com o catálogo do fabricante")
    elif c.get("md5"):
        h = md5_file(arq)
        if h != c["md5"].upper():
            arq.unlink()
            raise RuntimeError(f"MD5 não confere ({h}) - arquivo apagado")
        log("  MD5 confere com o catálogo do fabricante")
    st, sub = assinatura(arq)
    if st != "Valid":
        tam = arq.stat().st_size
        cab = arq.read_bytes()[:2] if tam else b""
        arq.unlink(missing_ok=True)  # arquivo recusado não fica no disco
        tipo = (
            "não é um programa (o servidor devolveu outra coisa)" if cab != b"MZ" else "programa sem assinatura válida"
        )
        raise RuntimeError(f"assinatura digital inválida ({st}; {tam / 1e6:.1f} MB; {tipo}) - arquivo apagado")
    if (
        c.get("signer") and c["signer"].lower() not in sub.lower()
    ):  # ex.: driver do site da NVIDIA tem de ser assinado pela NVIDIA
        arq.unlink(missing_ok=True)
        raise RuntimeError(f"assinado por '{sub}', não por {c['signer']} - arquivo apagado")
    log(f"  Assinatura válida: {sub}")
    return arq


def cmd_baixar(args) -> None:
    e = carregar_estado()
    for c in achar_cands(e, args.ids):
        log(f"\n{c['cid']} - {c['title']}")
        try:
            p = baixar_um(c)
            if p:
                log(f"  OK: {p}")
        except Exception as ex:
            log(f"  FALHOU: {ex}")


PS_WU_INSTALL = r"""
$ErrorActionPreference='Stop'
$ids=@(%IDS%)
$s=New-Object -ComObject Microsoft.Update.Session; $q=$s.CreateUpdateSearcher()
$mu=(New-Object -ComObject Microsoft.Update.ServiceManager).Services | Where-Object { $_.ServiceID -eq '7971f918-a847-4430-9279-4a52d1efe18d' }
if($mu){ $q.ServerSelection=3; $q.ServiceID=$mu.ServiceID }
$r=$q.Search("IsInstalled=0 and Type='Driver'")
$col=New-Object -ComObject Microsoft.Update.UpdateColl
foreach($u in $r.Updates){ if($ids -contains $u.Identity.UpdateID){ [void]$col.Add($u) } }
if($col.Count -eq 0){ 'nenhum'; exit }
$d=$s.CreateUpdateDownloader(); $d.Updates=$col; [void]$d.Download()
$i=$s.CreateUpdateInstaller(); $i.Updates=$col; $res=$i.Install()
"resultado=$($res.ResultCode) reboot=$($res.RebootRequired)"
"""


RC_OK = {0, 3010, 1641}
RC_REBOOT = {3010, 1641}


def _run(cmd: list[str], cwd: Path, timeout: int = 3600) -> int:
    # Só lista: no Windows uma string iria direto ao CreateProcess sem validação dos argumentos.
    if isinstance(cmd, str):
        raise TypeError("comando precisa ser uma lista de argumentos")
    r = subprocess.run(cmd, cwd=cwd, shell=False, capture_output=True, timeout=timeout, creationflags=NO_WINDOW)
    saida = _dec(r.stdout) + _dec(r.stderr)
    if saida.strip():
        log("  " + saida.strip()[-800:])
    return r.returncode


_EXES_SISTEMA = {"msiexec", "pnputil"}  # aceitos fora do pacote (com ou sem .exe), e só a partir do System32


def _exe_sistema(nome: str) -> Path:
    return (
        Path(os.environ.get("SystemRoot", r"C:\Windows"))
        / "System32"
        / (nome if nome.lower().endswith(".exe") else nome + ".exe")
    )


def _argv_seguro(cmd: str, pasta: Path) -> list[str]:
    """Transforma a linha de comando do descritor (ExtractCommand / Install-Cmdline) em argv, sem shell.

    Aceita só: executável + argumentos. Recusa a sintaxe do cmd.exe (& | < > ^, quebras de linha), variáveis
    de ambiente outras que %PACKAGEPATH% e executáveis fora do pacote (exceto msiexec/pnputil do System32).
    Um executável dentro do pacote precisa ter assinatura Authenticode válida.
    """
    if re.search(r"[&|<>^\r\n]", cmd):
        raise RuntimeError("comando do catálogo contém sintaxe de shell não permitida")
    if cmd.count('"') % 2:
        raise RuntimeError("comando do catálogo com aspas desbalanceadas")
    for var in re.findall(r"%([^%]*)%", cmd):
        if var != "PACKAGEPATH":
            raise RuntimeError(f"variável de ambiente não permitida no comando do catálogo: %{var}%")
    # cada item é um argumento; trecho entre aspas pode ter espaços (ex.: /DIR="%PACKAGEPATH%\pasta com espaço")
    argv = [
        re.sub(r'"([^"]*)"', r"\1", m.group(0)).replace("%PACKAGEPATH%", str(pasta))
        for m in re.finditer(r'(?:[^\s"]|"[^"]*")+', cmd)
    ]
    argv = [a for a in argv if a != ""]
    if not argv:
        raise RuntimeError("comando do catálogo vazio")
    # separador do Windows vale em qualquer sistema (o catálogo usa "\")
    exe = Path(argv[0].replace("\\", os.sep))
    raiz = pasta.resolve()
    base = exe.name.lower().removesuffix(".exe")
    if not exe.is_absolute() and len(exe.parts) == 1 and base in _EXES_SISTEMA:
        exe = _exe_sistema(base)
    elif not exe.is_absolute():
        exe = pasta / exe
    exe = exe.resolve()
    do_sistema = (
        exe.name.lower().removesuffix(".exe") in _EXES_SISTEMA and exe.parent == _exe_sistema(exe.name).resolve().parent
    )
    if not do_sistema:
        if not exe.is_relative_to(raiz):
            raise RuntimeError("executável do catálogo fora da pasta do pacote")
        if exe.suffix.lower() != ".exe":
            raise RuntimeError(f"tipo de arquivo não permitido como executável: {exe.suffix or '(sem extensão)'}")
        if not exe.is_file():
            raise RuntimeError(f"executável do catálogo não existe no pacote: {exe.name}")
        estado, _ = assinatura(exe)
        if estado != "Valid":
            raise RuntimeError(f"executável extraído sem assinatura válida ({estado or 'indeterminada'}): {exe.name}")
    return [str(exe), *argv[1:]]


def instalar_um(c: dict) -> tuple[bool, bool, str]:
    """Instala um candidato. Devolve (sucesso, precisa_reiniciar, mensagem curta)."""
    if c.get("kind") == "firmware":
        return False, False, "BIOS/firmware não é instalado automaticamente"
    if c.get("manual"):
        return False, False, "não instalado automaticamente: " + c["manual"]
    if c["source"] == "WU":
        out = powershell(PS_WU_INSTALL.replace("%IDS%", "'" + c["cid"].split(":", 1)[1] + "'"), 3600)
        m = re.search(r"resultado=(\d+) reboot=(\w+)", out or "")
        ok = m is not None and m.group(1) in ("2", "3")  # 2=sucesso, 3=sucesso com erros
        return ok, m is not None and m.group(2).lower() == "true", "Windows Update: " + (out or "sem resposta")
    arq = baixar_um(c)
    if arq is None:
        return False, False, "fonte sem download direto"
    pasta = arq.parent
    if c["source"] == "NV":  # instalador oficial da NVIDIA, modo silencioso, sem reiniciar
        rc = _run([str(arq), "-s", "-noreboot", "-noeula"], pasta, 3600)
        return rc in RC_OK or rc == 1, rc in RC_REBOOT, f"instalador da NVIDIA: código {rc}"
    if c["source"] == "CAT":
        x = pasta / "extraido"
        expand_cab(arq, x)
        if not list(x.rglob("*.inf")):
            return False, False, "pacote do Catalog sem .inf"
        rc = _run([str(_exe_sistema("pnputil.exe")), "/add-driver", str(x / "*.inf"), "/subdirs", "/install"], pasta)
        if rc == 259:
            return False, False, "o Windows manteve o driver atual (já é igual ou melhor que o do pacote)"
        return rc in RC_OK, rc in RC_REBOOT, f"pnputil código {rc}"
    if c["cid"].startswith("LEN:"):
        # os comandos da Lenovo são do descritor: viram argv sem shell, com executável confinado ao pacote
        if c.get("extract"):
            _run(_argv_seguro(c["extract"], pasta), pasta)
        cmd = _argv_seguro(c.get("install") or "", pasta)
        oks = {int(x) for x in re.findall(r"-?\d+", c.get("install_rc") or "0")} | RC_OK
    elif c["cid"].startswith("DELL:"):
        cmd, oks = [str(arq), "/s", f"/l={pasta / 'dup.log'}"], {0, 2} | RC_OK
    else:  # HP softpaq
        cmd, oks = [str(arq), "/s"], RC_OK
    log("  executando: " + " ".join(cmd))
    rc = _run(cmd, pasta)
    return rc in oks, rc in RC_REBOOT or (c["cid"].startswith("DELL:") and rc == 2), f"código de saída {rc}"


def ponto_restauracao() -> tuple[bool, str]:
    try:
        out = powershell(
            "$ErrorActionPreference='Stop';Checkpoint-Computer -Description 'DriverPrecision' "
            "-RestorePointType MODIFY_SETTINGS; 'ok'",
            600,
        )
        return "ok" in (out or ""), out or ""
    except Exception as ex:
        return False, str(ex).split(" At line:")[0][:300]


def avisos_site_fabricante(e: dict) -> list[dict]:
    """Drivers mais novos que só o site do fabricante entrega (ex.: AMD): aviso com a página oficial."""
    return [
        {
            "peca": d["name"],
            "versao": d["melhor"].get("amd_version") or d["melhor"].get("version"),
            "fabricante": d["melhor"].get("provider"),
            "pagina": d["melhor"]["pagina"],
        }
        for d in e.get("devices") or []
        if d.get("status") == "ATUALIZAR" and (d.get("melhor") or {}).get("pagina")
    ]


def recomendados(e: dict) -> list[tuple[dict, dict]]:
    """O que o modo automático instala: só driver com correspondência confiável e versão comprovadamente melhor."""
    out = []
    for d in e["devices"]:
        b = d.get("melhor")
        if not b or b.get("kind") == "firmware" or b.get("manual"):
            continue
        if d["status"] in ("INSTALAR", "SUBSTITUIR", "ATUALIZAR"):
            b["alvo_id"] = d["id"]  # para conferir, depois de instalar, a versão que ficou de fato
            out.append((d, b))
    # um pacote pode atender vários dispositivos: instala uma vez só
    vistos, unicos = set(), []
    for d, b in out:
        if b["cid"] not in vistos:
            vistos.add(b["cid"])
            unicos.append((d, b))
    return unicos


def versao_instalada(instance_id: str) -> str:
    ps = (
        "(Get-PnpDeviceProperty -InstanceId '"
        + instance_id.replace("'", "''")
        + "' -KeyName DEVPKEY_Device_DriverVersion -ErrorAction Stop).Data"
    )
    try:
        return powershell(ps, 60).strip().splitlines()[-1].strip()
    except Exception:
        return ""


def conferir_versao(c: dict, msg: str) -> tuple[bool, str]:
    """Depois de voltar para a versão do fabricante do PC: o Windows costuma preferir o driver mais novo."""
    agora = versao_instalada(c["alvo_id"])
    f = nv_de_windows if c.get("source") == "NV" else (lambda v: v)
    if agora and vcmp(f(agora), f(c.get("version"))) == 0:
        return True, msg + f" (conferido: {agora})"
    if c.get("source") == "NV":
        return False, (
            f"o driver de vídeo continua {nv_de_windows(agora) or '?'}: o instalador da NVIDIA não concluiu a troca "
            f"para {c.get('nv_version')}. Reinicie e verifique de novo; se continuar, instale pelo nvidia.com."
        )
    return False, (
        f"o Windows manteve o driver {agora or '?'} em vez do {c.get('version')} do fabricante do PC. "
        "Para trocar: Gerenciador de Dispositivos > o aparelho > Desinstalar dispositivo (marque 'Tentar remover "
        "o driver') e rode a instalação de novo. Ligue também o ajuste 'Windows Update não troca drivers' "
        "para ele não voltar."
    )


def instalar_lista(cs: list[dict], progresso=None) -> dict:
    """Instala em sequência, sem perguntas (quem chama já confirmou). Devolve resumo."""
    with trabalho_exclusivo():
        return _instalar_lista(cs, progresso)


def _instalar_lista(cs: list[dict], progresso=None) -> dict:
    res: dict = {"ok": [], "falha": [], "reboot": False}
    for n, c in enumerate(cs, 1):
        if progresso:
            progresso(n, len(cs), c)
        log(f"\n[{n}/{len(cs)}] {c['title']}  ({c['cid']})")
        try:
            ok, rb, msg = instalar_um(c)
            if ok and (c.get("voltar_versao") or c["source"] == "NV") and c.get("alvo_id"):
                ok, msg = conferir_versao(c, msg)
        except Exception as ex:
            ok, rb, msg = False, False, str(ex)
        log(("  OK: " if ok else "  FALHOU: ") + msg)
        res["ok" if ok else "falha"].append((c, msg))
        res["reboot"] = res["reboot"] or rb
    return res


def confirma(pergunta: str) -> bool:
    """Lê SIM do teclado ou de um pipe. Aceita o caractere invisível (BOM) que o PowerShell põe no começo;
    sem resposta (fim da entrada) conta como NÃO, sem erro."""
    try:
        r = input(pergunta)
    except EOFError:
        log("(sem resposta: cancelado)")
        return False
    return r.strip().lstrip("\ufeff\u200b").strip().upper() == "SIM"


def cmd_instalar(args) -> None:
    if not is_admin():
        sys.exit("Instalar exige terminal como Administrador.")
    e = carregar_estado()
    cs = achar_cands(e, args.ids) if args.ids else [b for _, b in recomendados(e)]
    if not cs:
        sys.exit("Nada recomendado para instalar.")
    log("Será instalado:")
    for c in cs:
        log(f"  - {c['cid']}  {c['title']}  v{c.get('version') or c.get('pkg_version')}  [{c['source_name']}]")
    if not args.sim and not confirma("\nDigite SIM para continuar: "):
        sys.exit("Cancelado.")
    log("Criando ponto de restauração...")
    ok, msg = ponto_restauracao()
    log("  " + ("criado" if ok else f"não foi possível: {msg}"))
    if not ok:
        log(
            "  Sugestão: a Proteção do sistema parece desligada. Para ter como voltar atrás, ligue em "
            "Painel de Controle > Sistema > Proteção do sistema (o programa não muda essa configuração)."
        )
    if not ok and not args.sim and not confirma("Continuar sem ponto de restauração? (SIM/não): "):
        sys.exit("Cancelado.")
    r = instalar_lista(cs)
    log(
        f"\nConcluído: {len(r['ok'])} instalados, {len(r['falha'])} com falha."
        + (" Reinicie o computador." if r["reboot"] else "")
    )


# --------------------------------------------------------------------------- main


def main() -> None:
    argv = [x for x in sys.argv[1:] if x != "--sem-elevar"]  # marcador interno da reabertura via UAC
    if os.name != "nt" and "--version" not in argv:  # --version responde em qualquer sistema (scripts, CI)
        sys.exit("Somente Windows.")
    ap = argparse.ArgumentParser(
        prog="driverprecision", description="Identifica o hardware e localiza o driver correto."
    )
    ap.add_argument("--version", action="version", version=f"DriverPrecision {VERSION}")
    sub = ap.add_subparsers(dest="cmd")
    s = sub.add_parser("scan", help="inventário + busca nas fontes + relatório (somente leitura)")
    s.add_argument("--sem-oem", action="store_true")
    s.add_argument("--sem-wu", action="store_true")
    s.add_argument("--sem-catalogo", action="store_true")
    s.add_argument(
        "--sem-fabricantes", action="store_true", help="não consultar sites dos fabricantes de peças (NVIDIA)"
    )
    s.add_argument("--nao-abrir", action="store_true", help="não abrir o relatório ao final")
    b = sub.add_parser("baixar", help="baixa e valida (hash + assinatura) sem instalar")
    b.add_argument("ids", nargs="+")
    i = sub.add_parser("instalar", help="instala os IDs dados, ou todos os recomendados se nenhum for dado (admin)")
    i.add_argument("ids", nargs="*")
    i.add_argument("--sim", action="store_true", help="não perguntar (para uso em script)")
    sub.add_parser("auto", help="verifica, baixa e instala os recomendados sem perguntas (admin)")
    a = ap.parse_args(argv)
    if a.cmd is None:
        # sem argumentos (duplo clique): interface gráfica para usuário comum
        from driverprecision_gui import run_gui

        run_gui()
    elif a.cmd == "scan":
        scan(a)
    elif a.cmd == "auto":
        if not is_admin():
            sys.exit("O modo auto exige terminal como Administrador.")
        scan(s.parse_args(["--nao-abrir"]))
        cmd_instalar(argparse.Namespace(ids=[], sim=True))
    elif a.cmd == "baixar":
        cmd_baixar(a)
    else:
        cmd_instalar(a)


if __name__ == "__main__":
    try:
        main()
    except (
        RuntimeError
    ) as ex:  # erro do programa (fonte, backup, comando, operação em andamento): mensagem, sem traceback
        sys.exit(f"Erro: {ex}")
