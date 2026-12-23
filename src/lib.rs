//! Biblioteca da interface gráfica. O núcleo de mídia vive na crate
//! `vertcraft-core` (sem egui) e é reexportado aqui para a fila e os
//! painéis usarem os mesmos tipos do CLI e de quem embutir o core.
pub use vertcraft_core::*;
