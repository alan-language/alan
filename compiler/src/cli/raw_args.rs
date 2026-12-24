#[derive(Debug, Clone, Default)]
pub struct RawArgs(pub Vec<String>);

impl std::str::FromStr for RawArgs {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.trim().is_empty() {
            return Ok(RawArgs(Vec::new()));
        }

        shlex::split(s)
            .map(RawArgs)
            .ok_or_else(|| "Unclosed quote in arguments".to_string())
    }
}