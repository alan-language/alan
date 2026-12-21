#[derive(Debug, Copy, Clone, clap::ValueEnum)]
pub enum EmitKind {
    Asm,
    Obj,
    Ir,
}
