"""
Interface gráfica do DriverPrecision para usuário comum.

Fluxo: [Verificar agora] -> lista do que foi encontrado (já marcado) -> [Instalar] -> pronto.
Tudo o que é técnico fica no relatório e em "Detalhes".
"""

from __future__ import annotations

import argparse
import contextlib
import ctypes
import os
import queue
import re
import subprocess
import sys
import threading
import tkinter as tk
from tkinter import messagebox, ttk

import driverprecision as dp
import driverprecision_tema as tema
from driverprecision_tema import AZUL, LARANJA, VERDE


def _elevar_se_preciso() -> bool:
    """Reabre o programa como administrador (1 aviso do UAC). True = este processo deve encerrar."""
    if dp.is_admin() or "--sem-elevar" in sys.argv:
        return False
    if getattr(sys, "frozen", False):
        exe, params = sys.executable, "--sem-elevar"
    else:
        exe = sys.executable.replace("python.exe", "pythonw.exe")
        params = f'"{os.path.abspath(sys.argv[0])}" --sem-elevar'
    r = ctypes.windll.shell32.ShellExecuteW(None, "runas", exe, params, os.getcwd(), 1)
    return r > 32  # usuário recusou o UAC: segue sem admin (só verifica)


class App:
    def __init__(self, root: tk.Tk, parent=None) -> None:
        parent = parent or root
        self.root = root
        self.q: queue.Queue = queue.Queue()
        self.estado: dict | None = None
        self.itens: dict[str, dict] = {}
        self.marcados: set[str] = set()
        self.relatorio = None

        topo = ttk.Frame(parent, padding=(28, 24, 28, 4))
        topo.pack(fill="x")
        ttk.Label(topo, text="Drivers do seu computador", style="Titulo.TLabel").pack(anchor="w")
        sub = ttk.Label(
            topo,
            text="Encontra e instala o driver certo de cada peça, direto do fabricante. Nada de driver genérico.",
            style="Sub.TLabel",
            wraplength=820,
            justify="left",
        )
        sub.pack(anchor="w")

        self.corpo = ttk.Frame(parent, padding=(28, 12))
        self.corpo.pack(fill="both", expand=True)

        self.msg = ttk.Label(
            self.corpo,
            text="Clique em Verificar agora. Leva de 1 a 3 minutos.",
            style="Msg.TLabel",
            wraplength=820,
            justify="left",
        )
        self.msg.pack(anchor="w", pady=(0, 8))
        self.passo = ttk.Label(self.corpo, text="", style="Sub.TLabel")
        self.passo.pack(anchor="w")
        self.barra = ttk.Progressbar(self.corpo, mode="indeterminate")

        self.barra_sel = tema.barra_selecao(self.corpo, self.marcar_todos, self.desmarcar_todos)
        self.lista_frame, self.tree = tema.lista(
            self.corpo, columns=("sel", "disp", "atual", "novo", "fonte"), show="headings", selectmode="none"
        )
        for col, txt, w, anc in (
            ("sel", "", 36, "center"),
            ("disp", "Peça do computador", 200, "w"),
            ("atual", "Versão atual", 115, "w"),
            ("novo", "Nova versão", 115, "w"),
            ("fonte", "Driver de", 130, "w"),
        ):
            self.tree.heading(col, text=txt)
            self.tree.column(col, width=w, anchor=anc, stretch=col == "disp")  # type: ignore[call-overload]
        self.tree.bind("<Button-1>", self._toggle)
        self.aviso = ttk.Label(self.corpo, text="", style="Sub.TLabel", wraplength=820, justify="left")
        self.passo.configure(justify="left")
        tema.quebra_automatica(parent, sub, self.msg, self.passo, self.aviso)

        self.det_frame = ttk.Frame(self.corpo)
        self.txt = tema.texto_log(self.det_frame, height=10)
        self.txt.pack(fill="both", expand=True)

        base = ttk.Frame(parent, padding=(28, 10, 28, 22))
        base.pack(side="bottom", fill="x", before=self.corpo)  # botões sempre visíveis, mesmo em tela baixa
        self.btn = ttk.Button(base, text="Verificar agora", style="Grande.TButton", command=self.verificar)
        self.btn.pack(side="right")
        self.btn2 = ttk.Button(base, text="Ver relatório completo", command=self.abrir_relatorio)
        self.btn_site = ttk.Button(base, text="Abrir site da AMD", command=self.abrir_site)
        self.paginas_site: list[str] = []
        self.btn_det = ttk.Button(base, text="Detalhes", command=self._detalhes)
        self.btn_det.pack(side="left")

        if not dp.is_admin():
            self.passo.config(
                text="Sem permissão de administrador: é possível verificar, mas não instalar. "
                "Abra de novo e aceite o aviso do Windows para instalar."
            )
        dp.set_logger(lambda m: self.q.put(("log", m)))
        root.after(100, self._poll)

    # ------------------------------------------------------------------ util
    def _detalhes(self) -> None:
        if self.det_frame.winfo_ismapped():
            self.det_frame.pack_forget()
            self.btn_det.config(text="Detalhes")
        else:
            self.det_frame.pack(fill="both", expand=True, pady=(8, 0))
            self.btn_det.config(text="Ocultar")

    def _log(self, m: str) -> None:
        self.txt.configure(state="normal")
        self.txt.insert("end", m + "\n")
        self.txt.see("end")
        self.txt.configure(state="disabled")
        s = m.strip()
        if s.startswith("[") and "]" in s[:8]:
            self.passo.config(text=s)

    def _poll(self) -> None:
        try:
            while True:
                tipo, dado = self.q.get_nowait()
                if tipo == "log":
                    self._log(dado)
                elif tipo == "scan_ok":
                    self._mostrar_resultado(dado)
                elif tipo == "erro":
                    self._erro(dado)
                elif tipo == "prog":
                    n, tot, titulo = dado
                    self.barra.config(mode="determinate", maximum=tot, value=n - 1)
                    self.msg.config(text=f"Instalando {n} de {tot}: {titulo}")
                elif tipo == "inst_ok":
                    self._fim_instalacao(dado)
                elif tipo == "pergunta_rp":
                    ok = messagebox.askyesno(
                        "Ponto de restauração",
                        "Não foi possível criar um ponto de restauração do Windows "
                        "(a Proteção do Sistema pode estar desligada).\n\n"
                        "Sem ele, desfazer uma instalação fica mais difícil.\n\nContinuar mesmo assim?",
                        icon="warning",
                    )
                    dado.put(ok)
        except queue.Empty:
            pass
        self.root.after(100, self._poll)

    def _ocupado(self, texto: str) -> None:
        self.btn.config(state="disabled")
        self.btn2.pack_forget()
        self.btn_site.pack_forget()
        self.barra_sel.pack_forget()
        self.lista_frame.pack_forget()
        self.aviso.pack_forget()
        self.msg.config(text=texto, foreground="")
        self.barra.config(mode="indeterminate")
        self.barra.pack(fill="x", pady=8, before=self.passo)
        self.barra.start(12)

    def _erro(self, e: str) -> None:
        self.barra.stop()
        self.barra.pack_forget()
        self.msg.config(text="Algo deu errado. Verifique a internet e tente de novo.", foreground=LARANJA)
        self.passo.config(text=e[:300])
        self.btn.config(text="Tentar de novo", state="normal", command=self.verificar)

    # ------------------------------------------------------------------ verificar
    def verificar(self) -> None:
        self._ocupado("Verificando o hardware e procurando os drivers certos...")
        self.txt.configure(state="normal")
        self.txt.delete("1.0", "end")
        self.txt.configure(state="disabled")

        def trabalho():
            with dp.trabalho_gui():
                dp.set_logger(lambda m: self.q.put(("log", m)))  # log desta operação, nesta thread
                try:
                    args = argparse.Namespace(sem_oem=False, sem_wu=False, sem_catalogo=False, nao_abrir=True)
                    self.q.put(("scan_ok", dp.scan(args)))
                except Exception as ex:
                    self.q.put(("erro", dp.erro_texto(ex)))

        threading.Thread(target=trabalho, daemon=True).start()

    def _mostrar_resultado(self, e: dict) -> None:
        self.estado = e
        self.barra.stop()
        self.barra.pack_forget()
        self.relatorio = e.get("relatorio")
        self.btn2.pack(side="right", padx=(0, 10))
        s = e["system"]
        self.passo.config(
            text=f"{s.get('mfr') or ''} {s.get('model') or ''} · {s.get('os') or ''} · "
            f"{len(e['devices'])} peças verificadas"
        )
        rec = dp.recomendados(e)
        self.tree.delete(*self.tree.get_children())
        self.itens.clear()
        self.marcados.clear()
        for d, b in rec:
            iid = b["cid"]
            self.itens[iid] = b
            self.marcados.add(iid)
            novo = b.get("version") or b.get("pkg_version") or "?"
            if b["source"] == "OEM":  # fabricante do PC, pelo catálogo dele
                origem = b["source_name"].split(" (")[0]
            else:  # fabricante da peça, entregue pelo Windows Update / Catálogo da Microsoft
                quem = re.sub(
                    r",? (Inc|Corporation|Corp|Co|Ltd|Semiconductor)\.?.*$", "", b.get("provider") or "", flags=re.I
                )
                quem = {"advanced micro devices": "AMD", "realtek": "Realtek", "intel": "Intel"}.get(quem.lower(), quem)
                origem = quem or "Microsoft (WHQL)"
            self.tree.insert("", "end", iid=iid, values=("☑", d["name"], d.get("ver") or "nenhum", novo, origem))
        extras = []
        n_ver = sum(1 for d in e["devices"] if d["status"] in ("VERIFICAR", "GENÉRICO", "SEM DRIVER"))
        if n_ver:
            extras.append(
                f"{n_ver} item(ns) precisam de conferência técnica e não serão instalados "
                "automaticamente (veja o relatório)."
            )
        site = dp.avisos_site_fabricante(e)
        self.paginas_site = [a["pagina"] for a in site]
        for a in site:
            extras.append(
                f"⚠ {a['peca']}: versão estável {a['versao']} disponível no site da AMD. A AMD só libera o download "
                "pelo site dela: clique em 'Abrir site da AMD', baixe e instale por lá."
            )
        if site:
            self.btn_site.pack(side="right", padx=(0, 10))
        if rec:
            self.msg.config(text=f"Encontramos {len(rec)} driver(s) para instalar ou atualizar.", foreground=AZUL)
            self.barra_sel.pack(fill="x", pady=(8, 6))
            self.lista_frame.pack(fill="both", expand=True, pady=(0, 4))
            self._atualiza_botao()
        else:
            self.msg.config(text="✔ Tudo certo! Os drivers deste computador estão em dia.", foreground=VERDE)
            self.btn.config(text="Verificar de novo", state="normal", command=self.verificar)
        if extras:
            self.aviso.config(text="\n".join(extras))
            self.aviso.pack(anchor="w", pady=(4, 0), after=self.passo)

    def _toggle(self, ev) -> None:
        iid = self.tree.identify_row(ev.y)
        if not iid:
            return
        if iid in self.marcados:
            self.marcados.discard(iid)
            self.tree.set(iid, "sel", "☐")
        else:
            self.marcados.add(iid)
            self.tree.set(iid, "sel", "☑")
        self._atualiza_botao()

    def _marcar(self, sim: bool) -> None:
        for iid in self.tree.get_children():
            (self.marcados.add if sim else self.marcados.discard)(iid)
            self.tree.set(iid, "sel", "☑" if sim else "☐")
        self._atualiza_botao()

    def marcar_todos(self) -> None:
        self._marcar(True)

    def desmarcar_todos(self) -> None:
        self._marcar(False)

    def _atualiza_botao(self) -> None:
        n = len(self.marcados)
        if not dp.is_admin():
            self.btn.config(text="Instalar (precisa de administrador)", state="disabled")
        elif n:
            self.btn.config(text=f"Instalar {n} driver(s)", state="normal", command=self.instalar)
        else:
            self.btn.config(text="Nada marcado", state="disabled")

    # ------------------------------------------------------------------ instalar
    def instalar(self) -> None:
        cs = [self.itens[i] for i in self.tree.get_children() if i in self.marcados]
        if not messagebox.askokcancel(
            "Instalar drivers",
            f"Vamos criar um ponto de restauração e instalar {len(cs)} driver(s).\n\n"
            "A tela pode piscar e a internet pode cair por alguns segundos durante a instalação. "
            "Não desligue o computador.",
            icon="info",
        ):
            return
        self._ocupado("Preparando a instalação...")

        def trabalho():
            with (
                dp.trabalho_gui(),
                dp.trabalho_exclusivo(),
            ):  # do ponto de restauração ao último driver, uma operação só
                dp.set_logger(lambda m: self.q.put(("log", m)))
                try:
                    self.q.put(("log", "Criando ponto de restauração..."))
                    ok, msg = dp.ponto_restauracao()
                    self.q.put(("log", "  " + ("criado" if ok else f"não foi possível: {msg}")))
                    if not ok:
                        resp: queue.Queue = queue.Queue()
                        self.q.put(("pergunta_rp", resp))
                        if not resp.get():
                            self.q.put(("scan_ok", self.estado))
                            return
                    r = dp.instalar_lista(cs, lambda n, tot, c: self.q.put(("prog", (n, tot, c["title"]))))
                    self.q.put(("inst_ok", r))
                except Exception as ex:
                    self.q.put(("erro", dp.erro_texto(ex)))

        threading.Thread(target=trabalho, daemon=True).start()

    def _fim_instalacao(self, r: dict) -> None:
        self.barra.stop()
        self.barra.pack_forget()
        ok, falha = len(r["ok"]), len(r["falha"])
        if falha == 0:
            self.msg.config(text=f"✔ Pronto! {ok} driver(s) instalado(s).", foreground=VERDE)
        else:
            self.msg.config(text=f"{ok} instalado(s), {falha} não puderam ser instalados.", foreground=LARANJA)
            self.aviso.config(text="Não instalados:\n" + "\n".join(f"• {c['title']} ({m})" for c, m in r["falha"]))
            self.aviso.pack(anchor="w", pady=(4, 0), after=self.passo)
        self.passo.config(
            text="Reinicie o computador para concluir." if r["reboot"] else "Clique em Verificar de novo para conferir."
        )
        self.btn.config(text="Verificar de novo", state="normal", command=self.verificar)
        if r["reboot"] and messagebox.askyesno(
            "Reiniciar", "Para concluir, o computador precisa reiniciar.\n\nSalve seus arquivos. Reiniciar agora?"
        ):
            subprocess.run(
                [
                    str(dp._exe_sistema("shutdown.exe")),
                    "/r",
                    "/t",
                    "10",
                    "/c",
                    "DriverPrecision: concluindo instalação de drivers",
                ],
                creationflags=dp.NO_WINDOW,
            )

    def abrir_site(self) -> None:
        import webbrowser

        for u in dict.fromkeys(self.paginas_site):
            webbrowser.open(u)

    def abrir_relatorio(self) -> None:
        if self.relatorio and os.path.exists(self.relatorio):
            os.startfile(self.relatorio)  # type: ignore[attr-defined]


def run_gui() -> None:
    if _elevar_se_preciso():
        return
    # saída numa pasta fixa do usuário (programa elevado pode iniciar em System32)
    dp.OUT = dp.BASE / "saida"
    dp.STATE = dp.OUT / "ultimo_scan.json"
    with contextlib.suppress(Exception):
        ctypes.windll.shcore.SetProcessDpiAwareness(1)
    root = tk.Tk()
    root.title(f"DriverPrecision {dp.VERSION}")
    # cabe em qualquer tela (notebooks 1366x768 e menores), centralizada
    tw, th = root.winfo_screenwidth(), root.winfo_screenheight()
    w, h = min(1180, tw - 60), min(740, th - 110)
    root.geometry(f"{w}x{h}+{max(0, (tw - w) // 2)}+{max(0, (th - h) // 2 - 30)}")
    root.minsize(min(960, w), min(600, h))
    tema.aplicar(root)
    jan = tema.Janela(root, dp.VERSION, dp.is_admin())
    pg_drv = jan.pagina("drivers", "Drivers", "Atualizar pelo fabricante")
    pg_jog = jan.pagina("jogos", "Jogos", "DirectX, Visual C++ e cia.")
    from driverprecision_abas import AbaJogos, AbaOtimizacao, AbaSaude, ot

    pg_oti = jan.pagina("otimiza", "Otimização", f"{len(ot.do_perfil('jogos'))} ajustes para jogar")
    pg_esc = jan.pagina("escritorio", "Escritório", "Abas, planilhas e rede")
    pg_sau = jan.pagina("saude", "Saúde do PC", "Segurança e reparos")
    App(root, pg_drv)
    AbaJogos(root, pg_jog)
    AbaOtimizacao(root, pg_oti, "jogos")
    AbaOtimizacao(root, pg_esc, "escritorio")
    AbaSaude(root, pg_sau)
    jan.mostrar("drivers")

    def fechar() -> None:
        """Não deixa a janela sumir no meio de uma instalação/reparo sem aviso (o backup continua íntegro,
        mas o driver ou ajuste ficaria pela metade até o Desfazer)."""
        if dp.trabalho_em_curso():
            if not messagebox.askyesno(
                "Fechar o DriverPrecision",
                "Uma instalação, reparo ou ajuste está em andamento.\n\n"
                "Se fechar agora, a operação fica interrompida no meio: drivers podem precisar ser instalados de novo "
                "e um ajuste pode precisar de 'Desfazer' (os originais estão guardados).\n\n"
                "O ideal é esperar terminar. Fechar mesmo assim?",
                icon="warning",
            ):
                return
        elif dp.trabalhos_ativos() and not messagebox.askyesno(
            "Fechar o DriverPrecision",
            "O programa ainda está trabalhando (verificação ou download).\n\n"
            "Fechar cancela o que está em curso. Fechar mesmo assim?",
            icon="question",
        ):
            return
        root.destroy()

    root.protocol("WM_DELETE_WINDOW", fechar)
    root.mainloop()


if __name__ == "__main__":
    run_gui()
