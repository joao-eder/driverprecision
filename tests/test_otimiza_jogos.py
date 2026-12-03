"""Otimização (aplicar/desfazer com registro falso) e regras dos componentes de jogos. Não toca no sistema."""
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
try:
    import winreg  # noqa: F401  (só existe no Windows)
except ImportError:
    raise unittest.SkipTest("testes do Windows: só rodam no Windows") from None
import driverprecision_jogos as jg  # noqa: E402
import driverprecision_otimiza as ot  # noqa: E402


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

    def tearDown(self):
        ot.REG, ot.BACKUP = self._reg, self._bk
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
        ot._cmd = lambda args: (chamadas.append(args[1:]) or (0, ""))
        try:
            ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 1)
            ot.aplicar("hibernacao")
            ot.REG.set("HKLM", ot.PWR, "HibernateEnabled", "DWORD", 0)  # o que o powercfg faria
            self.assertEqual(ot.estado(ot.POR_ID["hibernacao"]), "ATIVO")
            ot.desfazer("hibernacao")
            self.assertEqual(chamadas, [["/hibernate", "off"], ["/hibernate", "on"]])

            chamadas.clear()  # já estava desligada: desfazer não liga
            ot.aplicar("hibernacao")
            ot.desfazer("hibernacao")
            self.assertEqual(chamadas, [["/hibernate", "off"]])
        finally:
            ot._cmd = cmd_orig

    def test_energia_desfaz_pelo_powercfg_sem_tocar_no_registro(self):
        # as chaves dos planos são protegidas contra escrita: tudo tem de passar pelo powercfg
        val = {"ac": 10, "dc": 5}
        plano = "381b4222-f694-41f0-9685-ff5bb260df2e"

        def cmd(args):
            if args[1] == "/getactivescheme":
                return 0, f"GUID do Esquema de Energia: {plano}  (Equilibrado)"
            if args[1] == "/qh":
                return 0, (f"Índice de Configuração de Energia de AC Atual: 0x{val['ac']:08x}\r\n"
                           f"Índice de Configuração de Energia de DC Atual: 0x{val['dc']:08x}\r\n")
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
            ot.ligado_desde = lambda: 0.0                    # PC ligado "desde sempre"
            ot.aplicar("throttling")                         # pede reinício
            ot.aplicar("prio_sep")                           # não pede
            self.assertEqual(ot.aguardando_reinicio(), {"throttling"})
            import time
            ot.ligado_desde = lambda: time.time() + 60       # reiniciou depois de aplicar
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
        itens = [{"id": "a", "status": "FALTA", "instalavel": True, "opcional": False},
                 {"id": "b", "status": "DESATUALIZADO", "instalavel": True, "opcional": False},
                 {"id": "c", "status": "FALTA", "instalavel": True, "opcional": True},
                 {"id": "d", "status": "INFO", "instalavel": False, "opcional": False},
                 {"id": "e", "status": "OK", "instalavel": True, "opcional": False}]
        self.assertEqual(jg.pendentes(itens), ["a", "b"])

    def test_componentes_tem_fonte_oficial(self):
        for c in jg.COMPONENTES:
            if c.get("tipo") in ("info", "dism"):
                continue
            self.assertTrue(c["url"].startswith("https://"), c["id"])
            self.assertTrue(c.get("signer"), c["id"])


if __name__ == "__main__":
    unittest.main()
