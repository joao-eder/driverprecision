//! Regras do Windows que não tocam no sistema: texto, registro, rede, drivers e a Otimização.
//!
//! O port do app do Windows ([D-25](https://github.com/joao-eder/driverprecision/blob/main/DECISIONS.md#d-25))
//! separa o que é **decisão** do que é **leitura da máquina**: as regras puras ficam aqui, no
//! `dp-core`, e a plataforma (`dp-platform`) faz o I/O atrás de traits ([D-10] e [D-26]). Nesta
//! etapa entram as regras dos drivers: comparação de versões, Hardware ID, classificação e a
//! avaliação que escolhe o melhor candidato — as fontes (Lenovo, Dell, HP, NVIDIA, AMD, Windows
//! Update e Catálogo) ficam na plataforma, que baixa e interpreta as respostas.
//!
//! [D-10]: https://github.com/joao-eder/driverprecision/blob/main/DECISIONS.md#d-10
//! [D-26]: https://github.com/joao-eder/driverprecision/blob/main/DECISIONS.md#d-26

pub mod drivers;
pub mod otimizacao;
pub mod registro;
