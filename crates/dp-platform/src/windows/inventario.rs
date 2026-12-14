//! A leitura do inventário na máquina (`PS_INVENTARIO` pelo PowerShell).
//!
//! As regras puras estão em `dp_core::windows::inventario`; aqui só se chama o PowerShell e se
//! entrega o JSON ao núcleo.

use std::time::Duration;

use dp_core::windows::drivers::Dispositivo;
use dp_core::windows::inventario::{inventario_de_json, Computador, PS_INVENTARIO};
use dp_core::Erro;

use super::otimizacao::Sistema;

/// `inventario()`: lê o hardware e devolve o sistema e os dispositivos físicos.
pub fn inventario(sistema: &dyn Sistema) -> Result<(Computador, Vec<Dispositivo>), Erro> {
    let json = sistema.powershell(PS_INVENTARIO, Duration::from_secs(180))?;
    inventario_de_json(&json)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::windows::falso::SistemaFalso;

    #[test]
    fn le_o_json_que_o_powershell_devolve() {
        let s = SistemaFalso::novo();
        s.com_powershell(|script, _| {
            assert!(script.contains("Win32_PnPEntity"));
            Ok(r#"{"system":{"mfr":"LENOVO","model":"20XW","build":22631,"arch":"AMD64","computer":"PC"},"devices":[{"id":"PCI\\VEN_8086&DEV_9DF0","name":"Video","cls":"DISPLAY","hwids":["PCI\\VEN_8086&DEV_9DF0"],"compat":[],"err":0,"present":true,"ver":"1.0","inf":"oem1.inf"}]}"#.into())
        });
        let (pc, devs) = inventario(&s).unwrap();
        assert_eq!(pc.mfr, "LENOVO");
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0].nome, "Video");
        assert!(!devs[0].inbox);
    }
}
