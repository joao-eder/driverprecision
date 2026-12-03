"""
Escolhe o motor de cada tela conforme o sistema. A interface é a mesma; só o que está por trás muda.

Windows: driverprecision (drivers), driverprecision_jogos, driverprecision_otimiza, driverprecision_saude.
Linux:   driverprecision_linux_drivers, _linux_jogos, _linux_otimiza, _linux_saude (mesmas funções).
"""
from __future__ import annotations

import functools
import os
import subprocess
import sys

import driverprecision as dp

LINUX = sys.platform.startswith("linux")

if LINUX:
    import driverprecision_linux as lx
    import driverprecision_linux_drivers as drv
    import driverprecision_linux_jogos as jg
    import driverprecision_linux_otimiza as ot
    import driverprecision_linux_saude as sd
else:
    lx = None
    drv = dp
    import driverprecision_jogos as jg
    import driverprecision_otimiza as ot
    import driverprecision_saude as sd

# o Linux não tem "ponto de restauração" do sistema: o backup próprio do programa guarda os valores originais
TEM_PONTO_RESTAURACAO = not LINUX


@functools.lru_cache(maxsize=1)
def pode_alterar() -> bool:
    """Windows: rodando como administrador. Linux: dá para pedir a senha de administrador (pkexec)."""
    return lx.pode_alterar() if LINUX else dp.is_admin()


def rotulo_admin() -> tuple[bool, str]:
    """(verde?, texto) do rodapé do menu lateral."""
    if not LINUX:
        return (True, "Administrador") if dp.is_admin() else (False, "Sem administrador")
    if lx.eh_root():
        return True, "Administrador (root)"
    return (True, "Pede a senha ao aplicar") if lx.pode_alterar() else (False, "Sem pkexec: só verificar")


def reiniciar(motivo: str) -> None:
    if LINUX:
        lx.reiniciar()
    else:
        subprocess.run(["shutdown.exe", "/r", "/t", "10", "/c", motivo], creationflags=dp.NO_WINDOW)


def abrir(caminho: str) -> None:
    if LINUX:
        lx.abrir(caminho)
    else:
        os.startfile(caminho)  # type: ignore[attr-defined]


def encerrar() -> None:
    """Fecha o auxiliar de administrador (Linux) ao fechar a janela."""
    if LINUX:
        lx.RAIZ.fechar()


# --------------------------------------------------------------------------- textos que mudam com o sistema

if LINUX:
    TXT = {
        "menu_drivers": "Conferir pelo sistema",
        "menu_jogos": "Steam, Proton, Wine e cia.",
        "drivers_sub": "No Linux os drivers vêm junto com o sistema. Aqui você confere se cada peça está com driver "
                       "funcionando e instala os drivers adicionais recomendados (ex.: NVIDIA), só de fonte oficial.",
        "drivers_msg": "Clique em Verificar agora. Leva poucos segundos.",
        "sem_admin": "Sem como pedir a senha de administrador (falta o pkexec): é possível verificar, mas não instalar.",
        "instalar_drivers": "Vamos instalar {n} driver(s) do repositório oficial da sua distribuição. "
                            "O sistema vai pedir a sua senha.\n\nNão desligue o computador durante a instalação.",
        "jogos_sub": "Verifica o que os jogos precisam no Linux: Steam com Proton (jogos do Windows), Wine e Lutris para "
                     "qualquer outro jogo ou instalador .exe, Vulkan, suporte a 32 bits e o modo de jogo. "
                     "Sem isso aparecem erros como 'Vulkan não encontrado' ou o jogo simplesmente não abre.",
        "jogos_instalar": "Vamos instalar {n} componente(s) dos repositórios oficiais da sua distribuição "
                          "(Flathub para os marcados como Flatpak). O sistema vai pedir a sua senha. "
                          "Pode levar alguns minutos.",
        "otimiza_jogos": ("Otimização avançada",
                          "Ajustes do Linux para jogos. Marque o que quer aplicar. Antes de mexer, o valor original de "
                          "cada configuração é guardado; o programa só cria os próprios arquivos de configuração "
                          "(nunca edita os do sistema) e tudo pode ser desfeito por aqui."),
        "otimiza_escritorio": ("Escritório",
                               "Para trabalhar com muitas abas, planilhas (LibreOffice, Google Planilhas), pastas da rede "
                               "e VPN, com mais segurança. O valor original de cada configuração é guardado e tudo pode "
                               "ser desfeito."),
        "sem_admin_ajustes": "Para aplicar ajustes, o sistema precisa do pkexec (pacote 'pkexec' ou 'polkit').",
        "saude_sub": "Segurança, integridade do sistema, memória e rede numa olhada só. A verificação só lê; "
                     "nada é alterado até você clicar num reparo.",
        "saude_msg": "Verificando segurança, disco, memória e rede (alguns segundos)...",
    }
else:
    TXT = {
        "menu_drivers": "Atualizar pelo fabricante",
        "menu_jogos": "DirectX, Visual C++ e cia.",
        "drivers_sub": "Encontra e instala o driver certo de cada peça, direto do fabricante. Nada de driver genérico.",
        "drivers_msg": "Clique em Verificar agora. Leva de 1 a 3 minutos.",
        "sem_admin": "Sem permissão de administrador: é possível verificar, mas não instalar. "
                     "Abra de novo e aceite o aviso do Windows para instalar.",
        "instalar_drivers": "Vamos criar um ponto de restauração e instalar {n} driver(s).\n\n"
                            "A tela pode piscar e a internet pode cair por alguns segundos durante a instalação. "
                            "Não desligue o computador.",
        "jogos_sub": "Verifica os componentes que os jogos precisam para abrir — independe da placa de vídeo. "
                     "Sem eles aparecem erros como 'MSVCP140.dll não encontrado', 'd3dx9_43.dll ausente' "
                     "ou o jogo simplesmente fecha.",
        "jogos_instalar": "Vamos baixar e instalar {n} componente(s) direto da Microsoft "
                          "(OpenAL: Creative). Pode levar alguns minutos.",
        "otimiza_jogos": ("Otimização avançada",
                          "Ajustes profundos do Windows para jogos. Marque o que quer aplicar. Antes de mexer, o valor "
                          "original de cada configuração é guardado (e, com a Proteção do sistema ligada, é criado um "
                          "ponto de restauração) — tudo pode ser desfeito por aqui."),
        "otimiza_escritorio": ("Escritório",
                               "Para trabalhar com muitas abas, planilhas (Excel, Google Planilhas, LibreOffice), pastas "
                               "e impressoras da rede e VPN, com mais segurança. O valor original de cada configuração é "
                               "guardado e tudo pode ser desfeito."),
        "sem_admin_ajustes": "Abra o programa como administrador para aplicar ajustes.",
        "saude_sub": "Segurança, integridade do Windows, memória e rede numa olhada só. A verificação só lê; "
                     "nada é alterado até você clicar num reparo.",
        "saude_msg": "Verificando segurança, disco, memória e rede (até 1 minuto)...",
    }
