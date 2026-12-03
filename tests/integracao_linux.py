"""
Teste de integração em Linux DE VERDADE (máquina descartável do GitHub Actions, Ubuntu com systemd).

Roda como usuário comum, igual ao usuário do app: o que precisa de root passa pelo pkexec de verdade
(a máquina de teste tem uma regra do polkit que libera o usuário 'runner', já que não há quem digite a senha).
Aplica e desfaz cada ajuste e confere que tudo voltou ao original, instala os componentes de jogos, roda a
Saúde do PC e os reparos, a verificação de drivers e abre a janela. NÃO rode no seu PC: ele altera o sistema.

Uso: python3 tests/integracao_linux.py [otimiza] [gui] [jogos] [saude] [drivers] [distro]
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import driverprecision as dp  # noqa: E402

FALHAS: list[str] = []
AVISOS: list[str] = []


def ok(m): print("  [ OK ] " + m, flush=True)
def aviso(m): AVISOS.append(m); print("  [AVISO] " + m, flush=True)
def falha(m): FALHAS.append(m); print("  [FALHA] " + m, flush=True)
def titulo(m): print(f"\n{'=' * 78}\n{m}\n{'=' * 78}", flush=True)
def check(cond, m): (ok if cond else falha)(m)


def sudo(*args: str, timeout: int = 600) -> tuple[int, str]:
    """Só para CONFERIR o resultado por fora (o app em si usa o pkexec)."""
    r = subprocess.run(["sudo", "-n", *args], capture_output=True, text=True, timeout=timeout)
    return r.returncode, (r.stdout or "") + (r.stderr or "")


# o que o systemd roda no boot para aplicar /etc/sysctl.d (mesma ordem de leitura do reinício)
SYSCTL_BOOT = next((p for p in ("/usr/lib/systemd/systemd-sysctl", "/lib/systemd/systemd-sysctl") if os.path.exists(p)),
                   "/usr/lib/systemd/systemd-sysctl")

dp.set_logger(lambda m: print("      " + m, flush=True) if m.strip() else None)


# ------------------------------------------------------------------ otimização
def _foto(lx, ot, raiz) -> dict:
    f = {"arq:" + a: lx.ler_bruto(a) for a in sorted(raiz.ARQUIVOS)}
    f.update({"sysctl:" + k: lx.sysctl_ler(k) for k in sorted(raiz.SYSCTL)})
    for a in ot.AJUSTES:
        for p in a.get("faz", []):
            if "gs" in p or "gs_se_gnome" in p:
                s, k = p.get("gs") or p["gs_se_gnome"]
                f[f"gs:{s} {k}"] = (lx.gs_get(s, k), lx.gs_personalizado(s, k))
            if "systemctl" in p:
                f["unit:" + p["systemctl"]] = lx.systemctl_estado(p["systemctl"])
    f["pacote:zram"] = lx.instalado(ot._pacote_zram()) if ot._pacote_zram() else None
    f["ufw"] = ot._ufw_ligado()
    f["perfil"] = lx.perfil_energia()
    return f


def _logind_systemd() -> dict:
    """Configuração do logind segundo o PRÓPRIO systemd (para comparar com a nossa leitura)."""
    r = subprocess.run(["systemd-analyze", "cat-config", "systemd/logind.conf"], capture_output=True, text=True)
    d = {}
    for ln in r.stdout.splitlines():
        m = re.match(r"^\s*(Handle\w+)\s*=\s*(\S+)\s*$", ln)
        if m:
            d[m.group(1)] = m.group(2)
    return d


def _conferir_real(aid: str, ot, lx) -> None:
    """Depois de aplicar: confere com as ferramentas do próprio sistema que a configuração vale de verdade."""
    if aid in ("tampa_nada", "botoes_nada"):
        nossa, dele = lx.logind_config(), _logind_systemd()
        for k, v in dele.items():
            check(nossa.get(k) == v, f"{aid}: {k}={v} segundo o systemd, {nossa.get(k)} na nossa leitura")
    if aid in ("split_lock", "max_map_count"):
        rc, out = sudo(SYSCTL_BOOT)
        chave = {"split_lock": "kernel.split_lock_mitigate", "max_map_count": "vm.max_map_count"}[aid]
        v = lx.sysctl_ler(chave)
        alvo = 0 if aid == "split_lock" else ot.MAP_COUNT
        check(rc == 0 and (v == alvo if aid == "split_lock" else v >= alvo),
              f"{aid}: depois de reaplicar os arquivos como no boot (systemd-sysctl) {chave}={v}")
    if aid == "usb_suspend":
        if subprocess.run(["udevadm", "verify", "--help"], capture_output=True).returncode != 0:
            aviso("usb_suspend: 'udevadm verify' não existe nesta versão do systemd (regra conferida pelo estado)")
        else:
            rc, out = sudo("udevadm", "verify", ot.UDEV_USB)
            check(rc == 0, f"usb_suspend: regra udev válida (udevadm verify): {out.strip()[:120]}")
    if aid == "zram":
        rc, out = sudo("modprobe", "zram")
        if rc != 0:
            aviso(f"zram: o kernel desta máquina de teste não tem o módulo zram ({out.strip()[:120]})")
            return
        sudo("systemctl", "daemon-reload")
        rc, out = sudo("systemctl", "start", "dev-zram0.swap")
        time.sleep(2)
        swaps = lx.ler("/proc/swaps") or ""
        if rc == 0 and "/dev/zram0" in swaps:
            ok("zram: memória comprimida ativa de verdade (/dev/zram0 em uso como swap)")
        else:
            falha(f"zram: não ativou: rc={rc} {out.strip()[:200]} swaps={swaps!r}")
        sudo("systemctl", "stop", "dev-zram0.swap")
        sudo("systemctl", "stop", "systemd-zram-setup@zram0.service")
    if aid == "firewall":
        rc, out = sudo("ufw", "status")
        check("Status: active" in out, f"firewall: ufw status -> {out.strip()[:60]}")
    if aid == "chrome_memoria":
        for n, arq in ot.CHROME_POL.items():
            txt = lx.ler(arq)
            if txt:
                check(json.loads(txt).get("MemorySaverModeSavings") == 1, f"chrome_memoria: política JSON válida em {arq}")
    if aid == "atualizacoes_auto":
        check(ot._apt_valor("APT::Periodic::Unattended-Upgrade") == "1", "atualizacoes_auto: apt-config confirma")


def t_otimiza() -> None:
    titulo("OTIMIZAÇÃO: aplicar -> conferir no sistema -> desfazer -> conferir que voltou EXATAMENTE ao original")
    import driverprecision_linux as lx
    import driverprecision_linux_otimiza as ot
    import driverprecision_linux_raiz as raiz
    ot.BACKUP = Path(tempfile.mkdtemp()) / "bk.json"
    lx.tem_bateria = lambda: True  # máquina de teste não tem bateria: força os ajustes de notebook para testá-los
    print("  usuário:", os.getuid(), "| modo admin:", lx.modo_admin(), "| desktop:", lx.desktop(), "|", lx.distro())
    check(lx.modo_admin() == "pkexec", "o app vai pedir permissão pelo pkexec (como no PC do usuário)")
    sudo(SYSCTL_BOOT)  # ponto de partida = o que os arquivos do sistema mandam (como logo depois de ligar)
    testados = 0
    for a in ot.AJUSTES:
        aid = a["id"]
        bl = ot.bloqueado(a)
        if bl:
            aviso(f"{aid}: não se aplica a esta máquina de teste ({bl})")
            continue
        antes, e0 = _foto(lx, ot, raiz), ot.estado(a)
        try:
            r = ot.aplicar(aid)
            e1 = ot.estado(a)
            check(e1 == "ATIVO", f"{aid}: aplicar -> {r} | estado {e0} -> {e1}")
            _conferir_real(aid, ot, lx)
            ot.aplicar(aid)  # de novo: não pode perder o original
            r2 = ot.desfazer(aid)
        except Exception as ex:
            falha(f"{aid}: {type(ex).__name__}: {ex}")
            try:
                ot.desfazer(aid)
            except Exception:
                pass
            continue
        if aid in ("split_lock", "max_map_count"):
            sudo(SYSCTL_BOOT)  # como num reinício: os arquivos que ficaram valem
        depois, e2 = _foto(lx, ot, raiz), ot.estado(a)
        dif = {k: (antes[k], depois[k]) for k in antes if antes[k] != depois[k]}
        check(not dif and e2 == e0, f"{aid}: desfazer -> {r2} | voltou ao original" + (f" DIFERENÇAS: {dif}" if dif else "")
              + ("" if e2 == e0 else f" estado {e0} -> {e2}"))
        check(aid not in ot.aplicados(), f"{aid}: saiu da lista de aplicados")
        testados += 1
    check(testados >= 8, f"{testados} ajustes testados de verdade nesta máquina")
    sobras = [a for a in raiz.ARQUIVOS if os.path.exists(a)]
    check(not sobras, "nenhum arquivo do programa ficou para trás" + (f": {sobras}" if sobras else ""))
    lx.RAIZ.fechar()


# ------------------------------------------------------------------ interface
def t_gui() -> None:
    titulo("INTERFACE: abre a janela real (run_gui), carrega as 5 telas, aplica e desfaz um ajuste pela tela")
    import tkinter as tk
    import driverprecision_abas as ab
    import driverprecision_gui as g
    import driverprecision_linux_otimiza as ot
    import driverprecision_tema as tema
    ot.BACKUP = Path(tempfile.mkdtemp()) / "bk.json"
    saida = Path(os.environ.get("PRINTS", tempfile.gettempdir()))
    saida.mkdir(parents=True, exist_ok=True)
    inst: dict = {}
    erros: list[str] = []

    def captura(cls, chave):
        orig = cls.__init__

        def init(self, *a, **k):
            orig(self, *a, **k)
            inst[chave(a) if callable(chave) else chave] = self
        cls.__init__ = init
    captura(g.App, "drivers")
    captura(ab.AbaJogos, "jogos")
    captura(ab.AbaSaude, "saude")
    captura(ab.AbaOtimizacao, lambda a: "otimiza" if (a[2] if len(a) > 2 else "jogos") == "jogos" else "escritorio")
    captura(tema.Janela, "jan")
    tk.Tk.report_callback_exception = lambda self, *a: erros.append("".join(traceback.format_exception(*a)))

    def esperar(root, cond, seg=180):
        fim = time.time() + seg
        while time.time() < fim and not cond():
            root.update()
            time.sleep(0.05)
        return cond()

    def foto(nome):
        subprocess.run(["import", "-window", "root", str(saida / f"linux_{nome}.png")])

    resultado = {}

    def roteiro(root):
        try:
            j = inst["jan"]
            ao, ae, aj, sa, dr = inst["otimiza"], inst["escritorio"], inst["jogos"], inst["saude"], inst["drivers"]
            check(esperar(root, lambda: ao.ajustes and ae.ajustes and sa.itens), "Otimização, Escritório e Saúde carregaram")
            check(len(ao.ajustes) == len(ot.do_perfil("jogos")), f"Otimização: {len(ao.ajustes)} ajustes")
            check(len(ae.ajustes) == len(ot.do_perfil("escritorio")), f"Escritório: {len(ae.ajustes)} ajustes")
            check(len(sa.itens) >= 10, f"Saúde do PC: {len(sa.itens)} itens")
            dr.verificar()
            check(esperar(root, lambda: dr.estado is not None, 300), "Drivers: verificação terminou")
            j.mostrar("drivers"); esperar(root, lambda: False, 1); foto("drivers")
            j.mostrar("jogos"); aj.verificar()
            check(esperar(root, lambda: bool(aj.itens)), f"Jogos: {len(aj.itens)} componentes")
            esperar(root, lambda: False, 1); foto("jogos")
            for chave, aba in (("otimiza", ao), ("escritorio", ae)):
                j.mostrar(chave)
                cx = {i for i in aba.ajustes if aba.tree.set(i, "sel") != ""}
                aba.marcar_todos()
                check(aba.marcados == cx, f"{chave}: Marcar todos ({len(cx)})")
                aba.desmarcar_todos()
                check(not aba.marcados, f"{chave}: Desmarcar todos")
                aba.recomendados()
                esperar(root, lambda: False, 1); foto(chave)
                aba.desmarcar_todos()
            j.mostrar("saude"); esperar(root, lambda: False, 1); foto("saude")
            # aplicar e desfazer pela tela (pkexec de verdade, a partir da thread da interface)
            j.mostrar("otimiza")
            aid = next((i for i in ("split_lock", "mouse_accel", "max_map_count", "usb_suspend") if ao.tree.exists(i) and
                        ao.tree.set(i, "sel") != "" and ao.ajustes[i]["estado"] != "ATIVO"), None)
            if aid:
                e0 = ao.ajustes[aid]["estado"]
                ab._oferecer_reinicio = lambda *a, **k: None  # sem janela de "reiniciar agora?" no teste
                ao._executa([aid], ot.aplicar, "Aplicando", True)
                check(esperar(root, lambda: ao.ajustes.get(aid, {}).get("estado") == "ATIVO" and str(ao.btn.cget("state")) == "normal"),
                      f"tela: aplicar {aid} -> aparece Ativo ({ao.msg.cget('text')})")
                check(aid in ot.aplicados(), f"tela: {aid} registrado como aplicado")
                ao._executa([aid], ot.desfazer, "Desfazendo", False)
                check(esperar(root, lambda: ao.ajustes.get(aid, {}).get("estado") == e0 and str(ao.btn.cget("state")) == "normal"),
                      f"tela: desfazer {aid} -> {ao.ajustes.get(aid, {}).get('estado')} ({ao.msg.cget('text')})")
                check(not ot.aplicados(), "tela: nada ficou aplicado")
            else:
                aviso("nenhum ajuste de sistema disponível para testar pela tela")
            resultado["ok"] = True
        except Exception:
            erros.append(traceback.format_exc())
        finally:
            root.destroy()

    orig_ml = tk.Tk.mainloop
    tk.Tk.mainloop = lambda root, n=0: (root.after(500, roteiro, root), orig_ml(root, n))[1]
    g.run_gui()
    tk.Tk.mainloop = orig_ml
    check(resultado.get("ok") is True, "roteiro da interface completo")
    check(not erros, "nenhum erro na interface" + ("".join("\n" + e for e in erros) if erros else ""))


# ------------------------------------------------------------------ jogos
def t_jogos() -> None:
    titulo("JOGOS: verificar -> instalar TUDO o que falta (inclusive opcionais e Flathub) -> verificar")
    import driverprecision_linux_jogos as jg
    antes = jg.verificar()
    for i in antes:
        print(f"    {i['status']:<13} {i['nome'][:44]:<44} {i['detalhe'][:60]}")
    ids = [i["id"] for i in antes if i["instalavel"]]
    t0 = time.time()
    r = jg.instalar(ids, lambda n, t, nome: None)
    print(f"  tempo: {time.time() - t0:.0f} s")
    for nome, msg in r["falha"]:
        falha(f"instalar {nome}: {msg}")
    depois = {i["id"]: i for i in jg.verificar()}
    for cid in ids:
        check(depois[cid]["status"] == "OK", f"{depois[cid]['nome']}: {depois[cid]['status']} ({depois[cid]['detalhe']})")
    check(not jg.pendentes(list(depois.values())), "nada pendente depois de instalar")
    import driverprecision_linux as lx
    lx.RAIZ.fechar()
    rc = subprocess.run(["bash", "-lc", "wine --version && winetricks --version && gamemoded --version && command -v mangohud lutris steam"],
                        capture_output=True, text=True)
    check(rc.returncode == 0, "programas instalados respondem: " + " | ".join(rc.stdout.split("\n")[:4]))


# ------------------------------------------------------------------ saúde
def t_saude() -> None:
    titulo("SAÚDE DO PC: diagnóstico real e reparos")
    import driverprecision_linux as lx
    import driverprecision_linux_saude as sd
    t0 = time.time()
    d = sd.diagnostico()
    print(f"  diagnóstico em {time.time() - t0:.1f} s")
    for k in ("distro", "kernel", "familia", "raiz_total_gb", "ram_gb", "uptime_h", "atualizacoes", "firewall"):
        check(d.get(k) not in (None, "", {}), f"diagnóstico leu {k}: {str(d.get(k))[:80]}")
    for i in sd.avaliar(d, lx.ambiente()):
        print(f"    {i['status']:<9} {i['grupo'][:20]:<20} {i['nome'][:34]:<34} {i['detalhe'][:70]}")
    esperado_ok = {"dns": lx.tem("resolvectl"), "temp": True, "pacotes": lx.familia() == "apt",
                   "impressao": lx.unidade_existe("cups.service")}
    for rid, deve in esperado_ok.items():
        okr, _, msg = sd.executar(rid)
        if deve:
            check(okr, f"reparo {rid}: {msg[:160]}")
        else:
            check(not okr and msg, f"reparo {rid} indisponível aqui e avisa: {msg[:120]}")
    aviso("reparo rede_reset não executado: derrubaria a rede da máquina de teste")
    lx.RAIZ.fechar()


# ------------------------------------------------------------------ drivers
def t_drivers() -> None:
    titulo("DRIVERS: verificação real")
    import driverprecision_linux_drivers as drv
    dp.OUT = Path(tempfile.mkdtemp())
    dp.STATE = dp.OUT / "s.json"
    e = drv.scan()
    if e["devices"]:
        ok(f"{len(e['devices'])} peças lidas")
    else:
        aviso("nenhuma peça PCI/USB nesta máquina virtual (Hyper-V): só a leitura foi testada")
    for dv in e["devices"]:
        print(f"    {dv['status']:<10} {dv['bus']:<4} {dv['tipo'][:16]:<16} {dv['name'][:50]:<50} {dv['driver']}")
    check(os.path.exists(e["relatorio"]), "relatório gerado")
    check(drv.avisos_site_fabricante(e) == [], "nenhum aviso de site de fabricante (só repositório oficial)")
    print("  recomendados:", [b["title"] for _, b in drv.recomendados(e)])


# ------------------------------------------------------------------ outras distribuições (contêiner)
def t_distro() -> None:
    titulo("DISTRIBUIÇÃO: detecção, nomes de pacotes e telas sem erro")
    import driverprecision_linux as lx
    import driverprecision_linux_jogos as jg
    import driverprecision_linux_otimiza as ot
    import driverprecision_linux_saude as sd
    esperado = os.environ.get("FAMILIA_ESPERADA")
    fam = lx.familia()
    print("  ", lx.distro(), "| família:", fam)
    check(fam == esperado, f"gerenciador de pacotes detectado: {fam} (esperado {esperado})")
    nomes = {n for cid in list(jg.PACOTES) + ["vulkan"] for n in jg.pacotes(cid, fam)}
    print("   Steam:", jg.pacotes("steam", fam) or "pelo Flathub (fora dos repositórios ligados)")
    z = ot._pacote_zram()
    if z and not lx.disponivel(z, fam):
        aviso(f"{z} não existe nesta distribuição: o ajuste de memória comprimida fica como 'não se aplica'")
        check(ot.bloqueado(ot.POR_ID["zram"]) != "", "zram: aparece como 'não se aplica'")
    for n in sorted(nomes):
        if n.endswith(":i386") and "i386" not in lx.arquiteturas_extras():
            continue
        if lx.disponivel(n, fam):
            ok(f"pacote existe no repositório oficial: {n}")
        else:  # o que importa: a tela não pode oferecer instalar algo que não existe (conferido abaixo)
            aviso(f"{n} fora dos repositórios ligados desta distribuição")
    for cid in jg.ALTERNATIVA_FLATPAK:
        if not jg.pacotes(cid, fam):
            print(f"   {cid}: fora dos repositórios ligados, vai pelo Flathub")
    for perfil in ("jogos", "escritorio"):
        lst = ot.listar(perfil)
        check(len(lst) == len(ot.do_perfil(perfil)), f"{perfil}: {len(lst)} ajustes listados sem erro")
    itens = jg.verificar()
    check(len(itens) == len(jg.COMPONENTES), f"jogos: {len(itens)} componentes verificados sem erro")
    for i in itens:
        print(f"    {i['status']:<13} inst={i['instalavel']!s:<5} {i['nome'][:44]:<44} {i['detalhe'][:70]}")
        if i["status"] == "FALTA" and not i["instalavel"] and i["id"] != "i386":
            check("repositórios" in i["detalhe"], f"{i['id']}: a tela explica por que não dá para instalar")
        if i["instalavel"] and i["id"] in jg.PACOTES and jg.pacotes(i["id"], fam):
            fora = [n for n in jg.pacotes(i["id"], fam) if not n.endswith(":i386") and not lx.disponivel(n, fam)]
            check(not fora, f"{i['id']}: só é oferecido para instalar porque o pacote existe" + (f" (faltam {fora})" if fora else ""))
    check(bool(sd.avaliar(sd.diagnostico(), lx.ambiente())), "saúde: diagnóstico sem erro")


def main() -> None:
    if not sys.platform.startswith("linux") or not os.environ.get("GITHUB_ACTIONS"):
        sys.exit("Só roda no Linux descartável do GitHub Actions (este teste ALTERA o sistema).")
    print("python", sys.version.split()[0], "| uid", os.getuid(), "|", os.environ.get("ImageOS", ""), flush=True)
    quais = sys.argv[1:] or ["otimiza", "saude", "drivers", "gui", "jogos"]
    for q in quais:
        try:
            {"otimiza": t_otimiza, "gui": t_gui, "jogos": t_jogos, "saude": t_saude, "drivers": t_drivers,
             "distro": t_distro}[q]()
        except Exception:
            falha(f"{q}: exceção não tratada\n{traceback.format_exc()}")
    titulo(f"RESULTADO: {len(FALHAS)} falha(s), {len(AVISOS)} aviso(s)")
    for m in AVISOS:
        print("  aviso:", m)
    for m in FALHAS:
        print("  FALHA:", m)
    sys.exit(1 if FALHAS else 0)


if __name__ == "__main__":
    main()
