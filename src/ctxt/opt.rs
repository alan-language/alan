use crate::ctxt::errors::ArgumentError;

pub static VALID_OPT_LEVELS: [&str; 5] = ["0", "1", "2", "3", "s"];

#[derive(Copy, Clone)]
pub enum OptLevel {
    None,     // -O0
    Low,      // -O1
    Medium,   // -O2
    High,     // -O3

    Size,     // -Os
}

impl TryFrom<char> for OptLevel {
    type Error = ArgumentError;

    fn try_from(value: char) -> Result<Self, Self::Error> {
        match value {
            '0' => Ok(Self::None),
            '1' => Ok(Self::Low),
            '2' => Ok(Self::Medium),
            '3' => Ok(Self::High),
            's' => Ok(Self::Size),
            ol => Err(ArgumentError::InvalidOptLevel(ol))
        }
    }
}

impl Into<inkwell::OptimizationLevel> for OptLevel {
    fn into(self) -> inkwell::OptimizationLevel {
        match self {
            OptLevel::None => inkwell::OptimizationLevel::None,
            OptLevel::Low => inkwell::OptimizationLevel::Less,
            OptLevel::Medium => inkwell::OptimizationLevel::Default,
            OptLevel::High => inkwell::OptimizationLevel::Aggressive,

            // Optimization by size is not defined in inkwell yet (or I badly searched it), so Default.
            OptLevel::Size => inkwell::OptimizationLevel::Default,
        }
    }
}