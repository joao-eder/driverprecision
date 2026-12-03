"""Testes do motor Linux (rodam só no Linux; no Windows são pulados)."""
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

LINUX = sys.platform.startswith("linux")
if LINUX:
    import driverprecision as dp
    import driverprecision_linux as lx
    import driverprecision_linux_drivers as drv
    import driverprecision_linux_jogos as jg
    import driverprecision_linux_otimiza as ot
    import driverprecision_linux_raiz as raiz
    import driverprecision_linux_saude as sd


@unittest.skipUnless(LINUX, "só no Linux")
class TestAuxiliarRaiz(unittest.TestCase):
    """O auxiliar root só faz o que está nas listas; o resto é recusado antes de tocar no sistema."""

    def recusa(self, pedido):
        with self.assertRaises(raiz.Recusado):
            raiz.executar(pedido)

    def test_recusa_fora_da_lista(self):
        self.recusa({"op": "gravar", "caminho": "/etc/passwd", "conteudo": "x"})
        self.recusa({"op": "gravar", "caminho": "/etc/sysctl.d/../passwd", "conteudo": "x"})
        self.recusa({"op": "apagar", "caminho": "/etc/shadow"})
        self.recusa({"op": "sysctl", "chave": "kernel.modprobe", "valor": 1})
        self.recusa({"op": "sysctl", "chave": "vm.swappiness", "valor": "1; reboot"})
        self.recusa({"op": "systemctl", "acao": "stop", "unidade": "ssh.service"})
        self.recusa({"op": "systemctl", "acao": "mask", "unidade": "fstrim.timer"})
        self.recusa({"op": "pacotes", "acao": "instalar", "nomes": ["netcat-openbsd"], "gerenciador": "apt"})
        self.recusa({"op": "pacotes", "acao": "instalar", "nomes": ["wine", "-o", "APT::x"], "gerenciador": "apt"})
        self.recusa({"op": "pacotes", "acao": "purgar", "nomes": ["wine"], "gerenciador": "apt"})
        self.recusa({"op": "comando", "id": "rm"})
        self.recusa({"op": "driver_ubuntu", "spec": "nvidia:550; rm -rf /"})
        self.recusa({"op": "qualquer"})

    def test_drivers_permitidos(self):
        for ok in ("nvidia-driver-550", "nvidia-driver-570-open", "bcmwl-kernel-source"):
            self.assertTrue(raiz.pacote_permitido(ok), ok)
        for ruim in ("nvidia-driver-550; ls", "nvidia-driver-55", "linux-image-generic", "nvidia-driver-550 x"):
            self.assertFalse(raiz.pacote_permitido(ruim), ruim)
        self.assertTrue(raiz.RX_UBUNTU_DRIVER.match("nvidia:550-open"))
        self.assertFalse(raiz.RX_UBUNTU_DRIVER.match("nvidia:550 --x"))

    def test_arquivos_sao_do_programa(self):
        for a in raiz.ARQUIVOS:
            self.assertTrue(os.path.isabs(a) and ".." not in a, a)
            self.assertIn("driverprecision", os.path.basename(a), a)

    def test_protocolo(self):
        import io
        entrada = io.StringIO(json.dumps({"op": "ping"}) + "\n" + json.dumps({"op": "gravar", "caminho": "/etc/x",
                                                                               "conteudo": ""}) + "\nlixo\n")
        saida = io.StringIO()
        with mock.patch("os.geteuid", return_value=0):
            raiz.servir(entrada, saida)
        r = [json.loads(x) for x in saida.getvalue().splitlines()]
        self.assertEqual(r[0], {"pronto": True})
        self.assertEqual(r[1], {"ok": True, "saida": "ok"})
        self.assertFalse(r[2]["ok"])
        self.assertIn("recusado", r[2]["erro"])
        self.assertFalse(r[3]["ok"])

    def test_nao_root_recusa_servir(self):
        import io
        saida = io.StringIO()
        with mock.patch("os.geteuid", return_value=1000):
            self.assertEqual(raiz.servir(io.StringIO(""), saida), 1)


@unittest.skipUnless(LINUX, "só no Linux")
class TestCoerencia(unittest.TestCase):
    """Tudo o que os motores pedem ao auxiliar está na lista dele (senão falharia só no PC do usuário)."""

    def test_ajustes_usam_so_o_permitido(self):
        with mock.patch.object(ot, "_tem_chrome", return_value=list(ot.CHROME_POL)):
            for a in ot.AJUSTES:
                for p in ot._partes(a):
                    if "arquivo" in p:
                        self.assertIn(p["arquivo"], raiz.ARQUIVOS, a["id"])
                    if "sysctl" in p:
                        self.assertIn(p["sysctl"], raiz.SYSCTL, a["id"])
                    if "systemctl" in p:
                        self.assertIn(p["systemctl"], raiz.UNIDADES, a["id"])
                    if "comando" in p:
                        self.assertIn(p["comando"], raiz.COMANDOS, a["id"])
        for k, _ in ot.ZRAM_SYSCTL:
            self.assertIn(k, raiz.SYSCTL)
        for fam in ("apt", "dnf", "pacman"):
            with mock.patch.object(lx, "familia", return_value=fam):
                self.assertTrue(raiz.pacote_permitido(ot._pacote_zram()))

    def test_pacotes_de_jogos_permitidos(self):
        for fam in ("apt", "dnf", "pacman"):
            for cid in list(jg.PACOTES) + ["vulkan"]:
                with mock.patch.object(jg, "_i386_ligado", return_value=True), \
                        mock.patch.object(jg, "_multilib_arch", return_value=True), \
                        mock.patch.object(lx, "disponivel", return_value=True), \
                        mock.patch.object(jg, "_gpus", return_value=[{"vendor": "intel"}, {"vendor": "amd"}]):
                    for n in jg.pacotes(cid, fam):
                        self.assertTrue(raiz.pacote_permitido(n), f"{fam}/{cid}: {n}")

    def test_reparos_usam_comandos_permitidos(self):
        import inspect
        src = inspect.getsource(sd.executar)
        import re
        for cid in re.findall(r'id="(\w+)"', src):
            self.assertIn(cid, raiz.COMANDOS)

    def test_mesma_interface_do_windows(self):
        for nome in ("AJUSTES", "POR_ID", "do_perfil", "listar", "aplicar", "desfazer", "aplicados", "ambiente", "bloqueado"):
            self.assertTrue(hasattr(ot, nome), nome)
        for nome in ("verificar", "instalar", "pendentes", "COMPONENTES", "POR_ID"):
            self.assertTrue(hasattr(jg, nome), nome)
        for nome in ("diagnostico", "avaliar", "REPAROS", "REP_ID", "executar"):
            self.assertTrue(hasattr(sd, nome), nome)
        for nome in ("scan", "recomendados", "avisos_site_fabricante", "instalar_lista"):
            self.assertTrue(hasattr(drv, nome), nome)
        for a in ot.AJUSTES:
            for campo in ("id", "cat", "nome", "risco", "desc"):
                self.assertIn(campo, a, a["id"])
            self.assertIn(a["risco"], ("baixo", "médio", "alto"))
            self.assertIn(a["cat"], ot.ORDEM_CATS["jogos"] + ot.ORDEM_CATS["escritorio"], a["id"])
        self.assertEqual(len(ot.POR_ID), len(ot.AJUSTES))


class _RaizFalsa:
    """Auxiliar falso: grava num 'disco' em memória e registra os pedidos."""

    def __init__(self, arquivos, sysctl, falhar_em=None):
        self.arquivos, self.sysctl, self.pedidos, self.falhar_em = arquivos, sysctl, [], falhar_em

    def pedir(self, op, **c):
        self.pedidos.append((op, c))
        if self.falhar_em and self.falhar_em(op, c):
            raise RuntimeError("falha simulada")
        raiz.executar  # garante import
        if op == "gravar":
            assert c["caminho"] in raiz.ARQUIVOS
            self.arquivos[c["caminho"]] = c["conteudo"]
        elif op == "apagar":
            assert c["caminho"] in raiz.ARQUIVOS
            self.arquivos.pop(c["caminho"], None)
        elif op == "sysctl":
            assert c["chave"] in raiz.SYSCTL
            self.sysctl[c["chave"]] = int(c["valor"])
        return ""


@unittest.skipUnless(LINUX, "só no Linux")
class TestAplicarDesfazer(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.arquivos, self.sysctl = {}, {"kernel.split_lock_mitigate": 1, "vm.max_map_count": 65530}
        self.raiz = _RaizFalsa(self.arquivos, self.sysctl)
        self.p = [mock.patch.object(ot, "BACKUP", Path(self.tmp.name) / "b.json"),
                  mock.patch.object(ot, "RAIZ", self.raiz),
                  mock.patch.object(lx, "ler", side_effect=lambda c, padrao=None: (self.arquivos.get(str(c), padrao) or "").strip()
                                    if str(c) in self.arquivos else padrao),
                  mock.patch.object(lx, "ler_bruto", side_effect=lambda c: self.arquivos.get(str(c))),
                  mock.patch.object(lx, "sysctl_ler", side_effect=lambda k: self.sysctl.get(k)),
                  mock.patch.object(lx, "sysctl_existe", side_effect=lambda k: k in self.sysctl),
                  mock.patch.object(lx, "ambiente", return_value={"gerenciado": False, "descricao": ""})]
        for x in self.p:
            x.start()

    def tearDown(self):
        for x in self.p:
            x.stop()
        self.tmp.cleanup()

    def test_aplica_e_volta_exatamente(self):
        a = ot.POR_ID["split_lock"]
        self.assertEqual(ot.estado(a), "PADRÃO")
        ot.aplicar("split_lock")
        self.assertEqual(self.sysctl["kernel.split_lock_mitigate"], 0)
        self.assertIn(ot.SYSCTL_SPLIT, self.arquivos)
        self.assertEqual(ot.estado(a), "ATIVO")
        self.assertEqual(ot.aplicados(), ["split_lock"])
        ot.aplicar("split_lock")  # de novo: o original guardado continua o da 1ª vez
        orig = json.loads(ot.BACKUP.read_text())["split_lock"]
        self.assertEqual([o for o in orig if "sysctl" in o][0]["antes"], 1)
        ot.desfazer("split_lock")
        self.assertEqual(self.sysctl["kernel.split_lock_mitigate"], 1)
        self.assertNotIn(ot.SYSCTL_SPLIT, self.arquivos)
        self.assertEqual(ot.aplicados(), [])
        self.assertIn("nada a desfazer", ot.desfazer("split_lock"))

    def test_minimo_nao_abaixa(self):
        self.sysctl["vm.max_map_count"] = 2147483642  # já maior (ex.: SteamOS): não abaixa
        ot.aplicar("max_map_count")
        self.assertEqual(self.sysctl["vm.max_map_count"], 2147483642)
        self.assertEqual(ot.estado(ot.POR_ID["max_map_count"]), "ATIVO")
        ot.desfazer("max_map_count")
        self.assertEqual(self.sysctl["vm.max_map_count"], 2147483642)
        self.assertNotIn(ot.SYSCTL_MAP, self.arquivos)

    def test_falha_no_meio_desfaz_o_que_fez(self):
        self.raiz.falhar_em = lambda op, c: op == "gravar"  # sysctl muda, gravar arquivo falha
        with self.assertRaises(RuntimeError):
            ot.aplicar("split_lock")
        self.assertEqual(self.sysctl["kernel.split_lock_mitigate"], 1)  # voltou
        self.assertEqual(ot.aplicados(), [])  # nada ficou marcado como aplicado

    def test_arquivo_que_ja_existia_volta_igual(self):
        self.arquivos[ot.SYSCTL_MAP] = "# meu\nvm.max_map_count = 300000\n"
        ot.aplicar("max_map_count")
        ot.desfazer("max_map_count")
        self.assertEqual(self.arquivos[ot.SYSCTL_MAP], "# meu\nvm.max_map_count = 300000\n")

    def test_bloqueado_nao_aplica(self):
        with mock.patch.object(lx, "tem_bateria", return_value=False):
            self.assertEqual(ot.bloqueado(ot.POR_ID["tampa_nada"]), "só para notebook")
            with self.assertRaises(RuntimeError):
                ot.aplicar("tampa_nada")
        self.assertEqual(self.raiz.pedidos, [])

    def test_pc_da_empresa(self):
        with mock.patch.object(lx, "ambiente", return_value={"gerenciado": True, "descricao": "domínio da empresa (SSSD)"}):
            self.assertTrue(ot.bloqueado(ot.POR_ID["split_lock"]).startswith("PC gerenciado"))
            with mock.patch.object(ot, "_gnome", return_value=lambda: True), \
                    mock.patch.object(lx, "desktop", return_value="gnome"):
                self.assertFalse(ot.controlado_pela_ti(ot.POR_ID["mouse_accel"]))  # preferência do usuário: liberada


@unittest.skipUnless(LINUX, "só no Linux")
class TestGsettings(unittest.TestCase):
    def test_volta_ao_padrao_com_reset(self):
        estado = {"v": "'default'", "pers": False}
        chamadas = []
        with mock.patch.object(lx, "gs_get", side_effect=lambda s, k: estado["v"]), \
                mock.patch.object(lx, "gs_personalizado", side_effect=lambda s, k: estado["pers"]), \
                mock.patch.object(lx, "gs_set", side_effect=lambda s, k, v: (chamadas.append(("set", v)), estado.update(v=v))), \
                mock.patch.object(lx, "gs_reset", side_effect=lambda s, k: (chamadas.append(("reset",)), estado.update(v="'default'"))):
            p = ot.POR_ID["mouse_accel"]["faz"][0]
            o = ot._guardar(p)
            ot._aplicar_parte(p)
            self.assertEqual(estado["v"], "'flat'")
            ot._devolver(o)
        self.assertEqual(chamadas, [("set", "'flat'"), ("reset",)])
        self.assertEqual(estado["v"], "'default'")

    def test_volta_ao_valor_do_usuario(self):
        estado = {"v": "'adaptive'"}
        with mock.patch.object(lx, "gs_get", side_effect=lambda s, k: estado["v"]), \
                mock.patch.object(lx, "gs_personalizado", return_value=True), \
                mock.patch.object(lx, "gs_set", side_effect=lambda s, k, v: estado.update(v=v)), \
                mock.patch.object(lx, "gs_reset") as reset:
            p = ot.POR_ID["mouse_accel"]["faz"][0]
            o = ot._guardar(p)
            ot._aplicar_parte(p)
            ot._devolver(o)
            reset.assert_not_called()
        self.assertEqual(estado["v"], "'adaptive'")

    def test_fora_do_gnome_nao_se_aplica(self):
        with mock.patch.object(lx, "desktop", return_value="kde"), \
                mock.patch.object(lx, "ambiente", return_value={"gerenciado": False}):
            self.assertIn("KDE", ot.bloqueado(ot.POR_ID["mouse_accel"]))
            self.assertIn("KDE", ot.bloqueado(ot.POR_ID["tampa_nada"]) if lx.tem_bateria() else "KDE")


@unittest.skipUnless(LINUX, "só no Linux")
class TestOrdemDosArquivos(unittest.TestCase):
    def test_arquivos_de_conf_d_sao_lidos_por_ultimo(self):
        """Pastas .d são lidas em ordem alfabética e o último vence: um '99-sysctl.conf' (ou de fabricante) não pode
        desfazer o ajuste depois de reiniciar."""
        for a in raiz.ARQUIVOS:
            if "/policies/" in a:
                continue
            self.assertTrue(os.path.basename(a).startswith("zz-driverprecision"), a)
            self.assertGreater(os.path.basename(a), "99-sysctl.conf")


@unittest.skipUnless(LINUX, "só no Linux")
class TestLogind(unittest.TestCase):
    def test_ordem_e_padroes(self):
        with tempfile.TemporaryDirectory() as t:
            etc, usr = Path(t, "etc"), Path(t, "usr")
            (etc / "d").mkdir(parents=True)
            (usr / "d").mkdir(parents=True)
            (etc / "logind.conf").write_text("[Login]\n#HandleLidSwitch=suspend\nHandlePowerKey=suspend\n")
            (usr / "d" / "50-x.conf").write_text("[Login]\nHandleLidSwitch=lock\n")
            (usr / "d" / "99-fabricante.conf").write_text("[Login]\nHandleLidSwitch=suspend\n")  # nosso "zz-" vem depois
            (etc / "d" / os.path.basename(ot.LOGIND_TAMPA)).write_text("[Login]\nHandleLidSwitch=ignore\n")
            (etc / "d" / "50-x.conf").write_text("[Login]\nHandleLidSwitchDocked=suspend\n")  # /etc vence o de /usr
            with mock.patch.object(lx, "PRINCIPAIS_LOGIND", [str(etc / "logind.conf")]), \
                    mock.patch.object(lx, "PASTAS_LOGIND", [str(etc / "d"), str(usr / "d")]):
                c = lx.logind_config()
        self.assertEqual(c["HandleLidSwitch"], "ignore")
        self.assertEqual(c["HandleLidSwitchExternalPower"], "ignore")  # herda de HandleLidSwitch
        self.assertEqual(c["HandleLidSwitchDocked"], "suspend")
        self.assertEqual(c["HandlePowerKey"], "suspend")
        self.assertEqual(c["HandleSuspendKey"], "suspend")  # padrão do systemd


@unittest.skipUnless(LINUX, "só no Linux")
class TestSaude(unittest.TestCase):
    D = {"familia": "apt", "distro": "Ubuntu 24.04.3 LTS", "kernel": "6.14.0", "pc_fabricante": "LENOVO",
         "pc_modelo": "ThinkPad T490", "bios_versao": "N2IET98W (1.76 )", "bios_fabricante": "LENOVO",
         "bios_data": "2024-03-12", "secureboot": True, "tpm": True, "criptografia": False,
         "firewall": {"nome": "ufw", "ligado": False},
         "atualizacoes": {"dias": 3, "pendentes": 4, "seguranca": 2, "pacotes_quebrados": True, "reiniciar": True},
         "auto_atualizacoes": False, "discos": [{"nome": "SAMSUNG MZVLB512", "saude": "Healthy"},
                                                {"nome": "WDC", "saude": "Warning", "avisos": ["spare"]}],
         "raiz_livre_gb": 20, "raiz_total_gb": 250, "ram_gb": 15.5, "ram_livre_gb": 8, "zram": False, "uptime_h": 200,
         "servicos_falha": ["bluetooth.service"], "notebook": True,
         "bateria": {"saude_pct": 64, "ciclos": 420}, "temperatura": 97.0,
         "redes": [{"nome": "Casa", "tipo": "802-11-wireless", "internet": "none"}], "impressao": "inactive",
         "inicializacao": ["a"] * 9, "timeshift": False}

    def test_avaliacao(self):
        itens = {i["id"]: i for i in sd.avaliar(self.D, {"gerenciado": True, "descricao": "SSSD"})}
        self.assertEqual(itens["update"]["status"], "ATENÇÃO")
        self.assertEqual(itens["reiniciar"]["status"], "ATENÇÃO")
        self.assertEqual(itens["auto_atualizacoes"]["ajuste"], "atualizacoes_auto")
        self.assertEqual(itens["firewall"]["ajuste"], "firewall")
        self.assertEqual(itens["criptografia"]["status"], "ATENÇÃO")  # notebook sem criptografia
        self.assertEqual(itens["disco_WDC"]["status"], "PROBLEMA")
        self.assertEqual(itens["pacotes"]["reparo"], "pacotes")
        self.assertEqual(itens["bateria"]["status"], "ATENÇÃO")
        self.assertEqual(itens["temperatura"]["status"], "PROBLEMA")
        self.assertEqual(itens["zram"]["ajuste"], "zram")
        self.assertEqual(itens["rede_Casa"]["reparo"], "dns")
        self.assertEqual(itens["ambiente"]["status"], "INFO")
        for i in itens.values():
            if i.get("reparo"):
                self.assertIn(i["reparo"], sd.REP_ID)
            if i.get("ajuste"):
                self.assertIn(i["ajuste"], ot.POR_ID)

    def test_bios_so_mostra(self):
        b = {i["id"]: i for i in sd.avaliar(self.D)}["bios"]
        self.assertEqual(b["status"], "INFO")
        self.assertIn("N2IET98W", b["detalhe"])
        self.assertIn("não verifica, não baixa e não instala", b["dica"])
        self.assertIn("ThinkPad T490", b["dica"])
        self.assertIsNone(b["reparo"])

    def test_tudo_certo(self):
        d = dict(self.D, atualizacoes={"pendentes": 0, "pacotes_quebrados": False}, firewall={"nome": "ufw", "ligado": True},
                 discos=[{"nome": "x", "saude": "Healthy"}], servicos_falha=[], temperatura=55.0, uptime_h=5,
                 bateria={"saude_pct": 92}, redes=[{"nome": "Casa", "internet": "full"}], criptografia=True,
                 auto_atualizacoes=True, raiz_livre_gb=120, inicializacao=[])
        ruins = [i for i in sd.avaliar(d) if i["status"] in ("ATENÇÃO", "PROBLEMA")]
        self.assertEqual(ruins, [])

    def test_diagnostico_neste_pc_nao_quebra(self):
        d = sd.diagnostico()
        self.assertIsInstance(d, dict)
        self.assertTrue(sd.avaliar(d, lx.ambiente()))


@unittest.skipUnless(LINUX, "só no Linux")
class TestJogos(unittest.TestCase):
    def test_ordem_32_bits_primeiro(self):
        feitos = []
        with mock.patch.object(jg, "instalar_um", side_effect=lambda c: (feitos.append(c), (True, False, "ok"))[1]):
            jg.instalar(["wine", "steam", "i386", "vulkan"])
        self.assertEqual(feitos, ["i386", "vulkan", "steam", "wine"])

    def test_senha_cancelada_para_o_lote(self):
        feitos = []

        def um(c):
            feitos.append(c)
            raise lx.SemPermissao("senha não confirmada: nada foi alterado")
        with mock.patch.object(jg, "instalar_um", side_effect=um):
            r = jg.instalar(["i386", "wine", "steam"])
        self.assertEqual(feitos, ["i386"])
        self.assertEqual(len(r["falha"]), 3)

    def test_verificar_neste_pc(self):
        itens = jg.verificar()
        self.assertEqual([i["id"] for i in itens], [c["id"] for c in jg.COMPONENTES])
        for i in itens:
            self.assertIn(i["status"], ("OK", "FALTA", "DESATUALIZADO", "INFO"))
            if i["status"] == "OK":
                self.assertFalse(i["instalavel"])
        self.assertTrue(set(jg.pendentes(itens)) <= {i["id"] for i in itens if i["instalavel"]})


@unittest.skipUnless(LINUX, "só no Linux")
class TestDrivers(unittest.TestCase):
    SAIDA = """== /sys/devices/pci0000:00/0000:00:01.0/0000:01:00.0 ==
modalias : pci:v000010DEd00001F99sv00001043sd000018EFbc03sc00i00
vendor   : NVIDIA Corporation
model    : TU117M [GeForce GTX 1650 Mobile / Max-Q]
driver   : nvidia-driver-570-server - distro non-free
driver   : nvidia-driver-570 - distro non-free recommended
driver   : nvidia-driver-535 - distro non-free
driver   : xserver-xorg-video-nouveau - distro free builtin
"""

    def test_le_recomendado(self):
        with mock.patch.object(lx, "tem", return_value=True), \
                mock.patch.object(lx, "cmd", return_value=(0, self.SAIDA, "")):
            r = drv._ubuntu_drivers()
        self.assertEqual(len(r), 1)
        self.assertEqual(r[0]["rec"], "nvidia-driver-570")
        with mock.patch.object(lx, "saida", return_value="  Candidate: 570.195.03-0ubuntu0.24.04.1"):
            c = drv._candidato(r[0])
        self.assertEqual(c["spec"], "nvidia:570")
        self.assertEqual(c["provider"], "NVIDIA")
        self.assertTrue(raiz.RX_UBUNTU_DRIVER.match(c["spec"]))

    def test_scan_neste_pc(self):
        with tempfile.TemporaryDirectory() as t, mock.patch.object(dp, "OUT", Path(t)), \
                mock.patch.object(dp, "STATE", Path(t) / "s.json"):
            e = drv.scan()
            self.assertTrue(os.path.exists(e["relatorio"]))
        self.assertIn("system", e)
        for d in e["devices"]:
            self.assertIn(d["status"], ("OK", "SEM DRIVER", "VERIFICAR", "ATUALIZAR"))
        self.assertEqual(drv.avisos_site_fabricante(e), [])


if __name__ == "__main__":
    unittest.main()
