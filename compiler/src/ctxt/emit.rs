use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum Emit {
    Asm { output_path: Option<PathBuf> },
    Obj { output_path: Option<PathBuf> },
    Ir { output_path: Option<PathBuf> }
}