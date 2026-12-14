//! Regras do Windows que não tocam no sistema: registro, rede, drivers, Otimização, Jogos e Saúde.
//!
//! O port do app do Windows ([D-25](https://github.com/joao-eder/driverprecision/blob/main/DECISIONS.md#d-25))
//! separa o que é **decisão** do que é **leitura da máquina**: as regras puras ficam aqui, no
//! `dp-core`, e a plataforma (`dp-platform`) faz o I/O atrás de traits ([D-10] e [D-26]). Aqui
//! ficam a comparação de versões, o Hardware ID, a classificação e a avaliação dos drivers, o
//! catálogo dos 52 ajustes, o catálogo dos 23 componentes de jogos, a avaliação da Saúde e as
//! saídas dos reparos. As fontes de driver (Lenovo, Dell, HP, NVIDIA, AMD, Windows Update e
//! Catálogo), o registro e o PowerShell ficam na plataforma.
//!
//! [D-10]: https://github.com/joao-eder/driverprecision/blob/main/DECISIONS.md#d-10
//! [D-26]: https://github.com/joao-eder/driverprecision/blob/main/DECISIONS.md#d-26

pub mod drivers;
pub mod instalacao;
pub mod inventario;
pub mod jogos;
pub mod otimizacao;
pub mod registro;
pub mod relatorio;
pub mod saude;
