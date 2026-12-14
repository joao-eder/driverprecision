//! A hora local do scan/relatório.
//!
//! O Python usa `datetime.now()`. No Windows, `GetLocalTime` dá a hora local de verdade (com o
//! fuso do usuário); nos outros sistemas o port usa UTC, que é o bastante para os testes e para
//! a linha de comando de desenvolvimento.

use dp_core::windows::relatorio::DataHora;

/// `datetime.now()`.
pub fn agora() -> DataHora {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        // SAFETY: `GetLocalTime` só preenche a estrutura recebida.
        let mut t = unsafe { std::mem::zeroed::<windows_sys::Win32::Foundation::SYSTEMTIME>() };
        unsafe { GetLocalTime(&mut t) };
        DataHora {
            ano: i32::from(t.wYear),
            mes: u32::from(t.wMonth),
            dia: u32::from(t.wDay),
            hora: u32::from(t.wHour),
            minuto: u32::from(t.wMinute),
            segundo: u32::from(t.wSecond),
        }
    }
    #[cfg(not(windows))]
    {
        let segundos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        DataHora::de_epoch(segundos)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_hora_tem_campos_plausiveis() {
        let a = agora();
        assert!(a.ano >= 2020);
        assert!((1..=12).contains(&a.mes));
        assert!((1..=31).contains(&a.dia));
        assert!(a.hora < 24);
    }
}
