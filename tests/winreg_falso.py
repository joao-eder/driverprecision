"""Registro falso para rodar a suíte fora do Windows.

No Windows este módulo não faz nada (o `winreg` real é usado). Em outro sistema instala um `winreg` de mentira
com só as constantes que os módulos precisam para importar; nenhum teste acessa registro de verdade.
"""

import sys
import types

if sys.platform != "win32" and "winreg" not in sys.modules:
    winreg = types.ModuleType("winreg")
    for nome, valor in {
        "HKEY_CURRENT_USER": 1,
        "HKEY_LOCAL_MACHINE": 2,
        "KEY_WOW64_64KEY": 0x100,
        "KEY_READ": 0x20019,
        "KEY_SET_VALUE": 0x2,
        "REG_DWORD": 4,
        "REG_SZ": 1,
        "REG_MULTI_SZ": 7,
        "REG_EXPAND_SZ": 2,
    }.items():
        setattr(winreg, nome, valor)
    sys.modules["winreg"] = winreg
