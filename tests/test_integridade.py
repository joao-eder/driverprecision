"""Regressões das correções da auditoria: backup transacional, exclusividade de operações, download e
comandos sem shell. Tudo com registro/comandos falsos e arquivos temporários; nada toca o sistema."""

import io
import json
import os
import sys
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
import zipfile
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import winreg_falso  # noqa: E402,F401  - fora do Windows, dá um winreg de mentira aos módulos
from test_core import dev  # noqa: E402

import driverprecision as dp  # noqa: E402
import driverprecision_jogos as jg  # noqa: E402
import driverprecision_otimiza as ot  # noqa: E402
import driverprecision_saude as sd  # noqa: E402

# --------------------------------------------------------------------------- ajudantes


class RegistroFalso:
    """Registro em memória; `falhar_em` são os números de chamada de set() que levantam OSError."""

    def __init__(self):
        self.d = {}
        self.eventos: list[str] = []
        self.chamadas = 0
        self.falhar_em: set[int] = set()

    def get(self, h, p, n):
        k = (h, p.lower(), n.lower())
        return (True, *self.d[k]) if k in self.d else (False, None, None)

    def set(self, h, p, n, t, v):
        self.chamadas += 1
        self.eventos.append("set")
        if self.chamadas in self.falhar_em:
            raise OSError("falha simulada")
        self.d[(h, p.lower(), n.lower())] = (t, v)

    def delete(self, h, p, n):
        self.eventos.append("delete")
        self.d.pop((h, p.lower(), n.lower()), None)

    def subkeys(self, h, p):
        return []


class ContextoOtimizacao(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self._reg, self._bk = ot.REG, ot.BACKUP
        ot.REG = RegistroFalso()
        ot.BACKUP = Path(self.tmp.name) / "bk.json"
        dp.set_logger(lambda m: None)  # não polui a saída do unittest

    def tearDown(self):
        ot.REG, ot.BACKUP = self._reg, self._bk
        dp.set_logger(None)
        self.tmp.cleanup()

    def _ajuste_parcial(self):
        ot.POR_ID["audit_partial"] = {
            "id": "audit_partial",
            "cat": "Audit",
            "nome": "Parcial",
            "risco": "baixo",
            "desc": "teste",
            "reg": [("HKCU", r"SOFTWARE\Audit", "A", "DWORD", 1), ("HKCU", r"SOFTWARE\Audit", "B", "DWORD", 2)],
        }


# --------------------------------------------------------------------------- backup transacional


class BackupTransacional(ContextoOtimizacao):
    def test_original_vai_ao_disco_antes_da_primeira_alteracao(self):
        ordem = []
        salvar, ot._salvar_backup = ot._salvar_backup, lambda b: (ordem.append("salvar"), salvar(b))
        try:
            ot.aplicar("mmcss")
        finally:
            ot._salvar_backup = salvar
        ordem += ot.REG.eventos
        self.assertEqual(ordem[0], "salvar")
        self.assertIn("mmcss", json.loads(ot.BACKUP.read_text(encoding="utf-8")))

    def test_falha_no_meio_desfaz_e_nao_deixa_entrada(self):
        self._ajuste_parcial()
        ot.REG.set("HKCU", r"SOFTWARE\Audit", "A", "DWORD", 10)
        antes = dict(ot.REG.d)
        ot.REG.chamadas = 0
        ot.REG.falhar_em = {2}  # o primeiro valor entra, o segundo falha
        with self.assertRaises(RuntimeError) as cm:
            ot.aplicar("audit_partial")
        self.assertIn("voltou ao original", str(cm.exception))
        self.assertEqual(ot.REG.d, antes)
        self.assertEqual(ot.aplicados(), [])

    def test_falha_na_volta_mantem_o_backup_para_desfazer(self):
        self._ajuste_parcial()
        ot.REG.set("HKCU", r"SOFTWARE\Audit", "A", "DWORD", 10)
        ot.REG.chamadas = 0
        ot.REG.falhar_em = {2, 3}  # aplica B falha; a volta de A também falha
        with self.assertRaises(RuntimeError) as cm:
            ot.aplicar("audit_partial")
        self.assertIn("use Desfazer", str(cm.exception))
        self.assertEqual(ot.aplicados(), ["audit_partial"])  # o original continua guardado
        self.assertEqual(ot.REG.get("HKCU", r"SOFTWARE\Audit", "A")[2], 1)  # A ficou com o valor aplicado
        ot.REG.falhar_em = set()
        ot.desfazer("audit_partial")
        self.assertEqual(ot.REG.get("HKCU", r"SOFTWARE\Audit", "A")[2], 10)
        self.assertEqual(ot.aplicados(), [])

    def test_backup_corrompido_e_erro_nao_vira_vazio(self):
        ot.BACKUP.write_text("{isso não é json", encoding="utf-8")
        with self.assertRaises(RuntimeError) as cm:
            ot.aplicar("mmcss")
        self.assertIn("corrompido", str(cm.exception))
        self.assertEqual(ot.BACKUP.read_text(encoding="utf-8"), "{isso não é json")  # preservado
        self.assertEqual(ot.aplicados(), [])  # a lista não quebra a tela
        with self.assertRaises(RuntimeError):
            ot.desfazer("mmcss")

    def test_backup_com_formato_desconhecido_e_recusado(self):
        ot.BACKUP.write_text("[1, 2]", encoding="utf-8")
        with self.assertRaises(RuntimeError):
            ot.aplicar("prio_sep")

    def test_desfazer_falhando_mantem_a_entrada(self):
        plano = "381b4222-f694-41f0-9685-ff5bb260df2e"

        def cmd(args):
            if args[1] == "/getactivescheme":
                return 0, f"GUID do Esquema de Energia: {plano}  (Equilibrado)"
            if args[1] == "/qh":
                return (
                    0,
                    "Índice de Configuração de Energia de AC Atual: 0x0000000a\r\nÍndice de Configuração de Energia de DC Atual: 0x00000005\r\n",
                )
            if args[1] == "/setacvalueindex" and restaurando[0]:
                return 1, "acesso negado"
            return 0, ""

        restaurando = [False]
        cmd_orig, ot._cmd = ot._cmd, cmd
        try:
            ot.aplicar("core_parking")
            restaurando[0] = True
            with self.assertRaises(RuntimeError) as cm:
                ot.desfazer("core_parking")
            self.assertIn("não consegui devolver", str(cm.exception))
            self.assertEqual(ot.aplicados(), ["core_parking"])  # ainda dá para tentar de novo
            restaurando[0] = False
            self.assertIn("restaurado", ot.desfazer("core_parking"))
            self.assertEqual(ot.aplicados(), [])
        finally:
            ot._cmd = cmd_orig

    def test_salvar_backup_e_atomico(self):
        ot._salvar_backup({"a": 1})
        ot._salvar_backup({"a": 2})
        self.assertEqual(json.loads(ot.BACKUP.read_text(encoding="utf-8")), {"a": 2})
        self.assertEqual([p.name for p in ot.BACKUP.parent.iterdir()], ["bk.json"])  # sem temporários sobrando


# --------------------------------------------------------------------------- uma operação por vez


class Exclusividade(ContextoOtimizacao):
    def test_segunda_operacao_e_recusada_enquanto_a_primeira_rodando(self):
        parado = threading.Event()
        liberar = threading.Event()

        def segura():
            with dp.trabalho_exclusivo():
                parado.set()
                liberar.wait(5)

        t = threading.Thread(target=segura)
        t.start()
        self.assertTrue(parado.wait(5))
        try:
            self.assertTrue(dp.trabalho_em_curso())
            with self.assertRaises(dp.OperacaoEmAndamento):
                ot.aplicar("mmcss")
            self.assertEqual(ot.aplicados(), [])
            self.assertEqual(ot.REG.eventos, [])
        finally:
            liberar.set()
            t.join(5)
        self.assertFalse(dp.trabalho_em_curso())
        ot.aplicar("mmcss")
        self.assertEqual(ot.aplicados(), ["mmcss"])

    def test_trava_e_reentrante_na_mesma_thread_e_exclusiva_entre_threads(self):
        visto = []
        with dp.trabalho_exclusivo(), dp.trabalho_exclusivo():
            t = threading.Thread(target=lambda: visto.append(dp.trabalho_em_curso()))
            t.start()
            t.join(5)
        self.assertEqual(visto, [True])  # de fora, a operação está em curso
        self.assertFalse(dp.trabalho_em_curso())

    def test_trabalho_gui_conta_threads_ativas(self):
        self.assertEqual(dp.trabalhos_ativos(), 0)
        with dp.trabalho_gui():
            self.assertEqual(dp.trabalhos_ativos(), 1)
        self.assertEqual(dp.trabalhos_ativos(), 0)

    def test_erro_texto(self):
        self.assertEqual(dp.erro_texto(RuntimeError("mensagem pronta")), "mensagem pronta")
        self.assertEqual(dp.erro_texto(ValueError("x")), "ValueError: x")


class LoggerPorOperacao(unittest.TestCase):
    def test_log_vai_para_o_logger_da_operacao(self):
        visto = []
        dp.set_logger(lambda m: visto.append(m))
        try:
            dp.log("olá")
            self.assertEqual(visto, ["olá"])
            # outra "operação" (outra thread) não herda o logger
            outra = []
            t = threading.Thread(target=lambda: outra.append(dp._LOG_FN.get()))
            t.start()
            t.join()
            self.assertEqual(outra, [None])
            # mas uma tarefa de pool agendada por esta operação, sim
            import concurrent.futures as cf

            with cf.ThreadPoolExecutor(1) as ex:
                ex.submit(dp._no_contexto(dp.log, "do pool")).result()
            self.assertEqual(visto, ["olá", "do pool"])
        finally:
            dp.set_logger(None)
        visto.clear()
        dp.log("sem logger")
        self.assertEqual(visto, [])


# --------------------------------------------------------------------------- rede e download


class RedeSegura(unittest.TestCase):
    def test_so_https_sem_credenciais(self):
        for url in (
            "http://example.com/x",
            "file:///etc/passwd",
            "https://user:pw@example.com/",
            "https:///sem-host",
            "https://example.com:nao-e-porta/",
            "https://example.com/\n",
            "ftp://example.com/",
        ):
            with self.assertRaises(ValueError, msg=url):
                dp._url_valida(url)
        self.assertEqual(
            dp._url_valida("https://downloads.example.com/a/b.exe?x=1"), "https://downloads.example.com/a/b.exe?x=1"
        )

    def test_redirecionamento_para_http_e_recusado(self):
        req = urllib.request.Request("https://example.com/a")
        h = dp._RedirecionamentoSeguro()
        with self.assertRaises(ValueError):
            h.redirect_request(req, None, 302, "Found", {}, "http://example.com/b")
        self.assertEqual(
            h.redirect_request(req, None, 302, "Found", {}, "https://example.com/b").full_url, "https://example.com/b"
        )

    def test_http_get_nao_tenta_de_novo_404(self):
        chamadas = []

        def urlopen(url, timeout=60, data=None, headers=None):
            chamadas.append(url)
            raise urllib.error.HTTPError(url, 404, "nf", {}, io.BytesIO(b""))

        with mock.patch.object(dp, "urlopen_seguro", urlopen), self.assertRaises(urllib.error.HTTPError):
            dp.http_get("https://example.com/nao-existe")
        self.assertEqual(len(chamadas), 1)

    def test_http_get_erro_de_rede_tenta_3_vezes(self):
        chamadas = []

        def urlopen(url, timeout=60, data=None, headers=None):
            chamadas.append(url)
            raise OSError("rede caiu")

        with (
            mock.patch.object(dp, "urlopen_seguro", urlopen),
            mock.patch.object(dp.time, "sleep", lambda s: None),
            self.assertRaises(OSError),
        ):
            dp.http_get("https://example.com/x")
        self.assertEqual(len(chamadas), 3)

    def test_404_depois_de_erro_de_rede_nao_e_engolido(self):
        respostas = [OSError("rede caiu"), urllib.error.HTTPError("https://e/x", 404, "nf", {}, io.BytesIO(b""))]

        def urlopen(url, timeout=60, data=None, headers=None):
            raise respostas.pop(0)

        with (
            mock.patch.object(dp, "urlopen_seguro", urlopen),
            mock.patch.object(dp.time, "sleep", lambda s: None),
            self.assertRaises(urllib.error.HTTPError),
        ):
            dp.http_get("https://e/x")


class _Resposta(io.BytesIO):
    def __enter__(self):
        return self

    def __exit__(self, *a):
        return False


class DownloadConfinado(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self._out = dp.OUT
        dp.OUT = Path(self.tmp.name)
        dp.set_logger(lambda m: None)

    def tearDown(self):
        dp.OUT = self._out
        dp.set_logger(None)
        self.tmp.cleanup()

    def _cand(self, **extra):
        c = {"cid": "HP:12345", "source": "OEM", "url": "https://pc.example.com/pkg.exe", "file": "pkg.exe"}
        c.update(extra)
        return c

    def test_nome_do_catalogo_nao_escapa_da_pasta(self):
        for nome in ("..\\..\\evil.exe", "../../evil.exe", "/abs/evil.exe", "..", ".", "C:\\Windows\\evil.exe"):
            with (
                self.subTest(nome=nome),
                mock.patch.object(dp, "assinatura", lambda p: ("Valid", "HP")),
                self.assertRaises(RuntimeError),
            ):
                dp.baixar_um(self._cand(file=nome))
        fora = [p for p in Path(self.tmp.name).rglob("*") if p.is_file()]
        self.assertEqual(fora, [])

    def test_nome_com_separador_e_recusado(self):
        for nome in ("sub/dir/pkg.exe", "sub\\pkg.exe", "..\\pkg.exe"):
            with (
                self.subTest(nome=nome),
                mock.patch.object(dp, "urlopen_seguro", lambda *a, **k: _Resposta(b"MZx")),
                mock.patch.object(dp, "assinatura", lambda p: ("Valid", "HP")),
                self.assertRaises(RuntimeError),
            ):
                dp.baixar_um(self._cand(file=nome))

    def test_download_valido_fica_na_pasta_do_candidato(self):
        with (
            mock.patch.object(dp, "urlopen_seguro", lambda *a, **k: _Resposta(b"MZx")),
            mock.patch.object(dp, "assinatura", lambda p: ("Valid", "HP")),
        ):
            arq = dp.baixar_um(self._cand())
        self.assertEqual(arq.parent, dp.OUT / "drivers" / "HP_12345")
        self.assertEqual(arq.name, "pkg.exe")
        self.assertEqual([p.name for p in arq.parent.iterdir()], ["pkg.exe"])  # .part não sobra

    def test_arquivo_sem_assinatura_e_apagado(self):
        with (
            mock.patch.object(dp, "urlopen_seguro", lambda *a, **k: _Resposta(b"MZx")),
            mock.patch.object(dp, "assinatura", lambda p: ("NotSigned", "")),
            self.assertRaises(RuntimeError) as cm,
        ):
            dp.baixar_um(self._cand())
        self.assertIn("assinatura", str(cm.exception))
        self.assertEqual([p for p in Path(self.tmp.name).rglob("*") if p.is_file()], [])


class GravacaoAtomica(unittest.TestCase):
    def test_escreve_inteiro_e_sem_temporario(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "sub" / "arq.json"
            dp._texto_atomico(p, '{"a": 1}')
            self.assertEqual(p.read_text(encoding="utf-8"), '{"a": 1}')
            self.assertEqual([q.name for q in p.parent.iterdir()], ["arq.json"])


# --------------------------------------------------------------------------- comandos sem shell


class ComandosDoCatalogo(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.pasta = Path(self.tmp.name) / "pacote"
        self.pasta.mkdir()
        (self.pasta / "setup.exe").write_bytes(b"MZ")
        (self.pasta / "drv.msi").write_bytes(b"x")
        self._root = os.environ.get("SystemRoot")
        os.environ["SystemRoot"] = str(Path(self.tmp.name) / "Windows")
        (Path(os.environ["SystemRoot"]) / "System32").mkdir(parents=True)

    def tearDown(self):
        if self._root is None:
            os.environ.pop("SystemRoot", None)
        else:
            os.environ["SystemRoot"] = self._root
        self.tmp.cleanup()

    def test_executavel_do_pacote_vira_argv(self):
        with mock.patch.object(dp, "assinatura", lambda p: ("Valid", "Lenovo")):
            argv = dp._argv_seguro('%PACKAGEPATH%\\setup.exe -s /DIR="%PACKAGEPATH%\\saida com espaço"', self.pasta)
        self.assertEqual(
            argv, [str((self.pasta / "setup.exe").resolve()), "-s", f"/DIR={self.pasta}\\saida com espaço"]
        )
        # caminho com espaço: cada argumento é um item só, sem depender de aspas do shell
        self.assertEqual(len(argv), 3)

    def test_executavel_sem_assinatura_e_recusado(self):
        with mock.patch.object(dp, "assinatura", lambda p: ("NotSigned", "")), self.assertRaises(RuntimeError) as cm:
            dp._argv_seguro("%PACKAGEPATH%\\setup.exe -s", self.pasta)
        self.assertIn("assinatura", str(cm.exception))

    def test_msieexec_do_system32_e_aceito_sem_assinatura_do_pacote(self):
        argv = dp._argv_seguro('msiexec /i "%PACKAGEPATH%\\drv.msi" /qn /norestart', self.pasta)
        self.assertEqual(argv[0], str((Path(os.environ["SystemRoot"]) / "System32" / "msiexec.exe").resolve()))
        self.assertEqual(argv[1:], ["/i", f"{self.pasta}\\drv.msi", "/qn", "/norestart"])

    def test_sintaxe_de_shell_e_recusada(self):
        for cmd in ("%PACKAGEPATH%\\setup.exe & calc", "a | b", "a > b", "a < b", "a ^ b", "setup.exe\n calc"):
            with self.subTest(cmd=cmd), self.assertRaises(RuntimeError):
                dp._argv_seguro(cmd, self.pasta)

    def test_variavel_de_ambiente_outra_e_recusada(self):
        for cmd in ("%TEMP%\\x.exe", "%SystemRoot%\\system32\\cmd.exe", "%APPDATA%\\x.exe"):
            with self.subTest(cmd=cmd), self.assertRaises(RuntimeError):
                dp._argv_seguro(cmd, self.pasta)

    def test_executavel_fora_do_pacote_ou_de_tipo_errado_e_recusado(self):
        for cmd in ("..\\evil.exe", "C:\\Windows\\System32\\cmd.exe /c x", "cmd /c x", "%PACKAGEPATH%\\não-existe.exe"):
            with self.subTest(cmd=cmd), self.assertRaises(RuntimeError):
                dp._argv_seguro(cmd, self.pasta)
        (self.pasta / "rodar.bat").write_text("x")
        with self.assertRaises(RuntimeError):
            dp._argv_seguro("%PACKAGEPATH%\\rodar.bat", self.pasta)

    def test_comando_vazio_ou_sem_executavel_e_recusado(self):
        for cmd in ("", "   ", '""'):
            with self.subTest(cmd=cmd), self.assertRaises(RuntimeError):
                dp._argv_seguro(cmd, self.pasta)

    def test_run_recusa_string(self):
        with self.assertRaises(TypeError):
            dp._run("setup.exe -s", self.pasta)
        with self.assertRaises(TypeError):
            jg._exec("setup.exe -s", self.pasta)

    def test_exec_de_jogos_so_aceita_lista(self):
        argv = [str(self.pasta / "setup.exe"), *jg.VC_ARGS.split()]
        self.assertEqual(argv[1:], ["/install", "/quiet", "/norestart"])
        for c in jg.COMPONENTES:  # argumentos da tabela são tokens simples: nenhum precisa de shell
            if c.get("args"):
                self.assertNotRegex(c["args"], r'["&|<>^%]', c["id"])


class ZipSeguro(unittest.TestCase):
    def _zip(self, nome: str, extern=0) -> Path:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        p = Path(tmp.name) / "a.zip"
        with zipfile.ZipFile(p, "w") as z:
            zi = zipfile.ZipInfo(nome)
            if extern:
                zi.external_attr = extern << 16
            z.writestr(zi, "x")
        return p

    def test_entrada_normal_e_extraida(self):
        p = self._zip("pasta/arquivo.txt")
        with tempfile.TemporaryDirectory() as destino:
            jg._extrair_zip_seguro(p, Path(destino))
            self.assertTrue((Path(destino) / "pasta" / "arquivo.txt").exists())

    def test_caminho_que_escapa_ou_link_e_recusado(self):
        casos = [
            ("../evil.txt", 0),
            ("/abs/evil.txt", 0),
            ("C:\\evil.txt", 0),
            ("pasta/../../evil.txt", 0),
            ("link", 0o120777),
        ]
        for nome, extern in casos:
            with self.subTest(nome=nome):
                p = self._zip(nome, extern)
                with tempfile.TemporaryDirectory() as destino:
                    with self.assertRaises(RuntimeError):
                        jg._extrair_zip_seguro(p, Path(destino))
                    self.assertEqual([q for q in Path(destino).rglob("*") if q.is_file()], [])


# --------------------------------------------------------------------------- catálogo Lenovo em pool
class FonteLenovo(unittest.TestCase):
    """O catálogo e os descritores Lenovo são baixados em pool: o resultado tem que chegar à montagem
    (regressão: o pool devolvia a função em vez do resultado e a fonte quebrava no Windows real)."""

    CATALOGO = (
        b"<PackageList><package><location>https://download.lenovo.com/pccbbs/mobiles/k1abc.xml</location>"
        b"<category>Audio</category></package></PackageList>"
    )
    DESCRITOR = (
        b'<?xml version="1.0"?><Package id="abc"><Title>Realtek Audio</Title><Version>1.2.3.4</Version>'
        b"<ReleaseDate>2026-01-01</ReleaseDate><ExtractCommand>%PACKAGEPATH%\\setup.exe /s</ExtractCommand>"
        b"<Files><Installer><File><Name>k1abc.exe</Name><CRC>ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789</CRC>"
        b"<Size>100</Size></File></Installer></Files><_Driver><HardwareID>HDAUDIO\\FUNC_01&amp;VEN_10EC&amp;DEV_0257"
        b"&amp;SUBSYS_17AA2292&amp;REV_1000</HardwareID><Version>6.0.9235.1^</Version></_Driver></Package>"
    )

    def test_descritor_vira_candidato(self):
        vistos = []

        def cached(url, name, ttl_h=0, timeout=180):
            vistos.append(url)
            return self.CATALOGO if "catalog/20N2" in url else self.DESCRITOR

        devs = [dev([r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA2292&REV_1000"])]
        with mock.patch.object(dp, "cached", cached):
            r = dp.fonte_lenovo({"model": "20N2CTO1WW", "build": 26100, "arch": "AMD64"}, devs, [])
        self.assertTrue(r.startswith("ok"), r)
        c = devs[0]["cands"][0]
        self.assertEqual(c["cid"], "LEN:abc")
        self.assertEqual(c["url"], "https://download.lenovo.com/pccbbs/mobiles/k1abc.exe")
        self.assertEqual(c["sha256"], "ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789")
        self.assertTrue(c["version"].startswith("6.0.9235"), c["version"])  # versão do driver, não a do pacote
        self.assertFalse(c["version_is_pkg"])
        self.assertEqual(c["match_id"], devs[0]["hwids"][0])
        self.assertEqual(c["level"], "exato")
        self.assertEqual(c["extract"], "%PACKAGEPATH%\\setup.exe /s")
        self.assertIn("https://download.lenovo.com/catalog/20N2_Win11.xml", vistos)
        self.assertIn("https://download.lenovo.com/pccbbs/mobiles/k1abc.xml", vistos)

    def test_map_no_contexto_devolve_resultados_e_mantem_o_logger(self):
        import concurrent.futures as cf

        visto = []
        dp.set_logger(lambda m: visto.append(m))
        try:
            with cf.ThreadPoolExecutor(2) as ex:
                res = list(dp._map_no_contexto(ex, lambda i: (dp.log(f"tarefa {i}"), i * 2)[1], range(4)))
            self.assertEqual(res, [0, 2, 4, 6])  # resultados, não funções
            self.assertEqual(visto, [f"tarefa {i}" for i in range(4)])  # e o logger é o da operação
        finally:
            dp.set_logger(None)


# --------------------------------------------------------------------------- reparos


class Reparos(unittest.TestCase):
    def test_rede_redefinida_so_se_os_dois_comandos_funcionarem(self):
        with mock.patch.object(sd, "_exec", lambda a, t=3600: (0, "ok") if "winsock" in a else (1, "falhou")):
            ok, rb, msg = sd.executar("rede_reset")
        self.assertFalse(ok)
        self.assertIn("TCP/IP", msg)
        with mock.patch.object(sd, "_exec", lambda a, t=3600: (0, "ok")):
            self.assertEqual(sd.executar("rede_reset")[:2], (True, True))

    def test_sfc_que_nao_corrigiu_nao_e_sucesso(self):
        texto = (
            "Beginning system scan. Please wait.\r\n\r\nWindows Resource Protection found corrupt files "
            "but was unable to fix some of them.\r\n"
        )
        with mock.patch.object(sd, "_exec", lambda a, t=3600: (0, texto)):
            ok, rb, msg = sd.executar("sfc")
        self.assertFalse(ok)
        self.assertIn("DISM", msg)
        with mock.patch.object(sd, "_exec", lambda a, t=3600: (0, "no integrity violations")):
            self.assertEqual(sd.executar("sfc")[:2], (True, True))

    def test_reparo_enquanto_outra_operacao_rodando_e_recusado(self):
        parado, liberar = threading.Event(), threading.Event()

        def segura():
            with dp.trabalho_exclusivo():
                parado.set()
                liberar.wait(5)

        t = threading.Thread(target=segura)
        t.start()
        try:
            self.assertTrue(parado.wait(5))
            with self.assertRaises(dp.OperacaoEmAndamento):
                sd.executar("dns")
        finally:
            liberar.set()
            t.join(5)
