//! Os hashes do app: SHA-256 (catálogos Lenovo/HP/...) e MD5 (o que o catálogo da Dell publica).
//!
//! O SHA-256 vem do `sha2`; o MD5 é este módulo (o `hashlib.md5(usedforsecurity=False)` do Python).
//! É um hash de **integridade** contra o valor publicado pelo fabricante, não uma prova de
//! autenticidade — essa é a assinatura Authenticode, conferida pelo Windows na instalação.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use sha2::{Digest, Sha256};

/// SHA-256 do arquivo, em maiúsculas (o `sha256_file` do Python).
pub fn sha256_arquivo(caminho: &Path) -> io::Result<String> {
    let mut arquivo = File::open(caminho)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let lidos = arquivo.read(&mut buffer)?;
        if lidos == 0 {
            break;
        }
        hash.update(&buffer[..lidos]);
    }
    Ok(hex_maiusculo(&hash.finalize()))
}

/// MD5 do arquivo, em maiúsculas (o `md5_file` do Python).
pub fn md5_arquivo(caminho: &Path) -> io::Result<String> {
    let mut arquivo = File::open(caminho)?;
    let mut buffer = vec![0u8; 1 << 20];
    let mut estado = Md5::novo();
    loop {
        let lidos = arquivo.read(&mut buffer)?;
        if lidos == 0 {
            break;
        }
        estado.atualizar(&buffer[..lidos]);
    }
    Ok(hex_maiusculo(&estado.finalizar()))
}

fn hex_maiusculo(bytes: &[u8]) -> String {
    const DIGITOS: &[u8; 16] = b"0123456789ABCDEF";
    let mut texto = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        texto.push(DIGITOS[(byte >> 4) as usize] as char);
        texto.push(DIGITOS[(byte & 0x0f) as usize] as char);
    }
    texto
}

/// Os deslocamentos de cada rodada (`S` do RFC 1321).
const S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

/// As constantes `K[i] = floor(2^32 * abs(sin(i + 1)))` do RFC 1321.
const K: [u32; 64] = [
    0xd76a_a478,
    0xe8c7_b756,
    0x2420_70db,
    0xc1bd_ceee,
    0xf57c_0faf,
    0x4787_c62a,
    0xa830_4613,
    0xfd46_9501,
    0x6980_98d8,
    0x8b44_f7af,
    0xffff_5bb1,
    0x895c_d7be,
    0x6b90_1122,
    0xfd98_7193,
    0xa679_438e,
    0x49b4_0821,
    0xf61e_2562,
    0xc040_b340,
    0x265e_5a51,
    0xe9b6_c7aa,
    0xd62f_105d,
    0x0244_1453,
    0xd8a1_e681,
    0xe7d3_fbc8,
    0x21e1_cde6,
    0xc337_07d6,
    0xf4d5_0d87,
    0x455a_14ed,
    0xa9e3_e905,
    0xfcef_a3f8,
    0x676f_02d9,
    0x8d2a_4c8a,
    0xfffa_3942,
    0x8771_f681,
    0x6d9d_6122,
    0xfde5_380c,
    0xa4be_ea44,
    0x4bde_cfa9,
    0xf6bb_4b60,
    0xbebf_bc70,
    0x289b_7ec6,
    0xeaa1_27fa,
    0xd4ef_3085,
    0x0488_1d05,
    0xd9d4_d039,
    0xe6db_99e5,
    0x1fa2_7cf8,
    0xc4ac_5665,
    0xf429_2244,
    0x432a_ff97,
    0xab94_23a7,
    0xfc93_a039,
    0x655b_59c3,
    0x8f0c_cc92,
    0xffef_f47d,
    0x8584_5dd1,
    0x6fa8_7e4f,
    0xfe2c_e6e0,
    0xa301_4314,
    0x4e08_11a1,
    0xf753_7e82,
    0xbd3a_f235,
    0x2ad7_d2bb,
    0xeb86_d391,
];

/// O MD5 incremental, sobre os bytes que o arquivo entrega.
pub struct Md5 {
    estado: [u32; 4],
    buffer: Vec<u8>,
    total: u64,
}

impl Md5 {
    pub fn novo() -> Self {
        Md5 {
            estado: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            buffer: Vec::with_capacity(64),
            total: 0,
        }
    }

    pub fn atualizar(&mut self, dados: &[u8]) {
        self.total += dados.len() as u64;
        self.buffer.extend_from_slice(dados);
        let mut inicio = 0;
        while self.buffer.len() - inicio >= 64 {
            let bloco: [u8; 64] = self.buffer[inicio..inicio + 64]
                .try_into()
                .expect("64 bytes");
            self.bloco(&bloco);
            inicio += 64;
        }
        if inicio > 0 {
            self.buffer.drain(..inicio);
        }
    }

    pub fn finalizar(mut self) -> [u8; 16] {
        let bits = self.total.wrapping_mul(8);
        self.buffer.push(0x80);
        while self.buffer.len() % 64 != 56 {
            self.buffer.push(0);
        }
        self.buffer.extend_from_slice(&bits.to_le_bytes());
        let blocos = self.buffer.clone();
        for bloco in blocos.chunks_exact(64) {
            let bloco: [u8; 64] = bloco.try_into().expect("64 bytes");
            self.bloco(&bloco);
        }
        let mut saida = [0u8; 16];
        for (i, palavra) in self.estado.iter().enumerate() {
            saida[i * 4..i * 4 + 4].copy_from_slice(&palavra.to_le_bytes());
        }
        saida
    }

    fn bloco(&mut self, bloco: &[u8; 64]) {
        let mut m = [0u32; 16];
        for (i, palavra) in m.iter_mut().enumerate() {
            *palavra = u32::from_le_bytes([
                bloco[i * 4],
                bloco[i * 4 + 1],
                bloco[i * 4 + 2],
                bloco[i * 4 + 3],
            ]);
        }
        let [mut a, mut b, mut c, mut d] = self.estado;
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        self.estado[0] = self.estado[0].wrapping_add(a);
        self.estado[1] = self.estado[1].wrapping_add(b);
        self.estado[2] = self.estado[2].wrapping_add(c);
        self.estado[3] = self.estado[3].wrapping_add(d);
    }
}

/// O `hashlib.md5(bytes).hexdigest().upper()` do Python.
pub fn md5(dados: &[u8]) -> String {
    let mut hash = Md5::novo();
    hash.atualizar(dados);
    hex_maiusculo(&hash.finalizar())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn md5_bate_com_os_vetores_do_rfc_1321() {
        assert_eq!(md5(b""), "D41D8CD98F00B204E9800998ECF8427E");
        assert_eq!(md5(b"a"), "0CC175B9C0F1B6A831C399E269772661");
        assert_eq!(md5(b"abc"), "900150983CD24FB0D6963F7D28E17F72");
        assert_eq!(md5(b"message digest"), "F96B697D7CB7938D525A2F31AAF161D0");
        assert_eq!(
            md5(b"abcdefghijklmnopqrstuvwxyz"),
            "C3FCD3D76192E4007DFB496CCA67E13B"
        );
        assert_eq!(
            md5(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            ),
            "57EDF4A22BE3C955AC49DA2E2107B67A"
        );
    }

    #[test]
    fn md5_incremental_e_o_mesmo_do_inteiro() {
        let mut hash = Md5::novo();
        hash.atualizar(b"mes");
        hash.atualizar(b"ma ");
        hash.atualizar(b"coisa");
        let incremental = hex_maiusculo(&hash.finalizar());
        assert_eq!(incremental, md5("mesma coisa".as_bytes()));
    }

    #[test]
    fn arquivos_tem_os_hashes_do_python() {
        let pasta = std::env::temp_dir().join(crate::windows::texto::nome_temporario("dp_hash_"));
        std::fs::create_dir_all(&pasta).unwrap();
        let arquivo = pasta.join("x.bin");
        std::fs::write(&arquivo, b"abc").unwrap();
        assert_eq!(
            sha256_arquivo(&arquivo).unwrap(),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
        assert_eq!(
            md5_arquivo(&arquivo).unwrap(),
            "900150983CD24FB0D6963F7D28E17F72"
        );
        let _ = std::fs::remove_dir_all(&pasta);
    }
}
