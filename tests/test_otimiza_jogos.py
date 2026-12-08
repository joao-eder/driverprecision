"""Otimização (aplicar/desfazer com registro falso) e regras dos componentes de jogos. Não toca no sistema."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import winreg_falso  # noqa: E402,F401  - fora do Windows, dá um winreg de mentira aos módulos

import driverprecision_jogos as jg  # noqa: E402
import driverprecision_otimiza as ot  # noqa: E402

# Saídas reais do `powercfg /a` (idioma do Windows), reduzidas ao que importa para a sonda da hibernação.
HIBER_OK_EN = (
    "The following sleep states are available on this system:\n    Standby (S3)\n    Hibernate\n"
    "    Hybrid Sleep\n    Fast Startup\n\n"
    "The following sleep states are not available on this system:\n    Standby (S1)\n"
    "        The system firmware does not support this standby state.\n"
)
HIBER_SEM_VM_EN = (
    "The following sleep states are available on this system:\n    Standby (S3)\n\n"
    "The following sleep states are not available on this system:\n    Standby (S1)\n"
    "        The system firmware does not support this standby state.\n    Hibernate\n"
    "        The hypervisor does not support this standby state.\n"
)
HIBER_SO_DESLIGADA_EN = (
    "The following sleep states are available on this system:\n    Standby (S3)\n\n"
    "The following sleep states are not available on this system:\n    Hibernate\n"
    "        Hibernation has not been enabled.\n    Hybrid Sleep\n        Hibernation has not been enabled.\n"
)
HIBER_OK_PT = (
    "Os seguintes estados de espera estão disponíveis neste sistema:\n    Espera (S3)\n    Hibernação\n"
    "    Espera híbrida\n    Inicialização rápida\n\n"
    "Os seguintes estados de espera não estão disponíveis neste sistema:\n    Espera (S1)\n"
    "        O firmware do sistema não dá suporte a este estado de espera.\n"
)
HIBER_SEM_VM_PT = (
    "Os seguintes estados de espera estão disponíveis neste sistema:\n    Espera (S3)\n\n"
    "Os seguintes estados de espera não estão disponíveis neste sistema:\n    Hibernação\n"
    "        O hipervisor não dá suporte a este estado de espera.\n    Espera híbrida\n"
    "        O hipervisor não dá suporte à hibernação.\n"
)
HIBER_TUDO_FORA_EN = (  # runner windows-2022: rc=1 e nenhum estado disponível
    "The following sleep states are not available on this system:\n    Standby (S1)\n"
    "        The system firmware does not support this standby state.\n    Hibernate\n"
    "        The system firmware does not support hibernation.\n"
)
HIBER_SEM_VM_NL = (  # idioma que a sonda não conhece: não pode esconder o ajuste
    "De volgende slaapstanden zijn beschikbaar op dit systeem:\n    Standby (S3)\n\n"
    "De volgende slaapstanden zijn niet beschikbaar op dit systeem:\n    Sluimerstand\n"
    "    De hypervisor ondersteunt deze slaapstand niet.\n"
)


class RegistroFalso:
    def __init__(self):
        self.d = {}

    def get(self, h, p, n):
        k = (h, p.lower(), n.lower())
        return (True, *self.d[k]) if k in self.d else (False, None, None)

    def set(self, h, p, n, t, v):
        self.d[(h, p.lower(), n.lower())] = (t, v)

    def delete(self, h, p, n):
        self.d.pop((h, p.lower(), n.lower()), None)

    def subkeys(self, h, p):
        return []


class Otimizacao(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self._reg, self._bk = ot.REG, ot.BACKUP
        ot.REG = RegistroFalso()
        ot.BACKUP = Path(self.tmp.name) / "bk.json"
        self._hiber, ot._HIBER_SUPORTADA = ot._HIBER_SUPORTADA, None

    def tearDown(self):
        ot.REG, ot.BACKUP = self._reg, self._bk
        ot._HIBER_SUPORTADA = self._hiber
        self.tmp.cleanup()

    def test_aplicar_e_desfazer_volta_ao_original(self):
        mm = ot.MM
        ot.REG.set("HKLM", mm, "SystemResponsiveness", "DWORD", 20)  # valor de fábrica; o resto não existe
        antes = dict(ot.REG.d)
        ot.aplicar("mmcss")
        self.assertEqual(ot.estado(ot.POR_ID["mmcss"]), "ATIVO")
        self.assertEqual(ot.REG.get("HKLM", mm, "SystemResponsiveness")[2], 0)
        ot.desfazer("mmcss")
        self.assertEqual(ot.REG.d, antes)  # inclusive apagou o que não existia
        self.assertEqual(ot.aplicados(), [])

    def test_aplicar_duas_vezes_preserva_backup_original(self):
        p = r"SYSTEM\CurrentControlSet\Control\PriorityControl"
        ot.REG.set("HKLM", p, "Win32PrioritySeparation", "DWORD", 2)
        ot.aplicar("prio_sep")
        ot.aplicar("prio_sep")
        ot.desfazer("prio_sep")
        self.assertEqual(ot.REG.get("HKLM", p, "Win32PrioritySeparation")[2], 2)

    def test_estado_parcial(self):
        ot.REG.set("HKCU", ot.GCS, "GameDVR_Enabled", "DWORD", 0)
        self.assertEqual(ot.estado(ot.POR_ID["game_dvr"]), "PARCIAL")

    def test_ids_unicos(self):
        ids = [a["id"] for a in ot.AJUSTES]
        self.assertEqual(len(ids), len(set(ids)))

    def test_hibernacao_desfazer_so_religa_se_estava_ligada(self):
        chamadas = []
        cmd_orig = ot._cmd
        ot._cmd = lambda args: (chamadas.append(args[1:]) or (0, HIBER_OK_EN if args[1] == "/a" else ""))
        try:
            ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 1)
            ot.aplicar("hibernacao")  # liga já ligada (verificação, no-op) e desliga
            ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 0)  # o que o powercfg faria
            self.assertEqual(ot.estado(ot.POR_ID["hibernacao"]), "ATIVO")
            ot.desfazer("hibernacao")
            self.assertEqual(
                [c for c in chamadas if c[0] != "/a"],
                [["/hibernate", "on"], ["/hibernate", "off"], ["/hibernate", "on"]],
            )

            chamadas.clear()  # já estava desligada: sem verificação, e desfazer não liga
            ot.aplicar("hibernacao")
            ot.desfazer("hibernacao")
            self.assertEqual([c for c in chamadas if c[0] != "/a"], [["/hibernate", "off"]])
        finally:
            ot._cmd = cmd_orig

    def test_hibernacao_que_o_windows_nao_religa_nao_aplica(self):
        # runner windows-2022: powercfg /a lista a hibernação como disponível, mas religar falha. A verificação é
        # ao aplicar, antes de qualquer alteração — nada fica no backup e o ajuste passa a "não se aplica".
        respostas = {
            "/a": (0, HIBER_OK_EN),
            "/hibernate": (1, "Hibernation failed with the following error: The request is not supported.\r\n"),
        }
        self._com_sonda(HIBER_OK_EN)
        ot._cmd = lambda args: respostas[args[1]]
        ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 1)
        self.assertEqual(ot.estado(ot.POR_ID["hibernacao"]), "PADRÃO")  # a tela não sabia ainda
        with self.assertRaises(RuntimeError) as cm:
            ot.aplicar("hibernacao")
        self.assertIn("não consegue religar a hibernação", str(cm.exception))
        self.assertIn("request is not supported", str(cm.exception))
        self.assertEqual(ot.aplicados(), [])
        self.assertEqual(ot.estado(ot.POR_ID["hibernacao"]), "N/A")
        self.assertIn("religar", ot.bloqueado(ot.POR_ID["hibernacao"]))
        self.assertFalse(ot.BACKUP.exists())

    def test_hibernacao_verificacao_com_outro_erro_segue_para_o_powercfg(self):
        # ex.: sem elevação: não é a verificação que decide; quem aplica mostra o erro do Windows
        respostas = {"/a": (0, HIBER_OK_EN), "/hibernate": (1, "You must run this command as administrator.")}
        self._com_sonda(HIBER_OK_EN)
        ot._cmd = lambda args: respostas[args[1]]
        ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 1)
        with self.assertRaises(RuntimeError) as cm:
            ot.aplicar("hibernacao")
        self.assertIn("powercfg recusou desligar", str(cm.exception))
        self.assertIn("run this command as administrator", str(cm.exception))

    def _com_sonda(self, texto: str, rc: int = 0):
        cmd_orig, ot._cmd = ot._cmd, (lambda args: (rc, texto) if args[1] == "/a" else (0, ""))
        self.addCleanup(setattr, ot, "_cmd", cmd_orig)

    def test_hibernacao_sem_suporte_do_firmware_nao_se_aplica(self):
        # VM (runner do GitHub, por exemplo): o registro diz que a hibernação está ligada, mas o Windows não
        # consegue religá-la. Antes o ajuste aplicava e o Desfazer falhava.
        for texto, rc in ((HIBER_SEM_VM_EN, 0), (HIBER_SEM_VM_PT, 0), (HIBER_TUDO_FORA_EN, 1)):
            with self.subTest(texto=texto[:40], rc=rc):
                ot._HIBER_SUPORTADA = None
                self._com_sonda(texto, rc)
                ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 1)
                a = ot.POR_ID["hibernacao"]
                self.assertEqual(ot.estado(a), "N/A")
                self.assertIn("firmware", ot.bloqueado(a))
                with self.assertRaises(RuntimeError):
                    ot.aplicar("hibernacao")
                self.assertEqual(ot.aplicados(), [])  # nada foi alterado nem anotado no backup

    def test_hibernacao_suportada_ou_idioma_desconhecido_segue_disponivel(self):
        for texto in (HIBER_OK_EN, HIBER_OK_PT, HIBER_SEM_VM_NL, HIBER_SO_DESLIGADA_EN):
            with self.subTest(texto=texto[:40]):
                ot._HIBER_SUPORTADA = None
                self._com_sonda(texto)
                ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 1)
                self.assertEqual(ot.estado(ot.POR_ID["hibernacao"]), "PADRÃO")
                self.assertEqual(ot.bloqueado(ot.POR_ID["hibernacao"]), "")
        cmd_orig, ot._cmd = ot._cmd, (lambda args: (1, "acesso negado"))
        self.addCleanup(setattr, ot, "_cmd", cmd_orig)
        ot._HIBER_SUPORTADA = None
        self.assertTrue(ot._hibernacao_suportada())  # a sonda falhou: não escondemos o ajuste

    def test_hibernacao_desligada_nao_sonda(self):
        chamadas = []
        self._com_sonda(HIBER_OK_EN)
        ot._cmd = lambda args: (chamadas.append(args[1:]) or (0, HIBER_OK_EN))
        ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 0)
        self.assertEqual(ot.estado(ot.POR_ID["hibernacao"]), "ATIVO")
        self.assertEqual(chamadas, [])

    def test_erro_da_ferramenta_vem_com_a_mensagem_do_windows(self):
        # powercfg/bcdedit escrevem o motivo no stderr; sem ele o Desfazer falhava com "código 1" e nada mais
        from unittest import mock

        r = mock.Mock(
            returncode=1, stdout=b"", stderr="O hipervisor não dá suporte a este estado de espera.\r\n".encode("cp850")
        )
        with mock.patch.object(ot.subprocess, "run", return_value=r):
            rc, out = ot._cmd(["powercfg", "/hibernate", "on"])
        self.assertEqual(rc, 1)
        self.assertIn("hipervisor não dá suporte", out)
        r = mock.Mock(returncode=0, stdout=b"OK\r\n", stderr=b"")
        with mock.patch.object(ot.subprocess, "run", return_value=r):
            self.assertEqual(ot._cmd(["powercfg", "/a"]), (0, "OK\r\n"))

    def test_energia_desfaz_pelo_powercfg_sem_tocar_no_registro(self):
        # as chaves dos planos são protegidas contra escrita: tudo tem de passar pelo powercfg
        val = {"ac": 10, "dc": 5}
        plano = "381b4222-f694-41f0-9685-ff5bb260df2e"

        def cmd(args):
            if args[1] == "/getactivescheme":
                return 0, f"GUID do Esquema de Energia: {plano}  (Equilibrado)"
            if args[1] == "/qh":
                return 0, (
                    f"Índice de Configuração de Energia de AC Atual: 0x{val['ac']:08x}\r\n"
                    f"Índice de Configuração de Energia de DC Atual: 0x{val['dc']:08x}\r\n"
                )
            if args[1] in ("/setacvalueindex", "/setdcvalueindex"):
                val["ac" if "ac" in args[1] else "dc"] = int(args[-1])
            return 0, ""

        cmd_orig, ot._cmd = ot._cmd, cmd
        try:
            self.assertEqual(ot.estado(ot.POR_ID["core_parking"]), "PADRÃO")
            ot.aplicar("core_parking")
            self.assertEqual(val["ac"], 100)
            self.assertEqual(ot.estado(ot.POR_ID["core_parking"]), "ATIVO")
            ot.aplicar("core_parking")
            ot.desfazer("core_parking")
            self.assertEqual(val, {"ac": 10, "dc": 5})
            self.assertEqual(ot.REG.d, {})
        finally:
            ot._cmd = cmd_orig

    def test_energia_inexistente_nao_finge_que_aplicou(self):
        cmd_orig, ot._cmd = ot._cmd, lambda args: (1, "configuração inexistente")
        try:
            self.assertEqual(ot.estado(ot.POR_ID["wifi_power"]), "N/A")
            with self.assertRaises(RuntimeError):
                ot.aplicar("wifi_power")
            self.assertEqual(ot.aplicados(), [])
        finally:
            ot._cmd = cmd_orig

    def test_aviso_de_reinicio_some_depois_de_reiniciar(self):
        orig = ot.ligado_desde
        try:
            ot.ligado_desde = lambda: 0.0  # PC ligado "desde sempre"
            ot.aplicar("throttling")  # pede reinício
            ot.aplicar("prio_sep")  # não pede
            self.assertEqual(ot.aguardando_reinicio(), {"throttling"})
            import time

            ot.ligado_desde = lambda: time.time() + 60  # reiniciou depois de aplicar
            self.assertEqual(ot.aguardando_reinicio(), set())
        finally:
            ot.ligado_desde = orig

    def test_texto_sz_volta_ao_original(self):
        k = r"Control Panel\Keyboard"
        ot.REG.set("HKCU", k, "KeyboardDelay", "SZ", "1")
        ot.REG.set("HKCU", k, "KeyboardSpeed", "SZ", "31")
        antes = dict(ot.REG.d)
        ot.aplicar("teclado")
        self.assertEqual(ot.REG.get("HKCU", k, "KeyboardDelay")[2], "0")
        ot.desfazer("teclado")
        self.assertEqual(ot.REG.d, antes)

    def test_todos_os_ajustes_tem_campos(self):
        for a in ot.AJUSTES:
            self.assertIn(a["risco"], ("baixo", "médio", "alto"), a["id"])
            self.assertTrue(a["desc"] and a["cat"] and a["nome"], a["id"])
            self.assertTrue(a.get("reg") or a.get("tipo"), a["id"])
            for r in a.get("reg", []):
                self.assertIn(r[0], ("HKCU", "HKLM"))
                self.assertIn(r[3], ("DWORD", "SZ"))


class Jogos(unittest.TestCase):
    def test_pendentes_ignora_opcional_e_info(self):
        itens = [
            {"id": "a", "status": "FALTA", "instalavel": True, "opcional": False},
            {"id": "b", "status": "DESATUALIZADO", "instalavel": True, "opcional": False},
            {"id": "c", "status": "FALTA", "instalavel": True, "opcional": True},
            {"id": "d", "status": "INFO", "instalavel": False, "opcional": False},
            {"id": "e", "status": "OK", "instalavel": True, "opcional": False},
        ]
        self.assertEqual(jg.pendentes(itens), ["a", "b"])

    def test_componentes_tem_fonte_oficial(self):
        for c in jg.COMPONENTES:
            if c.get("tipo") in ("info", "dism"):
                continue
            self.assertTrue(c["url"].startswith("https://"), c["id"])
            self.assertTrue(c.get("signer"), c["id"])


if __name__ == "__main__":
    unittest.main()
